// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The KEY of the M466 and its parts, through the insert as a host runs it (XTM.WBSps.ca#133, "a keyed M466
//! compresses a steady tone only while the key has level").
//!
//! Known answer: a steady 1 kilohertz tone at −30 decibels relative to full scale, 10 decibels under COMPRESSION THRESHOLD (−20 decibels relative to full scale): alone it passes untouched. Keyed
//! by a −10 decibels relative to full scale tone (10 decibels over, SLOPE 2:1): about 5 decibels off (the peak detector rides the key's cycle: 4.3 decibels). The
//! key silent: back to unity. Stereo, 256-frame blocks at 48 kilohertz, through `Preamp` (InsertSlot::new) as the Tap's racks do.

use serde_json::json;
use wbs_inserts::InsertSlot;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// Gives `n` samples of a sine of `hz` at `db` decibels relative to full scale.
fn sine(level_decibels: f32, frequency_hertz: f32, sample_count: usize) -> Vec<f32> {
    let amplitude = 10f32.powf(level_decibels / 20.0);
    (0..sample_count).map(|sample_index| amplitude * (std::f32::consts::TAU * frequency_hertz * sample_index as f32 / RATE as f32).sin()).collect()
}

/// Runs a stereo `x` through `ins` keyed by `key` (None: unkeyed), and gives the left output's level over its last
/// 0.2 s, decibels relative to full scale (peak).
fn level(insert: &mut InsertSlot, stereo_input: &[f32], key: Option<&[f32]>) -> f32 {
    let (mut left, mut right) = (stereo_input.to_vec(), stereo_input.to_vec());
    let mut start = 0;
    while start < stereo_input.len() {
        let end = (start + BLOCK).min(stereo_input.len());
        let mut channels: [&mut [f32]; 2] = [&mut left[start..end], &mut right[start..end]];
        match key {
            Some(key_signal) => insert.dsp.process_keyed(RATE, &mut channels, &[&key_signal[start..end], &key_signal[start..end]]),
            None => insert.dsp.process(RATE, &mut channels),
        }
        start = end;
    }
    20.0 * left[stereo_input.len() - 9600..].iter().fold(0f32, |running, sample| running.max(sample.abs())).log10()
}

#[test]
fn a_keyed_compressor_compresses_a_steady_tone_only_while_the_key_has_level() {
    for id in ["M466", "M466C"] {
        let mut insert = InsertSlot::new(id).expect(id);
        assert!(insert.dsp.keyed(), "{id} takes a KEY");
        let mut settings_change = json!({"comp_thld_db": 0.0, "slope": 2.0, "comp_rls_s": 0.1});
        if id == "M466" {
            settings_change["lim"] = json!(false);
        }
        insert.dsp.set(settings_change.as_object().unwrap()).unwrap();
        let sample_count = 48_000;
        let tone = sine(-30.0, 1000.0, sample_count);
        let (hot, quiet) = (sine(-10.0, 700.0, sample_count), vec![0.0; sample_count]);
        let alone = level(&mut insert, &tone, None);
        assert!((alone + 30.0).abs() < 0.05, "{id} unkeyed: the tone untouched: {alone:.2}");
        let keyed = level(&mut insert, &tone, Some(&hot));
        assert!((keyed + 35.0).abs() < 1.0, "{id} keyed: about 5 dB off: {keyed:.2}");
        let after = level(&mut insert, &tone, Some(&quiet));
        assert!((after + 30.0).abs() < 0.05, "{id} key silent: back to unity: {after:.2}");
    }
    assert!(!InsertSlot::new("M466D").unwrap().dsp.keyed(), "the de-esser hears its own sibilance only");
    assert!(InsertSlot::new("M466L").unwrap().dsp.keyed());
}

/// The M466P was retired into the M466L (2026-12-13): a saved M466P loads as an M466L in TRUE PEAK, with its
/// settings by the same names, and the chains save it as an M466L.
#[test]
fn a_saved_peak_limiter_loads_as_the_limiter_in_true_peak() {
    use serde_json::json;
    let mut insert = InsertSlot::new("M466P").unwrap();
    assert_eq!(insert.module, "M466L");
    insert.dsp.set(json!({"ceiling_dbtp": -6.0, "lookahead_ms": 2.0, "release_ms": 50.0, "drive_db": 6.0, "link": false}).as_object().unwrap()).unwrap();
    let settings = insert.dsp.settings();
    assert_eq!(settings["tp"], true);
    assert_eq!(settings["ceiling_dbtp"], -6.0);
    assert_eq!(settings["link"], false);
    assert!(!wbs_inserts::MODULES.iter().any(|module| module.id == "M466P"), "no M466P on offer");
    let mut chains = wbs_inserts::InsertChains::new(&[]);
    chains.load(&json!({"A": [{"module": "M466P", "on": true, "settings": {"ceiling_dbtp": -3.0}}]}));
    let saved = chains.save();
    assert_eq!(saved["A"][0]["module"], "M466L");
    assert_eq!(saved["A"][0]["settings"]["tp"], true);
    assert_eq!(saved["A"][0]["settings"]["ceiling_dbtp"], -3.0);
}
