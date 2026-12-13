// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The KEY of the M466 and its parts, through the insert as a host runs it (XTM.WBSps.ca#133, "a keyed M466
//! compresses a steady tone only while the key has level").
//!
//! Known answer: a steady 1 kHz tone at −30 dBFS, 10 dB under COMP THLD (−20 dBFS): alone it passes untouched. Keyed
//! by a −10 dBFS tone (10 dB over, SLOPE 2:1): about 5 dB off (the peak detector rides the key's cycle: 4.3 dB). The
//! key silent: back to unity. Stereo, 256-frame blocks at 48 kHz, through `Pre` (Insert::new) as the Tap's racks do.

use serde_json::json;
use wbs_inserts::Insert;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// Gives `n` samples of a sine of `hz` at `db` dBFS.
fn sine(db: f32, hz: f32, n: usize) -> Vec<f32> {
    let a = 10f32.powf(db / 20.0);
    (0..n).map(|i| a * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin()).collect()
}

/// Runs a stereo `x` through `ins` keyed by `key` (None: unkeyed), and gives the left output's level over its last
/// 0.2 s, dBFS (peak).
fn level(ins: &mut Insert, x: &[f32], key: Option<&[f32]>) -> f32 {
    let (mut l, mut r) = (x.to_vec(), x.to_vec());
    let mut i = 0;
    while i < x.len() {
        let e = (i + BLOCK).min(x.len());
        let mut chans: [&mut [f32]; 2] = [&mut l[i..e], &mut r[i..e]];
        match key {
            Some(k) => ins.dsp.process_keyed(RATE, &mut chans, &[&k[i..e], &k[i..e]]),
            None => ins.dsp.process(RATE, &mut chans),
        }
        i = e;
    }
    20.0 * l[x.len() - 9600..].iter().fold(0f32, |m, v| m.max(v.abs())).log10()
}

#[test]
fn a_keyed_m466_compresses_a_steady_tone_only_while_the_key_has_level() {
    for id in ["M466", "M466C"] {
        let mut ins = Insert::new(id).expect(id);
        assert!(ins.dsp.keyed(), "{id} takes a KEY");
        let mut set = json!({"comp_thld_db": 0.0, "slope": 2.0, "comp_rls_s": 0.1});
        if id == "M466" {
            set["lim"] = json!(false);
        }
        ins.dsp.set(set.as_object().unwrap()).unwrap();
        let n = 48_000;
        let tone = sine(-30.0, 1000.0, n);
        let (hot, quiet) = (sine(-10.0, 700.0, n), vec![0.0; n]);
        let alone = level(&mut ins, &tone, None);
        assert!((alone + 30.0).abs() < 0.05, "{id} unkeyed: the tone untouched: {alone:.2}");
        let keyed = level(&mut ins, &tone, Some(&hot));
        assert!((keyed + 35.0).abs() < 1.0, "{id} keyed: about 5 dB off: {keyed:.2}");
        let after = level(&mut ins, &tone, Some(&quiet));
        assert!((after + 30.0).abs() < 0.05, "{id} key silent: back to unity: {after:.2}");
    }
    assert!(!Insert::new("M466D").unwrap().dsp.keyed(), "the de-esser hears its own sibilance only");
    assert!(Insert::new("M466L").unwrap().dsp.keyed());
}
