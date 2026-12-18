// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Ward-Beck module DSPs as inserts: each module's own DSP crate (MODULES.<CATEGORY>.<Mxxx>/SOFTWARE/plugin,
//! the crate that also builds its VST3 / CLAP) behind one face, settings and meters as JSON, chained by name.
//!
//! One grammar for every host (the XTM's FILTERS and COMPRESSOR racks in the browser, the Audio Tap's
//! `/api/inserts`):
//!
//! ```text
//! {slot, add: "M466"}                      a module at the end of the slot's chain
//! {slot, index, remove: true}              take it out
//! {slot, index, on: true|false}            switch it in / out (out = bypassed)
//! {slot, index, settings: {...}}           change any of its controls (each checked against the panel's range)
//! {slot, index, move: n}                   move it to position n
//! ```
//!
//! [`Chains::process`] does not allocate: a chain runs over the host's own buffers.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// One module's DSP behind a common face.
pub trait Dsp: Send {
    /// `chans`: planar audio, processed in place.
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]);
    /// The settings to save, as JSON, by the names that `set` takes.
    fn settings(&self) -> Value;
    /// Changes the settings named; a wrong name or a value out of range is the error.
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String>;
    /// What the lamps, the meters and the screens of the face show, as JSON.
    fn meters(&self) -> Value;
    /// Process with a KEY input (planar; the M467's detector listens to it). A module without one ignores it.
    fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], _key: &[&[f32]]) {
        self.process(sample_rate, chans);
    }
    /// Does it take a KEY input?
    fn keyed(&self) -> bool {
        false
    }
    /// The outputs it splits its input into (a crossover's ways); 1: an insert, processed in place.
    /// Why: the M418 Crossover (XTM.WBSps.ca#127) writes each way as its own flow (the Tap's racks).
    fn ways(&self) -> usize {
        1
    }
    /// Splits planar `input` into `ways()` outputs in `outs` (each as many channels and frames; resized here).
    /// The default: one output, the input processed. Why: a host that writes ways calls this for every module.
    fn split(&mut self, sample_rate: u32, input: &[&[f32]], outs: &mut Vec<Vec<Vec<f32>>>) {
        outs.resize_with(1, Vec::new);
        outs[0].resize_with(input.len(), Vec::new);
        for (o, i) in outs[0].iter_mut().zip(input) {
            o.clear();
            o.extend_from_slice(i);
        }
        let mut sl: Vec<&mut [f32]> = outs[0].iter_mut().map(|c| c.as_mut_slice()).collect();
        self.process(sample_rate, &mut sl);
    }
}

/// A module that can be inserted.
pub struct ModuleDef {
    pub id: &'static str,
    pub name: &'static str,
    pub year: u32,
    /// "FILTERS" or "DYNAMICS": the rack it stands in
    pub category: &'static str,
    make: fn() -> Box<dyn Dsp>,
}

/// Every module that can be inserted. An `id` is for good (saved settings and the API use it); the face may show a newer model
/// number: AEC-1 M705E, CTC-1 M705C, RBX30 M465S, REMT M465P, DLY-1K M423K, RMA-404 M400F, SONIC M459S, M466S M401.
pub const MODULES: &[ModuleDef] = &[
    ModuleDef { id: "M404", name: "Hi-Lo Pass Equalizer", year: 1968, category: "FILTERS", make: || Box::new(filters::M404Insert::default()) },
    ModuleDef { id: "M464", name: "High Pass Low Pass Filter", year: 1976, category: "FILTERS", make: || Box::new(filters::M464Insert::default()) },
    ModuleDef { id: "M402B", name: "Effects Equalizer", year: 1970, category: "FILTERS", make: || Box::new(filters::M402BInsert::default()) },
    ModuleDef { id: "M462", name: "Equalizer", year: 1974, category: "FILTERS", make: || Box::new(eqs::M462Insert::default()) },
    ModuleDef { id: "M462A", name: "Equalizer Module", year: 1976, category: "FILTERS", make: || Box::new(eqs::M462AInsert::default()) },
    ModuleDef { id: "M462B", name: "Parametric EQ", year: 1974, category: "FILTERS", make: || Box::new(eqs::M462BInsert::default()) },
    ModuleDef { id: "M466", name: "Compressor - Limiter", year: 1976, category: "DYNAMICS", make: || Box::new(m466::Insert::default()) },
    ModuleDef { id: "M406B", name: "Compressor/Limiter", year: 1969, category: "DYNAMICS", make: || Box::new(m406b::Insert::default()) },
    ModuleDef { id: "M467", name: "Noise Gate", year: 1976, category: "DYNAMICS", make: || Box::new(m467::Insert::default()) },
    ModuleDef { id: "M466L", name: "Limiter", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::L)) },
    ModuleDef { id: "M466D", name: "De-esser", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::D)) },
    ModuleDef { id: "M466C", name: "Compressor", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::C)) },
    ModuleDef { id: "M466S", name: "Noise Reduction", year: 2026, category: "FILTERS", make: || Box::new(m466s::Insert::default()) },
    ModuleDef { id: "M425", name: "Trim Module", year: 2026, category: "TRIM", make: || Box::new(repo_modules::M425(wbs_m425::Trim::new())) },
    ModuleDef { id: "M468S", name: "Channel Shuffler", year: 2026, category: "TRIM", make: || Box::new(repo_modules::M468S(wbs_m468s::Shuffler::new())) },
    ModuleDef { id: "M423", name: "Long Delay", year: 2026, category: "DELAY", make: || Box::new(repo_modules::M423(wbs_m423::LongDelay::new())) },
    ModuleDef { id: "M464V", name: "Variable Filter", year: 2026, category: "FILTERS", make: || Box::new(repo_modules::M464V(wbs_variable_filter::M464V::new())) },
    ModuleDef { id: "AEC-1", name: "Echo Canceller", year: 2026, category: "ECHO", make: || Box::new(aec::Aec::new()) },
    ModuleDef { id: "CTC-1", name: "Crosstalk Canceller", year: 2026, category: "ECHO", make: || Box::new(ctc::Ctc::new()) },
    ModuleDef { id: "M401F", name: "Feedback Suppressor", year: 2026, category: "ECHO", make: || Box::new(repo_modules::M401F(wbs_feedback_suppressor::M401F::new())) },
    ModuleDef { id: "M417", name: "Ambient Compensator", year: 2026, category: "LEVEL", make: || Box::new(repo_modules::M417(wbs_ambient_compensator::M417::new())) },
    ModuleDef { id: "M406L", name: "Leveler", year: 2026, category: "LEVEL", make: || Box::new(repo_modules::M406L(wbs_leveler::M406L::new())) },
    ModuleDef { id: "M462P", name: "Parametric Equalizer", year: 2026, category: "FILTERS", make: || Box::new(repo_modules::M462P(wbs_parametric_eq::M462P::new())) },
    ModuleDef { id: "M402G", name: "Graphic Equalizer", year: 2026, category: "FILTERS", make: || Box::new(repo_modules::M402G(wbs_graphic_eq::M402G::new())) },
    ModuleDef { id: "M404F", name: "FIR Filter", year: 2026, category: "FILTERS", make: || Box::new(repo_modules::M404F(wbs_fir_filter::M404F::new())) },
    ModuleDef { id: "M418", name: "Crossover", year: 2026, category: "MONITORING", make: || Box::new(repo_modules::M418(wbs_crossover::M418::new())) },
    ModuleDef { id: "RBX30", name: "Stereo Spring Reverb Remote", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::spring()) },
    ModuleDef { id: "REMT", name: "Plate Reverb Remote", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::plate()) },
    ModuleDef { id: "M465M", name: "Mono Plate Reverb", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::mono_plate()) },
    ModuleDef { id: "M465T", name: "Stereo Plate Reverb", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::stereo_plate()) },
    ModuleDef { id: "DLY-1K", name: "Delay 1 … 1000 ms", year: 2026, category: "REVERB", make: || Box::new(delay::Delay::new()) },
    ModuleDef { id: "RMA-404", name: "Defective Module", year: 2026, category: "REVERB", make: || Box::new(rma404::Rma404::new()) },
    ModuleDef { id: "SONIC", name: "Sonic Distortion", year: 2026, category: "REVERB", make: || Box::new(sonic::Sonic::new()) },
    ModuleDef { id: "M467E", name: "Expander", year: 2026, category: "LEVEL", make: || Box::new(repo_modules::M467E(wbs_expander::M467E::new())) },
    ModuleDef { id: "M466R", name: "RMS Limiter", year: 2026, category: "LEVEL", make: || Box::new(repo_modules::M466R(wbs_rms_limiter::M466R::new())) },
    ModuleDef { id: "M426", name: "Pitch Shifter", year: 2026, category: "REVERB", make: || Box::new(repo_modules::M426(wbs_pitch_shifter::M426::new())) },
    ModuleDef { id: "M465E", name: "Multi-tap Echo", year: 2026, category: "REVERB", make: || Box::new(repo_modules::M465E(wbs_multi_tap_echo::M465E::new())) },
    ModuleDef { id: "M427", name: "Flanger", year: 2026, category: "REVERB", make: || Box::new(repo_modules::M427(wbs_flanger::M427::new())) },
    ModuleDef { id: "M428", name: "Frequency Shifter", year: 2026, category: "REVERB", make: || Box::new(repo_modules::M428(wbs_frequency_shifter::M428::new())) },
    ModuleDef { id: "CM-14", name: "Real-time Analyser", year: 2026, category: "ANALYZERS", make: || Box::new(repo_modules::CM14(wbs_rta::CM14::new())) },
    ModuleDef { id: "CM-15", name: "Transfer Function Analyser", year: 2026, category: "ANALYZERS", make: || Box::new(repo_modules::CM15(wbs_transfer_function::CM15::new())) },
];

/// Modules that were retired with nothing in their place: a saved one loads as nothing (the audio passes) and says so.
/// Why: the M807 Fade Generator was retired 2026-12-13|59 (user: "this is redundant... we have this in the
/// autofader"); a chain saved with it must still load, without it.
pub const RETIRED: &[(&str, &str)] = &[("M807", "redundant with the AUTOFADER (P160)")];

/// The modules as JSON: `id`, `name`, `year`, `category` of each.
pub fn modules_json() -> Value {
    Value::Array(MODULES.iter().map(|m| json!({"id": m.id, "name": m.name, "year": m.year, "category": m.category})).collect())
}

/// One module in a chain: its id, whether it is on, and its DSP.
pub struct Insert {
    pub module: &'static str,
    pub on: bool,
    pub dsp: Box<dyn Dsp>,
}

impl Insert {
    /// Makes the module with this id, with its defaults (None: no such module).
    pub fn new(module: &str) -> Option<Insert> {
        // The M466P Peak Limiter, retired 2026-12-13|59 into the M466L (user: "this limiter should be retired and
        // consolidated with the M466L"): a saved M466P loads as an M466L in TRUE PEAK, its settings by the same names.
        if module.eq_ignore_ascii_case("M466P") {
            return Some(Insert { module: "M466L", on: true, dsp: Box::new(Pre::new(Box::new(m466parts::M466Part::true_peak()))) });
        }
        let d = MODULES.iter().find(|m| m.id.eq_ignore_ascii_case(module))?;
        Some(Insert { module: d.id, on: true, dsp: Box::new(Pre::new((d.make)())) })
    }

    /// The module as JSON: `module`, `on`, `settings`, and `meters` when asked.
    pub fn json(&self, meters: bool) -> Value {
        let mut v = json!({"module": self.module, "on": self.on, "settings": self.dsp.settings()});
        if meters {
            v["meters"] = self.dsp.meters();
        }
        v
    }
}

/// Chains of inserts by slot name. `slots`: the names allowed (empty = any).
pub struct Chains {
    pub slots: Vec<String>,
    pub chains: BTreeMap<String, Vec<Insert>>,
}

/// What a [`Chains::post`] did, for a host's log.
pub type Change = String;

impl Chains {
    pub fn new(slots: &[&str]) -> Chains {
        Chains { slots: slots.iter().map(|s| s.to_string()).collect(), chains: BTreeMap::new() }
    }

    pub fn active(&self, slot: &str) -> bool {
        self.chains.get(slot).is_some_and(|v| v.iter().any(|i| i.on))
    }

    pub fn process(&mut self, slot: &str, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if let Some(chain) = self.chains.get_mut(slot) {
            for i in chain.iter_mut().filter(|i| i.on) {
                i.dsp.process(sample_rate, chans);
            }
        }
    }

    fn slot_names(&self) -> Vec<String> {
        if self.slots.is_empty() {
            self.chains.keys().cloned().collect()
        } else {
            self.slots.clone()
        }
    }

    /// Every slot's chain, with meters, and the modules on offer.
    pub fn status(&self) -> Value {
        let slots: Map<String, Value> = self
            .slot_names()
            .into_iter()
            .map(|slot| {
                let chain = self.chains.get(&slot).map(|v| v.iter().map(|i| i.json(true)).collect()).unwrap_or_else(Vec::new);
                (slot, Value::Array(chain))
            })
            .collect();
        json!({"modules": modules_json(), "slots": slots})
    }

    /// Every slot's meters only (cheap to poll).
    pub fn meters(&self) -> Value {
        let slots: Map<String, Value> =
            self.chains.iter().map(|(k, v)| (k.clone(), Value::Array(v.iter().map(|i| i.dsp.meters()).collect()))).collect();
        Value::Object(slots)
    }

    /// The chains without meters: what a host saves.
    pub fn save(&self) -> Value {
        Value::Object(self.chains.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.clone(), Value::Array(v.iter().map(|i| i.json(false)).collect()))).collect())
    }

    /// Chains as [`Chains::save`] wrote them; unknown modules and bad settings are skipped, a retired one (RETIRED)
    /// with a line on stderr.
    pub fn load(&mut self, saved: &Value) {
        let Some(m) = saved.as_object() else { return };
        for (slot, list) in m {
            if !self.slots.is_empty() && !self.slots.contains(slot) {
                continue;
            }
            let chain: Vec<Insert> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    let name = v.get("module")?.as_str()?;
                    if let Some((id, why)) = RETIRED.iter().find(|(id, _)| id.eq_ignore_ascii_case(name)) {
                        eprintln!("inserts: slot {slot}: the {id} was retired ({why}); it loads as nothing, the audio passes");
                        return None;
                    }
                    let mut i = Insert::new(name)?;
                    i.on = v.get("on").and_then(Value::as_bool).unwrap_or(true);
                    if let Some(Value::Object(s)) = v.get("settings") {
                        let _ = i.dsp.set(s);
                    }
                    Some(i)
                })
                .collect();
            self.chains.insert(slot.clone(), chain);
        }
    }

    /// Applies one command (the grammar above). Returns what changed, in words.
    pub fn post(&mut self, d: &Map<String, Value>) -> Result<Change, String> {
        let slot = match d.get("slot") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        if slot.is_empty() || (!self.slots.is_empty() && !self.slots.contains(&slot)) {
            return Err(format!("slot must be one of {}, not '{slot}'", self.slots.join(", ")));
        }
        let chain = self.chains.entry(slot.clone()).or_default();
        if let Some(add) = d.get("add").and_then(Value::as_str) {
            let ins = Insert::new(add).ok_or_else(|| format!("no module '{add}' (have {})", MODULES.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))?;
            let what = format!("{slot}: {} inserted at position {}", ins.module, chain.len() + 1);
            chain.push(ins);
            return Ok(what);
        }
        let idx = d.get("index").and_then(Value::as_u64).ok_or("index is missing")? as usize;
        if idx >= chain.len() {
            return Err(format!("{slot} has {} insert(s); there is no index {idx}", chain.len()));
        }
        if d.get("remove").and_then(Value::as_bool).unwrap_or(false) {
            let gone = chain.remove(idx);
            return Ok(format!("{slot}: {} removed", gone.module));
        }
        let mut what = Vec::new();
        if let Some(to) = d.get("move").and_then(Value::as_u64) {
            let to = (to as usize).min(chain.len() - 1);
            let i = chain.remove(idx);
            what.push(format!("{} moved to position {}", i.module, to + 1));
            chain.insert(to, i);
            return Ok(format!("{slot}: {}", what.join(", ")));
        }
        if let Some(on) = d.get("on").and_then(Value::as_bool) {
            chain[idx].on = on;
            what.push(format!("{} switched {}", chain[idx].module, if on { "in" } else { "out" }));
        }
        if let Some(Value::Object(ch)) = d.get("settings") {
            chain[idx].dsp.set(ch).map_err(|e| format!("{slot}: {}: {e}", chain[idx].module))?;
            what.push(format!("{} set {}", chain[idx].module, Value::Object(ch.clone())));
        }
        Ok(format!("{slot}: {}", what.join(", ")))
    }
}

fn num(k: &str, v: &Value, lo: f32, hi: f32) -> Result<f32, String> {
    let x = v.as_f64().ok_or_else(|| format!("{k} must be a number"))? as f32;
    if !(lo..=hi).contains(&x) {
        return Err(format!("{k} {x} is outside {lo} … {hi}"));
    }
    Ok(x)
}

/// The preamp in front of every module and the trim after it (user, 2026-12-04: "the deep deep settings … pre amp
/// with gain and overdrive"; 2026-12-06: "two drives, input drive and output drive"): GAIN into the module, DRIVE IN
/// a soft clip (tanh(k·x) / tanh(k), k = 10 × drive: none at 0, its full-scale peak kept) before it, DRIVE OUT the same
/// soft clip after it, then OUTPUT. At their defaults (0 dB, 0 %, 0 %, 0 dB) the audio is untouched. Its settings sit
/// beside the module's own: `pre_gain_db` −20 … +40, `pre_drive` 0 … 100, `out_drive` 0 … 100, `out_db` −20 … +20.
pub struct Pre {
    inner: Box<dyn Dsp>,
    gain_db: f32,
    drive: f32,
    out_drive: f32,
    out_db: f32,
}

const PRE_KEYS: [&str; 4] = ["pre_gain_db", "pre_drive", "out_drive", "out_db"];

/// the soft clip both drives use: tanh(k·x) / tanh(k), k = drive % / 10 (none at 0)
fn soft_clip(chans: &mut [&mut [f32]], gain: f32, drive: f32) {
    let k = drive / 10.0;
    let norm = if k > 0.0 { 1.0 / k.tanh() } else { 1.0 };
    for c in chans.iter_mut() {
        for x in c.iter_mut() {
            let y = *x * gain;
            *x = if k > 0.0 { (k * y).tanh() * norm } else { y };
        }
    }
}

impl Pre {
    pub fn new(inner: Box<dyn Dsp>) -> Pre {
        Pre { inner, gain_db: 0.0, drive: 0.0, out_drive: 0.0, out_db: 0.0 }
    }

    fn front(&self, chans: &mut [&mut [f32]]) {
        if self.gain_db == 0.0 && self.drive == 0.0 {
            return;
        }
        soft_clip(chans, 10f32.powf(self.gain_db / 20.0), self.drive);
    }

    fn back(&self, chans: &mut [&mut [f32]]) {
        if self.out_db == 0.0 && self.out_drive == 0.0 {
            return;
        }
        // DRIVE OUT, then the OUTPUT trim
        soft_clip(chans, 1.0, self.out_drive);
        let g = 10f32.powf(self.out_db / 20.0);
        if g != 1.0 {
            for c in chans.iter_mut() {
                for x in c.iter_mut() {
                    *x *= g;
                }
            }
        }
    }
}

impl Dsp for Pre {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        self.front(chans);
        self.inner.process(sample_rate, chans);
        self.back(chans);
    }
    fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
        self.front(chans);
        self.inner.process_keyed(sample_rate, chans, key);
        self.back(chans);
    }
    fn keyed(&self) -> bool {
        self.inner.keyed()
    }
    fn ways(&self) -> usize {
        self.inner.ways()
    }
    /// The preamp on the input, the module's split, the output stage on each way.
    fn split(&mut self, sample_rate: u32, input: &[&[f32]], outs: &mut Vec<Vec<Vec<f32>>>) {
        let mut pre: Vec<Vec<f32>> = input.iter().map(|c| c.to_vec()).collect();
        let mut sl: Vec<&mut [f32]> = pre.iter_mut().map(|c| c.as_mut_slice()).collect();
        self.front(&mut sl);
        let refs: Vec<&[f32]> = pre.iter().map(|c| c.as_slice()).collect();
        self.inner.split(sample_rate, &refs, outs);
        for o in outs.iter_mut() {
            let mut sl: Vec<&mut [f32]> = o.iter_mut().map(|c| c.as_mut_slice()).collect();
            self.back(&mut sl);
        }
    }
    fn settings(&self) -> Value {
        let mut v = self.inner.settings();
        if let Value::Object(m) = &mut v {
            m.insert("pre_gain_db".into(), json!(self.gain_db));
            m.insert("pre_drive".into(), json!(self.drive));
            m.insert("out_drive".into(), json!(self.out_drive));
            m.insert("out_db".into(), json!(self.out_db));
        }
        v
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        // the preamp's own first (checked before anything changes), the rest to the module
        let gain = c.get("pre_gain_db").map(|v| num("pre_gain_db", v, -20.0, 40.0)).transpose()?;
        let drive = c.get("pre_drive").map(|v| num("pre_drive", v, 0.0, 100.0)).transpose()?;
        let out_drive = c.get("out_drive").map(|v| num("out_drive", v, 0.0, 100.0)).transpose()?;
        let out = c.get("out_db").map(|v| num("out_db", v, -20.0, 20.0)).transpose()?;
        let rest: Map<String, Value> = c.iter().filter(|(k, _)| !PRE_KEYS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !rest.is_empty() {
            self.inner.set(&rest)?;
        }
        if let Some(g) = gain { self.gain_db = g; }
        if let Some(d) = drive { self.drive = d; }
        if let Some(d) = out_drive { self.out_drive = d; }
        if let Some(o) = out { self.out_db = o; }
        Ok(())
    }
    fn meters(&self) -> Value {
        self.inner.meters()
    }
}

fn flag(k: &str, v: &Value) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("{k} must be true or false"))
}

/// The wrapper every module shares: the rate follows the host, the chans go straight through.
macro_rules! rate_and_process {
    () => {
        fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process(chans);
        }
    };
}

/// M466S Noise Reduction (spectral, its own file).
mod m466s;
/// M705E (id AEC-1) echo canceller, M705C (id CTC-1) crosstalk canceller (the PROCESSING rack's ECHO tab).
mod aec;
mod ctc;
/// Crosstalk cancellation: the geometry, the head shadow, and Colin Fahy's Python rewritten for files (the M705C's library).
pub mod xtc;
/// M465S spring and M465P plate reverb (ids RBX30, REMT).
mod reverb;
/// M423K delay, 1 … 1000 ms (id DLY-1K).
mod delay;
/// M400F defective module (id RMA-404).
mod rma404;
/// M459S SONIC distortion (DIST.WBSps.ca; public: its VST3 / CLAP plugin, DIST.WBSps.ca/plugin, runs it directly).
pub mod sonic;
mod m466parts;
/// The true peak and the look-ahead limiter on it: the M466L's TRUE PEAK (was the M466P, XTM.WBSps.ca#118).
pub mod truepeak;
/// The modules whose DSP is in their own repo (M425 Trim.WBSps.ca …).
mod repo_modules;

/// M466 Compressor - Limiter (MODULES.DYNAMICS.M466).
mod m466 {
    use super::{flag, num, Dsp};
    use serde_json::{json, Map, Value};
    use wbs_m466::dsp::M466;

    pub struct Insert {
        rate: u32,
        dsp: M466,
    }

    impl Default for Insert {
        fn default() -> Self {
            Insert { rate: 48000, dsp: M466::new(48000.0) }
        }
    }

    impl Dsp for Insert {
        rate_and_process!();

        /// KEY (XTM.WBSps.ca#133): the detector hears the KEY, the gain element works on the programme. Why: a music
        /// bed compressed by the presenter's voice, a compressor keyed from a clean feed.
        fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process_keyed(chans, key);
        }

        fn keyed(&self) -> bool {
            true
        }

        fn settings(&self) -> Value {
            let s = self.dsp.settings();
            json!({
                "insert": s.insert, "comp": s.comp, "lim": s.lim, "de_ess": s.de_ess, "meter_vu": s.meter_vu,
                "sens_db": s.sens_db, "comp_thld_db": s.comp_thld_db, "slope": s.slope, "comp_rls_s": s.comp_rls_s,
                "lim_thld_db": s.lim_thld_db, "lim_rls_s": s.lim_rls_s, "ds_hz": s.ds_hz,
                "comp_att_ms": s.comp_att_ms, "knee_db": s.knee_db,
            })
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "insert" => s.insert = flag(k, v)?,
                    "comp" => s.comp = flag(k, v)?,
                    "lim" => s.lim = flag(k, v)?,
                    "de_ess" => s.de_ess = flag(k, v)?,
                    "meter_vu" => s.meter_vu = flag(k, v)?,
                    "sens_db" => s.sens_db = num(k, v, -8.0, 10.0)?,
                    "comp_thld_db" => s.comp_thld_db = num(k, v, -20.0, 0.0)?,
                    "slope" => s.slope = num(k, v, 1.5, 10.0)?,
                    "comp_rls_s" => s.comp_rls_s = num(k, v, 0.1, 5.0)?,
                    "lim_thld_db" => s.lim_thld_db = num(k, v, 0.0, 20.0)?,
                    "lim_rls_s" => s.lim_rls_s = num(k, v, 0.1, 5.0)?,
                    "ds_hz" => s.ds_hz = num(k, v, 1000.0, 8000.0)?,
                    // the deep settings (the XTM's, not on the panel)
                    "comp_att_ms" => s.comp_att_ms = num(k, v, 0.1, 100.0)?,
                    "knee_db" => s.knee_db = num(k, v, 0.0, 20.0)?,
                    _ => return Err(format!("M466 has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            let m = self.dsp.meters;
            json!({"comp_gr_db": m.comp_gr_db, "lim_gr_db": m.lim_gr_db, "led6": m.led6, "led12": m.led12,
                   "comp_led": m.comp_led, "lim_led": m.lim_led, "out_dbfs": m.out_dbfs})
        }
    }
}

/// M406B Compressor/Limiter (MODULES.DYNAMICS.M406B): switch positions (THRESHOLD 0 … 10 = +8 … −12 dBm, COMPRESSION
/// 0 … 4 = 2, 3, 5, 10:1, L, RECOVERY 0 … 4 = ¼ … 5 s, DE-ESS 0 … 4 = 0 … 8 dB); what they mean is read only.
mod m406b {
    use super::{flag, num, Dsp};
    use serde_json::{json, Map, Value};
    use wbs_m406b::dsp::{DE_ESS_DB, M406B, RECOVERY_S, SLOPES, THRESHOLD_DBM};

    pub struct Insert {
        rate: u32,
        dsp: M406B,
    }

    impl Default for Insert {
        fn default() -> Self {
            Insert { rate: 48000, dsp: M406B::new(48000.0) }
        }
    }

    impl Dsp for Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            let s = self.dsp.settings();
            json!({"insert": s.insert, "threshold": s.threshold, "slope": s.slope, "meter_vu": s.meter_vu,
                "recovery": s.recovery, "de_ess": s.de_ess,
                "threshold_dbm": THRESHOLD_DBM[s.threshold], "ratio": SLOPES[s.slope], "recovery_s": RECOVERY_S[s.recovery],
                "de_ess_db": DE_ESS_DB[s.de_ess]})
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "insert" => s.insert = flag(k, v)?,
                    "meter_vu" => s.meter_vu = flag(k, v)?,
                    "threshold" => s.threshold = num(k, v, 0.0, 10.0)? as usize,
                    "slope" => s.slope = num(k, v, 0.0, 4.0)? as usize,
                    "recovery" => s.recovery = num(k, v, 0.0, 4.0)? as usize,
                    "de_ess" => s.de_ess = num(k, v, 0.0, 4.0)? as usize,
                    "threshold_dbm" | "ratio" | "recovery_s" | "de_ess_db" => {} // read only
                    _ => return Err(format!("M406B has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            let m = self.dsp.meters;
            // "vu": what the M406M meter beside it reads, as its VU / GR key says: the output (0 VU = −20 dBFS),
            // or the gain reduction (0 = none, down the scale as it compresses); "comp": compressing 1 dB or more
            let vu = if self.dsp.settings().meter_vu { m.out_dbfs + 20.0 } else { -m.gr_db };
            json!({"gr_db": m.gr_db, "lamp": m.lamp, "out_dbfs": m.out_dbfs, "vu": vu, "comp": m.lamp && m.gr_db >= 1.0})
        }
    }
}

/// M467 Noise Gate (MODULES.DYNAMICS.M467).
mod m467 {
    use super::{flag, num, Dsp};
    use serde_json::{json, Map, Value};
    use wbs_m467::dsp::M467;

    pub struct Insert {
        rate: u32,
        dsp: M467,
    }

    impl Default for Insert {
        fn default() -> Self {
            Insert { rate: 48000, dsp: M467::new(48000.0) }
        }
    }

    impl Dsp for Insert {
        rate_and_process!();

        fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process_keyed(chans, key);
        }

        fn keyed(&self) -> bool {
            true
        }

        fn settings(&self) -> Value {
            let s = self.dsp.settings();
            json!({"gate": s.gate, "thld_db": s.thld_db, "atten_db": s.atten_db, "rls_s": s.rls_s, "fast": s.fast, "comp_tie": s.comp_tie,
                   "attack_ms": s.attack_ms, "hold_ms": s.hold_ms})
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "gate" => s.gate = flag(k, v)?,
                    "fast" => s.fast = flag(k, v)?,
                    "thld_db" => s.thld_db = num(k, v, -50.0, 0.0)?,
                    "atten_db" => s.atten_db = num(k, v, 0.0, 50.0)?,
                    "rls_s" => s.rls_s = num(k, v, 0.1, 5.0)?,
                    "comp_tie" => s.comp_tie = num(k, v, 0.0, 2.0)? as u8,
                    // the deep settings (the XTM's, not on the panel)
                    "attack_ms" => s.attack_ms = num(k, v, 0.05, 50.0)?,
                    "hold_ms" => s.hold_ms = num(k, v, 0.0, 2000.0)?,
                    _ => return Err(format!("M467 has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            let m = self.dsp.meters;
            json!({"open": m.open, "atten_db": m.atten_db, "vu": m.vu})
        }
    }
}

/// The M464 and M404 cut filters and the M402B (MODULES.FILTERS.M464, M404, M402B): switch positions.
mod filters {
    use super::{flag, num, Dsp};
    use serde_json::{json, Map, Value};

    pub struct M464Insert {
        rate: u32,
        dsp: wbs_m464::dsp::M464,
    }

    impl Default for M464Insert {
        fn default() -> Self {
            M464Insert { rate: 48000, dsp: wbs_m464::dsp::M464::new(48000.0) }
        }
    }

    impl Dsp for M464Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            let s = self.dsp.settings();
            json!({"lf_in": s.lf_in, "lf": s.lf, "hf_in": s.hf_in, "hf": s.hf, "lf_hz": wbs_m464::dsp::LF_HZ[s.lf], "hf_hz": wbs_m464::dsp::HF_HZ[s.hf]})
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "lf_in" => s.lf_in = flag(k, v)?,
                    "hf_in" => s.hf_in = flag(k, v)?,
                    "lf" => s.lf = num(k, v, 0.0, 10.0)? as usize,
                    "hf" => s.hf = num(k, v, 0.0, 10.0)? as usize,
                    "lf_hz" | "hf_hz" => {} // read only: what the position is
                    _ => return Err(format!("M464 has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            json!({})
        }
    }

    /// The M402B Effects Equalizer: HF, PRES and LF switches (0 … 10, 5 = 0 dB), the PRES and LF bar knobs (0 … 4,
    /// LF 4 = OFF) and LF CUT; the dB and Hz each position means are read only.
    pub struct M402BInsert {
        rate: u32,
        dsp: wbs_m402b::dsp::M402B,
    }

    impl Default for M402BInsert {
        fn default() -> Self {
            M402BInsert { rate: 48000, dsp: wbs_m402b::dsp::M402B::new(48000.0) }
        }
    }

    impl Dsp for M402BInsert {
        rate_and_process!();

        fn settings(&self) -> Value {
            use wbs_m402b::dsp::{HF_LF_DB, LF_HZ, LF_OFF, PRES_DB, PRES_HZ};
            let s = self.dsp.settings();
            json!({"hf": s.hf, "pres": s.pres, "pres_f": s.pres_f, "lf": s.lf, "lf_f": s.lf_f, "lf_cut": s.lf_cut,
                "hf_db": HF_LF_DB[s.hf], "pres_db": PRES_DB[s.pres], "pres_hz": PRES_HZ[s.pres_f], "lf_db": HF_LF_DB[s.lf],
                "lf_hz": if s.lf_f == LF_OFF { Value::Null } else { json!(LF_HZ[s.lf_f]) }})
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "hf" => s.hf = num(k, v, 0.0, 10.0)? as usize,
                    "pres" => s.pres = num(k, v, 0.0, 10.0)? as usize,
                    "pres_f" => s.pres_f = num(k, v, 0.0, 4.0)? as usize,
                    "lf" => s.lf = num(k, v, 0.0, 10.0)? as usize,
                    "lf_f" => s.lf_f = num(k, v, 0.0, 4.0)? as usize,
                    "lf_cut" => s.lf_cut = flag(k, v)?,
                    "hf_db" | "pres_db" | "pres_hz" | "lf_db" | "lf_hz" => {} // read only
                    _ => return Err(format!("M402B has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            json!({})
        }
    }

    pub struct M404Insert {
        rate: u32,
        dsp: wbs_m404::dsp::M404,
    }

    impl Default for M404Insert {
        fn default() -> Self {
            M404Insert { rate: 48000, dsp: wbs_m404::dsp::M404::new(48000.0) }
        }
    }

    impl Dsp for M404Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            use wbs_m404::dsp::{Mode, HF_HZ, LF_HZ};
            let s = self.dsp.settings();
            let mode = match s.mode {
                Mode::Hi => "hi",
                Mode::Both => "both",
                Mode::Lo => "lo",
            };
            json!({"eq_on": s.eq_on, "mode": mode, "lf": s.lf, "hf": s.hf, "lf_hz": LF_HZ[s.lf], "hf_hz": HF_HZ[s.hf]})
        }

        fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
            use wbs_m404::dsp::Mode;
            let mut s = self.dsp.settings();
            for (k, v) in c {
                match k.as_str() {
                    "eq_on" => s.eq_on = flag(k, v)?,
                    "mode" => {
                        s.mode = match v.as_str() {
                            Some("hi") => Mode::Hi,
                            Some("both") => Mode::Both,
                            Some("lo") => Mode::Lo,
                            _ => return Err("mode must be hi, both or lo".into()),
                        }
                    }
                    "lf" => s.lf = num(k, v, 0.0, 10.0)? as usize,
                    "hf" => s.hf = num(k, v, 0.0, 10.0)? as usize,
                    "lf_hz" | "hf_hz" => {}
                    _ => return Err(format!("M404 has no control '{k}'")),
                }
            }
            self.dsp.set(s);
            Ok(())
        }

        fn meters(&self) -> Value {
            json!({})
        }
    }
}

/// The M462 family equalisers (MODULES.FILTERS.M462, M462A, M462B).
mod eqs {
    use super::{flag, num, Dsp};
    use serde_json::{json, Map, Value};

    macro_rules! eq_insert {
        ($Name:ident, $krate:ident, $Dsp:ident, $id:literal, { $($f:ident: $kind:ident $( ($lo:expr, $hi:expr) )?),* $(,)? }) => {
            pub struct $Name {
                rate: u32,
                dsp: $krate::dsp::$Dsp,
            }
            impl Default for $Name {
                fn default() -> Self {
                    $Name { rate: 48000, dsp: $krate::dsp::$Dsp::new(48000.0) }
                }
            }
            impl Dsp for $Name {
                rate_and_process!();
                fn settings(&self) -> Value {
                    let s = self.dsp.settings();
                    json!({ $( stringify!($f): s.$f ),* })
                }
                fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
                    let mut s = self.dsp.settings();
                    for (k, v) in c {
                        match k.as_str() {
                            $( stringify!($f) => eq_insert!(@set s.$f, k, v, $kind $( ($lo, $hi) )?), )*
                            _ => return Err(format!("{} has no control '{k}'", $id)),
                        }
                    }
                    self.dsp.set(s);
                    Ok(())
                }
                fn meters(&self) -> Value {
                    json!({})
                }
            }
        };
        (@set $dst:expr, $k:ident, $v:ident, flag) => { $dst = flag($k, $v)? };
        (@set $dst:expr, $k:ident, $v:ident, num ($lo:expr, $hi:expr)) => { $dst = num($k, $v, $lo, $hi)? };
    }

    eq_insert!(M462Insert, wbs_m462, M462, "M462", {
        eq_in: flag, lf_bell: flag, lf_hz: num(25.0, 400.0), lf_gain_db: num(-15.0, 15.0),
        mf_q_high: flag, mf_hz: num(400.0, 5400.0), mf_gain_db: num(-15.0, 15.0),
        hf_bell: flag, hf_hz: num(1600.0, 24000.0), hf_gain_db: num(-15.0, 15.0),
    });
    eq_insert!(M462AInsert, wbs_m462a, M462A, "M462A", {
        eq_in: flag, lf_gain_db: num(-14.0, 14.0), lf_150: flag, lf_shelf: flag,
        mid_hz: num(200.0, 7000.0), mid_q: num(0.6, 2.5), mid_gain_db: num(-14.0, 14.0),
        hf_gain_db: num(-14.0, 14.0), hf_10k: flag, drive_pct: num(0.0, 100.0),
    });
    eq_insert!(M462BInsert, wbs_m462b, M462B, "M462B", {
        eq_in: flag, lf_hz: num(30.0, 400.0), lf_gain_db: num(-14.0, 14.0),
        lmf_hz: num(150.0, 2000.0), lmf_q: num(0.5, 3.0), lmf_gain_db: num(-14.0, 14.0),
        hmf_hz: num(800.0, 8000.0), hmf_q: num(0.5, 3.0), hmf_gain_db: num(-14.0, 14.0),
        hf_hz: num(3000.0, 16000.0), hf_gain_db: num(-14.0, 14.0),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(c: &mut Chains, v: Value) -> Result<Change, String> {
        c.post(v.as_object().unwrap())
    }

    /// A chain saved with the retired M807 loads without it: the audio passes, the other inserts stay.
    #[test]
    fn a_saved_m807_loads_as_nothing() {
        let mut c = Chains::new(&[]);
        c.load(&json!({"1": [{"module": "M807", "settings": {"go": true}}, {"module": "M425", "settings": {}}]}));
        assert_eq!(c.chains["1"].iter().map(|i| i.module).collect::<Vec<_>>(), vec!["M425"]);
        assert!(Insert::new("M807").is_none());
    }

    #[test]
    fn every_module_inserts_and_processes() {
        let mut c = Chains::new(&[]);
        for m in MODULES {
            p(&mut c, json!({"slot": "1", "add": m.id})).unwrap();
        }
        let (mut l, mut r) = (vec![0.1f32; 128], vec![0.1f32; 128]);
        c.process("1", 48000, &mut [&mut l, &mut r]);
        assert!(l.iter().all(|s| s.is_finite()));
        assert_eq!(c.status()["slots"]["1"].as_array().unwrap().len(), MODULES.len());
    }

    #[test]
    fn the_limiter_limits_and_settings_are_checked() {
        let mut c = Chains::new(&["0", "1"]);
        assert!(p(&mut c, json!({"slot": "7", "add": "M466"})).is_err());
        assert!(p(&mut c, json!({"slot": "0", "add": "M999"})).is_err());
        p(&mut c, json!({"slot": "0", "add": "M466"})).unwrap();
        assert!(p(&mut c, json!({"slot": "0", "index": 0, "settings": {"sens_db": 40.0}})).is_err());
        p(&mut c, json!({"slot": "0", "index": 0, "settings": {"lim_thld_db": 0.0, "comp": false}})).unwrap();
        let mut a = vec![0.8f32; 4800];
        c.process("0", 48000, &mut [&mut a]);
        assert!(a[4799] < 0.2, "limited, got {}", a[4799]);
        p(&mut c, json!({"slot": "0", "index": 0, "on": false})).unwrap();
        assert!(!c.active("0"));
    }

    #[test]
    fn the_m464_cuts_low_end() {
        let mut c = Chains::new(&[]);
        p(&mut c, json!({"slot": "x", "add": "M464"})).unwrap();
        p(&mut c, json!({"slot": "x", "index": 0, "settings": {"lf_in": true, "lf": 10}})).unwrap();
        // 50 Hz far below the top LF CUT position: well down after it settles
        let mut a: Vec<f32> = (0..48000).map(|i| (2.0 * std::f32::consts::PI * 50.0 * i as f32 / 48000.0).sin()).collect();
        c.process("x", 48000, &mut [&mut a]);
        let peak = a[24000..].iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak < 0.1, "50 Hz through the M464 at its top LF CUT: {peak}");
    }

    #[test]
    fn saved_chains_load_back_and_move() {
        let mut c = Chains::new(&[]);
        p(&mut c, json!({"slot": "2", "add": "M404"})).unwrap();
        p(&mut c, json!({"slot": "2", "add": "M467"})).unwrap();
        p(&mut c, json!({"slot": "2", "index": 0, "settings": {"mode": "lo", "lf": 4}})).unwrap();
        p(&mut c, json!({"slot": "2", "index": 1, "move": 0})).unwrap();
        let saved = c.save();
        let mut d = Chains::new(&[]);
        d.load(&saved);
        assert_eq!(d.save(), saved);
        assert_eq!(d.chains["2"][0].module, "M467");
        assert_eq!(d.chains["2"][1].dsp.settings()["mode"], "lo");
    }

    #[test]
    fn the_preamp() {
        let mut i = Insert::new("M464").unwrap();
        assert_eq!(i.dsp.settings()["pre_drive"], json!(0.0));
        let mut m = Map::new();
        m.insert("pre_gain_db".into(), json!(6.0));
        m.insert("pre_drive".into(), json!(50.0));
        i.dsp.set(&m).unwrap();
        assert!(i.dsp.set(&Map::from_iter([("pre_drive".to_string(), json!(101.0))])).is_err());
        // driven hard, a full-scale sine stays inside full scale
        let mut l = vec![1.0f32; 64];
        let mut r = vec![-1.0f32; 64];
        i.dsp.process(48000, &mut [&mut l[..], &mut r[..]]);
        assert!(l.iter().chain(r.iter()).all(|x| x.abs() <= 1.0001), "clipped softly");
    }
}