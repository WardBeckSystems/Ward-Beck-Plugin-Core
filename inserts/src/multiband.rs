// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The M466X Multiband Limiter: 3, 4 or 5 frequency bands, each limited on its own, summed again, with a final
//! true-peak ceiling (XTM.WBSps.ca#265). Both engines are reused; this file only splits, links and sums.
//!
//! The signal:
//!
//! 1. The band split is the M418 Crossover's (Linkwitz-Riley, 24 decibels an octave): the bands add up to an all-pass
//!    of the corner frequencies, so with no limiting the sum is flat.
//! 2. Each band of each link group has the M466L's true-peak look-ahead limiter (truepeak.rs): THRESHOLD, RELEASE, then
//!    the band's MAKEUP. BYPASS keeps the band's delay and takes its limiter's gain out. SOLO mutes every band that has
//!    no SOLO.
//! 3. The bands are summed.
//! 4. A second true-peak limiter per link group holds CEILING.
//!
//! The latency is LOOK-AHEAD twice (the band limiters, then the final one).
//!
//! LINK says which channels share one gain in a band:
//!
//! | LINK | Groups |
//! |---|---|
//! | `mono` | every channel its own |
//! | `stereo` | pairs: 1 + 2, 3 + 4 … |
//! | `surround` | each block of six in the order L R C LFE (Low Frequency Effects) Ls Rs: the five mains together, the LFE on its own. Channels left over link together. |

use crate::truepeak::{TruePeakLimiter, CEILING_DECIBELS_TRUE_PEAK, LOOKAHEAD_MILLISECONDS, RELEASE_MILLISECONDS};
use crate::Dsp;
use serde_json::{json, Map, Value};
use wbs_crossover::M418;

/// The fewest and the most bands.
pub const MINIMUM_BANDS: usize = 3;
pub const MAXIMUM_BANDS: usize = 5;

/// The most channels of one MXL (Media eXchange Layer) flow: 64. Why: the room for channel slices on the stack.
const MOST_CHANNELS: usize = 64;

/// Each band's meter names (`gr_db_1`, `lim_1`, `needle_1` …). Why: `read_meters` gives fixed names, with no `format!`.
const BAND_METERS: [[&str; 3]; MAXIMUM_BANDS] = [
    ["gr_db_1", "lim_1", "needle_1"],
    ["gr_db_2", "lim_2", "needle_2"],
    ["gr_db_3", "lim_3", "needle_3"],
    ["gr_db_4", "lim_4", "needle_4"],
    ["gr_db_5", "lim_5", "needle_5"],
];
/// The ranges of the controls that the M466L's limiter does not share.
pub const THRESHOLD_DECIBELS: (f32, f32) = (-30.0, 0.0);
pub const MAKEUP_DECIBELS: (f32, f32) = (0.0, 20.0);
pub const CORNER_HERTZ: (f64, f64) = (20.0, 20_000.0);
/// The threshold a bypassed band's limiter is given: no signal reaches it, so its gain stays at unity.
const BYPASS_THRESHOLD_DECIBELS: f32 = 200.0;
/// The place of the LFE channel in a block of six.
const LOW_FREQUENCY_EFFECTS_CHANNEL: usize = 3;

/// Which channels share one gain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Mono,
    Stereo,
    Surround,
}

impl Link {
    fn word(self) -> &'static str {
        match self {
            Link::Mono => "mono",
            Link::Stereo => "stereo",
            Link::Surround => "surround",
        }
    }

    /// The link groups of `channel_count` channels, each a list of channel numbers from 0.
    pub fn groups(self, channel_count: usize) -> Vec<Vec<usize>> {
        let all: Vec<usize> = (0..channel_count).collect();
        match self {
            Link::Mono => all.into_iter().map(|channel| vec![channel]).collect(),
            Link::Stereo => all.chunks(2).map(<[usize]>::to_vec).collect(),
            Link::Surround => {
                let mut groups = Vec::new();
                for block in all.chunks(6) {
                    if block.len() == 6 {
                        groups.push(block.iter().copied().filter(|channel| channel % 6 != LOW_FREQUENCY_EFFECTS_CHANNEL).collect());
                        groups.push(vec![block[LOW_FREQUENCY_EFFECTS_CHANNEL]]);
                    } else {
                        groups.push(block.to_vec());
                    }
                }
                groups
            }
        }
    }
}

/// The controls of one band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub threshold_decibels: f32,
    pub release_milliseconds: f32,
    pub makeup_decibels: f32,
    pub solo: bool,
    pub bypass: bool,
}

/// Every control, so that `set` can check a whole change before any of it takes effect.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Controls {
    insert: bool,
    bands: usize,
    link: Link,
    corner_hertz: [f64; MAXIMUM_BANDS - 1],
    band: [Band; MAXIMUM_BANDS],
    ceiling_decibels_true_peak: f32,
    lookahead_milliseconds: f32,
}

/// What the buffers and limiters are made for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    sample_rate: u32,
    channels: usize,
    bands: usize,
    link: Link,
}

/// The M466X Multiband Limiter.
pub struct MultibandLimiter {
    controls: Controls,
    crossover: M418,
    shape: Option<Shape>,
    groups: Vec<Vec<usize>>,
    /// `band_audio[band][channel][frame]`
    band_audio: Vec<Vec<Vec<f32>>>,
    /// `band_limiters[band][group]`
    band_limiters: Vec<Vec<TruePeakLimiter>>,
    /// one per link group, after the sum
    ceiling_limiters: Vec<TruePeakLimiter>,
}

impl Default for MultibandLimiter {
    fn default() -> Self {
        MultibandLimiter::new()
    }
}

fn number(key: &str, value: &Value, (low, high): (f32, f32)) -> Result<f32, String> {
    let number = value.as_f64().ok_or_else(|| format!("{key} must be a number"))? as f32;
    if !(low..=high).contains(&number) {
        return Err(format!("{key} must be {low} … {high}"));
    }
    Ok(number)
}

fn flag(key: &str, value: &Value) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| format!("{key} must be true or false"))
}

/// The band (from 0) that `key` names between `prefix` and `suffix`, if it is one of `count`.
fn numbered(key: &str, prefix: &str, suffix: &str, count: usize) -> Option<usize> {
    let number: usize = key.strip_prefix(prefix)?.strip_suffix(suffix)?.parse().ok()?;
    (1..=count).contains(&number).then(|| number - 1)
}

/// The channels of `group` out of `planar`, as a limiter takes them: slices on the stack and how many are filled.
///
/// Why: once for each band and group on every block, on the audio thread, which must not allocate.
fn group_channels<'a>(planar: impl Iterator<Item = &'a mut [f32]>, group: &[usize]) -> ([&'a mut [f32]; MOST_CHANNELS], usize) {
    let mut slices: [&'a mut [f32]; MOST_CHANNELS] = std::array::from_fn(|_| <&mut [f32]>::default());
    let mut channel_count = 0;
    for (slice, (_, samples)) in slices.iter_mut().zip(planar.enumerate().filter(|(channel, _)| group.contains(channel))) {
        *slice = samples;
        channel_count += 1;
    }
    (slices, channel_count)
}

impl MultibandLimiter {
    /// IN, 3 bands split at 120 and 800 hertz, linked in stereo, every band at −12 decibels with a 100 milliseconds
    /// RELEASE, CEILING −1 decibel true peak, LOOK-AHEAD 1.5 milliseconds.
    pub fn new() -> MultibandLimiter {
        let band = Band { threshold_decibels: -12.0, release_milliseconds: 100.0, makeup_decibels: 0.0, solo: false, bypass: false };
        MultibandLimiter {
            controls: Controls {
                insert: true,
                bands: MINIMUM_BANDS,
                link: Link::Stereo,
                corner_hertz: [120.0, 800.0, 3000.0, 8000.0],
                band: [band; MAXIMUM_BANDS],
                ceiling_decibels_true_peak: -1.0,
                lookahead_milliseconds: 1.5,
            },
            crossover: M418::new(),
            shape: None,
            groups: Vec::new(),
            band_audio: Vec::new(),
            band_limiters: Vec::new(),
            ceiling_limiters: Vec::new(),
        }
    }

    /// Gives the corner frequencies in use, rising. Why: the knobs may be set in any order (a host restores them one at
    /// a time), but the split needs each point above the one below it.
    pub fn corners(&self) -> Vec<f64> {
        let mut corners = self.controls.corner_hertz[..self.controls.bands - 1].to_vec();
        corners.sort_by(f64::total_cmp);
        for point in 1..corners.len() {
            corners[point] = corners[point].max(corners[point - 1] + 1.0);
        }
        corners
    }

    /// Hands the band count and the corner frequencies to the crossover, which designs its filters again.
    fn tune(&mut self) {
        self.crossover.ways = self.controls.bands;
        for (point, corner) in self.corners().into_iter().enumerate() {
            self.crossover.crossover_hertz[point] = corner;
        }
        // an empty change designs the fields as they are; rising corners are never refused
        let _ = self.crossover.set(&Map::new());
    }

    /// Makes the limiters again when the rate, the channel count, the band count or LINK changed.
    fn fit(&mut self, sample_rate: u32, channel_count: usize) {
        let want = Shape { sample_rate, channels: channel_count, bands: self.controls.bands, link: self.controls.link };
        if self.shape == Some(want) {
            return;
        }
        self.shape = Some(want);
        self.tune();
        self.groups = want.link.groups(channel_count);
        let limiters = |count: usize| (0..count).map(|_| TruePeakLimiter::new()).collect::<Vec<_>>();
        self.band_limiters = (0..want.bands).map(|_| limiters(self.groups.len())).collect();
        self.ceiling_limiters = limiters(self.groups.len());
    }

    /// The latency in samples at `sample_rate`: the band limiters' look-ahead and the final limiter's; 0 when out.
    pub fn latency_samples(&self, sample_rate: u32) -> usize {
        if !self.controls.insert {
            return 0;
        }
        let mut limiter = TruePeakLimiter::new();
        limiter.configure(0.0, self.controls.lookahead_milliseconds, RELEASE_MILLISECONDS.0);
        2 * limiter.lookahead_samples(sample_rate)
    }

    /// The largest gain reduction over the link groups, decibels, to one decimal.
    fn reduction(limiters: &[TruePeakLimiter]) -> f32 {
        let largest = limiters.iter().fold(0f32, |largest, limiter| largest.max(limiter.gain_reduction_decibels()));
        (largest * 10.0).round() / 10.0
    }
}

impl Dsp for MultibandLimiter {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 || channels.is_empty() {
            return;
        }
        if !self.controls.insert {
            // out: straight through; in again starts clean, with no audio left in the delay lines
            self.shape = None;
            self.band_limiters.clear();
            self.ceiling_limiters.clear();
            return;
        }
        self.fit(sample_rate, channels.len());
        let mut input: [&[f32]; MOST_CHANNELS] = [&[]; MOST_CHANNELS];
        for (slice, channel) in input.iter_mut().zip(channels.iter()) {
            *slice = channel;
        }
        self.crossover.split(sample_rate, &input[..channels.len().min(MOST_CHANNELS)], &mut self.band_audio);
        let controls = self.controls;
        let any_solo = controls.band[..controls.bands].iter().any(|band| band.solo);
        for channel in channels.iter_mut() {
            channel.fill(0.0);
        }
        for ((audio, limiters), band) in self.band_audio.iter_mut().zip(&mut self.band_limiters).zip(&controls.band) {
            let threshold = if band.bypass { BYPASS_THRESHOLD_DECIBELS } else { band.threshold_decibels };
            for (group, limiter) in self.groups.iter().zip(limiters) {
                limiter.configure(threshold, controls.lookahead_milliseconds, band.release_milliseconds);
                let (mut slices, channel_count) = group_channels(audio.iter_mut().map(Vec::as_mut_slice), group);
                limiter.process(sample_rate, &mut slices[..channel_count]);
            }
            if any_solo && !band.solo {
                continue;
            }
            let makeup = if band.bypass { 1.0 } else { 10f32.powf(band.makeup_decibels / 20.0) };
            for (output, limited) in channels.iter_mut().zip(audio.iter()) {
                for (sample, part) in output.iter_mut().zip(limited) {
                    *sample += part * makeup;
                }
            }
        }
        // the final limiter's release is the fastest of the bands', so it never holds longer than a band does
        let release = controls.band[..controls.bands].iter().fold(RELEASE_MILLISECONDS.1, |fastest, band| fastest.min(band.release_milliseconds));
        for (group, limiter) in self.groups.iter().zip(&mut self.ceiling_limiters) {
            limiter.configure(controls.ceiling_decibels_true_peak, controls.lookahead_milliseconds, release);
            let (mut slices, channel_count) = group_channels(channels.iter_mut().map(|channel| &mut **channel), group);
            limiter.process(sample_rate, &mut slices[..channel_count]);
        }
    }

    fn settings(&self) -> Value {
        let controls = &self.controls;
        let mut map = Map::new();
        map.insert("insert".into(), json!(controls.insert));
        map.insert("bands".into(), json!(controls.bands));
        map.insert("link".into(), json!(controls.link.word()));
        map.insert("ceiling_dbtp".into(), json!(controls.ceiling_decibels_true_peak));
        map.insert("lookahead_ms".into(), json!(controls.lookahead_milliseconds));
        for (point, corner) in controls.corner_hertz.iter().enumerate() {
            map.insert(format!("corner_{}_hz", point + 1), json!(corner));
        }
        for (index, band) in controls.band.iter().enumerate() {
            let number = index + 1;
            map.insert(format!("threshold_{number}_db"), json!(band.threshold_decibels));
            map.insert(format!("release_{number}_ms"), json!(band.release_milliseconds));
            map.insert(format!("makeup_{number}_db"), json!(band.makeup_decibels));
            map.insert(format!("solo_{number}"), json!(band.solo));
            map.insert(format!("bypass_{number}"), json!(band.bypass));
        }
        Value::Object(map)
    }

    /// Changes the controls named; nothing changes when one is wrong.
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        let mut next = self.controls;
        for (key, value) in changes {
            match key.as_str() {
                "insert" => next.insert = flag(key, value)?,
                "bands" => next.bands = number(key, value, (MINIMUM_BANDS as f32, MAXIMUM_BANDS as f32))?.round() as usize,
                "link" => {
                    next.link = match value.as_str() {
                        Some("mono") => Link::Mono,
                        Some("stereo") => Link::Stereo,
                        Some("surround") => Link::Surround,
                        _ => return Err("link must be mono, stereo or surround".into()),
                    }
                }
                "ceiling_dbtp" => next.ceiling_decibels_true_peak = number(key, value, CEILING_DECIBELS_TRUE_PEAK)?,
                "lookahead_ms" => next.lookahead_milliseconds = number(key, value, LOOKAHEAD_MILLISECONDS)?,
                other => {
                    if let Some(point) = numbered(other, "corner_", "_hz", MAXIMUM_BANDS - 1) {
                        next.corner_hertz[point] = value.as_f64().filter(|hertz| (CORNER_HERTZ.0..=CORNER_HERTZ.1).contains(hertz)).ok_or_else(|| format!("{key} must be {} … {}", CORNER_HERTZ.0, CORNER_HERTZ.1))?;
                    } else if let Some(band) = numbered(other, "threshold_", "_db", MAXIMUM_BANDS) {
                        next.band[band].threshold_decibels = number(key, value, THRESHOLD_DECIBELS)?;
                    } else if let Some(band) = numbered(other, "release_", "_ms", MAXIMUM_BANDS) {
                        next.band[band].release_milliseconds = number(key, value, RELEASE_MILLISECONDS)?;
                    } else if let Some(band) = numbered(other, "makeup_", "_db", MAXIMUM_BANDS) {
                        next.band[band].makeup_decibels = number(key, value, MAKEUP_DECIBELS)?;
                    } else if let Some(band) = numbered(other, "solo_", "", MAXIMUM_BANDS) {
                        next.band[band].solo = flag(key, value)?;
                    } else if let Some(band) = numbered(other, "bypass_", "", MAXIMUM_BANDS) {
                        next.band[band].bypass = flag(key, value)?;
                    } else {
                        return Err(format!("M466X has no control '{key}'"));
                    }
                }
            }
        }
        let retune = next.bands != self.controls.bands || next.corner_hertz != self.controls.corner_hertz;
        self.controls = next;
        if retune {
            self.tune();
        }
        Ok(())
    }

    /// `lamp` (IN); for each band its gain reduction (`gr_db_1` …), its lamp at 1 decibel or more (`lim_1` …) and its
    /// needle (`needle_1` …: 0 = none, down the scale as it limits); the final limiter's (`gr_db`, `lim`); `latency` in
    /// samples.
    fn meters(&self) -> Value {
        let insert = self.controls.insert;
        let mut map = Map::new();
        map.insert("lamp".into(), json!(insert));
        for band in 0..MAXIMUM_BANDS {
            let number = band + 1;
            let reduction = self.band_limiters.get(band).map_or(0.0, |limiters| Self::reduction(limiters));
            map.insert(format!("gr_db_{number}"), json!(reduction));
            map.insert(format!("lim_{number}"), json!(reduction >= 1.0));
            map.insert(format!("needle_{number}"), json!(-reduction));
        }
        let reduction = Self::reduction(&self.ceiling_limiters);
        map.insert("gr_db".into(), json!(reduction));
        map.insert("lim".into(), json!(reduction >= 1.0));
        map.insert("latency".into(), json!(self.latency_samples(self.shape.map_or(48_000, |shape| shape.sample_rate))));
        Value::Object(map)
    }
    fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
        visit("lamp", super::flag_meter(self.controls.insert));
        for (band, [gain_reduction, limiting, needle]) in BAND_METERS.iter().enumerate() {
            let reduction = self.band_limiters.get(band).map_or(0.0, |limiters| Self::reduction(limiters));
            visit(gain_reduction, reduction);
            visit(limiting, super::flag_meter(reduction >= 1.0));
            visit(needle, -(reduction));
        }
        let reduction = Self::reduction(&self.ceiling_limiters);
        visit("gr_db", reduction);
        visit("lim", super::flag_meter(reduction >= 1.0));
        visit("latency", self.latency_samples(self.shape.map_or(48_000, |shape| shape.sample_rate)) as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::truepeak::decibels_true_peak;
    use crate::truepeak::tests::programme;

    const RATE: u32 = 48_000;

    fn limiter(settings: Value) -> MultibandLimiter {
        let mut limiter = MultibandLimiter::new();
        limiter.set(settings.as_object().unwrap()).unwrap();
        limiter
    }

    /// Runs `planar` through `limiter` in 256-frame blocks, as a host does.
    fn run(limiter: &mut MultibandLimiter, planar: &mut [Vec<f32>]) {
        let frame_count = planar[0].len();
        for start in (0..frame_count).step_by(256) {
            let end = (start + 256).min(frame_count);
            let mut channels: Vec<&mut [f32]> = planar.iter_mut().map(|channel| &mut channel[start..end]).collect();
            limiter.process(RATE, &mut channels);
        }
    }

    fn tone(frequency: f64, amplitude: f32, frames: usize) -> Vec<f32> {
        (0..frames).map(|frame| amplitude * (std::f64::consts::TAU * frequency * frame as f64 / RATE as f64).sin() as f32).collect()
    }

    fn decibels(samples: &[f32]) -> f64 {
        10.0 * (samples.iter().map(|sample| (*sample as f64).powi(2)).sum::<f64>() / samples.len() as f64).max(1e-30).log10()
    }

    /// Every band bypassed or well under threshold, so no limiter acts.
    fn open(bands: usize) -> Value {
        let mut settings = json!({"bands": bands, "ceiling_dbtp": 0.0});
        for number in 1..=MAXIMUM_BANDS {
            settings[format!("threshold_{number}_db")] = json!(0.0);
        }
        settings
    }

    /// Flat-sum null test: with no limiting the output is the crossover's own sum (an all-pass) delayed by the latency,
    /// to the sample, for 3, 4 and 5 bands.
    #[test]
    fn with_no_limiting_the_output_nulls_against_the_crossover_sum() {
        for bands in MINIMUM_BANDS..=MAXIMUM_BANDS {
            let mut limiter = limiter(open(bands));
            let source = tone(61.0, 0.05, 9600).iter().zip(tone(1234.0, 0.05, 9600)).zip(tone(9100.0, 0.05, 9600)).map(|((low, middle), high)| low + middle + high).collect::<Vec<f32>>();
            let mut output = vec![source.clone()];
            run(&mut limiter, &mut output);
            let mut crossover = M418::new();
            crossover.ways = bands;
            for (point, corner) in limiter.corners().into_iter().enumerate() {
                crossover.crossover_hertz[point] = corner;
            }
            let mut reference = source.clone();
            crossover.process(RATE, &mut [&mut reference]);
            let latency = limiter.latency_samples(RATE);
            let residual: Vec<f32> = (latency..source.len()).map(|frame| output[0][frame] - reference[frame - latency]).collect();
            assert!(decibels(&residual) < -100.0, "{bands} bands: residual {} decibels", decibels(&residual));
        }
    }

    /// The bands sum flat: the impulse response's magnitude is 0 ± 0.1 decibels from 20 hertz to 20 kilohertz.
    #[test]
    fn with_no_limiting_the_magnitude_is_flat() {
        for bands in MINIMUM_BANDS..=MAXIMUM_BANDS {
            let mut limiter = limiter(open(bands));
            let mut output = vec![vec![0f32; 1 << 16]];
            output[0][0] = 0.25;
            run(&mut limiter, &mut output);
            for step in 0..=120 {
                let frequency = 20.0 * 1000f64.powf(step as f64 / 120.0);
                let (mut real, mut imaginary) = (0f64, 0f64);
                for (frame, sample) in output[0].iter().enumerate() {
                    let angle = std::f64::consts::TAU * frequency * frame as f64 / RATE as f64;
                    real += *sample as f64 * angle.cos();
                    imaginary -= *sample as f64 * angle.sin();
                }
                let magnitude = 20.0 * ((real * real + imaginary * imaginary).sqrt() / 0.25).log10();
                assert!(magnitude.abs() <= 0.1, "{bands} bands: {magnitude:.3} decibels at {frequency:.0} hertz");
            }
        }
    }

    /// The ceiling holds on a sweep and on a programme full of inter-sample overs, with makeup pushing every band.
    #[test]
    fn the_ceiling_holds_on_a_true_peak_sweep() {
        let frames = 4 * RATE as usize;
        let mut phase = 0f64;
        let sweep: Vec<f32> = (0..frames)
            .map(|frame| {
                phase += std::f64::consts::TAU * 20.0 * 1000f64.powf(frame as f64 / frames as f64) / RATE as f64;
                phase.sin() as f32
            })
            .collect();
        let quarter_rate: Vec<f32> = (0..RATE as usize).map(|frame| (std::f64::consts::SQRT_2 * (std::f64::consts::FRAC_PI_2 * frame as f64 + std::f64::consts::FRAC_PI_4).sin()) as f32).collect();
        for source in [vec![sweep.clone(), sweep], vec![quarter_rate.clone(), quarter_rate], programme()] {
            for (ceiling, bands, lookahead, makeup) in [(-1.0, 3, 1.5, 0.0), (-6.0, 4, 0.5, 12.0), (0.0, 5, 5.0, 20.0), (-12.0, 5, 1.0, 20.0)] {
                let mut settings = json!({"ceiling_dbtp": ceiling, "bands": bands, "lookahead_ms": lookahead});
                for number in 1..=MAXIMUM_BANDS {
                    settings[format!("makeup_{number}_db")] = json!(makeup);
                }
                let mut output = source.clone();
                run(&mut limiter(settings), &mut output);
                for (channel, samples) in output.iter().enumerate() {
                    let true_peak = decibels_true_peak(samples);
                    assert!(true_peak <= ceiling + 0.1, "ceiling {ceiling} with {bands} bands: channel {channel} reads {true_peak:.3}");
                }
            }
        }
    }

    /// 5.1: a loud left front turns every main down by the same gain and leaves the LFE alone; a loud LFE leaves the
    /// mains alone.
    #[test]
    fn five_point_one_links_the_mains_and_keeps_the_low_frequency_effects_channel_apart() {
        assert_eq!(Link::Surround.groups(6), vec![vec![0, 1, 2, 4, 5], vec![3]]);
        let settings = json!({"link": "surround", "ceiling_dbtp": 0.0});
        let quiet = tone(50.0, 0.05, RATE as usize);
        let loud = tone(50.0, 0.9, RATE as usize);
        let level = |output: &[Vec<f32>], channel: usize| decibels(&output[channel][RATE as usize / 2..]) - decibels(&quiet[RATE as usize / 2..]);
        for loud_channel in [0, LOW_FREQUENCY_EFFECTS_CHANNEL] {
            let mut output: Vec<Vec<f32>> = (0..6).map(|channel| if channel == loud_channel { loud.clone() } else { quiet.clone() }).collect();
            let mut limiter = limiter(settings.clone());
            run(&mut limiter, &mut output);
            for channel in (0..6).filter(|channel| *channel != loud_channel) {
                let linked = loud_channel != LOW_FREQUENCY_EFFECTS_CHANNEL && channel != LOW_FREQUENCY_EFFECTS_CHANNEL;
                if linked {
                    assert!(level(&output, channel) < -8.0, "channel {channel} follows channel {loud_channel}: {}", level(&output, channel));
                } else {
                    assert!(level(&output, channel).abs() < 0.2, "channel {channel} apart from channel {loud_channel}: {}", level(&output, channel));
                }
            }
            assert_eq!(limiter.meters()["lim_1"], true);
        }
    }

    /// Stereo links each pair; mono links nothing.
    #[test]
    fn stereo_and_mono_links() {
        for (link, right_follows) in [("stereo", true), ("mono", false)] {
            let mut output = vec![tone(50.0, 0.9, 24_000), tone(50.0, 0.05, 24_000), tone(50.0, 0.05, 24_000)];
            run(&mut limiter(json!({"link": link})), &mut output);
            assert_eq!(decibels(&output[1][12_000..]) < -35.0, right_follows, "{link}");
            assert!((decibels(&output[2][12_000..]) - decibels(&tone(50.0, 0.05, 12_000))).abs() < 0.2, "{link}: the third channel is not in the pair");
        }
    }

    /// Each band limits on its own: a loud bass leaves the treble's level alone; SOLO and BYPASS do what they say.
    #[test]
    fn bands_limit_on_their_own_and_solo_and_bypass_work() {
        let bass = tone(40.0, 0.9, RATE as usize);
        let treble = tone(6000.0, 0.05, RATE as usize);
        let mixed: Vec<f32> = bass.iter().zip(&treble).map(|(low, high)| low + high).collect();
        let half = RATE as usize / 2;
        let through = |settings: Value| {
            let mut output = vec![mixed.clone()];
            let mut limiter = limiter(settings);
            run(&mut limiter, &mut output);
            (output.remove(0), limiter.meters())
        };
        let (high_only, meters) = through(json!({"solo_3": true}));
        assert!((decibels(&high_only[half..]) - decibels(&treble[half..])).abs() < 0.2, "the treble is not turned down by the bass");
        assert!(meters["gr_db_1"].as_f64().unwrap() > 6.0, "{meters}");
        assert_eq!(meters["gr_db_3"], 0.0);
        let (limited, _) = through(json!({"solo_1": true}));
        let (bypassed, meters) = through(json!({"solo_1": true, "bypass_1": true}));
        assert!(decibels(&bypassed[half..]) - decibels(&limited[half..]) > 6.0);
        assert_eq!(meters["gr_db_1"], 0.0);
    }

    /// Out is straight through with no latency; in, the latency is LOOK-AHEAD twice.
    #[test]
    fn latency_and_out() {
        let limiter_in = limiter(json!({"lookahead_ms": 2.0}));
        assert_eq!(limiter_in.latency_samples(RATE), 192);
        let mut limiter_out = limiter(json!({"insert": false}));
        let source = tone(1000.0, 0.9, 1000);
        let mut output = vec![source.clone()];
        run(&mut limiter_out, &mut output);
        assert_eq!(output[0], source);
        assert_eq!(limiter_out.meters()["latency"], 0);
    }

    /// Settings come back as they were set, in any order of the corner frequencies; a wrong one changes nothing.
    #[test]
    fn settings_round_trip_and_are_checked() {
        let mut first = limiter(json!({"bands": 5, "corner_1_hz": 5000.0, "corner_2_hz": 90.0, "link": "surround", "makeup_4_db": 3.0, "solo_2": true}));
        assert_eq!(first.corners(), vec![90.0, 3000.0, 5000.0, 8000.0]);
        let mut copy = MultibandLimiter::new();
        copy.set(first.settings().as_object().unwrap()).unwrap();
        assert_eq!(copy.settings(), first.settings());
        let before = first.settings();
        for wrong in [json!({"bands": 2}), json!({"bands": 4, "threshold_1_db": 3.0}), json!({"link": "quad"}), json!({"solo_6": true})] {
            assert!(first.set(wrong.as_object().unwrap()).is_err(), "{wrong}");
            assert_eq!(first.settings(), before);
        }
    }
}
