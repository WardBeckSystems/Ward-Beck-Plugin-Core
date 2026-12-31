// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The inserts whose DSP (Digital Signal Processing) lives in their own module repository `<Function>.WBSps.ca/rust` (user, 2026-12-13: "each deserves
//! its own repository"): the crate has the JSON (JavaScript Object Notation) settings itself (`process`, `settings`, `set`, `meters`), so the insert here
//! only hands them on.
//!
//! - M425 Trim Module (Trim.WBSps.ca, wbs-m425)
//! - M468S Channel Shuffler (Channel-Shuffler.WBSps.ca, wbs-m468s): each output any of the flow's channels
//! - M423 Long Delay (Long-Delay.WBSps.ca, wbs-m423), keyed with its COVER on: its KEY the cover sound
//! - M464V Variable Filter (Variable-Filter.WBSps.ca, wbs-variable-filter)
//! - M401F Feedback Suppressor (Feedback-Suppressor.WBSps.ca, wbs-feedback-suppressor)
//! - M417 Ambient Compensator (Ambient-Compensator.WBSps.ca, wbs-ambient-compensator), keyed: its KEY the sensing
//!   microphone
//! - M406L Leveler (Leveler.WBSps.ca, wbs-leveler): slow AGC (Automatic Gain Control) to a loudness target
//! - M462P Parametric Equalizer (Parametric-EQ.WBSps.ca, wbs-parametric-eq)
//! - M402G Graphic Equalizer (Graphic-EQ.WBSps.ca, wbs-graphic-eq)
//! - M404F FIR (Finite Impulse Response) Filter (FIR-Filter.WBSps.ca, wbs-fir-filter)
//! - M418 Crossover (Crossover.WBSps.ca, wbs-crossover)
//! - M426 Pitch Shifter (Pitch-Shifter.WBSps.ca, wbs-pitch-shifter): phase vocoder or two read heads
//! - M467E Expander (Expander.WBSps.ca, wbs-expander): downward expander, RATIO 1:1.5 … 1:4
//! - M466R RMS (Root Mean Square) Limiter (RMS-Limiter.WBSps.ca, wbs-rms-limiter): slow RMS (thermal) limiter for loudspeakers
//! - M465E Multi-tap Echo (Multi-Tap-Echo.WBSps.ca, wbs-multi-tap-echo): four taps, damped feedback, tempo
//! - M427 Flanger (Flanger.WBSps.ca, wbs-flanger): swept fractional delay
//! - M428 Frequency Shifter (Frequency-Shifter.WBSps.ca, wbs-frequency-shifter): single sideband
//! - CM-14 Real-time Analyser (RTA.WBSps.ca, wbs-rta): third-octave / octave bands; the audio passes
//! - CM-15 Transfer Function Analyser (Transfer-Function.WBSps.ca, wbs-transfer-function), keyed: its KEY the REFERENCE
//!
//! Why one file: every one of them is the same four lines; a new one is one `repository_insert!` line.

use super::InsertProcessor;
use serde_json::{Map, Value};

/// Makes insert `$name` over the repository crate's type `$ty`. Why: the crates share the shape of the InsertProcessor trait, without
/// depending on this crate (no cycle: Plugin-Core takes them by git URL (Uniform Resource Locator)).
macro_rules! repository_insert {
    ($name:ident, $ty:ty $(, $read_meters:ident)?) => {
        pub struct $name(pub $ty);
        impl InsertProcessor for $name {
            fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
                self.0.process(sample_rate, channels)
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
                self.0.set(changes)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
            $(
                fn $read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
                    self.0.$read_meters(visit)
                }
            )?
        }
    };
}

repository_insert!(M425, wbs_m425::Trim);
repository_insert!(M468S, wbs_m468s::Shuffler);
repository_insert!(M464V, wbs_variable_filter::M464V, read_meters);
repository_insert!(M401F, wbs_feedback_suppressor::M401F);
repository_insert!(M406L, wbs_leveler::M406L, read_meters);

/// Makes keyed insert `$name` over the repository crate's type `$ty` (it also has `process_keyed` and `keyed`). Why: a module
/// with a KEY input (the M417's sensing microphone) is handed its KEY too.
macro_rules! repository_insert_keyed {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl InsertProcessor for $name {
            fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
                self.0.process(sample_rate, channels)
            }
            fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
                self.0.process_keyed(sample_rate, channels, key)
            }
            fn keyed(&self) -> bool {
                self.0.keyed()
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
                self.0.set(changes)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}

repository_insert_keyed!(M417, wbs_ambient_compensator::M417);
// the M423 Long Delay is keyed only with its COVER on: its KEY is the cover sound (XTM.WBSps.ca#282)
repository_insert_keyed!(M423, wbs_m423::LongDelay);

/// Makes split insert `$name` over the repository crate's type `$ty` (it also has `ways` and `split`). Why: a module that
/// splits its input into ways (the M418 Crossover, XTM.WBSps.ca#127) is asked for its ways by the Tap's racks.
macro_rules! repository_insert_split {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl InsertProcessor for $name {
            fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
                self.0.process(sample_rate, channels)
            }
            fn ways(&self) -> usize {
                self.0.ways
            }
            fn split(&mut self, sample_rate: u32, input: &[&[f32]], outputs: &mut Vec<Vec<Vec<f32>>>) {
                self.0.split(sample_rate, input, outputs)
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
                self.0.set(changes)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}
repository_insert!(M462P, wbs_parametric_eq::M462P, read_meters);
repository_insert!(M402G, wbs_graphic_eq::M402G, read_meters);
repository_insert!(M404F, wbs_fir_filter::M404F, read_meters);
repository_insert_split!(M418, wbs_crossover::M418);
repository_insert!(M426, wbs_pitch_shifter::M426);
repository_insert!(M467E, wbs_expander::M467E, read_meters);
repository_insert!(M466R, wbs_rms_limiter::M466R, read_meters);
repository_insert!(M465E, wbs_multi_tap_echo::M465E);
repository_insert!(M427, wbs_flanger::M427);
repository_insert!(M428, wbs_frequency_shifter::M428);
repository_insert!(CM14, wbs_rta::CM14);
repository_insert_keyed!(CM15, wbs_transfer_function::CM15);

#[cfg(test)]
mod tests {
    use crate::InsertSlot;
    use serde_json::json;

    /// Each module of the plugin bundle gives by `read_meters` the same names and values as `meters`, before any audio
    /// and after half a second of it (the M466L also in TRUE PEAK).
    #[test]
    fn read_meters_gives_what_meters_gives() {
        for (id, true_peak) in ["M466C", "M466L", "M466D", "M466S", "M464V", "M462P", "M402G", "M404F", "M467E", "M466R", "M406L", "M466X", "M466"].into_iter().map(|id| (id, false)).chain([("M466L", true)]) {
            let mut insert = InsertSlot::new(id).expect("listed");
            if true_peak {
                insert.dsp.set(json!({"tp": true}).as_object().unwrap()).unwrap();
            }
            for round in 0..2 {
                if round == 1 {
                    let mut left: Vec<f32> = (0..24_000).map(|sample_index| (sample_index as f32 * 0.13).sin() * 0.9).collect();
                    let mut right = left.clone();
                    for (left_block, right_block) in left.chunks_mut(256).zip(right.chunks_mut(256)) {
                        insert.dsp.process(48000, &mut [left_block, right_block]);
                    }
                }
                let expected = insert.dsp.meters();
                let mut count = 0;
                insert.dsp.read_meters(&mut |name, value| {
                    count += 1;
                    let wanted = match &expected[name] {
                        serde_json::Value::Bool(flag) => f32::from(u8::from(*flag)),
                        serde_json::Value::Null => f32::NAN,
                        number => number.as_f64().unwrap_or_else(|| panic!("{id}: no meter {name}")) as f32,
                    };
                    assert!(value == wanted || (value.is_nan() && wanted.is_nan()), "{id} {name}: {value} is not {wanted}");
                });
                assert_eq!(Some(count), expected.as_object().map(|meters| meters.len()), "{id}");
            }
        }
    }

    #[test]
    fn m425_is_an_insert_with_its_settings() {
        let mut insert = InsertSlot::new("M425").expect("M425 is listed");
        insert.dsp.set(json!({"sel": 2, "invert": true}).as_object().unwrap()).unwrap();
        let settings = insert.dsp.settings();
        assert_eq!((settings["sel"].clone(), settings["invert"].clone(), settings["pre_gain_db"].clone()), (json!(2), json!(true), json!(0.0)));
        let mut left = vec![0.5f32; 64];
        let mut right = vec![0.5f32; 64];
        insert.dsp.process(48000, &mut [&mut left, &mut right]);
        assert_eq!((left[10], right[10]), (0.5, -0.5));
    }

    #[test]
    fn m468s_is_an_insert_that_swaps() {
        let mut insert = InsertSlot::new("M468S").expect("M468S is listed");
        insert.dsp.set(json!({"preset": 1}).as_object().unwrap()).unwrap();
        assert_eq!(insert.dsp.settings()["preset"], json!(1));
        let mut left = vec![0.5f32; 64];
        let mut right = vec![-0.25f32; 64];
        insert.dsp.process(48000, &mut [&mut left, &mut right]);
        assert_eq!((left[63], right[63]), (-0.25, 0.5));
    }

    #[test]
    fn m464v_is_an_insert_that_cuts() {
        let mut insert = InsertSlot::new("M464V").expect("M464V is listed");
        insert.dsp.set(json!({"type": "hp", "family": "bw", "slope": 48, "hz": 1000.0}).as_object().unwrap()).unwrap();
        // 250 hertz two octaves under a 48 decibels per octave corner: about −96 decibels
        let mut signal: Vec<f32> = (0..48000).map(|sample_index| (std::f32::consts::TAU * 250.0 * sample_index as f32 / 48000.0).sin()).collect();
        insert.dsp.process(48000, &mut [&mut signal]);
        assert!(signal[24000..].iter().all(|sample| sample.abs() < 1e-3));
        assert_eq!(insert.dsp.meters()["order"], 8);
    }

    #[test]
    fn m462p_is_an_insert_that_boosts_its_band() {
        let mut insert = InsertSlot::new("M462P").expect("M462P is listed");
        insert.dsp.set(json!({"sel": 3, "hz": 1000.0, "gain_db": 12.0, "q": 1.0}).as_object().unwrap()).unwrap();
        let mut signal: Vec<f32> = (0..48000).map(|sample_index| 0.1 * (std::f32::consts::TAU * 1000.0 * sample_index as f32 / 48000.0).sin()).collect();
        insert.dsp.process(48000, &mut [&mut signal]);
        let peak = signal[24000..].iter().fold(0f32, |running, sample| running.max(sample.abs()));
        assert!((20.0 * (peak / 0.1).log10() - 12.0).abs() < 0.1, "{peak}");
        assert_eq!(insert.dsp.settings()["bands"].as_array().unwrap().len(), 32);
    }

    /// Why: the M402G is listed and a fader moves its centre by its reading (its solve runs through the insert).
    #[test]
    fn m402g_is_an_insert_whose_centre_reads_its_fader() {
        let mut insert = crate::InsertSlot::new("M402G").expect("M402G listed");
        insert.dsp.set(serde_json::json!({"g18": 6.0}).as_object().unwrap()).unwrap();
        let sample_count = 48000;
        let mut signal: Vec<f32> = (0..sample_count).map(|sample_index| (std::f64::consts::TAU * 1000.0 * sample_index as f64 / 48000.0).sin() as f32 * 0.1).collect();
        insert.dsp.process(48000, &mut [&mut signal[..]]);
        let rms = (signal[sample_count / 2..].iter().map(|sample| (*sample as f64).powi(2)).sum::<f64>() / (sample_count / 2) as f64).sqrt();
        let level_decibels = 20.0 * (rms / (0.1 / 2f64.sqrt())).log10();
        assert!((level_decibels - 6.0).abs() < 0.1, "{level_decibels}");
    }

    /// Why: the M404F is listed, delays by its block and reports it.
    #[test]
    fn m404f_is_an_insert_that_reports_its_latency() {
        let mut insert = crate::InsertSlot::new("M404F").expect("M404F listed");
        insert.dsp.set(serde_json::json!({"coefs": "1"}).as_object().unwrap()).unwrap();
        let mut signal = vec![0f32; 1024];
        signal[0] = 1.0;
        insert.dsp.process(48000, &mut [&mut signal[..]]);
        assert_eq!(insert.dsp.meters()["latency"], serde_json::json!(256));
        assert!((signal[256] - 1.0).abs() < 1e-6 && signal[..256].iter().all(|sample| *sample == 0.0));
    }

    /// Why: the M418 is listed, splits into its ways (through Preamp too), and the ways sum flat.
    #[test]
    fn m418_is_an_insert_that_splits_into_ways() {
        let mut insert = crate::InsertSlot::new("M418").expect("M418 listed");
        insert.dsp.set(serde_json::json!({"ways": 3, "f1": 300.0, "f2": 3000.0}).as_object().unwrap()).unwrap();
        assert_eq!(insert.dsp.ways(), 3);
        let signal: Vec<f32> = (0..4800).map(|sample_index| (std::f64::consts::TAU * 1000.0 * sample_index as f64 / 48000.0).sin() as f32).collect();
        let mut outputs = Vec::new();
        insert.dsp.split(48000, &[&signal[..]], &mut outputs);
        assert_eq!(outputs.len(), 3);
        let sum: Vec<f32> = (0..signal.len()).map(|sample_index| outputs.iter().map(|way| way[0][sample_index]).sum()).collect();
        let rms = |samples: &[f32]| (samples.iter().map(|sample| (*sample as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt();
        assert!((20.0 * (rms(&sum[2400..]) / rms(&signal[2400..])).log10()).abs() < 0.05);
    }
}
