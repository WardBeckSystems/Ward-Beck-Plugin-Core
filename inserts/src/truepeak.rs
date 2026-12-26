// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The M466L's TRUE PEAK mode: a look-ahead limiter on the true peak, and the true peak itself (ITU-R BS.1770-4
//! Annex 2, 4x oversampled). Was the M466P Peak Limiter Module (Peak-Limiter.WBSps.ca, XTM.WBSps.ca#118), retired
//! 2026-12-13|59 and consolidated into the M466L (user, 2026-12-13: "this limiter should be retired and consolidated
//! with the M466L"). The M466L (m466parts.rs) runs this instead of the M466's 50:1 limiter while its TRUE PEAK key is in.
//!
//! The signal, per sample (all channels alike when LINK is in, else each its own):
//!
//! 1. DRIVE (0 … +20 decibels) before everything: more level into the same ceiling.
//! 2. The detector: the true peak of each channel (`TruePeak`, 4x oversampled), the largest over the channels; the
//!    gain it needs is CEILING / peak (1 under the ceiling). A true peak found at sample n belongs to the samples
//!    n − 11 … n.
//! 3. RELEASE (10 … 1000 milliseconds): the needed gain falls at once and rises back with this time constant (one pole).
//! 4. The look-ahead: the lowest gain of the last W = L + 11 samples, then its mean over L samples, and the audio
//!    delayed by L + 10 samples. The ramp down is thus L samples long and done before the peak, and the gain on every
//!    sample of a peak's span is at most what that peak needs (the proof is in `process`). L + 10 is LOOK-AHEAD
//!    (0.5 … 5 milliseconds) to the sample: the latency the module reports is the look-ahead.
//! 5. A hard ceiling as the last stage: no sample leaves above CEILING.
//!
//! Why the look-ahead and not the M466's 50 microseconds attack: a limiter that reacts after the peak lets the peak's first
//! samples and every inter-sample over through; one that has seen the peak coming takes the gain down before it.
//!
//! The true peak's table and steps are the meters' oversampler (XTM (Ward-Beck XTM console) issue #116, `assembly/core/truePeak.ts`), so what the
//! limiter holds down is what the meters read.

use serde_json::{json, Map, Value};
use std::collections::VecDeque;

/// The 48 coefficients: `COEFFICIENTS[phase][tap]` = phase, tap (tap multiplies the sample that many back).
pub const COEFFICIENTS: [[f32; 12]; 4] = [
    [0.0017089843750, 0.0109863281250, -0.0196533203125, 0.0332031250000, -0.0594482421875, 0.1373291015625, 0.9721679687500, -0.1022949218750, 0.0476074218750, -0.0266113281250, 0.0148925781250, -0.0083007812500],
    [-0.0291748046875, 0.0292968750000, -0.0517578125000, 0.0891113281250, -0.1665039062500, 0.4650878906250, 0.7797851562500, -0.2003173828125, 0.1015625000000, -0.0582275390625, 0.0330810546875, -0.0189208984375],
    [-0.0189208984375, 0.0330810546875, -0.0582275390625, 0.1015625000000, -0.2003173828125, 0.7797851562500, 0.4650878906250, -0.1665039062500, 0.0891113281250, -0.0517578125000, 0.0292968750000, -0.0291748046875],
    [-0.0083007812500, 0.0148925781250, -0.0266113281250, 0.0476074218750, -0.1022949218750, 0.9721679687500, 0.1373291015625, -0.0594482421875, 0.0332031250000, -0.0196533203125, 0.0109863281250, 0.0017089843750],
];

/// The span of one true peak, in samples: the samples n − SPAN + 1 … n make the peak found at n.
pub const SPAN: usize = 12;

/// The interpolator of one channel: the last 12 samples, written twice so a window is always contiguous.
#[derive(Clone, Debug, Default)]
pub struct TruePeak {
    history: [f32; 24],
    position: usize,
}

impl TruePeak {
    /// Pushes one sample and gives its true peak magnitude (linear). Why: the detector and the tests' meter.
    #[inline]
    pub fn step(&mut self, sample: f32) -> f32 {
        let position_now = self.position;
        self.history[position_now] = sample;
        self.history[position_now + 12] = sample;
        let mut peak = sample.abs();
        for phase in &COEFFICIENTS {
            let mut interpolated = 0f32;
            for (tap, coefficient) in phase.iter().enumerate() {
                interpolated += coefficient * self.history[position_now + 12 - tap];
            }
            peak = peak.max(interpolated.abs());
        }
        self.position = if position_now == 11 { 0 } else { position_now + 1 };
        peak
    }
}

/// The true peak of a whole signal in decibels true peak (−200 at silence). Why: the tests measure what leaves the limiter.
pub fn decibels_true_peak(signal: &[f32]) -> f64 {
    let mut meter = TruePeak::default();
    let peak = signal.iter().fold(0f32, |peak, &sample| peak.max(meter.step(sample)));
    if peak > 0.0 {
        20.0 * (peak as f64).log10()
    } else {
        -200.0
    }
}

/// The ranges of the controls. Why: `set` checks each against them, and the face draws them.
pub const CEILING_DECIBELS_TRUE_PEAK: (f32, f32) = (-12.0, 0.0);
pub const LOOKAHEAD_MILLISECONDS: (f32, f32) = (0.5, 5.0);
pub const RELEASE_MILLISECONDS: (f32, f32) = (10.0, 1000.0);
pub const DRIVE_DECIBELS: (f32, f32) = (0.0, 20.0);
/// How fast the gain-reduction meter falls back, decibels/s. Why: a face that reads every 100 milliseconds must still see a short peak.
const FALL_DECIBELS_PER_SECOND: f32 = 20.0;

/// Why: a flag setting, checked (the insert grammar of Ward-Beck-Plugin-Core).
fn flag_setting(key: &str, value: &Value) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| format!("{key} must be true or false"))
}

/// Why: a number setting, checked against the panel's range.
fn number_setting(key: &str, value: &Value, (low, high): (f32, f32)) -> Result<f32, String> {
    let number = value.as_f64().ok_or_else(|| format!("{key} must be a number"))? as f32;
    if !(low..=high).contains(&number) {
        return Err(format!("{key} must be {low} … {high}"));
    }
    Ok(number)
}

/// decibels of a linear value. Why: the meters.
fn decibels(linear: f32) -> f32 {
    if linear > 0.0 {
        20.0 * linear.log10()
    } else {
        -200.0
    }
}

/// The gain chain of one detector (all channels when linked, else one channel): the release, the window minimum and
/// the ramp (a running mean).
struct Chain {
    envelope: f32,
    sample_number: u64,
    /// the window minimum: (sample number, gain), the gains rising from front to back
    minima: VecDeque<(u64, f32)>,
    ramp: Vec<f32>,
    position: usize,
    sum: f64,
}

impl Chain {
    /// A chain at unity gain for a ramp of `ramp_length` samples and a window of `window_length`. Why: a new look-ahead starts clean.
    fn new(ramp_length: usize, window_length: usize) -> Chain {
        Chain { envelope: 1.0, sample_number: 0, minima: VecDeque::with_capacity(window_length + 1), ramp: vec![1.0; ramp_length], position: 0, sum: ramp_length as f64 }
    }

    /// Takes the gain one sample needs and gives the gain for the sample L + 10 back. No allocation.
    #[inline]
    fn step(&mut self, need: f32, release_coefficient: f32, window_length: usize) -> f32 {
        self.envelope = need.min(self.envelope + (1.0 - self.envelope) * release_coefficient);
        while self.minima.back().is_some_and(|back| back.1 >= self.envelope) {
            self.minima.pop_back();
        }
        self.minima.push_back((self.sample_number, self.envelope));
        while self.minima.front().is_some_and(|front| front.0 + window_length as u64 <= self.sample_number) {
            self.minima.pop_front();
        }
        self.sample_number += 1;
        let window_minimum = self.minima.front().map_or(1.0, |front| front.1);
        let ramp_length = self.ramp.len();
        self.sum += window_minimum as f64 - self.ramp[self.position] as f64;
        self.ramp[self.position] = window_minimum;
        self.position = if self.position + 1 == ramp_length { 0 } else { self.position + 1 };
        if self.position == 0 {
            // the running sum is made again each turn of the ramp, so no rounding piles up
            self.sum = self.ramp.iter().map(|&gain| gain as f64).sum();
        }
        (self.sum / ramp_length as f64) as f32
    }
}

/// The true-peak look-ahead limiter of the M466L (TRUE PEAK in): its controls, the delay line, the detectors and the meters.
pub struct TruePeakLimiter {
    insert: bool,
    drive_decibels: f32,
    ceiling_decibels_true_peak: f32,
    lookahead_milliseconds: f32,
    release_milliseconds: f32,
    link: bool,
    /// what the buffers are made for: rate, channels, look-ahead samples, link
    shape: (u32, usize, usize, bool),
    lookahead: usize,
    delay: Vec<Vec<f32>>,
    write_position: usize,
    detectors: Vec<TruePeak>,
    chains: Vec<Chain>,
    need: Vec<f32>,
    output_meters: Vec<TruePeak>,
    gain_reduction_decibels: f32,
    output_decibels_true_peak: f32,
}

impl Default for TruePeakLimiter {
    fn default() -> TruePeakLimiter {
        TruePeakLimiter::new()
    }
}

impl TruePeakLimiter {
    /// In, CEILING −1 decibel true peak (the usual delivery rule), LOOK-AHEAD 1.5 milliseconds, RELEASE 100 milliseconds, DRIVE 0, LINK in.
    pub fn new() -> TruePeakLimiter {
        TruePeakLimiter {
            insert: true,
            drive_decibels: 0.0,
            ceiling_decibels_true_peak: -1.0,
            lookahead_milliseconds: 1.5,
            release_milliseconds: 100.0,
            link: true,
            shape: (0, 0, 0, true),
            lookahead: 0,
            delay: Vec::new(),
            write_position: 0,
            detectors: Vec::new(),
            chains: Vec::new(),
            need: Vec::new(),
            output_meters: Vec::new(),
            gain_reduction_decibels: 0.0,
            output_decibels_true_peak: -200.0,
        }
    }

    /// The look-ahead in samples at `rate`: LOOK-AHEAD to the sample, at least one true peak's span. Why: the latency.
    pub fn lookahead_samples(&self, rate: u32) -> usize {
        ((self.lookahead_milliseconds as f64 * rate as f64 / 1000.0).round() as usize).max(SPAN)
    }

    /// Makes the buffers again when the rate, the channel count, the look-ahead or LINK changed. Why: `process` must
    /// not allocate in the steady state; a change of these is rare (a new source, a turn of LOOK-AHEAD).
    fn shape(&mut self, rate: u32, channels: usize) {
        let lookahead = self.lookahead_samples(rate);
        let want = (rate, channels, lookahead, self.link);
        if want == self.shape {
            return;
        }
        self.shape = want;
        self.lookahead = lookahead;
        let ramp_length = lookahead - (SPAN - 2);
        let groups = if self.link { 1 } else { channels };
        self.delay = vec![vec![0.0; lookahead + 1]; channels];
        self.write_position = 0;
        self.detectors = vec![TruePeak::default(); channels];
        self.output_meters = vec![TruePeak::default(); channels];
        self.chains = (0..groups).map(|_| Chain::new(ramp_length, ramp_length + SPAN - 1)).collect();
        self.need = vec![1.0; groups];
    }

    /// Sets the ceiling, LOOK-AHEAD and RELEASE with no range check. Why: the M466X Multiband Limiter runs one of these
    /// per band, whose threshold goes lower than the M466L's CEILING, and far above full scale when the band is bypassed
    /// (the delay stays, the gain stays at unity). Its own `set` checks its ranges.
    pub(crate) fn configure(&mut self, ceiling_decibels: f32, lookahead_milliseconds: f32, release_milliseconds: f32) {
        (self.ceiling_decibels_true_peak, self.lookahead_milliseconds, self.release_milliseconds) = (ceiling_decibels, lookahead_milliseconds, release_milliseconds);
    }

    /// The gain reduction as the meter holds it, decibels (0 or more).
    pub(crate) fn gain_reduction_decibels(&self) -> f32 {
        self.gain_reduction_decibels
    }

    /// Limits `chans` in place (planar). No allocation in the steady state.
    ///
    /// Why the gain is low enough: a peak found at sample k needs gain g on the samples k − 11 … k. The sample m leaves
    /// L + 10 samples later with the mean of the window minima h[m + 11 … m + L + 10]; each of those is the lowest
    /// gain of the W = L + 11 samples up to it, which include k for every m in k − 11 … k. So every term is ≤ g, and
    /// so is the mean.
    pub fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 || channels.is_empty() {
            return;
        }
        let frame_count = channels.iter().map(|channel_index| channel_index.len()).min().unwrap_or(0);
        let elapsed_seconds = frame_count as f32 / sample_rate as f32;
        if !self.insert {
            self.gain_reduction_decibels = (self.gain_reduction_decibels - FALL_DECIBELS_PER_SECOND * elapsed_seconds).max(0.0);
            return;
        }
        self.shape(sample_rate, channels.len());
        let (lookahead, delay_length) = (self.lookahead, self.lookahead + 1);
        let window_length = lookahead - (SPAN - 2) + SPAN - 1;
        let drive = 10f32.powf(self.drive_decibels / 20.0);
        let ceiling = 10f32.powf(self.ceiling_decibels_true_peak / 20.0);
        let release_coefficient = 1.0 - (-1.0 / (self.release_milliseconds * 0.001 * sample_rate as f32)).exp();
        let mut low = 1f32;
        let mut output_peak = 0f32;
        for frame_index in 0..frame_count {
            // the detector: each channel's true peak, after DRIVE; the gain needed, per chain
            self.need.iter_mut().for_each(|needed| *needed = 1.0);
            for (channel_index, channel) in channels.iter().enumerate() {
                let driven = channel[frame_index] * drive;
                self.delay[channel_index][self.write_position] = driven;
                let true_peak = self.detectors[channel_index].step(driven);
                let gain = if true_peak > ceiling { ceiling / true_peak } else { 1.0 };
                let chain_index = if self.link { 0 } else { channel_index };
                self.need[chain_index] = self.need[chain_index].min(gain);
            }
            let read_position = (self.write_position + delay_length - lookahead) % delay_length;
            if self.link {
                let gain = self.chains[0].step(self.need[0], release_coefficient, window_length);
                low = low.min(gain);
                for (channel_index, channel) in channels_with_numbers(channels) {
                    let limited = (self.delay[channel_index][read_position] * gain).clamp(-ceiling, ceiling);
                    channel[frame_index] = limited;
                    output_peak = output_peak.max(self.output_meters[channel_index].step(limited));
                }
            } else {
                for (channel_index, channel) in channels_with_numbers(channels) {
                    let gain = self.chains[channel_index].step(self.need[channel_index], release_coefficient, window_length);
                    low = low.min(gain);
                    let limited = (self.delay[channel_index][read_position] * gain).clamp(-ceiling, ceiling);
                    channel[frame_index] = limited;
                    output_peak = output_peak.max(self.output_meters[channel_index].step(limited));
                }
            }
            self.write_position = if self.write_position + 1 == delay_length { 0 } else { self.write_position + 1 };
        }
        let gain_reduction = -decibels(low).min(0.0);
        self.gain_reduction_decibels = gain_reduction.max(self.gain_reduction_decibels - FALL_DECIBELS_PER_SECOND * elapsed_seconds).max(0.0);
        self.output_decibels_true_peak = decibels(output_peak).max(self.output_decibels_true_peak - FALL_DECIBELS_PER_SECOND * elapsed_seconds);
    }

    /// The controls as JSON (JavaScript Object Notation). Why: the face and the API (Application Programming Interface) read them.
    pub fn settings(&self) -> Value {
        json!({"insert": self.insert, "drive_db": self.drive_decibels, "ceiling_dbtp": self.ceiling_decibels_true_peak, "lookahead_ms": self.lookahead_milliseconds, "release_ms": self.release_milliseconds, "link": self.link})
    }

    /// Changes the controls named in `changes`, each checked; nothing changes when one is wrong. Why: the insert grammar.
    pub fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        let mut staged = TruePeakLimiter { shape: self.shape, ..TruePeakLimiter::new() };
        (staged.insert, staged.drive_decibels, staged.ceiling_decibels_true_peak, staged.lookahead_milliseconds, staged.release_milliseconds, staged.link) = (self.insert, self.drive_decibels, self.ceiling_decibels_true_peak, self.lookahead_milliseconds, self.release_milliseconds, self.link);
        for (key, value) in changes {
            match key.as_str() {
                "insert" => staged.insert = flag_setting(key, value)?,
                "link" => staged.link = flag_setting(key, value)?,
                "drive_db" => staged.drive_decibels = number_setting(key, value, DRIVE_DECIBELS)?,
                "ceiling_dbtp" => staged.ceiling_decibels_true_peak = number_setting(key, value, CEILING_DECIBELS_TRUE_PEAK)?,
                "lookahead_ms" => staged.lookahead_milliseconds = number_setting(key, value, LOOKAHEAD_MILLISECONDS)?,
                "release_ms" => staged.release_milliseconds = number_setting(key, value, RELEASE_MILLISECONDS)?,
                _ => return Err(format!("M466L has no control {key}")),
            }
        }
        (self.insert, self.drive_decibels, self.ceiling_decibels_true_peak, self.lookahead_milliseconds, self.release_milliseconds, self.link) = (staged.insert, staged.drive_decibels, staged.ceiling_decibels_true_peak, staged.lookahead_milliseconds, staged.release_milliseconds, staged.link);
        Ok(())
    }

    /// The meters: IN lamp, gain reduction (held, falling 20 decibels/s), LIMIT (1 decibel or more), the output's true peak, and
    /// the latency (the look-ahead, to the sample; 0 when out). Why: the face's GAIN REDUCTION bar and lamps; a host that lines
    /// up paths reads the latency.
    pub fn meters(&self) -> Value {
        let latency = if self.insert { self.lookahead_samples(if self.shape.0 > 0 { self.shape.0 } else { 48_000 }) } else { 0 };
        let rate = if self.shape.0 > 0 { self.shape.0 } else { 48_000 };
        json!({
            "lamp": self.insert,
            "gr_db": (self.gain_reduction_decibels * 10.0).round() / 10.0,
            "lim": self.insert && self.gain_reduction_decibels >= 1.0,
            "out_dbtp": if self.output_decibels_true_peak > -120.0 { json!((self.output_decibels_true_peak * 10.0).round() / 10.0) } else { Value::Null },
            "latency_samples": latency,
            "latency_ms": (latency as f64 * 1000.0 / rate as f64 * 1000.0).round() / 1000.0,
        })
    }

    /// The meters of `meters` by name, as numbers. Why: the audio thread must not allocate.
    pub fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
        let rate = if self.shape.0 > 0 { self.shape.0 } else { 48_000 };
        let latency = if self.insert { self.lookahead_samples(rate) } else { 0 };
        visit("lamp", super::flag_meter(self.insert));
        visit("gr_db", (self.gain_reduction_decibels * 10.0).round() / 10.0);
        visit("lim", super::flag_meter(self.insert && self.gain_reduction_decibels >= 1.0));
        visit("out_dbtp", if self.output_decibels_true_peak > -120.0 { (self.output_decibels_true_peak * 10.0).round() / 10.0 } else { f32::NAN });
        visit("latency_samples", latency as f32);
        visit("latency_ms", ((latency as f64 * 1000.0 / rate as f64 * 1000.0).round() / 1000.0) as f32);
    }
}

/// The channels with their numbers. Why: the per-sample loops write one sample of each channel.
#[inline]
fn channels_with_numbers<'a, 'b>(channels: &'a mut [&'b mut [f32]]) -> impl Iterator<Item = (usize, &'a mut &'b mut [f32])> {
    channels.iter_mut().enumerate()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The done-when of XTM#116, the same here: √2 sin(πn/2 + π/4) reads +3.0 ± 0.1 decibel true peak.
    #[test]
    fn quarter_rate_sine_at_45_degrees_reads_plus_3() {
        let signal: Vec<f32> = (0..4800).map(|sample_index| (2f64.sqrt() * (std::f64::consts::FRAC_PI_2 * sample_index as f64 + std::f64::consts::FRAC_PI_4).sin()) as f32).collect();
        assert!((decibels_true_peak(&signal) - 3.0).abs() <= 0.1, "{}", decibels_true_peak(&signal));
    }

    const RATE: u32 = 48_000;

    /// Runs `planar` through `limiter` in 256-frame blocks, as a host does.
    fn run(limiter: &mut TruePeakLimiter, planar: &mut [Vec<f32>]) {
        let frame_count = planar[0].len();
        let mut start = 0;
        while start < frame_count {
            let end = (start + 256).min(frame_count);
            let mut channels: Vec<&mut [f32]> = planar.iter_mut().map(|channel| &mut channel[start..end]).collect();
            limiter.process(RATE, &mut channels);
            start = end;
        }
    }

    /// A programme full of inter-sample overs, 4 s: a sine at fs/4 at 45° (+3 decibels true peak on 0 decibels relative to full scale samples), a chord of
    /// high tones near fs/4 and fs/3 summed in and out of phase, bursts of a 10 kilohertz square, and noise; its samples at
    /// 0 decibels relative to full scale peak. Why: the done-when of #118 needs overs between the samples, where a sample-peak limiter is blind.
    pub(crate) fn programme() -> Vec<Vec<f32>> {
        let sample_count = 4 * RATE as usize;
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let pi = std::f32::consts::PI;
        let mut left = Vec::with_capacity(sample_count);
        let mut right = Vec::with_capacity(sample_count);
        for sample_index in 0..sample_count {
            let time = sample_index as f32 / RATE as f32;
            let quarter_rate_sine = (pi / 2.0 * sample_index as f32 + pi / 4.0).sin() * std::f32::consts::SQRT_2;
            let chord = (2.0 * pi * 11_900.0 * time).sin() + (2.0 * pi * 15_950.0 * time + 0.7).sin() + 0.6 * (2.0 * pi * 997.0 * time).sin();
            let square = if ((time * 10_000.0) as u32) % 2 == 0 { 1.0 } else { -1.0 };
            let part = (time * 2.0) as u32 % 4;
            let sample = match part {
                0 => quarter_rate_sine,
                1 => chord / 2.6,
                2 => square * if (time * 20.0) as u32 % 2 == 0 { 1.0 } else { 0.1 },
                _ => (0.5 * chord + 0.5 * noise()) / 1.8,
            };
            left.push(sample);
            right.push(-0.8 * sample + 0.2 * noise());
        }
        let peak = left.iter().chain(right.iter()).fold(0f32, |running, sample| running.max(sample.abs()));
        for sample in left.iter_mut().chain(right.iter_mut()) {
            *sample /= peak;
        }
        vec![left, right]
    }

    /// The done-when of #118: a programme with inter-sample overs never exceeds CEILING + 0.1 decibel true peak, at every CEILING,
    /// LOOK-AHEAD and LINK tried, with DRIVE pushing it.
    #[test]
    fn programme_never_exceeds_the_ceiling_by_more_than_a_tenth() {
        let source = programme();
        assert!(decibels_true_peak(&source[0]) > 2.0, "the programme has overs: {}", decibels_true_peak(&source[0]));
        for (ceiling, lookahead, link, drive) in [(-1.0, 1.5, true, 0.0), (-1.0, 0.5, true, 6.0), (-6.0, 5.0, false, 0.0), (0.0, 2.0, true, 12.0), (-12.0, 1.0, false, 20.0)] {
            let mut limiter = TruePeakLimiter::new();
            limiter.set(json!({"ceiling_dbtp": ceiling, "lookahead_ms": lookahead, "link": link, "drive_db": drive}).as_object().unwrap()).unwrap();
            let mut processed = source.clone();
            run(&mut limiter, &mut processed);
            for (channel_index, channel) in processed.iter().enumerate() {
                let true_peak = decibels_true_peak(channel);
                assert!(true_peak <= ceiling as f64 + 0.1, "ceiling {ceiling} look-ahead {lookahead} link {link} drive {drive}: channel {channel_index} reads {true_peak:.3} dBTP");
            }
        }
    }

    /// The latency is LOOK-AHEAD to the sample: a click under the ceiling leaves exactly that many samples later,
    /// untouched; and the meter reports it.
    #[test]
    fn latency_is_the_look_ahead_to_the_sample() {
        for lookahead_milliseconds in [0.5f32, 1.5, 2.7, 5.0] {
            let mut limiter = TruePeakLimiter::new();
            limiter.set(json!({"lookahead_ms": lookahead_milliseconds}).as_object().unwrap()).unwrap();
            let mut signal = vec![vec![0f32; 2048]];
            signal[0][100] = 0.25;
            run(&mut limiter, &mut signal);
            let want = (lookahead_milliseconds as f64 * 48.0).round() as usize;
            let at = signal[0].iter().position(|sample| *sample != 0.0).unwrap();
            assert_eq!(at, 100 + want, "look-ahead {lookahead_milliseconds} ms");
            assert_eq!(signal[0][at], 0.25);
            assert_eq!(limiter.meters()["latency_samples"], want);
        }
    }

    /// Under the ceiling nothing changes but the delay; out, nothing changes at all.
    #[test]
    fn quiet_programme_passes_untouched_and_out_is_straight_through() {
        let mut limiter = TruePeakLimiter::new();
        let sine: Vec<f32> = (0..9600).map(|sample_index| 0.3 * (sample_index as f32 * 0.05).sin()).collect();
        let mut processed = vec![sine.clone()];
        run(&mut limiter, &mut processed);
        let lookahead = limiter.lookahead_samples(RATE);
        for sample_index in lookahead..9600 {
            assert!((processed[0][sample_index] - sine[sample_index - lookahead]).abs() < 1e-6);
        }
        assert_eq!(limiter.meters()["gr_db"], 0.0);
        let mut limiter = TruePeakLimiter::new();
        limiter.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let mut processed = vec![sine.clone()];
        run(&mut limiter, &mut processed);
        assert_eq!(processed[0], sine);
        assert_eq!(limiter.meters()["latency_samples"], 0);
    }

    /// The gain comes back with RELEASE: 100 milliseconds after a burst, it is back within 1 decibel of unity after 5 time constants.
    #[test]
    fn release_brings_the_gain_back() {
        let mut limiter = TruePeakLimiter::new();
        let mut signal = vec![(0..48_000).map(|sample_index| if sample_index < 4800 { (sample_index as f32 * 0.3).sin() } else { 0.1 * (sample_index as f32 * 0.3).sin() }).collect::<Vec<f32>>()];
        run(&mut limiter, &mut signal);
        let tail = &signal[0][4800 + 24_000..];
        let peak = tail.iter().fold(0f32, |running, sample| running.max(sample.abs()));
        assert!(decibels(peak) > -20.0 - 1.0, "the quiet part is back near −20 dBFS: {}", decibels(peak));
    }

    /// Wrong settings are refused, and nothing changes.
    #[test]
    fn settings_are_checked() {
        let mut limiter = TruePeakLimiter::new();
        assert!(limiter.set(json!({"ceiling_dbtp": 3.0}).as_object().unwrap()).is_err());
        assert!(limiter.set(json!({"lookahead_ms": 1.0, "release_ms": 2.0}).as_object().unwrap()).is_err());
        assert_eq!(limiter.settings()["lookahead_ms"], 1.5);
        assert!(limiter.set(json!({"slope": 1}).as_object().unwrap()).is_err());
    }
}
