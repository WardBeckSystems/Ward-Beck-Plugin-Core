// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M400F (its id: RMA-404), the defective module (user, 2026-12-09: "I would like a RMA-404 this is a defective module. This module
//! generates noises, buzzes, hums. it also generates flutter and cross talk each needs a switch"): the faults a
//! signal path picks up, each on its own switch, to train ears and test what is downstream.
//!
//!   NOISE      hiss: pink noise (Paul Kellet's filter over white), −50 decibels relative to full scale, each channel its own
//!   BUZZ       a ground-loop buzz: a 50 / 60 hertz-rate pulse train (a rectifier's spikes), band-limited, −46 decibels relative to full scale
//!   HUM        mains hum: the fundamental and its 2nd and 3rd harmonics (1, ½, ¼), −40 decibels relative to full scale
//!   FLUTTER    a tape transport's speed: the signal read from a delay swept by 0.6 hertz wow and 7 hertz flutter
//!              (±0.2 % and ±0.08 % of speed, about 0.25 % weighted peak)
//!   CROSSTALK  every channel −30 decibels of its neighbours, high-passed (crosstalk rises with frequency, 6 decibels / octave
//!              above 1 kilohertz)
//!   60         the mains 60 hertz (out: 50 hertz) for BUZZ and HUM
//!
//! IN out: straight through. Meters: `fault` (any defect switched in), one per switch.

use super::{flag_setting, InsertProcessor};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Default)]
struct Pink { state: [f32; 7] }
impl Pink {
    fn run(&mut self, white_sample: f32) -> f32 {
        let state = &mut self.state;
        state[0] = 0.99886 * state[0] + white_sample * 0.0555179;
        state[1] = 0.99332 * state[1] + white_sample * 0.0750759;
        state[2] = 0.96900 * state[2] + white_sample * 0.1538520;
        state[3] = 0.86650 * state[3] + white_sample * 0.3104856;
        state[4] = 0.55000 * state[4] + white_sample * 0.5329522;
        state[5] = -0.7616 * state[5] - white_sample * 0.0168980;
        let pink_sample = state[0] + state[1] + state[2] + state[3] + state[4] + state[5] + state[6] + white_sample * 0.5362;
        state[6] = white_sample * 0.115926;
        pink_sample * 0.11
    }
}

const DELAY_LENGTH: usize = 4096;

/// The M400F Defective Module: noise, buzz, hum, flutter and crosstalk, each on its own switch.
pub struct Rma404 {
    insert: bool,
    noise: bool,
    buzz: bool,
    hum: bool,
    flutter: bool,
    crosstalk: bool,
    mains_60_hertz: bool,
    rate: u32,
    seed: u32,
    pink: Vec<Pink>,
    /// the mains' phase (cycles)
    phase: f64,
    wow: f64,
    flutter_phase: f64,
    buzz_low_pass: f32,
    delay_lines: Vec<Vec<f32>>,
    write_position: usize,
    crosstalk_high_pass: Vec<f32>,
    crosstalk_previous: Vec<f32>,
    scratch: Vec<f32>,
}

impl Rma404 {
    /// Makes a defective module, IN lit, every fault switched off (the audio passes unchanged), the mains at 60 hertz.
    pub fn new() -> Rma404 {
        Rma404 { insert: true, noise: false, buzz: false, hum: false, flutter: false, crosstalk: false, mains_60_hertz: true, rate: 0, seed: 0x1234_5678,
                 pink: Vec::new(), phase: 0.0, wow: 0.0, flutter_phase: 0.0, buzz_low_pass: 0.0, delay_lines: Vec::new(), write_position: 0, crosstalk_high_pass: Vec::new(), crosstalk_previous: Vec::new(), scratch: Vec::new() }
    }
    #[inline]
    fn white(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// −50, −46, −40, −30 decibels relative to full scale as amplitudes
const NOISE_AMPLITUDE: f32 = 0.003_162;
const BUZZ_AMPLITUDE: f32 = 0.005_012;
const HUM_AMPLITUDE: f32 = 0.01;
const CROSSTALK_AMPLITUDE: f32 = 0.031_62;

impl InsertProcessor for Rma404 {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 || channels.is_empty() { return; }
        let channel_count = channels.len();
        if sample_rate != self.rate || self.pink.len() != channel_count {
            self.rate = sample_rate;
            self.pink = vec![Pink::default(); channel_count];
            self.delay_lines = vec![vec![0.0; DELAY_LENGTH]; channel_count];
            self.write_position = 0;
            self.crosstalk_high_pass = vec![0.0; channel_count];
            self.crosstalk_previous = vec![0.0; channel_count];
        }
        if !self.insert { return; }
        let rate = sample_rate as f64;
        let mains = if self.mains_60_hertz { 60.0 } else { 50.0 };
        let frames = channels[0].len();
        // the hp coefficient for crosstalk (1 kilohertz)
        let high_pass_pole = (-2.0 * std::f32::consts::PI * 1000.0 / sample_rate as f32).exp();
        let buzz_pole = (-2.0 * std::f32::consts::PI * 3000.0 / sample_rate as f32).exp();
        for frame_index in 0..frames {
            // the common faults this frame
            self.phase = (self.phase + mains / rate).fract();
            let phase_radians = self.phase * std::f64::consts::TAU;
            let hum = if self.hum { HUM_AMPLITUDE * (phase_radians.sin() + 0.5 * (2.0 * phase_radians).sin() + 0.25 * (3.0 * phase_radians).sin()) as f32 / 1.75 } else { 0.0 };
            let buzz = if self.buzz {
                // a spike at twice the mains (full-wave rectifier), softened
                let double_phase = (self.phase * 2.0).fract();
                let spike = if double_phase < 0.04 { 1.0 - double_phase as f32 / 0.04 } else { 0.0 };
                self.buzz_low_pass = spike + buzz_pole * (self.buzz_low_pass - spike);
                (self.buzz_low_pass - 0.02) * BUZZ_AMPLITUDE * 6.0
            } else { 0.0 };
            // flutter: the read point swept about 10 milliseconds back
            let flutter_offset = if self.flutter {
                self.wow = (self.wow + 0.6 / rate).fract();
                self.flutter_phase = (self.flutter_phase + 7.0 / rate).fract();
                let deviation = 0.002 / (std::f64::consts::TAU * 0.6) * (self.wow * std::f64::consts::TAU).sin()
                    + 0.0008 / (std::f64::consts::TAU * 7.0) * (self.flutter_phase * std::f64::consts::TAU).sin();
                (0.010 + deviation) * rate
            } else { 0.0 };
            // crosstalk: what the neighbours were this frame (before the faults), high-passed
            if self.crosstalk {
                self.scratch.clear();
                for channel in 0..channel_count { self.scratch.push(channels[channel][frame_index]); }
            }
            for channel in 0..channel_count {
                let mut sample = channels[channel][frame_index];
                if self.crosstalk && channel_count > 1 {
                    let other = (self.scratch[(channel + 1) % channel_count] + self.scratch[(channel + channel_count - 1) % channel_count]) * 0.5;
                    let high_passed = high_pass_pole * (self.crosstalk_high_pass[channel] + other - self.crosstalk_previous[channel]);
                    self.crosstalk_previous[channel] = other;
                    self.crosstalk_high_pass[channel] = high_passed;
                    sample += high_passed * CROSSTALK_AMPLITUDE;
                }
                if self.flutter {
                    let line = &mut self.delay_lines[channel];
                    line[self.write_position] = sample;
                    let read_position = (self.write_position as f64 + DELAY_LENGTH as f64 - flutter_offset) % DELAY_LENGTH as f64;
                    let (whole, fraction) = (read_position.floor() as usize, (read_position - read_position.floor()) as f32);
                    sample = line[whole % DELAY_LENGTH] * (1.0 - fraction) + line[(whole + 1) % DELAY_LENGTH] * fraction;
                }
                if self.noise {
                    let white_sample = self.white();
                    sample += self.pink[channel].run(white_sample) * NOISE_AMPLITUDE * 8.0;
                }
                channels[channel][frame_index] = sample + hum + buzz;
            }
            self.write_position = (self.write_position + 1) % DELAY_LENGTH;
        }
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "noise": self.noise, "buzz": self.buzz, "hum": self.hum, "flutter": self.flutter, "crosstalk": self.crosstalk, "hz60": self.mains_60_hertz})
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            let flag = flag_setting(key, value)?;
            match key.as_str() {
                "insert" => self.insert = flag,
                "noise" => self.noise = flag,
                "buzz" => self.buzz = flag,
                "hum" => self.hum = flag,
                "flutter" => self.flutter = flag,
                "crosstalk" => self.crosstalk = flag,
                "hz60" => self.mains_60_hertz = flag,
                _ => return Err(format!("M400F has no control '{key}'")),
            }
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        let on = self.insert;
        json!({"fault": on && (self.noise || self.buzz || self.hum || self.flutter || self.crosstalk)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 { (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt() }
    fn run(set: &str, input: f32) -> Vec<Vec<f32>> {
        let mut module = Rma404::new();
        module.set(serde_json::from_str::<Value>(set).unwrap().as_object().unwrap()).unwrap();
        let mut left = vec![input; 48000];
        let mut right = vec![0f32; 48000];
        for (left_block, right_block) in left.chunks_mut(256).zip(right.chunks_mut(256)) { module.process(48000, &mut [left_block, right_block]); }
        vec![left, right]
    }

    #[test]
    fn clean_until_a_switch() {
        let output = run("{}", 0.0);
        assert_eq!(rms(&output[0]), 0.0, "every switch out: silence stays silence");
    }

    #[test]
    fn each_fault_at_its_level() {
        let level_of = |settings: &str| 20.0 * rms(&run(settings, 0.0)[1][4800..]).log10();
        let hum_decibels = level_of(r#"{"hum": true}"#);
        assert!((-50.0..-40.0).contains(&hum_decibels), "hum {hum_decibels}");
        let noise_decibels = level_of(r#"{"noise": true}"#);
        assert!((-62.0..-44.0).contains(&noise_decibels), "noise {noise_decibels}");
        let buzz_decibels = level_of(r#"{"buzz": true}"#);
        assert!((-70.0..-40.0).contains(&buzz_decibels), "buzz {buzz_decibels}");
    }

    #[test]
    fn crosstalk_leaks_highs_into_the_neighbour() {
        let mut module = Rma404::new();
        module.set(json!({"crosstalk": true}).as_object().unwrap()).unwrap();
        let mut left: Vec<f32> = (0..48000).map(|sample_index| (sample_index as f32 * 2.0 * std::f32::consts::PI * 8000.0 / 48000.0).sin() * 0.5).collect();
        let mut right = vec![0f32; 48000];
        module.process(48000, &mut [&mut left, &mut right]);
        let leak = 20.0 * (rms(&right[4800..]) / rms(&left[4800..])).log10();
        assert!((-36.0..-26.0).contains(&leak), "8 kHz leaks about −30 dB: {leak}");
    }

    #[test]
    fn flutter_moves_the_pitch() {
        let mut module = Rma404::new();
        module.set(json!({"flutter": true}).as_object().unwrap()).unwrap();
        let mut signal: Vec<f32> = (0..96000).map(|sample_index| (sample_index as f32 * 2.0 * std::f32::consts::PI * 1000.0 / 48000.0).sin()).collect();
        let original = signal.clone();
        module.process(48000, &mut [&mut signal]);
        let difference = rms(&signal[48000..].iter().zip(&original[48000 - 480..]).map(|(processed, original_sample)| processed - original_sample).collect::<Vec<_>>());
        assert!(difference > 0.01, "not a plain delay: {difference}");
    }
}
