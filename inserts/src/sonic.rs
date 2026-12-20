// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M459S SONIC (its id: SONIC), the distortion module (DIST.WBSps.ca; user, 2026-12-09: "another effect called Sonic. This is a distortion
//! plugin that has one knob called Magic that just takes the signal and distorts it and mixes in the distortion").
//!
//!   MAGIC  0 … 1: how hard the signal is driven into the clipper and how much of it is mixed in. The clean signal
//!          always passes; the distortion is added beside it:
//!            d   = tanh(g·x + b) − tanh(b)        g = 1 + 39·MAGIC (up to +32 dB), b = 0.2·MAGIC (a little bias:
//!                                                  even harmonics as well as odd)
//!            d  → a DC block (the bias) and a 7 kHz low pass (no fizz)
//!            out = (x + MAGIC·d) / (1 + MAGIC)    (the level held: full scale in, full scale out)
//!          At 0 the audio is untouched.
//!
//! IN out: straight through. Meters: `heat` (dBFS of the distortion mixed in), `on` (the HEAT lamp: IN and `heat` over HEAT_LIT, the plugin's
//! panel lights it by the same rule, `Sonic::heat_lit`).

use super::{flag_setting, number_setting, Dsp};
use serde_json::{json, Map, Value};

/// dBFS of the distortion mixed in over which the HEAT lamp lights
pub const HEAT_LIT: f32 = -60.0;
/// The M459S SONIC Distortion: one knob, MAGIC, drives the signal into a clipper and mixes the distortion in.
pub struct Sonic {
    insert: bool,
    magic: f32,
    rate: u32,
    /// per channel: the DC block's last in and out, the low pass's state
    dc_x: Vec<f32>,
    dc_y: Vec<f32>,
    lp: Vec<f32>,
    heat: f32,
}

impl Sonic {
    /// Makes a SONIC, IN lit, MAGIC at 0 (the audio passes unchanged).
    pub fn new() -> Sonic {
        Sonic { insert: true, magic: 0.0, rate: 0, dc_x: Vec::new(), dc_y: Vec::new(), lp: Vec::new(), heat: -120.0 }
    }
    /// MAGIC, 0 … 1 (clamped)
    pub fn set_magic(&mut self, m: f32) { self.magic = m.clamp(0.0, 1.0); }
    /// Switches IN (false: straight through).
    pub fn set_insert(&mut self, on: bool) { self.insert = on; }
    /// the distortion mixed in, dBFS (−120: none)
    pub fn heat(&self) -> f32 { self.heat }
    /// the HEAT lamp: IN, and the distortion mixed in above HEAT_LIT dBFS (the plugin panel and the XTM face alike)
    pub fn heat_lit(insert: bool, heat: f32) -> bool { insert && heat > HEAT_LIT }
}

impl Dsp for Sonic {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 || chans.is_empty() { return; }
        let n = chans.len();
        if sample_rate != self.rate || self.lp.len() != n {
            self.rate = sample_rate;
            self.dc_x = vec![0.0; n];
            self.dc_y = vec![0.0; n];
            self.lp = vec![0.0; n];
        }
        let m = self.magic;
        if !self.insert || m <= 0.0 { self.heat = -120.0; return; }
        let g = 1.0 + 39.0 * m;
        let b = 0.2 * m;
        let tb = b.tanh();
        let a_lp = (-2.0 * std::f32::consts::PI * 7000.0 / sample_rate as f32).exp();
        let r_dc = 1.0 - 2.0 * std::f32::consts::PI * 10.0 / sample_rate as f32;
        let (mut sum, mut count) = (0.0f64, 0usize);
        for (c, ch) in chans.iter_mut().enumerate() {
            for x in ch.iter_mut() {
                let d = (g * *x + b).tanh() - tb;
                // DC block, then the low pass
                let y = d - self.dc_x[c] + r_dc * self.dc_y[c];
                self.dc_x[c] = d;
                self.dc_y[c] = y;
                self.lp[c] = y + a_lp * (self.lp[c] - y);
                let add = m * self.lp[c];
                sum += (add * add) as f64;
                count += 1;
                *x = (*x + add) / (1.0 + m);
            }
        }
        let rms = (sum / count.max(1) as f64).sqrt() as f32;
        self.heat = if rms > 1e-6 { 20.0 * rms.log10() } else { -120.0 };
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "magic": self.magic})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        for (k, v) in c {
            match k.as_str() {
                "insert" => self.insert = flag_setting(k, v)?,
                "magic" => self.magic = number_setting(k, v, 0.0, 1.0)?,
                _ => return Err(format!("M459S has no control '{k}'")),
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

    fn run(magic: f32, amp: f32) -> Vec<f32> {
        let mut m = Sonic::new();
        m.set(json!({"magic": magic}).as_object().unwrap()).unwrap();
        let mut a: Vec<f32> = (0..48000).map(|i| amp * (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48000.0).sin()).collect();
        for x in a.chunks_mut(256) { m.process(48000, &mut [x]); }
        a
    }

    #[test]
    fn untouched_at_zero() {
        let a = run(0.0, 0.5);
        assert!((a[1000] - 0.5 * (1000.0 * 2.0 * std::f32::consts::PI * 440.0 / 48000.0f32).sin()).abs() < 1e-6);
    }

    #[test]
    fn distorts_and_holds_the_level() {
        let a = run(1.0, 1.0);
        let peak = a[4800..].iter().fold(0f32, |p, v| p.max(v.abs()));
        assert!(peak <= 1.05, "peak {peak}");
        // the distortion is there: the wave is no longer a sine (its crest factor falls)
        let rms = (a[4800..].iter().map(|v| v * v).sum::<f32>() / (a.len() - 4800) as f32).sqrt();
        assert!(peak / rms < 1.35, "crest {}", peak / rms);
    }
}
