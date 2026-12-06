//! ENGINE 02 — Filesystem Analysis.
//!
//! Parses on-disk structures read-only: NTFS, FAT12/16/32, exFAT and ext2/3/4.
//! Every diagnosis is tied to a concrete byte-level observation so the user can
//! audit the conclusion.

use crate::model::{Finding, FilesystemReport, Geometry};
use crate::storage::Source;
use crate::util::{read_at, u16_le, u32_le, u64_le, utf16le_to_string};

pub fn analyze(source: &Source) -> Result<FilesystemReport, String> {
    let mut file = source.read_only_file()?;
    let head = read_at(&mut file, 0, 4096).map_err(|e| e.to_string())?;
    if head.len() < 512 {
        return Err(format!(
            "source is only {} bytes; no filesystem structures present",
            head.len()
        ));
    }

    if &head[3..11] == b"NTFS    " {
        return Ok(parse_ntfs(&head, source));
    }
    if &head[3..11] == b"EXFAT   " {
        return Ok(parse_exfat(&head, source));
    }
    let fat_label_at = |offset: usize| -> bool {
        head.len() >= offset + 8
            && matches!(
                &head[offset..offset + 8],
                b"FAT12   " | b"FAT16   " | b"FAT32   "
            )
    };
    let boot_signature = head.len() >= 512 && head[510] == 0x55 && head[511] == 0xAA;
    if boot_signature && (fat_label_at(54) || fat_label_at(82)) {
        return Ok(parse_fat(&head, source));
    }
    // ext2/3/4 superblock lives at byte 1024 and carries magic 0xEF53.
    let sb = read_at(&mut file, 1024, 1024).map_err(|e| e.to_string())?;
    if sb.len() >= 0x60 && u16_le(&sb, 0x38) == Some(0xEF53) {
        return Ok(parse_ext(&sb, source));
    }

    Err(format!(
        "unrecognised filesystem signature (first bytes: {:02x?})",
        &head[..head.len().min(16)]
    ))
}

fn parse_ntfs(head: &[u8], source: &Source) -> FilesystemReport {
    let mut findings = Vec::new();
    let bytes_per_sector = u16_le(head, 0x0B).unwrap_or(0) as u32;
    let sectors_per_cluster = head[0x0D] as u32;
    let total_sectors = u64_le(head, 0x28).unwrap_or(0);
    let mft_lcn = u64_le(head, 0x30).unwrap_or(0);
    let mft_mirror_lcn = u64_le(head, 0x38).unwrap_or(0);
    let record_code = head[0x40] as i8;
    let version = format!("{}.{}", head[0x48], head[0x49]);

    if !(512..=4096).contains(&bytes_per_sector) || !bytes_per_sector.is_power_of_two() {
        findings.push(Finding::critical(
            "FS_NTFS_SECTOR",
            "NTFS boot sector declares an implausible sector size",
            format!("bytes/sector field = {bytes_per_sector} (offset 0x0B)"),
        ));
    }
    if sectors_per_cluster == 0 || !sectors_per_cluster.is_power_of_two() || sectors_per_cluster > 128 {
        findings.push(Finding::critical(
            "FS_NTFS_CLUSTER",
            "NTFS boot sector declares an implausible cluster factor",
            format!("sectors/cluster field = {sectors_per_cluster} (offset 0x0D)"),
        ));
    }
    if mft_lcn == 0 || mft_lcn >= total_sectors {
        findings.push(Finding::critical(
            "FS_NTFS_MFT",
            "$MFT location is outside the volume",
            format!("$MFT LCN = {mft_lcn}, volume sectors = {total_sectors}"),
        ));
    }
    if mft_mirror_lcn >= total_sectors && total_sectors > 0 {
        findings.push(Finding::warning(
            "FS_NTFS_MFTMIRR",
            "$MFTMirr location is outside the volume",
            format!("$MFTMirr LCN = {mft_mirror_lcn}, volume sectors = {total_sectors}"),
        ));
    }
    let cluster_size = bytes_per_sector.saturating_mul(sectors_per_cluster);
    let declared_bytes = bytes_per_sector as u64 * total_sectors;
    if source.size > 0 && !source.is_device {
        if declared_bytes > source.size + cluster_size as u64 {
            findings.push(Finding::warning(
                "FS_TRUNCATED",
                "Image is smaller than the volume it describes",
                format!(
                    "boot sector declares {} bytes but the image is {} bytes — the image is truncated or partial; recovery must not assume the tail exists",
                    declared_bytes, source.size
                ),
            ));
        } else if source.size > declared_bytes + (1 << 20) {
            findings.push(Finding::info(
                "FS_TRAILING",
                "Image is larger than the declared volume",
                format!(
                    "boot sector declares {} bytes, image has {} bytes; trailing data may belong to a previous filesystem layout",
                    declared_bytes, source.size
                ),
            ));
        }
    }
    if record_code != -10 && record_code != -9 && record_code != -11 {
        findings.push(Finding::warning(
            "FS_NTFS_RECORD",
            "Unusual MFT record size encoding",
            format!("clusters-per-file-record = {record_code} (offset 0x40)"),
        ));
    }

    let label = read_boot_label(head, 0x47);
    FilesystemReport {
        kind: "ntfs".into(),
        version,
        label,
        geometry: Geometry {
            bytes_per_sector,
            sectors_per_cluster,
            cluster_size,
            total_sectors,
            total_bytes: declared_bytes,
        },
        findings,
        source: source.display.clone(),
        read_only: true,
    }
}

fn parse_fat(head: &[u8], source: &Source) -> FilesystemReport {
    let mut findings = Vec::new();
    let bytes_per_sector = u16_le(head, 0x0B).unwrap_or(0) as u32;
    let sectors_per_cluster = head[0x0D] as u32;
    let reserved = u16_le(head, 0x0E).unwrap_or(0) as u32;
    let fat_count = head[0x10] as u32;
    let root_entries = u16_le(head, 0x11).unwrap_or(0) as u32;
    let total16 = u16_le(head, 0x13).unwrap_or(0) as u64;
    let total32 = u32_le(head, 0x20).unwrap_or(0) as u64;
    let fat16_size = u16_le(head, 0x16).unwrap_or(0) as u64;
    let fat32_size = u32_le(head, 0x24).unwrap_or(0) as u64;
    let total_sectors = if total16 != 0 { total16 } else { total32 };
    let fat_sectors = if fat16_size != 0 { fat16_size } else { fat32_size };

    let root_dir_sectors = ((root_entries * 32) + (bytes_per_sector.max(1) - 1)) / bytes_per_sector.max(1);
    let data_sectors = total_sectors
        .saturating_sub(reserved as u64)
        .saturating_sub((fat_count as u64) * fat_sectors)
        .saturating_sub(root_dir_sectors as u64);
    let cluster_count = if sectors_per_cluster == 0 {
        0
    } else {
        data_sectors / sectors_per_cluster as u64
    };

    let label = {
        let raw = &head[0x47..0x47 + 11];
        crate::util::printable(raw).trim().to_string()
    };

    let kind = if cluster_count < 4085 {
        "fat12"
    } else if cluster_count < 65525 {
        "fat16"
    } else {
        "fat32"
    };

    if !(512..=4096).contains(&bytes_per_sector) || !bytes_per_sector.is_power_of_two() {
        findings.push(Finding::critical(
            "FS_FAT_SECTOR",
            "FAT boot sector declares an implausible sector size",
            format!("bytes/sector = {bytes_per_sector} (offset 0x0B)"),
        ));
    }
    if sectors_per_cluster == 0 || !sectors_per_cluster.is_power_of_two() {
        findings.push(Finding::critical(
            "FS_FAT_CLUSTER",
            "FAT boot sector declares an implausible cluster size",
            format!("sectors/cluster = {sectors_per_cluster} (offset 0x0D)"),
        ));
    }
    if fat_count == 0 {
        findings.push(Finding::critical(
            "FS_FAT_NOFAT",
            "Boot sector declares no FAT copies",
            "number of FATs = 0 (offset 0x10)".to_string(),
        ));
    }
    if kind == "fat32" && fat32_size == 0 {
        findings.push(Finding::warning(
            "FS_FAT_SIZE",
            "Cluster count implies FAT32 but the FAT32 size field is zero",
            format!("data sectors = {data_sectors}, clusters = {cluster_count}"),
        ));
    }
    if source.size > 0 && !source.is_device {
        let declared = bytes_per_sector as u64 * total_sectors;
        if declared > source.size + (sectors_per_cluster as u64 * bytes_per_sector as u64) {
            findings.push(Finding::warning(
                "FS_TRUNCATED",
                "Image is smaller than the described volume",
                format!("declared {declared} bytes, image {} bytes", source.size),
            ));
        }
    }
    // A second FAT copy that differs from the first is a classic sign of a
    // half-written filesystem; we only verify that the copy exists.
    if fat_count >= 2 {
        let second_fat_sector = reserved as u64 + fat_sectors;
        findings.push(Finding::info(
            "FS_FAT_COPIES",
            "Multiple FAT copies present",
            format!(
                "primary FAT at sector {reserved}, secondary at sector {second_fat_sector} ({fat_count} copies total)"
            ),
        ));
    }

    FilesystemReport {
        kind: kind.to_string(),
        version: kind.to_uppercase(),
        label,
        geometry: Geometry {
            bytes_per_sector,
            sectors_per_cluster,
            cluster_size: bytes_per_sector.saturating_mul(sectors_per_cluster),
            total_sectors,
            total_bytes: bytes_per_sector as u64 * total_sectors,
        },
        findings,
        source: source.display.clone(),
        read_only: true,
    }
}

fn parse_exfat(head: &[u8], source: &Source) -> FilesystemReport {
    let mut findings = Vec::new();
    let volume_length = u64_le(head, 0x48).unwrap_or(0);
    let fat_offset = u32_le(head, 0x50).unwrap_or(0);
    let fat_length = u32_le(head, 0x54).unwrap_or(0);
    let cluster_heap_offset = u32_le(head, 0x58).unwrap_or(0);
    let cluster_count = u32_le(head, 0x5C).unwrap_or(0);
    let root_cluster = u32_le(head, 0x60).unwrap_or(0);
    let sector_shift = head[0x6C];
    let cluster_shift = head[0x6D];
    let fat_count = head[0x6E];
    let percent_in_use = head[0x70];

    let bytes_per_sector = 1u32 << (sector_shift.min(12) as u32);
    let sectors_per_cluster = 1u32 << (cluster_shift.min(25) as u32);
    let version = format!("{}.{}", head[0x69], head[0x68]);

    if fat_offset < 24 {
        findings.push(Finding::warning(
            "FS_EXFAT_FAT",
            "exFAT FAT region overlaps the boot region",
            format!("FAT offset = {fat_offset} sectors"),
        ));
    }
    if cluster_heap_offset <= fat_offset + fat_length {
        findings.push(Finding::warning(
            "FS_EXFAT_HEAP",
            "exFAT cluster heap offset does not follow the FAT region",
            format!(
                "heap offset {cluster_heap_offset} <= FAT end {}",
                fat_offset + fat_length
            ),
        ));
    }
    if root_cluster < 2 || root_cluster > cluster_count + 1 {
        findings.push(Finding::critical(
            "FS_EXFAT_ROOT",
            "Root directory cluster is outside the cluster heap",
            format!("root cluster = {root_cluster}, cluster count = {cluster_count}"),
        ));
    }
    if fat_count == 0 {
        findings.push(Finding::warning(
            "FS_EXFAT_NOFAT",
            "exFAT volume declares zero FATs",
            "numberOfFats = 0 (offset 0x6E)".to_string(),
        ));
    }
    if source.size > 0 && !source.is_device {
        let declared = volume_length.saturating_mul(bytes_per_sector as u64);
        if declared > source.size + 1024 * 1024 {
            findings.push(Finding::warning(
                "FS_TRUNCATED",
                "Image is smaller than the described volume",
                format!("declared {declared} bytes, image {} bytes", source.size),
            ));
        }
    }

    let label = {
        let mut file = match source.read_only_file() {
            Ok(f) => f,
            Err(_) => {
                return FilesystemReport {
                    kind: "exfat".into(),
                    version,
                    label: String::new(),
                    geometry: Geometry::default(),
                    findings,
                    source: source.display.clone(),
                    read_only: true,
                }
            }
        };
        read_exfat_label(&mut file, cluster_heap_offset as u64, sectors_per_cluster as u64, bytes_per_sector as u64, root_cluster, fat_offset as u64, fat_length as u64)
            .unwrap_or_default()
    };
    let _ = utf16le_to_string;

    FilesystemReport {
        kind: "exfat".into(),
        version,
        label,
        geometry: Geometry {
            bytes_per_sector,
            sectors_per_cluster,
            cluster_size: bytes_per_sector * sectors_per_cluster,
            total_sectors: volume_length,
            total_bytes: volume_length * bytes_per_sector as u64,
        },
        findings,
        source: source.display.clone(),
        read_only: true,
    }
}

fn read_exfat_label(
    file: &mut std::fs::File,
    heap_offset: u64,
    sectors_per_cluster: u64,
    bytes_per_sector: u64,
    root_cluster: u32,
    fat_offset: u64,
    fat_length: u64,
) -> Option<String> {
    if root_cluster < 2 {
        return None;
    }
    let cluster_size = sectors_per_cluster * bytes_per_sector;
    let byte_offset = (heap_offset + (root_cluster as u64 - 2) * sectors_per_cluster) * bytes_per_sector;
    let dir = read_at(file, byte_offset, cluster_size as usize).ok()?;
    let _ = (fat_offset, fat_length);
    for chunk in dir.chunks(32) {
        if chunk.len() < 32 {
            break;
        }
        // 0x83 = volume label directory entry.
        if chunk[0] == 0x83 {
            let len = chunk[1].min(11) as usize;
            let name = &chunk[2..2 + len * 2];
            return Some(utf16le_to_string(name));
        }
    }
    None
}

fn parse_ext(sb: &[u8], source: &Source) -> FilesystemReport {
    let mut findings = Vec::new();
    let inode_count = u32_le(sb, 0x00).unwrap_or(0);
    let blocks_lo = u32_le(sb, 0x04).unwrap_or(0) as u64;
    let log_block_size = u32_le(sb, 0x18).unwrap_or(0);
    let blocks_per_group = u32_le(sb, 0x20).unwrap_or(0);
    let inodes_per_group = u32_le(sb, 0x28).unwrap_or(0);
    let state = u16_le(sb, 0x3A).unwrap_or(0);
    let inode_size = u16_le(sb, 0x58).unwrap_or(128) as u32;
    let feature_compat = u32_le(sb, 0x5C).unwrap_or(0);
    let feature_incompat = u32_le(sb, 0x60).unwrap_or(0);
    let feature_ro_compat = u32_le(sb, 0x64).unwrap_or(0);
    let blocks_hi = u32_le(sb, 0x150).unwrap_or(0) as u64;
    let blocks = blocks_lo | (blocks_hi << 32);
    let block_size = 1024u32 << log_block_size.min(6);
    let is_ext4 = feature_incompat & 0x40 != 0; // EXTENTS
    let is_64bit = feature_incompat & 0x80 != 0;

    let version = format!(
        "ext{}{}",
        if is_ext4 { "4" } else { "2/3" },
        if is_64bit { " (64bit)" } else { "" }
    );

    let label = {
        let raw = &sb[0x78..0x78 + 16];
        crate::util::printable(raw).trim().to_string()
    };

    if state & 0x1 == 0 {
        findings.push(Finding::warning(
            "FS_EXT_CLEAN",
            "Filesystem was not cleanly unmounted",
            format!("s_state = 0x{state:04x} (clean bit not set)"),
        ));
    }
    if state & 0x2 != 0 {
        findings.push(Finding::critical(
            "FS_EXT_ERRORS",
            "Filesystem was marked as containing errors",
            format!("s_state = 0x{state:04x} (error bit set)"),
        ));
    }
    if !inode_size.is_power_of_two() || !(128..=1024).contains(&inode_size) {
        findings.push(Finding::warning(
            "FS_EXT_INODE",
            "Unusual inode size",
            format!("s_inode_size = {inode_size}"),
        ));
    }
    if blocks == 0 || blocks_per_group == 0 || inodes_per_group == 0 {
        findings.push(Finding::critical(
            "FS_EXT_CORE",
            "Core superblock geometry fields are zero",
            format!(
                "blocks = {blocks}, blocks/group = {blocks_per_group}, inodes/group = {inodes_per_group}"
            ),
        ));
    }
    let declared = blocks.saturating_mul(block_size as u64);
    if source.size > 0 && !source.is_device && declared > source.size + block_size as u64 {
        findings.push(Finding::warning(
            "FS_TRUNCATED",
            "Image is smaller than the described filesystem",
            format!("declared {declared} bytes, image {} bytes", source.size),
        ));
    }
    findings.push(Finding::info(
        "FS_EXT_FEATURES",
        "Filesystem feature flags recorded",
        format!(
            "compat = 0x{feature_compat:08x}, incompat = 0x{feature_incompat:08x}, ro_compat = 0x{feature_ro_compat:08x}"
        ),
    ));

    FilesystemReport {
        kind: "ext".into(),
        version,
        label,
        geometry: Geometry {
            bytes_per_sector: block_size,
            sectors_per_cluster: 1,
            cluster_size: block_size,
            total_sectors: blocks,
            total_bytes: declared,
        },
        findings,
        source: source.display.clone(),
        read_only: true,
    }
}

fn read_boot_label(head: &[u8], offset: usize) -> String {
    if head.len() < offset + 11 {
        return String::new();
    }
    crate::util::printable(&head[offset..offset + 11])
        .trim()
        .to_string()
}
