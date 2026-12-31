// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Ward-Beck modules' DSP (Digital Signal Processing) as inserts: each module's own DSP crate (MODULES.<CATEGORY>.<Mxxx>/SOFTWARE/plugin,
//! the crate that also builds its VST3 (Virtual Studio Technology 3) / CLAP (CLever Audio Plug-in)) behind one face, settings and meters as JSON (JavaScript Object Notation), chained by name.
//!
//! One grammar for every host (the XTM's (Ward-Beck XTM console) FILTERS and COMPRESSOR racks in the browser, the Audio Tap's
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
//! [`InsertChains::process`] does not allocate: a chain runs over the host's own buffers.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// One module's DSP behind a common face.
pub trait InsertProcessor: Send {
    /// `chans`: planar audio, processed in place.
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]);
    /// The settings to save, as JSON, by the names that `set` takes.
    fn settings(&self) -> Value;
    /// Changes the settings named; a wrong name or a value out of range is the error.
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String>;
    /// What the lamps, the meters and the screens of the face show, as JSON.
    fn meters(&self) -> Value;
    /// Gives each meter of `meters` by name, as a number (a flag 0 or 1; no reading: NaN, not a number), without
    /// allocating. The default gives none: a module that a plugin runs on its audio thread has its own.
    ///
    /// Why: `meters` builds JSON, and the audio thread must not allocate (WBSps.ca-Site-building-tools#43).
    fn read_meters(&self, _visit: &mut dyn FnMut(&'static str, f32)) {}
    /// Process with a KEY input (planar; the M467's detector listens to it). A module without one ignores it.
    fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], _key: &[&[f32]]) {
        self.process(sample_rate, channels);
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
    fn split(&mut self, sample_rate: u32, input: &[&[f32]], outputs: &mut Vec<Vec<Vec<f32>>>) {
        outputs.resize_with(1, Vec::new);
        outputs[0].resize_with(input.len(), Vec::new);
        for (output, input_channel) in outputs[0].iter_mut().zip(input) {
            output.clear();
            output.extend_from_slice(input_channel);
        }
        let (mut slices, channel_count) = channel_slices(&mut outputs[0]);
        self.process(sample_rate, &mut slices[..channel_count]);
    }
}

/// The most channels of one MXL (Media eXchange Layer) flow. Why: the room for channel slices on the stack.
const MOST_CHANNELS: usize = 64;

/// The channels of a planar block as slices on the stack, and how many are filled.
///
/// Why: `split` runs on the racks' audio threads on every block, which must not allocate (WBSps.ca-Site-building-tools#44).
fn channel_slices(planar: &mut [Vec<f32>]) -> ([&mut [f32]; MOST_CHANNELS], usize) {
    let channel_count = planar.len().min(MOST_CHANNELS);
    let mut slices: [&mut [f32]; MOST_CHANNELS] = std::array::from_fn(|_| <&mut [f32]>::default());
    for (slice, channel) in slices.iter_mut().zip(planar.iter_mut()) {
        *slice = channel;
    }
    (slices, channel_count)
}

/// A module that can be inserted.
pub struct ModuleDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub year: u32,
    /// "FILTERS" or "DYNAMICS": the rack it stands in
    pub category: &'static str,
    make: fn() -> Box<dyn InsertProcessor>,
}

/// Every module that can be inserted. An `id` is for good (saved settings and the API (Application Programming Interface) use it); the face may show a newer model
/// number: AEC-1 M705E, CTC-1 M705C, RBX30 M465S, REMT M465P, DLY-1K M423K, RMA-404 M400F, SONIC M459S, M466S M401.
pub const MODULES: &[ModuleDefinition] = &[
    ModuleDefinition { id: "M404", name: "Hi-Lo Pass Equalizer", year: 1968, category: "FILTERS", make: || Box::new(filters::M404Insert::default()) },
    ModuleDefinition { id: "M464", name: "High Pass Low Pass Filter", year: 1976, category: "FILTERS", make: || Box::new(filters::M464Insert::default()) },
    ModuleDefinition { id: "M402B", name: "Effects Equalizer", year: 1970, category: "FILTERS", make: || Box::new(filters::M402BInsert::default()) },
    ModuleDefinition { id: "M462", name: "Equalizer", year: 1974, category: "FILTERS", make: || Box::new(equalisers::M462Insert::default()) },
    ModuleDefinition { id: "M462A", name: "Equalizer Module", year: 1976, category: "FILTERS", make: || Box::new(equalisers::M462AInsert::default()) },
    ModuleDefinition { id: "M462B", name: "Parametric EQ", year: 1974, category: "FILTERS", make: || Box::new(equalisers::M462BInsert::default()) },
    ModuleDefinition { id: "M466", name: "Compressor - Limiter", year: 1976, category: "DYNAMICS", make: || Box::new(m466::Insert::default()) },
    ModuleDefinition { id: "M406B", name: "Compressor/Limiter", year: 1969, category: "DYNAMICS", make: || Box::new(m406b::Insert::default()) },
    ModuleDefinition { id: "M467", name: "Noise Gate", year: 1976, category: "DYNAMICS", make: || Box::new(m467::Insert::default()) },
    ModuleDefinition { id: "M466L", name: "Limiter", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::Limiter)) },
    ModuleDefinition { id: "M466D", name: "De-esser", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::DeEsser)) },
    ModuleDefinition { id: "M466C", name: "Compressor", year: 2026, category: "DYNAMICS", make: || Box::new(m466parts::M466Part::new(m466parts::Part::Compressor)) },
    // The McCurdy compressor: a Ward-Beck number, the McCurdy CP159 as its homage (mccurdy_compressor.rs)
    ModuleDefinition { id: "M406K", name: "McCURDY COMPRESSOR", year: 2026, category: "DYNAMICS", make: || Box::new(mccurdy_compressor::McCurdyCompressor::default()) },
    ModuleDefinition { id: "M466S", name: "Noise Reduction", year: 2026, category: "FILTERS", make: || Box::new(m466s::Insert::default()) },
    ModuleDefinition { id: "M425", name: "Trim Module", year: 2026, category: "TRIM", make: || Box::new(repository_modules::M425(wbs_m425::Trim::new())) },
    ModuleDefinition { id: "M468S", name: "Channel Shuffler", year: 2026, category: "TRIM", make: || Box::new(repository_modules::M468S(wbs_m468s::Shuffler::new())) },
    ModuleDefinition { id: "M423", name: "Long Delay", year: 2026, category: "DELAY", make: || Box::new(repository_modules::M423(wbs_m423::LongDelay::new())) },
    ModuleDefinition { id: "M464V", name: "Variable Filter", year: 2026, category: "FILTERS", make: || Box::new(repository_modules::M464V(wbs_variable_filter::M464V::new())) },
    ModuleDefinition { id: "AEC-1", name: "Echo Canceller", year: 2026, category: "ECHO", make: || Box::new(aec::EchoCanceller::new()) },
    ModuleDefinition { id: "CTC-1", name: "Crosstalk Canceller", year: 2026, category: "ECHO", make: || Box::new(ctc::CrosstalkCanceller::new()) },
    ModuleDefinition { id: "M401F", name: "Feedback Suppressor", year: 2026, category: "ECHO", make: || Box::new(repository_modules::M401F(wbs_feedback_suppressor::M401F::new())) },
    ModuleDefinition { id: "M417", name: "Ambient Compensator", year: 2026, category: "LEVEL", make: || Box::new(repository_modules::M417(wbs_ambient_compensator::M417::new())) },
    ModuleDefinition { id: "M406L", name: "Leveler", year: 2026, category: "LEVEL", make: || Box::new(repository_modules::M406L(wbs_leveler::M406L::new())) },
    ModuleDefinition { id: "M462P", name: "Parametric Equalizer", year: 2026, category: "FILTERS", make: || Box::new(repository_modules::M462P(wbs_parametric_eq::M462P::new())) },
    // The McCurdy Radio filters (user, 2026-12-19: "call them filters"): Ward-Beck numbers, the McCurdy model on the face (mccurdy.rs)
    ModuleDefinition { id: "M462N", name: "McCURDY FILTER EQ155A", year: 2026, category: "FILTERS", make: || Box::new(mccurdy::Equaliser155::new()) },
    ModuleDefinition { id: "M462D", name: "McCURDY FILTER EQ155D", year: 2026, category: "FILTERS", make: || Box::new(mccurdy::Equaliser155::new()) },
    ModuleDefinition { id: "M462S", name: "McCURDY FILTER EQ150", year: 2026, category: "FILTERS", make: || Box::new(mccurdy::Equaliser150::new()) },
    ModuleDefinition { id: "M462T", name: "McCURDY FILTER THREE-BAND", year: 2026, category: "FILTERS", make: || Box::new(mccurdy::ThreeBand::new()) },
    ModuleDefinition { id: "M402G", name: "Graphic Equalizer", year: 2026, category: "FILTERS", make: || Box::new(repository_modules::M402G(wbs_graphic_eq::M402G::new())) },
    ModuleDefinition { id: "M404F", name: "FIR Filter", year: 2026, category: "FILTERS", make: || Box::new(repository_modules::M404F(wbs_fir_filter::M404F::new())) },
    ModuleDefinition { id: "M418", name: "Crossover", year: 2026, category: "MONITORING", make: || Box::new(repository_modules::M418(wbs_crossover::M418::new())) },
    ModuleDefinition { id: "RBX30", name: "Stereo Spring Reverb Remote", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::spring()) },
    ModuleDefinition { id: "REMT", name: "Plate Reverb Remote", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::plate()) },
    ModuleDefinition { id: "M465M", name: "Mono Plate Reverb", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::mono_plate()) },
    ModuleDefinition { id: "M465T", name: "Stereo Plate Reverb", year: 2026, category: "REVERB", make: || Box::new(reverb::Reverb::stereo_plate()) },
    ModuleDefinition { id: "DLY-1K", name: "Delay 1 … 1000 ms", year: 2026, category: "REVERB", make: || Box::new(delay::Delay::new()) },
    ModuleDefinition { id: "RMA-404", name: "Defective Module", year: 2026, category: "REVERB", make: || Box::new(rma404::Rma404::new()) },
    ModuleDefinition { id: "SONIC", name: "Sonic Distortion", year: 2026, category: "REVERB", make: || Box::new(sonic::Sonic::new()) },
    ModuleDefinition { id: "M467E", name: "Expander", year: 2026, category: "LEVEL", make: || Box::new(repository_modules::M467E(wbs_expander::M467E::new())) },
    ModuleDefinition { id: "M466R", name: "RMS Limiter", year: 2026, category: "LEVEL", make: || Box::new(repository_modules::M466R(wbs_rms_limiter::M466R::new())) },
    ModuleDefinition { id: "M466X", name: "Multiband Limiter", year: 2026, category: "LEVEL", make: || Box::new(multiband::MultibandLimiter::new()) },
    ModuleDefinition { id: "M426", name: "Pitch Shifter", year: 2026, category: "REVERB", make: || Box::new(repository_modules::M426(wbs_pitch_shifter::M426::new())) },
    ModuleDefinition { id: "M465E", name: "Multi-tap Echo", year: 2026, category: "REVERB", make: || Box::new(repository_modules::M465E(wbs_multi_tap_echo::M465E::new())) },
    ModuleDefinition { id: "M427", name: "Flanger", year: 2026, category: "REVERB", make: || Box::new(repository_modules::M427(wbs_flanger::M427::new())) },
    ModuleDefinition { id: "M428", name: "Frequency Shifter", year: 2026, category: "REVERB", make: || Box::new(repository_modules::M428(wbs_frequency_shifter::M428::new())) },
    ModuleDefinition { id: "CM-14", name: "Real-time Analyser", year: 2026, category: "ANALYZERS", make: || Box::new(repository_modules::CM14(wbs_rta::CM14::new())) },
    ModuleDefinition { id: "CM-15", name: "Transfer Function Analyser", year: 2026, category: "ANALYZERS", make: || Box::new(repository_modules::CM15(wbs_transfer_function::CM15::new())) },
];

/// Modules that were retired with nothing in their place: a saved one loads as nothing (the audio passes) and says so.
/// Why: the M807 Fade Generator was retired 2026-12-13|59 (user: "this is redundant... we have this in the
/// autofader"); a chain saved with it must still load, without it.
pub const RETIRED: &[(&str, &str)] = &[("M807", "redundant with the AUTOFADER (P160)")];

/// The modules as JSON: `id`, `name`, `year`, `category` of each.
pub fn modules_json() -> Value {
    Value::Array(MODULES.iter().map(|module| json!({"id": module.id, "name": module.name, "year": module.year, "category": module.category})).collect())
}

/// One module in a chain: its id, whether it is on, and its DSP.
pub struct InsertSlot {
    pub module: &'static str,
    pub on: bool,
    pub dsp: Box<dyn InsertProcessor>,
}

impl InsertSlot {
    /// Makes the module with this id, with its defaults (None: no such module).
    pub fn new(module: &str) -> Option<InsertSlot> {
        // The M466P Peak Limiter, retired 2026-12-13|59 into the M466L (user: "this limiter should be retired and
        // consolidated with the M466L"): a saved M466P loads as an M466L in TRUE PEAK, its settings by the same names.
        if module.eq_ignore_ascii_case("M466P") {
            return Some(InsertSlot { module: "M466L", on: true, dsp: Box::new(Preamp::new(Box::new(m466parts::M466Part::true_peak()))) });
        }
        let definition = MODULES.iter().find(|candidate| candidate.id.eq_ignore_ascii_case(module))?;
        Some(InsertSlot { module: definition.id, on: true, dsp: Box::new(Preamp::new((definition.make)())) })
    }

    /// The module as JSON: `module`, `on`, `settings`, and `meters` when asked.
    pub fn json(&self, meters: bool) -> Value {
        let mut insert_json = json!({"module": self.module, "on": self.on, "settings": self.dsp.settings()});
        if meters {
            insert_json["meters"] = self.dsp.meters();
        }
        insert_json
    }
}

/// Insert chains by slot name. `slots`: the names allowed (empty = any).
pub struct InsertChains {
    pub slots: Vec<String>,
    pub chains: BTreeMap<String, Vec<InsertSlot>>,
}

/// What a [`InsertChains::post`] did, for a host's log.
pub type Change = String;

impl InsertChains {
    pub fn new(slots: &[&str]) -> InsertChains {
        InsertChains { slots: slots.iter().map(|slot| slot.to_string()).collect(), chains: BTreeMap::new() }
    }

    pub fn active(&self, slot: &str) -> bool {
        self.chains.get(slot).is_some_and(|chain| chain.iter().any(|insert| insert.on))
    }

    pub fn process(&mut self, slot: &str, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if let Some(chain) = self.chains.get_mut(slot) {
            for insert in chain.iter_mut().filter(|insert| insert.on) {
                insert.dsp.process(sample_rate, channels);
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
                let chain = self.chains.get(&slot).map(|chain_inserts| chain_inserts.iter().map(|insert| insert.json(true)).collect()).unwrap_or_else(Vec::new);
                (slot, Value::Array(chain))
            })
            .collect();
        json!({"modules": modules_json(), "slots": slots})
    }

    /// Every slot's meters only (cheap to poll).
    pub fn meters(&self) -> Value {
        let slots: Map<String, Value> =
            self.chains.iter().map(|(slot, chain)| (slot.clone(), Value::Array(chain.iter().map(|insert| insert.dsp.meters()).collect()))).collect();
        Value::Object(slots)
    }

    /// The chains without meters: what a host saves.
    pub fn save(&self) -> Value {
        Value::Object(self.chains.iter().filter(|(_, chain)| !chain.is_empty()).map(|(slot, chain)| (slot.clone(), Value::Array(chain.iter().map(|insert| insert.json(false)).collect()))).collect())
    }

    /// Chains as [`InsertChains::save`] wrote them; unknown modules and bad settings are skipped, a retired one (RETIRED)
    /// with a line on stderr.
    pub fn load(&mut self, saved: &Value) {
        let Some(saved_chains) = saved.as_object() else { return };
        for (slot, list) in saved_chains {
            if !self.slots.is_empty() && !self.slots.contains(slot) {
                continue;
            }
            let chain: Vec<InsertSlot> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|saved_insert| {
                    let name = saved_insert.get("module")?.as_str()?;
                    if let Some((id, why)) = RETIRED.iter().find(|(id, _)| id.eq_ignore_ascii_case(name)) {
                        eprintln!("inserts: slot {slot}: the {id} was retired ({why}); it loads as nothing, the audio passes");
                        return None;
                    }
                    let mut insert = InsertSlot::new(name)?;
                    insert.on = saved_insert.get("on").and_then(Value::as_bool).unwrap_or(true);
                    if let Some(Value::Object(settings)) = saved_insert.get("settings") {
                        let _ = insert.dsp.set(settings);
                    }
                    Some(insert)
                })
                .collect();
            self.chains.insert(slot.clone(), chain);
        }
    }

    /// Applies one command (the grammar above). Returns what changed, in words.
    pub fn post(&mut self, command: &Map<String, Value>) -> Result<Change, String> {
        let slot = match command.get("slot") {
            Some(Value::String(slot_name)) => slot_name.clone(),
            Some(Value::Number(number)) => number.to_string(),
            _ => String::new(),
        };
        if slot.is_empty() || (!self.slots.is_empty() && !self.slots.contains(&slot)) {
            return Err(format!("slot must be one of {}, not '{slot}'", self.slots.join(", ")));
        }
        let chain = self.chains.entry(slot.clone()).or_default();
        if let Some(add) = command.get("add").and_then(Value::as_str) {
            let insert = InsertSlot::new(add).ok_or_else(|| format!("no module '{add}' (have {})", MODULES.iter().map(|module| module.id).collect::<Vec<_>>().join(", ")))?;
            let what = format!("{slot}: {} inserted at position {}", insert.module, chain.len() + 1);
            chain.push(insert);
            return Ok(what);
        }
        let index = command.get("index").and_then(Value::as_u64).ok_or("index is missing")? as usize;
        if index >= chain.len() {
            return Err(format!("{slot} has {} insert(s); there is no index {index}", chain.len()));
        }
        if command.get("remove").and_then(Value::as_bool).unwrap_or(false) {
            let gone = chain.remove(index);
            return Ok(format!("{slot}: {} removed", gone.module));
        }
        let mut what = Vec::new();
        if let Some(to) = command.get("move").and_then(Value::as_u64) {
            let to = (to as usize).min(chain.len() - 1);
            let moved = chain.remove(index);
            what.push(format!("{} moved to position {}", moved.module, to + 1));
            chain.insert(to, moved);
            return Ok(format!("{slot}: {}", what.join(", ")));
        }
        if let Some(on) = command.get("on").and_then(Value::as_bool) {
            chain[index].on = on;
            what.push(format!("{} switched {}", chain[index].module, if on { "in" } else { "out" }));
        }
        if let Some(Value::Object(changes)) = command.get("settings") {
            chain[index].dsp.set(changes).map_err(|error| format!("{slot}: {}: {error}", chain[index].module))?;
            what.push(format!("{} set {}", chain[index].module, Value::Object(changes.clone())));
        }
        Ok(format!("{slot}: {}", what.join(", ")))
    }
}

fn number_setting(key: &str, value: &Value, low: f32, high: f32) -> Result<f32, String> {
    let number = value.as_f64().ok_or_else(|| format!("{key} must be a number"))? as f32;
    if !(low..=high).contains(&number) {
        return Err(format!("{key} {number} is outside {low} … {high}"));
    }
    Ok(number)
}

/// The preamp in front of every module and the trim after it (user, 2026-12-04: "the deep deep settings … preamplifier
/// with gain and overdrive"; 2026-12-06: "two drives, input drive and output drive"): GAIN into the module, DRIVE IN
/// a soft clip (tanh(k·x) / tanh(k), k = 10 × drive: none at 0, its full-scale peak kept) before it, DRIVE OUT the same
/// soft clip after it, then OUTPUT. At their defaults (0 decibels, 0 %, 0 %, 0 decibels) the audio is untouched. Its settings sit
/// beside the module's own: `pre_gain_db` −20 … +40, `pre_drive` 0 … 100, `out_drive` 0 … 100, `out_db` −20 … +20.
pub struct Preamp {
    inner: Box<dyn InsertProcessor>,
    gain_decibels: f32,
    drive: f32,
    output_drive: f32,
    output_decibels: f32,
    /// `split`'s input after GAIN and DRIVE IN, kept from block to block.
    split_input: Vec<Vec<f32>>,
}

const PREAMP_KEYS: [&str; 4] = ["pre_gain_db", "pre_drive", "out_drive", "out_db"];

/// the soft clip both drives use: tanh(k·x) / tanh(k), k = drive % / 10 (none at 0)
fn soft_clip(channels: &mut [&mut [f32]], gain: f32, drive: f32) {
    let steepness = drive / 10.0;
    let normaliser = if steepness > 0.0 { 1.0 / steepness.tanh() } else { 1.0 };
    for channel in channels.iter_mut() {
        for sample in channel.iter_mut() {
            let gained = *sample * gain;
            *sample = if steepness > 0.0 { (steepness * gained).tanh() * normaliser } else { gained };
        }
    }
}

impl Preamp {
    pub fn new(inner: Box<dyn InsertProcessor>) -> Preamp {
        Preamp { inner, gain_decibels: 0.0, drive: 0.0, output_drive: 0.0, output_decibels: 0.0, split_input: Vec::new() }
    }

    fn front(&self, channels: &mut [&mut [f32]]) {
        if self.gain_decibels == 0.0 && self.drive == 0.0 {
            return;
        }
        soft_clip(channels, 10f32.powf(self.gain_decibels / 20.0), self.drive);
    }

    fn back(&self, channels: &mut [&mut [f32]]) {
        if self.output_decibels == 0.0 && self.output_drive == 0.0 {
            return;
        }
        // DRIVE OUT, then the OUTPUT trim
        soft_clip(channels, 1.0, self.output_drive);
        let gain = 10f32.powf(self.output_decibels / 20.0);
        if gain != 1.0 {
            for channel in channels.iter_mut() {
                for sample in channel.iter_mut() {
                    *sample *= gain;
                }
            }
        }
    }
}

impl InsertProcessor for Preamp {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        self.front(channels);
        self.inner.process(sample_rate, channels);
        self.back(channels);
    }
    fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        self.front(channels);
        self.inner.process_keyed(sample_rate, channels, key);
        self.back(channels);
    }
    fn keyed(&self) -> bool {
        self.inner.keyed()
    }
    fn ways(&self) -> usize {
        self.inner.ways()
    }
    /// The preamp on the input, the module's split, the output stage on each way. Allocates nothing once the buffers
    /// have the block's size.
    fn split(&mut self, sample_rate: u32, input: &[&[f32]], outputs: &mut Vec<Vec<Vec<f32>>>) {
        if self.gain_decibels == 0.0 && self.drive == 0.0 {
            // Nothing in front: the module reads the input itself.
            self.inner.split(sample_rate, input, outputs);
        } else {
            let mut kept = std::mem::take(&mut self.split_input);
            kept.resize_with(input.len(), Vec::new);
            for (copy, channel) in kept.iter_mut().zip(input) {
                copy.clear();
                copy.extend_from_slice(channel);
            }
            let (mut slices, channel_count) = channel_slices(&mut kept);
            self.front(&mut slices[..channel_count]);
            let mut inputs: [&[f32]; MOST_CHANNELS] = [&[]; MOST_CHANNELS];
            for (slice, channel) in inputs.iter_mut().zip(&kept) {
                *slice = channel;
            }
            self.inner.split(sample_rate, &inputs[..channel_count], outputs);
            self.split_input = kept;
        }
        for output in outputs.iter_mut() {
            let (mut slices, channel_count) = channel_slices(output);
            self.back(&mut slices[..channel_count]);
        }
    }
    fn settings(&self) -> Value {
        let mut settings = self.inner.settings();
        if let Value::Object(object) = &mut settings {
            object.insert("pre_gain_db".into(), json!(self.gain_decibels));
            object.insert("pre_drive".into(), json!(self.drive));
            object.insert("out_drive".into(), json!(self.output_drive));
            object.insert("out_db".into(), json!(self.output_decibels));
        }
        settings
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        // the preamp's own first (checked before anything changes), the rest to the module
        let gain = changes.get("pre_gain_db").map(|value| number_setting("pre_gain_db", value, -20.0, 40.0)).transpose()?;
        let drive = changes.get("pre_drive").map(|value| number_setting("pre_drive", value, 0.0, 100.0)).transpose()?;
        let out_drive = changes.get("out_drive").map(|value| number_setting("out_drive", value, 0.0, 100.0)).transpose()?;
        let output = changes.get("out_db").map(|value| number_setting("out_db", value, -20.0, 20.0)).transpose()?;
        let rest: Map<String, Value> = changes.iter().filter(|(key, _)| !PREAMP_KEYS.contains(&key.as_str())).map(|(key, value)| (key.clone(), value.clone())).collect();
        if !rest.is_empty() {
            self.inner.set(&rest)?;
        }
        if let Some(gain_decibels) = gain { self.gain_decibels = gain_decibels; }
        if let Some(drive) = drive { self.drive = drive; }
        if let Some(drive) = out_drive { self.output_drive = drive; }
        if let Some(output_decibels) = output { self.output_decibels = output_decibels; }
        Ok(())
    }
    fn meters(&self) -> Value {
        self.inner.meters()
    }
    fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
        self.inner.read_meters(visit);
    }
}

/// A flag as a meter reads it: 0 or 1.
fn flag_meter(flag: bool) -> f32 {
    f32::from(u8::from(flag))
}

fn flag_setting(key: &str, value: &Value) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| format!("{key} must be true or false"))
}

/// The wrapper every module shares: the rate follows the host, the channels go straight through.
macro_rules! rate_and_process {
    () => {
        fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process(channels);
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
/// M423K delay, 1 … 1000 milliseconds (id DLY-1K).
mod delay;
/// M400F defective module (id RMA-404).
mod rma404;
/// M459S SONIC distortion (DIST.WBSps.ca; public: its VST3 / CLAP plugin, DIST.WBSps.ca/plugin, runs it directly).
pub mod sonic;
mod m466parts;
/// The McCurdy compressor (the CP159 homage, COMPRESSOR rack): INPUT SENS, COMP/L 3 · 4 · 6 · 12 · L, ATTACK, RELEASE, OUTPUT and its `GR` meter.
pub mod mccurdy_compressor;
/// The true peak and the look-ahead limiter on it: the M466L's TRUE PEAK (was the M466P, XTM.WBSps.ca#118).
pub mod truepeak;
/// The M466X Multiband Limiter: the M418's split, one M466L true-peak limiter per band, the sum and the linking.
pub mod multiband;
/// The McCurdy Radio filters: the EQ155 (faces EQ155A M462N, EQ155D M462D), the EQ150 (M462S) and the three-band filter (M462T).
pub mod mccurdy;
/// The modules whose DSP is in their own repository (M425 Trim.WBSps.ca …).
mod repository_modules;

/// M466 Compressor - Limiter (MODULES.DYNAMICS.M466).
mod m466 {
    use super::{flag_setting, number_setting, InsertProcessor};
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

    impl InsertProcessor for Insert {
        rate_and_process!();

        /// KEY (XTM.WBSps.ca#133): the detector hears the KEY, the gain element works on the programme. Why: a music
        /// bed compressed by the presenter's voice, a compressor keyed from a clean feed.
        fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process_keyed(channels, key);
        }

        fn keyed(&self) -> bool {
            true
        }

        fn settings(&self) -> Value {
            let settings = self.dsp.settings();
            json!({
                "insert": settings.insert, "comp": settings.comp, "lim": settings.lim, "de_ess": settings.de_ess, "meter_vu": settings.meter_vu,
                "sens_db": settings.sens_db, "comp_thld_db": settings.comp_thld_db, "slope": settings.slope, "comp_rls_s": settings.comp_rls_s,
                "lim_thld_db": settings.lim_thld_db, "lim_rls_s": settings.lim_rls_s, "ds_hz": settings.ds_hz,
                "comp_att_ms": settings.comp_att_ms, "knee_db": settings.knee_db,
            })
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "insert" => settings.insert = flag_setting(key, value)?,
                    "comp" => settings.comp = flag_setting(key, value)?,
                    "lim" => settings.lim = flag_setting(key, value)?,
                    "de_ess" => settings.de_ess = flag_setting(key, value)?,
                    "meter_vu" => settings.meter_vu = flag_setting(key, value)?,
                    "sens_db" => settings.sens_db = number_setting(key, value, -8.0, 10.0)?,
                    "comp_thld_db" => settings.comp_thld_db = number_setting(key, value, -20.0, 0.0)?,
                    "slope" => settings.slope = number_setting(key, value, 1.5, 10.0)?,
                    "comp_rls_s" => settings.comp_rls_s = number_setting(key, value, 0.1, 5.0)?,
                    "lim_thld_db" => settings.lim_thld_db = number_setting(key, value, 0.0, 20.0)?,
                    "lim_rls_s" => settings.lim_rls_s = number_setting(key, value, 0.1, 5.0)?,
                    "ds_hz" => settings.ds_hz = number_setting(key, value, 1000.0, 8000.0)?,
                    // the deep settings (the XTM's, not on the panel)
                    "comp_att_ms" => settings.comp_att_ms = number_setting(key, value, 0.1, 100.0)?,
                    "knee_db" => settings.knee_db = number_setting(key, value, 0.0, 20.0)?,
                    _ => return Err(format!("M466 has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
            Ok(())
        }

        fn meters(&self) -> Value {
            let meters = self.dsp.meters;
            json!({"comp_gr_db": meters.comp_gr_db, "lim_gr_db": meters.lim_gr_db, "led6": meters.led6, "led12": meters.led12,
                   "comp_led": meters.comp_led, "lim_led": meters.lim_led, "out_dbfs": meters.out_dbfs})
        }

        fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
            let meters = self.dsp.meters;
            visit("comp_gr_db", meters.comp_gr_db);
            visit("lim_gr_db", meters.lim_gr_db);
            visit("led6", super::flag_meter(meters.led6));
            visit("led12", super::flag_meter(meters.led12));
            visit("comp_led", super::flag_meter(meters.comp_led));
            visit("lim_led", super::flag_meter(meters.lim_led));
            visit("out_dbfs", meters.out_dbfs);
        }
    }

    impl Insert {
        /// The INSERT key and the GAIN REDUCTION / VU key in VU, as (in, VU). Why: M466Part asks each block on the audio
        /// thread, where `settings` (JSON, JavaScript Object Notation) would allocate (WBSps.ca-Site-building-tools#43).
        pub fn keys_in(&self) -> (bool, bool) {
            let settings = self.dsp.settings();
            (settings.insert, settings.meter_vu)
        }
    }
}

/// M406B Compressor/Limiter (MODULES.DYNAMICS.M406B): switch positions (THRESHOLD 0 … 10 = +8 … −12 dBm, COMPRESSION
/// 0 … 4 = 2, 3, 5, 10:1, L, RECOVERY 0 … 4 = ¼ … 5 s, DE-ESS 0 … 4 = 0 … 8 decibels); what they mean is read only.
mod m406b {
    use super::{flag_setting, number_setting, InsertProcessor};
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

    impl InsertProcessor for Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            let settings = self.dsp.settings();
            json!({"insert": settings.insert, "threshold": settings.threshold, "slope": settings.slope, "meter_vu": settings.meter_vu,
                "recovery": settings.recovery, "de_ess": settings.de_ess,
                "threshold_dbm": THRESHOLD_DBM[settings.threshold], "ratio": SLOPES[settings.slope], "recovery_s": RECOVERY_S[settings.recovery],
                "de_ess_db": DE_ESS_DB[settings.de_ess]})
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "insert" => settings.insert = flag_setting(key, value)?,
                    "meter_vu" => settings.meter_vu = flag_setting(key, value)?,
                    "threshold" => settings.threshold = number_setting(key, value, 0.0, 10.0)? as usize,
                    "slope" => settings.slope = number_setting(key, value, 0.0, 4.0)? as usize,
                    "recovery" => settings.recovery = number_setting(key, value, 0.0, 4.0)? as usize,
                    "de_ess" => settings.de_ess = number_setting(key, value, 0.0, 4.0)? as usize,
                    "threshold_dbm" | "ratio" | "recovery_s" | "de_ess_db" => {} // read only
                    _ => return Err(format!("M406B has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
            Ok(())
        }

        fn meters(&self) -> Value {
            let meters = self.dsp.meters;
            // "vu": what the M406M meter beside it reads, as its VU (Volume Unit) / gain reduction key says: the output (0 VU = −20 decibels relative to full scale),
            // or the gain reduction (0 = none, down the scale as it compresses); "comp": compressing 1 decibel or more
            let needle = if self.dsp.settings().meter_vu { meters.out_dbfs + 20.0 } else { -meters.gr_db };
            json!({"gr_db": meters.gr_db, "lamp": meters.lamp, "out_dbfs": meters.out_dbfs, "vu": needle, "comp": meters.lamp && meters.gr_db >= 1.0})
        }
    }
}

/// M467 Noise Gate (MODULES.DYNAMICS.M467).
mod m467 {
    use super::{flag_setting, number_setting, InsertProcessor};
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

    impl InsertProcessor for Insert {
        rate_and_process!();

        fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
            if sample_rate != self.rate && sample_rate > 0 {
                self.rate = sample_rate;
                self.dsp.set_sample_rate(sample_rate as f32);
            }
            self.dsp.process_keyed(channels, key);
        }

        fn keyed(&self) -> bool {
            true
        }

        fn settings(&self) -> Value {
            let settings = self.dsp.settings();
            json!({"gate": settings.gate, "thld_db": settings.thld_db, "atten_db": settings.atten_db, "rls_s": settings.rls_s, "fast": settings.fast, "comp_tie": settings.comp_tie,
                   "attack_ms": settings.attack_ms, "hold_ms": settings.hold_ms})
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "gate" => settings.gate = flag_setting(key, value)?,
                    "fast" => settings.fast = flag_setting(key, value)?,
                    "thld_db" => settings.thld_db = number_setting(key, value, -50.0, 0.0)?,
                    "atten_db" => settings.atten_db = number_setting(key, value, 0.0, 50.0)?,
                    "rls_s" => settings.rls_s = number_setting(key, value, 0.1, 5.0)?,
                    "comp_tie" => settings.comp_tie = number_setting(key, value, 0.0, 2.0)? as u8,
                    // the deep settings (the XTM's, not on the panel)
                    "attack_ms" => settings.attack_ms = number_setting(key, value, 0.05, 50.0)?,
                    "hold_ms" => settings.hold_ms = number_setting(key, value, 0.0, 2000.0)?,
                    _ => return Err(format!("M467 has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
            Ok(())
        }

        fn meters(&self) -> Value {
            let meters = self.dsp.meters;
            json!({"open": meters.open, "atten_db": meters.atten_db, "vu": meters.vu})
        }
    }
}

/// The M464 and M404 cut filters and the M402B (MODULES.FILTERS.M464, M404, M402B): switch positions.
mod filters {
    use super::{flag_setting, number_setting, InsertProcessor};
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

    impl InsertProcessor for M464Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            let settings = self.dsp.settings();
            json!({"lf_in": settings.lf_in, "lf": settings.lf, "hf_in": settings.hf_in, "hf": settings.hf, "lf_hz": wbs_m464::dsp::LF_HZ[settings.lf], "hf_hz": wbs_m464::dsp::HF_HZ[settings.hf]})
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "lf_in" => settings.lf_in = flag_setting(key, value)?,
                    "hf_in" => settings.hf_in = flag_setting(key, value)?,
                    "lf" => settings.lf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "hf" => settings.hf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "lf_hz" | "hf_hz" => {} // read only: what the position is
                    _ => return Err(format!("M464 has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
            Ok(())
        }

        fn meters(&self) -> Value {
            json!({})
        }
    }

    /// The M402B Effects Equalizer: HF, PRES and LF switches (0 … 10, 5 = 0 decibels), the PRES and LF bar knobs (0 … 4,
    /// LF 4 = OFF) and LF CUT; the decibels and hertz each position means are read only.
    pub struct M402BInsert {
        rate: u32,
        dsp: wbs_m402b::dsp::M402B,
    }

    impl Default for M402BInsert {
        fn default() -> Self {
            M402BInsert { rate: 48000, dsp: wbs_m402b::dsp::M402B::new(48000.0) }
        }
    }

    impl InsertProcessor for M402BInsert {
        rate_and_process!();

        fn settings(&self) -> Value {
            use wbs_m402b::dsp::{HF_LF_DB, LF_HZ, LF_OFF, PRES_DB, PRES_HZ};
            let settings = self.dsp.settings();
            json!({"hf": settings.hf, "pres": settings.pres, "pres_f": settings.pres_f, "lf": settings.lf, "lf_f": settings.lf_f, "lf_cut": settings.lf_cut,
                "hf_db": HF_LF_DB[settings.hf], "pres_db": PRES_DB[settings.pres], "pres_hz": PRES_HZ[settings.pres_f], "lf_db": HF_LF_DB[settings.lf],
                "lf_hz": if settings.lf_f == LF_OFF { Value::Null } else { json!(LF_HZ[settings.lf_f]) }})
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "hf" => settings.hf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "pres" => settings.pres = number_setting(key, value, 0.0, 10.0)? as usize,
                    "pres_f" => settings.pres_f = number_setting(key, value, 0.0, 4.0)? as usize,
                    "lf" => settings.lf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "lf_f" => settings.lf_f = number_setting(key, value, 0.0, 4.0)? as usize,
                    "lf_cut" => settings.lf_cut = flag_setting(key, value)?,
                    "hf_db" | "pres_db" | "pres_hz" | "lf_db" | "lf_hz" => {} // read only
                    _ => return Err(format!("M402B has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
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

    impl InsertProcessor for M404Insert {
        rate_and_process!();

        fn settings(&self) -> Value {
            use wbs_m404::dsp::{Mode, HF_HZ, LF_HZ};
            let settings = self.dsp.settings();
            let mode = match settings.mode {
                Mode::Hi => "hi",
                Mode::Both => "both",
                Mode::Lo => "lo",
            };
            json!({"eq_on": settings.eq_on, "mode": mode, "lf": settings.lf, "hf": settings.hf, "lf_hz": LF_HZ[settings.lf], "hf_hz": HF_HZ[settings.hf]})
        }

        fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
            use wbs_m404::dsp::Mode;
            let mut settings = self.dsp.settings();
            for (key, value) in changes {
                match key.as_str() {
                    "eq_on" => settings.eq_on = flag_setting(key, value)?,
                    "mode" => {
                        settings.mode = match value.as_str() {
                            Some("hi") => Mode::Hi,
                            Some("both") => Mode::Both,
                            Some("lo") => Mode::Lo,
                            _ => return Err("mode must be hi, both or lo".into()),
                        }
                    }
                    "lf" => settings.lf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "hf" => settings.hf = number_setting(key, value, 0.0, 10.0)? as usize,
                    "lf_hz" | "hf_hz" => {}
                    _ => return Err(format!("M404 has no control '{key}'")),
                }
            }
            self.dsp.set(settings);
            Ok(())
        }

        fn meters(&self) -> Value {
            json!({})
        }
    }
}

/// The M462 family equalisers (MODULES.FILTERS.M462, M462A, M462B).
mod equalisers {
    use super::{flag_setting, number_setting, InsertProcessor};
    use serde_json::{json, Map, Value};

    macro_rules! eq_insert {
        ($Name:ident, $crate_name:ident, $Processor:ident, $id:literal, { $($field:ident: $kind:ident $( ($low:expr, $high:expr) )?),* $(,)? }) => {
            pub struct $Name {
                rate: u32,
                dsp: $crate_name::dsp::$Processor,
            }
            impl Default for $Name {
                fn default() -> Self {
                    $Name { rate: 48000, dsp: $crate_name::dsp::$Processor::new(48000.0) }
                }
            }
            impl InsertProcessor for $Name {
                rate_and_process!();
                fn settings(&self) -> Value {
                    let settings = self.dsp.settings();
                    json!({ $( stringify!($field): settings.$field ),* })
                }
                fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
                    let mut settings = self.dsp.settings();
                    for (key, value) in changes {
                        match key.as_str() {
                            $( stringify!($field) => eq_insert!(@set settings.$field, key, value, $kind $( ($low, $high) )?), )*
                            _ => return Err(format!("{} has no control '{key}'", $id)),
                        }
                    }
                    self.dsp.set(settings);
                    Ok(())
                }
                fn meters(&self) -> Value {
                    json!({})
                }
            }
        };
        (@set $destination:expr, $key:ident, $value:ident, flag) => { $destination = flag_setting($key, $value)? };
        (@set $destination:expr, $key:ident, $value:ident, number ($low:expr, $high:expr)) => { $destination = number_setting($key, $value, $low, $high)? };
    }

    eq_insert!(M462Insert, wbs_m462, M462, "M462", {
        eq_in: flag, lf_bell: flag, lf_hz: number(25.0, 400.0), lf_gain_db: number(-15.0, 15.0),
        mf_q_high: flag, mf_hz: number(400.0, 5400.0), mf_gain_db: number(-15.0, 15.0),
        hf_bell: flag, hf_hz: number(1600.0, 24000.0), hf_gain_db: number(-15.0, 15.0),
    });
    eq_insert!(M462AInsert, wbs_m462a, M462A, "M462A", {
        eq_in: flag, lf_gain_db: number(-14.0, 14.0), lf_150: flag, lf_shelf: flag,
        mid_hz: number(200.0, 7000.0), mid_q: number(0.6, 2.5), mid_gain_db: number(-14.0, 14.0),
        hf_gain_db: number(-14.0, 14.0), hf_10k: flag, drive_pct: number(0.0, 100.0),
    });
    eq_insert!(M462BInsert, wbs_m462b, M462B, "M462B", {
        eq_in: flag, lf_hz: number(30.0, 400.0), lf_gain_db: number(-14.0, 14.0),
        lmf_hz: number(150.0, 2000.0), lmf_q: number(0.5, 3.0), lmf_gain_db: number(-14.0, 14.0),
        hmf_hz: number(800.0, 8000.0), hmf_q: number(0.5, 3.0), hmf_gain_db: number(-14.0, 14.0),
        hf_hz: number(3000.0, 16000.0), hf_gain_db: number(-14.0, 14.0),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(chains: &mut InsertChains, command: Value) -> Result<Change, String> {
        chains.post(command.as_object().unwrap())
    }

    /// A chain saved with the retired M807 loads without it: the audio passes, the other inserts stay.
    #[test]
    fn a_saved_m807_loads_as_nothing() {
        let mut chains = InsertChains::new(&[]);
        chains.load(&json!({"1": [{"module": "M807", "settings": {"go": true}}, {"module": "M425", "settings": {}}]}));
        assert_eq!(chains.chains["1"].iter().map(|insert| insert.module).collect::<Vec<_>>(), vec!["M425"]);
        assert!(InsertSlot::new("M807").is_none());
    }

    #[test]
    fn every_module_inserts_and_processes() {
        let mut chains = InsertChains::new(&[]);
        for module in MODULES {
            post(&mut chains, json!({"slot": "1", "add": module.id})).unwrap();
        }
        let (mut left, mut right) = (vec![0.1f32; 128], vec![0.1f32; 128]);
        chains.process("1", 48000, &mut [&mut left, &mut right]);
        assert!(left.iter().all(|sample| sample.is_finite()));
        assert_eq!(chains.status()["slots"]["1"].as_array().unwrap().len(), MODULES.len());
    }

    #[test]
    fn the_limiter_limits_and_settings_are_checked() {
        let mut chains = InsertChains::new(&["0", "1"]);
        assert!(post(&mut chains, json!({"slot": "7", "add": "M466"})).is_err());
        assert!(post(&mut chains, json!({"slot": "0", "add": "M999"})).is_err());
        post(&mut chains, json!({"slot": "0", "add": "M466"})).unwrap();
        assert!(post(&mut chains, json!({"slot": "0", "index": 0, "settings": {"sens_db": 40.0}})).is_err());
        post(&mut chains, json!({"slot": "0", "index": 0, "settings": {"lim_thld_db": 0.0, "comp": false}})).unwrap();
        let mut block = vec![0.8f32; 4800];
        chains.process("0", 48000, &mut [&mut block]);
        assert!(block[4799] < 0.2, "limited, got {}", block[4799]);
        post(&mut chains, json!({"slot": "0", "index": 0, "on": false})).unwrap();
        assert!(!chains.active("0"));
    }

    #[test]
    fn the_m464_cuts_low_end() {
        let mut chains = InsertChains::new(&[]);
        post(&mut chains, json!({"slot": "x", "add": "M464"})).unwrap();
        post(&mut chains, json!({"slot": "x", "index": 0, "settings": {"lf_in": true, "lf": 10}})).unwrap();
        // 50 hertz far below the top LF CUT position: well down after it settles
        let mut block: Vec<f32> = (0..48000).map(|sample_index| (2.0 * std::f32::consts::PI * 50.0 * sample_index as f32 / 48000.0).sin()).collect();
        chains.process("x", 48000, &mut [&mut block]);
        let peak = block[24000..].iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak < 0.1, "50 Hz through the M464 at its top LF CUT: {peak}");
    }

    #[test]
    fn saved_chains_load_back_and_move() {
        let mut chains = InsertChains::new(&[]);
        post(&mut chains, json!({"slot": "2", "add": "M404"})).unwrap();
        post(&mut chains, json!({"slot": "2", "add": "M467"})).unwrap();
        post(&mut chains, json!({"slot": "2", "index": 0, "settings": {"mode": "lo", "lf": 4}})).unwrap();
        post(&mut chains, json!({"slot": "2", "index": 1, "move": 0})).unwrap();
        let saved = chains.save();
        let mut reloaded = InsertChains::new(&[]);
        reloaded.load(&saved);
        assert_eq!(reloaded.save(), saved);
        assert_eq!(reloaded.chains["2"][0].module, "M467");
        assert_eq!(reloaded.chains["2"][1].dsp.settings()["mode"], "lo");
    }

    #[test]
    fn the_preamp() {
        let mut insert = InsertSlot::new("M464").unwrap();
        assert_eq!(insert.dsp.settings()["pre_drive"], json!(0.0));
        let mut changes = Map::new();
        changes.insert("pre_gain_db".into(), json!(6.0));
        changes.insert("pre_drive".into(), json!(50.0));
        insert.dsp.set(&changes).unwrap();
        assert!(insert.dsp.set(&Map::from_iter([("pre_drive".to_string(), json!(101.0))])).is_err());
        // driven hard, a full-scale sine stays inside full scale
        let mut left = vec![1.0f32; 64];
        let mut right = vec![-1.0f32; 64];
        insert.dsp.process(48000, &mut [&mut left[..], &mut right[..]]);
        assert!(left.iter().chain(right.iter()).all(|sample| sample.abs() <= 1.0001), "clipped softly");
    }
}