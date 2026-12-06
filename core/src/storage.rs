//! ENGINE 01 — Storage Discovery.
//!
//! Enumerates volumes without touching them. Windows uses kernel32 directly
//! through a small FFI surface (no crates); other platforms read /proc/mounts.
//! Hardware health is queried only through tools that can report it safely
//! (`smartctl`); otherwise the engine reports health as unavailable instead of
//! inventing a status.

use crate::model::{Device, HealthInfo};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn discover_devices() -> Vec<Device> {
    #[cfg(windows)]
    {
        windows_devices()
    }
    #[cfg(not(windows))]
    {
        unix_devices()
    }
}

#[cfg(windows)]
fn windows_devices() -> Vec<Device> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetVolumeInformationW(
            root: *const u16,
            label: *mut u16,
            label_len: u32,
            serial: *mut u32,
            max_component: *mut u32,
            flags: *mut u32,
            fs_name: *mut u16,
            fs_len: u32,
        ) -> i32;
        fn GetDiskFreeSpaceExW(
            root: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            free_total: *mut u64,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    let mask = unsafe { GetLogicalDrives() };
    let mut devices = Vec::new();
    for letter in 0..26u8 {
        if mask & (1 << letter) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + letter) as char);
        let root_w = wide(&root);
        let drive_type = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        let kind = match drive_type {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "optical",
            6 => "ramdisk",
            _ => "unknown",
        };
        if kind == "network" {
            continue;
        }

        let mut label = [0u16; 128];
        let mut fs_name = [0u16; 64];
        let mut serial: u32 = 0;
        let mut max_component: u32 = 0;
        let mut flags: u32 = 0;
        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                &mut max_component,
                &mut flags,
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            )
        };

        let mut total: u64 = 0;
        let mut free_total: u64 = 0;
        let mut free_to_caller: u64 = 0;
        unsafe {
            GetDiskFreeSpaceExW(
                root_w.as_ptr(),
                &mut free_to_caller,
                &mut total,
                &mut free_total,
            );
        }

        let label_string = if ok != 0 {
            String::from_utf16_lossy(&label[..label.iter().position(|c| *c == 0).unwrap_or(0)])
        } else {
            String::new()
        };
        let filesystem = if ok != 0 {
            String::from_utf16_lossy(
                &fs_name[..fs_name.iter().position(|c| *c == 0).unwrap_or(0)],
            )
        } else {
            String::new()
        };

        let device_path = format!("\\\\.\\{}:", (b'A' + letter) as char);
        let read_only = flags & 0x0008_0000 != 0 || kind == "optical";

        devices.push(Device {
            id: format!("vol:{}", (b'A' + letter) as char),
            name: if label_string.is_empty() {
                format!("Local Disk ({}:)", (b'A' + letter) as char)
            } else {
                format!("{} ({}:)", label_string, (b'A' + letter) as char)
            },
            mount: root.clone(),
            kind: kind.to_string(),
            filesystem: if filesystem.is_empty() {
                "unknown".into()
            } else {
                filesystem
            },
            label: label_string,
            serial,
            total_bytes: total,
            free_bytes: free_total,
            removable: kind == "removable",
            read_only,
            health: probe_health(&device_path),
        });
    }
    devices
}

#[cfg(not(windows))]
fn unix_devices() -> Vec<Device> {
    use crate::util::extension_of;
    let _ = extension_of(Path::new("x"));
    let mut devices = Vec::new();
    if let Ok(raw) = std::fs::read_to_string("/proc/mounts") {
        for line in raw.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 3 {
                continue;
            }
            let dev = parts[0];
            if !dev.starts_with("/dev/") {
                continue;
            }
            let mount = parts[1];
            let fs_kind = parts[2];
            let (total, free) = statvfs_bytes(mount);
            devices.push(Device {
                id: format!("vol:{}", dev),
                name: format!("{} ({})", dev, mount),
                mount: mount.to_string(),
                kind: if dev.starts_with("/dev/sd") || dev.starts_with("/dev/mmc") {
                    "removable".into()
                } else {
                    "fixed".into()
                },
                filesystem: fs_kind.to_string(),
                label: String::new(),
                serial: 0,
                total_bytes: total,
                free_bytes: free,
                removable: dev.starts_with("/dev/sd") || dev.starts_with("/dev/mmc"),
                read_only: parts.get(3).map(|o| o.contains("ro")).unwrap_or(false),
                health: probe_health(dev),
            });
        }
    }
    devices
}

#[cfg(not(windows))]
fn statvfs_bytes(_mount: &str) -> (u64, u64) {
    // Best-effort: df output is portable enough for reporting free space.
    let out = Command::new("df").args(["-k", _mount]).output();
    if let Ok(out) = out {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().nth(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 {
                let total = cols[1].parse::<u64>().unwrap_or(0) * 1024;
                let free = cols[3].parse::<u64>().unwrap_or(0) * 1024;
                return (total, free);
            }
        }
    }
    (0, 0)
}

/// Queries real device health through `smartctl` when the tool exists.
pub fn probe_health(device_path: &str) -> HealthInfo {
    let output = Command::new("smartctl")
        .args(["-H", "-A", "-j", device_path])
        .output();
    match output {
        Ok(out) if out.status.code().is_some() => {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let parsed = crate::json::parse(&text);
            if let Ok(doc) = parsed {
                let passed = doc
                    .get("smart_status")
                    .and_then(|s| s.get("passed"))
                    .and_then(|p| p.as_bool());
                let temp = doc
                    .get("temperature")
                    .and_then(|t| t.get("current"))
                    .and_then(|t| t.as_u64());
                match passed {
                    Some(true) => HealthInfo {
                        status: "healthy".into(),
                        source: "smartctl".into(),
                        detail: match temp {
                            Some(t) => format!("SMART self-assessment passed, {} C", t),
                            None => "SMART self-assessment passed".into(),
                        },
                    },
                    Some(false) => HealthInfo {
                        status: "failing".into(),
                        source: "smartctl".into(),
                        detail: "SMART self-assessment FAILED — stop using this device and image it"
                            .into(),
                    },
                    None => HealthInfo::unknown("smartctl returned no self-assessment verdict"),
                }
            } else {
                HealthInfo::unknown("smartctl output was not parseable JSON")
            }
        }
        _ => HealthInfo::unknown(
            "hardware SMART data unavailable (smartctl not installed or device does not expose it)",
        ),
    }
}

/// A read-only view over the analysed source (image file or device path).
pub struct Source {
    pub path: PathBuf,
    pub display: String,
    pub size: u64,
    pub is_device: bool,
}

impl Source {
    pub fn open(path: &str) -> Result<Source, String> {
        let pb = PathBuf::from(path);
        let is_device = path.starts_with("\\\\.\\") || path.starts_with("/dev/");
        if !is_device && !pb.exists() {
            return Err(format!("source does not exist: {}", path));
        }
        let size = if is_device {
            device_size(&pb)
        } else {
            std::fs::metadata(&pb)
                .map_err(|e| format!("cannot stat {}: {e}", pb.display()))?
                .len()
        };
        Ok(Source {
            path: pb,
            display: path.to_string(),
            size,
            is_device,
        })
    }

    /// Opens the source read-only. Raw devices require elevation on Windows.
    pub fn read_only_file(&self) -> Result<std::fs::File, String> {
        std::fs::OpenOptions::new()
            .read(true)
            .open(&self.path)
            .map_err(|e| {
                if self.is_device {
                    format!(
                        "cannot open raw device {}: {e}. Raw device access needs an elevated shell; \
                         prefer a disk image created with `datarescue devices image`.",
                        self.path.display()
                    )
                } else {
                    format!("cannot open {}: {e}", self.path.display())
                }
            })
    }
}

#[cfg(windows)]
fn device_size(path: &Path) -> u64 {
    // Seek to end works for images; for raw devices fall back to 0 (unknown).
    match std::fs::File::open(path) {
        Ok(mut f) => {
            use std::io::Seek;
            f.seek(std::io::SeekFrom::End(0)).unwrap_or(0)
        }
        Err(_) => 0,
    }
}

#[cfg(not(windows))]
fn device_size(path: &Path) -> u64 {
    match std::fs::File::open(path) {
        Ok(mut f) => {
            use std::io::Seek;
            f.seek(std::io::SeekFrom::End(0)).unwrap_or(0)
        }
        Err(_) => 0,
    }
}

/// Copies a source into a read-only-preserving image with integrity hashing.
/// Physical-media recovery must start from an image, never from the live device.
pub fn create_image(source: &Source, destination: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<crate::json::Json, String> {
    use std::io::{Read, Write};
    let mut input = source.read_only_file()?;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut output = std::fs::File::create(destination).map_err(|e| e.to_string())?;
    let mut hasher = crate::hash::Sha256::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut total: u64 = 0;
    let expected = source.size;
    loop {
        let n = input.read(&mut buf).map_err(|e| format!("read error at {total}: {e}"))?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hasher.update(&buf[..n]);
        total += n as u64;
        progress(total, expected);
    }
    output.flush().map_err(|e| e.to_string())?;
    Ok(crate::json::Json::obj(vec![
        ("image", crate::json::Json::from(destination.to_string_lossy().to_string())),
        ("bytes", crate::json::Json::Uint(total)),
        ("sha256", crate::json::Json::from(crate::hash::to_hex(&hasher.finish()))),
        ("source", crate::json::Json::from(source.display.clone())),
    ]))
}
