// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The FFT's golden output (GPU audit 3.4, Plugin-Core #1): the M466S and the M705E (id AEC-1), the two inserts built on an FFT,
//! given a fixed 2 s stereo input at 48 kHz in 256-frame blocks, must give every output sample within 1e-4 (max abs
//! difference) of the one stored in `tests/golden/fft/<ID>.f32` (planar, little-endian f32: left then right).
//!
//! The stored files were recorded with the radix-2 FFT the modules had before rustfft (2026-12-13), so swapping the FFT
//! is proved not to change the sound. A change to either module's sound is meant to fail here; when it is meant,
//! write the files again and commit them with the change:  WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test fft_golden

use serde_json::{json, Value};
use std::path::PathBuf;
use wbs_inserts::Insert;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const FRAMES: usize = 2 * RATE as usize;
const TOL: f32 = 1e-4;

/// A fixed white noise, -1 … 1 (an LCG: the same on every machine).
fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        })
        .collect()
}

/// A talker: three partials, syllables of about 4 Hz.
fn talker(n: usize, f0: f32) -> Vec<f32> {
    let w = 2.0 * std::f32::consts::PI / RATE as f32;
    (0..n)
        .map(|i| {
            let t = i as f32;
            let env = (0.5 - 0.5 * (w * 4.0 * t).cos()).powi(2);
            env * (0.25 * (w * f0 * t).sin() + 0.12 * (w * 2.0 * f0 * t).sin() + 0.06 * (w * 3.3 * f0 * t).sin())
        })
        .collect()
}

/// A small room: the direct sound late 40 samples, two reflections, a little low-passed.
fn room(x: &[f32]) -> Vec<f32> {
    let mut y = vec![0.0f32; x.len()];
    let mut lp = 0.0f32;
    for i in 0..x.len() {
        let tap = |d: usize| if i >= d { x[i - d] } else { 0.0 };
        let v = 0.6 * tap(40) + 0.3 * tap(611) - 0.15 * tap(2903);
        lp += 0.5 * (v - lp);
        y[i] = lp;
    }
    y
}

/// The inputs: (program left, right; KEY left, right).
fn inputs(id: &str) -> ([Vec<f32>; 2], [Vec<f32>; 2]) {
    match id {
        // hiss under a talker, with 50 Hz hum (HUM in): the profile adapts, the gains work
        "M466S" => {
            let hum = |i: usize| 0.05 * (2.0 * std::f32::consts::PI * 50.0 * i as f32 / RATE as f32).sin();
            let l: Vec<f32> = noise(FRAMES, 1).iter().zip(talker(FRAMES, 220.0)).enumerate().map(|(i, (n, t))| 0.02 * n + t + hum(i)).collect();
            let r: Vec<f32> = noise(FRAMES, 2).iter().zip(talker(FRAMES, 180.0)).enumerate().map(|(i, (n, t))| 0.02 * n + t + hum(i)).collect();
            ([l, r], [vec![], vec![]])
        }
        // the far end (noise) in a room on both microphones; a talker in the room the second second
        "AEC-1" => {
            let far = [noise(FRAMES, 3).iter().map(|v| 0.3 * v).collect::<Vec<f32>>(), noise(FRAMES, 4).iter().map(|v| 0.3 * v).collect()];
            let sum: Vec<f32> = far[0].iter().zip(&far[1]).map(|(a, b)| 0.5 * (a + b)).collect();
            let echo = room(&sum);
            let near = talker(FRAMES, 200.0);
            let mic = |g: f32| -> Vec<f32> { echo.iter().zip(&near).enumerate().map(|(i, (e, t))| g * e + if i >= RATE as usize { *t } else { 0.0 }).collect() };
            ([mic(1.0), mic(0.8)], far)
        }
        _ => unreachable!(),
    }
}

fn settings(id: &str) -> Value {
    match id {
        "M466S" => json!({"hum": true}),
        "AEC-1" => json!({"suppress_db": 12.0, "tail_ms": 100.0}),
        _ => json!({}),
    }
}

fn run(id: &str) -> [Vec<f32>; 2] {
    let (mut out, key) = inputs(id);
    let mut ins = Insert::new(id).expect("module");
    ins.dsp.set(settings(id).as_object().unwrap()).expect("settings");
    let mut i = 0;
    while i < FRAMES {
        let end = (i + BLOCK).min(FRAMES);
        let (l, r) = out.split_at_mut(1);
        let mut chans: [&mut [f32]; 2] = [&mut l[0][i..end], &mut r[0][i..end]];
        if key[0].is_empty() {
            ins.dsp.process(RATE, &mut chans);
        } else {
            ins.dsp.process_keyed(RATE, &mut chans, &[&key[0][i..end], &key[1][i..end]]);
        }
        i = end;
    }
    out
}

fn file(id: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/fft").join(format!("{id}.f32"))
}

fn check(id: &str) {
    let out = run(id);
    let path = file(id);
    if std::env::var_os("WBS_GOLDEN_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = out.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(&path, bytes).unwrap();
        eprintln!("{id}: wrote {}", path.display());
        return;
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{id}: no {} (WBS_GOLDEN_BLESS=1 writes it)", path.display()));
    let gold: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert_eq!(gold.len(), 2 * FRAMES, "{id}: the stored file is the wrong length");
    let (mut max, mut at) = (0f32, 0usize);
    for (i, (a, b)) in out.iter().flatten().zip(&gold).enumerate() {
        let d = (a - b).abs();
        assert!(d.is_finite(), "{id}: sample {i} is not finite");
        if d > max {
            (max, at) = (d, i);
        }
    }
    let energy: f32 = out.iter().flatten().map(|v| v * v).sum();
    eprintln!("{id}: max abs difference {max:e} (sample {at}), output energy {energy}");
    assert!(energy > 1.0, "{id}: the output is silent");
    assert!(max <= TOL, "{id}: max abs difference {max:e} at sample {at} > {TOL:e}");
}

#[test]
fn m466s_output_unchanged() {
    check("M466S");
}

#[test]
fn aec1_output_unchanged() {
    check("AEC-1");
}
