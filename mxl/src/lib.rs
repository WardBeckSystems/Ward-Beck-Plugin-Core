// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MXL (EBU DMF) flows for Ward-Beck plugins: a plugin's audio into an MXL flow ([`Writer`]), any MXL flow back
//! into a plugin ([`Reader`]). See docs/MXL-BRIDGE.md.
//!
//! Plugins write the open MXL *continuous* layout, the one libmxl and the CBC tools write and the Audio Tap reads
//! as an external flow:
//!
//! ```text
//! <shm>/<domain>/<uuid>.mxl-flow/flow_def.json   NMOS-style flow description
//!                                 data            2,064-byte header: channels 0x88, ring length 0x8C,
//!                                                 writer's absolute head index (u64) 0xC8
//!                                 channels        planar Float32 ring, channel c at c × len × 4
//! ```
//!
//! The reader also takes the Tap's own flows (`ring.header`: magic "MXL1", head 8, rate 44, channels 48,
//! length 52; `ring.data` planar Float32).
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
pub const DATA_HEADER_LEN: usize = 2064;
/// Where a continuous flow's writer keeps its absolute head index (u64, little-endian).
pub const HEAD_INDEX_AT: usize = 0xC8;
/// The Tap's own ring header magic ("MXL1").
pub const TAP_MAGIC: u32 = 0x4D58_4C31;
/// The domain every Ward-Beck plugin writes into.
pub const PLUGINS_DOMAIN: &str = "domain-wbs-plugins";
pub const PLUGINS_DOMAIN_ID: &str = "25030000-9000-4000-8000-000000000000";
pub const PLUGINS_DOMAIN_LABEL: &str = "Ward-Beck Plugins";
/// Ring length in seconds (the Tap's rings are 10 s too).
pub const RING_SECONDS: usize = 10;

/// The MXL shared-memory root: `/dev/shm/mxl` on Linux, `<temp>/mxl` elsewhere, `WBS_SHM_BASE` overrides
/// (the same rule as the Audio Tap's `shm_base`).
pub fn shm_base() -> PathBuf {
    if let Ok(b) = std::env::var("WBS_SHM_BASE") {
        return PathBuf::from(b);
    }
    if cfg!(target_os = "linux") {
        PathBuf::from("/dev/shm/mxl")
    } else {
        std::env::temp_dir().join("mxl")
    }
}

/// Nanoseconds on the TAI scale (UTC + 37 s), as MXL stamps time.
pub fn tai_ns() -> u64 {
    let utc = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    utc + 37_000_000_000
}

/// A new random (version 4) UUID.
pub fn new_uuid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let word = |salt: u64| {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(salt ^ tai_ns());
        h.write_u32(std::process::id());
        h.finish()
    };
    let (a, b) = (word(0x5741_5244), word(0x4245_434b));
    let a = (a & 0xffff_ffff_ffff_0fff) | 0x0000_0000_0000_4000;
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

fn uuid_bytes(s: &str) -> [u8; 16] {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let mut out = [0u8; 16];
    if hex.len() == 32 {
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap_or(0);
        }
    }
    out
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[cfg(test)]
fn u64_at(b: &[u8], o: usize) -> u64 {
    let mut x = [0u8; 8];
    x.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(x)
}

/// The continuous layout's 2,064-byte `data` header (as the Audio Tap's `create_mxl_data_header`).
pub fn data_header(flow_id: &str, channels: u32, rate: u64, quantum: u32, ring_len: u32) -> Vec<u8> {
    let mut raw = vec![0u8; DATA_HEADER_LEN];
    let mut put = |off: usize, b: &[u8]| raw[off..off + b.len()].copy_from_slice(b);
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
    put(0x8C, &ring_len.to_le_bytes());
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
    /// The flow's UUID (kept in the plugin's state so a session writes to the same flow every time).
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
    dir: PathBuf,
    channels: usize,
    len: usize,
    head: u64,
    hdr: MmapMut,
    ring: MmapMut,
    /// `data`, held open with its exclusive lock: MXL tools show the flow Active while it is held.
    _lock: File,
    remove_on_drop: bool,
    rate: u32,
    /// The head follows MXL media time (index = TAI × rate), as libmxl and the Tap's writers do.
    clock_locked: bool,
}

/// A writer further than this from the clock is put back on it (the Tap's CLOCK_SLIP_MAX_S).
const CLOCK_SLIP_MAX_S: f64 = 0.050;

/// MXL media time at TAI `ns`: the absolute frame index a clock-locked writer has reached.
pub fn media_index(ns: u64, rate: u32) -> u64 {
    ((ns as u128 * rate as u128) / 1_000_000_000u128) as u64
}

impl Writer {
    /// Makes `<base>/domain-wbs-plugins/<id>.mxl-flow` (and the domain) and maps it.
    pub fn create(base: &Path, spec: &FlowSpec) -> io::Result<Writer> {
        let domain = base.join(PLUGINS_DOMAIN);
        fs::create_dir_all(&domain)?;
        let ddef = domain.join("domain_def.json");
        if !ddef.exists() {
            let d = json!({
                "id": PLUGINS_DOMAIN_ID,
                "label": PLUGINS_DOMAIN_LABEL,
                "description": "Ward-Beck VST3 / CLAP plugins: each instance's SEND flow (docs/MXL-BRIDGE.md in Ward-Beck-Plugin-Core)",
            });
            fs::write(&ddef, serde_json::to_vec_pretty(&d).unwrap_or_default())?;
        }
        let ch = spec.channels.max(1);
        let len = if spec.ring_len > 0 { spec.ring_len } else { RING_SECONDS * spec.rate.max(1) as usize };
        let dir = domain.join(format!("{}.mxl-flow", spec.id));
        fs::create_dir_all(&dir)?;
        let def = json!({
            "id": spec.id,
            "label": spec.label,
            "description": spec.description,
            "tags": {"urn:x-nmos:tag:grouphint/v1.0": ["Ward-Beck Plugins"]},
            "format": "urn:x-nmos:format:audio",
            "parents": [],
            "media_type": "audio/float32",
            "sample_rate": {"numerator": spec.rate, "denominator": 1},
            "channel_count": ch,
            "bit_depth": 32,
            "domain_id": PLUGINS_DOMAIN_ID,
            "domain_label": PLUGINS_DOMAIN_LABEL,
        });
        // Nothing here ever shrinks a file in place: a reader (the Tap, another plugin) mapping it would die of SIGBUS.
        let data_path = dir.join("data");
        let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&data_path)?;
        // Another instance holding this flow is a second copy of the same plugin state: it writes its own flow.
        // Checked before anything is written, so it never touches the flow the other one is writing.
        lock.try_lock().map_err(|_| io::Error::new(io::ErrorKind::AddrInUse, "the flow is held by another writer"))?;
        // After the lock: a copy that wrote it first took the track's name off the flow of the instance that plays.
        fs::write(dir.join("flow_def.json"), serde_json::to_vec_pretty(&def).unwrap_or_default())?;
        {
            use std::io::{Seek, Write};
            let h = data_header(&spec.id, ch as u32, spec.rate as u64, spec.quantum.max(1) as u32, len as u32);
            let mut f = &lock;
            f.seek(io::SeekFrom::Start(0))?;
            f.write_all(&h)?;
            if lock.metadata()?.len() < DATA_HEADER_LEN as u64 {
                lock.set_len(DATA_HEADER_LEN as u64)?;
            }
        }
        let ring_path = dir.join("channels");
        let want = (ch * len * 4) as u64;
        if fs::metadata(&ring_path).map(|m| m.len() != want).unwrap_or(true) {
            // a new file of the new size renamed over the old one: maps of the old keep their own
            let tmp = dir.join("channels.new");
            let f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&tmp)?;
            f.set_len(want)?;
            drop(f);
            fs::rename(&tmp, &ring_path)?;
        }
        let ring_file = OpenOptions::new().read(true).write(true).open(&ring_path)?;
        let hdr = unsafe { MmapOptions::new().len(DATA_HEADER_LEN).map_mut(&lock)? };
        let ring = unsafe { MmapOptions::new().len(ch * len * 4).map_mut(&ring_file)? };
        let rate = spec.rate.max(1);
        Ok(Writer { dir, channels: ch, len, head: media_index(tai_ns(), rate), hdr, ring, _lock: lock, remove_on_drop: true, rate, clock_locked: true })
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

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn ring_len(&self) -> usize {
        self.len
    }

    /// Frames written so far (the absolute head index readers see at 0xC8).
    pub fn head_index(&self) -> u64 {
        self.head
    }

    /// Writes one block: `chans[c]` is channel c (fewer channels than the flow repeat the last one), all the
    /// same length. Real-time safe: copies into the ring, then publishes the new head.
    pub fn write(&mut self, chans: &[&[f32]]) {
        let Some(n) = chans.iter().map(|c| c.len()).min() else { return };
        if n == 0 {
            return;
        }
        let n = n.min(self.len);
        if self.clock_locked {
            // these n frames end now: they belong just behind the clock's index
            let want = media_index(tai_ns(), self.rate).saturating_sub(n as u64);
            if self.head.abs_diff(want) as f64 > CLOCK_SLIP_MAX_S * self.rate as f64 {
                self.head = want;
            }
        }
        let pos = (self.head % self.len as u64) as usize;
        for c in 0..self.channels {
            let src = &chans[c.min(chans.len() - 1)][..n];
            let base = c * self.len;
            let first = n.min(self.len - pos);
            self.put(base + pos, &src[..first]);
            if first < n {
                self.put(base, &src[first..]);
            }
        }
        self.head += n as u64;
        // the samples first, then the head that makes them visible
        fence(Ordering::Release);
        unsafe {
            std::ptr::write_volatile(self.hdr.as_mut_ptr().add(0xD8) as *mut [u8; 8], tai_ns().to_le_bytes());
            std::ptr::write_volatile(self.hdr.as_mut_ptr().add(HEAD_INDEX_AT) as *mut [u8; 8], self.head.to_le_bytes());
        }
    }

    fn put(&mut self, frame: usize, src: &[f32]) {
        let dst = &mut self.ring[frame * 4..(frame + src.len()) * 4];
        for (d, s) in dst.chunks_exact_mut(4).zip(src) {
            d.copy_from_slice(&s.to_le_bytes());
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The track a flow comes from

/// The file a DAW script writes into a plugin's flow folder: the track the plugin is on.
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
    /// Reads `<dir>/track.json`; None when there is none (no script, or not yet) or it is not one.
    pub fn read(dir: &Path) -> Option<Track> {
        let v = read_json(&dir.join(TRACK_FILE))?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let number = v.get("number").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        (number > 0).then(|| Track { number, name: s("name"), project: s("project"), app: s("app") })
    }

    /// "REAPER 3 KICK": the application, the track number and its name (the number alone for an unnamed track).
    pub fn label(&self, app: &str) -> String {
        let app = if self.app.is_empty() { app } else { &self.app };
        let mut s = format!("{app} {}", self.number);
        if !self.name.is_empty() {
            s.push(' ');
            s.push_str(&self.name);
        }
        s
    }
}

/// Rewrites a flow's `flow_def.json` with a new label and description, and the track it comes from (`track`,
/// and the tags `urn:x-wbs:track-number` / `urn:x-wbs:track-name`; None takes them out). Written whole to a new file
/// and renamed over the old, so a reader never sees half of one. Why: a track renamed in the DAW renames its flow.
pub fn relabel(dir: &Path, label: &str, description: &str, track: Option<&Track>) -> io::Result<()> {
    let path = dir.join("flow_def.json");
    let mut def = read_json(&path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no flow_def.json"))?;
    let Some(o) = def.as_object_mut() else { return Err(io::Error::new(io::ErrorKind::InvalidData, "flow_def.json is not an object")) };
    o.insert("label".into(), json!(label));
    o.insert("description".into(), json!(description));
    let mut tags = o.get("tags").and_then(|t| t.as_object()).cloned().unwrap_or_default();
    tags.remove("urn:x-wbs:track-number");
    tags.remove("urn:x-wbs:track-name");
    match track {
        Some(t) => {
            o.insert("track".into(), json!({"number": t.number, "name": t.name, "project": t.project, "app": t.app}));
            tags.insert("urn:x-wbs:track-number".into(), json!([t.number.to_string()]));
            tags.insert("urn:x-wbs:track-name".into(), json!([t.name]));
        }
        None => {
            o.remove("track");
        }
    }
    o.insert("tags".into(), Value::Object(tags));
    let tmp = dir.join("flow_def.json.new");
    fs::write(&tmp, serde_json::to_vec_pretty(&def).unwrap_or_default())?;
    fs::rename(&tmp, &path)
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

/// A flow found under the MXL root.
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

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

fn num(v: Option<&Value>) -> Option<u64> {
    v.and_then(|x| x.as_u64().or_else(|| x.get("numerator").and_then(|n| n.as_u64())))
}

/// The flow in `dir`, if it is one (a `flow_def.json` and one of the two layouts).
pub fn flow_at(dir: &Path, domain: &str) -> Option<FlowInfo> {
    let def = read_json(&dir.join("flow_def.json"))?;
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    let id = ["id", "flow_id"]
        .iter()
        .find_map(|k| def.get(*k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string))
        .unwrap_or_else(|| folder.trim_end_matches(".mxl-flow").to_string());
    let label = def.get("label").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
    let (layout, channels, rate, ring_len) = if dir.join("ring.header").is_file() {
        let h = fs::read(dir.join("ring.header")).ok()?;
        if h.len() < 64 || u32_at(&h, 0) != TAP_MAGIC {
            return None;
        }
        (Layout::TapRing, u32_at(&h, 48) as usize, u32_at(&h, 44), u32_at(&h, 52) as usize)
    } else if dir.join("data").is_file() && dir.join("channels").is_file() {
        let mut h = vec![0u8; 0x90];
        use std::io::Read;
        File::open(dir.join("data")).ok()?.read_exact(&mut h).ok()?;
        let ch = num(def.get("channel_count")).map(|n| n as usize).unwrap_or(u32_at(&h, 0x88) as usize);
        let rate = num(def.get("sample_rate")).unwrap_or(48000) as u32;
        (Layout::Continuous, ch, rate, u32_at(&h, 0x8C) as usize)
    } else {
        return None;
    };
    if channels == 0 || ring_len == 0 || rate == 0 {
        return None;
    }
    Some(FlowInfo { id, label, domain: domain.to_string(), dir: dir.to_path_buf(), layout, channels, rate, ring_len })
}

/// Every flow under `base`, domain by domain (nested domains too, as the Tap walks them). A flow published in
/// several domains (the Tap cross-publishes its Test Signals) is listed once, from the least nested domain.
pub fn list_flows(base: &Path) -> Vec<FlowInfo> {
    let mut out: Vec<FlowInfo> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(base.to_path_buf(), 0)];
    while !queue.is_empty() {
        let (dom, depth) = queue.remove(0); // breadth first: the least nested copy of a flow comes first
        let Ok(real) = fs::canonicalize(&dom) else { continue };
        if !seen.insert(real) {
            continue; // a symlinked domain (the Tap's wbs-test-signals) is the same folder
        }
        let label = if depth == 0 {
            String::new()
        } else {
            read_json(&dom.join("domain_def.json"))
                .and_then(|d| d.get("label").and_then(|v| v.as_str()).map(str::to_string))
                .unwrap_or_else(|| dom.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        };
        let Ok(rd) = fs::read_dir(&dom) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        entries.sort();
        for p in entries {
            if p.join("flow_def.json").is_file() {
                if depth > 0 {
                    if let Some(f) = flow_at(&p, &label) {
                        if !out.iter().any(|o| o.id == f.id) {
                            out.push(f);
                        }
                    }
                }
            } else if depth < 4 {
                queue.push((p, depth + 1));
            }
        }
    }
    out
}

/// The flow `key` names: its UUID, its folder name or its label.
pub fn find_flow(base: &Path, key: &str) -> Option<FlowInfo> {
    let flows = list_flows(base);
    flows
        .iter()
        .find(|f| f.id == key)
        .or_else(|| flows.iter().find(|f| f.dir.file_name().map(|n| n.to_string_lossy() == key).unwrap_or(false)))
        .or_else(|| flows.iter().find(|f| f.label == key))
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
    pub info: FlowInfo,
    hdr: Mmap,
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
    pub fn open(info: &FlowInfo) -> io::Result<Reader> {
        let (hname, rname) = match info.layout {
            Layout::Continuous => ("data", "channels"),
            Layout::TapRing => ("ring.header", "ring.data"),
        };
        let hf = File::open(info.dir.join(hname))?;
        let rf = File::open(info.dir.join(rname))?;
        let need = info.channels * info.ring_len * 4;
        if (rf.metadata()?.len() as usize) < need {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the ring is shorter than its header says"));
        }
        let hlen = match info.layout {
            Layout::Continuous => 0xD0,
            Layout::TapRing => 64,
        };
        let hdr = unsafe { MmapOptions::new().len(hlen).map(&hf)? };
        let ring = unsafe { MmapOptions::new().len(need).map(&rf)? };
        let latency = DEFAULT_LATENCY.min(info.ring_len / 4) as f64;
        Ok(Reader { info: info.clone(), hdr, ring, cursor: 0.0, latency, trim: 1.0, last_head: u64::MAX, still_for: 0, locked: false })
    }

    /// Frames behind the writer (flow frames).
    pub fn set_latency(&mut self, frames: usize) {
        self.latency = frames.clamp(64, self.info.ring_len / 2) as f64;
        self.locked = false;
    }

    pub fn latency(&self) -> usize {
        self.latency as usize
    }

    /// The writer's head as a ring position (and, for the continuous layout, the absolute index).
    pub fn head(&self) -> u64 {
        let raw = unsafe {
            match self.info.layout {
                Layout::Continuous => u64::from_le_bytes(std::ptr::read_volatile(self.hdr.as_ptr().add(HEAD_INDEX_AT) as *const [u8; 8])),
                Layout::TapRing => u32::from_le_bytes(std::ptr::read_volatile(self.hdr.as_ptr().add(8) as *const [u8; 4])) as u64,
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

    fn sample(&self, c: usize, frame: usize) -> f32 {
        let o = (c * self.info.ring_len + frame) * 4;
        f32::from_le_bytes([self.ring[o], self.ring[o + 1], self.ring[o + 2], self.ring[o + 3]])
    }

    /// Fills `out` (the plugin's output channels, all the same length) from the flow at `host_rate`.
    /// A mono flow fills every output; extra flow channels are left out. Silence while the writer is still.
    pub fn read(&mut self, out: &mut [&mut [f32]], host_rate: f32) {
        let n = out.iter().map(|c| c.len()).min().unwrap_or(0);
        if n == 0 {
            return;
        }
        let len = self.info.ring_len as f64;
        let head_abs = self.head();
        let head = (head_abs % self.info.ring_len as u64) as f64;
        // a writer that has not moved for a fifth of a second has stopped: play silence, find it again after
        if head_abs == self.last_head {
            self.still_for += n;
        } else {
            self.still_for = 0;
            self.last_head = head_abs;
        }
        if self.still_for as f32 > host_rate * 0.2 {
            self.locked = false;
            out.iter_mut().for_each(|c| c.iter_mut().for_each(|s| *s = 0.0));
            return;
        }
        let step = self.info.rate as f64 / host_rate.max(1.0) as f64;
        let dist = (head - self.cursor).rem_euclid(len);
        let need = n as f64 * step;
        if !self.locked || dist < need + 2.0 || dist > self.latency + need * 4.0 + 4096.0 {
            self.cursor = (head - self.latency).rem_euclid(len);
            self.trim = 1.0;
            self.locked = true;
        } else {
            // clock drift: lean the rate up to ±0.1 % toward the target distance
            self.trim = 1.0 + ((dist - self.latency) / self.latency * 0.002).clamp(-0.001, 0.001);
        }
        let step = step * self.trim;
        let chans = self.info.channels;
        for (oc, o) in out.iter_mut().enumerate() {
            let c = oc.min(chans - 1);
            let mut pos = self.cursor;
            for s in o.iter_mut().take(n) {
                let i0 = pos.floor();
                let f = (pos - i0) as f32;
                let a = i0 as usize % self.info.ring_len;
                let b = (a + 1) % self.info.ring_len;
                *s = self.sample(c, a) * (1.0 - f) + self.sample(c, b) * f;
                pos += step;
            }
        }
        self.cursor = (self.cursor + n as f64 * step).rem_euclid(len);
    }
}

// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wbs-mxl-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn spec(id: &str, ch: usize, len: usize) -> FlowSpec {
        FlowSpec { id: id.into(), label: "Test".into(), description: String::new(), channels: ch, rate: 48000, ring_len: len, quantum: 64 }
    }

    /// The Audio Tap's `ExtFlow` rules, written out again here: head = u64 at 0xC8 of `data` modulo the ring
    /// length at 0x8C; planar float32 `channels`, channel c at c × len.
    fn tap_ext_read(dir: &Path, start: usize, count: usize) -> (usize, Vec<Vec<f32>>) {
        let data = fs::read(dir.join("data")).unwrap();
        let len = u32_at(&data, 0x8C) as usize;
        let chs = u32_at(&data, 0x88) as usize;
        let head = (u64_at(&data, 0xC8) % len as u64) as usize;
        let raw = fs::read(dir.join("channels")).unwrap();
        let out = (0..chs)
            .map(|c| (0..count).map(|i| { let o = (c * len + (start + i) % len) * 4; f32::from_le_bytes(raw[o..o + 4].try_into().unwrap()) }).collect())
            .collect();
        (head, out)
    }

    #[test]
    fn track_relabels_the_flow() {
        let base = scratch("track");
        let id = new_uuid();
        let w = Writer::create(&base, &spec(&id, 2, 1000)).unwrap();
        assert_eq!(Track::read(w.dir()), None, "no script yet");
        fs::write(w.dir().join(TRACK_FILE), r#"{"number":3,"name":"KICK","project":"beat it","app":"REAPER"}"#).unwrap();
        let t = Track::read(w.dir()).unwrap();
        assert_eq!(t.label("X"), "REAPER 3 KICK");
        assert_eq!(Track { name: String::new(), ..t.clone() }.label("X"), "REAPER 3");
        relabel(w.dir(), &t.label("X"), "d", Some(&t)).unwrap();
        let def: Value = serde_json::from_slice(&fs::read(w.dir().join("flow_def.json")).unwrap()).unwrap();
        assert_eq!(def["label"], "REAPER 3 KICK");
        assert_eq!(def["track"]["name"], "KICK");
        assert_eq!(def["tags"]["urn:x-wbs:track-number"][0], "3");
        assert_eq!(def["tags"]["urn:x-nmos:tag:grouphint/v1.0"][0], "Ward-Beck Plugins", "other tags kept");
        assert_eq!(def["channel_count"], 2, "the rest kept");
        relabel(w.dir(), "REAPER 0B34", "d", None).unwrap();
        let def: Value = serde_json::from_slice(&fs::read(w.dir().join("flow_def.json")).unwrap()).unwrap();
        assert!(def.get("track").is_none() && def["tags"].get("urn:x-wbs:track-name").is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn writer_layout_is_what_the_tap_reads() {
        let base = scratch("layout");
        let id = new_uuid();
        let mut w = Writer::create(&base, &spec(&id, 2, 1000)).unwrap();
        w.set_clock_locked(false);
        let l: Vec<f32> = (0..300).map(|i| i as f32).collect();
        let r: Vec<f32> = (0..300).map(|i| 10000.0 + i as f32).collect();
        for _ in 0..4 {
            w.write(&[&l, &r]); // 1,200 frames into a 1,000-frame ring: wraps
        }
        let (head, got) = tap_ext_read(w.dir(), 900, 300);
        assert_eq!(head, 200, "head index 1200 modulo the ring");
        // frames 900..1000 are the 4th block's 0..100 shifted: block 4 starts at ring 900
        assert_eq!(got[0][0], 0.0);
        assert_eq!(got[0][150], 150.0); // wrapped to ring 50
        assert_eq!(got[1][299], 10299.0);
        let def: Value = serde_json::from_slice(&fs::read(w.dir().join("flow_def.json")).unwrap()).unwrap();
        assert_eq!(def["id"], id.as_str());
        assert_eq!(def["sample_rate"]["numerator"], 48000);
        assert_eq!(fs::read(w.dir().join("data")).unwrap().len(), DATA_HEADER_LEN);
        assert!(base.join(PLUGINS_DOMAIN).join("domain_def.json").is_file());
    }

    #[test]
    fn a_held_flow_is_active_and_removed_after() {
        let base = scratch("lock");
        let id = new_uuid();
        let w = Writer::create(&base, &spec(&id, 1, 100)).unwrap();
        let f = File::open(w.dir().join("data")).unwrap();
        assert!(f.try_lock().is_err(), "the writer holds the lock on data (MXL: Active)");
        assert!(Writer::create(&base, &spec(&id, 1, 100)).is_err(), "a second writer for the same flow is refused");
        let dir = w.dir().to_path_buf();
        drop(w);
        assert!(!dir.exists());
    }

    #[test]
    fn listed_and_found_by_id_label_and_folder() {
        let base = scratch("list");
        let id = new_uuid();
        let _w = Writer::create(&base, &spec(&id, 2, 480)).unwrap();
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
        let mut w = Writer::create(&base, &spec(&id, 1, 48000)).unwrap();
        w.set_clock_locked(false);
        let info = find_flow(&base, &id).unwrap();
        let mut r = Reader::open(&info).unwrap();
        r.set_latency(256);
        let mut t = 0u32;
        let mut out = vec![0f32; 64];
        let mut got = Vec::new();
        for _ in 0..200 {
            let blk: Vec<f32> = (0..64).map(|_| { t += 1; t as f32 }).collect();
            w.write(&[&blk]);
            r.read(&mut [&mut out[..]], 48000.0);
            got.extend_from_slice(&out);
        }
        assert_eq!(r.state(), ReadState::Locked);
        // same rate, same clock: each block starts 256 frames behind the writer's head, sample for sample
        // (the frame at ring index k holds k + 1; the head is t)
        let tail = &got[got.len() - 64..];
        assert_eq!(tail[0], (t - 256 + 1) as f32);
        assert!(tail.windows(2).all(|p| p[1] - p[0] == 1.0));
    }

    #[test]
    fn reader_resamples_and_goes_quiet_when_the_writer_stops() {
        let base = scratch("rate");
        let id = new_uuid();
        let mut w = Writer::create(&base, &spec(&id, 1, 48000)).unwrap();
        w.set_clock_locked(false);
        let mut r = Reader::open(&find_flow(&base, &id).unwrap()).unwrap();
        let mut out = vec![0f32; 441];
        for _ in 0..50 {
            let blk = vec![0.5f32; 480]; // 10 ms at 48 kHz in
            w.write(&[&blk]);
            r.read(&mut [&mut out[..]], 44100.0); // 10 ms at 44.1 kHz out
        }
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6));
        for _ in 0..40 {
            r.read(&mut [&mut out[..]], 44100.0); // the writer stopped
        }
        assert_eq!(r.state(), ReadState::Waiting);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn reads_the_taps_own_ring_layout() {
        let base = scratch("tapring");
        let dom = base.join("domain-wbs-dmf-01");
        let fd = dom.join("program");
        fs::create_dir_all(&fd).unwrap();
        fs::write(fd.join("flow_def.json"), r#"{"flow_id":"program","label":"Master Bus","sample_rate":48000,"channel_count":2}"#).unwrap();
        let len = 1000u32;
        let mut h = vec![0u8; 64];
        h[0..4].copy_from_slice(&TAP_MAGIC.to_le_bytes());
        h[8..12].copy_from_slice(&700u32.to_le_bytes());
        h[44..48].copy_from_slice(&48000u32.to_le_bytes());
        h[48..52].copy_from_slice(&2u32.to_le_bytes());
        h[52..56].copy_from_slice(&len.to_le_bytes());
        fs::write(fd.join("ring.header"), &h).unwrap();
        let mut d = Vec::new();
        for c in 0..2u32 {
            for i in 0..len {
                d.extend_from_slice(&((c * 10000 + i) as f32).to_le_bytes());
            }
        }
        fs::write(fd.join("ring.data"), d).unwrap();
        let info = find_flow(&base, "Master Bus").unwrap();
        assert_eq!(info.layout, Layout::TapRing);
        let mut r = Reader::open(&info).unwrap();
        r.set_latency(100);
        assert_eq!(r.head(), 700);
        let (mut a, mut b) = (vec![0f32; 10], vec![0f32; 10]);
        r.read(&mut [&mut a[..], &mut b[..]], 48000.0);
        assert_eq!(a[0], 600.0);
        assert_eq!(b[9], 10609.0);
    }

    #[test]
    fn a_clock_locked_writer_sits_at_media_time() {
        let base = scratch("clock");
        let mut w = Writer::create(&base, &spec(&new_uuid(), 1, 48000)).unwrap();
        w.write(&[&[0.25f32; 480]]);
        let now = media_index(tai_ns(), 48000);
        assert!(now.abs_diff(w.head_index()) < 2400, "head {} vs media time {}", w.head_index(), now);
    }

    #[test]
    fn uuids_are_v4_and_differ() {
        let (a, b) = (new_uuid(), new_uuid());
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
    }
}
