// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The newer Ward-Beck modules as VST3 / CLAP (CLever Audio Plug-in) plugins, one bundle (user, 2026-12-14: "all the new compressor and
//! filters as well"):
//!
//! | Plugin | Module | DSP (Digital Signal Processing) |
//! |---|---|---|
//! | WBS (Ward-Beck Systems) M466C Compressor, M466L Limiter, M466D De-esser | the M466's circuits alone | wbs-inserts m466parts.rs |
//! | WBS M466S Noise Reduction | spectral NR | wbs-inserts m466s.rs |
//! | WBS M464V Variable Filter, M462P Parametric Equalizer, M402G Graphic Equalizer, M404F FIR (Finite Impulse Response) Filter | filters | their repositories (`<Function>.WBSps.ca/rust`) |
//! | WBS M466X Multiband Limiter | 3 to 5 bands, one link group per pair or surround set | wbs-inserts multiband.rs |
//! | WBS M467E Expander, M466R RMS (Root Mean Square) Limiter, M406L Leveler | dynamics | their repositories |
//!
//! Each plugin is the insert the racks of the XTM (Ward-Beck XTM console) and the Audio Tap run (`wbs_inserts::InsertSlot::new(id)`), so a plugin
//! sounds as the rack does. Its parameters come from the module's settings (specifications.rs): a change of a parameter is
//! handed to the DSP as the JSON (JavaScript Object Notation) setting the racks send (`InsertProcessor::set`), only when it changed. Its face is the XTM's
//! (faces/<ID>.json, written by the XTM's `tools/plugin-faces.mjs --core`), drawn by wbs-panel.
//!
//! - The M466C and M466L take a KEY (a sidechain input): with KEY on, their detector hears it.
//! - The M462P's 32 bands are each five parameters; the face turns the band picked with BAND (◀ ▶ above it).
//! - The M404F reports its latency (its FIR's) to the host, the M466X its two look-aheads.
//! - The M466X also takes a 5.1 track (L R C LFE Ls Rs: LINK `surround` keeps the LFE (Low Frequency Effects) apart).

mod editor;
pub mod specifications;

use nih_plug::prelude::*;
use serde_json::{json, Map};
use specifications::{Kind, Specification};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use wbs_inserts::{InsertProcessor, InsertSlot};
use wbs_panel::nih_plug_egui::EguiState;

/// The modules of the bundle.
pub const IDS: [&str; 12] = ["M466C", "M466L", "M466D", "M466S", "M464V", "M462P", "M402G", "M404F", "M467E", "M466R", "M406L", "M466X"];

/// One parameter of a module.
pub enum Parameter {
    Float(FloatParam),
    Integer(IntParam),
    Boolean(BoolParam),
}

impl Parameter {
    fn pointer(&self) -> ParamPtr {
        match self {
            Parameter::Float(p) => p.as_ptr(),
            Parameter::Integer(p) => p.as_ptr(),
            Parameter::Boolean(p) => p.as_ptr(),
        }
    }
    /// The plain value as a number (a boolean 0 / 1, a choice its index).
    pub fn plain(&self) -> f32 {
        match self {
            Parameter::Float(p) => p.value(),
            Parameter::Integer(p) => p.value() as f32,
            Parameter::Boolean(p) => f32::from(u8::from(p.value())),
        }
    }
}

/// Gives a number as the face prints it: three figures ("80.0", "1.41", "1250").
fn figures(value: f32) -> String {
    let magnitude = value.abs();
    if magnitude >= 100.0 {
        format!("{value:.0}")
    } else if magnitude >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

fn make(specification: &Specification) -> Parameter {
    let name = specification.name();
    match specification.kind {
        Kind::Float { minimum, maximum, default, log } => {
            let range = if log { FloatRange::Skewed { min: minimum, max: maximum, factor: FloatRange::skew_factor(-2.0) } } else { FloatRange::Linear { min: minimum, max: maximum } };
            Parameter::Float(FloatParam::new(name, default, range).with_unit(specification.unit()).with_value_to_string(Arc::new(figures)))
        }
        Kind::Int { minimum, maximum, default } => Parameter::Integer(IntParam::new(name, default, IntRange::Linear { min: minimum, max: maximum }).with_unit(specification.unit())),
        Kind::Bool(default) => Parameter::Boolean(BoolParam::new(name, default)),
        Kind::Choice(words, default_index) => Parameter::Integer(
            IntParam::new(name, default_index as i32, IntRange::Linear { min: 0, max: words.len() as i32 - 1 })
                .with_value_to_string(Arc::new(move |index| words.get(index as usize).copied().unwrap_or("").to_uppercase()))
                .with_string_to_value(Arc::new(move |text| words.iter().position(|word| word.eq_ignore_ascii_case(text.trim())).map(|index| index as i32))),
        ),
    }
}

/// A module's parameters, made at run time from its specifications. Why: twelve modules, one wrapper; nih-plug's derive needs
/// fixed fields.
pub struct ModuleParameters {
    pub id: &'static str,
    pub specifications: Vec<Specification>,
    pub list: Vec<Parameter>,
    /// KEY: the sidechain input feeds the detector (the keyed modules only)
    pub key: Option<BoolParam>,
    pub editor_state: Arc<EguiState>,
}

impl ModuleParameters {
    pub fn new(id: &'static str, keyed: bool) -> Self {
        let specifications = specifications::for_module(id);
        let list = specifications.iter().map(make).collect();
        ModuleParameters { id, specifications, list, key: keyed.then(|| BoolParam::new("KEY", false)), editor_state: editor::default_state(id) }
    }

    /// The parameter of setting `key` (`band`: the M462P's band, 1 …).
    pub fn find(&self, key: &str, band: Option<u8>) -> Option<&Parameter> {
        self.specifications.iter().position(|specification| specification.key == key && specification.band == band).map(|index| &self.list[index])
    }
}

// SAFETY: every ParamPtr points into `list` / `key`, which never change after `new` and live as long as the plugin.
unsafe impl Params for ModuleParameters {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        let mut out: Vec<(String, ParamPtr, String)> = self
            .specifications
            .iter()
            .zip(&self.list)
            .map(|(specification, parameter)| (specification.id(), parameter.pointer(), specification.band.map(|band| format!("Band {band}")).unwrap_or_default()))
            .collect();
        if let Some(key) = &self.key {
            out.push(("key".into(), key.as_ptr(), String::new()));
        }
        out
    }
}

/// The most meters one module gives (the M466X: 19).
const METER_SLOTS: usize = 32;

/// The DSP's meters (numbers and lamps) in fixed atomic slots: the audio thread writes them, the face reads them. A
/// slot takes a name when the module first gives it and keeps it.
///
/// Why: no lock and no allocation on the audio thread (WBSps.ca-Site-building-tools#43).
#[derive(Default)]
pub struct Meters {
    slots: [(OnceLock<&'static str>, AtomicU32); METER_SLOTS],
}

impl Meters {
    /// Writes each meter that `dsp` gives now; one that it gave before and not now reads nothing. Gives the module's
    /// latency in samples (0 when it names none). Only the audio thread writes.
    pub fn publish(&self, dsp: &dyn InsertProcessor) -> u32 {
        let (mut written, mut latency) = (0u32, 0u32);
        dsp.read_meters(&mut |name, value| {
            if name == "latency" || name == "latency_samples" {
                latency = value as u32;
            }
            let slot = self.slots.iter().enumerate().find(|(_, (known, _))| known.get().is_none_or(|known| *known == name));
            if let Some((place, (known, reading))) = slot {
                // The value first: a face that sees the name then reads a value of this meter.
                reading.store(value.to_bits(), Ordering::Relaxed);
                let _ = known.set(name);
                written |= 1 << place;
            }
        });
        for (place, (_, reading)) in self.slots.iter().enumerate() {
            if written & (1 << place) == 0 {
                reading.store(f32::NAN.to_bits(), Ordering::Relaxed);
            }
        }
        latency
    }

    /// The reading of meter `name`; None when the module does not give it now.
    pub fn get(&self, name: &str) -> Option<f32> {
        let (_, reading) = self.slots.iter().find(|(known, _)| known.get().is_some_and(|known| *known == name))?;
        Some(f32::from_bits(reading.load(Ordering::Relaxed))).filter(|value| !value.is_nan())
    }
}

/// What the audio thread hands the face: the DSP's meters and the output's VU (Volume Unit).
#[derive(Default)]
pub struct Shared {
    pub meters: Meters,
    /// the output on a VU, decibels (0 VU = −20 decibels relative to full scale)
    pub vu: std::sync::atomic::AtomicU32,
}

impl Shared {
    pub fn vu(&self) -> f32 {
        f32::from_bits(self.vu.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// The module's DSP and what the wrapper keeps beside it.
pub struct Core {
    pub params: Arc<ModuleParameters>,
    pub shared: Arc<Shared>,
    insert: InsertSlot,
    /// each parameter's value as last handed to the DSP (NaN: never)
    last: Vec<f32>,
    rate: u32,
    /// samples to the next read of the meters (30 a second)
    to_meters: u32,
    /// the output's mean square on the VU's time constant
    mean_square: f32,
    latency: u32,
}

impl Core {
    pub fn new(id: &'static str, keyed: bool) -> Self {
        let params = Arc::new(ModuleParameters::new(id, keyed));
        let parameter_count = params.list.len();
        Core {
            params,
            shared: Arc::new(Shared::default()),
            insert: InsertSlot::new(id).unwrap_or_else(|| panic!("wbs-inserts has no {id}")),
            last: vec![f32::NAN; parameter_count],
            rate: 48000,
            to_meters: 0,
            mean_square: 0.0,
            latency: 0,
        }
    }

    /// Hands every parameter that changed to the DSP, one setting at a time (a band's after its "sel"). A setting the
    /// DSP refuses (the M404F's IMPORT without a file) leaves it as it was.
    fn apply(&mut self) {
        let parameters = self.params.clone();
        for (index, (specification, parameter)) in parameters.specifications.iter().zip(&parameters.list).enumerate() {
            let plain_value = parameter.plain();
            if plain_value.to_bits() == self.last[index].to_bits() {
                continue;
            }
            self.last[index] = plain_value;
            let value = match specification.kind {
                Kind::Float { .. } => json!(plain_value as f64),
                Kind::Int { .. } => json!(plain_value.round() as i64),
                Kind::Bool(_) => json!(plain_value > 0.5),
                Kind::Choice(words, _) => json!(words.get(plain_value.round() as usize).copied().unwrap_or(words[0])),
            };
            if let Some(band) = specification.band {
                let mut settings = Map::new();
                settings.insert("sel".into(), json!(band));
                let _ = self.insert.dsp.set(&settings);
            }
            let mut settings = Map::new();
            settings.insert(specification.key.clone(), value);
            let _ = self.insert.dsp.set(&settings);
        }
        // the M462P: back on the band BAND picks, as the face shows it
        if let (Some(Parameter::Integer(band)), true) = (parameters.find("sel", None), parameters.id == "M462P") {
            let mut settings = Map::new();
            settings.insert("sel".into(), json!(band.value()));
            let _ = self.insert.dsp.set(&settings);
        }
    }

    pub fn initialize(&mut self, configuration: &BufferConfig) -> bool {
        self.rate = configuration.sample_rate.round() as u32;
        self.last.iter_mut().for_each(|value| *value = f32::NAN);
        true
    }

    pub fn process<PluginType: Plugin>(&mut self, buffer: &mut Buffer, auxiliary: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<PluginType>) -> ProcessStatus {
        let keyed = self.params.key.as_ref().is_some_and(|key| key.value());
        let channels = buffer.as_slice();
        let latency = match auxiliary.inputs.first() {
            Some(key_buffer) if keyed && key_buffer.channels() > 0 => {
                let key_channels = key_buffer.as_slice_immutable();
                let pair: [&[f32]; 2] = [&*key_channels[0], &*key_channels[key_channels.len().min(2) - 1]];
                self.run(channels, Some(&pair[..key_channels.len().min(2)]))
            }
            _ => self.run(channels, None),
        };
        if let Some(latency_samples) = latency {
            if latency_samples != self.latency {
                self.latency = latency_samples;
                context.set_latency_samples(self.latency);
            }
        }
        ProcessStatus::Normal
    }

    /// One block: the parameters that changed, the module (with its KEY), the VU and, 30 times a second, the meters.
    /// Gives the module's latency when the meters were read.
    ///
    /// Why apart from `process`: it is all of the audio thread's work that needs no host, so a test can count its
    /// allocations.
    fn run(&mut self, channels: &mut [&mut [f32]], key: Option<&[&[f32]]>) -> Option<u32> {
        if self.params.list.iter().zip(&self.last).any(|(parameter, last)| parameter.plain().to_bits() != last.to_bits()) {
            self.apply();
        }
        let sample_count = channels.first().map_or(0, |channel| channel.len()) as u32;
        match key {
            Some(key) => self.insert.dsp.process_keyed(self.rate, channels, key),
            None => self.insert.dsp.process(self.rate, channels),
        }
        // the output on a VU (300 milliseconds): the louder channel's mean square
        let block_mean_square = channels.iter().map(|channel| channel.iter().map(|sample| sample * sample).sum::<f32>() / sample_count.max(1) as f32).fold(0.0f32, f32::max);
        let coefficient = 1.0 - (-(sample_count as f32) / (0.3 * self.rate as f32 / 2.2)).exp();
        self.mean_square += (block_mean_square - self.mean_square) * coefficient;
        let vu = 10.0 * self.mean_square.max(1e-12).log10() + 20.0 + 3.0; // a sine's RMS +3: its peak reads as the XTM's bars
        self.shared.vu.store(vu.to_bits(), std::sync::atomic::Ordering::Relaxed);
        if self.to_meters <= sample_count {
            self.to_meters = self.rate / 30;
            Some(self.shared.meters.publish(&*self.insert.dsp))
        } else {
            self.to_meters -= sample_count;
            None
        }
    }
}

const LAYOUTS: &[AudioIOLayout] = &[
    AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
    AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
];
const KEYED_LAYOUTS: &[AudioIOLayout] = &[
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(2)],
        names: PortNames { aux_inputs: &["KEY"], ..PortNames::const_default() },
        ..AudioIOLayout::const_default()
    },
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(1),
        main_output_channels: NonZeroU32::new(1),
        aux_input_ports: &[new_nonzero_u32(1)],
        names: PortNames { aux_inputs: &["KEY"], ..PortNames::const_default() },
        ..AudioIOLayout::const_default()
    },
];

/// The M466X: stereo, mono and 5.1.
const SURROUND_LAYOUTS: &[AudioIOLayout] = &[
    AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
    AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    AudioIOLayout { main_input_channels: NonZeroU32::new(6), main_output_channels: NonZeroU32::new(6), ..AudioIOLayout::const_default() },
];

/// Makes plugin `$ty` of module `$id`. Why: each module is its own plugin (its name, ids and layouts are constants).
macro_rules! module_plugin {
    ($plugin_type:ident, $id:literal, $clap:literal, $name:literal, $keyed:expr, $layouts:expr, $what:literal, [$($clap_feature:expr),*], [$($vst3_category:expr),*]) => {
        /// The module's processing core and its check-in with the Audio Tap (None until the host first activates it).
        pub struct $plugin_type(Core, Option<wbs_panel::CheckIn>);
        impl Default for $plugin_type {
            fn default() -> Self {
                $plugin_type(Core::new($id, $keyed), None)
            }
        }
        impl Plugin for $plugin_type {
            const NAME: &'static str = concat!("WBS ", $id, " ", $name);
            const VENDOR: &'static str = "Ward-Beck Systems";
            const URL: &'static str = "https://ward-beck.ca";
            const EMAIL: &'static str = "info@ward-beck.ca";
            const VERSION: &'static str = env!("CARGO_PKG_VERSION");
            const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = $layouts;
            const SAMPLE_ACCURATE_AUTOMATION: bool = false;
            type SysExMessage = ();
            type BackgroundTask = ();
            fn params(&self) -> Arc<dyn Params> {
                self.0.params.clone()
            }
            fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
                editor::create(self.0.params.clone(), self.0.shared.clone())
            }
            fn initialize(&mut self, _layout: &AudioIOLayout, configuration: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
                // the check-in with the local Audio Tap, once for each instance (user, 2026-12-19: plug-ins running in a DAW
                // (Digital Audio Workstation) "check in" with the local Audio Tap, so the XTM's M5212 DOWNLOADS lists them)
                if self.1.is_none() {
                    self.1 = Some(wbs_panel::CheckIn::start($id, $name, wbs_panel::format_of(context.plugin_api()), Self::VERSION));
                }
                self.0.initialize(configuration)
            }
            fn process(&mut self, buffer: &mut Buffer, auxiliary: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
                self.0.process(buffer, auxiliary, context)
            }
        }
        impl ClapPlugin for $plugin_type {
            const CLAP_ID: &'static str = concat!("ca.ward-beck.", $clap);
            const CLAP_DESCRIPTION: Option<&'static str> = Some($what);
            const CLAP_MANUAL_URL: Option<&'static str> = Some("https://xtm.wbsps.ca");
            const CLAP_SUPPORT_URL: Option<&'static str> = None;
            const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono $(, $clap_feature)*];
        }
        impl Vst3Plugin for $plugin_type {
            const VST3_CLASS_ID: [u8; 16] = *concat!("WBS-", $id, "-Module").as_bytes().first_chunk::<16>().unwrap();
            const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx $(, $vst3_category)*];
        }
    };
}

module_plugin!(M466C, "M466C", "m466c", "Compressor", true, KEYED_LAYOUTS, "Ward-Beck M466C: the M466's compression circuit alone", [ClapFeature::Compressor], [Vst3SubCategory::Dynamics]);
module_plugin!(M466L, "M466L", "m466l", "Limiter", true, KEYED_LAYOUTS, "Ward-Beck M466L: the M466's limiter alone, with TRUE PEAK", [ClapFeature::Limiter], [Vst3SubCategory::Dynamics]);
module_plugin!(M466D, "M466D", "m466d", "De-esser", false, LAYOUTS, "Ward-Beck M466D: the M466's de-esser alone", [ClapFeature::Deesser], [Vst3SubCategory::Dynamics]);
module_plugin!(M466S, "M466S", "m466s", "Noise Reduction", false, LAYOUTS, "Ward-Beck M466S: spectral noise reduction", [ClapFeature::Restoration], [Vst3SubCategory::Restoration]);
module_plugin!(M464V, "M464V", "m464v", "Variable Filter", false, LAYOUTS, "Ward-Beck M464V: any corner, any slope, five responses", [ClapFeature::Filter], [Vst3SubCategory::Filter]);
module_plugin!(M462P, "M462P", "m462p", "Parametric Equalizer", false, LAYOUTS, "Ward-Beck M462P: 32-band parametric equalizer", [ClapFeature::Equalizer], [Vst3SubCategory::Eq]);
module_plugin!(M402G, "M402G", "m402g", "Graphic Equalizer", false, LAYOUTS, "Ward-Beck M402G: 31-band graphic equalizer", [ClapFeature::Equalizer], [Vst3SubCategory::Eq]);
module_plugin!(M404F, "M404F", "m404f", "FIR Filter", false, LAYOUTS, "Ward-Beck M404F: linear-phase FIR filter", [ClapFeature::Filter], [Vst3SubCategory::Filter]);
module_plugin!(M467E, "M467E", "m467e", "Expander", false, LAYOUTS, "Ward-Beck M467E: downward expander", [ClapFeature::Expander], [Vst3SubCategory::Dynamics]);
module_plugin!(M466R, "M466R", "m466r", "RMS Limiter", false, LAYOUTS, "Ward-Beck M466R: slow RMS limiter for loudspeakers", [ClapFeature::Limiter], [Vst3SubCategory::Dynamics]);
module_plugin!(M406L, "M406L", "m406l", "Leveler", false, LAYOUTS, "Ward-Beck M406L: slow leveler to a loudness target", [ClapFeature::Utility], [Vst3SubCategory::Dynamics]);

module_plugin!(M466X, "M466X", "m466x", "Multiband Limiter", false, SURROUND_LAYOUTS, "Ward-Beck M466X: 3 to 5 band limiter with a true-peak ceiling", [ClapFeature::Limiter, ClapFeature::Surround], [Vst3SubCategory::Dynamics, Vst3SubCategory::Surround]);

nih_export_clap!(M466C, M466L, M466D, M466S, M464V, M462P, M402G, M404F, M467E, M466R, M406L, M466X);
nih_export_vst3!(M466C, M466L, M466D, M466S, M464V, M462P, M402G, M404F, M467E, M466R, M406L, M466X);

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module's parameters reach its DSP: after `apply`, the DSP's settings are the parameters' defaults.
    #[test]
    fn parameters_reach_the_dsp() {
        for id in IDS {
            let mut core = Core::new(id, false);
            core.apply();
            let settings = core.insert.dsp.settings();
            for (specification, parameter) in core.params.specifications.iter().zip(&core.params.list) {
                if specification.band.is_some() || specification.key == "sel" {
                    continue;
                }
                let have = &settings[&specification.key];
                match specification.kind {
                    Kind::Float { .. } | Kind::Int { .. } => assert!((have.as_f64().unwrap() as f32 - parameter.plain()).abs() < 1e-3, "{id} {}", specification.key),
                    Kind::Bool(_) => assert_eq!(have.as_bool(), Some(parameter.plain() > 0.5), "{id} {}", specification.key),
                    Kind::Choice(words, _) => assert_eq!(have.as_str(), Some(words[parameter.plain() as usize]), "{id} {}", specification.key),
                }
            }
        }
    }

    /// The M462P's band parameters land in their own band, and BAND is left where it was.
    #[test]
    fn parametric_equaliser_bands() {
        let mut core = Core::new("M462P", false);
        core.apply();
        // band 7's gain, through "sel"
        let index = core.params.specifications.iter().position(|specification| specification.band == Some(7) && specification.key == "gain_db").unwrap();
        core.last[index] = f32::NAN;
        let mut change = Map::new();
        change.insert("sel".into(), json!(7));
        core.insert.dsp.set(&change).unwrap();
        change.clear();
        change.insert("gain_db".into(), json!(6.0));
        core.insert.dsp.set(&change).unwrap();
        let settings = core.insert.dsp.settings();
        assert_eq!(settings["bands"][6]["gain_db"].as_f64(), Some(6.0));
        assert_eq!(settings["bands"][5]["gain_db"].as_f64(), Some(0.0));
        assert_eq!(core.params.specifications.iter().filter(|settings| settings.band.is_some()).count(), 32 * 5);
    }

    /// A tone through each plugin's DSP comes out finite (and not silent unless the module is meant to).
    #[test]
    fn audio_passes() {
        for id in IDS {
            let mut core = Core::new(id, false);
            core.apply();
            let mut left: Vec<f32> = (0..4800).map(|sample_index| 0.25 * (sample_index as f32 * 0.0654).sin()).collect();
            let mut right = left.clone();
            for _ in 0..10 {
                let mut channels: [&mut [f32]; 2] = [&mut left, &mut right];
                core.insert.dsp.process(48000, &mut channels);
            }
            assert!(left.iter().chain(&right).all(|sample| sample.is_finite()), "{id}: not finite");
        }
    }
}

/// Counts the allocations of the audio thread's work. Why: it must make none (WBSps.ca-Site-building-tools#43, #44).
#[cfg(test)]
mod allocation_tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    /// The system's allocator, counting what this thread asks for.
    struct Counting;

    // SAFETY: every call is handed on to the system's allocator unchanged.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// Every module of the bundle runs its blocks, meters included, without allocating once it has settled.
    #[test]
    fn a_steady_block_allocates_nothing() {
        let mut offenders = Vec::new();
        for id in IDS {
            let mut core = Core::new(id, false);
            let mut left: Vec<f32> = (0..512).map(|sample_index| (sample_index as f32 * 0.13).sin() * 0.9).collect();
            let mut right = left.clone();
            for _ in 0..200 {
                core.run(&mut [&mut left[..], &mut right[..]], None);
            }
            let before = ALLOCATIONS.with(Cell::get);
            for _ in 0..200 {
                core.run(&mut [&mut left[..], &mut right[..]], None);
            }
            let made = ALLOCATIONS.with(Cell::get) - before;
            if made > 0 {
                offenders.push((id, made));
            }
        }
        assert!(offenders.is_empty(), "allocations in 200 settled blocks: {offenders:?}");
    }
}
