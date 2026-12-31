// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MXL (Media eXchange Layer, the EBU (European Broadcasting Union) Dynamic Media Facility) flows for Ward-Beck
//! plugins: a plugin's audio into an MXL flow ([`Writer`]), any MXL flow back into a plugin ([`Reader`]). See
//! docs/MXL-BRIDGE.md.
//!
//! The parts: `writer` (the flow a plugin makes, and the track it comes from), `discovery` (finding flows), `reader`
//! (playing one). What they share is here.
//!
//! Plugins write the open MXL *continuous* layout, the one libmxl and the CBC (Canadian Broadcasting Corporation)
//! tools write and the Audio Tap reads as an external flow:
//!
//! ```text
//! <shared memory>/<domain>/<UUID>.mxl-flow/flow_def.json   NMOS (Networked Media Open Specifications) style flow description
//!                                 data            2,064-byte header: channels 0x88, ring length 0x8C,
//!                                                 writer's absolute head index (unsigned 64-bit) 0xC8
//!                                 channels        planar 32-bit float ring, channel number at number × ring length × 4
//! ```
//!
//! The reader also takes the Tap's own flows (`ring.header`: magic "MXL1", head 8, rate 44, channels 48,
//! length 52; `ring.data` planar 32-bit float).
//!
//! Nothing here allocates or locks on the audio thread: [`Writer::write`] and [`Reader::read`] only copy
//! through memory maps made beforehand.

use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

mod discovery;
mod reader;
mod writer;
#[cfg(test)]
mod tests;

pub use discovery::{find_flow, flow_at, list_flows, FlowInformation, Layout};
pub use reader::{ReadState, Reader, DEFAULT_LATENCY};
pub use writer::{data_header, media_index, relabel, FlowSpecification, Track, Writer, TRACK_FILE};

/// Size of a continuous flow's `data` header.
pub const DATA_HEADER_LENGTH: usize = 2064;
/// Where a continuous flow's writer keeps its absolute head index (unsigned 64-bit, little-endian).
pub const HEAD_INDEX_AT: usize = 0xC8;
/// The Tap's own ring header magic ("MXL1").
pub const TAP_MAGIC: u32 = 0x4D58_4C31;
/// The domain every Ward-Beck plugin writes into.
pub const PLUGINS_DOMAIN: &str = "domain-wbs-plugins";
pub const PLUGINS_DOMAIN_ID: &str = "25030000-9000-4000-8000-000000000000";
pub const PLUGINS_DOMAIN_LABEL: &str = "Ward-Beck Plugins";
/// Ring length in seconds (the Tap's rings are 10 seconds too).
pub const RING_SECONDS: usize = 10;

/// The MXL shared-memory root: `/dev/shm/mxl` on Linux, `<temp>/mxl` elsewhere, `WBS_SHM_BASE` overrides
/// (the same rule as the Audio Tap's shared memory base).
///
/// Every user of a machine may make `/dev/shm/mxl` first, and fill it with symbolic links. So the folder is used
/// only when it is private ([`is_private_folder`]); else this user has its own, `mxl-<user number>` beside it.
pub fn shared_memory_base() -> PathBuf {
    if let Ok(overridden_base) = std::env::var("WBS_SHM_BASE") {
        return PathBuf::from(overridden_base);
    }
    if cfg!(target_os = "linux") {
        private_base(Path::new("/dev/shm/mxl"))
    } else {
        private_base(&std::env::temp_dir().join("mxl"))
    }
}

/// `shared` when it is private (made now when absent, so nobody else can make it later), else this user's own folder
/// beside it, else a path where nothing can be made or read.
fn private_base(shared: &Path) -> PathBuf {
    if claim_private_folder(shared) {
        return shared.to_path_buf();
    }
    #[cfg(unix)]
    {
        let own = shared.with_file_name(format!("mxl-{}", unsafe { libc::geteuid() }));
        if claim_private_folder(&own) {
            return own;
        }
    }
    PathBuf::from("/dev/null/mxl")
}

/// Makes `folder` (mode 0755) when it is absent, and says whether it is private ([`is_private_folder`]).
pub fn claim_private_folder(folder: &Path) -> bool {
    if let Some(parent) = folder.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Only unix sets a mode on it.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o755);
    }
    // It may be there already: what is there is judged below.
    let _ = builder.create(folder);
    is_private_folder(folder)
}

/// Whether `folder` is a real folder (not a symbolic link) that only this user or root can change. This user's own
/// folder that the group or others may write loses that permission here.
pub fn is_private_folder(folder: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(folder) else { return false };
    if !metadata.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = metadata.mode();
        if metadata.uid() == unsafe { libc::geteuid() } {
            mode & 0o022 == 0 || fs::set_permissions(folder, fs::Permissions::from_mode(mode & 0o7755)).is_ok()
        } else {
            metadata.uid() == 0 && mode & 0o002 == 0
        }
    }
    #[cfg(not(unix))]
    true
}

/// How every file of a flow is opened: a symbolic link in the file's place is refused (the `O_NOFOLLOW` flag).
fn open_options() -> OpenOptions {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options
}

/// Writes a whole small file, never through a symbolic link.
fn write_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    use std::io::Write;
    open_options().write(true).create(true).truncate(true).open(path)?.write_all(contents)
}

/// Nanoseconds on the TAI (International Atomic Time) scale (UTC (Coordinated Universal Time) + 37 seconds), as
/// MXL stamps time.
pub fn tai_nanoseconds() -> u64 {
    let utc = SystemTime::now().duration_since(UNIX_EPOCH).map(|since_epoch| since_epoch.as_nanos() as u64).unwrap_or(0);
    utc + 37_000_000_000
}

/// A new random (version 4) UUID (Universally Unique Identifier).
pub fn new_uuid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let word = |salt: u64| {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(salt ^ tai_nanoseconds());
        hasher.write_u32(std::process::id());
        hasher.finish()
    };
    let (high_word, low_word) = (word(0x5741_5244), word(0x4245_434b));
    let high_word = (high_word & 0xffff_ffff_ffff_0fff) | 0x0000_0000_0000_4000;
    let low_word = (low_word & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high_word >> 32,
        (high_word >> 16) & 0xffff,
        high_word & 0xffff,
        low_word >> 48,
        low_word & 0xffff_ffff_ffff
    )
}

fn uuid_bytes(uuid_text: &str) -> [u8; 16] {
    let hexadecimal_digits: String = uuid_text.chars().filter(|character| character.is_ascii_hexdigit()).collect();
    let mut out = [0u8; 16];
    if hexadecimal_digits.len() == 32 {
        for (byte_index, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hexadecimal_digits[byte_index * 2..byte_index * 2 + 2], 16).unwrap_or(0);
        }
    }
    out
}

fn unsigned_32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

/// Bytes in a planar ring of 32-bit float samples; None when the product does not fit (the counts come from files
/// any process can write, and a wrapped product would pass the size check with a ring far too short).
fn ring_bytes(channel_count: usize, ring_length: usize) -> Option<usize> {
    channel_count.checked_mul(ring_length)?.checked_mul(std::mem::size_of::<f32>())
}

/// A JSON (JavaScript Object Notation) file, None when it is absent or not JSON.
fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
