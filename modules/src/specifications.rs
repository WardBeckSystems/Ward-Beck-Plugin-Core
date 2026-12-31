// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of each module as plugin parameters: the key its DSP (Digital Signal Processing) takes (`InsertProcessor::set`), the range its DSP checks,
//! the default it starts at.
//!
//! Why a table: the inserts take JSON (JavaScript Object Notation) settings; a plugin needs fixed parameters. The ranges are the DSP's own (each
//! `set` refuses a value outside them); `tests::ranges_are_the_dsps` holds the table to them.

/// What a parameter is.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// a number; `log`: the knob's travel is logarithmic (frequencies, times)
    Float { minimum: f32, maximum: f32, default: f32, log: bool },
    /// a whole number (the M464V's slope, the M404F's taps)
    Int { minimum: i32, maximum: i32, default: i32 },
    Bool(bool),
    /// one of words; the parameter is the index, the DSP gets the word
    Choice(&'static [&'static str], usize),
}

/// One parameter: its setting key, its kind. The name and unit come from the key (`name`, `unit`).
#[derive(Clone, Debug)]
pub struct Specification {
    pub key: String,
    pub kind: Kind,
    /// the M462P's band (1 … 32) this parameter belongs to; its key is then the band's setting ("hz")
    pub band: Option<u8>,
}

const fn float(minimum: f32, maximum: f32, default: f32) -> Kind {
    Kind::Float { minimum, maximum, default, log: false }
}
const fn logarithmic(minimum: f32, maximum: f32, default: f32) -> Kind {
    Kind::Float { minimum, maximum, default, log: true }
}

/// The settings every insert has (the Preamp wrapper of wbs-inserts): gain and drive before, level and drive after, IN.
const COMMON: &[(&str, Kind)] = &[
    ("insert", Kind::Bool(true)),
    ("pre_gain_db", float(-20.0, 40.0, 0.0)),
    ("pre_drive", float(0.0, 100.0, 0.0)),
    ("out_db", float(-20.0, 20.0, 0.0)),
    ("out_drive", float(0.0, 100.0, 0.0)),
];

const M466C: &[(&str, Kind)] = &[
    ("sens_db", float(-8.0, 10.0, 0.0)),
    ("comp_thld_db", float(-20.0, 0.0, -10.0)),
    ("slope", float(1.5, 10.0, 2.0)),
    ("comp_att_ms", logarithmic(0.1, 100.0, 10.0)),
    ("comp_rls_s", logarithmic(0.1, 5.0, 0.5)),
    ("knee_db", float(0.0, 20.0, 0.0)),
    ("makeup_db", float(0.0, 20.0, 0.0)),
    ("meter_vu", Kind::Bool(false)),
];
const M466L: &[(&str, Kind)] = &[
    ("sens_db", float(-8.0, 10.0, 0.0)),
    ("lim_thld_db", float(0.0, 20.0, 12.0)),
    ("lim_rls_s", logarithmic(0.1, 5.0, 0.5)),
    ("makeup_db", float(0.0, 20.0, 0.0)),
    ("tp", Kind::Bool(false)),
    ("ceiling_dbtp", float(-12.0, 0.0, -1.0)),
    ("lookahead_ms", float(0.5, 5.0, 1.5)),
    ("release_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("drive_db", float(0.0, 20.0, 0.0)),
    ("link", Kind::Bool(true)),
];
const M466D: &[(&str, Kind)] = &[
    ("sens_db", float(-8.0, 10.0, 0.0)),
    ("comp_thld_db", float(-20.0, 0.0, -12.0)),
    ("slope", float(1.5, 10.0, 5.0)),
    ("comp_rls_s", logarithmic(0.1, 5.0, 0.5)),
    ("ds_hz", logarithmic(1000.0, 8000.0, 4000.0)),
    ("makeup_db", float(0.0, 20.0, 0.0)),
];
const M466S: &[(&str, Kind)] = &[
    ("reduction_db", float(0.0, 40.0, 12.0)),
    ("rls_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("thld_db", float(-10.0, 20.0, 6.0)),
    ("smooth", float(0.0, 100.0, 60.0)),
    ("nr", Kind::Bool(true)),
    ("learn", Kind::Bool(false)),
    ("adapt", Kind::Bool(true)),
    ("hum", Kind::Bool(false)),
    ("hum60", Kind::Bool(false)),
];
const M464V: &[(&str, Kind)] = &[
    ("type", Kind::Choice(&["hp", "lp", "bp", "notch", "ap"], 0)),
    ("family", Kind::Choice(&["bw", "bes", "lr"], 0)),
    ("hz", logarithmic(10.0, 22000.0, 80.0)),
    ("slope", Kind::Int { minimum: 6, maximum: 48, default: 24 }),
    ("width", logarithmic(0.05, 4.0, 1.0)),
];
const M404F: &[(&str, Kind)] = &[
    ("type", Kind::Choice(&["lp", "hp", "import"], 0)),
    ("hz", logarithmic(10.0, 22000.0, 20000.0)),
    ("beta", float(0.0, 14.0, 8.0)),
    ("taps", Kind::Int { minimum: 15, maximum: 16383, default: 255 }),
    ("gain_db", float(-24.0, 24.0, 0.0)),
];
const M467E: &[(&str, Kind)] = &[
    ("thld_db", float(-80.0, 0.0, -45.0)),
    ("ratio", float(1.5, 4.0, 2.0)),
    ("range_db", float(0.0, 80.0, 30.0)),
    ("attack_ms", logarithmic(0.1, 50.0, 1.0)),
    ("release_ms", logarithmic(10.0, 2000.0, 150.0)),
    ("link", Kind::Bool(true)),
];
const M466R: &[(&str, Kind)] = &[
    ("thld_db", float(-40.0, 0.0, -10.0)),
    ("window_s", logarithmic(0.1, 10.0, 1.0)),
    ("release_s", logarithmic(0.5, 30.0, 3.0)),
];
const M406L: &[(&str, Kind)] = &[
    ("target_lufs", float(-24.0, -16.0, -23.0)),
    ("max_gain_db", float(0.0, 15.0, 15.0)),
    ("gate_lufs", float(-70.0, -30.0, -50.0)),
    ("rise_s", float(1.0, 30.0, 3.0)),
    ("fall_s", float(1.0, 30.0, 3.0)),
];

const M466X: &[(&str, Kind)] = &[
    ("bands", Kind::Int { minimum: 3, maximum: 5, default: 3 }),
    ("link", Kind::Choice(&["mono", "stereo", "surround"], 1)),
    ("ceiling_dbtp", float(-12.0, 0.0, -1.0)),
    ("lookahead_ms", float(0.5, 5.0, 1.5)),
    ("corner_1_hz", logarithmic(20.0, 20000.0, 120.0)),
    ("corner_2_hz", logarithmic(20.0, 20000.0, 800.0)),
    ("corner_3_hz", logarithmic(20.0, 20000.0, 3000.0)),
    ("corner_4_hz", logarithmic(20.0, 20000.0, 8000.0)),
    ("threshold_1_db", float(-30.0, 0.0, -12.0)),
    ("release_1_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("makeup_1_db", float(0.0, 20.0, 0.0)),
    ("solo_1", Kind::Bool(false)),
    ("bypass_1", Kind::Bool(false)),
    ("threshold_2_db", float(-30.0, 0.0, -12.0)),
    ("release_2_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("makeup_2_db", float(0.0, 20.0, 0.0)),
    ("solo_2", Kind::Bool(false)),
    ("bypass_2", Kind::Bool(false)),
    ("threshold_3_db", float(-30.0, 0.0, -12.0)),
    ("release_3_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("makeup_3_db", float(0.0, 20.0, 0.0)),
    ("solo_3", Kind::Bool(false)),
    ("bypass_3", Kind::Bool(false)),
    ("threshold_4_db", float(-30.0, 0.0, -12.0)),
    ("release_4_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("makeup_4_db", float(0.0, 20.0, 0.0)),
    ("solo_4", Kind::Bool(false)),
    ("bypass_4", Kind::Bool(false)),
    ("threshold_5_db", float(-30.0, 0.0, -12.0)),
    ("release_5_ms", logarithmic(10.0, 1000.0, 100.0)),
    ("makeup_5_db", float(0.0, 20.0, 0.0)),
    ("solo_5", Kind::Bool(false)),
    ("bypass_5", Kind::Bool(false)),
];

/// The M462P's bands and the M402G's.
pub const PARAMETRIC_BANDS: u8 = 32;
pub const GRAPHIC_BANDS: u8 = 31;

/// The M462P's default centres: 20 hertz … 20 kilohertz in 32 log steps (as its DSP starts).
fn parametric_band_hertz(band_number: u8) -> f32 {
    let hertz = 20.0 * 1000f64.powf((band_number - 1) as f64 / (PARAMETRIC_BANDS - 1) as f64);
    (hertz * 100.0).round() as f32 / 100.0
}

/// The parameters of module `id`, its own first, then the common ones.
pub fn for_module(id: &str) -> Vec<Specification> {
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
        "M466X" => M466X,
        _ => &[],
    };
    let plain = |(key_text, kind): &(&str, Kind)| Specification { key: (*key_text).to_string(), kind: *kind, band: None };
    let mut specifications: Vec<Specification> = own.iter().map(plain).collect();
    match id {
        "M462P" => {
            specifications.push(Specification { key: "sel".into(), kind: Kind::Int { minimum: 1, maximum: PARAMETRIC_BANDS as i32, default: 1 }, band: None });
            for band_number in 1..=PARAMETRIC_BANDS {
                let band = |key_text: &str, kind| Specification { key: key_text.into(), kind, band: Some(band_number) };
                specifications.push(band("on", Kind::Bool(true)));
                specifications.push(band("shape", Kind::Choice(&["bell", "ls", "hs", "notch", "flat"], 0)));
                specifications.push(band("hz", logarithmic(10.0, 22000.0, parametric_band_hertz(band_number))));
                specifications.push(band("gain_db", float(-18.0, 18.0, 0.0)));
                specifications.push(band("q", logarithmic(0.1, 30.0, std::f32::consts::SQRT_2)));
            }
        }
        "M402G" => specifications.extend((1..=GRAPHIC_BANDS).map(|band_number| Specification { key: format!("g{band_number}"), kind: float(-12.0, 12.0, 0.0), band: None })),
        _ => {}
    }
    specifications.extend(COMMON.iter().map(plain));
    specifications
}

impl Specification {
    /// The parameter's id (a band's: "b7_hz"). Why: hosts keep automation and state by it.
    pub fn id(&self) -> String {
        match self.band {
            Some(band_number) => format!("b{band_number}_{}", self.key),
            None => self.key.clone(),
        }
    }

    /// The parameter's unit from the key's ending ("_db" → " decibels").
    pub fn unit(&self) -> &'static str {
        let key = self.key.as_str();
        for (end, unit) in [("_dbtp", " dBTP"), ("_db", " dB"), ("_ms", " ms"), ("_s", " s"), ("_hz", " Hz"), ("_lufs", " LUFS")] {
            if key.ends_with(end) {
                return unit;
            }
        }
        match key {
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
        let key = self.key.as_str();
        let base = match key {
            "insert" => "IN".to_string(),
            "pre_gain_db" => "PRE GAIN".into(),
            "out_db" => "OUT".into(),
            "sel" => "BAND".into(),
            "hz" => "FREQ".into(),
            "tp" => "TRUE PEAK".into(),
            "nr" => "NR".into(),
            "hum60" => "HUM 60".into(),
            _ if key.starts_with('g') && key[1..].parse::<u32>().is_ok() => format!("BAND {}", &key[1..]),
            _ => {
                let mut stripped = key.to_string();
                for end in ["_dbtp", "_db", "_ms", "_s", "_hz", "_lufs"] {
                    if let Some(without) = stripped.strip_suffix(end) {
                        stripped = without.to_string();
                        break;
                    }
                }
                stripped.replace('_', " ").to_uppercase()
            }
        };
        match self.band {
            Some(band_number) => format!("BAND {band_number} {base}"),
            None => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map, Value};

    fn set(insert: &mut wbs_inserts::InsertSlot, key: &str, value: Value) -> Result<(), String> {
        let mut settings = Map::new();
        settings.insert(key.into(), value);
        insert.dsp.set(&settings)
    }

    /// Every parameter's range and default are the DSP's: the ends and the default are taken, past the ends refused.
    #[test]
    fn ranges_are_the_dsps() {
        for id in crate::IDS {
            let mut insert = wbs_inserts::InsertSlot::new(id).unwrap();
            let have = insert.dsp.settings();
            for specification in for_module(id) {
                if specification.band.is_some() || specification.key == "sel" {
                    continue; // the M462P's bands go through "sel" (tested in lib.rs)
                }
                let key = specification.key.as_str();
                assert!(have.get(key).is_some(), "{id}: the DSP has no '{key}'");
                match specification.kind {
                    Kind::Float { minimum, maximum, default, .. } => {
                        for value in [minimum, maximum, default] {
                            set(&mut insert, key, json!(value)).unwrap_or_else(|error| panic!("{id} {key}={value}: {error}"));
                        }
                        let span = (maximum - minimum).max(1.0);
                        assert!(set(&mut insert, key, json!(maximum + span)).is_err(), "{id} {key}: above {maximum} taken");
                        assert!(set(&mut insert, key, json!(minimum - span)).is_err(), "{id} {key}: below {minimum} taken");
                        let dsp_default = have[key].as_f64().unwrap() as f32;
                        assert!((dsp_default - default).abs() < 1e-3, "{id} {key}: default {default}, the DSP's {dsp_default}");
                    }
                    Kind::Int { minimum, maximum, default } => {
                        for value in [minimum, maximum, default] {
                            set(&mut insert, key, json!(value)).unwrap_or_else(|error| panic!("{id} {key}={value}: {error}"));
                        }
                        assert_eq!(have[key].as_f64().unwrap() as i32, default, "{id} {key}: default");
                    }
                    Kind::Bool(default) => assert_eq!(have[key].as_bool(), Some(default), "{id} {key}: default"),
                    Kind::Choice(words, default) => {
                        assert_eq!(have[key].as_str(), Some(words[default]), "{id} {key}: default");
                        for word in words.iter().filter(|word| **word != "import") {
                            set(&mut insert, key, json!(word)).unwrap_or_else(|error| panic!("{id} {key}={word}: {error}"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn ids_are_unique_and_named() {
        for id in crate::IDS {
            let specifications = for_module(id);
            let mut ids: Vec<String> = specifications.iter().map(|specification| specification.id()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), specifications.len(), "{id}: two parameters share an id");
        }
        assert_eq!(for_module("M462P").len(), 1 + 32 * 5 + COMMON.len());
        assert_eq!(Specification { key: "comp_thld_db".into(), kind: Kind::Bool(false), band: None }.name(), "COMP THLD");
        assert_eq!(Specification { key: "hz".into(), kind: Kind::Bool(false), band: Some(7) }.name(), "BAND 7 FREQ");
    }
}
