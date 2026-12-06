//! FAT12/16/32 and exFAT directory walking for deleted-entry recovery.
//!
//! The engine reads the boot sector, follows the FAT, and walks directory
//! clusters looking for entries whose first byte marks them as deleted
//! (0xE5 on FAT, 0x05 on exFAT). Recovered data is copied to the caller's
//! destination only; the image is never written.

use crate::model::Candidate;
use crate::util::{read_at, u16_le, u32_le, unique_path, utf16le_to_string};
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub struct FatLayout {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub reserved_sectors: u32,
    pub fat_count: u32,
    pub fat_size_sectors: u32,
    pub root_entries: u32,
    pub root_cluster: u32,
    pub total_sectors: u64,
    pub is_exfat: bool,
    pub is_fat32: bool,
}

impl FatLayout {
    pub fn cluster_size(&self) -> u64 {
        self.bytes_per_sector as u64 * self.sectors_per_cluster as u64
    }
    pub fn data_start_sector(&self) -> u64 {
        self.reserved_sectors as u64
            + self.fat_count as u64 * self.fat_size_sectors as u64
            + self.root_dir_sectors()
    }
    pub fn root_dir_sectors(&self) -> u64 {
        if self.is_fat32 || self.is_exfat {
            0
        } else {
            ((self.root_entries as u64 * 32) + self.bytes_per_sector as u64 - 1)
                / self.bytes_per_sector as u64
        }
    }
    /// Converts a cluster number into a byte offset inside the image.
    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        if self.is_exfat {
            // exFAT heap offset is stored separately; caller supplies it via `heap_sector`.
            (self.data_start_sector() + (cluster.saturating_sub(2)) as u64 * self.sectors_per_cluster as u64)
                * self.bytes_per_sector as u64
        } else {
            (self.data_start_sector() + (cluster.saturating_sub(2)) as u64 * self.sectors_per_cluster as u64)
                * self.bytes_per_sector as u64
        }
    }
}

pub fn parse_layout(head: &[u8]) -> Result<FatLayout, String> {
    if head.len() < 512 {
        return Err("boot sector too short".into());
    }
    let bytes_per_sector = u16_le(head, 0x0B).unwrap_or(0) as u32;
    if !(512..=4096).contains(&bytes_per_sector) || !bytes_per_sector.is_power_of_two() {
        return Err(format!("implausible bytes-per-sector: {bytes_per_sector}"));
    }
    let is_exfat = &head[3..11] == b"EXFAT   ";
    if is_exfat {
        let fat_offset = u32_le(head, 0x50).unwrap_or(0);
        let fat_length = u32_le(head, 0x54).unwrap_or(0);
        return Ok(FatLayout {
            bytes_per_sector,
            sectors_per_cluster: 1u32 << (head[0x6D].min(25) as u32),
            reserved_sectors: fat_offset,
            fat_count: head[0x6E].max(1) as u32,
            fat_size_sectors: fat_length,
            root_entries: 0,
            root_cluster: u32_le(head, 0x60).unwrap_or(2),
            total_sectors: u64_le_at(head, 0x48),
            is_exfat: true,
            is_fat32: false,
        });
    }

    let sectors_per_cluster = head[0x0D].max(1) as u32;
    let reserved = u16_le(head, 0x0E).unwrap_or(0) as u32;
    let fat_count = head[0x10].max(1) as u32;
    let root_entries = u16_le(head, 0x11).unwrap_or(0) as u32;
    let total16 = u16_le(head, 0x13).unwrap_or(0) as u64;
    let fat16 = u16_le(head, 0x16).unwrap_or(0) as u32;
    let total32 = u32_le(head, 0x20).unwrap_or(0) as u64;
    let fat32 = u32_le(head, 0x24).unwrap_or(0);
    let total_sectors = if total16 != 0 { total16 } else { total32 };
    let fat_size = if fat16 != 0 { fat16 } else { fat32 };
    let root_dir_bytes = root_entries as u64 * 32;
    let data_sectors = total_sectors
        .saturating_sub(reserved as u64)
        .saturating_sub(fat_count as u64 * fat_size as u64)
        .saturating_sub((root_dir_bytes + bytes_per_sector as u64 - 1) / bytes_per_sector as u64);
    let clusters = data_sectors / sectors_per_cluster as u64;
    Ok(FatLayout {
        bytes_per_sector,
        sectors_per_cluster,
        reserved_sectors: reserved,
        fat_count,
        fat_size_sectors: fat_size,
        root_entries,
        root_cluster: u32_le(head, 0x2C).unwrap_or(2),
        total_sectors,
        is_exfat: false,
        is_fat32: clusters >= 65525,
    })
}

fn u64_le_at(b: &[u8], off: usize) -> u64 {
    crate::util::u64_le(b, off).unwrap_or(0)
}

pub struct FatVolume {
    pub file: File,
    pub layout: FatLayout,
    pub fat: Vec<u8>,
    pub heap_sector: u64,
}

impl FatVolume {
    pub fn open(path: &Path) -> Result<FatVolume, String> {
        let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let head = read_at(&mut file, 0, 512).map_err(|e| e.to_string())?;
        let layout = parse_layout(&head)?;
        let heap_sector = if layout.is_exfat {
            u32_le(&head, 0x58).unwrap_or(0) as u64
        } else {
            0
        };
        let fat_bytes = layout.fat_size_sectors as u64 * layout.bytes_per_sector as u64;
        let fat = read_at(
            &mut file,
            layout.reserved_sectors as u64 * layout.bytes_per_sector as u64,
            fat_bytes.min(64 * 1024 * 1024) as usize,
        )
        .map_err(|e| e.to_string())?;
        Ok(FatVolume {
            file,
            layout,
            fat,
            heap_sector,
        })
    }

    fn cluster_offset(&self, cluster: u32) -> u64 {
        let csize = self.layout.sectors_per_cluster as u64;
        let base = if self.layout.is_exfat {
            self.heap_sector
        } else {
            self.layout.data_start_sector()
        };
        (base + (cluster.saturating_sub(2)) as u64 * csize) * self.layout.bytes_per_sector as u64
    }

    /// Returns the next cluster in a chain, or None at end-of-chain / bad value.
    fn next_cluster(&self, cluster: u32) -> Option<u32> {
        if self.layout.is_exfat {
            let off = cluster as usize * 4;
            let value = u32_le(&self.fat, off)?;
            if value >= 0xFFFFFFF7 {
                None
            } else if value >= 0xFFFFFFF8 || value < 2 {
                None
            } else {
                Some(value)
            }
        } else if self.layout.is_fat32 {
            let off = cluster as usize * 4;
            let value = u32_le(&self.fat, off)? & 0x0FFF_FFFF;
            if value >= 0x0FFF_FFF7 {
                None
            } else if value < 2 {
                None
            } else {
                Some(value)
            }
        } else {
            let off = cluster as usize * 2;
            let value = u16_le(&self.fat, off)?;
            if value >= 0xFFF7 {
                None
            } else if value < 2 {
                None
            } else {
                Some(value as u32)
            }
        }
    }

    fn read_chain(&mut self, start: u32, max_clusters: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cluster = start;
        let mut seen = std::collections::HashSet::new();
        let cluster_size = self.layout.cluster_size() as usize;
        for _ in 0..max_clusters {
            if cluster < 2 || !seen.insert(cluster) {
                break;
            }
            let offset = self.cluster_offset(cluster);
            match read_at(&mut self.file, offset, cluster_size) {
                Ok(chunk) if !chunk.is_empty() => out.extend_from_slice(&chunk),
                _ => break,
            }
            match self.next_cluster(cluster) {
                Some(next) => cluster = next,
                None => break,
            }
        }
        out
    }

    fn read_file_bytes(&mut self, start: u32, size: u64) -> Vec<u8> {
        let mut data = self.read_chain(start, 65536);
        data.truncate(size.min(data.len() as u64) as usize);
        data
    }

    /// Enumerates deleted FILE entries in the volume root and subdirectories.
    pub fn scan_deleted(&mut self, limit: usize) -> Result<Vec<Candidate>, String> {
        let mut candidates = Vec::new();
        let mut visited = std::collections::HashSet::new();
        let root_cluster = self.layout.root_cluster;
        if self.layout.is_fat32 || self.layout.is_exfat {
            self.walk_directory(root_cluster, "", &mut visited, &mut candidates, limit)?;
        } else {
            // Fixed-size root directory region for FAT12/16.
            let start = (self.layout.reserved_sectors as u64
                + self.layout.fat_count as u64 * self.layout.fat_size_sectors as u64)
                * self.layout.bytes_per_sector as u64;
            let len = self.layout.root_entries as u64 * 32;
            let bytes = read_at(&mut self.file, start, len as usize).map_err(|e| e.to_string())?;
            self.parse_dir_entries(&bytes, start, "", &mut visited, &mut candidates, limit)?;
        }
        Ok(candidates)
    }

    fn walk_directory(
        &mut self,
        cluster: u32,
        prefix: &str,
        visited: &mut std::collections::HashSet<u32>,
        out: &mut Vec<Candidate>,
        limit: usize,
    ) -> Result<(), String> {
        if out.len() >= limit || !visited.insert(cluster) || visited.len() > 4096 {
            return Ok(());
        }
        let offset = self.cluster_offset(cluster);
        let size = self.layout.cluster_size() as usize;
        let bytes = read_at(&mut self.file, offset, size).map_err(|e| e.to_string())?;
        self.parse_dir_entries(&bytes, offset, prefix, visited, out, limit)
    }

    fn parse_dir_entries(
        &mut self,
        bytes: &[u8],
        base_offset: u64,
        prefix: &str,
        visited: &mut std::collections::HashSet<u32>,
        out: &mut Vec<Candidate>,
        limit: usize,
    ) -> Result<(), String> {
        let mut lfn = String::new();
        let mut subdirs: Vec<(u32, String)> = Vec::new();
        for (index, chunk) in bytes.chunks(32).enumerate() {
            if chunk.len() < 32 || out.len() >= limit {
                break;
            }
            let first = chunk[0];
            if first == 0x00 {
                break; // end of directory
            }
            let attr = chunk[11];
            if attr == 0x0F {
                // Long file name fragment (FAT only).
                if !self.layout.is_exfat {
                    let part = &chunk[1..27];
                    let piece = utf16le_to_string(part);
                    lfn = format!("{}{}", piece.trim_end_matches('\u{ffff}'), lfn);
                }
                continue;
            }
            if attr & 0x08 != 0 && attr & 0x10 == 0 {
                continue; // volume label
            }

            let deleted = if self.layout.is_exfat {
                first == 0x05
            } else {
                first == 0xE5
            };
            let is_dir = attr & 0x10 != 0;

            let (start_cluster, size) = if self.layout.is_exfat {
                // exFAT stream extension entry precedes the file entry.
                let mut start = u32_le(chunk, 20).unwrap_or(0);
                let mut size = crate::util::u64_le(chunk, 8).unwrap_or(0);
                if attr & 0x02 == 0 {
                    // File entry: valid stream extension is the previous entry.
                    let prev_off = base_offset + ((index as u64).saturating_sub(1)) * 32;
                    if let Ok(prev) = read_at(&mut self.file, prev_off, 32) {
                        if prev.len() == 32 && prev[0] == 0xC0 {
                            start = u32_le(&prev, 20).unwrap_or(start);
                            size = crate::util::u64_le(&prev, 8).unwrap_or(size);
                        }
                    }
                }
                (start, size)
            } else if !self.layout.is_fat32 {
                (u16_le(chunk, 26).unwrap_or(0) as u32, u32_le(chunk, 28).unwrap_or(0) as u64)
            } else {
                (
                    (u16_le(chunk, 20).unwrap_or(0) as u32) | ((u16_le(chunk, 26).unwrap_or(0) as u32) << 16),
                    u32_le(chunk, 28).unwrap_or(0) as u64,
                )
            };

            let raw_name = if self.layout.is_exfat {
                let len = chunk[1].min(15) as usize;
                utf16le_to_string(&chunk[2..2 + len * 2])
            } else if !lfn.is_empty() {
                std::mem::take(&mut lfn)
            } else {
                short_fat_name(chunk)
            };
            lfn.clear();

            let full_name = if prefix.is_empty() {
                raw_name.clone()
            } else {
                format!("{}/{}", prefix, raw_name)
            };

            if deleted {
                if is_dir {
                    continue;
                }
                if start_cluster >= 2 {
                    out.push(Candidate {
                        id: format!("fat-{:x}", base_offset + index as u64 * 32),
                        name: full_name.clone(),
                        format: crate::signatures::Format::from_extension(
                            Path::new(&raw_name)
                                .extension()
                                .map(|e| e.to_string_lossy().to_string())
                                .unwrap_or_default()
                                .as_str(),
                        )
                        .name()
                        .to_string(),
                        offset: self.cluster_offset(start_cluster),
                        length: size,
                        source: "fat-directory".into(),
                        method: "deleted-directory-entry".into(),
                        confidence: 0.75,
                        notes: vec![format!(
                            "deleted {}|FAT entry still points at cluster {}",
                            if self.layout.is_exfat { "exFAT entry" } else { "FAT entry" },
                            start_cluster
                        )],
                        metadata: vec![
                            ("cluster".into(), start_cluster.to_string()),
                            ("directoryEntryOffset".into(), (base_offset + index as u64 * 32).to_string()),
                        ],
                        valid: true,
                    });
                }
            } else if is_dir && start_cluster >= 2 {
                subdirs.push((start_cluster, full_name));
            }
        }

        for (cluster, name) in subdirs {
            self.walk_directory(cluster, &name, visited, out, limit)?;
        }
        Ok(())
    }

    /// Extracts a deleted entry's content by whatever cluster chain is still
    /// present, stopping at the first cluster that no longer belongs to it.
    pub fn extract(&mut self, candidate: &Candidate, destination_dir: &Path) -> Result<(std::path::PathBuf, u64), String> {
        let cluster = candidate
            .metadata
            .iter()
            .find(|(k, _)| k == "cluster")
            .and_then(|(_, v)| v.parse::<u32>().ok())
            .ok_or_else(|| "candidate has no cluster reference".to_string())?;
        let data = self.read_file_bytes(cluster, candidate.length);
        std::fs::create_dir_all(destination_dir).map_err(|e| e.to_string())?;
        let name = crate::util::sanitize_name(&candidate.name);
        let path = unique_path(destination_dir, &name);
        let mut file = File::create(&path).map_err(|e| format!("create {}: {e}", path.display()))?;
        file.write_all(&data).map_err(|e| e.to_string())?;
        let len = data.len() as u64;
        Ok((path, len))
    }
}

fn short_fat_name(entry: &[u8]) -> String {
    let mut base = String::new();
    for &b in &entry[0..8] {
        if b == b' ' || b == 0 {
            break;
        }
        base.push((b as char).to_ascii_lowercase());
    }
    let mut ext = String::new();
    for &b in &entry[8..11] {
        if b == b' ' || b == 0 {
            break;
        }
        ext.push((b as char).to_ascii_lowercase());
    }
    if ext.is_empty() {
        base
    } else {
        format!("{}.{}", base, ext)
    }
}
