// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The FFT (Fast Fourier Transform)'s golden output (GPU (Graphics Processing Unit) audit 3.4, Plugin-Core #1): the M466S and the M705E (id AEC-1), the two inserts built on an FFT,
//! given a fixed 2 s stereo input at 48 kilohertz in 256-frame blocks, must give every output sample within 1e-4 (largest absolute
//! difference) of the one stored in `tests/golden/fft/<ID>.f32` (planar, little-endian f32: left then right).
//!
//! The stored files were recorded with the radix-2 FFT the modules had before rustfft (2026-12-13), so swapping the FFT
//! is proved not to change the sound. A change to either module's sound is meant to fail here; when it is meant,
//! write the files again and commit them with the change:  WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test fft_golden

use serde_json::{json, Value};
use std::path::PathBuf;
use wbs_inserts::InsertSlot;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const FRAMES: usize = 2 * RATE as usize;
const TOLERANCE: f32 = 1e-4;

/// A fixed white noise, -1 … 1 (an LCG: the same on every machine).
fn noise(sample_count: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    (0..sample_count)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        })
        .collect()
}

/// A talker: three partials, syllables of about 4 hertz.
fn talker(sample_count: usize, fundamental_hertz: f32) -> Vec<f32> {
    let radians_per_sample = 2.0 * std::f32::consts::PI / RATE as f32;
    (0..sample_count)
        .map(|sample_index| {
            let time = sample_index as f32;
            let envelope = (0.5 - 0.5 * (radians_per_sample * 4.0 * time).cos()).powi(2);
            envelope * (0.25 * (radians_per_sample * fundamental_hertz * time).sin() + 0.12 * (radians_per_sample * 2.0 * fundamental_hertz * time).sin() + 0.06 * (radians_per_sample * 3.3 * fundamental_hertz * time).sin())
        })
        .collect()
}

/// A small room: the direct sound late 40 samples, two reflections, a little low-passed.
fn room(dry: &[f32]) -> Vec<f32> {
    let mut wet = vec![0.0f32; dry.len()];
    let mut low_pass = 0.0f32;
    for sample_index in 0..dry.len() {
        let tap = |delay: usize| if sample_index >= delay { dry[sample_index - delay] } else { 0.0 };
        let direct = 0.6 * tap(40) + 0.3 * tap(611) - 0.15 * tap(2903);
        low_pass += 0.5 * (direct - low_pass);
        wet[sample_index] = low_pass;
    }
    wet
}

/// The inputs: (program left, right; KEY left, right).
fn inputs(id: &str) -> ([Vec<f32>; 2], [Vec<f32>; 2]) {
    match id {
        // hiss under a talker, with 50 hertz hum (HUM in): the profile adapts, the gains work
        "M466S" => {
            let hum = |sample_index: usize| 0.05 * (2.0 * std::f32::consts::PI * 50.0 * sample_index as f32 / RATE as f32).sin();
            let left: Vec<f32> = noise(FRAMES, 1).iter().zip(talker(FRAMES, 220.0)).enumerate().map(|(sample_index, (noise_sample, talker_sample))| 0.02 * noise_sample + talker_sample + hum(sample_index)).collect();
            let right: Vec<f32> = noise(FRAMES, 2).iter().zip(talker(FRAMES, 180.0)).enumerate().map(|(sample_index, (noise_sample, talker_sample))| 0.02 * noise_sample + talker_sample + hum(sample_index)).collect();
            ([left, right], [vec![], vec![]])
        }
        // the far end (noise) in a room on both microphones; a talker in the room the second second
        "AEC-1" => {
            let far = [noise(FRAMES, 3).iter().map(|sample| 0.3 * sample).collect::<Vec<f32>>(), noise(FRAMES, 4).iter().map(|sample| 0.3 * sample).collect()];
            let sum: Vec<f32> = far[0].iter().zip(&far[1]).map(|(left_sample, right_sample)| 0.5 * (left_sample + right_sample)).collect();
            let echo = room(&sum);
            let near = talker(FRAMES, 200.0);
            let microphone = |gain: f32| -> Vec<f32> { echo.iter().zip(&near).enumerate().map(|(sample_index, (echo_sample, talker_sample))| gain * echo_sample + if sample_index >= RATE as usize { *talker_sample } else { 0.0 }).collect() };
            ([microphone(1.0), microphone(0.8)], far)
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
    let (mut output, key) = inputs(id);
    let mut insert = InsertSlot::new(id).expect("module");
    insert.dsp.set(settings(id).as_object().unwrap()).expect("settings");
    let mut start = 0;
    while start < FRAMES {
        let end = (start + BLOCK).min(FRAMES);
        let (left, right) = output.split_at_mut(1);
        let mut channels: [&mut [f32]; 2] = [&mut left[0][start..end], &mut right[0][start..end]];
        if key[0].is_empty() {
            insert.dsp.process(RATE, &mut channels);
        } else {
            insert.dsp.process_keyed(RATE, &mut channels, &[&key[0][start..end], &key[1][start..end]]);
        }
        start = end;
    }
    output
}

fn file(id: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/fft").join(format!("{id}.f32"))
}

fn check(id: &str) {
    let output = run(id);
    let path = file(id);
    if std::env::var_os("WBS_GOLDEN_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = output.iter().flatten().flat_map(|sample| sample.to_le_bytes()).collect();
        std::fs::write(&path, bytes).unwrap();
        eprintln!("{id}: wrote {}", path.display());
        return;
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{id}: no {} (WBS_GOLDEN_BLESS=1 writes it)", path.display()));
    let gold: Vec<f32> = bytes.chunks_exact(4).map(|bytes_of_one| f32::from_le_bytes([bytes_of_one[0], bytes_of_one[1], bytes_of_one[2], bytes_of_one[3]])).collect();
    assert_eq!(gold.len(), 2 * FRAMES, "{id}: the stored file is the wrong length");
    let (mut largest, mut largest_at) = (0f32, 0usize);
    for (sample_index, (got, stored)) in output.iter().flatten().zip(&gold).enumerate() {
        let difference = (got - stored).abs();
        assert!(difference.is_finite(), "{id}: sample {sample_index} is not finite");
        if difference > largest {
            (largest, largest_at) = (difference, sample_index);
        }
    }
    let energy: f32 = output.iter().flatten().map(|sample| sample * sample).sum();
    eprintln!("{id}: max abs difference {largest:e} (sample {largest_at}), output energy {energy}");
    assert!(energy > 1.0, "{id}: the output is silent");
    assert!(largest <= TOLERANCE, "{id}: max abs difference {largest:e} at sample {largest_at} > {TOLERANCE:e}");
}

#[test]
fn noise_reduction_output_unchanged() {
    check("M466S");
}

#[test]
fn echo_canceller_output_unchanged() {
    check("AEC-1");
}
