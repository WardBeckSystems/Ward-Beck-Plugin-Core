// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The McCurdy compressor (an homage to the McCurdy Radio Industries CP159 Compressor/Limiter of the 1977 price list; WBS
//! (Ward-Beck Systems) model M406K in the COMPRESSOR rack). Its face, as the photographs of the module show it:
//!
//!   INPUT SENS (yellow cap)   0 … 30 decibels: the sensitivity of the detector. The threshold is −6 decibels relative to full
//!                             scale less the sensitivity: MINIMUM −6, MAXIMUM −36; the default 12 puts it at −18, the line-up level
//!                             (0 decibels relative to 0.775 volt = −18 decibels relative to full scale).
//!   COMP/L (green cap)        a five-position switch: 3, 4, 6 and 12 to 1, and L (limit, infinity to 1).
//!   ATTACK (blue cap)         0.5 … 50 milliseconds, logarithmic (default 5).
//!   RELEASE (blue cap)        50 … 3000 milliseconds, logarithmic (default 300).
//!   OUTPUT (black cap)        0 … +20 decibels of gain after the compressor (the makeup; default 0).
//!   `GR` (gain reduction)       the red bar meter: how many decibels the compressor takes off (`gr_db`).
//!
//! Why those ranges: the broadcast compressors and limiters of the 1970s (the Teletronix LA-2A, the UREI 1176, the dbx 160,
//! the CBS Audimax) attack in 0.02 … 10 milliseconds and release in 50 milliseconds … several seconds; a stepped ratio of 2 … 20 to 1
//! with a limit position is the 1176's. The McCurdy has no published figures, so ATTACK takes the slow end (0.5 … 50
//! milliseconds, the useful range for speech and music on air) and RELEASE the usual 50 … 3000 milliseconds.
//!
//! The circuit: one detector for all channels (the loudest sample, so the stereo image stays), feed-forward, a hard knee.
//! The static curve: above the threshold the output rises 1 decibel for each `ratio` decibels in; at L it does not rise at all.
//! ATTACK and RELEASE are the time constants of the gain reduction (one pole each, in decibels): after a step up the
//! reduction reaches 63 % (1 − 1/e) of its new value in ATTACK; after a step down it falls to 37 % (1/e) in RELEASE.
//!
//! Settings (their JSON (JavaScript Object Notation) names): `insert` (in / out), `sens_db`, `comp_l` (0 … 4: 3, 4, 6, 12, L), `attack_ms`,
//! `release_ms`, `output_db`; read only: `threshold_dbfs`, `ratio` ("3:1" … "L"). Meters: `gr_db`, `out_dbfs`, `comp` (1
//! decibel or more off).

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

/// The ratios of the COMP/L switch, by position; the last, L, is the limit (infinity to 1).
pub const RATIOS: [f32; 5] = [3.0, 4.0, 6.0, 12.0, f32::INFINITY];
/// The legends of the COMP/L positions. Why: the settings and the signal path say them as the face does.
const RATIO_LEGENDS: [&str; 5] = ["3:1", "4:1", "6:1", "12:1", "L"];
/// The threshold at INPUT SENS minimum, in decibels relative to full scale.
const THRESHOLD_AT_MINIMUM_SENSITIVITY: f32 = -6.0;

/// The McCurdy compressor's DSP (Digital Signal Processing).
pub struct McCurdyCompressor {
    insert: bool,
    sensitivity_decibels: f32,
    ratio_position: usize,
    attack_milliseconds: f32,
    release_milliseconds: f32,
    output_decibels: f32,
    sample_rate: u32,
    attack_coefficient: f32,
    release_coefficient: f32,
    /// The gain reduction now, in decibels (0 = none).
    reduction_decibels: f32,
    /// The most the gain was reduced in the last block (the `GR` meter reads it).
    meter_reduction_decibels: f32,
    output_decibels_full_scale: f32,
}

impl Default for McCurdyCompressor {
    fn default() -> Self {
        let mut compressor = McCurdyCompressor {
            insert: true,
            sensitivity_decibels: 12.0,
            ratio_position: 1,
            attack_milliseconds: 5.0,
            release_milliseconds: 300.0,
            output_decibels: 0.0,
            sample_rate: 48000,
            attack_coefficient: 0.0,
            release_coefficient: 0.0,
            reduction_decibels: 0.0,
            meter_reduction_decibels: 0.0,
            output_decibels_full_scale: -120.0,
        };
        compressor.update_coefficients();
        compressor
    }
}

/// Gives the one-pole coefficient of time constant `milliseconds` at `sample_rate`: after that time a step has gone 1 − 1/e of its way.
fn coefficient(milliseconds: f32, sample_rate: u32) -> f32 {
    (-1.0 / (milliseconds * 0.001 * sample_rate as f32)).exp()
}

impl McCurdyCompressor {
    /// The threshold, in decibels relative to full scale, that INPUT SENS sets.
    pub fn threshold_decibels_full_scale(&self) -> f32 {
        THRESHOLD_AT_MINIMUM_SENSITIVITY - self.sensitivity_decibels
    }

    /// Gives the static gain reduction, in decibels, for a steady level of `level_decibels` (relative to full scale): the
    /// curve of the COMP/L position, with no time in it. Why: the tests check the curve of each ratio against it.
    pub fn static_reduction(&self, level_decibels: f32) -> f32 {
        let over = level_decibels - self.threshold_decibels_full_scale();
        if over <= 0.0 {
            return 0.0;
        }
        let ratio = RATIOS[self.ratio_position];
        if ratio.is_infinite() { over } else { over * (1.0 - 1.0 / ratio) }
    }

    fn update_coefficients(&mut self) {
        self.attack_coefficient = coefficient(self.attack_milliseconds, self.sample_rate);
        self.release_coefficient = coefficient(self.release_milliseconds, self.sample_rate);
    }

    /// The gain reduction now, in decibels. Why: the timing tests read it sample by sample.
    pub fn reduction(&self) -> f32 {
        self.reduction_decibels
    }
}

impl InsertProcessor for McCurdyCompressor {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate != self.sample_rate && sample_rate > 0 {
            self.sample_rate = sample_rate;
            self.update_coefficients();
        }
        let frames = channels.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let mut most_reduction: f32 = 0.0;
        let mut output_peak: f32 = 0.0;
        let makeup = 10f32.powf(self.output_decibels / 20.0);
        for frame in 0..frames {
            // one detector for all channels: the loudest sample of the frame
            let loudest = channels.iter().map(|channel| channel[frame].abs()).fold(0.0f32, f32::max);
            let level_decibels = if loudest > 1e-9 { 20.0 * loudest.log10() } else { -180.0 };
            if !self.insert {
                // out: a hard bypass, the reduction let go at once
                self.reduction_decibels = 0.0;
                continue;
            }
            let target = self.static_reduction(level_decibels);
            let pole = if target > self.reduction_decibels { self.attack_coefficient } else { self.release_coefficient };
            self.reduction_decibels = target + pole * (self.reduction_decibels - target);
            most_reduction = most_reduction.max(self.reduction_decibels);
            let gain = 10f32.powf(-self.reduction_decibels / 20.0) * makeup;
            for channel in channels.iter_mut() {
                channel[frame] *= gain;
                output_peak = output_peak.max(channel[frame].abs());
            }
        }
        if !self.insert {
            output_peak = channels.iter().flat_map(|channel| channel.iter()).fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        }
        self.meter_reduction_decibels = most_reduction;
        self.output_decibels_full_scale = if output_peak > 1e-6 { 20.0 * output_peak.log10() } else { -120.0 };
    }

    fn settings(&self) -> Value {
        json!({
            "insert": self.insert,
            "sens_db": self.sensitivity_decibels,
            "comp_l": self.ratio_position,
            "attack_ms": self.attack_milliseconds,
            "release_ms": self.release_milliseconds,
            "output_db": self.output_decibels,
            "threshold_dbfs": self.threshold_decibels_full_scale(),
            "ratio": RATIO_LEGENDS[self.ratio_position],
        })
    }

    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        // every value checked first, so a wrong one changes nothing
        let mut next = (self.insert, self.sensitivity_decibels, self.ratio_position, self.attack_milliseconds, self.release_milliseconds, self.output_decibels);
        for (key, value) in changes {
            match key.as_str() {
                "insert" => next.0 = flag_setting(key, value)?,
                "sens_db" => next.1 = number_setting(key, value, 0.0, 30.0)?,
                "comp_l" => next.2 = number_setting(key, value, 0.0, 4.0)?.round() as usize,
                "attack_ms" => next.3 = number_setting(key, value, 0.5, 50.0)?,
                "release_ms" => next.4 = number_setting(key, value, 50.0, 3000.0)?,
                "output_db" => next.5 = number_setting(key, value, 0.0, 20.0)?,
                "threshold_dbfs" | "ratio" => {} // read only
                _ => return Err(format!("the McCurdy compressor has no control '{key}'")),
            }
        }
        (self.insert, self.sensitivity_decibels, self.ratio_position, self.attack_milliseconds, self.release_milliseconds, self.output_decibels) = next;
        self.update_coefficients();
        Ok(())
    }

    fn meters(&self) -> Value {
        json!({"gr_db": self.meter_reduction_decibels, "out_dbfs": self.output_decibels_full_scale, "comp": self.insert && self.meter_reduction_decibels >= 1.0})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;

    /// Gives a compressor with these settings. Why: each test sets only what it checks.
    fn compressor(settings: Value) -> McCurdyCompressor {
        let mut compressor = McCurdyCompressor::default();
        compressor.set(settings.as_object().unwrap()).unwrap();
        compressor
    }

    /// Runs `frames` samples of the steady value `level` through one channel; gives the last output and the reduction after each sample.
    fn run(compressor: &mut McCurdyCompressor, level: f32, frames: usize) -> (f32, Vec<f32>) {
        let mut reductions = Vec::with_capacity(frames);
        let mut last = 0.0;
        for _ in 0..frames {
            let mut sample = [level];
            compressor.process(RATE, &mut [&mut sample[..]]);
            reductions.push(compressor.reduction());
            last = sample[0];
        }
        (last, reductions)
    }

    fn decibels(value: f32) -> f32 {
        20.0 * value.abs().log10()
    }

    /// The static curve of each COMP/L position: below the threshold nothing; above it, 1 decibel out for each `ratio` in; L holds the threshold.
    #[test]
    fn the_static_curve_of_each_ratio() {
        for (position, ratio) in RATIOS.iter().enumerate() {
            // threshold −18 decibels relative to full scale (INPUT SENS 12)
            let mut unit = compressor(json!({"sens_db": 12.0, "comp_l": position, "attack_ms": 0.5, "release_ms": 50.0}));
            assert_eq!(unit.threshold_decibels_full_scale(), -18.0);
            for input in [-30.0f32, -18.0, -12.0, -6.0, 0.0] {
                let (output, _) = run(&mut unit, 10f32.powf(input / 20.0), RATE as usize / 2);
                let expected = if input <= -18.0 { input } else if ratio.is_infinite() { -18.0 } else { -18.0 + (input + 18.0) / ratio };
                assert!((decibels(output) - expected).abs() < 0.05, "ratio {} input {input}: {} out, {expected} expected", RATIO_LEGENDS[position], decibels(output));
            }
        }
    }

    /// INPUT SENS moves the threshold: MINIMUM −6, MAXIMUM −36 decibels relative to full scale. OUTPUT adds its gain after.
    #[test]
    fn input_sensitivity_sets_the_threshold_and_output_the_makeup() {
        assert_eq!(compressor(json!({"sens_db": 0.0})).threshold_decibels_full_scale(), -6.0);
        assert_eq!(compressor(json!({"sens_db": 30.0})).threshold_decibels_full_scale(), -36.0);
        let mut unit = compressor(json!({"sens_db": 0.0, "comp_l": 4, "output_db": 6.0, "attack_ms": 0.5}));
        let (output, _) = run(&mut unit, 10f32.powf(-20.0 / 20.0), RATE as usize / 4);
        assert!((decibels(output) - (-14.0)).abs() < 0.01, "below the threshold, +6 decibels of OUTPUT: {}", decibels(output));
    }

    /// ATTACK: a step 20 decibels over the threshold at L; after ATTACK the reduction is 63 % of 20 decibels.
    /// RELEASE: the step taken away; after RELEASE the reduction is 37 % of where it was.
    #[test]
    fn attack_and_release_are_the_time_constants() {
        for (attack, release) in [(0.5f32, 50.0f32), (5.0, 300.0), (50.0, 3000.0)] {
            let mut unit = compressor(json!({"sens_db": 12.0, "comp_l": 4, "attack_ms": attack, "release_ms": release}));
            let attack_frames = (attack * 0.001 * RATE as f32).round() as usize;
            let (_, rising) = run(&mut unit, 10f32.powf(2.0 / 20.0), attack_frames);
            let at_attack = rising[attack_frames - 1];
            assert!((at_attack / 20.0 - (1.0 - (-1.0f32).exp())).abs() < 0.01, "attack {attack}: {at_attack} decibels after one time constant");
            // settle fully, then release
            run(&mut unit, 10f32.powf(2.0 / 20.0), (attack * 0.001 * RATE as f32 * 20.0) as usize);
            let held = unit.reduction();
            assert!((held - 20.0).abs() < 0.01, "settled at {held}");
            let release_frames = (release * 0.001 * RATE as f32).round() as usize;
            let (_, falling) = run(&mut unit, 10f32.powf(-40.0 / 20.0), release_frames);
            let at_release = falling[release_frames - 1];
            assert!((at_release / held - (-1.0f32).exp()).abs() < 0.01, "release {release}: {at_release} decibels after one time constant");
        }
    }

    /// The `GR` meter reads the gain reduction; out (bypassed) the audio passes untouched and nothing is reduced.
    #[test]
    fn the_meter_and_the_bypass() {
        let mut unit = compressor(json!({"sens_db": 12.0, "comp_l": 4, "attack_ms": 0.5}));
        run(&mut unit, 0.5, RATE as usize / 4);
        let reduction = unit.meters()["gr_db"].as_f64().unwrap() as f32;
        assert!((reduction - (decibels(0.5) + 18.0)).abs() < 0.05, "GR {reduction}");
        assert_eq!(unit.meters()["comp"], json!(true));
        unit.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let (output, _) = run(&mut unit, 0.5, RATE as usize);
        assert_eq!(output, 0.5);
        assert!(unit.meters()["gr_db"].as_f64().unwrap() < 0.01);
    }

    /// A value out of range is refused and changes nothing; the read-only settings are taken and ignored.
    #[test]
    fn the_ranges_are_checked() {
        let mut unit = McCurdyCompressor::default();
        assert!(unit.set(json!({"sens_db": 6.0, "attack_ms": 100.0}).as_object().unwrap()).is_err());
        assert_eq!(unit.settings()["sens_db"], json!(12.0));
        assert!(unit.set(json!({"ratio": "L", "threshold_dbfs": 0.0}).as_object().unwrap()).is_ok());
        assert!(unit.set(json!({"knee": 1.0}).as_object().unwrap()).is_err());
    }
}
