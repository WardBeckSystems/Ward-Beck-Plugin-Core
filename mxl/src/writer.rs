// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Writer: the MXL (Media eXchange Layer) flow a plugin makes and writes, and the track it comes from. JSON
//! (JavaScript Object Notation) describes the flow.

use crate::{claim_private_folder, open_options, read_json, ring_bytes, tai_nanoseconds, uuid_bytes, write_file};
use crate::{DATA_HEADER_LENGTH, HEAD_INDEX_AT, PLUGINS_DOMAIN, PLUGINS_DOMAIN_ID, PLUGINS_DOMAIN_LABEL, RING_SECONDS};
use memmap2::{MmapMut, MmapOptions};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, Ordering};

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
    let now = tai_nanoseconds();
    put(0xD0, &now.to_le_bytes());
    put(0xD8, &now.to_le_bytes());
    raw
}

// ---------------------------------------------------------------------------------------------
// Writer

/// What a plugin's flow is.
#[derive(Clone, Debug)]
pub struct FlowSpecification {
    /// The flow's universally unique identifier (kept in the plugin's state so a session writes to the same flow every time).
    pub id: String,
    pub label: String,
    pub description: String,
    pub channels: usize,
    pub rate: u32,
    /// Frames in the ring; 0 = [`RING_SECONDS`] at `rate`.
    pub ring_length: usize,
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
    pub fn create(base: &Path, specification: &FlowSpecification) -> io::Result<Writer> {
        let channel_count = specification.channels.max(1);
        let ring_length =
            if specification.ring_length > 0 { specification.ring_length } else { RING_SECONDS * specification.rate.max(1) as usize };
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
            head: media_index(tai_nanoseconds(), rate),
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
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames in the ring (the name stays short: callers in other repositories use it).
    pub fn ring_length(&self) -> usize {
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
            let wanted_head = media_index(tai_nanoseconds(), self.rate).saturating_sub(frame_count as u64);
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
            std::ptr::write_volatile(self.header.as_mut_ptr().add(0xD8) as *mut [u8; 8], tai_nanoseconds().to_le_bytes());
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
