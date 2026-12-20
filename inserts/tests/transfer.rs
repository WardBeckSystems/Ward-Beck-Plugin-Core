// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The done-when of the CM-15 Transfer Function Analyser (XTM.WBSps.ca#137), with the modules themselves: "measuring a
//! DLY-1K at 10 ms + M462 bell +6 dB at 1 kHz reads 10.00 ms and +6 ± 0.3 dB with coherence > 0.95".
//!
//! 10 s of pink noise (as the Generators' pink) through the M423K (id DLY-1K) insert (TIME 10 ms) and the M462 insert (MID 1 kHz,
//! +6 dB; LF and HF flat), into the CM-15 insert as its flow, the pink noise as its KEY (the REFERENCE). Mono, 256-frame
//! blocks at 48 kHz, through `Preamp` (Insert::new) as the Tap's racks run them. The CM-14 on the same pink noise reads its
//! bands within ± 1.25 dB of their mean (its own crate tests the ± 1 dB done-when over twenty noises).

use serde_json::json;
use wbs_inserts::Insert;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// A pink noise: white (xorshift) through the refined three-pole pink filter.
fn pink(secs: f64, seed: u32) -> Vec<f32> {
    let mut s = seed;
    let mut b = [0.0f64; 7];
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let w = (s as f64 / u32::MAX as f64) * 2.0 - 1.0;
            b[0] = 0.99886 * b[0] + w * 0.0555179;
            b[1] = 0.99332 * b[1] + w * 0.0750759;
            b[2] = 0.96900 * b[2] + w * 0.1538520;
            b[3] = 0.86650 * b[3] + w * 0.3104856;
            b[4] = 0.55000 * b[4] + w * 0.5329522;
            b[5] = -0.7616 * b[5] - w * 0.0168980;
            let y = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
            b[6] = w * 0.115926;
            (y * 0.05) as f32
        })
        .collect()
}

/// Makes insert `id` with `settings`.
fn insert(id: &str, settings: serde_json::Value) -> Insert {
    let mut i = Insert::new(id).unwrap_or_else(|| panic!("no insert {id}"));
    i.dsp.set(settings.as_object().unwrap()).unwrap();
    i
}

#[test]
fn cm15_reads_a_dly1k_at_10_ms_and_an_m462_bell_at_6_db() {
    let src = pink(10.0, 2026);
    let mut path = src.clone();
    let mut dly = insert("DLY-1K", json!({"ms": 10.0}));
    let mut eq = insert("M462", json!({"mf_hz": 1000.0, "mf_gain_db": 6.0}));
    let mut tf = insert("CM-15", json!({}));
    for (i, b) in path.chunks_mut(BLOCK).enumerate() {
        dly.dsp.process(RATE, &mut [&mut b[..]]);
        eq.dsp.process(RATE, &mut [&mut b[..]]);
        let before = b.to_vec();
        let n = b.len();
        tf.dsp.process_keyed(RATE, &mut [&mut b[..]], &[&src[i * BLOCK..i * BLOCK + n]]);
        assert_eq!(&b[..], &before[..], "the CM-15 passes the audio untouched");
    }
    let m = tf.dsp.meters();
    let ms = m["delay_ms"].as_f64().expect("a delay found");
    let mag = m["mag"][68].as_f64().unwrap();
    let coh = m["coh"][68].as_f64().unwrap();
    let mean = m["coh_mean"].as_f64().unwrap();
    eprintln!("CM-15 on M423K 10 ms + M462 MID 1 kHz +6 dB: {ms} ms, {mag} dB at 1 kHz, coherence {coh} (mean {mean})");
    assert_eq!(ms, 10.0);
    assert!((mag - 6.0).abs() <= 0.3, "1 kHz read {mag} dB");
    assert!(coh > 0.95 && mean > 0.95, "coherence {coh}, mean {mean}");
}

#[test]
fn cm14_reads_pink_noise_level_and_passes_it() {
    let src = pink(10.0, 7);
    let mut x = src.clone();
    let mut rta = insert("CM-14", json!({}));
    for b in x.chunks_mut(BLOCK) {
        rta.dsp.process(RATE, &mut [b]);
    }
    assert_eq!(x, src);
    let bands: Vec<f64> = rta.dsp.meters()["bands"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert_eq!(bands.len(), 31);
    let mean = bands.iter().sum::<f64>() / 31.0;
    assert!(bands.iter().all(|b| (b - mean).abs() <= 1.25), "{bands:?}");
}
