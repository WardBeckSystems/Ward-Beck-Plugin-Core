// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Reader: plays an MXL (Media eXchange Layer) flow into a plugin, a fixed latency behind its writer.

use crate::{ring_bytes, FlowInformation, Layout, HEAD_INDEX_AT};
use memmap2::{Mmap, MmapOptions};
use std::fs::File;
use std::io;
use std::sync::atomic::{fence, Ordering};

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
    pub information: FlowInformation,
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
    pub fn open(flow: &FlowInformation) -> io::Result<Reader> {
        let (header_name, ring_name) = match flow.layout {
            Layout::Continuous => ("data", "channels"),
            Layout::TapRing => ("ring.header", "ring.data"),
        };
        let header_file = File::open(flow.directory.join(header_name))?;
        let ring_file = File::open(flow.directory.join(ring_name))?;
        // `FlowInformation`'s fields are public: it need not have come from `flow_at`.
        let needed_size = ring_bytes(flow.channels, flow.ring_length)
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
        let latency = DEFAULT_LATENCY.min(flow.ring_length / 4) as f64;
        Ok(Reader {
            information: flow.clone(),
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
        let most = self.information.ring_length / 2;
        self.latency = frames.clamp(most.min(64), most) as f64;
        self.locked = false;
    }

    pub fn latency(&self) -> usize {
        self.latency as usize
    }

    /// The writer's head as a ring position (and, for the continuous layout, the absolute index).
    pub fn head(&self) -> u64 {
        let raw = unsafe {
            match self.information.layout {
                Layout::Continuous => u64::from_le_bytes(std::ptr::read_volatile(self.header.as_ptr().add(HEAD_INDEX_AT) as *const [u8; 8])),
                Layout::TapRing => u32::from_le_bytes(std::ptr::read_volatile(self.header.as_ptr().add(8) as *const [u8; 4])) as u64,
            }
        };
        fence(Ordering::Acquire);
        raw
    }

    /// Is the flow still there (its writer has not removed it)?
    pub fn present(&self) -> bool {
        self.information.directory.join("flow_def.json").is_file()
    }

    pub fn state(&self) -> ReadState {
        if self.locked {
            ReadState::Locked
        } else {
            ReadState::Waiting
        }
    }

    fn sample(&self, channel: usize, frame: usize) -> f32 {
        let offset = (channel * self.information.ring_length + frame) * 4;
        f32::from_le_bytes([self.ring[offset], self.ring[offset + 1], self.ring[offset + 2], self.ring[offset + 3]])
    }

    /// Fills `out` (the plugin's output channels, all the same length) from the flow at `host_rate`.
    /// A mono flow fills every output; extra flow channels are left out. Silence while the writer is still.
    pub fn read(&mut self, out: &mut [&mut [f32]], host_rate: f32) {
        let frame_count = out.iter().map(|channel| channel.len()).min().unwrap_or(0);
        if frame_count == 0 {
            return;
        }
        let ring_length = self.information.ring_length as f64;
        let head_absolute = self.head();
        let head = (head_absolute % self.information.ring_length as u64) as f64;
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
        let step = self.information.rate as f64 / host_rate.max(1.0) as f64;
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
        let flow_channels = self.information.channels;
        for (output_index, output_channel) in out.iter_mut().enumerate() {
            let flow_channel = output_index.min(flow_channels - 1);
            let mut position = self.cursor;
            for sample in output_channel.iter_mut().take(frame_count) {
                let whole_position = position.floor();
                let fraction = (position - whole_position) as f32;
                let earlier_frame = whole_position as usize % self.information.ring_length;
                let later_frame = (earlier_frame + 1) % self.information.ring_length;
                *sample = self.sample(flow_channel, earlier_frame) * (1.0 - fraction) + self.sample(flow_channel, later_frame) * fraction;
                position += step;
            }
        }
        self.cursor = (self.cursor + frame_count as f64 * step).rem_euclid(ring_length);
    }
}
