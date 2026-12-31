// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M459S SONIC (its id: SONIC), the distortion module (DIST.WBSps.ca; user, 2026-12-09: "another effect called Sonic. This is a distortion
//! plugin that has one knob called Magic that just takes the signal and distorts it and mixes in the distortion").
//!
//!   MAGIC  0 … 1: how hard the signal is driven into the clipper and how much of it is mixed in. The clean signal
//!          always passes; the distortion is added beside it:
//!            d   = tanh(g·x + b) − tanh(b)        g = 1 + 39·MAGIC (up to +32 decibels), b = 0.2·MAGIC (a little bias:
//!                                                  even harmonics as well as odd)
//!            d  → a DC block (the bias) and a 7 kilohertz low pass (no fizz)
//!            out = (x + MAGIC·d) / (1 + MAGIC)    (the level held: full scale in, full scale out)
//!          At 0 the audio is untouched.
//!
//! IN out: straight through. Meters: `heat` (decibels relative to full scale of the distortion mixed in), `on` (the HEAT lamp: IN and `heat` over HEAT_LIT, the plugin's
//! panel lights it by the same rule, `Sonic::heat_lit`).

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

/// decibels relative to full scale of the distortion mixed in over which the HEAT lamp lights
pub const HEAT_LIT: f32 = -60.0;
/// The M459S SONIC Distortion: one knob, MAGIC, drives the signal into a clipper and mixes the distortion in.
pub struct Sonic {
    insert: bool,
    magic: f32,
    rate: u32,
    /// per channel: the DC block's last in and out, the low pass's state
    direct_current_input: Vec<f32>,
    direct_current_output: Vec<f32>,
    low_pass: Vec<f32>,
    heat: f32,
}

impl Sonic {
    /// Makes a SONIC, IN lit, MAGIC at 0 (the audio passes unchanged).
    pub fn new() -> Sonic {
        Sonic { insert: true, magic: 0.0, rate: 0, direct_current_input: Vec::new(), direct_current_output: Vec::new(), low_pass: Vec::new(), heat: -120.0 }
    }
    /// MAGIC, 0 … 1 (clamped)
    pub fn set_magic(&mut self, magic: f32) { self.magic = magic.clamp(0.0, 1.0); }
    /// Switches IN (false: straight through).
    pub fn set_insert(&mut self, on: bool) { self.insert = on; }
    /// the distortion mixed in, decibels relative to full scale (−120: none)
    pub fn heat(&self) -> f32 { self.heat }
    /// the HEAT lamp: IN, and the distortion mixed in above HEAT_LIT decibels relative to full scale (the plugin panel and the XTM (Ward-Beck XTM console) face alike)
    pub fn heat_lit(insert: bool, heat: f32) -> bool { insert && heat > HEAT_LIT }
}

impl InsertProcessor for Sonic {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 || channels.is_empty() { return; }
        let channel_count = channels.len();
        if sample_rate != self.rate || self.low_pass.len() != channel_count {
            self.rate = sample_rate;
            self.direct_current_input = vec![0.0; channel_count];
            self.direct_current_output = vec![0.0; channel_count];
            self.low_pass = vec![0.0; channel_count];
        }
        let magic = self.magic;
        if !self.insert || magic <= 0.0 { self.heat = -120.0; return; }
        let drive_gain = 1.0 + 39.0 * magic;
        let bias = 0.2 * magic;
        let bias_offset = bias.tanh();
        let low_pass_pole = (-2.0 * std::f32::consts::PI * 7000.0 / sample_rate as f32).exp();
        let direct_current_pole = 1.0 - 2.0 * std::f32::consts::PI * 10.0 / sample_rate as f32;
        let (mut sum, mut count) = (0.0f64, 0usize);
        for (channel_index, channel) in channels.iter_mut().enumerate() {
            for sample in channel.iter_mut() {
                let distortion = (drive_gain * *sample + bias).tanh() - bias_offset;
                // DC block, then the low pass
                let blocked = distortion - self.direct_current_input[channel_index] + direct_current_pole * self.direct_current_output[channel_index];
                self.direct_current_input[channel_index] = distortion;
                self.direct_current_output[channel_index] = blocked;
                self.low_pass[channel_index] = blocked + low_pass_pole * (self.low_pass[channel_index] - blocked);
                let add = magic * self.low_pass[channel_index];
                sum += (add * add) as f64;
                count += 1;
                *sample = (*sample + add) / (1.0 + magic);
            }
        }
        let rms = (sum / count.max(1) as f64).sqrt() as f32;
        self.heat = if rms > 1e-6 { 20.0 * rms.log10() } else { -120.0 };
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "magic": self.magic})
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            match key.as_str() {
                "insert" => self.insert = flag_setting(key, value)?,
                "magic" => self.magic = number_setting(key, value, 0.0, 1.0)?,
                _ => return Err(format!("M459S has no control '{key}'")),
            }
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        json!({"on": Sonic::heat_lit(self.insert, self.heat), "heat": self.heat})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(magic: f32, amplitude: f32) -> Vec<f32> {
        let mut module = Sonic::new();
        module.set(json!({"magic": magic}).as_object().unwrap()).unwrap();
        let mut signal: Vec<f32> = (0..48000).map(|sample_index| amplitude * (sample_index as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48000.0).sin()).collect();
        for block in signal.chunks_mut(256) { module.process(48000, &mut [block]); }
        signal
    }

    #[test]
    fn untouched_at_zero() {
        let signal = run(0.0, 0.5);
        assert!((signal[1000] - 0.5 * (1000.0 * 2.0 * std::f32::consts::PI * 440.0 / 48000.0f32).sin()).abs() < 1e-6);
    }

    #[test]
    fn distorts_and_holds_the_level() {
        let signal = run(1.0, 1.0);
        let peak = signal[4800..].iter().fold(0f32, |running, sample| running.max(sample.abs()));
        assert!(peak <= 1.05, "peak {peak}");
        // the distortion is there: the wave is no longer a sine (its crest factor falls)
        let rms = (signal[4800..].iter().map(|sample| sample * sample).sum::<f32>() / (signal.len() - 4800) as f32).sqrt();
        assert!(peak / rms < 1.35, "crest {}", peak / rms);
    }
}
