// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The M466 exploded into three new modules, each one of its circuits alone (user, 2026-12-09: "explode the M466 into
//! some sub modules M466L just the limiter and VU (Volume Unit) meter needs makeup gain knob M466D is just the de esser", "M466C
//! is just the compression circuit", "they are all new modules that did not exist"). Each is the M466's own DSP (Digital Signal Processing)
//! (MODULES.DYNAMICS.M466, wbs_m466::dsp) with only its circuit switched in, and its own controls:
//!
//!   M466L  limiter (50:1): SENS, LIMIT THRESHOLD, RELEASE, MAKEUP (0 … +20 decibels after it); LIMIT 6 / 12 and LIMIT lamps, a VU on
//!          the output
//!   M466D  de-esser: the compressor's detector through the DS-NG band (1 … 8 kilohertz), THRESHOLD, RANGE (its slope, 1.5 … 10:1);
//!          the DS lamp; a VU reading what it takes off
//!   M466C  compressor: SENS, COMPRESSION THRESHOLD, SLOPE, RELEASE, MAKEUP; the COMPRESSION lamp; a VU with its GAIN REDUCTION / VU key (user, 2026-12-09:
//!          "each the m466C need a meter as well the meter needs a switch for gain reductions and VU"): out, the
//!          needle at −GAIN REDUCTION (0 = none, −10 = 10 decibels off); in, the output
//!
//! The M466L also has TRUE PEAK (the TRUE PEAK key, `tp`; out by default, so an M466L sounds as it always did): in, its
//! limiter is the look-ahead limiter on the true peak of the retired M466P (truepeak.rs; user, 2026-12-13: "this
//! limiter should be retired and consolidated with the M466L"): CEILING −12 … 0 decibels true peak, LOOK-AHEAD 0.5 … 5 milliseconds (its
//! latency, to the sample), RELEASE 10 … 1000 milliseconds, DRIVE 0 … +20 decibels, LINK. In TRUE PEAK the M466's circuit, SENS and
//! MAKEUP stand aside: DRIVE is the gain into it and CEILING is the output's level (a MAKEUP after it would break the
//! ceiling). A saved M466P loads as an M466L in TRUE PEAK with the same settings (lib.rs `InsertSlot::new`).
//!
//! All: INSERT (in / out). Meters as the M466's, and `vu` (the output, −20 … +3 on the VU, 0 VU = −20 decibels relative to full scale).
//! M466L and M466C take a KEY, as the M466 (XTM.WBSps.ca#133): their detector hears it. The de-esser listens to its
//! own sibilance only.

use super::m466::Insert as M466;
use super::truepeak::TruePeakLimiter;
use super::{number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, PartialEq)]
pub enum Part { Limiter, DeEsser, Compressor }

pub struct M466Part {
    part: Part,
    inner: M466,
    makeup_decibels: f32,
    output_decibels_full_scale: f32,
    /// M466L: TRUE PEAK in (the look-ahead limiter instead of the M466's)
    true_peak_in: bool,
    true_peak_limiter: TruePeakLimiter,
}

/// The M466L's TRUE PEAK controls (the retired M466P's). Why: `set` hands them to the true-peak limiter.
const TRUE_PEAK_KEYS: &[&str] = &["ceiling_dbtp", "lookahead_ms", "release_ms", "drive_db", "link"];

impl M466Part {
    pub fn new(part: Part) -> M466Part {
        let mut module = M466Part { part, inner: M466::default(), makeup_decibels: 0.0, output_decibels_full_scale: -120.0, true_peak_in: false, true_peak_limiter: TruePeakLimiter::new() };
        // only its own circuit
        let (compressor_in, limiter_in, de_esser_in) = match part { Part::Limiter => (false, true, false), Part::DeEsser => (true, false, true), Part::Compressor => (true, false, false) };
        let mut fixed = Map::new();
        fixed.insert("comp".into(), json!(compressor_in));
        fixed.insert("lim".into(), json!(limiter_in));
        fixed.insert("de_ess".into(), json!(de_esser_in));
        if part == Part::DeEsser {
            fixed.insert("slope".into(), json!(5.0));
            fixed.insert("comp_thld_db".into(), json!(-12.0));
        }
        let _ = module.inner.set(&fixed);
        module
    }
    fn id(&self) -> &'static str { match self.part { Part::Limiter => "M466L", Part::DeEsser => "M466D", Part::Compressor => "M466C" } }
    /// its own controls (the rest of the M466's are fixed)
    fn keys(&self) -> &'static [&'static str] {
        match self.part {
            Part::Limiter => &["insert", "sens_db", "lim_thld_db", "lim_rls_s"],
            Part::DeEsser => &["insert", "sens_db", "ds_hz", "comp_thld_db", "slope", "comp_rls_s"],
            Part::Compressor => &["insert", "sens_db", "comp_thld_db", "slope", "comp_rls_s", "comp_att_ms", "knee_db", "meter_vu"],
        }
    }
    /// Makes an M466L in TRUE PEAK: what a saved M466P loads as. Why: the M466P was retired into the M466L
    /// (2026-12-13), its settings are the M466L's TRUE PEAK controls by the same names.
    pub fn true_peak() -> M466Part {
        let mut module = M466Part::new(Part::Limiter);
        module.true_peak_in = true;
        module
    }
    /// Is the true-peak limiter the one at work? Why: process, settings and meters follow it.
    fn true_peak_on(&self) -> bool { self.part == Part::Limiter && self.true_peak_in }
    /// SENS and MAKEUP on every one, in the same place (user, 2026-12-09: "the Makeup and sens should be on each module
    /// in the same place")
    fn has_makeup(&self) -> bool { true }
}

impl InsertProcessor for M466Part {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        self.process_keyed(sample_rate, channels, &[]);
    }
    /// The M466's KEY on the limiter and the compressor (XTM (Ward-Beck XTM console) issue #133). Why: the detector hears the KEY when there is one.
    fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        if self.true_peak_on() {
            // TRUE PEAK: the look-ahead limiter alone (its own IN follows INSERT); the output's peak for the VU
            self.true_peak_limiter.process(sample_rate, channels);
            let peak = channels.iter().flat_map(|channel| channel.iter()).fold(0f32, |running, sample| running.max(sample.abs()));
            self.output_decibels_full_scale = if peak > 1e-6 { 20.0 * peak.log10() } else { -120.0 };
            return;
        }
        let key = if self.keyed() { key } else { &[] };
        self.inner.process_keyed(sample_rate, channels, key);
        let (on, _) = self.inner.keys_in();
        let makeup_gain = if on && self.has_makeup() { 10f32.powf(self.makeup_decibels / 20.0) } else { 1.0 };
        let mut peak = 0f32;
        for channel in channels.iter_mut() {
            for sample in channel.iter_mut() {
                *sample *= makeup_gain;
                peak = peak.max(sample.abs());
            }
        }
        self.output_decibels_full_scale = if peak > 1e-6 { 20.0 * peak.log10() } else { -120.0 };
    }
    fn keyed(&self) -> bool {
        self.part != Part::DeEsser
    }
    fn settings(&self) -> Value {
        let all = self.inner.settings();
        let mut object = Map::new();
        for key in self.keys() { object.insert((*key).into(), all[*key].clone()); }
        if self.has_makeup() { object.insert("makeup_db".into(), json!(self.makeup_decibels)); }
        if self.part == Part::Limiter {
            object.insert("tp".into(), json!(self.true_peak_in));
            let true_peak_settings = self.true_peak_limiter.settings();
            for key in TRUE_PEAK_KEYS { object.insert((*key).into(), true_peak_settings[*key].clone()); }
        }
        Value::Object(object)
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        // every control checked first: nothing changes when one is wrong
        let (mut pass, mut true_peak_pass) = (Map::new(), Map::new());
        let (mut makeup, mut true_peak_in) = (self.makeup_decibels, self.true_peak_in);
        for (key, value) in changes {
            if key == "makeup_db" && self.has_makeup() { makeup = number_setting(key, value, 0.0, 20.0)?; }
            else if self.keys().contains(&key.as_str()) { pass.insert(key.clone(), value.clone()); }
            else if self.part == Part::Limiter && key == "tp" { true_peak_in = value.as_bool().ok_or_else(|| "tp must be true or false".to_string())?; }
            else if self.part == Part::Limiter && TRUE_PEAK_KEYS.contains(&key.as_str()) { true_peak_pass.insert(key.clone(), value.clone()); }
            else { return Err(format!("{} has no control '{key}'", self.id())); }
        }
        if let Some(value) = pass.get("insert") { true_peak_pass.insert("insert".into(), value.clone()); }
        let mut checker = TruePeakLimiter::new();
        checker.set(&self.true_peak_limiter.settings().as_object().cloned().unwrap_or_default())?;
        checker.set(&true_peak_pass)?;
        self.inner.set(&pass)?;
        if self.part == Part::Limiter { self.true_peak_limiter.set(&true_peak_pass)?; }
        (self.makeup_decibels, self.true_peak_in) = (makeup, true_peak_in);
        Ok(())
    }
    fn meters(&self) -> Value {
        if self.true_peak_on() {
            // TRUE PEAK: the lamps from its gain reduction (LIMIT 6 / 12, LIMIT at 1 decibel), the VU on the output,
            // the output's true peak and the latency (the look-ahead, to the sample)
            let mut meters = self.true_peak_limiter.meters();
            let gain_reduction = meters["gr_db"].as_f64().unwrap_or(0.0);
            let on = meters["lamp"].as_bool().unwrap_or(false);
            meters["led6"] = json!(on && gain_reduction >= 6.0);
            meters["led12"] = json!(on && gain_reduction >= 12.0);
            meters["lim_led"] = json!(on && gain_reduction >= 1.0);
            meters["out_dbfs"] = json!((self.output_decibels_full_scale * 10.0).round() / 10.0);
            meters["vu"] = json!((((self.output_decibels_full_scale + 20.0).clamp(-20.0, 3.0)) * 10.0).round() / 10.0);
            return meters;
        }
        let mut meters = self.inner.meters();
        meters["out_dbfs"] = json!((self.output_decibels_full_scale * 10.0).round() / 10.0);
        let output_needle = (self.output_decibels_full_scale + 20.0).clamp(-20.0, 3.0);
        let gain_reduction_needle = -(meters["comp_gr_db"].as_f64().unwrap_or(0.0) as f32).clamp(0.0, 20.0);
        // M466C: its GAIN REDUCTION / VU key; M466D: what it takes off (its VU reads gain reduction); M466L: the output
        let needle = match self.part {
            Part::Compressor if !self.inner.settings()["meter_vu"].as_bool().unwrap_or(false) => gain_reduction_needle,
            Part::DeEsser => gain_reduction_needle,
            _ => output_needle,
        };
        meters["vu"] = json!((needle * 10.0).round() / 10.0);
        meters
    }
    fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
        let round_tenth = |value: f32| (value * 10.0).round() / 10.0;
        let output = self.output_decibels_full_scale;
        let output_needle = (output + 20.0).clamp(-20.0, 3.0);
        if self.true_peak_on() {
            let (mut gain_reduction, mut on) = (0.0f32, false);
            self.true_peak_limiter.read_meters(&mut |name, value| {
                match name {
                    "gr_db" => gain_reduction = value,
                    "lamp" => on = value > 0.5,
                    _ => {}
                }
                visit(name, value);
            });
            visit("led6", super::flag_meter(on && gain_reduction >= 6.0));
            visit("led12", super::flag_meter(on && gain_reduction >= 12.0));
            visit("lim_led", super::flag_meter(on && gain_reduction >= 1.0));
            visit("out_dbfs", round_tenth(output));
            visit("vu", round_tenth(output_needle));
            return;
        }
        let mut compression = 0.0f32;
        self.inner.read_meters(&mut |name, value| {
            if name == "comp_gr_db" {
                compression = value;
            }
            // The M466's own output reading is replaced by the one after MAKEUP.
            if name != "out_dbfs" {
                visit(name, value);
            }
        });
        visit("out_dbfs", round_tenth(output));
        let gain_reduction_needle = -compression.clamp(0.0, 20.0);
        let needle = match self.part {
            Part::Compressor if !self.inner.keys_in().1 => gain_reduction_needle,
            Part::DeEsser => gain_reduction_needle,
            _ => output_needle,
        };
        visit("vu", round_tenth(needle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level_decibels: f32, frequency_hertz: f32) -> Vec<f32> {
        let amplitude = 10f32.powf(level_decibels / 20.0);
        (0..48000).map(|sample_index| amplitude * (std::f32::consts::TAU * frequency_hertz * sample_index as f32 / 48000.0).sin()).collect()
    }
    fn peak_after_settling(samples: &[f32]) -> f32 { samples[24000..].iter().fold(0.0f32, |running, sample| running.max(sample.abs())) }

    #[test]
    fn each_only_its_own_controls() {
        let mut limiter = M466Part::new(Part::Limiter);
        assert!(limiter.set(json!({"slope": 3.0}).as_object().unwrap()).is_err(), "the limiter has no slope");
        assert!(limiter.set(json!({"makeup_db": 6.0}).as_object().unwrap()).is_ok());
        let mut de_esser = M466Part::new(Part::DeEsser);
        assert!(de_esser.set(json!({"makeup_db": 6.0}).as_object().unwrap()).is_ok(), "MAKEUP on every one");
        assert!(de_esser.set(json!({"ds_hz": 6000.0}).as_object().unwrap()).is_ok());
    }

    #[test]
    fn makeup_lifts_the_output() {
        let run_blocks = |makeup_decibels: f32| {
            let mut compressor = M466Part::new(Part::Compressor);
            compressor.set(json!({"makeup_db": makeup_decibels}).as_object().unwrap()).unwrap();
            let mut signal = tone(-30.0, 1000.0);
            compressor.process(48000, &mut [&mut signal]);
            peak_after_settling(&signal)
        };
        let (flat, lifted) = (run_blocks(0.0), run_blocks(6.0));
        assert!((20.0 * (lifted / flat).log10() - 6.0).abs() < 0.2);
    }

    #[test]
    fn de_esser_takes_more_off_the_highs() {
        let reduction = |frequency_hertz: f32| {
            let mut de_esser = M466Part::new(Part::DeEsser);
            de_esser.set(json!({"ds_hz": 6000.0, "comp_thld_db": -20.0}).as_object().unwrap()).unwrap();
            let mut signal = tone(-6.0, frequency_hertz);
            de_esser.process(48000, &mut [&mut signal]);
            20.0 * (peak_after_settling(&signal) / 10f32.powf(-6.0 / 20.0)).log10()
        };
        assert!(reduction(6000.0) < reduction(300.0) - 3.0, "6 kHz {} vs 300 Hz {}", reduction(6000.0), reduction(300.0));
    }

    /// Runs `planar` through `module` in 256-frame blocks, as a host does.
    fn run_blocks(module: &mut M466Part, planar: &mut [Vec<f32>]) {
        let frame_count = planar[0].len();
        let mut start = 0;
        while start < frame_count {
            let end = (start + 256).min(frame_count);
            let mut channels: Vec<&mut [f32]> = planar.iter_mut().map(|channel| &mut channel[start..end]).collect();
            module.process(48000, &mut channels);
            start = end;
        }
    }

    /// The M466P's done-when (XTM.WBSps.ca#118), now on the M466L in TRUE PEAK: a programme with inter-sample overs
    /// never leaves above CEILING + 0.1 decibel true peak, at every CEILING, LOOK-AHEAD, LINK and DRIVE tried.
    #[test]
    fn true_peak_never_exceeds_the_ceiling_by_more_than_a_tenth() {
        use crate::truepeak::{decibels_true_peak, tests::programme};
        let source = programme();
        assert!(decibels_true_peak(&source[0]) > 2.0);
        for (ceiling, lookahead, link, drive) in [(-1.0, 1.5, true, 0.0), (-1.0, 0.5, true, 6.0), (-6.0, 5.0, false, 0.0), (0.0, 2.0, true, 12.0), (-12.0, 1.0, false, 20.0)] {
            let mut limiter = M466Part::new(Part::Limiter);
            limiter.set(json!({"tp": true, "ceiling_dbtp": ceiling, "lookahead_ms": lookahead, "link": link, "drive_db": drive}).as_object().unwrap()).unwrap();
            let mut processed = source.clone();
            run_blocks(&mut limiter, &mut processed);
            for (channel_index, channel) in processed.iter().enumerate() {
                let true_peak = decibels_true_peak(channel);
                assert!(true_peak <= ceiling as f64 + 0.1, "ceiling {ceiling} look-ahead {lookahead} link {link} drive {drive}: channel {channel_index} reads {true_peak:.3} dBTP");
            }
        }
    }

    /// TRUE PEAK's latency is LOOK-AHEAD to the sample: a click under the ceiling leaves exactly that many samples
    /// later, untouched; the meter reports it. Out (INSERT), straight through.
    #[test]
    fn true_peak_latency_is_the_look_ahead_to_the_sample() {
        for lookahead_milliseconds in [0.5f32, 1.5, 2.7, 5.0] {
            let mut limiter = M466Part::true_peak();
            limiter.set(json!({"lookahead_ms": lookahead_milliseconds}).as_object().unwrap()).unwrap();
            let mut signal = vec![vec![0f32; 2048]];
            signal[0][100] = 0.25;
            run_blocks(&mut limiter, &mut signal);
            let want = (lookahead_milliseconds as f64 * 48.0).round() as usize;
            let at = signal[0].iter().position(|sample| *sample != 0.0).unwrap();
            assert_eq!(at, 100 + want, "look-ahead {lookahead_milliseconds} ms");
            assert_eq!(signal[0][at], 0.25);
            assert_eq!(limiter.meters()["latency_samples"], want);
        }
        let mut limiter = M466Part::true_peak();
        limiter.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let sine: Vec<f32> = (0..4800).map(|sample_index| (sample_index as f32 * 0.05).sin()).collect();
        let mut signal = vec![sine.clone()];
        run_blocks(&mut limiter, &mut signal);
        assert_eq!(signal[0], sine);
    }

    /// TRUE PEAK is out by default and its controls are refused when wrong, nothing changing; the other parts have none.
    #[test]
    fn true_peak_is_out_by_default_and_checked() {
        let mut limiter = M466Part::new(Part::Limiter);
        assert_eq!(limiter.settings()["tp"], false);
        assert!(limiter.set(json!({"tp": true, "ceiling_dbtp": 3.0}).as_object().unwrap()).is_err());
        assert_eq!(limiter.settings()["tp"], false);
        assert_eq!(limiter.settings()["ceiling_dbtp"], -1.0);
        assert!(M466Part::new(Part::Compressor).set(json!({"tp": true}).as_object().unwrap()).is_err());
        assert!(M466Part::new(Part::DeEsser).set(json!({"ceiling_dbtp": -1.0}).as_object().unwrap()).is_err());
    }
}
