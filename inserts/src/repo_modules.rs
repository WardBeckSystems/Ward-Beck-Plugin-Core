// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The inserts whose DSP lives in their own module repo `<Function>.WBSps.ca/rust` (user, 2026-12-13: "each deserves
//! its own repo"): the crate has the JSON settings itself (`process`, `settings`, `set`, `meters`), so the insert here
//! only hands them on.
//!
//! - M425 Trim Module (Trim.WBSps.ca, wbs-m425)
//! - M807 Fade Generator (Fade-Generator.WBSps.ca, wbs-m807)
//! - M423 Long Delay (Long-Delay.WBSps.ca, wbs-m423)
//! - M464V Variable Filter (Variable-Filter.WBSps.ca, wbs-variable-filter)
//! - M401F Feedback Suppressor (Feedback-Suppressor.WBSps.ca, wbs-feedback-suppressor)
//! - M417 Ambient Compensator (Ambient-Compensator.WBSps.ca, wbs-ambient-compensator), keyed: its KEY the sensing
//!   microphone
//! - M466P Peak Limiter Module (Peak-Limiter.WBSps.ca, wbs-peak-limiter): look-ahead, on the true peak
//! - M406L Leveler (Leveler.WBSps.ca, wbs-leveler): slow AGC to a loudness target
//! - M462P Parametric Equalizer (Parametric-EQ.WBSps.ca, wbs-parametric-eq)
//! - M402G Graphic Equalizer (Graphic-EQ.WBSps.ca, wbs-graphic-eq)
//! - M404F FIR Filter (FIR-Filter.WBSps.ca, wbs-fir-filter)
//! - M418 Crossover (Crossover.WBSps.ca, wbs-crossover)
//! - M426 Pitch Shifter (Pitch-Shifter.WBSps.ca, wbs-pitch-shifter): phase vocoder or two read heads
//! - M467E Expander (Expander.WBSps.ca, wbs-expander): downward expander, RATIO 1:1.5 … 1:4
//! - M466R RMS Limiter (RMS-Limiter.WBSps.ca, wbs-rms-limiter): slow RMS (thermal) limiter for loudspeakers
//! - M465E Multi-tap Echo (Multi-Tap-Echo.WBSps.ca, wbs-multi-tap-echo): four taps, damped feedback, tempo
//! - M427 Flanger (Flanger.WBSps.ca, wbs-flanger): swept fractional delay
//! - M428 Frequency Shifter (Frequency-Shifter.WBSps.ca, wbs-frequency-shifter): single sideband
//! - CM-14 Real-time Analyser (RTA.WBSps.ca, wbs-rta): third-octave / octave bands; the audio passes
//! - CM-15 Transfer Function Analyser (Transfer-Function.WBSps.ca, wbs-transfer-function), keyed: its KEY the REFERENCE
//!
//! Why one file: every one of them is the same four lines; a new one is one `repo_insert!` line.

use super::Dsp;
use serde_json::{Map, Value};

/// Makes insert `$name` over the repo crate's type `$ty`. Why: the crates share the shape of the Dsp trait, without
/// depending on this crate (no cycle: Plugin-Core takes them by git URL).
macro_rules! repo_insert {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl Dsp for $name {
            fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
                self.0.process(sample_rate, chans)
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
                self.0.set(c)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}

repo_insert!(M425, wbs_m425::Trim);
repo_insert!(M807, wbs_m807::Fade);
repo_insert!(M423, wbs_m423::LongDelay);
repo_insert!(M464V, wbs_variable_filter::M464V);
repo_insert!(M401F, wbs_feedback_suppressor::M401F);
repo_insert!(M466P, wbs_peak_limiter::M466P);
repo_insert!(M406L, wbs_leveler::M406L);

/// Makes keyed insert `$name` over the repo crate's type `$ty` (it also has `process_keyed` and `keyed`). Why: a module
/// with a KEY input (the M417's sensing microphone) is handed its KEY too.
macro_rules! repo_insert_keyed {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl Dsp for $name {
            fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
                self.0.process(sample_rate, chans)
            }
            fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
                self.0.process_keyed(sample_rate, chans, key)
            }
            fn keyed(&self) -> bool {
                self.0.keyed()
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
                self.0.set(c)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}

repo_insert_keyed!(M417, wbs_ambient_compensator::M417);

/// Makes split insert `$name` over the repo crate's type `$ty` (it also has `ways` and `split`). Why: a module that
/// splits its input into ways (the M418 Crossover, XTM.WBSps.ca#127) is asked for its ways by the Tap's racks.
macro_rules! repo_insert_split {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl Dsp for $name {
            fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
                self.0.process(sample_rate, chans)
            }
            fn ways(&self) -> usize {
                self.0.ways
            }
            fn split(&mut self, sample_rate: u32, input: &[&[f32]], outs: &mut Vec<Vec<Vec<f32>>>) {
                self.0.split(sample_rate, input, outs)
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
                self.0.set(c)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}
repo_insert!(M462P, wbs_parametric_eq::M462P);
repo_insert!(M402G, wbs_graphic_eq::M402G);
repo_insert!(M404F, wbs_fir_filter::M404F);
repo_insert_split!(M418, wbs_crossover::M418);
repo_insert!(M426, wbs_pitch_shifter::M426);
repo_insert!(M467E, wbs_expander::M467E);
repo_insert!(M466R, wbs_rms_limiter::M466R);
repo_insert!(M465E, wbs_multi_tap_echo::M465E);
repo_insert!(M427, wbs_flanger::M427);
repo_insert!(M428, wbs_frequency_shifter::M428);
repo_insert!(CM14, wbs_rta::CM14);
repo_insert_keyed!(CM15, wbs_transfer_function::CM15);

#[cfg(test)]
mod tests {
    use crate::Insert;
    use serde_json::json;

    #[test]
    fn m425_is_an_insert_with_its_settings() {
        let mut i = Insert::new("M425").expect("M425 is listed");
        i.dsp.set(json!({"sel": 2, "invert": true}).as_object().unwrap()).unwrap();
        let s = i.dsp.settings();
        assert_eq!((s["sel"].clone(), s["invert"].clone(), s["pre_gain_db"].clone()), (json!(2), json!(true), json!(0.0)));
        let mut a = vec![0.5f32; 64];
        let mut b = vec![0.5f32; 64];
        i.dsp.process(48000, &mut [&mut a, &mut b]);
        assert_eq!((a[10], b[10]), (0.5, -0.5));
    }

    #[test]
    fn m807_go_is_a_setting_and_fades() {
        let mut i = Insert::new("M807").expect("M807 is listed");
        i.dsp.set(json!({"time_s": 0.1, "go": true}).as_object().unwrap()).unwrap();
        assert_eq!(i.dsp.settings()["go"], json!(true));
        let mut a = vec![1.0f32; 4800];
        i.dsp.process(48000, &mut [&mut a]);
        assert_eq!(a[4799], 0.0);
        assert_eq!(i.dsp.settings()["go"], json!(false));
    }

    #[test]
    fn m464v_is_an_insert_that_cuts() {
        let mut i = Insert::new("M464V").expect("M464V is listed");
        i.dsp.set(json!({"type": "hp", "family": "bw", "slope": 48, "hz": 1000.0}).as_object().unwrap()).unwrap();
        // 250 Hz two octaves under a 48 dB/oct corner: about −96 dB
        let mut a: Vec<f32> = (0..48000).map(|n| (std::f32::consts::TAU * 250.0 * n as f32 / 48000.0).sin()).collect();
        i.dsp.process(48000, &mut [&mut a]);
        assert!(a[24000..].iter().all(|x| x.abs() < 1e-3));
        assert_eq!(i.dsp.meters()["order"], 8);
    }

    #[test]
    fn m462p_is_an_insert_that_boosts_its_band() {
        let mut i = Insert::new("M462P").expect("M462P is listed");
        i.dsp.set(json!({"sel": 3, "hz": 1000.0, "gain_db": 12.0, "q": 1.0}).as_object().unwrap()).unwrap();
        let mut a: Vec<f32> = (0..48000).map(|n| 0.1 * (std::f32::consts::TAU * 1000.0 * n as f32 / 48000.0).sin()).collect();
        i.dsp.process(48000, &mut [&mut a]);
        let peak = a[24000..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((20.0 * (peak / 0.1).log10() - 12.0).abs() < 0.1, "{peak}");
        assert_eq!(i.dsp.settings()["bands"].as_array().unwrap().len(), 32);
    }

    /// Why: the M402G is listed and a fader moves its centre by its reading (its solve runs through the insert).
    #[test]
    fn m402g_is_an_insert_whose_centre_reads_its_fader() {
        let mut ins = crate::Insert::new("M402G").expect("M402G listed");
        ins.dsp.set(serde_json::json!({"g18": 6.0}).as_object().unwrap()).unwrap();
        let n = 48000;
        let mut x: Vec<f32> = (0..n).map(|i| (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.1).collect();
        ins.dsp.process(48000, &mut [&mut x[..]]);
        let rms = (x[n / 2..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (n / 2) as f64).sqrt();
        let db = 20.0 * (rms / (0.1 / 2f64.sqrt())).log10();
        assert!((db - 6.0).abs() < 0.1, "{db}");
    }

    /// Why: the M404F is listed, delays by its block and reports it.
    #[test]
    fn m404f_is_an_insert_that_reports_its_latency() {
        let mut ins = crate::Insert::new("M404F").expect("M404F listed");
        ins.dsp.set(serde_json::json!({"coefs": "1"}).as_object().unwrap()).unwrap();
        let mut x = vec![0f32; 1024];
        x[0] = 1.0;
        ins.dsp.process(48000, &mut [&mut x[..]]);
        assert_eq!(ins.dsp.meters()["latency"], serde_json::json!(256));
        assert!((x[256] - 1.0).abs() < 1e-6 && x[..256].iter().all(|v| *v == 0.0));
    }

    /// Why: the M418 is listed, splits into its ways (through Pre too), and the ways sum flat.
    #[test]
    fn m418_is_an_insert_that_splits_into_ways() {
        let mut ins = crate::Insert::new("M418").expect("M418 listed");
        ins.dsp.set(serde_json::json!({"ways": 3, "f1": 300.0, "f2": 3000.0}).as_object().unwrap()).unwrap();
        assert_eq!(ins.dsp.ways(), 3);
        let x: Vec<f32> = (0..4800).map(|i| (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() as f32).collect();
        let mut outs = Vec::new();
        ins.dsp.split(48000, &[&x[..]], &mut outs);
        assert_eq!(outs.len(), 3);
        let sum: Vec<f32> = (0..x.len()).map(|i| outs.iter().map(|o| o[0][i]).sum()).collect();
        let rms = |s: &[f32]| (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
        assert!((20.0 * (rms(&sum[2400..]) / rms(&x[2400..])).log10()).abs() < 0.05);
    }
}
