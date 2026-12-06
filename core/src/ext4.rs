//! ext2/3/4 inode scanning for deleted-content recovery.
//!
//! Walks the inode table described by the superblock and group descriptors,
//! looking for inodes that were deleted (non-zero `i_dtime`) but whose extent
//! tree still maps data blocks. This is a best-effort engine: ext4 zeroes block
//! pointers on some mount options, in which case nothing is recoverable and the
//! engine reports exactly that.

use crate::model::Candidate;
use crate::util::{read_at, u16_le, u32_le, unique_path};
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub struct ExtVolume {
    pub file: File,
    pub block_size: u64,
    pub inode_size: u64,
    pub inodes_per_group: u32,
    pub blocks_per_group: u32,
    pub inode_table_blocks: Vec<u64>,
    pub total_bytes: u64,
}

impl ExtVolume {
    pub fn open(path: &Path) -> Result<ExtVolume, String> {
        let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let sb = read_at(&mut file, 1024, 1024).map_err(|e| e.to_string())?;
        if sb.len() < 0x60 || u16_le(&sb, 0x38) != Some(0xEF53) {
            return Err("not an ext2/3/4 volume".into());
        }
        let block_size = 1024u64 << (u32_le(&sb, 0x18).unwrap_or(0).min(6) as u64);
        let inode_size = u16_le(&sb, 0x58).unwrap_or(128) as u64;
        let inodes_per_group = u32_le(&sb, 0x28).unwrap_or(0);
        let blocks_per_group = u32_le(&sb, 0x20).unwrap_or(0);
        let inode_count = u32_le(&sb, 0x00).unwrap_or(0);
        let feature_incompat = u32_le(&sb, 0x60).unwrap_or(0);
        let desc_size = if feature_incompat & 0x80 != 0 {
            u16_le(&sb, 0xFE).unwrap_or(64).max(32) as u64
        } else {
            32
        };
        let groups = if inodes_per_group == 0 {
            0
        } else {
            inode_count.div_ceil(inodes_per_group)
        };
        let gd_start = if block_size == 1024 { 2 * block_size } else { block_size };
        let table = read_at(&mut file, gd_start, (groups as u64 * desc_size) as usize)
            .map_err(|e| e.to_string())?;
        let mut inode_table_blocks = Vec::new();
        for g in 0..groups as usize {
            let off = g * desc_size as usize;
            if off + 8 > table.len() {
                break;
            }
            let lo = u32_le(&table, off + 8).unwrap_or(0) as u64;
            let hi = if desc_size >= 64 {
                u32_le(&table, off + 40).unwrap_or(0) as u64
            } else {
                0
            };
            inode_table_blocks.push(lo | (hi << 32));
        }
        let total_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        Ok(ExtVolume {
            file,
            block_size,
            inode_size,
            inodes_per_group,
            blocks_per_group,
            inode_table_blocks,
            total_bytes,
        })
    }

    fn read_inode(&mut self, inode_number: u64) -> Option<Vec<u8>> {
        if self.inodes_per_group == 0 || inode_number == 0 {
            return None;
        }
        let group = (inode_number - 1) / self.inodes_per_group as u64;
        let index = (inode_number - 1) % self.inodes_per_group as u64;
        let table_block = *self.inode_table_blocks.get(group as usize)?;
        if table_block == 0 {
            return None;
        }
        let offset = table_block * self.block_size + index * self.inode_size;
        read_at(&mut self.file, offset, self.inode_size as usize).ok()
    }

    fn inode_data_runs(&self, inode: &[u8]) -> (Vec<(u64, u64)>, u64, bool) {
        let size_lo = u32_le(inode, 4).unwrap_or(0) as u64;
        let size_hi = u32_le(inode, 108).unwrap_or(0) as u64;
        let size = size_lo | (size_hi << 32);
        let flags = u32_le(inode, 32).unwrap_or(0);
        let is_dir = flags & 0x0020_0000 != 0; // FT_DIRECTORY in flags
        // Extent tree header occupies i_block (offset 40, 60 bytes).
        if u16_le(inode, 40) == Some(0xF30A) {
            let entries = u16_le(inode, 42).unwrap_or(0).min(4) as usize;
            let depth = u16_le(inode, 46).unwrap_or(0);
            let mut runs = Vec::new();
            if depth == 0 {
                for i in 0..entries {
                    let base = 52 + i * 12;
                    if base + 12 > inode.len() {
                        break;
                    }
                    let raw_len = u16_le(inode, base + 4).unwrap_or(0);
                    let initialized = raw_len & 0x8000 == 0;
                    let len = (raw_len & 0x7FFF) as u64;
                    let start_hi = u16_le(inode, base + 6).unwrap_or(0) as u64;
                    let start_lo = u32_le(inode, base + 8).unwrap_or(0) as u64;
                    let start = (start_hi << 32) | start_lo;
                    if initialized && len > 0 && start > 0 {
                        runs.push((start, len));
                    }
                }
            }
            return (runs, size, is_dir);
        }
        // ext2/ext3 indirect block mapping: only direct blocks (12 pointers).
        let mut runs = Vec::new();
        for i in 0..12 {
            let block = u32_le(inode, 40 + i * 4).unwrap_or(0) as u64;
            if block > 0 {
                runs.push((block, 1));
            }
        }
        (runs, size, is_dir)
    }

    /// Scans inodes of every group for deleted entries with surviving extents.
    pub fn scan_deleted(&mut self, limit: usize) -> Result<Vec<Candidate>, String> {
        let mut out = Vec::new();
        let groups = self.inode_table_blocks.len();
        'outer: for group in 0..groups {
            for index in 0..self.inodes_per_group as u64 {
                let inode_number = group as u64 * self.inodes_per_group as u64 + index + 1;
                let inode = match self.read_inode(inode_number) {
                    Some(v) => v,
                    None => continue,
                };
                if inode.len() < 128 {
                    continue;
                }
                let mode = u16_le(&inode, 0).unwrap_or(0);
                if mode == 0 {
                    continue;
                }
                let links = u16_le(&inode, 26).unwrap_or(0);
                let dtime = u32_le(&inode, 20).unwrap_or(0);
                if dtime == 0 || links != 0 {
                    continue; // still allocated / never deleted
                }
                let (runs, size, is_dir) = self.inode_data_runs(&inode);
                if is_dir || runs.is_empty() || size == 0 {
                    continue;
                }
                let mode_kind = mode & 0xF000;
                let (format, name) = match mode_kind {
                    0x8000 => ("unknown", format!("inode-{}.bin", inode_number)),
                    0xA000 => ("unknown", format!("inode-{}.lnk", inode_number)),
                    _ => continue,
                };
                let first = runs[0].0;
                out.push(Candidate {
                    id: format!("ext4-inode-{}", inode_number),
                    name,
                    format: format.to_string(),
                    offset: first * self.block_size,
                    length: size,
                    source: "ext-inode".into(),
                    method: "deleted-inode-extents".into(),
                    confidence: 0.6,
                    notes: vec![
                        "inode is unallocated (i_links_count = 0, i_dtime set) but still maps data blocks".into(),
                        format!("{} extent(s) survived", runs.len()),
                    ],
                    metadata: vec![
                        ("inode".into(), inode_number.to_string()),
                        (
                            "runs".into(),
                            runs.iter()
                                .map(|(b, l)| format!("{b}+{l}"))
                                .collect::<Vec<_>>()
                                .join(","),
                        ),
                    ],
                    valid: true,
                });
                if out.len() >= limit {
                    break 'outer;
                }
            }
        }
        Ok(out)
    }

    pub fn extract(&mut self, candidate: &Candidate, destination_dir: &Path) -> Result<(std::path::PathBuf, u64), String> {
        let runs_text = candidate
            .metadata
            .iter()
            .find(|(k, _)| k == "runs")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let mut data = Vec::new();
        for part in runs_text.split(',') {
            if part.is_empty() {
                continue;
            }
            let mut pieces = part.split('+');
            let block: u64 = pieces.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let len: u64 = pieces.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            if block == 0 || len == 0 {
                continue;
            }
            if let Ok(chunk) = read_at(
                &mut self.file,
                block * self.block_size,
                (len * self.block_size).min(64 * 1024 * 1024) as usize,
            ) {
                data.extend_from_slice(&chunk);
            }
            if data.len() as u64 >= candidate.length {
                break;
            }
        }
        if data.is_empty() {
            return Err("no readable extents".into());
        }
        data.truncate(candidate.length.min(data.len() as u64) as usize);
        std::fs::create_dir_all(destination_dir).map_err(|e| e.to_string())?;
        let path = unique_path(destination_dir, &crate::util::sanitize_name(&candidate.name));
        let mut file = File::create(&path).map_err(|e| e.to_string())?;
        file.write_all(&data).map_err(|e| e.to_string())?;
        Ok((path, data.len() as u64))
    }
}
