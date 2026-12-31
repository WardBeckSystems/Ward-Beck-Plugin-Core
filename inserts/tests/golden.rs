// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Golden files: every insert module's DSP (Digital Signal Processing), signal in, response out, compared to the one stored in
//! `tests/golden/<ID>.json` (XTM (Ward-Beck XTM console) #24, "Test depth").
//!
//! Each module runs two cases: its defaults, and a working setting (the equalisers with their bands up and down, the
//! filters in, the effects on; see `worked`). Each case is given two signals, at 48 kilohertz, stereo, in 256-frame
//! blocks, the way a host gives them:
//!   - an impulse (0.5 on both channels at sample 0, 16384 frames): its first 64 samples, its magnitude at 31 third-
//!     octave frequencies (20 hertz … 20 kilohertz), its energy, the energy of its last quarter (the tail) and the time centre
//!     of its energy (when it arrives: a delay's time);
//!   - a 1 kilohertz sine stepped from -60 to 0 decibels relative to full scale in 6 decibels steps of 0.25 s: the output level of each step once settled
//!     (its last 0.1 s), left and right (the dynamics modules' curve).
//!
//! Passes when each value is within its tolerance of the stored one (samples 1e-4, levels 0.1 decibels, times 0.1 milliseconds, anything under
//! -120 decibels counted as -120). A module must also give the same answer twice: one that does not is reported.
//!
//! A change to a module's sound is meant to fail here. When it is meant, write the files again and commit them with
//! the change:  WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test golden
//! A missing file fails (write it with the line above).

use serde_json::{json, Map, Value};
use std::path::PathBuf;
use wbs_inserts::{InsertSlot, MODULES};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const IMPULSE_FRAMES: usize = 16_384;
const FLOOR_DECIBELS: f64 = -120.0;
const SAMPLE_TOLERANCE: f64 = 1e-4;
const DECIBEL_TOLERANCE: f64 = 0.1;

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
        "M406K" => json!({"sens_db": 24.0, "comp_l": 4, "output_db": 6.0}),
        "M467" => json!({"thld_db": -30.0}),
        "M466L" => json!({"lim_thld_db": 0.0}),
        "M466D" => json!({"comp_thld_db": -20.0, "slope": 8.0}),
        "M466S" => json!({"hum": true}),
        "RBX30" => json!({"mix": 60.0}),
        "REMT" => json!({"mix": 60.0}),
        "M465M" | "M465T" => json!({"rt": 1.0}),
        "DLY-1K" => json!({"ms": 10.0}),
        "RMA-404" => json!({"hum": true, "crosstalk": true}),
        "SONIC" => json!({"magic": 0.5}),
        "AEC-1" => json!({"suppress_db": 30.0, "tail_ms": 50.0}),
        "M417" => json!({"ratio": 1.0, "response_s": 1.0, "ref_db": -60.0}),
        "M401F" => json!({"fixed": [[1000.0, 12.0], [4000.0, 9.0]]}),
        "M406L" => json!({"target_lufs": -18.0, "rise_s": 1.0, "fall_s": 1.0, "gate_lufs": -70.0}),
        "M425" => json!({"sel": 2, "gain_db": -6.0, "invert": true}),
        "M468S" => json!({"route": [[1], []]}),
        "M423" => json!({"ms1": 2.5104, "ms2": 7.0, "level2_db": -6.0}),
        "M464V" => json!({"type": "lp", "family": "bes", "slope": 36, "hz": 2000.0}),
        "CTC-1" => json!({"depth": 100.0, "spkr_m": 1.0, "dist_m": 1.5}),
        "M462P" => json!({"sel": 9, "gain_db": 6.0, "q": 2.0, "bands": [{"shape": "ls", "gain_db": 4.0}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {"shape": "notch", "q": 8.0}, {}, {}, {}, {}, {}, {}, {}, {"shape": "flat", "q": 0.7, "gain_db": -5.0}]}),
        "M462N" | "M462D" => json!({"high_step": 8, "low_step": 2, "presence_frequency": 3000.0, "presence_level": 6.0, "hum_reject": true}),
        "M462S" => json!({"high_step": 1, "low_step": 9, "presence_step": 2, "presence_high": true}),
        "M462T" => json!({"high_step": 8, "middle_step": 3, "low_step": 9, "middle_low": true}),
        "M402G" => json!({"g1": 6.0, "g10": -6.0, "g18": 4.0, "g24": -3.0, "g31": 3.0}),
        "M404F" => json!({"type": "hp", "hz": 120.0, "taps": 1023}),
        "M418" => json!({"ways": 3, "f1": 300.0, "f2": 3000.0, "g2": -3.0, "d3": 1.0}),
        "M426" => json!({"semitones": 12.0, "formant": true, "mix": 50.0}),
        "M466X" => json!({"bands": 5, "threshold_1_db": -24.0, "threshold_3_db": -30.0, "makeup_3_db": 6.0, "bypass_5": true, "ceiling_dbtp": -3.0}),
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

fn decibels(linear: f64) -> f64 {
    if linear > 0.0 {
        (20.0 * linear.log10()).max(FLOOR_DECIBELS)
    } else {
        FLOOR_DECIBELS
    }
}
fn round_to_6_places(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}
fn round_to_3_places(value: f64) -> f64 {
    (value * 1e3).round() / 1e3
}

/// Run `input` (planar, 2 channels) through a fresh insert of `id` with `settings`, in host-sized blocks.
fn run(id: &str, settings: &Value, input: &[Vec<f32>; 2]) -> [Vec<f32>; 2] {
    let mut insert = InsertSlot::new(id).expect("module");
    if let Some(object) = settings.as_object() {
        if !object.is_empty() {
            insert.dsp.set(object).unwrap_or_else(|error| panic!("{id}: the working setting {settings} is refused: {error}"));
        }
    }
    let mut output = input.clone();
    let frame_count = output[0].len();
    let mut start = 0;
    while start < frame_count {
        let end = (start + BLOCK).min(frame_count);
        let (left, right) = output.split_at_mut(1);
        let mut channels: [&mut [f32]; 2] = [&mut left[0][start..end], &mut right[0][start..end]];
        if id == "AEC-1" || id == "M417" {
            // the echo canceller cancels only against its KEY: keyed from its own input (the whole signal is echo)
            let key = [input[0][start..end].to_vec(), input[1][start..end].to_vec()];
            insert.dsp.process_keyed(RATE, &mut channels, &[&key[0], &key[1]]);
        } else {
            insert.dsp.process(RATE, &mut channels);
        }
        start = end;
    }
    output
}

/// |H(f)| of `h` at `f`, by a single-frequency DFT (Discrete Fourier Transform), against the impulse's own height.
fn magnitude(response: &[f32], frequency_hertz: f64, height: f64) -> f64 {
    let (mut real, mut imaginary) = (0.0f64, 0.0f64);
    for (sample_index, &sample) in response.iter().enumerate() {
        let angle = 2.0 * std::f64::consts::PI * frequency_hertz * sample_index as f64 / RATE as f64;
        real += sample as f64 * angle.cos();
        imaginary -= sample as f64 * angle.sin();
    }
    (real * real + imaginary * imaginary).sqrt() / height
}

/// When the response arrives: the time centre of its energy (a delay or a reverb's time, which the bands do not show).
fn centre_milliseconds(response: &[f32]) -> f64 {
    let (mut total_energy, mut time_weighted_energy) = (0.0f64, 0.0f64);
    for (sample_index, &sample) in response.iter().enumerate() {
        let power = (sample as f64) * (sample as f64);
        total_energy += power;
        time_weighted_energy += power * sample_index as f64;
    }
    if total_energy > 0.0 { 1000.0 * time_weighted_energy / total_energy / RATE as f64 } else { 0.0 }
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&sample| (sample as f64) * (sample as f64)).sum::<f64>().sqrt()
}

const THIRD_OCTAVES: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0,
    1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];

fn impulse_case(id: &str, settings: &Value) -> Value {
    let height = 0.5f32;
    let mut impulse = vec![0.0f32; IMPULSE_FRAMES];
    impulse[0] = height;
    let output = run(id, settings, &[impulse.clone(), impulse]);
    let mut object = Map::new();
    for (channel, name) in [(0usize, "left"), (1, "right")] {
        let response = &output[channel];
        object.insert(
            name.into(),
            json!({
                "first": response[..64].iter().map(|&sample| round_to_6_places(sample as f64)).collect::<Vec<_>>(),
                "bands_db": THIRD_OCTAVES.iter().map(|&frequency_hertz| round_to_3_places(decibels(magnitude(response, frequency_hertz, height as f64)))).collect::<Vec<_>>(),
                "energy_db": round_to_3_places(decibels(energy(response) / height as f64)),
                "tail_db": round_to_3_places(decibels(energy(&response[3 * IMPULSE_FRAMES / 4..]) / height as f64)),
                "centre_ms": round_to_3_places(centre_milliseconds(response)),
            }),
        );
    }
    Value::Object(object)
}

fn steps_case(id: &str, settings: &Value) -> Value {
    let step = RATE as usize / 4;
    let levels: Vec<f64> = (0..=10).map(|step_index| -60.0 + 6.0 * step_index as f64).collect();
    let mut signal = Vec::with_capacity(step * levels.len());
    for (step_index, &level_decibels) in levels.iter().enumerate() {
        let amplitude = 10f64.powf(level_decibels / 20.0);
        for sample_in_step in 0..step {
            let sample_index = step_index * step + sample_in_step;
            signal.push((amplitude * (2.0 * std::f64::consts::PI * 1000.0 * sample_index as f64 / RATE as f64).sin()) as f32);
        }
    }
    let output = run(id, settings, &[signal.clone(), signal]);
    let settled = RATE as usize / 10;
    let rms = |samples: &[f32]| decibels((samples.iter().map(|&sample| (sample as f64) * (sample as f64)).sum::<f64>() / samples.len() as f64).sqrt() * std::f64::consts::SQRT_2);
    Value::Array(
        levels
            .iter()
            .enumerate()
            .map(|(step_index, &level_decibels)| {
                let (start, end) = ((step_index + 1) * step - settled, (step_index + 1) * step);
                json!([level_decibels, round_to_3_places(rms(&output[0][start..end])), round_to_3_places(rms(&output[1][start..end]))])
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

/// Every difference between `got` and `want` beyond the tolerances, as "path: got versus want".
fn compare(path: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(got_values), Value::Object(want_values)) => {
            for (key, want_value) in want_values {
                match got_values.get(key) {
                    Some(got_value) => compare(&format!("{path}.{key}"), got_value, want_value, out),
                    None => out.push(format!("{path}.{key}: missing")),
                }
            }
            for key in got_values.keys().filter(|key| !want_values.contains_key(*key)) {
                out.push(format!("{path}.{key}: not in the golden file"));
            }
        }
        (Value::Array(got_values), Value::Array(want_values)) => {
            if got_values.len() != want_values.len() {
                out.push(format!("{path}: {} values vs {}", got_values.len(), want_values.len()));
                return;
            }
            for (index, (got_value, want_value)) in got_values.iter().zip(want_values).enumerate() {
                compare(&format!("{path}[{index}]"), got_value, want_value, out);
            }
        }
        (Value::Number(got_values), Value::Number(want_values)) => {
            let (got_values, want_values) = (got_values.as_f64().unwrap_or(f64::NAN), want_values.as_f64().unwrap_or(f64::NAN));
            let tolerance = if path.contains(".first") { SAMPLE_TOLERANCE } else { DECIBEL_TOLERANCE };
            if !((got_values - want_values).abs() <= tolerance) {
                out.push(format!("{path}: {got_values} vs {want_values}"));
            }
        }
        _ => {
            if got != want {
                out.push(format!("{path}: {got} vs {want}"));
            }
        }
    }
}

fn golden_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

#[test]
fn every_module_matches_its_golden_file() {
    let bless = std::env::var("WBS_GOLDEN_BLESS").map(|value| value == "1").unwrap_or(false);
    let directory = golden_directory();
    if bless {
        std::fs::create_dir_all(&directory).unwrap();
    }
    let mut failures = Vec::new();
    for module in MODULES {
        let got = module_report(module.id);
        // the same answer twice: a DSP that does not give it cannot have a golden file
        let again = module_report(module.id);
        let mut drift = Vec::new();
        compare(module.id, &again, &got, &mut drift);
        if !drift.is_empty() {
            failures.push(format!("{}: not the same twice ({} values, first {})", module.id, drift.len(), drift[0]));
            continue;
        }
        let file = directory.join(format!("{}.json", module.id));
        if bless {
            std::fs::write(&file, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            failures.push(format!("{}: no golden file {} (WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test golden)", module.id, file.display()));
            continue;
        };
        let want: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let mut diffs = Vec::new();
        compare(module.id, &got, &want, &mut diffs);
        if !diffs.is_empty() {
            let shown: Vec<&String> = diffs.iter().take(6).collect();
            failures.push(format!("{}: {} value(s) off: {:?}{}", module.id, diffs.len(), shown, if diffs.len() > 6 { " …" } else { "" }));
        }
    }
    assert!(failures.is_empty(), "golden files:\n  {}", failures.join("\n  "));
}

/// The working settings do something: each module's worked case differs from its defaults somewhere (else the
/// case tests nothing the defaults do not).
#[test]
fn every_working_setting_changes_the_sound() {
    let mut same = Vec::new();
    for module in MODULES {
        // the analysers (category ANALYZERS: the CM-14, CM-15) pass the audio untouched whatever their setting; their
        // golden files hold exactly that
        if module.category == "ANALYZERS" {
            continue;
        }
        let defaults = json!({"i": impulse_case(module.id, &json!({})), "s": steps_case(module.id, &json!({}))});
        let worked_response = json!({"i": impulse_case(module.id, &worked(module.id)), "s": steps_case(module.id, &worked(module.id))});
        let mut diffs = Vec::new();
        compare(module.id, &worked_response, &defaults, &mut diffs);
        if diffs.is_empty() {
            same.push(module.id);
        }
    }
    assert!(same.is_empty(), "working settings that change nothing: {same:?}");
}
