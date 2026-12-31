// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WBS (Ward-Beck Systems) MXL (Media eXchange Layer) Bridge: a VST3 / CLAP (CLever Audio Plug-in) insert that is a conduit to MXL (docs/MXL-BRIDGE.md).
//!
//! - **SEND**: what the track plays goes into this instance's own MXL flow (domain "Ward-Beck Plugins"), and on
//!   through untouched. The Audio Tap and XTM (Ward-Beck XTM console) see the flow like any other: route it, meter it, transmit it.
//! - **RETURN**: the track plays a chosen MXL flow instead (the Tap's program bus, a Bit Spitter, a CBC (Canadian Broadcasting Corporation) flow,
//!   another plugin's SEND), at the RETURN level, a fixed latency behind its writer (reported to the host).
//!
//! SEND and RETURN together are an insert loop through MXL. Opening flows and scanning for them happen on the
//! bridge's own thread; the audio thread only copies through memory maps.

mod editor;

use nih_plug::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;
use std::path::{Path, PathBuf};
use wbs_mxl::{FlowInformation, FlowSpecification, ReadState, Reader, Track, Writer};

/// Lamp states handed to the panel.
pub const LAMP_OFF: u8 = 0;
pub const LAMP_WAIT: u8 = 1;
pub const LAMP_ON: u8 = 2;

#[derive(Params)]
pub struct BridgeParameters {
    #[persist = "editor-state"]
    pub editor_state: Arc<wbs_panel::nih_plug_egui::EguiState>,
    /// This instance's SEND flow UUID (Universally Unique Identifier), made once and kept with the session.
    #[persist = "send-flow"]
    pub send_flow: RwLock<String>,
    /// The flow RETURN plays (UUID, folder or label).
    #[persist = "return-flow"]
    pub return_flow: RwLock<String>,
    #[id = "send"]
    pub send: BoolParam,
    #[id = "return"]
    pub return_enabled: BoolParam,
    #[id = "level"]
    pub level: FloatParam,
}

impl Default for BridgeParameters {
    fn default() -> Self {
        BridgeParameters {
            editor_state: editor::default_state(),
            send_flow: RwLock::new(String::new()),
            return_flow: RwLock::new(String::new()),
            send: BoolParam::new("SEND", true),
            return_enabled: BoolParam::new("RETURN", false),
            level: FloatParam::new("RETURN LEVEL", util::db_to_gain(0.0), FloatRange::Skewed {
                min: util::db_to_gain(-60.0),
                max: util::db_to_gain(12.0),
                factor: FloatRange::gain_skew_factor(-60.0, 12.0),
            })
            .with_smoother(SmoothingStyle::Logarithmic(20.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

/// What the bridge's thread and the panel share with the audio thread.
#[derive(Default)]
pub struct Shared {
    /// The flows found under the MXL root, for the panel's picker (refreshed every 2 s).
    pub flows: Mutex<Vec<FlowInformation>>,
    /// The open RETURN reader; the audio thread only ever `try_lock`s it.
    pub reader: Mutex<Option<Reader>>,
    pub send_lamp: AtomicU8,
    pub return_lamp: AtomicU8,
    /// The SEND flow's label, for the panel.
    pub send_label: Mutex<String>,
    /// The SEND flow's folder (while it is open), where the DAW's script puts `track.json`.
    pub send_directory: Mutex<Option<PathBuf>>,
    /// The track last written into the SEND flow's `flow_def.json` (None: none known).
    pub track: Mutex<Option<Track>>,
    pub stop: AtomicBool,
    pub host_rate: AtomicU32,
}

pub struct BridgePlugin {
    params: Arc<BridgeParameters>,
    shared: Arc<Shared>,
    writer: Option<Writer>,
    worker: Option<JoinHandle<()>>,
    rate: f32,
    latency: u32,
    scratch: Vec<f32>,
    /// the check-in with the local Audio Tap (None until the host first activates the plug-in)
    check_in: Option<wbs_panel::CheckIn>,
}

impl Default for BridgePlugin {
    fn default() -> Self {
        BridgePlugin {
            params: Arc::new(BridgeParameters::default()),
            shared: Arc::new(Shared::default()),
            writer: None,
            worker: None,
            rate: 48000.0,
            latency: 0,
            scratch: Vec::new(),
            check_in: None,
        }
    }
}

/// The application the plugin runs in, from its program file ("reaper" → "REAPER"), or "WBS MXL BRIDGE" when that
/// cannot be read. Why: a SEND flow shows up under the application's name as a source (user, 2026-12-14: "THE
/// APPLICATION NAME SHOULD SHOW UP AS A SOURCE": the Stream Manager finds a flow by its label).
fn host_application() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|program| program.file_stem().map(|stem| stem.to_string_lossy().trim().to_uppercase()))
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "WBS MXL BRIDGE".into())
}

/// "REAPER 3F2A": the label a SEND flow carries, the host application and the start of the flow's UUID.
fn send_label(id: &str) -> String {
    format!("{} {}", host_application(), id[..id.len().min(4)].to_uppercase())
}

/// What the SEND flow says it is: "SEND of a WBS MXL Bridge plugin in REAPER", with the track when one is known.
fn send_description(track: Option<&Track>) -> String {
    match track {
        Some(known_track) if !known_track.project.is_empty() => format!("Track {} \"{}\" of {} in {}: SEND of a WBS MXL Bridge plugin (Ward-Beck Plugin Core)", known_track.number, known_track.name, known_track.project, host_application()),
        Some(known_track) => format!("Track {} \"{}\" in {}: SEND of a WBS MXL Bridge plugin (Ward-Beck Plugin Core)", known_track.number, known_track.name, host_application()),
        None => format!("SEND of a WBS MXL Bridge plugin in {} (Ward-Beck Plugin Core)", host_application()),
    }
}

/// Names the SEND flow in `dir` after its track ("REAPER 3 KICK"), from the `track.json` the DAW's script writes
/// there, when the track changed (or `force`). Why: the track moves with the flow, so the MXL knows what it is
/// (user, 2026-12-14); a track renamed or moved in the DAW renames the flow within a second or two.
fn name_from_track(shared: &Shared, id: &str, directory: &Path, force: bool) {
    let track = Track::read(directory);
    let mut last = shared.track.lock().unwrap();
    if !force && *last == track {
        return;
    }
    let label = track.as_ref().map(|known_track| known_track.label(&host_application())).unwrap_or_else(|| send_label(id));
    if wbs_mxl::relabel(directory, &label, &send_description(track.as_ref()), track.as_ref()).is_ok() {
        *shared.send_label.lock().unwrap() = label;
        *last = track;
    }
}

impl BridgePlugin {
    /// Makes this instance's SEND flow (off the audio thread). A UUID another instance already holds (a duplicated
    /// track carries the same state) gets a new one.
    fn open_writer(&mut self, channels: usize, maximum_block: usize) {
        self.writer = None;
        let base = wbs_mxl::shared_memory_base();
        for _ in 0..2 {
            let mut id = self.params.send_flow.read().unwrap().clone();
            if id.is_empty() {
                id = wbs_mxl::new_uuid();
                *self.params.send_flow.write().unwrap() = id.clone();
            }
            let flow_specification = FlowSpecification {
                id: id.clone(),
                label: send_label(&id),
                description: send_description(None),
                channels,
                rate: self.rate.round() as u32,
                ring_length: 0,
                quantum: maximum_block.max(1),
            };
            match Writer::create(&base, &flow_specification) {
                Ok(writer) => {
                    *self.shared.send_label.lock().unwrap() = flow_specification.label;
                    *self.shared.send_directory.lock().unwrap() = Some(writer.directory().to_path_buf());
                    // a flow made again (new rate, new block size) keeps its track's name
                    name_from_track(&self.shared, &id, writer.directory(), true);
                    self.writer = Some(writer);
                    return;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    self.params.send_flow.write().unwrap().clear(); // a copy of another instance: a flow of its own
                }
                Err(error) => {
                    nih_log!("WBS MXL Bridge: cannot make the SEND flow under {}: {error}", base.display());
                    return;
                }
            }
        }
    }

    /// The bridge's thread: scans for flows and (re)opens the RETURN flow, so the audio thread never touches a file.
    fn start_worker(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let (params, shared) = (self.params.clone(), self.shared.clone());
        self.worker = std::thread::Builder::new()
            .name("wbs-mxl-bridge".into())
            .spawn(move || {
                let base = wbs_mxl::shared_memory_base();
                let mut tick = 0u32;
                while !shared.stop.load(Ordering::Relaxed) {
                    if tick % 2 == 0 {
                        let directory = shared.send_directory.lock().unwrap().clone();
                        if let Some(directory) = directory {
                            name_from_track(&shared, &params.send_flow.read().unwrap(), &directory, false);
                        }
                    }
                    if tick % 4 == 0 {
                        let mine = params.send_flow.read().unwrap().clone();
                        let flows: Vec<FlowInformation> = wbs_mxl::list_flows(&base).into_iter().filter(|flow| flow.id != mine).collect();
                        *shared.flows.lock().unwrap() = flows;
                    }
                    tick = tick.wrapping_add(1);
                    let want = params.return_flow.read().unwrap().clone();
                    let wanted = params.return_enabled.value() && !want.is_empty();
                    let ok = {
                        let reader = shared.reader.lock().unwrap();
                        match reader.as_ref() {
                            Some(reader) => wanted && (reader.information.id == want || reader.information.label == want) && reader.present(),
                            None => !wanted,
                        }
                    };
                    if !ok {
                        let next = if wanted {
                            wbs_mxl::find_flow(&base, &want).and_then(|flow| Reader::open(&flow).ok())
                        } else {
                            None
                        };
                        // swapped in under the lock; the old reader is dropped here, off the audio thread
                        let old = std::mem::replace(&mut *shared.reader.lock().unwrap(), next);
                        drop(old);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .ok();
    }
}

impl Drop for BridgePlugin {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Plugin for BridgePlugin {
    const NAME: &'static str = "WBS MXL Bridge";
    const VENDOR: &'static str = "Ward-Beck Systems";
    const URL: &'static str = "https://ward-beck.ca";
    const EMAIL: &'static str = "info@ward-beck.ca";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(&mut self, layout: &AudioIOLayout, configuration: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        // the check-in with the local Audio Tap, once for each instance (user, 2026-12-19: plug-ins running in a DAW
        // (Digital Audio Workstation) "check in" with the local Audio Tap, so the XTM's M5212 DOWNLOADS can list them)
        if self.check_in.is_none() {
            self.check_in = Some(wbs_panel::CheckIn::start("MXL", "Bridge", wbs_panel::format_of(context.plugin_api()), Self::VERSION));
        }
        self.rate = configuration.sample_rate;
        self.shared.host_rate.store(configuration.sample_rate.to_bits(), Ordering::Relaxed);
        let channel_count = layout.main_output_channels.map(|count| count.get() as usize).unwrap_or(2);
        self.scratch = vec![0.0; configuration.max_buffer_size as usize];
        self.open_writer(channel_count, configuration.max_buffer_size as usize);
        self.start_worker();
        true
    }

    fn process(&mut self, buffer: &mut Buffer, _auxiliary: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let channels = buffer.as_slice();
        // SEND: the track as it comes in
        let sending = self.params.send.value() && self.writer.is_some();
        if sending {
            if let Some(writer) = self.writer.as_mut() {
                match channels.len() {
                    0 => {}
                    1 => writer.write(&[&*channels[0]]),
                    _ => writer.write(&[&*channels[0], &*channels[1]]),
                }
            }
        }
        self.shared.send_lamp.store(if sending { LAMP_ON } else { LAMP_OFF }, Ordering::Relaxed);

        // RETURN: the chosen flow in its place
        let mut lamp = LAMP_OFF;
        let mut latency = 0u32;
        if self.params.return_enabled.value() {
            lamp = LAMP_WAIT;
            let mut played = false;
            if let Ok(mut slot) = self.shared.reader.try_lock() {
                if let Some(reader) = slot.as_mut() {
                    reader.read(channels, self.rate);
                    played = true;
                    latency = (reader.latency() as f32 * self.rate / reader.information.rate.max(1) as f32).round() as u32;
                    if reader.state() == ReadState::Locked {
                        lamp = LAMP_ON;
                    }
                }
            }
            if !played {
                channels.iter_mut().for_each(|channel| channel.iter_mut().for_each(|sample| *sample = 0.0));
            }
            // the RETURN level, smoothed
            let sample_count = channels.first().map(|channel| channel.len()).unwrap_or(0).min(self.scratch.len());
            let gains = &mut self.scratch[..sample_count];
            self.params.level.smoothed.next_block(gains, sample_count);
            for channel in channels.iter_mut() {
                for (sample, gain) in channel.iter_mut().zip(gains.iter()) {
                    *sample *= gain;
                }
            }
        }
        self.shared.return_lamp.store(lamp, Ordering::Relaxed);
        if latency != self.latency {
            self.latency = latency;
            context.set_latency_samples(latency);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BridgePlugin {
    const CLAP_ID: &'static str = "ca.ward-beck.mxl-bridge";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Ward-Beck MXL Bridge: SEND the track into an MXL flow, RETURN any MXL flow into the track");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://github.com/WardBeckSystems/Ward-Beck-Plugin-Core/blob/main/docs/MXL-BRIDGE.md");
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Utility];
}

impl Vst3Plugin for BridgePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"WBS-MXL-Bridge01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_clap!(BridgePlugin);
nih_export_vst3!(BridgePlugin);
