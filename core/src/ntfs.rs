//! NTFS `$MFT` parsing for deleted-record recovery.
//!
//! Reads the Master File Table directly, applies the update-sequence fixup,
//! walks attributes, extracts `$FILE_NAME` metadata and the `$DATA` runlist of
//! records that are no longer in use, and copies their clusters out read-only.

use crate::model::Candidate;
use crate::util::{read_at, u16_le, u32_le, u64_le, unique_path, utf16le_to_string};
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub struct NtfsVolume {
    pub file: File,
    pub bytes_per_sector: u32,
    pub cluster_size: u64,
    pub record_size: usize,
    pub mft_offset: u64,
    pub total_bytes: u64,
}

struct Attribute {
    kind: u32,
    non_resident: bool,
    value: Vec<u8>,
    runlist: Vec<(u64, u64)>, // (lcn, cluster count)
    real_size: u64,
}

struct Record {
    in_use: bool,
    record_number: u64,
    file_name: String,
    data_size: u64,
    runs: Vec<(u64, u64)>,
    resident_data: Vec<u8>,
    mtime: u64,
    is_directory: bool,
}

impl NtfsVolume {
    pub fn open(path: &Path) -> Result<NtfsVolume, String> {
        let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let head = read_at(&mut file, 0, 512).map_err(|e| e.to_string())?;
        if head.len() < 512 || &head[3..11] != b"NTFS    " {
            return Err("not an NTFS volume".into());
        }
        let bytes_per_sector = u16_le(&head, 0x0B).ok_or("bad boot sector")? as u32;
        let sectors_per_cluster = head[0x0D].max(1) as u32;
        let cluster_size = bytes_per_sector as u64 * sectors_per_cluster as u64;
        let record_code = head[0x40] as i8;
        let record_size = if record_code < 0 {
            1usize << ((-record_code) as u32)
        } else {
            record_code as usize * cluster_size as usize
        };
        let mft_lcn = u64_le(&head, 0x30).ok_or("missing $MFT LCN")?;
        let total_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        Ok(NtfsVolume {
            file,
            bytes_per_sector,
            cluster_size,
            record_size: record_size.clamp(256, 65536),
            mft_offset: mft_lcn * cluster_size,
            total_bytes,
        })
    }

    fn apply_fixup(&self, record: &mut [u8]) -> bool {
        if record.len() < 48 || &record[0..4] != b"FILE" {
            return false;
        }
        let usa_offset = match u16_le(record, 0x04) {
            Some(v) => v as usize,
            None => return false,
        };
        let usa_count = match u16_le(record, 0x06) {
            Some(v) => v as usize,
            None => return false,
        };
        if usa_count == 0 || usa_offset + usa_count * 2 > record.len() {
            return false;
        }
        let sector_size = record.len() / usa_count.max(1);
        if sector_size == 0 {
            return false;
        }
        let marker = [record[usa_offset], record[usa_offset + 1]];
        for i in 1..usa_count {
            let end = i * sector_size;
            if end > record.len() || end < 2 {
                return false;
            }
            if record[end - 2] != marker[0] || record[end - 1] != marker[1] {
                return false; // torn write: record is structurally unreliable
            }
            let src = usa_offset + i * 2;
            if src + 1 >= record.len() {
                return false;
            }
            record[end - 2] = record[src];
            record[end - 1] = record[src + 1];
        }
        true
    }

    fn parse_attributes(&self, record: &[u8]) -> Vec<Attribute> {
        let mut attrs = Vec::new();
        let first = match u16_le(record, 0x14) {
            Some(v) => v as usize,
            None => return attrs,
        };
        let used = u32_le(record, 0x18).unwrap_or(record.len() as u32) as usize;
        let end = used.min(record.len());
        let mut pos = first;
        while pos + 8 <= end {
            let kind = u32_le(record, pos).unwrap_or(0);
            if kind == 0xFFFF_FFFF {
                break;
            }
            let len = u32_le(record, pos + 4).unwrap_or(0) as usize;
            if len < 24 || pos + len > end {
                break;
            }
            let non_resident = record[pos + 8] == 1;
            let attr = if non_resident {
                let run_off = u16_le(record, pos + 32).unwrap_or(0) as usize;
                let real_size = u64_le(record, pos + 48).unwrap_or(0);
                let runs = if run_off > 0 && pos + run_off < pos + len {
                    decode_runlist(&record[pos + run_off..pos + len])
                } else {
                    Vec::new()
                };
                Attribute {
                    kind,
                    non_resident: true,
                    value: Vec::new(),
                    runlist: runs,
                    real_size,
                }
            } else {
                let value_len = u32_le(record, pos + 16).unwrap_or(0) as usize;
                let value_off = u16_le(record, pos + 20).unwrap_or(0) as usize;
                let usable = value_len.min(len.saturating_sub(value_off));
                let value = if pos + value_off + usable <= record.len() {
                    record[pos + value_off..pos + value_off + usable].to_vec()
                } else {
                    Vec::new()
                };
                Attribute {
                    kind,
                    non_resident: false,
                    value,
                    runlist: Vec::new(),
                    real_size: value_len as u64,
                }
            };
            attrs.push(attr);
            pos += len;
        }
        attrs
    }

    fn parse_record(&self, index: u64, raw: &[u8]) -> Option<Record> {
        let mut record = raw.to_vec();
        if !self.apply_fixup(&mut record) {
            return None;
        }
        let flags = u16_le(&record, 0x16).unwrap_or(0);
        let attrs = self.parse_attributes(&record);
        let mut file_name = String::new();
        let mut runs = Vec::new();
        let mut data_size = 0u64;
        let mut resident_data = Vec::new();
        let mut mtime = 0u64;
        let mut is_directory = flags & 0x2 != 0;

        for attr in &attrs {
            match attr.kind {
                0x30 => {
                    if attr.value.len() >= 66 {
                        let name_len = attr.value[64] as usize;
                        let name_bytes = &attr.value[66..(66 + name_len * 2).min(attr.value.len())];
                        if file_name.is_empty() {
                            file_name = utf16le_to_string(name_bytes);
                            mtime = u64_le(&attr.value, 16).unwrap_or(0);
                            let attr_flags = u32_le(&attr.value, 56).unwrap_or(0);
                            if attr_flags & 0x1000_0000 != 0 {
                                is_directory = true;
                            }
                        }
                    }
                }
                0x80 => {
                    if attr.non_resident {
                        if runs.is_empty() {
                            runs = attr.runlist.clone();
                            data_size = attr.real_size;
                        }
                    } else if resident_data.is_empty() {
                        resident_data = attr.value.clone();
                        data_size = attr.value.len() as u64;
                    }
                }
                _ => {}
            }
        }

        Some(Record {
            in_use: flags & 0x1 != 0,
            record_number: index,
            file_name,
            data_size,
            runs,
            resident_data,
            mtime,
            is_directory,
        })
    }

    /// Scans the MFT for records that are no longer allocated but still carry a
    /// name and recoverable data runs.
    pub fn scan_deleted(&mut self, limit: usize) -> Result<Vec<Candidate>, String> {
        let mut out = Vec::new();
        let mut index = 0u64;
        let mut consecutive_bad = 0;
        let record_size = self.record_size as u64;
        let max_records = if self.total_bytes > 0 {
            (self.total_bytes.saturating_sub(self.mft_offset) / record_size).min(4_000_000)
        } else {
            65_536
        };
        while index < max_records && out.len() < limit {
            let offset = self.mft_offset + index * record_size;
            let raw = match read_at(&mut self.file, offset, self.record_size) {
                Ok(chunk) if chunk.len() == self.record_size => chunk,
                _ => break,
            };
            if &raw[0..4] != b"FILE" {
                consecutive_bad += 1;
                index += 1;
                if consecutive_bad > 512 {
                    break;
                }
                continue;
            }
            consecutive_bad = 0;
            if let Some(record) = self.parse_record(index, &raw) {
                if !record.in_use && !record.is_directory && record.data_size > 0 && !record.file_name.is_empty() {
                    let recoverable = !record.runs.is_empty() || !record.resident_data.is_empty();
                    if recoverable {
                        let first_lcn = record.runs.first().map(|(lcn, _)| *lcn).unwrap_or(0);
                        let runs_text = record
                            .runs
                            .iter()
                            .map(|(lcn, len)| format!("{lcn}+{len}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        let format = crate::signatures::Format::from_extension(
                            Path::new(&record.file_name)
                                .extension()
                                .map(|e| e.to_string_lossy().to_string())
                                .unwrap_or_default()
                                .as_str(),
                        );
                        out.push(Candidate {
                            id: format!("mft-{:08x}", record.record_number),
                            name: record.file_name.clone(),
                            format: format.name().to_string(),
                            offset: if first_lcn > 0 { first_lcn * self.cluster_size } else { 0 },
                            length: record.data_size,
                            source: "ntfs-mft".into(),
                            method: "unallocated-mft-record".into(),
                            confidence: 0.8,
                            notes: vec![
                                "MFT record is no longer in use but its data runs still reference volume clusters".into(),
                                format!("modified: {}", crate::util::format_utc(record.mtime / 10_000_000)),
                            ],
                            metadata: vec![
                                ("record".into(), record.record_number.to_string()),
                                ("runs".into(), runs_text),
                                ("residentBytes".into(), record.resident_data.len().to_string()),
                            ],
                            valid: true,
                        });
                    }
                }
            }
            index += 1;
        }
        Ok(out)
    }

    /// Copies a deleted record's data out using its runlist.
    pub fn extract(&mut self, candidate: &Candidate, destination_dir: &Path) -> Result<(std::path::PathBuf, u64), String> {
        let mut data = Vec::new();
        if let Some((_, runs_text)) = candidate.metadata.iter().find(|(k, _)| k == "runs") {
            for part in runs_text.split(',') {
                if part.is_empty() {
                    continue;
                }
                let mut pieces = part.split('+');
                let lcn: u64 = pieces.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let count: u64 = pieces.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                if count == 0 {
                    continue;
                }
                let offset = lcn * self.cluster_size;
                let len = (count * self.cluster_size).min(64 * 1024 * 1024);
                if let Ok(chunk) = read_at(&mut self.file, offset, len as usize) {
                    data.extend_from_slice(&chunk);
                }
                if data.len() as u64 >= candidate.length {
                    break;
                }
            }
        }
        if data.is_empty() {
            return Err("no readable runlist data for this record".into());
        }
        data.truncate(candidate.length.min(data.len() as u64) as usize);
        std::fs::create_dir_all(destination_dir).map_err(|e| e.to_string())?;
        let path = unique_path(destination_dir, &crate::util::sanitize_name(&candidate.name));
        let mut file = File::create(&path).map_err(|e| e.to_string())?;
        file.write_all(&data).map_err(|e| e.to_string())?;
        Ok((path, data.len() as u64))
    }
}

fn decode_runlist(bytes: &[u8]) -> Vec<(u64, u64)> {
    let mut runs = Vec::new();
    let mut pos = 0usize;
    let mut current_lcn: i64 = 0;
    while pos < bytes.len() {
        let header = bytes[pos];
        if header == 0 {
            break;
        }
        let len_bytes = (header & 0x0F) as usize;
        let off_bytes = (header >> 4) as usize;
        pos += 1;
        if len_bytes == 0 || pos + len_bytes + off_bytes > bytes.len() {
            break;
        }
        let mut length: u64 = 0;
        for i in 0..len_bytes {
            length |= (bytes[pos + i] as u64) << (8 * i);
        }
        pos += len_bytes;
        let mut delta: i64 = 0;
        for i in 0..off_bytes {
            delta |= (bytes[pos + i] as i64) << (8 * i);
        }
        // Sign-extend the offset.
        if off_bytes > 0 && off_bytes < 8 {
            let sign_bit = 1i64 << (8 * off_bytes - 1);
            if delta & sign_bit != 0 {
                delta -= 1i64 << (8 * off_bytes);
            }
        }
        pos += off_bytes;
        current_lcn += delta;
        if current_lcn < 0 {
            break;
        }
        runs.push((current_lcn as u64, length));
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_runlist() {
        // header 0x21: 1 length byte, 2 offset bytes; len=0x20, offset=0x1000
        let bytes = [0x21u8, 0x20, 0x00, 0x10, 0x21, 0x10, 0x00, 0x10, 0x00];
        let runs = decode_runlist(&bytes);
        assert_eq!(runs, vec![(0x1000, 0x20), (0x2000, 0x10)]);
    }
}
