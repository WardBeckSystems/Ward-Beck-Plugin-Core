// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The M466 exploded into three new modules, each one of its circuits alone (user, 2026-12-09: "explode the M466 into
//! some sub modules M466L just the limiter and VU meter needs makeup gain knob M466D is just the de esser", "M466C
//! is just the compression circuit", "they are all new modules that did not exist"). Each is the M466's own DSP
//! (MODULES.DYNAMICS.M466, wbs_m466::dsp) with only its circuit switched in, and its own controls:
//!
//!   M466L  limiter (50:1): SENS, LIMIT THLD, RLS, MAKEUP (0 … +20 dB after it); LIMIT 6 / 12 and LIM lamps, a VU on
//!          the output
//!   M466D  de-esser: the compressor's detector through the DS-NG band (1 … 8 kHz), THLD, RANGE (its slope, 1.5 … 10:1);
//!          the DS lamp; a VU reading what it takes off
//!   M466C  compressor: SENS, COMP THLD, SLOPE, RLS, MAKEUP; the COMP lamp; a VU with its GR / VU key (user, 2026-12-09:
//!          "each the m466C need a meter as well the meter needs a switch for gain reductions and VU"): out, the
//!          needle at −GR (0 = none, −10 = 10 dB off); in, the output
//!
//! All: INS (in / out). Meters as the M466's, and `vu` (the output, −20 … +3 on the VU, 0 VU = −20 dBFS).
//! M466L and M466C take a KEY, as the M466 (XTM.WBSps.ca#133): their detector hears it. The de-esser listens to its
//! own sibilance only.

use super::m466::Insert as M466;
use super::{num, Dsp};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, PartialEq)]
pub enum Part { L, D, C }

pub struct M466Part {
    part: Part,
    inner: M466,
    makeup_db: f32,
    out_dbfs: f32,
}

impl M466Part {
    pub fn new(part: Part) -> M466Part {
        let mut p = M466Part { part, inner: M466::default(), makeup_db: 0.0, out_dbfs: -120.0 };
        // only its own circuit
        let (comp, lim, ds) = match part { Part::L => (false, true, false), Part::D => (true, false, true), Part::C => (true, false, false) };
        let mut f = Map::new();
        f.insert("comp".into(), json!(comp));
        f.insert("lim".into(), json!(lim));
        f.insert("de_ess".into(), json!(ds));
        if part == Part::D {
            f.insert("slope".into(), json!(5.0));
            f.insert("comp_thld_db".into(), json!(-12.0));
        }
        let _ = p.inner.set(&f);
        p
    }
    fn id(&self) -> &'static str { match self.part { Part::L => "M466L", Part::D => "M466D", Part::C => "M466C" } }
    /// its own controls (the rest of the M466's are fixed)
    fn keys(&self) -> &'static [&'static str] {
        match self.part {
            Part::L => &["insert", "sens_db", "lim_thld_db", "lim_rls_s"],
            Part::D => &["insert", "sens_db", "ds_hz", "comp_thld_db", "slope", "comp_rls_s"],
            Part::C => &["insert", "sens_db", "comp_thld_db", "slope", "comp_rls_s", "comp_att_ms", "knee_db", "meter_vu"],
        }
    }
    /// SENS and MAKEUP on every one, in the same place (user, 2026-12-09: "the Makeup and sens should be on each module
    /// in the same place")
    fn has_makeup(&self) -> bool { true }
}

impl Dsp for M466Part {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        self.process_keyed(sample_rate, chans, &[]);
    }
    /// The M466's KEY on the limiter and the compressor (XTM#133). Why: the detector hears the KEY when there is one.
    fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
        let key = if self.keyed() { key } else { &[] };
        self.inner.process_keyed(sample_rate, chans, key);
        let on = self.inner.settings()["insert"].as_bool().unwrap_or(true);
        let g = if on && self.has_makeup() { 10f32.powf(self.makeup_db / 20.0) } else { 1.0 };
        let mut pk = 0f32;
        for c in chans.iter_mut() {
            for s in c.iter_mut() {
                *s *= g;
                pk = pk.max(s.abs());
            }
        }
        self.out_dbfs = if pk > 1e-6 { 20.0 * pk.log10() } else { -120.0 };
    }
    fn keyed(&self) -> bool {
        self.part != Part::D
    }
    fn settings(&self) -> Value {
        let all = self.inner.settings();
        let mut o = Map::new();
        for k in self.keys() { o.insert((*k).into(), all[*k].clone()); }
        if self.has_makeup() { o.insert("makeup_db".into(), json!(self.makeup_db)); }
        Value::Object(o)
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let mut pass = Map::new();
        for (k, v) in c {
            if k == "makeup_db" && self.has_makeup() { self.makeup_db = num(k, v, 0.0, 20.0)?; }
            else if self.keys().contains(&k.as_str()) { pass.insert(k.clone(), v.clone()); }
            else { return Err(format!("{} has no control '{k}'", self.id())); }
        }
        self.inner.set(&pass)
    }
    fn meters(&self) -> Value {
        let mut m = self.inner.meters();
        m["out_dbfs"] = json!((self.out_dbfs * 10.0).round() / 10.0);
        let out_vu = (self.out_dbfs + 20.0).clamp(-20.0, 3.0);
        let gr_vu = -(m["comp_gr_db"].as_f64().unwrap_or(0.0) as f32).clamp(0.0, 20.0);
        // M466C: its GR / VU key; M466D: what it takes off (its VU reads gain reduction); M466L: the output
        let vu = match self.part {
            Part::C if !self.inner.settings()["meter_vu"].as_bool().unwrap_or(false) => gr_vu,
            Part::D => gr_vu,
            _ => out_vu,
        };
        m["vu"] = json!((vu * 10.0).round() / 10.0);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(db: f32, hz: f32) -> Vec<f32> {
        let a = 10f32.powf(db / 20.0);
        (0..48000).map(|i| a * (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin()).collect()
    }
    fn pk(v: &[f32]) -> f32 { v[24000..].iter().fold(0.0f32, |m, x| m.max(x.abs())) }

    #[test]
    fn each_only_its_own_controls() {
        let mut l = M466Part::new(Part::L);
        assert!(l.set(json!({"slope": 3.0}).as_object().unwrap()).is_err(), "the limiter has no slope");
        assert!(l.set(json!({"makeup_db": 6.0}).as_object().unwrap()).is_ok());
        let mut d = M466Part::new(Part::D);
        assert!(d.set(json!({"makeup_db": 6.0}).as_object().unwrap()).is_ok(), "MAKEUP on every one");
        assert!(d.set(json!({"ds_hz": 6000.0}).as_object().unwrap()).is_ok());
    }

    #[test]
    fn makeup_lifts_the_output() {
        let run = |mk: f32| {
            let mut c = M466Part::new(Part::C);
            c.set(json!({"makeup_db": mk}).as_object().unwrap()).unwrap();
            let mut a = tone(-30.0, 1000.0);
            c.process(48000, &mut [&mut a]);
            pk(&a)
        };
        let (a, b) = (run(0.0), run(6.0));
        assert!((20.0 * (b / a).log10() - 6.0).abs() < 0.2);
    }

    #[test]
    fn de_esser_takes_more_off_the_highs() {
        let red = |hz: f32| {
            let mut d = M466Part::new(Part::D);
            d.set(json!({"ds_hz": 6000.0, "comp_thld_db": -20.0}).as_object().unwrap()).unwrap();
            let mut a = tone(-6.0, hz);
            d.process(48000, &mut [&mut a]);
            20.0 * (pk(&a) / 10f32.powf(-6.0 / 20.0)).log10()
        };
        assert!(red(6000.0) < red(300.0) - 3.0, "6 kHz {} vs 300 Hz {}", red(6000.0), red(300.0));
    }
}
