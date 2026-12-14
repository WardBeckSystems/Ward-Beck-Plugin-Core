// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Golden files: every insert module's DSP, signal in, response out, compared to the one stored in
//! `tests/golden/<ID>.json` (XTM #24, "Test depth").
//!
//! Each module runs two cases: its defaults, and a working setting (the EQs with their bands up and down, the
//! filters in, the effects on; see `worked`). Each case is given two signals, at 48 kHz, stereo, in 256-frame
//! blocks, the way a host gives them:
//!   - an impulse (0.5 on both channels at sample 0, 16384 frames): its first 64 samples, its magnitude at 31 third-
//!     octave frequencies (20 Hz … 20 kHz), its energy, the energy of its last quarter (the tail) and the time centre
//!     of its energy (when it arrives: a delay's time);
//!   - a 1 kHz sine stepped from -60 to 0 dBFS in 6 dB steps of 0.25 s: the output level of each step once settled
//!     (its last 0.1 s), left and right (the dynamics modules' curve).
//!
//! Passes when each value is within its tolerance of the stored one (samples 1e-4, levels 0.1 dB, times 0.1 ms, anything under
//! -120 dB counted as -120). A module must also give the same answer twice: one that does not is reported.
//!
//! A change to a module's sound is meant to fail here. When it is meant, write the files again and commit them with
//! the change:  WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test golden
//! A missing file fails (write it with the line above).

use serde_json::{json, Map, Value};
use std::path::PathBuf;
use wbs_inserts::{Insert, MODULES};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const IMPULSE_FRAMES: usize = 16_384;
const FLOOR_DB: f64 = -120.0;
const TOL_SAMPLE: f64 = 1e-4;
const TOL_DB: f64 = 0.1;

/// The working setting of each module: one that makes its DSP do something at every band it has.
fn worked(id: &str) -> Value {
    match id {
        "M404" => json!({"lf": 3, "hf": 3}),
        "M464" => json!({"lf_in": true, "hf_in": true}),
        "M402B" => json!({"lf": 8, "pres": 7, "hf": 2}),
        "M462" => json!({"lf_gain_db": 6.0, "mf_gain_db": -6.0, "hf_gain_db": 4.0}),
        "M462A" => json!({"lf_gain_db": 6.0, "mid_gain_db": -6.0, "hf_gain_db": 4.0}),
        "M462B" => json!({"lf_gain_db": 6.0, "lmf_gain_db": -4.0, "hmf_gain_db": 5.0, "hf_gain_db": -3.0}),
        "M466" | "M466C" => json!({"comp_thld_db": -20.0, "slope": 4.0}),
        "M406B" => json!({"slope": 3, "threshold": 8}),
        "M467" => json!({"thld_db": -30.0}),
        "M466L" => json!({"lim_thld_db": 0.0}),
        "M466D" => json!({"comp_thld_db": -20.0, "slope": 8.0}),
        "M466S" => json!({"hum": true}),
        "RBX30" => json!({"mix": 60.0}),
        "REMT" => json!({"mix": 60.0}),
        "DLY-1K" => json!({"ms": 10.0}),
        "RMA-404" => json!({"hum": true, "crosstalk": true}),
        "SONIC" => json!({"magic": 0.5}),
        "AEC-1" => json!({"suppress_db": 30.0, "tail_ms": 50.0}),
        "M417" => json!({"ratio": 1.0, "response_s": 1.0, "ref_db": -60.0}),
        "M401F" => json!({"fixed": [[1000.0, 12.0], [4000.0, 9.0]]}),
        "M466P" => json!({"ceiling_dbtp": -6.0, "lookahead_ms": 2.0, "drive_db": 6.0}),
        "M406L" => json!({"target_lufs": -18.0, "rise_s": 1.0, "fall_s": 1.0, "gate_lufs": -70.0}),
        "M425" => json!({"sel": 2, "gain_db": -6.0, "invert": true}),
        "M807" => json!({"time_s": 0.25, "target_db": -24.0, "shape": "s", "go": true}),
        "M423" => json!({"ms1": 2.5104, "ms2": 7.0, "level2_db": -6.0}),
        "M464V" => json!({"type": "lp", "family": "bes", "slope": 36, "hz": 2000.0}),
        "CTC-1" => json!({"depth": 100.0, "spkr_m": 1.0, "dist_m": 1.5}),
        "M462P" => json!({"sel": 9, "gain_db": 6.0, "q": 2.0, "bands": [{"shape": "ls", "gain_db": 4.0}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {"shape": "notch", "q": 8.0}, {}, {}, {}, {}, {}, {}, {}, {"shape": "flat", "q": 0.7, "gain_db": -5.0}]}),
        "M402G" => json!({"g1": 6.0, "g10": -6.0, "g18": 4.0, "g24": -3.0, "g31": 3.0}),
        "M404F" => json!({"type": "hp", "hz": 120.0, "taps": 1023}),
        "M418" => json!({"ways": 3, "f1": 300.0, "f2": 3000.0, "g2": -3.0, "d3": 1.0}),
        "M426" => json!({"semitones": 12.0, "formant": true, "mix": 50.0}),
        "M467E" => json!({"thld_db": -30.0, "ratio": 2.0, "range_db": 40.0}),
        "M466R" => json!({"thld_db": -20.0, "window_s": 0.1, "release_s": 0.5}),
        "M465E" => json!({"tap1_ms": 5.0, "tap2_ms": 11.0, "tap2_db": -6.0, "tap3_ms": 17.0, "tap4_ms": 23.0, "feedback_pct": 50.0, "mix_pct": 50.0}),
        "M427" => json!({"delay_ms": 0.5, "depth_ms": 2.0, "rate_hz": 2.0, "feedback_pct": 50.0}),
        "M428" => json!({"shift_hz": 100.0}),
        "CM-14" => json!({"octave": true, "avg": 0, "weight": 1}),
        "CM-15" => json!({"avg_s": 1.0}),
        _ => json!({}),
    }
}

fn db(x: f64) -> f64 {
    if x > 0.0 {
        (20.0 * x.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}
fn r6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}
fn r3(x: f64) -> f64 {
    (x * 1e3).round() / 1e3
}

/// Run `input` (planar, 2 channels) through a fresh insert of `id` with `settings`, in host-sized blocks.
fn run(id: &str, settings: &Value, input: &[Vec<f32>; 2]) -> [Vec<f32>; 2] {
    let mut ins = Insert::new(id).expect("module");
    if let Some(m) = settings.as_object() {
        if !m.is_empty() {
            ins.dsp.set(m).unwrap_or_else(|e| panic!("{id}: the working setting {settings} is refused: {e}"));
        }
    }
    let mut out = input.clone();
    let n = out[0].len();
    let mut i = 0;
    while i < n {
        let end = (i + BLOCK).min(n);
        let (l, r) = out.split_at_mut(1);
        let mut chans: [&mut [f32]; 2] = [&mut l[0][i..end], &mut r[0][i..end]];
        if id == "AEC-1" || id == "M417" {
            // the echo canceller cancels only against its KEY: keyed from its own input (the whole signal is echo)
            let key = [input[0][i..end].to_vec(), input[1][i..end].to_vec()];
            ins.dsp.process_keyed(RATE, &mut chans, &[&key[0], &key[1]]);
        } else {
            ins.dsp.process(RATE, &mut chans);
        }
        i = end;
    }
    out
}

/// |H(f)| of `h` at `f`, by a single-frequency DFT, against the impulse's own height.
fn magnitude(h: &[f32], f: f64, height: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (k, &x) in h.iter().enumerate() {
        let w = 2.0 * std::f64::consts::PI * f * k as f64 / RATE as f64;
        re += x as f64 * w.cos();
        im -= x as f64 * w.sin();
    }
    (re * re + im * im).sqrt() / height
}

/// When the response arrives: the time centre of its energy (a delay or a reverb's time, which the bands do not show).
fn centre_ms(h: &[f32]) -> f64 {
    let (mut e, mut te) = (0.0f64, 0.0f64);
    for (k, &x) in h.iter().enumerate() {
        let p = (x as f64) * (x as f64);
        e += p;
        te += p * k as f64;
    }
    if e > 0.0 { 1000.0 * te / e / RATE as f64 } else { 0.0 }
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>().sqrt()
}

const THIRD_OCTAVES: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0,
    1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];

fn impulse_case(id: &str, settings: &Value) -> Value {
    let height = 0.5f32;
    let mut x = vec![0.0f32; IMPULSE_FRAMES];
    x[0] = height;
    let y = run(id, settings, &[x.clone(), x]);
    let mut o = Map::new();
    for (c, name) in [(0usize, "left"), (1, "right")] {
        let h = &y[c];
        o.insert(
            name.into(),
            json!({
                "first": h[..64].iter().map(|&v| r6(v as f64)).collect::<Vec<_>>(),
                "bands_db": THIRD_OCTAVES.iter().map(|&f| r3(db(magnitude(h, f, height as f64)))).collect::<Vec<_>>(),
                "energy_db": r3(db(energy(h) / height as f64)),
                "tail_db": r3(db(energy(&h[3 * IMPULSE_FRAMES / 4..]) / height as f64)),
                "centre_ms": r3(centre_ms(h)),
            }),
        );
    }
    Value::Object(o)
}

fn steps_case(id: &str, settings: &Value) -> Value {
    let step = RATE as usize / 4;
    let levels: Vec<f64> = (0..=10).map(|k| -60.0 + 6.0 * k as f64).collect();
    let mut x = Vec::with_capacity(step * levels.len());
    for (k, &l) in levels.iter().enumerate() {
        let a = 10f64.powf(l / 20.0);
        for i in 0..step {
            let n = k * step + i;
            x.push((a * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / RATE as f64).sin()) as f32);
        }
    }
    let y = run(id, settings, &[x.clone(), x]);
    let settled = RATE as usize / 10;
    let rms = |v: &[f32]| db((v.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>() / v.len() as f64).sqrt() * std::f64::consts::SQRT_2);
    Value::Array(
        levels
            .iter()
            .enumerate()
            .map(|(k, &l)| {
                let (a, b) = ((k + 1) * step - settled, (k + 1) * step);
                json!([l, r3(rms(&y[0][a..b])), r3(rms(&y[1][a..b]))])
            })
            .collect(),
    )
}

fn module_report(id: &str) -> Value {
    let mut cases = Map::new();
    for (name, settings) in [("defaults", json!({})), ("worked", worked(id))] {
        cases.insert(name.into(), json!({"settings": settings, "impulse": impulse_case(id, &settings), "steps": steps_case(id, &settings)}));
    }
    json!({"module": id, "rate": RATE, "block": BLOCK, "cases": cases})
}

/// Every difference between `got` and `want` beyond the tolerances, as "path: got vs want".
fn compare(path: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for (k, wv) in w {
                match g.get(k) {
                    Some(gv) => compare(&format!("{path}.{k}"), gv, wv, out),
                    None => out.push(format!("{path}.{k}: missing")),
                }
            }
            for k in g.keys().filter(|k| !w.contains_key(*k)) {
                out.push(format!("{path}.{k}: not in the golden file"));
            }
        }
        (Value::Array(g), Value::Array(w)) => {
            if g.len() != w.len() {
                out.push(format!("{path}: {} values vs {}", g.len(), w.len()));
                return;
            }
            for (i, (gv, wv)) in g.iter().zip(w).enumerate() {
                compare(&format!("{path}[{i}]"), gv, wv, out);
            }
        }
        (Value::Number(g), Value::Number(w)) => {
            let (g, w) = (g.as_f64().unwrap_or(f64::NAN), w.as_f64().unwrap_or(f64::NAN));
            let tol = if path.contains(".first") { TOL_SAMPLE } else { TOL_DB };
            if !((g - w).abs() <= tol) {
                out.push(format!("{path}: {g} vs {w}"));
            }
        }
        _ => {
            if got != want {
                out.push(format!("{path}: {got} vs {want}"));
            }
        }
    }
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

#[test]
fn every_module_matches_its_golden_file() {
    let bless = std::env::var("WBS_GOLDEN_BLESS").map(|v| v == "1").unwrap_or(false);
    let dir = golden_dir();
    if bless {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let mut failures = Vec::new();
    for m in MODULES {
        let got = module_report(m.id);
        // the same answer twice: a DSP that does not give it cannot have a golden file
        let again = module_report(m.id);
        let mut drift = Vec::new();
        compare(m.id, &again, &got, &mut drift);
        if !drift.is_empty() {
            failures.push(format!("{}: not the same twice ({} values, first {})", m.id, drift.len(), drift[0]));
            continue;
        }
        let file = dir.join(format!("{}.json", m.id));
        if bless {
            std::fs::write(&file, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            failures.push(format!("{}: no golden file {} (WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test golden)", m.id, file.display()));
            continue;
        };
        let want: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let mut diffs = Vec::new();
        compare(m.id, &got, &want, &mut diffs);
        if !diffs.is_empty() {
            let shown: Vec<&String> = diffs.iter().take(6).collect();
            failures.push(format!("{}: {} value(s) off: {:?}{}", m.id, diffs.len(), shown, if diffs.len() > 6 { " …" } else { "" }));
        }
    }
    assert!(failures.is_empty(), "golden files:\n  {}", failures.join("\n  "));
}

/// The working settings do something: each module's worked case differs from its defaults somewhere (else the
/// case tests nothing the defaults do not).
#[test]
fn every_working_setting_changes_the_sound() {
    let mut same = Vec::new();
    for m in MODULES {
        // the analysers (category ANALYZERS: the CM-14, CM-15) pass the audio untouched whatever their setting; their
        // golden files hold exactly that
        if m.category == "ANALYZERS" {
            continue;
        }
        let d = json!({"i": impulse_case(m.id, &json!({})), "s": steps_case(m.id, &json!({}))});
        let w = json!({"i": impulse_case(m.id, &worked(m.id)), "s": steps_case(m.id, &worked(m.id))});
        let mut diffs = Vec::new();
        compare(m.id, &w, &d, &mut diffs);
        if diffs.is_empty() {
            same.push(m.id);
        }
    }
    assert!(same.is_empty(), "working settings that change nothing: {same:?}");
}
