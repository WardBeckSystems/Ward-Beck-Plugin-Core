// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M400F (its id: RMA-404), the defective module (user, 2026-12-09: "I would like a RMA-404 this is a defective module. This module
//! generates noises, buzzes, hums. it also generates flutter and cross talk each needs a switch"): the faults a
//! signal path picks up, each on its own switch, to train ears and test what is downstream.
//!
//!   NOISE      hiss: pink noise (Paul Kellet's filter over white), −50 dBFS, each channel its own
//!   BUZZ       a ground-loop buzz: a 50 / 60 Hz-rate pulse train (a rectifier's spikes), band-limited, −46 dBFS
//!   HUM        mains hum: the fundamental and its 2nd and 3rd harmonics (1, ½, ¼), −40 dBFS
//!   FLUTTER    a tape transport's speed: the signal read from a delay swept by 0.6 Hz wow and 7 Hz flutter
//!              (±0.2 % and ±0.08 % of speed, about 0.25 % weighted peak)
//!   CROSSTALK  every channel −30 dB of its neighbours, high-passed (crosstalk rises with frequency, 6 dB / octave
//!              above 1 kHz)
//!   60         the mains 60 Hz (out: 50 Hz) for BUZZ and HUM
//!
//! IN out: straight through. Meters: `fault` (any defect switched in), one per switch.

use super::{flag_setting, Dsp};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Default)]
struct Pink { b: [f32; 7] }
impl Pink {
    fn run(&mut self, w: f32) -> f32 {
        let b = &mut self.b;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let p = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        p * 0.11
    }
}

const DLY: usize = 4096;

/// The M400F Defective Module: noise, buzz, hum, flutter and crosstalk, each on its own switch.
pub struct Rma404 {
    insert: bool,
    noise: bool,
    buzz: bool,
    hum: bool,
    flutter: bool,
    crosstalk: bool,
    hz60: bool,
    rate: u32,
    seed: u32,
    pink: Vec<Pink>,
    /// the mains' phase (cycles)
    ph: f64,
    wow: f64,
    flt: f64,
    buzz_lp: f32,
    dly: Vec<Vec<f32>>,
    w: usize,
    xt_hp: Vec<f32>,
    xt_prev: Vec<f32>,
    scratch: Vec<f32>,
}

impl Rma404 {
    /// Makes a defective module, IN lit, every fault switched off (the audio passes unchanged), the mains at 60 Hz.
    pub fn new() -> Rma404 {
        Rma404 { insert: true, noise: false, buzz: false, hum: false, flutter: false, crosstalk: false, hz60: true, rate: 0, seed: 0x1234_5678,
                 pink: Vec::new(), ph: 0.0, wow: 0.0, flt: 0.0, buzz_lp: 0.0, dly: Vec::new(), w: 0, xt_hp: Vec::new(), xt_prev: Vec::new(), scratch: Vec::new() }
    }
    #[inline]
    fn white(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// −50, −46, −40, −30 dBFS as amplitudes
const NOISE_A: f32 = 0.003_162;
const BUZZ_A: f32 = 0.005_012;
const HUM_A: f32 = 0.01;
const XT_A: f32 = 0.031_62;

impl Dsp for Rma404 {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 || chans.is_empty() { return; }
        let n = chans.len();
        if sample_rate != self.rate || self.pink.len() != n {
            self.rate = sample_rate;
            self.pink = vec![Pink::default(); n];
            self.dly = vec![vec![0.0; DLY]; n];
            self.w = 0;
            self.xt_hp = vec![0.0; n];
            self.xt_prev = vec![0.0; n];
        }
        if !self.insert { return; }
        let fs = sample_rate as f64;
        let mains = if self.hz60 { 60.0 } else { 50.0 };
        let frames = chans[0].len();
        // the hp coefficient for crosstalk (1 kHz)
        let a_hp = (-2.0 * std::f32::consts::PI * 1000.0 / sample_rate as f32).exp();
        let a_buzz = (-2.0 * std::f32::consts::PI * 3000.0 / sample_rate as f32).exp();
        for i in 0..frames {
            // the common faults this frame
            self.ph = (self.ph + mains / fs).fract();
            let p = self.ph * std::f64::consts::TAU;
            let hum = if self.hum { HUM_A * (p.sin() + 0.5 * (2.0 * p).sin() + 0.25 * (3.0 * p).sin()) as f32 / 1.75 } else { 0.0 };
            let buzz = if self.buzz {
                // a spike at twice the mains (full-wave rectifier), softened
                let ph2 = (self.ph * 2.0).fract();
                let spike = if ph2 < 0.04 { 1.0 - ph2 as f32 / 0.04 } else { 0.0 };
                self.buzz_lp = spike + a_buzz * (self.buzz_lp - spike);
                (self.buzz_lp - 0.02) * BUZZ_A * 6.0
            } else { 0.0 };
            // flutter: the read point swept about 10 ms back
            let off = if self.flutter {
                self.wow = (self.wow + 0.6 / fs).fract();
                self.flt = (self.flt + 7.0 / fs).fract();
                let dev = 0.002 / (std::f64::consts::TAU * 0.6) * (self.wow * std::f64::consts::TAU).sin()
                    + 0.0008 / (std::f64::consts::TAU * 7.0) * (self.flt * std::f64::consts::TAU).sin();
                (0.010 + dev) * fs
            } else { 0.0 };
            // crosstalk: what the neighbours were this frame (before the faults), high-passed
            if self.crosstalk {
                self.scratch.clear();
                for c in 0..n { self.scratch.push(chans[c][i]); }
            }
            for c in 0..n {
                let mut x = chans[c][i];
                if self.crosstalk && n > 1 {
                    let other = (self.scratch[(c + 1) % n] + self.scratch[(c + n - 1) % n]) * 0.5;
                    let hp = a_hp * (self.xt_hp[c] + other - self.xt_prev[c]);
                    self.xt_prev[c] = other;
                    self.xt_hp[c] = hp;
                    x += hp * XT_A;
                }
                if self.flutter {
                    let buf = &mut self.dly[c];
                    buf[self.w] = x;
                    let r = (self.w as f64 + DLY as f64 - off) % DLY as f64;
                    let (k, f) = (r.floor() as usize, (r - r.floor()) as f32);
                    x = buf[k % DLY] * (1.0 - f) + buf[(k + 1) % DLY] * f;
                }
                if self.noise {
                    let w = self.white();
                    x += self.pink[c].run(w) * NOISE_A * 8.0;
                }
                chans[c][i] = x + hum + buzz;
            }
            self.w = (self.w + 1) % DLY;
        }
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "noise": self.noise, "buzz": self.buzz, "hum": self.hum, "flutter": self.flutter, "crosstalk": self.crosstalk, "hz60": self.hz60})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        for (k, v) in c {
            let f = flag_setting(k, v)?;
            match k.as_str() {
                "insert" => self.insert = f,
                "noise" => self.noise = f,
                "buzz" => self.buzz = f,
                "hum" => self.hum = f,
                "flutter" => self.flutter = f,
                "crosstalk" => self.crosstalk = f,
                "hz60" => self.hz60 = f,
                _ => return Err(format!("M400F has no control '{k}'")),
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

    fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt() }
    fn run(set: &str, input: f32) -> Vec<Vec<f32>> {
        let mut m = Rma404::new();
        m.set(serde_json::from_str::<Value>(set).unwrap().as_object().unwrap()).unwrap();
        let mut a = vec![input; 48000];
        let mut b = vec![0f32; 48000];
        for (x, y) in a.chunks_mut(256).zip(b.chunks_mut(256)) { m.process(48000, &mut [x, y]); }
        vec![a, b]
    }

    #[test]
    fn clean_until_a_switch() {
        let o = run("{}", 0.0);
        assert_eq!(rms(&o[0]), 0.0, "every switch out: silence stays silence");
    }

    #[test]
    fn each_fault_at_its_level() {
        let lvl = |s: &str| 20.0 * rms(&run(s, 0.0)[1][4800..]).log10();
        let h = lvl(r#"{"hum": true}"#);
        assert!((-50.0..-40.0).contains(&h), "hum {h}");
        let n = lvl(r#"{"noise": true}"#);
        assert!((-62.0..-44.0).contains(&n), "noise {n}");
        let b = lvl(r#"{"buzz": true}"#);
        assert!((-70.0..-40.0).contains(&b), "buzz {b}");
    }

    #[test]
    fn crosstalk_leaks_highs_into_the_neighbour() {
        let mut m = Rma404::new();
        m.set(json!({"crosstalk": true}).as_object().unwrap()).unwrap();
        let mut a: Vec<f32> = (0..48000).map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 8000.0 / 48000.0).sin() * 0.5).collect();
        let mut b = vec![0f32; 48000];
        m.process(48000, &mut [&mut a, &mut b]);
        let leak = 20.0 * (rms(&b[4800..]) / rms(&a[4800..])).log10();
        assert!((-36.0..-26.0).contains(&leak), "8 kHz leaks about −30 dB: {leak}");
    }

    #[test]
    fn flutter_moves_the_pitch() {
        let mut m = Rma404::new();
        m.set(json!({"flutter": true}).as_object().unwrap()).unwrap();
        let mut a: Vec<f32> = (0..96000).map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / 48000.0).sin()).collect();
        let orig = a.clone();
        m.process(48000, &mut [&mut a]);
        let diff = rms(&a[48000..].iter().zip(&orig[48000 - 480..]).map(|(x, y)| x - y).collect::<Vec<_>>());
        assert!(diff > 0.01, "not a plain delay: {diff}");
    }
}
