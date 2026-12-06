//! DATARESCUE core engine library.
//!
//! Modules map one-to-one onto the platform's engines so the architecture is
//! auditable: each engine is a self-contained unit with tests, and the CLI, the
//! HTTP API for the desktop UI and the reports all consume the same types.

pub mod backup;
pub mod carve;
pub mod corruption;
pub mod dra;
pub mod ext4;
pub mod fat;
pub mod filesystem;
pub mod forensics;
pub mod hash;
pub mod inspect;
pub mod integrity;
pub mod intelligence;
pub mod json;
pub mod model;
pub mod ntfs;
pub mod reconstruct;
pub mod report;
pub mod security;
pub mod signatures;
pub mod sqlite;
pub mod storage;
pub mod store;
pub mod util;
pub mod validate;
pub mod verify;

/// Platform version, surfaced by `datarescue version` and every report.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PRODUCT: &str = "DATARESCUE";
pub const SLOGAN: &str = "Recover. Reconstruct. Verify. Protect.";

/// Formats for which a structural reconstruction strategy exists in this build.
pub fn reconstruct_available(format: signatures::Format) -> bool {
    matches!(
        format,
        signatures::Format::Pdf
            | signatures::Format::Png
            | signatures::Format::Jpeg
            | signatures::Format::Zip
            | signatures::Format::Docx
            | signatures::Format::Mp4
            | signatures::Format::Mp3
            | signatures::Format::Sqlite
            | signatures::Format::Gif
            | signatures::Format::Txt
    )
}
