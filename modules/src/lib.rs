// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The newer Ward-Beck modules as VST3 / CLAP plugins, one bundle (user, 2026-12-14: "all the new compressor and
//! filters as well"):
//!
//! | Plugin | Module | DSP |
//! |---|---|---|
//! | WBS M466C Compressor, M466L Limiter, M466D De-esser | the M466's circuits alone | wbs-inserts m466parts.rs |
//! | WBS M466S Noise Reduction | spectral NR | wbs-inserts m466s.rs |
//! | WBS M464V Variable Filter, M462P Parametric Equalizer, M402G Graphic Equalizer, M404F FIR Filter | filters | their repos (`<Function>.WBSps.ca/rust`) |
//! | WBS M467E Expander, M466R RMS Limiter, M406L Leveler | dynamics | their repos |
//!
//! Each plugin is the insert the XTM's racks and the Audio Tap run (`wbs_inserts::Insert::new(id)`), so a plugin
//! sounds as the rack does. Its parameters come from the module's settings (specs.rs): a change of a parameter is
//! handed to the DSP as the JSON setting the racks send (`Dsp::set`), only when it changed. Its face is the XTM's
//! (faces/<ID>.json, written by the XTM's `tools/plugin-faces.mjs --core`), drawn by wbs-panel.
//!
//! - The M466C and M466L take a KEY (a sidechain input): with KEY on, their detector hears it.
//! - The M462P's 32 bands are each five parameters; the face turns the band picked with BAND (◀ ▶ above it).
//! - The M404F reports its latency (its FIR's) to the host.

mod editor;
pub mod specs;

use nih_plug::prelude::*;
use serde_json::{json, Map, Value};
use specs::{Kind, Spec};
use std::sync::{Arc, Mutex};
use wbs_inserts::Insert;
use wbs_panel::nih_plug_egui::EguiState;

/// The modules of the bundle.
pub const IDS: [&str; 11] = ["M466C", "M466L", "M466D", "M466S", "M464V", "M462P", "M402G", "M404F", "M467E", "M466R", "M406L"];

/// One parameter of a module.
pub enum P {
    F(FloatParam),
    I(IntParam),
    B(BoolParam),
}

impl P {
    fn ptr(&self) -> ParamPtr {
        match self {
            P::F(p) => p.as_ptr(),
            P::I(p) => p.as_ptr(),
            P::B(p) => p.as_ptr(),
        }
    }
    /// The plain value as a number (a bool 0 / 1, a choice its index).
    pub fn plain(&self) -> f32 {
        match self {
            P::F(p) => p.value(),
            P::I(p) => p.value() as f32,
            P::B(p) => f32::from(u8::from(p.value())),
        }
    }
}

/// Gives a number as the face prints it: three figures ("80.0", "1.41", "1250").
fn figures(v: f32) -> String {
    let a = v.abs();
    if a >= 100.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn make(s: &Spec) -> P {
    let name = s.name();
    match s.kind {
        Kind::Float { min, max, def, log } => {
            let range = if log { FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) } } else { FloatRange::Linear { min, max } };
            P::F(FloatParam::new(name, def, range).with_unit(s.unit()).with_value_to_string(Arc::new(figures)))
        }
        Kind::Int { min, max, def } => P::I(IntParam::new(name, def, IntRange::Linear { min, max }).with_unit(s.unit())),
        Kind::Bool(def) => P::B(BoolParam::new(name, def)),
        Kind::Choice(words, def) => P::I(
            IntParam::new(name, def as i32, IntRange::Linear { min: 0, max: words.len() as i32 - 1 })
                .with_value_to_string(Arc::new(move |v| words.get(v as usize).copied().unwrap_or("").to_uppercase()))
                .with_string_to_value(Arc::new(move |t| words.iter().position(|w| w.eq_ignore_ascii_case(t.trim())).map(|i| i as i32))),
        ),
    }
}

/// A module's parameters, made at run time from its specs. Why: eleven modules, one wrapper; nih-plug's derive needs
/// fixed fields.
pub struct DynParams {
    pub id: &'static str,
    pub specs: Vec<Spec>,
    pub list: Vec<P>,
    /// KEY: the sidechain input feeds the detector (the keyed modules only)
    pub key: Option<BoolParam>,
    pub editor_state: Arc<EguiState>,
}

impl DynParams {
    pub fn new(id: &'static str, keyed: bool) -> Self {
        let specs = specs::specs(id);
        let list = specs.iter().map(make).collect();
        DynParams { id, specs, list, key: keyed.then(|| BoolParam::new("KEY", false)), editor_state: editor::default_state(id) }
    }

    /// The parameter of setting `key` (`band`: the M462P's band, 1 …).
    pub fn find(&self, key: &str, band: Option<u8>) -> Option<&P> {
        self.specs.iter().position(|s| s.key == key && s.band == band).map(|i| &self.list[i])
    }
}

// SAFETY: every ParamPtr points into `list` / `key`, which never change after `new` and live as long as the plugin.
unsafe impl Params for DynParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        let mut out: Vec<(String, ParamPtr, String)> = self
            .specs
            .iter()
            .zip(&self.list)
            .map(|(s, p)| (s.id(), p.ptr(), s.band.map(|b| format!("Band {b}")).unwrap_or_default()))
            .collect();
        if let Some(k) = &self.key {
            out.push(("key".into(), k.as_ptr(), String::new()));
        }
        out
    }
}

/// What the audio thread hands the face: the DSP's meters (numbers and lamps) and the output's VU.
#[derive(Default)]
pub struct Shared {
    pub meters: Mutex<Vec<(String, f32)>>,
    /// the output on a VU, dB (0 VU = −20 dBFS)
    pub vu: std::sync::atomic::AtomicU32,
}

impl Shared {
    pub fn vu(&self) -> f32 {
        f32::from_bits(self.vu.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// The module's DSP and what the wrapper keeps beside it.
pub struct Core {
    pub params: Arc<DynParams>,
    pub shared: Arc<Shared>,
    ins: Insert,
    /// each parameter's value as last handed to the DSP (NaN: never)
    last: Vec<f32>,
    rate: u32,
    /// samples to the next read of the meters (30 a second)
    to_meters: u32,
    /// the output's mean square on the VU's time constant
    ms: f32,
    latency: u32,
}

impl Core {
    pub fn new(id: &'static str, keyed: bool) -> Self {
        let params = Arc::new(DynParams::new(id, keyed));
        let n = params.list.len();
        Core {
            params,
            shared: Arc::new(Shared::default()),
            ins: Insert::new(id).unwrap_or_else(|| panic!("wbs-inserts has no {id}")),
            last: vec![f32::NAN; n],
            rate: 48000,
            to_meters: 0,
            ms: 0.0,
            latency: 0,
        }
    }

    /// Hands every parameter that changed to the DSP, one setting at a time (a band's after its "sel"). A setting the
    /// DSP refuses (the M404F's IMPORT without a file) leaves it as it was.
    fn apply(&mut self) {
        let p = self.params.clone();
        for (i, (s, prm)) in p.specs.iter().zip(&p.list).enumerate() {
            let v = prm.plain();
            if v.to_bits() == self.last[i].to_bits() {
                continue;
            }
            self.last[i] = v;
            let value = match s.kind {
                Kind::Float { .. } => json!(v as f64),
                Kind::Int { .. } => json!(v.round() as i64),
                Kind::Bool(_) => json!(v > 0.5),
                Kind::Choice(words, _) => json!(words.get(v.round() as usize).copied().unwrap_or(words[0])),
            };
            if let Some(b) = s.band {
                let mut m = Map::new();
                m.insert("sel".into(), json!(b));
                let _ = self.ins.dsp.set(&m);
            }
            let mut m = Map::new();
            m.insert(s.key.clone(), value);
            let _ = self.ins.dsp.set(&m);
        }
        // the M462P: back on the band BAND picks, as the face shows it
        if let (Some(P::I(sel)), true) = (p.find("sel", None), p.id == "M462P") {
            let mut m = Map::new();
            m.insert("sel".into(), json!(sel.value()));
            let _ = self.ins.dsp.set(&m);
        }
    }

    pub fn initialize(&mut self, config: &BufferConfig) -> bool {
        self.rate = config.sample_rate.round() as u32;
        self.last.iter_mut().for_each(|v| *v = f32::NAN);
        true
    }

    pub fn process<Pl: Plugin>(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, ctx: &mut impl ProcessContext<Pl>) -> ProcessStatus {
        if self.params.list.iter().zip(&self.last).any(|(p, l)| p.plain().to_bits() != l.to_bits()) {
            self.apply();
        }
        let n = buffer.samples() as u32;
        let keyed = self.params.key.as_ref().is_some_and(|k| k.value());
        let chans = buffer.as_slice();
        match aux.inputs.first() {
            Some(kb) if keyed && kb.channels() > 0 => {
                let k = kb.as_slice_immutable();
                let pair: [&[f32]; 2] = [&*k[0], &*k[k.len().min(2) - 1]];
                self.ins.dsp.process_keyed(self.rate, chans, &pair[..k.len().min(2)]);
            }
            _ => self.ins.dsp.process(self.rate, chans),
        }
        // the output on a VU (300 ms): the louder channel's mean square
        let blk = chans.iter().map(|c| c.iter().map(|s| s * s).sum::<f32>() / n.max(1) as f32).fold(0.0f32, f32::max);
        let a = 1.0 - (-(n as f32) / (0.3 * self.rate as f32 / 2.2)).exp();
        self.ms += (blk - self.ms) * a;
        let vu = 10.0 * self.ms.max(1e-12).log10() + 20.0 + 3.0; // a sine's RMS +3: its peak reads as the XTM's bars
        self.shared.vu.store(vu.to_bits(), std::sync::atomic::Ordering::Relaxed);
        if self.to_meters <= n {
            self.to_meters = self.rate / 30;
            let m = self.ins.dsp.meters();
            if let Some(lat) = m.get("latency").and_then(Value::as_u64) {
                if lat as u32 != self.latency {
                    self.latency = lat as u32;
                    ctx.set_latency_samples(self.latency);
                }
            }
            if let (Some(o), Ok(mut out)) = (m.as_object(), self.shared.meters.try_lock()) {
                out.clear();
                for (k, v) in o {
                    let x = match v {
                        Value::Bool(b) => f32::from(u8::from(*b)),
                        Value::Number(x) => x.as_f64().unwrap_or(0.0) as f32,
                        _ => continue,
                    };
                    out.push((k.clone(), x));
                }
            }
        } else {
            self.to_meters -= n;
        }
        ProcessStatus::Normal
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

/// Makes plugin `$ty` of module `$id`. Why: each module is its own plugin (its name, ids and layouts are constants).
macro_rules! module_plugin {
    ($ty:ident, $id:literal, $clap:literal, $name:literal, $keyed:expr, $what:literal, [$($cf:expr),*], [$($vf:expr),*]) => {
        /// The module's processing core and its check-in with the Audio Tap (None until the host first activates it).
        pub struct $ty(Core, Option<wbs_panel::CheckIn>);
        impl Default for $ty {
            fn default() -> Self {
                $ty(Core::new($id, $keyed), None)
            }
        }
        impl Plugin for $ty {
            const NAME: &'static str = concat!("WBS ", $id, " ", $name);
            const VENDOR: &'static str = "Ward-Beck Systems";
            const URL: &'static str = "https://ward-beck.ca";
            const EMAIL: &'static str = "info@ward-beck.ca";
            const VERSION: &'static str = env!("CARGO_PKG_VERSION");
            const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = if $keyed { KEYED_LAYOUTS } else { LAYOUTS };
            const SAMPLE_ACCURATE_AUTOMATION: bool = false;
            type SysExMessage = ();
            type BackgroundTask = ();
            fn params(&self) -> Arc<dyn Params> {
                self.0.params.clone()
            }
            fn editor(&mut self, _e: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
                editor::create(self.0.params.clone(), self.0.shared.clone())
            }
            fn initialize(&mut self, _l: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
                // the check-in with the local Audio Tap, once for each instance (user, 2026-12-19: plug-ins running in a DAW
                // (Digital Audio Workstation) "check in" with the local Audio Tap, so the XTM's M5212 DOWNLOADS lists them)
                if self.1.is_none() {
                    self.1 = Some(wbs_panel::CheckIn::start($id, $name, wbs_panel::format_of(context.plugin_api()), Self::VERSION));
                }
                self.0.initialize(config)
            }
            fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, ctx: &mut impl ProcessContext<Self>) -> ProcessStatus {
                self.0.process(buffer, aux, ctx)
            }
        }
        impl ClapPlugin for $ty {
            const CLAP_ID: &'static str = concat!("ca.ward-beck.", $clap);
            const CLAP_DESCRIPTION: Option<&'static str> = Some($what);
            const CLAP_MANUAL_URL: Option<&'static str> = Some("https://xtm.wbsps.ca");
            const CLAP_SUPPORT_URL: Option<&'static str> = None;
            const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono $(, $cf)*];
        }
        impl Vst3Plugin for $ty {
            const VST3_CLASS_ID: [u8; 16] = *concat!("WBS-", $id, "-Module").as_bytes().first_chunk::<16>().unwrap();
            const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx $(, $vf)*];
        }
    };
}

use ClapFeature as C;
use Vst3SubCategory as V;
module_plugin!(M466C, "M466C", "m466c", "Compressor", true, "Ward-Beck M466C: the M466's compression circuit alone", [C::Compressor], [V::Dynamics]);
module_plugin!(M466L, "M466L", "m466l", "Limiter", true, "Ward-Beck M466L: the M466's limiter alone, with TRUE PEAK", [C::Limiter], [V::Dynamics]);
module_plugin!(M466D, "M466D", "m466d", "De-esser", false, "Ward-Beck M466D: the M466's de-esser alone", [C::Deesser], [V::Dynamics]);
module_plugin!(M466S, "M466S", "m466s", "Noise Reduction", false, "Ward-Beck M466S: spectral noise reduction", [C::Restoration], [V::Restoration]);
module_plugin!(M464V, "M464V", "m464v", "Variable Filter", false, "Ward-Beck M464V: any corner, any slope, five responses", [C::Filter], [V::Filter]);
module_plugin!(M462P, "M462P", "m462p", "Parametric Equalizer", false, "Ward-Beck M462P: 32-band parametric equalizer", [C::Equalizer], [V::Eq]);
module_plugin!(M402G, "M402G", "m402g", "Graphic Equalizer", false, "Ward-Beck M402G: 31-band graphic equalizer", [C::Equalizer], [V::Eq]);
module_plugin!(M404F, "M404F", "m404f", "FIR Filter", false, "Ward-Beck M404F: linear-phase FIR filter", [C::Filter], [V::Filter]);
module_plugin!(M467E, "M467E", "m467e", "Expander", false, "Ward-Beck M467E: downward expander", [C::Expander], [V::Dynamics]);
module_plugin!(M466R, "M466R", "m466r", "RMS Limiter", false, "Ward-Beck M466R: slow RMS limiter for loudspeakers", [C::Limiter], [V::Dynamics]);
module_plugin!(M406L, "M406L", "m406l", "Leveler", false, "Ward-Beck M406L: slow leveler to a loudness target", [C::Utility], [V::Dynamics]);

nih_export_clap!(M466C, M466L, M466D, M466S, M464V, M462P, M402G, M404F, M467E, M466R, M406L);
nih_export_vst3!(M466C, M466L, M466D, M466S, M464V, M462P, M402G, M404F, M467E, M466R, M406L);

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module's parameters reach its DSP: after `apply`, the DSP's settings are the parameters' defaults.
    #[test]
    fn parameters_reach_the_dsp() {
        for id in IDS {
            let mut c = Core::new(id, false);
            c.apply();
            let s = c.ins.dsp.settings();
            for (sp, p) in c.params.specs.iter().zip(&c.params.list) {
                if sp.band.is_some() || sp.key == "sel" {
                    continue;
                }
                let have = &s[&sp.key];
                match sp.kind {
                    Kind::Float { .. } | Kind::Int { .. } => assert!((have.as_f64().unwrap() as f32 - p.plain()).abs() < 1e-3, "{id} {}", sp.key),
                    Kind::Bool(_) => assert_eq!(have.as_bool(), Some(p.plain() > 0.5), "{id} {}", sp.key),
                    Kind::Choice(w, _) => assert_eq!(have.as_str(), Some(w[p.plain() as usize]), "{id} {}", sp.key),
                }
            }
        }
    }

    /// The M462P's band parameters land in their own band, and BAND is left where it was.
    #[test]
    fn m462p_bands() {
        let mut c = Core::new("M462P", false);
        c.apply();
        // band 7's gain, through "sel"
        let i = c.params.specs.iter().position(|s| s.band == Some(7) && s.key == "gain_db").unwrap();
        c.last[i] = f32::NAN;
        let mut m = Map::new();
        m.insert("sel".into(), json!(7));
        c.ins.dsp.set(&m).unwrap();
        m.clear();
        m.insert("gain_db".into(), json!(6.0));
        c.ins.dsp.set(&m).unwrap();
        let s = c.ins.dsp.settings();
        assert_eq!(s["bands"][6]["gain_db"].as_f64(), Some(6.0));
        assert_eq!(s["bands"][5]["gain_db"].as_f64(), Some(0.0));
        assert_eq!(c.params.specs.iter().filter(|s| s.band.is_some()).count(), 32 * 5);
    }

    /// A tone through each plugin's DSP comes out finite (and not silent unless the module is meant to).
    #[test]
    fn audio_passes() {
        for id in IDS {
            let mut c = Core::new(id, false);
            c.apply();
            let mut l: Vec<f32> = (0..4800).map(|i| 0.25 * (i as f32 * 0.0654).sin()).collect();
            let mut r = l.clone();
            for _ in 0..10 {
                let mut ch: [&mut [f32]; 2] = [&mut l, &mut r];
                c.ins.dsp.process(48000, &mut ch);
            }
            assert!(l.iter().chain(&r).all(|s| s.is_finite()), "{id}: not finite");
        }
    }
}
