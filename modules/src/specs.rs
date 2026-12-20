// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of each module as plugin parameters: the key its DSP takes (`Dsp::set`), the range its DSP checks,
//! the default it starts at.
//!
//! Why a table: the inserts take JSON settings; a plugin needs fixed parameters. The ranges are the DSP's own (each
//! `set` refuses a value outside them); `tests::ranges_are_the_dsps` holds the table to them.

/// What a parameter is.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// a number; `log`: the knob's travel is logarithmic (frequencies, times)
    Float { min: f32, max: f32, def: f32, log: bool },
    /// a whole number (the M464V's slope, the M404F's taps)
    Int { min: i32, max: i32, def: i32 },
    Bool(bool),
    /// one of words; the parameter is the index, the DSP gets the word
    Choice(&'static [&'static str], usize),
}

/// One parameter: its setting key, its kind. The name and unit come from the key (`name`, `unit`).
#[derive(Clone, Debug)]
pub struct Spec {
    pub key: String,
    pub kind: Kind,
    /// the M462P's band (1 … 32) this parameter belongs to; its key is then the band's setting ("hz")
    pub band: Option<u8>,
}

const fn f(min: f32, max: f32, def: f32) -> Kind {
    Kind::Float { min, max, def, log: false }
}
const fn lg(min: f32, max: f32, def: f32) -> Kind {
    Kind::Float { min, max, def, log: true }
}

/// The settings every insert has (the Preamp wrapper of wbs-inserts): gain and drive before, level and drive after, IN.
const COMMON: &[(&str, Kind)] = &[
    ("insert", Kind::Bool(true)),
    ("pre_gain_db", f(-20.0, 40.0, 0.0)),
    ("pre_drive", f(0.0, 100.0, 0.0)),
    ("out_db", f(-20.0, 20.0, 0.0)),
    ("out_drive", f(0.0, 100.0, 0.0)),
];

const M466C: &[(&str, Kind)] = &[
    ("sens_db", f(-8.0, 10.0, 0.0)),
    ("comp_thld_db", f(-20.0, 0.0, -10.0)),
    ("slope", f(1.5, 10.0, 2.0)),
    ("comp_att_ms", lg(0.1, 100.0, 10.0)),
    ("comp_rls_s", lg(0.1, 5.0, 0.5)),
    ("knee_db", f(0.0, 20.0, 0.0)),
    ("makeup_db", f(0.0, 20.0, 0.0)),
    ("meter_vu", Kind::Bool(false)),
];
const M466L: &[(&str, Kind)] = &[
    ("sens_db", f(-8.0, 10.0, 0.0)),
    ("lim_thld_db", f(0.0, 20.0, 12.0)),
    ("lim_rls_s", lg(0.1, 5.0, 0.5)),
    ("makeup_db", f(0.0, 20.0, 0.0)),
    ("tp", Kind::Bool(false)),
    ("ceiling_dbtp", f(-12.0, 0.0, -1.0)),
    ("lookahead_ms", f(0.5, 5.0, 1.5)),
    ("release_ms", lg(10.0, 1000.0, 100.0)),
    ("drive_db", f(0.0, 20.0, 0.0)),
    ("link", Kind::Bool(true)),
];
const M466D: &[(&str, Kind)] = &[
    ("sens_db", f(-8.0, 10.0, 0.0)),
    ("comp_thld_db", f(-20.0, 0.0, -12.0)),
    ("slope", f(1.5, 10.0, 5.0)),
    ("comp_rls_s", lg(0.1, 5.0, 0.5)),
    ("ds_hz", lg(1000.0, 8000.0, 4000.0)),
    ("makeup_db", f(0.0, 20.0, 0.0)),
];
const M466S: &[(&str, Kind)] = &[
    ("reduction_db", f(0.0, 40.0, 12.0)),
    ("rls_ms", lg(10.0, 1000.0, 100.0)),
    ("thld_db", f(-10.0, 20.0, 6.0)),
    ("smooth", f(0.0, 100.0, 60.0)),
    ("nr", Kind::Bool(true)),
    ("learn", Kind::Bool(false)),
    ("adapt", Kind::Bool(true)),
    ("hum", Kind::Bool(false)),
    ("hum60", Kind::Bool(false)),
];
const M464V: &[(&str, Kind)] = &[
    ("type", Kind::Choice(&["hp", "lp", "bp", "notch", "ap"], 0)),
    ("family", Kind::Choice(&["bw", "bes", "lr"], 0)),
    ("hz", lg(10.0, 22000.0, 80.0)),
    ("slope", Kind::Int { min: 6, max: 48, def: 24 }),
    ("width", lg(0.05, 4.0, 1.0)),
];
const M404F: &[(&str, Kind)] = &[
    ("type", Kind::Choice(&["lp", "hp", "import"], 0)),
    ("hz", lg(10.0, 22000.0, 20000.0)),
    ("beta", f(0.0, 14.0, 8.0)),
    ("taps", Kind::Int { min: 15, max: 16383, def: 255 }),
    ("gain_db", f(-24.0, 24.0, 0.0)),
];
const M467E: &[(&str, Kind)] = &[
    ("thld_db", f(-80.0, 0.0, -45.0)),
    ("ratio", f(1.5, 4.0, 2.0)),
    ("range_db", f(0.0, 80.0, 30.0)),
    ("attack_ms", lg(0.1, 50.0, 1.0)),
    ("release_ms", lg(10.0, 2000.0, 150.0)),
    ("link", Kind::Bool(true)),
];
const M466R: &[(&str, Kind)] = &[
    ("thld_db", f(-40.0, 0.0, -10.0)),
    ("window_s", lg(0.1, 10.0, 1.0)),
    ("release_s", lg(0.5, 30.0, 3.0)),
];
const M406L: &[(&str, Kind)] = &[
    ("target_lufs", f(-24.0, -16.0, -23.0)),
    ("max_gain_db", f(0.0, 15.0, 15.0)),
    ("gate_lufs", f(-70.0, -30.0, -50.0)),
    ("rise_s", f(1.0, 30.0, 3.0)),
    ("fall_s", f(1.0, 30.0, 3.0)),
];

/// The M462P's bands and the M402G's.
pub const PEQ_BANDS: u8 = 32;
pub const GEQ_BANDS: u8 = 31;

/// The M462P's default centres: 20 Hz … 20 kHz in 32 log steps (as its DSP starts).
fn peq_hz(b: u8) -> f32 {
    let hz = 20.0 * 1000f64.powf((b - 1) as f64 / (PEQ_BANDS - 1) as f64);
    (hz * 100.0).round() as f32 / 100.0
}

/// The parameters of module `id`, its own first, then the common ones.
pub fn specs(id: &str) -> Vec<Spec> {
    let own: &[(&str, Kind)] = match id {
        "M466C" => M466C,
        "M466L" => M466L,
        "M466D" => M466D,
        "M466S" => M466S,
        "M464V" => M464V,
        "M404F" => M404F,
        "M467E" => M467E,
        "M466R" => M466R,
        "M406L" => M406L,
        _ => &[],
    };
    let plain = |(k, kind): &(&str, Kind)| Spec { key: (*k).to_string(), kind: *kind, band: None };
    let mut out: Vec<Spec> = own.iter().map(plain).collect();
    match id {
        "M462P" => {
            out.push(Spec { key: "sel".into(), kind: Kind::Int { min: 1, max: PEQ_BANDS as i32, def: 1 }, band: None });
            for b in 1..=PEQ_BANDS {
                let band = |k: &str, kind| Spec { key: k.into(), kind, band: Some(b) };
                out.push(band("on", Kind::Bool(true)));
                out.push(band("shape", Kind::Choice(&["bell", "ls", "hs", "notch", "flat"], 0)));
                out.push(band("hz", lg(10.0, 22000.0, peq_hz(b))));
                out.push(band("gain_db", f(-18.0, 18.0, 0.0)));
                out.push(band("q", lg(0.1, 30.0, std::f32::consts::SQRT_2)));
            }
        }
        "M402G" => out.extend((1..=GEQ_BANDS).map(|b| Spec { key: format!("g{b}"), kind: f(-12.0, 12.0, 0.0), band: None })),
        _ => {}
    }
    out.extend(COMMON.iter().map(plain));
    out
}

impl Spec {
    /// The parameter's id (a band's: "b7_hz"). Why: hosts keep automation and state by it.
    pub fn id(&self) -> String {
        match self.band {
            Some(b) => format!("b{b}_{}", self.key),
            None => self.key.clone(),
        }
    }

    /// The parameter's unit from the key's ending ("_db" → " dB").
    pub fn unit(&self) -> &'static str {
        let k = self.key.as_str();
        for (end, u) in [("_dbtp", " dBTP"), ("_db", " dB"), ("_ms", " ms"), ("_s", " s"), ("_hz", " Hz"), ("_lufs", " LUFS")] {
            if k.ends_with(end) {
                return u;
            }
        }
        match k {
            "hz" => " Hz",
            "slope" if matches!(self.kind, Kind::Int { .. }) => " dB/oct",
            "width" => " oct",
            "smooth" | "pre_drive" | "out_drive" => " %",
            _ => "",
        }
    }

    /// The parameter's name: the key without its unit, in capitals ("COMP THLD"); a band's with its number
    /// ("BAND 7 HZ").
    pub fn name(&self) -> String {
        let k = self.key.as_str();
        let base = match k {
            "insert" => "IN".to_string(),
            "pre_gain_db" => "PRE GAIN".into(),
            "out_db" => "OUT".into(),
            "sel" => "BAND".into(),
            "hz" => "FREQ".into(),
            "tp" => "TRUE PEAK".into(),
            "nr" => "NR".into(),
            "hum60" => "HUM 60".into(),
            _ if k.starts_with('g') && k[1..].parse::<u32>().is_ok() => format!("BAND {}", &k[1..]),
            _ => {
                let mut s = k.to_string();
                for end in ["_dbtp", "_db", "_ms", "_s", "_hz", "_lufs"] {
                    if let Some(x) = s.strip_suffix(end) {
                        s = x.to_string();
                        break;
                    }
                }
                s.replace('_', " ").to_uppercase()
            }
        };
        match self.band {
            Some(b) => format!("BAND {b} {base}"),
            None => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map, Value};

    fn set(i: &mut wbs_inserts::Insert, k: &str, v: Value) -> Result<(), String> {
        let mut m = Map::new();
        m.insert(k.into(), v);
        i.dsp.set(&m)
    }

    /// Every parameter's range and default are the DSP's: the ends and the default are taken, past the ends refused.
    #[test]
    fn ranges_are_the_dsps() {
        for id in crate::IDS {
            let mut i = wbs_inserts::Insert::new(id).unwrap();
            let have = i.dsp.settings();
            for s in specs(id) {
                if s.band.is_some() || s.key == "sel" {
                    continue; // the M462P's bands go through "sel" (tested in lib.rs)
                }
                let k = s.key.as_str();
                assert!(have.get(k).is_some(), "{id}: the DSP has no '{k}'");
                match s.kind {
                    Kind::Float { min, max, def, .. } => {
                        for v in [min, max, def] {
                            set(&mut i, k, json!(v)).unwrap_or_else(|e| panic!("{id} {k}={v}: {e}"));
                        }
                        let span = (max - min).max(1.0);
                        assert!(set(&mut i, k, json!(max + span)).is_err(), "{id} {k}: above {max} taken");
                        assert!(set(&mut i, k, json!(min - span)).is_err(), "{id} {k}: below {min} taken");
                        let d = have[k].as_f64().unwrap() as f32;
                        assert!((d - def).abs() < 1e-3, "{id} {k}: default {def}, the DSP's {d}");
                    }
                    Kind::Int { min, max, def } => {
                        for v in [min, max, def] {
                            set(&mut i, k, json!(v)).unwrap_or_else(|e| panic!("{id} {k}={v}: {e}"));
                        }
                        assert_eq!(have[k].as_f64().unwrap() as i32, def, "{id} {k}: default");
                    }
                    Kind::Bool(def) => assert_eq!(have[k].as_bool(), Some(def), "{id} {k}: default"),
                    Kind::Choice(words, def) => {
                        assert_eq!(have[k].as_str(), Some(words[def]), "{id} {k}: default");
                        for w in words.iter().filter(|w| **w != "import") {
                            set(&mut i, k, json!(w)).unwrap_or_else(|e| panic!("{id} {k}={w}: {e}"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn ids_are_unique_and_named() {
        for id in crate::IDS {
            let s = specs(id);
            let mut ids: Vec<String> = s.iter().map(|x| x.id()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), s.len(), "{id}: two parameters share an id");
        }
        assert_eq!(specs("M462P").len(), 1 + 32 * 5 + COMMON.len());
        assert_eq!(Spec { key: "comp_thld_db".into(), kind: Kind::Bool(false), band: None }.name(), "COMP THLD");
        assert_eq!(Spec { key: "hz".into(), kind: Kind::Bool(false), band: Some(7) }.name(), "BAND 7 FREQ");
    }
}
