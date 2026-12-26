// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MXL (Media eXchange Layer, the EBU (European Broadcasting Union) Dynamic Media Facility) flows for Ward-Beck
//! plugins: a plugin's audio into an MXL flow ([`Writer`]), any MXL flow back into a plugin ([`Reader`]). See
//! docs/MXL-BRIDGE.md.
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

use memmap2::{Mmap, MmapMut, MmapOptions};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
pub fn shm_base() -> PathBuf {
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
pub fn tai_ns() -> u64 {
    let utc = SystemTime::now().duration_since(UNIX_EPOCH).map(|since_epoch| since_epoch.as_nanos() as u64).unwrap_or(0);
    utc + 37_000_000_000
}

/// A new random (version 4) UUID (Universally Unique Identifier).
pub fn new_uuid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let word = |salt: u64| {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(salt ^ tai_ns());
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

#[cfg(test)]
fn unsigned_64_at(bytes: &[u8], offset: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(word)
}

/// The continuous layout's 2,064-byte `data` header (as the Audio Tap's `create_mxl_data_header`).
pub fn data_header(flow_id: &str, channels: u32, rate: u64, quantum: u32, ring_length: u32) -> Vec<u8> {
    let mut raw = vec![0u8; DATA_HEADER_LENGTH];
    let mut put = |offset: usize, bytes: &[u8]| raw[offset..offset + bytes.len()].copy_from_slice(bytes);
    put(0, &1u32.to_le_bytes());
    put(4, &2048u32.to_le_bytes());
    put(8, &uuid_bytes(flow_id));
    put(0x18, &2u64.to_le_bytes()); // continuous format
    put(0x20, &rate.to_le_bytes()); // grain rate numerator
    put(0x28, &1u64.to_le_bytes()); // grain rate denominator
    put(0x30, &quantum.to_le_bytes());
    put(0x34, &quantum.to_le_bytes());
    put(0x38, &0xFFFF_FFFF_0000_0000u64.to_le_bytes());
    put(0x88, &channels.to_le_bytes());
    put(0x8C, &ring_length.to_le_bytes());
    let now = tai_ns();
    put(0xD0, &now.to_le_bytes());
    put(0xD8, &now.to_le_bytes());
    raw
}

// ---------------------------------------------------------------------------------------------
// Writer

/// What a plugin's flow is.
#[derive(Clone, Debug)]
pub struct FlowSpec {
    /// The flow's universally unique identifier (kept in the plugin's state so a session writes to the same flow every time).
    pub id: String,
    pub label: String,
    pub description: String,
    pub channels: usize,
    pub rate: u32,
    /// Frames in the ring; 0 = [`RING_SECONDS`] at `rate`.
    pub ring_len: usize,
    /// Frames per block the writer expects (a hint for readers).
    pub quantum: usize,
}

/// One MXL flow a plugin writes. Made off the audio thread ([`Writer::create`]); [`Writer::write`] is real-time safe.
pub struct Writer {
    directory: PathBuf,
    channels: usize,
    ring_length: usize,
    head: u64,
    header: MmapMut,
    ring: MmapMut,
    /// `data`, held open with its exclusive lock: MXL tools show the flow Active while it is held.
    _lock: File,
    remove_on_drop: bool,
    rate: u32,
    /// The head follows MXL media time (index = International Atomic Time × rate), as libmxl and the Tap's writers do.
    clock_locked: bool,
}

/// A writer further than this from the clock is put back on it (the Tap's maximum clock slip in seconds).
const CLOCK_SLIP_MAXIMUM_SECONDS: f64 = 0.050;

/// MXL media time at International Atomic Time `nanoseconds`: the absolute frame index a clock-locked writer has reached.
pub fn media_index(nanoseconds: u64, rate: u32) -> u64 {
    ((nanoseconds as u128 * rate as u128) / 1_000_000_000u128) as u64
}

impl Writer {
    /// Makes `<base>/domain-wbs-plugins/<id>.mxl-flow` (and the domain) and maps it.
    pub fn create(base: &Path, specification: &FlowSpec) -> io::Result<Writer> {
        let channel_count = specification.channels.max(1);
        let ring_length =
            if specification.ring_len > 0 { specification.ring_len } else { RING_SECONDS * specification.rate.max(1) as usize };
        // Refused before anything is made on disk.
        let ring_size = ring_bytes(channel_count, ring_length)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the ring is too large"))?;
        let domain = base.join(PLUGINS_DOMAIN);
        let directory = domain.join(format!("{}.mxl-flow", specification.id));
        for folder in [base, &domain, &directory] {
            if !claim_private_folder(folder) {
                let reason = format!("{} is not this user's own folder", folder.display());
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
            }
        }
        let domain_definition_path = domain.join("domain_def.json");
        if !domain_definition_path.exists() {
            let domain_definition = json!({
                "id": PLUGINS_DOMAIN_ID,
                "label": PLUGINS_DOMAIN_LABEL,
                "description": "Ward-Beck VST3 / CLAP plugins: each instance's SEND flow (docs/MXL-BRIDGE.md in Ward-Beck-Plugin-Core)",
            });
            write_file(&domain_definition_path, &serde_json::to_vec_pretty(&domain_definition).unwrap_or_default())?;
        }
        let flow_definition = json!({
            "id": specification.id,
            "label": specification.label,
            "description": specification.description,
            "tags": {"urn:x-nmos:tag:grouphint/v1.0": ["Ward-Beck Plugins"]},
            "format": "urn:x-nmos:format:audio",
            "parents": [],
            "media_type": "audio/float32",
            "sample_rate": {"numerator": specification.rate, "denominator": 1},
            "channel_count": channel_count,
            "bit_depth": 32,
            "domain_id": PLUGINS_DOMAIN_ID,
            "domain_label": PLUGINS_DOMAIN_LABEL,
        });
        // Nothing here ever shrinks a file in place: a reader (the Tap, another plugin) mapping it would die of a bus
        // error signal.
        let data_path = directory.join("data");
        let lock = open_options().read(true).write(true).create(true).truncate(false).open(&data_path)?;
        // Another instance holding this flow is a second copy of the same plugin state: it writes its own flow.
        // Checked before anything is written, so it never touches the flow the other one is writing.
        lock.try_lock().map_err(|_| io::Error::new(io::ErrorKind::AddrInUse, "the flow is held by another writer"))?;
        // After the lock: a copy that wrote it first took the track's name off the flow of the instance that plays.
        write_file(&directory.join("flow_def.json"), &serde_json::to_vec_pretty(&flow_definition).unwrap_or_default())?;
        {
            use std::io::{Seek, Write};
            let header_bytes = data_header(
                &specification.id,
                channel_count as u32,
                specification.rate as u64,
                specification.quantum.max(1) as u32,
                ring_length as u32,
            );
            let mut data_file = &lock;
            data_file.seek(io::SeekFrom::Start(0))?;
            data_file.write_all(&header_bytes)?;
            if lock.metadata()?.len() < DATA_HEADER_LENGTH as u64 {
                lock.set_len(DATA_HEADER_LENGTH as u64)?;
            }
        }
        let ring_path = directory.join("channels");
        let wanted_size = ring_size as u64;
        if fs::metadata(&ring_path).map(|metadata| metadata.len() != wanted_size).unwrap_or(true) {
            // a new file of the new size renamed over the old one: maps of the old keep their own
            let new_ring_path = directory.join("channels.new");
            let new_ring_file = open_options().read(true).write(true).create(true).truncate(true).open(&new_ring_path)?;
            new_ring_file.set_len(wanted_size)?;
            drop(new_ring_file);
            fs::rename(&new_ring_path, &ring_path)?;
        }
        let ring_file = open_options().read(true).write(true).open(&ring_path)?;
        let header = unsafe { MmapOptions::new().len(DATA_HEADER_LENGTH).map_mut(&lock)? };
        let ring = unsafe { MmapOptions::new().len(ring_size).map_mut(&ring_file)? };
        let rate = specification.rate.max(1);
        Ok(Writer {
            directory,
            channels: channel_count,
            ring_length,
            head: media_index(tai_ns(), rate),
            header,
            ring,
            _lock: lock,
            remove_on_drop: true,
            rate,
            clock_locked: true,
        })
    }

    /// Count frames from 0 instead of following the clock (tests, offline renders written as fast as they run).
    pub fn set_clock_locked(&mut self, on: bool) {
        self.clock_locked = on;
        if !on {
            self.head = 0;
        }
    }

    /// Leave the flow's folder behind when this writer goes (default: it is removed).
    pub fn keep_on_drop(&mut self) {
        self.remove_on_drop = false;
    }

    /// The flow's folder (the name stays short: the OBS (Open Broadcaster Software) plugin and the bridge call it).
    pub fn dir(&self) -> &Path {
        &self.directory
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames in the ring (the name stays short: callers in other repositories use it).
    pub fn ring_len(&self) -> usize {
        self.ring_length
    }

    /// Frames written so far (the absolute head index readers see at 0xC8).
    pub fn head_index(&self) -> u64 {
        self.head
    }

    /// Writes one block: `channel_blocks[channel]` is that channel (fewer channels than the flow repeat the last
    /// one), all the same length. Real-time safe: copies into the ring, then publishes the new head.
    pub fn write(&mut self, channel_blocks: &[&[f32]]) {
        let Some(frame_count) = channel_blocks.iter().map(|block| block.len()).min() else { return };
        if frame_count == 0 {
            return;
        }
        let frame_count = frame_count.min(self.ring_length);
        if self.clock_locked {
            // these frames end now: they belong just behind the clock's index
            let wanted_head = media_index(tai_ns(), self.rate).saturating_sub(frame_count as u64);
            if self.head.abs_diff(wanted_head) as f64 > CLOCK_SLIP_MAXIMUM_SECONDS * self.rate as f64 {
                self.head = wanted_head;
            }
        }
        let position = (self.head % self.ring_length as u64) as usize;
        for channel in 0..self.channels {
            let source = &channel_blocks[channel.min(channel_blocks.len() - 1)][..frame_count];
            let base = channel * self.ring_length;
            let first = frame_count.min(self.ring_length - position);
            self.put(base + position, &source[..first]);
            if first < frame_count {
                self.put(base, &source[first..]);
            }
        }
        self.head += frame_count as u64;
        // the samples first, then the head that makes them visible
        fence(Ordering::Release);
        unsafe {
            std::ptr::write_volatile(self.header.as_mut_ptr().add(0xD8) as *mut [u8; 8], tai_ns().to_le_bytes());
            std::ptr::write_volatile(self.header.as_mut_ptr().add(HEAD_INDEX_AT) as *mut [u8; 8], self.head.to_le_bytes());
        }
    }

    fn put(&mut self, frame: usize, source: &[f32]) {
        let destination = &mut self.ring[frame * 4..(frame + source.len()) * 4];
        for (destination_bytes, sample) in destination.chunks_exact_mut(4).zip(source) {
            destination_bytes.copy_from_slice(&sample.to_le_bytes());
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }
}

/// Bytes in a planar ring of 32-bit float samples; None when the product does not fit (the counts come from files
/// any process can write, and a wrapped product would pass the size check with a ring far too short).
fn ring_bytes(channel_count: usize, ring_length: usize) -> Option<usize> {
    channel_count.checked_mul(ring_length)?.checked_mul(std::mem::size_of::<f32>())
}

// ---------------------------------------------------------------------------------------------
// The track a flow comes from

/// The file a DAW (Digital Audio Workstation) script writes into a plugin's flow folder: the track the plugin is on.
pub const TRACK_FILE: &str = "track.json";

/// The DAW track a plugin sits on, as the host's script writes it (`<flow>/track.json`): `{"number", "name",
/// "project", "app"}`. Why: nih-plug is not told the track, so REAPER's script (bridge/reaper/) tells the flow
/// (user, 2026-12-14: "the track number and track name to move with the MXL bridge so the MXL knows what the track is").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub number: u32,
    pub name: String,
    pub project: String,
    pub app: String,
}

impl Track {
    /// Reads `<directory>/track.json`; None when there is none (no script, or not yet) or it is not one.
    pub fn read(directory: &Path) -> Option<Track> {
        let track_json = read_json(&directory.join(TRACK_FILE))?;
        let text_of = |key: &str| track_json.get(key).and_then(|value| value.as_str()).unwrap_or("").trim().to_string();
        let number = track_json.get("number").and_then(|value| value.as_u64()).unwrap_or(0) as u32;
        (number > 0).then(|| Track { number, name: text_of("name"), project: text_of("project"), app: text_of("app") })
    }

    /// "REAPER 3 KICK": the application, the track number and its name (the number alone for an unnamed track).
    pub fn label(&self, app: &str) -> String {
        let app = if self.app.is_empty() { app } else { &self.app };
        let mut label = format!("{app} {}", self.number);
        if !self.name.is_empty() {
            label.push(' ');
            label.push_str(&self.name);
        }
        label
    }
}

/// Rewrites a flow's `flow_def.json` with a new label and description, and the track it comes from (`track`,
/// and the tags `urn:x-wbs:track-number` / `urn:x-wbs:track-name`; None takes them out). Written whole to a new file
/// and renamed over the old, so a reader never sees half of one. Why: a track renamed in the DAW renames its flow.
pub fn relabel(directory: &Path, label: &str, description: &str, track: Option<&Track>) -> io::Result<()> {
    let path = directory.join("flow_def.json");
    let mut flow_definition = read_json(&path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no flow_def.json"))?;
    let Some(definition_object) = flow_definition.as_object_mut() else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "flow_def.json is not an object"));
    };
    definition_object.insert("label".into(), json!(label));
    definition_object.insert("description".into(), json!(description));
    let mut tags = definition_object.get("tags").and_then(|tags_value| tags_value.as_object()).cloned().unwrap_or_default();
    tags.remove("urn:x-wbs:track-number");
    tags.remove("urn:x-wbs:track-name");
    match track {
        Some(track) => {
            definition_object.insert(
                "track".into(),
                json!({"number": track.number, "name": track.name, "project": track.project, "app": track.app}),
            );
            tags.insert("urn:x-wbs:track-number".into(), json!([track.number.to_string()]));
            tags.insert("urn:x-wbs:track-name".into(), json!([track.name]));
        }
        None => {
            definition_object.remove("track");
        }
    }
    definition_object.insert("tags".into(), Value::Object(tags));
    let new_path = directory.join("flow_def.json.new");
    write_file(&new_path, &serde_json::to_vec_pretty(&flow_definition).unwrap_or_default())?;
    fs::rename(&new_path, &path)
}

// ---------------------------------------------------------------------------------------------
// Finding flows

/// The two layouts a flow can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// `<id>.mxl-flow/{flow_def.json, data, channels}`: libmxl, the CBC tools, Ward-Beck plugins.
    Continuous,
    /// `<flow>/{flow_def.json, ring.header, ring.data}`: the Audio Tap's own flows.
    TapRing,
}

/// A flow found under the MXL root (the field names `dir` and `ring_len` stay: other repositories read them).
#[derive(Clone, Debug, PartialEq)]
pub struct FlowInfo {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub dir: PathBuf,
    pub layout: Layout,
    pub channels: usize,
    pub rate: u32,
    pub ring_len: usize,
}

impl FlowInfo {
    /// "Domain · label", for a picker.
    pub fn name(&self) -> String {
        if self.domain.is_empty() {
            self.label.clone()
        } else {
            format!("{} · {}", self.domain, self.label)
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// A whole number, or the numerator of a `{"numerator", "denominator"}` rational.
fn number_or_numerator(value: Option<&Value>) -> Option<u64> {
    value.and_then(|present| present.as_u64().or_else(|| present.get("numerator").and_then(|numerator| numerator.as_u64())))
}

/// The flow in `directory`, if it is one (a `flow_def.json` and one of the two layouts).
pub fn flow_at(directory: &Path, domain: &str) -> Option<FlowInfo> {
    let flow_definition = read_json(&directory.join("flow_def.json"))?;
    let folder = directory.file_name()?.to_string_lossy().into_owned();
    let id = ["id", "flow_id"]
        .iter()
        .find_map(|key| {
            flow_definition.get(*key).and_then(|value| value.as_str()).filter(|text| !text.is_empty()).map(str::to_string)
        })
        .unwrap_or_else(|| folder.trim_end_matches(".mxl-flow").to_string());
    let label = flow_definition
        .get("label")
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty())
        .unwrap_or(&id)
        .to_string();
    let (layout, channels, rate, ring_length) = if directory.join("ring.header").is_file() {
        let header = fs::read(directory.join("ring.header")).ok()?;
        if header.len() < 64 || unsigned_32_at(&header, 0) != TAP_MAGIC {
            return None;
        }
        (Layout::TapRing, unsigned_32_at(&header, 48) as usize, unsigned_32_at(&header, 44), unsigned_32_at(&header, 52) as usize)
    } else if directory.join("data").is_file() && directory.join("channels").is_file() {
        let mut header = vec![0u8; 0x90];
        use std::io::Read;
        File::open(directory.join("data")).ok()?.read_exact(&mut header).ok()?;
        let channel_count = number_or_numerator(flow_definition.get("channel_count"))
            .map(|count| count as usize)
            .unwrap_or(unsigned_32_at(&header, 0x88) as usize);
        let rate = number_or_numerator(flow_definition.get("sample_rate")).unwrap_or(48000) as u32;
        (Layout::Continuous, channel_count, rate, unsigned_32_at(&header, 0x8C) as usize)
    } else {
        return None;
    };
    if channels == 0 || ring_length == 0 || rate == 0 || ring_bytes(channels, ring_length).is_none() {
        return None;
    }
    Some(FlowInfo {
        id,
        label,
        domain: domain.to_string(),
        dir: directory.to_path_buf(),
        layout,
        channels,
        rate,
        ring_len: ring_length,
    })
}

/// Every flow under `base`, domain by domain (nested domains too, as the Tap walks them). A flow published in
/// several domains (the Tap cross-publishes its Test Signals) is listed once, from the least nested domain.
pub fn list_flows(base: &Path) -> Vec<FlowInfo> {
    let mut out: Vec<FlowInfo> = Vec::new();
    // Another user's folder could offer anything, and links to anywhere: nothing in it is listed.
    if !is_private_folder(base) {
        return out;
    }
    let mut seen = std::collections::HashSet::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(base.to_path_buf(), 0)];
    while !queue.is_empty() {
        let (domain_path, depth) = queue.remove(0); // breadth first: the least nested copy of a flow comes first
        let Ok(real) = fs::canonicalize(&domain_path) else { continue };
        if !seen.insert(real) {
            continue; // a domain behind a symbolic link (the Tap's wbs-test-signals) is the same folder
        }
        let label = if depth == 0 {
            String::new()
        } else {
            read_json(&domain_path.join("domain_def.json"))
                .and_then(|domain_definition| domain_definition.get("label").and_then(|value| value.as_str()).map(str::to_string))
                .unwrap_or_else(|| {
                    domain_path.file_name().map(|folder_name| folder_name.to_string_lossy().into_owned()).unwrap_or_default()
                })
        };
        let Ok(folder_listing) = fs::read_dir(&domain_path) else { continue };
        let mut entries: Vec<PathBuf> =
            folder_listing.flatten().map(|entry| entry.path()).filter(|entry_path| entry_path.is_dir()).collect();
        entries.sort();
        for entry_path in entries {
            if entry_path.join("flow_def.json").is_file() {
                if depth > 0 {
                    if let Some(flow) = flow_at(&entry_path, &label) {
                        if !out.iter().any(|listed| listed.id == flow.id) {
                            out.push(flow);
                        }
                    }
                }
            } else if depth < 4 {
                queue.push((entry_path, depth + 1));
            }
        }
    }
    out
}

/// The flow `key` names: its universally unique identifier, its folder name or its label.
pub fn find_flow(base: &Path, key: &str) -> Option<FlowInfo> {
    let flows = list_flows(base);
    flows
        .iter()
        .find(|flow| flow.id == key)
        .or_else(|| {
            flows.iter().find(|flow| flow.dir.file_name().map(|folder_name| folder_name.to_string_lossy() == key).unwrap_or(false))
        })
        .or_else(|| flows.iter().find(|flow| flow.label == key))
        .cloned()
}

// ---------------------------------------------------------------------------------------------
// Reader

/// How a [`Reader`] is doing, for a lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadState {
    /// Following a moving writer.
    Locked,
    /// The writer has not moved lately: silence until it does.
    Waiting,
}

/// Plays an MXL flow into a plugin, a fixed latency behind the writer. Opened off the audio thread
/// ([`Reader::open`]); [`Reader::read`] is real-time safe.
pub struct Reader {
    /// The flow being read (the name stays short: the bridge and the examples read it).
    pub info: FlowInfo,
    header: Mmap,
    ring: Mmap,
    /// Read position in the ring (frames, fractional).
    cursor: f64,
    /// Frames behind the writer's head to play from (flow frames).
    latency: f64,
    /// Rate trim that pulls the distance back to `latency` (clock drift between writer and host).
    trim: f64,
    last_head: u64,
    still_for: usize,
    locked: bool,
}

/// Default distance behind the writer, in flow frames.
pub const DEFAULT_LATENCY: usize = 2048;

impl Reader {
    pub fn open(flow: &FlowInfo) -> io::Result<Reader> {
        let (header_name, ring_name) = match flow.layout {
            Layout::Continuous => ("data", "channels"),
            Layout::TapRing => ("ring.header", "ring.data"),
        };
        let header_file = File::open(flow.dir.join(header_name))?;
        let ring_file = File::open(flow.dir.join(ring_name))?;
        // `FlowInfo`'s fields are public: it need not have come from `flow_at`.
        let needed_size = ring_bytes(flow.channels, flow.ring_len)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the ring is too large"))?;
        if (ring_file.metadata()?.len() as usize) < needed_size {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the ring is shorter than its header says"));
        }
        let header_length = match flow.layout {
            Layout::Continuous => 0xD0,
            Layout::TapRing => 64,
        };
        let header = unsafe { MmapOptions::new().len(header_length).map(&header_file)? };
        let ring = unsafe { MmapOptions::new().len(needed_size).map(&ring_file)? };
        let latency = DEFAULT_LATENCY.min(flow.ring_len / 4) as f64;
        Ok(Reader {
            info: flow.clone(),
            header,
            ring,
            cursor: 0.0,
            latency,
            trim: 1.0,
            last_head: u64::MAX,
            still_for: 0,
            locked: false,
        })
    }

    /// Frames behind the writer (flow frames): at least 64 and at most half the ring, which is less than 64 in a ring
    /// of under 128 frames.
    pub fn set_latency(&mut self, frames: usize) {
        let most = self.info.ring_len / 2;
        self.latency = frames.clamp(most.min(64), most) as f64;
        self.locked = false;
    }

    pub fn latency(&self) -> usize {
        self.latency as usize
    }

    /// The writer's head as a ring position (and, for the continuous layout, the absolute index).
    pub fn head(&self) -> u64 {
        let raw = unsafe {
            match self.info.layout {
                Layout::Continuous => u64::from_le_bytes(std::ptr::read_volatile(self.header.as_ptr().add(HEAD_INDEX_AT) as *const [u8; 8])),
                Layout::TapRing => u32::from_le_bytes(std::ptr::read_volatile(self.header.as_ptr().add(8) as *const [u8; 4])) as u64,
            }
        };
        fence(Ordering::Acquire);
        raw
    }

    /// Is the flow still there (its writer has not removed it)?
    pub fn present(&self) -> bool {
        self.info.dir.join("flow_def.json").is_file()
    }

    pub fn state(&self) -> ReadState {
        if self.locked {
            ReadState::Locked
        } else {
            ReadState::Waiting
        }
    }

    fn sample(&self, channel: usize, frame: usize) -> f32 {
        let offset = (channel * self.info.ring_len + frame) * 4;
        f32::from_le_bytes([self.ring[offset], self.ring[offset + 1], self.ring[offset + 2], self.ring[offset + 3]])
    }

    /// Fills `out` (the plugin's output channels, all the same length) from the flow at `host_rate`.
    /// A mono flow fills every output; extra flow channels are left out. Silence while the writer is still.
    pub fn read(&mut self, out: &mut [&mut [f32]], host_rate: f32) {
        let frame_count = out.iter().map(|channel| channel.len()).min().unwrap_or(0);
        if frame_count == 0 {
            return;
        }
        let ring_length = self.info.ring_len as f64;
        let head_absolute = self.head();
        let head = (head_absolute % self.info.ring_len as u64) as f64;
        // a writer that has not moved for a fifth of a second has stopped: play silence, find it again after
        if head_absolute == self.last_head {
            self.still_for += frame_count;
        } else {
            self.still_for = 0;
            self.last_head = head_absolute;
        }
        if self.still_for as f32 > host_rate * 0.2 {
            self.locked = false;
            out.iter_mut().for_each(|channel| channel.iter_mut().for_each(|sample| *sample = 0.0));
            return;
        }
        let step = self.info.rate as f64 / host_rate.max(1.0) as f64;
        let distance = (head - self.cursor).rem_euclid(ring_length);
        let needed_frames = frame_count as f64 * step;
        if !self.locked || distance < needed_frames + 2.0 || distance > self.latency + needed_frames * 4.0 + 4096.0 {
            self.cursor = (head - self.latency).rem_euclid(ring_length);
            self.trim = 1.0;
            self.locked = true;
        } else {
            // clock drift: lean the rate up to ±0.1 % toward the target distance
            self.trim = 1.0 + ((distance - self.latency) / self.latency * 0.002).clamp(-0.001, 0.001);
        }
        let step = step * self.trim;
        let flow_channels = self.info.channels;
        for (output_index, output_channel) in out.iter_mut().enumerate() {
            let flow_channel = output_index.min(flow_channels - 1);
            let mut position = self.cursor;
            for sample in output_channel.iter_mut().take(frame_count) {
                let whole_position = position.floor();
                let fraction = (position - whole_position) as f32;
                let earlier_frame = whole_position as usize % self.info.ring_len;
                let later_frame = (earlier_frame + 1) % self.info.ring_len;
                *sample = self.sample(flow_channel, earlier_frame) * (1.0 - fraction) + self.sample(flow_channel, later_frame) * fraction;
                position += step;
            }
        }
        self.cursor = (self.cursor + frame_count as f64 * step).rem_euclid(ring_length);
    }
}

// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("wbs-mxl-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn test_flow(id: &str, channel_count: usize, ring_length: usize) -> FlowSpec {
        FlowSpec {
            id: id.into(),
            label: "Test".into(),
            description: String::new(),
            channels: channel_count,
            rate: 48000,
            ring_len: ring_length,
            quantum: 64,
        }
    }

    /// The Audio Tap's external flow rules, written out again here: head = unsigned 64-bit at 0xC8 of `data`
    /// modulo the ring length at 0x8C; planar 32-bit float `channels`, channel number at number × ring length.
    fn tap_external_read(directory: &Path, start: usize, count: usize) -> (usize, Vec<Vec<f32>>) {
        let data = fs::read(directory.join("data")).unwrap();
        let ring_length = unsigned_32_at(&data, 0x8C) as usize;
        let channel_count = unsigned_32_at(&data, 0x88) as usize;
        let head = (unsigned_64_at(&data, 0xC8) % ring_length as u64) as usize;
        let raw = fs::read(directory.join("channels")).unwrap();
        let out = (0..channel_count)
            .map(|channel| {
                (0..count)
                    .map(|frame| {
                        let offset = (channel * ring_length + (start + frame) % ring_length) * 4;
                        f32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap())
                    })
                    .collect()
            })
            .collect();
        (head, out)
    }

    #[test]
    fn track_relabels_the_flow() {
        let base = scratch("track");
        let id = new_uuid();
        let writer = Writer::create(&base, &test_flow(&id, 2, 1000)).unwrap();
        assert_eq!(Track::read(writer.dir()), None, "no script yet");
        fs::write(writer.dir().join(TRACK_FILE), r#"{"number":3,"name":"KICK","project":"beat it","app":"REAPER"}"#).unwrap();
        let track = Track::read(writer.dir()).unwrap();
        assert_eq!(track.label("X"), "REAPER 3 KICK");
        assert_eq!(Track { name: String::new(), ..track.clone() }.label("X"), "REAPER 3");
        relabel(writer.dir(), &track.label("X"), "d", Some(&track)).unwrap();
        let flow_definition: Value = serde_json::from_slice(&fs::read(writer.dir().join("flow_def.json")).unwrap()).unwrap();
        assert_eq!(flow_definition["label"], "REAPER 3 KICK");
        assert_eq!(flow_definition["track"]["name"], "KICK");
        assert_eq!(flow_definition["tags"]["urn:x-wbs:track-number"][0], "3");
        assert_eq!(flow_definition["tags"]["urn:x-nmos:tag:grouphint/v1.0"][0], "Ward-Beck Plugins", "other tags kept");
        assert_eq!(flow_definition["channel_count"], 2, "the rest kept");
        relabel(writer.dir(), "REAPER 0B34", "d", None).unwrap();
        let flow_definition: Value = serde_json::from_slice(&fs::read(writer.dir().join("flow_def.json")).unwrap()).unwrap();
        assert!(flow_definition.get("track").is_none() && flow_definition["tags"].get("urn:x-wbs:track-name").is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn writer_layout_is_what_the_tap_reads() {
        let base = scratch("layout");
        let id = new_uuid();
        let mut writer = Writer::create(&base, &test_flow(&id, 2, 1000)).unwrap();
        writer.set_clock_locked(false);
        let left: Vec<f32> = (0..300).map(|frame| frame as f32).collect();
        let right: Vec<f32> = (0..300).map(|frame| 10000.0 + frame as f32).collect();
        for _ in 0..4 {
            writer.write(&[&left, &right]); // 1,200 frames into a 1,000-frame ring: wraps
        }
        let (head, got) = tap_external_read(writer.dir(), 900, 300);
        assert_eq!(head, 200, "head index 1200 modulo the ring");
        // frames 900..1000 are the 4th block's 0..100 shifted: block 4 starts at ring 900
        assert_eq!(got[0][0], 0.0);
        assert_eq!(got[0][150], 150.0); // wrapped to ring 50
        assert_eq!(got[1][299], 10299.0);
        let flow_definition: Value = serde_json::from_slice(&fs::read(writer.dir().join("flow_def.json")).unwrap()).unwrap();
        assert_eq!(flow_definition["id"], id.as_str());
        assert_eq!(flow_definition["sample_rate"]["numerator"], 48000);
        assert_eq!(fs::read(writer.dir().join("data")).unwrap().len(), DATA_HEADER_LENGTH);
        assert!(base.join(PLUGINS_DOMAIN).join("domain_def.json").is_file());
    }

    #[test]
    fn held_flow_is_active_and_removed_after() {
        let base = scratch("lock");
        let id = new_uuid();
        let writer = Writer::create(&base, &test_flow(&id, 1, 100)).unwrap();
        let data_file = File::open(writer.dir().join("data")).unwrap();
        assert!(data_file.try_lock().is_err(), "the writer holds the lock on data (MXL: Active)");
        assert!(Writer::create(&base, &test_flow(&id, 1, 100)).is_err(), "a second writer for the same flow is refused");
        let directory = writer.dir().to_path_buf();
        drop(writer);
        assert!(!directory.exists());
    }

    #[test]
    fn listed_and_found_by_id_label_and_folder() {
        let base = scratch("list");
        let id = new_uuid();
        let _writer = Writer::create(&base, &test_flow(&id, 2, 480)).unwrap();
        let all = list_flows(&base);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].layout, Layout::Continuous);
        assert_eq!((all[0].channels, all[0].rate, all[0].ring_len), (2, 48000, 480));
        assert_eq!(all[0].domain, PLUGINS_DOMAIN_LABEL);
        assert!(find_flow(&base, &id).is_some());
        assert!(find_flow(&base, "Test").is_some());
        assert!(find_flow(&base, &format!("{}.mxl-flow", id)).is_some());
    }

    #[test]
    fn reader_plays_the_writer_back_behind_its_head() {
        let base = scratch("loop");
        let id = new_uuid();
        let mut writer = Writer::create(&base, &test_flow(&id, 1, 48000)).unwrap();
        writer.set_clock_locked(false);
        let flow = find_flow(&base, &id).unwrap();
        let mut reader = Reader::open(&flow).unwrap();
        reader.set_latency(256);
        let mut frames_written = 0u32;
        let mut out = vec![0f32; 64];
        let mut got = Vec::new();
        for _ in 0..200 {
            let block: Vec<f32> = (0..64)
                .map(|_| {
                    frames_written += 1;
                    frames_written as f32
                })
                .collect();
            writer.write(&[&block]);
            reader.read(&mut [&mut out[..]], 48000.0);
            got.extend_from_slice(&out);
        }
        assert_eq!(reader.state(), ReadState::Locked);
        // same rate, same clock: each block starts 256 frames behind the writer's head, sample for sample
        // (the frame at ring index number holds number + 1; the head is the count of frames written)
        let tail = &got[got.len() - 64..];
        assert_eq!(tail[0], (frames_written - 256 + 1) as f32);
        assert!(tail.windows(2).all(|pair| pair[1] - pair[0] == 1.0));
    }

    #[test]
    fn reader_resamples_and_goes_quiet_when_the_writer_stops() {
        let base = scratch("rate");
        let id = new_uuid();
        let mut writer = Writer::create(&base, &test_flow(&id, 1, 48000)).unwrap();
        writer.set_clock_locked(false);
        let mut reader = Reader::open(&find_flow(&base, &id).unwrap()).unwrap();
        let mut out = vec![0f32; 441];
        for _ in 0..50 {
            let block = vec![0.5f32; 480]; // 10 milliseconds at 48 kilohertz in
            writer.write(&[&block]);
            reader.read(&mut [&mut out[..]], 44100.0); // 10 milliseconds at 44.1 kilohertz out
        }
        assert!(out.iter().all(|sample| (sample - 0.5).abs() < 1e-6));
        for _ in 0..40 {
            reader.read(&mut [&mut out[..]], 44100.0); // the writer stopped
        }
        assert_eq!(reader.state(), ReadState::Waiting);
        assert!(out.iter().all(|sample| *sample == 0.0));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_others_could_fill_is_not_used() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = scratch("private");
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();

        // a symbolic link where the shared folder should be: this user takes its own folder beside it
        let shared = root.join("mxl");
        symlink(&elsewhere, &shared).unwrap();
        let own = private_base(&shared);
        assert_eq!(own, root.join(format!("mxl-{}", unsafe { libc::geteuid() })));
        assert!(Writer::create(&shared, &test_flow(&new_uuid(), 1, 100)).is_err());
        assert!(list_flows(&shared).is_empty());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing was written through the link");

        // this user's own folder that others may write is closed to them
        fs::set_permissions(&own, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(is_private_folder(&own));
        assert_eq!(fs::metadata(&own).unwrap().permissions().mode() & 0o777, 0o755);

        // links in the place of the domain, a flow or a flow's file are refused
        let victim = root.join("victim");
        let kept = vec![7u8; 400]; // the size of the test flow's ring, so it would be opened as it is
        fs::write(&victim, &kept).unwrap();
        let domain = own.join(PLUGINS_DOMAIN);
        symlink(&elsewhere, &domain).unwrap();
        assert!(Writer::create(&own, &test_flow(&new_uuid(), 1, 100)).is_err());
        fs::remove_file(&domain).unwrap();
        let id = new_uuid();
        let flow_folder = domain.join(format!("{id}.mxl-flow"));
        fs::create_dir_all(&flow_folder).unwrap();
        for name in ["data", "flow_def.json", "channels"] {
            symlink(&victim, flow_folder.join(name)).unwrap();
            assert!(Writer::create(&own, &test_flow(&id, 1, 100)).is_err(), "{name}");
            fs::remove_file(flow_folder.join(name)).unwrap();
        }
        assert_eq!(fs::read(&victim).unwrap(), kept);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_ring_size_that_would_wrap_is_refused() {
        let base = scratch("wrap");
        let flow_folder = base.join("domain-wbs-dmf-01").join("huge");
        fs::create_dir_all(&flow_folder).unwrap();
        // channel count × 4 frames × 4 bytes wraps to 0, which any ring file is long enough for
        let channel_count = 1usize << (usize::BITS - 4);
        fs::write(flow_folder.join("flow_def.json"), format!(r#"{{"id":"huge","channel_count":{channel_count}}}"#)).unwrap();
        let mut header = vec![0u8; 0x90];
        header[0x8C..0x90].copy_from_slice(&4u32.to_le_bytes());
        fs::write(flow_folder.join("data"), &header).unwrap();
        fs::write(flow_folder.join("channels"), [0u8; 16]).unwrap();
        assert_eq!(flow_at(&flow_folder, "domain"), None);

        let flow = FlowInfo {
            id: "huge".into(),
            label: "huge".into(),
            domain: String::new(),
            dir: flow_folder,
            layout: Layout::Continuous,
            channels: channel_count,
            rate: 48000,
            ring_len: 4,
        };
        assert_eq!(Reader::open(&flow).err().map(|error| error.kind()), Some(io::ErrorKind::InvalidData));

        let id = new_uuid();
        let refused = Writer::create(&base, &test_flow(&id, channel_count, 4));
        assert_eq!(refused.err().map(|error| error.kind()), Some(io::ErrorKind::InvalidInput));
        assert!(!base.join(PLUGINS_DOMAIN).exists(), "nothing is made for a refused writer");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_latency_on_a_very_short_ring_does_not_panic() {
        let base = scratch("shortring");
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("ring.header"), [0u8; 64]).unwrap();
        fs::write(base.join("ring.data"), [0u8; 400]).unwrap();
        let flow = FlowInfo { id: "short".into(), label: "short".into(), domain: String::new(), dir: base.clone(), layout: Layout::TapRing, channels: 1, rate: 48000, ring_len: 100 };
        let mut reader = Reader::open(&flow).unwrap();
        reader.set_latency(1000);
        assert_eq!(reader.latency(), 50);
        reader.set_latency(1);
        assert_eq!(reader.latency(), 50);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn reads_the_taps_own_ring_layout() {
        let base = scratch("tapring");
        let domain = base.join("domain-wbs-dmf-01");
        let flow_folder = domain.join("program");
        fs::create_dir_all(&flow_folder).unwrap();
        fs::write(flow_folder.join("flow_def.json"), r#"{"flow_id":"program","label":"Master Bus","sample_rate":48000,"channel_count":2}"#)
            .unwrap();
        let ring_length = 1000u32;
        let mut header = vec![0u8; 64];
        header[0..4].copy_from_slice(&TAP_MAGIC.to_le_bytes());
        header[8..12].copy_from_slice(&700u32.to_le_bytes());
        header[44..48].copy_from_slice(&48000u32.to_le_bytes());
        header[48..52].copy_from_slice(&2u32.to_le_bytes());
        header[52..56].copy_from_slice(&ring_length.to_le_bytes());
        fs::write(flow_folder.join("ring.header"), &header).unwrap();
        let mut ring_data = Vec::new();
        for channel in 0..2u32 {
            for frame in 0..ring_length {
                ring_data.extend_from_slice(&((channel * 10000 + frame) as f32).to_le_bytes());
            }
        }
        fs::write(flow_folder.join("ring.data"), ring_data).unwrap();
        let flow = find_flow(&base, "Master Bus").unwrap();
        assert_eq!(flow.layout, Layout::TapRing);
        let mut reader = Reader::open(&flow).unwrap();
        reader.set_latency(100);
        assert_eq!(reader.head(), 700);
        let (mut left, mut right) = (vec![0f32; 10], vec![0f32; 10]);
        reader.read(&mut [&mut left[..], &mut right[..]], 48000.0);
        assert_eq!(left[0], 600.0);
        assert_eq!(right[9], 10609.0);
    }

    #[test]
    fn clock_locked_writer_sits_at_media_time() {
        let base = scratch("clock");
        let mut writer = Writer::create(&base, &test_flow(&new_uuid(), 1, 48000)).unwrap();
        writer.write(&[&[0.25f32; 480]]);
        let now = media_index(tai_ns(), 48000);
        assert!(now.abs_diff(writer.head_index()) < 2400, "head {} versus media time {}", writer.head_index(), now);
    }

    #[test]
    fn uuids_are_version_4_and_differ() {
        let (first, second) = (new_uuid(), new_uuid());
        assert_ne!(first, second);
        assert_eq!(first.len(), 36);
        assert_eq!(&first[14..15], "4");
    }
}
