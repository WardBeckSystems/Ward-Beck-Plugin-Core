// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The done-when of the CM-15 Transfer Function Analyser (XTM.WBSps.ca#137), with the modules themselves: "measuring a
//! DLY-1K at 10 milliseconds + M462 bell +6 decibels at 1 kilohertz reads 10.00 milliseconds and +6 ± 0.3 decibels with coherence > 0.95".
//!
//! 10 s of pink noise (as the Generators' pink) through the M423K (id DLY-1K) insert (TIME 10 milliseconds) and the M462 insert (MID 1 kilohertz,
//! +6 decibels; LF and HF flat), into the CM-15 insert as its flow, the pink noise as its KEY (the REFERENCE). Mono, 256-frame
//! blocks at 48 kilohertz, through `Preamp` (InsertSlot::new) as the Tap's racks run them. The CM-14 on the same pink noise reads its
//! bands within ± 1.25 decibels of their mean (its own crate tests the ± 1 decibels done-when over twenty noises).

use serde_json::json;
use wbs_inserts::InsertSlot;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// A pink noise: white (xorshift) through the refined three-pole pink filter.
fn pink(seconds: f64, seed: u32) -> Vec<f32> {
    let mut state = seed;
    let mut filter_state = [0.0f64; 7];
    (0..(seconds * RATE as f64) as usize)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let white = (state as f64 / u32::MAX as f64) * 2.0 - 1.0;
            filter_state[0] = 0.99886 * filter_state[0] + white * 0.0555179;
            filter_state[1] = 0.99332 * filter_state[1] + white * 0.0750759;
            filter_state[2] = 0.96900 * filter_state[2] + white * 0.1538520;
            filter_state[3] = 0.86650 * filter_state[3] + white * 0.3104856;
            filter_state[4] = 0.55000 * filter_state[4] + white * 0.5329522;
            filter_state[5] = -0.7616 * filter_state[5] - white * 0.0168980;
            let pink_sample = filter_state[0] + filter_state[1] + filter_state[2] + filter_state[3] + filter_state[4] + filter_state[5] + filter_state[6] + white * 0.5362;
            filter_state[6] = white * 0.115926;
            (pink_sample * 0.05) as f32
        })
        .collect()
}

/// Makes insert `id` with `settings`.
fn insert(id: &str, settings: serde_json::Value) -> InsertSlot {
    let mut made = InsertSlot::new(id).unwrap_or_else(|| panic!("no insert {id}"));
    made.dsp.set(settings.as_object().unwrap()).unwrap();
    made
}

#[test]
fn transfer_function_analyser_reads_a_ten_millisecond_delay_and_a_six_decibel_bell() {
    let source = pink(10.0, 2026);
    let mut path = source.clone();
    let mut delay = insert("DLY-1K", json!({"ms": 10.0}));
    let mut equaliser = insert("M462", json!({"mf_hz": 1000.0, "mf_gain_db": 6.0}));
    let mut analyser = insert("CM-15", json!({}));
    for (block_index, block) in path.chunks_mut(BLOCK).enumerate() {
        delay.dsp.process(RATE, &mut [&mut block[..]]);
        equaliser.dsp.process(RATE, &mut [&mut block[..]]);
        let before = block.to_vec();
        let block_length = block.len();
        analyser.dsp.process_keyed(RATE, &mut [&mut block[..]], &[&source[block_index * BLOCK..block_index * BLOCK + block_length]]);
        assert_eq!(&block[..], &before[..], "the CM-15 passes the audio untouched");
    }
    let meters = analyser.dsp.meters();
    let delay_milliseconds = meters["delay_ms"].as_f64().expect("a delay found");
    let magnitude_decibels = meters["mag"][68].as_f64().unwrap();
    let coherence = meters["coh"][68].as_f64().unwrap();
    let coherence_mean = meters["coh_mean"].as_f64().unwrap();
    eprintln!("CM-15 on M423K 10 ms + M462 MID 1 kHz +6 dB: {delay_milliseconds} ms, {magnitude_decibels} dB at 1 kHz, coherence {coherence} (mean {coherence_mean})");
    assert_eq!(delay_milliseconds, 10.0);
    assert!((magnitude_decibels - 6.0).abs() <= 0.3, "1 kHz read {magnitude_decibels} dB");
    assert!(coherence > 0.95 && coherence_mean > 0.95, "coherence {coherence}, mean {coherence_mean}");
}

#[test]
fn real_time_analyser_reads_pink_noise_level_and_passes_it() {
    let source = pink(10.0, 7);
    let mut signal = source.clone();
    let mut rta = insert("CM-14", json!({}));
    for block in signal.chunks_mut(BLOCK) {
        rta.dsp.process(RATE, &mut [block]);
    }
    assert_eq!(signal, source);
    let bands: Vec<f64> = rta.dsp.meters()["bands"].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect();
    assert_eq!(bands.len(), 31);
    let mean = bands.iter().sum::<f64>() / 31.0;
    assert!(bands.iter().all(|band| (band - mean).abs() <= 1.25), "{bands:?}");
}
