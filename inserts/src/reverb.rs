// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The REVERB rack's two reverbs and their remotes (user, 2026-12-09: "a new rack of Processors. inside there will be
//! RBX30 this is a stereo remote control for a LEFT and right … a reverb remote for BX20 and then another for REMT
//! that is a plate reverb that has a long and short button").
//!
//! M465S (its id: RBX30): a stereo spring. Each side its own tank: the dry signal through a chain of eight steep allpasses (the
//! spring's dispersion, its chirp), then four damped feedback combs and two allpasses (Schroeder–Moorer), rolled off
//! above 4.5 kHz as a spring is. DECAY LEFT and RIGHT (2 … 4.5 s, the remote's two knobs) each tank's T60: a comb of
//! delay d samples feeds back g = 10^(−3·d / (T60·fs)), so every comb falls 60 dB in T60.
//!
//! M465P (its id: REMT): a plate. Eight damped combs and four allpasses a side, denser and brighter (damping above 9 kHz), the right
//! side's delays spread 23 samples from the left's for width. LONG / SHORT (the remote's two keys) move the damper:
//! it travels as a motor drives it, about 3 s end to end, the T60 following it (4.5 s open … 1.8 s against the plate);
//! the VU on the remote shows where it is (user, 2026-12-09: "the remt needs a vertical vu meter showing the amount
//! of dampening"): `vu` −20 (open, LONG) … +3 (fully damped, SHORT).
//!
//! M465M: the mono plate (user, 2026-12-17: "a new PLATE module that is 2 module wide. it is a mono plate", the handwheel
//! over the steel plate "Nachhallzeit / Reverberation time / f = 500 Hz" its only control, "each turn of the crank
//! removes an amount of baffle", then their mock-up: one full turn of the wheel from the 4 s stop to the 1 s stop).
//! One plate tank for every channel (their sum in, the same return out to each). RT 1 … 4 s, the T60 the wheel sets
//! and the pointer shows (`rt`). MIX stays 30 %, IN lit (no keys on the plate).
//!
//! M465T: the stereo plate (user, 2026-12-17: "the last 2 are stereo plates"): the M465M's handwheel and scale over a
//! plate tank a side (the M465P's tanks, the right 23 samples spread from the left). RT 1 … 4 s on both sides (`rt`).
//!
//! All: the return mixed in at MIX (a send of 0 … 100 % wet, default 30 %) over the dry; IN the remote's lamp (out:
//! straight through). Meters: `lamp` (in), `tail_dbfs` (the return's level), `ret_l` / `ret_r` (each side's, in VU).

use super::{flag_setting, number_setting, Dsp};
use serde_json::{json, Map, Value};

struct Comb { buf: Vec<f32>, i: usize, lp: f32, g: f32, damp: f32 }
impl Comb {
    fn new(n: usize, damp: f32) -> Comb { Comb { buf: vec![0.0; n.max(1)], i: 0, lp: 0.0, g: 0.0, damp } }
    fn tune(&mut self, t60: f32, fs: f32) { self.g = 10f32.powf(-3.0 * self.buf.len() as f32 / (t60 * fs)); }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.buf[self.i];
        self.lp = y + self.damp * (self.lp - y);
        self.buf[self.i] = x + self.lp * self.g;
        self.i = (self.i + 1) % self.buf.len();
        y
    }
}
struct Allpass { buf: Vec<f32>, i: usize, g: f32 }
impl Allpass {
    fn new(n: usize, g: f32) -> Allpass { Allpass { buf: vec![0.0; n.max(1)], i: 0, g } }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let b = self.buf[self.i];
        let v = x + self.g * b;
        self.buf[self.i] = v;
        self.i = (self.i + 1) % self.buf.len();
        b - self.g * v
    }
}

/// One side's tank: dispersion (spring only), combs, allpasses, a tone roll-off.
struct Tank { disp: Vec<Allpass>, combs: Vec<Comb>, aps: Vec<Allpass>, tone: f32, lp: f32 }
impl Tank {
    fn new(fs: f32, plate: bool, spread: usize) -> Tank {
        let k = fs / 44100.0;
        let n = |v: usize| ((v + spread) as f32 * k) as usize;
        let (combs, aps): (&[usize], &[usize]) =
            if plate { (&[1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617], &[556, 441, 341, 225]) } else { (&[1309, 1451, 1613, 1777], &[389, 167]) };
        let damp = if plate { (-2.0 * std::f32::consts::PI * 9000.0 / fs).exp() * 0.35 } else { (-2.0 * std::f32::consts::PI * 4500.0 / fs).exp() * 0.6 };
        Tank {
            disp: if plate { Vec::new() } else { (0..8).map(|j| Allpass::new(((3 + j) as f32 * k) as usize, 0.62)).collect() },
            combs: combs.iter().map(|&c| Comb::new(n(c), damp)).collect(),
            aps: aps.iter().map(|&a| Allpass::new(n(a), 0.5)).collect(),
            tone: (-2.0 * std::f32::consts::PI * if plate { 12000.0 } else { 4500.0 } / fs).exp(),
            lp: 0.0,
        }
    }
    fn tune(&mut self, t60: f32, fs: f32) { self.combs.iter_mut().for_each(|c| c.tune(t60, fs)); }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let mut x = x * 0.25;
        for a in &mut self.disp { x = a.run(x); }
        let mut y = 0.0;
        for c in &mut self.combs { y += c.run(x); }
        y /= self.combs.len() as f32 / 4.0;
        for a in &mut self.aps { y = a.run(y); }
        self.lp = y + self.tone * (self.lp - y);
        self.lp
    }
}

/// The M465S Stereo Spring Reverb or the M465P Plate Reverb, with its remote's settings: each channel has its own tank.
pub struct Reverb {
    plate: bool,
    rate: u32,
    tanks: Vec<Tank>,
    insert: bool,
    mix: f32,
    /// M465S: [left, right] T60; M465P: long or short
    decay: [f32; 2],
    long: bool,
    /// M465M: one tank for all channels
    mono: bool,
    /// M465M / M465T: the T60 set by the handwheel (1 … 4 s), no damper
    wheel: bool,
    rt: f32,
    /// M465P: the damper, 0 open (LONG) … 1 against the plate (SHORT), moving toward where the keys want it
    damp: f32,
    tail: f32,
    /// the return's level a side (left: the even channels, right: the odd), for the remote's two square meters
    ret: [f32; 2],
}

impl Reverb {
    fn new(plate: bool) -> Reverb {
        Reverb { plate, rate: 0, tanks: Vec::new(), insert: true, mix: 30.0, decay: [3.0, 3.0], long: true, mono: false, wheel: false, rt: 2.5, damp: 0.0, tail: 0.0, ret: [0.0; 2] }
    }
    /// Makes the M465S: a spring a side, DECAY LEFT and RIGHT 3 s, MIX 30 %, IN lit.
    pub fn spring() -> Reverb { Reverb::new(false) }
    /// Makes the M465P: a plate a side, LONG, MIX 30 %, IN lit.
    pub fn plate() -> Reverb { Reverb::new(true) }
    /// Makes the M465M: one plate for all channels, the wheel at 2.5 s, MIX 30 %, IN lit.
    pub fn mono_plate() -> Reverb { Reverb { mono: true, wheel: true, ..Reverb::new(true) } }
    /// Makes the M465T: a plate a side, the wheel at 2.5 s, MIX 30 %, IN lit.
    pub fn stereo_plate() -> Reverb { Reverb { wheel: true, ..Reverb::new(true) } }
    fn t60(&self, side: usize) -> f32 { if self.wheel { self.rt } else if self.plate { 4.5 - self.damp * (4.5 - 1.8) } else { self.decay[side.min(1)] } }
    fn build(&mut self, chans: usize) {
        let fs = self.rate as f32;
        self.tanks = (0..if self.mono { chans.min(1) } else { chans }).map(|c| Tank::new(fs, self.plate, if c % 2 == 1 { 23 } else { 0 })).collect();
        self.retune();
    }
    fn retune(&mut self) {
        let fs = self.rate as f32;
        let t: Vec<f32> = (0..self.tanks.len()).map(|c| self.t60(c % 2)).collect();
        self.tanks.iter_mut().zip(t).for_each(|(k, t)| k.tune(t, fs));
    }
}

impl Dsp for Reverb {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 { return; }
        if sample_rate != self.rate || self.tanks.len() != if self.mono { chans.len().min(1) } else { chans.len() } { self.rate = sample_rate; self.build(chans.len()); }
        // the damper moves a third of its travel a second (a motor), the tanks retuned as it goes
        if self.plate && !self.wheel {
            let want = if self.long { 0.0 } else { 1.0 };
            if self.damp != want {
                let step = chans.first().map_or(0, |c| c.len()) as f32 / sample_rate as f32 / 3.0;
                self.damp = if want > self.damp { (self.damp + step).min(want) } else { (self.damp - step).max(want) };
                self.retune();
            }
        }
        if !self.insert { self.tail *= 0.5; self.ret.iter_mut().for_each(|r| *r *= 0.5); return; }
        let (wet, dry) = (self.mix / 100.0, 1.0 - 0.5 * self.mix / 100.0);
        let mut peak = 0f32;
        let mut side = [0f32; 2];
        // the mono plate: the channels' sum into its one tank, the same return to each
        if self.mono {
            if let Some(t) = self.tanks.first_mut() {
                let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
                let k = 1.0 / chans.len().max(1) as f32;
                for i in 0..n {
                    let r = t.run(chans.iter().map(|c| c[i]).sum::<f32>() * k);
                    peak = peak.max(r.abs());
                    for ch in chans.iter_mut() { ch[i] = ch[i] * dry + r * wet; }
                }
            }
            side = [peak; 2];
        } else {
        for (c, (ch, t)) in chans.iter_mut().zip(self.tanks.iter_mut()).enumerate() {
            for s in ch.iter_mut() {
                let r = t.run(*s);
                peak = peak.max(r.abs());
                side[c % 2] = side[c % 2].max(r.abs());
                *s = *s * dry + r * wet;
            }
        }
        }
        self.tail = self.tail.max(peak) * 0.9 + peak * 0.1;
        // a mono source: its one tank shows on both meters
        if chans.len() == 1 { side[1] = side[0]; }
        for (r, p) in self.ret.iter_mut().zip(side) { *r = r.max(p) * 0.9 + p * 0.1; }
    }
    fn settings(&self) -> Value {
        if self.wheel { json!({"insert": self.insert, "mix": self.mix, "rt": self.rt}) }
        else if self.plate { json!({"insert": self.insert, "mix": self.mix, "length": if self.long { 1 } else { 0 }}) }
        else { json!({"insert": self.insert, "mix": self.mix, "decay_l": self.decay[0], "decay_r": self.decay[1]}) }
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let id = if self.mono { "M465M" } else if self.wheel { "M465T" } else if self.plate { "M465P" } else { "M465S" };
        for (k, v) in c {
            match (k.as_str(), self.plate) {
                // the handwheel: one turn from the 4 s stop to the 1 s stop
                ("rt", true) if self.wheel => self.rt = number_setting(k, v, 1.0, 4.0)?,
                ("insert", _) => self.insert = flag_setting(k, v)?,
                ("mix", _) => self.mix = number_setting(k, v, 0.0, 100.0)?,
                ("decay_l", false) => self.decay[0] = number_setting(k, v, 2.0, 4.5)?,
                ("decay_r", false) => self.decay[1] = number_setting(k, v, 2.0, 4.5)?,
                // LONG (1) or SHORT (0): the remote's two keys, one in at a time
                ("length", true) if !self.wheel => self.long = number_setting(k, v, 0.0, 1.0)? >= 0.5,
                _ => return Err(format!("{id} has no control '{k}'")),
            }
        }
        if self.rate > 0 { self.retune(); }
        Ok(())
    }
    fn meters(&self) -> Value {
        let db = if self.tail > 1e-6 { 20.0 * self.tail.log10() } else { -120.0 };
        // ret_l / ret_r: each side's return in VU (0 VU = −18 dBFS), the M465S's two square meters
        let vu = |a: f32| if a > 1e-6 { ((20.0 * a.log10() + 18.0) * 10.0).round() / 10.0 } else { -40.0 };
        json!({"ret_l": vu(self.ret[0]), "ret_r": vu(self.ret[1]), "lamp": self.insert, "tail_dbfs": (db * 10.0).round() / 10.0, "long": self.plate && self.long, "short": self.plate && !self.long,
               "vu": if self.plate { ((-20.0 + 23.0 * self.damp) * 10.0).round() / 10.0 } else { -20.0 }, "damp": (self.damp * 100.0).round() / 100.0, "rt": (self.t60(0) * 100.0).round() / 100.0})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_sets_the_mono_plates_tail() {
        let mut a = Reverb::mono_plate();
        a.set(json!({"rt": 1}).as_object().unwrap()).unwrap();
        let mut b = Reverb::mono_plate();
        b.set(json!({"rt": 4}).as_object().unwrap()).unwrap();
        assert!((a.t60(0) - 1.0).abs() < 1e-6 && (b.t60(0) - 4.0).abs() < 1e-6);
        assert!(b.set(json!({"rt": 5}).as_object().unwrap()).is_err(), "the wheel stops at 4 s");
        // one tank for a stereo pair: both channels carry the same return
        let (mut l, mut r) = (vec![0f32; 4800], vec![0f32; 4800]);
        l[0] = 1.0;
        b.process(48000, &mut [&mut l[..], &mut r[..]]);
        assert_eq!(b.tanks.len(), 1);
        assert!((l[4000] - r[4000]).abs() < 1e-6 && l[4000].abs() > 0.0);
        assert!(b.set(json!({"length": 1}).as_object().unwrap()).is_err(), "the mono plate has only the crank");
        assert!(b.meters()["rt"].as_f64().unwrap() > 3.9);
    }

    /// T60 seconds of a tank's tail: an impulse in, the time the envelope takes to fall 60 dB from its peak.
    fn t60_of(r: &mut Reverb, fs: u32) -> f32 {
        let n = fs as usize * 7;
        let mut l = vec![0f32; n];
        let mut rr = vec![0f32; n];
        l[0] = 1.0;
        rr[0] = 1.0;
        r.set(json!({"mix": 100.0}).as_object().unwrap()).unwrap();
        r.process(fs, &mut [&mut l, &mut rr]);
        let blk = fs as usize / 20;
        let e: Vec<f32> = l.chunks(blk).map(|c| c.iter().map(|x| x * x).sum::<f32>()).collect();
        let (pk_i, pk) = e.iter().enumerate().fold((0, 0f32), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
        let end = e.iter().enumerate().skip(pk_i).find(|(_, &v)| v < pk * 1e-6).map(|(i, _)| i).unwrap_or(e.len());
        (end - pk_i) as f32 * blk as f32 / fs as f32
    }

    #[test]
    fn decay_knobs_set_the_tail() {
        let mut short = Reverb::spring();
        short.set(json!({"decay_l": 2.0, "decay_r": 2.0}).as_object().unwrap()).unwrap();
        let mut long = Reverb::spring();
        long.set(json!({"decay_l": 4.5, "decay_r": 4.5}).as_object().unwrap()).unwrap();
        let (a, b) = (t60_of(&mut short, 48000), t60_of(&mut long, 48000));
        assert!(b > a * 1.6, "4.5 s rings longer than 2 s: {a} vs {b}");
        assert!((1.2..3.2).contains(&a), "about 2 s: {a}");
    }

    #[test]
    fn plate_long_and_short() {
        let mut p = Reverb::plate();
        let l = t60_of(&mut p, 48000);
        let mut p = Reverb::plate();
        p.set(json!({"length": 0}).as_object().unwrap()).unwrap();
        // the damper travels to the plate first (3 s), then the tail is measured
        let mut z = vec![0f32; 48000 * 4];
        p.process(48000, &mut [&mut z]);
        assert_eq!(p.meters()["damp"], 1.0);
        assert_eq!(p.meters()["vu"], 3.0);
        let s = t60_of(&mut p, 48000);
        assert!(l > s * 1.8, "LONG over SHORT: {l} vs {s}");
        assert!(p.set(json!({"decay_l": 3.0}).as_object().unwrap()).is_err(), "the plate has no knobs");
    }

    #[test]
    fn out_is_straight_through() {
        let mut r = Reverb::spring();
        r.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let mut a = vec![0.5f32; 64];
        r.process(48000, &mut [&mut a]);
        assert!(a.iter().all(|&x| x == 0.5));
    }
}
