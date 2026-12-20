// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Crosstalk cancellation (XTC (crosstalk cancellation)), the library under the M705C: the geometry, the head
//! shadow, and Colin Fahy's crosstalk_cancellation (2016, MIT (Massachusetts Institute of Technology) licence, kept
//! unchanged in `inserts/reference/crosstalk_cancellation/`) rewritten in Rust, step for step, for files (user,
//! 2026-12-12: "if we can find a rust library or rewrite the python"; no XTC crate was found, so this is the
//! rewrite). The live insert is `ctc.rs`; the notes (both XTCs, worked numbers, references) are
//! `inserts/reference/XTC.md`.
//!
//! What the Python does, and so `cancel_file`:
//!
//! 1. `compute_geometry`: S = half the speaker spacing, L = the listener's distance from the speakers' midpoint,
//!    r = head radius. d1 = √(L² + (S − r)²) near ear; θ = acos(S / √(L² + S²)); Δd = r(π − 2θ) round the head;
//!    d2 = d1 + Δd far ear; the azimuth atan(S / L) sets the head shadow.
//! 2. `cancel_crosstalk`: delay Δd / 343.2 seconds, attenuation d1 / d2, the reference = the channel's peak.
//! 3. `recursive_cancel`: invert, `fractional_delay`, `filtfilt` the head shadow, attenuate; again on that, until a
//!    copy's peak is under −70 decibels of the reference (that last copy is dropped: the generator `return`s it).
//!    Copies 0, 2, 4 … go to the far ear's channel, 1, 3, 5 … to the near one.
//! 4. `process_file`: each channel = itself + its own near copies + the other channel's far copies, zero-padded to
//!    the longest, then the whole file normalised (peak + 0.00003).
//!
//! Kept as the Python has them, on purpose (so the output matches): `fractional_delay` pads round(i) zeros then
//! convolves with [f, i − f] (not [f, 1 − f]) and puts the peak back where it was; `filtfilt` runs the shelf
//! forward and back (zero phase, the shelf squared), scipy's odd padding of 3 × 2 samples and steady-state start.
//! Not kept: the Python resamples to 44.1 kilohertz first; here the file's own rate is used (the geometry is in
//! seconds).

use std::f64::consts::PI;

/// The speed of sound the Python uses, metres a second.
pub const SPEED_OF_SOUND: f64 = 343.2;
/// `recursive_cancel`'s stop: a copy's peak under this, decibels from the channel's peak.
pub const THRESHOLD_DECIBELS: f64 = -70.0;

/// Where the speakers and the listener are, metres (the Python's -s, -l, -e).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geometry {
    /// between the two speakers (-s, `spkr_to_spkr`)
    pub speaker_spacing_metres: f64,
    /// from the speakers' midpoint to the head (-l, `lstnr_to_spkr`)
    pub listener_distance_metres: f64,
    /// ear to ear, the head's diameter (-e, `ear_to_ear`)
    pub head_diameter_metres: f64,
}

impl Geometry {
    /// The Python's defaults: laptop speakers a foot apart, 22 inches away, a 21.5 centimetre head.
    pub const PYTHON: Geometry =
        Geometry { speaker_spacing_metres: 0.3048, listener_distance_metres: 0.5588, head_diameter_metres: 0.215 };
}

/// What the geometry gives (`compute_geometry` and `cancel_crosstalk`'s first lines).
#[derive(Clone, Copy, Debug)]
pub struct Paths {
    /// speaker to the near ear, metres (the Python's d1)
    pub near_ear_metres: f64,
    /// speaker to the far ear, metres (the Python's d2)
    pub far_ear_metres: f64,
    /// the azimuth to the speaker, radians (the head shadow's angle)
    pub azimuth: f64,
}

impl Paths {
    /// Δd, the extra path round the head, metres
    pub fn path_difference(&self) -> f64 {
        self.far_ear_metres - self.near_ear_metres
    }
    /// the crosstalk's delay, seconds
    pub fn delay_seconds(&self) -> f64 {
        self.path_difference().abs() / SPEED_OF_SOUND
    }
    /// the crosstalk's level (inverse distance), as a gain
    pub fn attenuation(&self) -> f64 {
        self.near_ear_metres / self.far_ear_metres
    }
}

/// The Python's `compute_geometry`.
pub fn geometry(placement: Geometry) -> Paths {
    let half_spacing = placement.speaker_spacing_metres / 2.0;
    let listener_distance = placement.listener_distance_metres;
    let head_radius = placement.head_diameter_metres / 2.0;
    let theta = (half_spacing / (listener_distance * listener_distance + half_spacing * half_spacing).sqrt()).acos();
    let path_difference = head_radius * (PI - 2.0 * theta);
    let near_ear_metres = (listener_distance * listener_distance
        + (half_spacing - head_radius) * (half_spacing - head_radius))
        .sqrt();
    Paths {
        near_ear_metres,
        far_ear_metres: near_ear_metres + path_difference,
        azimuth: (half_spacing / listener_distance).atan(),
    }
}

/// The Python's `headshadow_filter_coefficients` (Zölzer, DAFX (Digital Audio Effects) 2011, pages 155-157): a
/// one-pole shelf, 1 at direct current and alpha at the top. Returns (input gain, previous input gain, previous
/// output gain) for output = input gain × input + previous input gain × previous input − previous output gain ×
/// previous output (the textbook's b0, b1, a1).
pub fn head_shadow(azimuth: f64, head_radius: f64, sample_rate: f64) -> (f64, f64, f64) {
    let theta = azimuth + PI / 2.0;
    let (theta_at_minimum, alpha_minimum) = (2.618, 0.5);
    let corner_angular_frequency = SPEED_OF_SOUND / head_radius;
    let alpha = 1.0
        + alpha_minimum / 2.0
        + (1.0 - alpha_minimum / 2.0) * (theta * PI / theta_at_minimum).cos();
    let frequency_ratio = corner_angular_frequency / sample_rate;
    (
        (alpha + frequency_ratio) / (1.0 + frequency_ratio),
        (-alpha + frequency_ratio) / (1.0 + frequency_ratio),
        -(1.0 - frequency_ratio) / (1.0 + frequency_ratio),
    )
}

/// Spatial Intercom's per-user XTC settings (`XTCSettings`, Admin › Users › user › XTC), centimetres. It sends them
/// to its C++ `advanced_binaural_decoder` (`remote.set('xtc', …)`); that DSP (digital signal processing) is not
/// public, so what it does with them is not known. The three distances are exactly the Python's three, so the
/// M705C takes them as they are (see `to_geometry`). Spatial Intercom's own key for each field is in brackets.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpatialIntercom {
    /// XTC on the binaural decoder's output (Enable for Binaural; `enabled_bin`)
    pub enabled_binaural: bool,
    /// XTC on the stereo "ref" bus, stereo sources that skip the binaural rendering (Enable for Stereo; `enabled_st`)
    pub enabled_stereo: bool,
    /// between the two speakers, centimetres (`dist_spk`)
    pub speaker_spacing_centimetres: f64,
    /// ear to ear, centimetres (`dist_ears`)
    pub head_diameter_centimetres: f64,
    /// from the speakers' midpoint to the head, centimetres (`dist_listener`)
    pub listener_distance_centimetres: f64,
    /// sent to the DSP, not on the editor, undocumented (a filter length or a precision?); carried, not used
    pub accuracy: f64,
}

impl Default for SpatialIntercom {
    /// Its defaults: a desk, speakers 42 centimetres apart, the listener 60 centimetres away, a 21.5 centimetre
    /// head, both paths off.
    fn default() -> Self {
        SpatialIntercom {
            enabled_binaural: false,
            enabled_stereo: false,
            speaker_spacing_centimetres: 42.0,
            head_diameter_centimetres: 21.5,
            listener_distance_centimetres: 60.0,
            accuracy: 1000.0,
        }
    }
}

impl SpatialIntercom {
    pub fn to_geometry(&self) -> Geometry {
        Geometry {
            speaker_spacing_metres: self.speaker_spacing_centimetres / 100.0,
            listener_distance_metres: self.listener_distance_centimetres / 100.0,
            head_diameter_metres: self.head_diameter_centimetres / 100.0,
        }
    }
}

/// The rooms, as Spatial Intercom names them, and their badge colours (its `roomcolors`).
pub const ROOMS: [(&str, &str); 5] = [("A", "red"), ("B", "blue"), ("C", "green"), ("D", "pink"), ("E", "amber")];

/// One of Spatial Intercom's rooms (`RoomData`, Admin › Rooms › ROOM A … E; `rooms_defs.ts` `defaultRoom`). Its
/// `advanced_spatializer` (C++, not public) encodes each input that is in a room to 3rd-order Ambisonics with
/// reflections off the room's six surfaces; these are its controls (`remote.set('reflections' | 'shape' | 'attn' |
/// 'highshelf' | 'lowshelf')`). Every input in a room, every user's default room and every M705C names one of these
/// (user, 2026-12-12: "its important that there is a room designation there … this should be applied to this as
/// well"). Units are as Spatial Intercom gives them (size unnamed, probably metres; the rest proportions 0 … 1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    /// A … E
    pub letter: &'static str,
    /// Algorithm › Enable Room Simulation (default off)
    pub enabled: bool,
    /// Algorithm › Reflection count, 0 … 236 (sent only while enabled)
    pub reflections: f64,
    /// Room Shape › Room Size 5 … 20 (default 10), Depth, Height, Width 0 … 1 (default 0.5)
    pub size: f64,
    pub depth: f64,
    pub height: f64,
    pub width: f64,
    /// Attenuation of each surface 0 … 1 (default 0): front, back, left, right, ceiling, floor (`attn` on the wire)
    pub attenuation: [f64; 6],
    /// High Band (a high shelf on the reflections): 1000 … 10000 hertz (default 8000), −15 … +5 decibels (default 0)
    pub high_frequency_hertz: f64,
    pub high_gain_decibels: f64,
    /// Low Band (a low shelf): 20 … 600 hertz (default 100), −15 … +5 decibels (default 0)
    pub low_frequency_hertz: f64,
    pub low_gain_decibels: f64,
}

/// The attenuation keys, in `Room::attenuation`'s order.
pub const WALLS: [&str; 6] = ["front", "back", "left", "right", "ceiling", "floor"];

impl Room {
    /// `defaultRoom(letter)`; None for a letter that is not A … E.
    pub fn new(letter: &str) -> Option<Room> {
        let letter = ROOMS.iter().find(|(room_letter, _)| room_letter.eq_ignore_ascii_case(letter.trim()))?.0;
        Some(Room {
            letter,
            enabled: false,
            reflections: 0.0,
            size: 10.0,
            depth: 0.5,
            height: 0.5,
            width: 0.5,
            attenuation: [0.0; 6],
            high_frequency_hertz: 8000.0,
            high_gain_decibels: 0.0,
            low_frequency_hertz: 100.0,
            low_gain_decibels: 0.0,
        })
    }

    /// The badge colour (A red, B blue, C green, D pink, E amber).
    pub fn colour(&self) -> &'static str {
        ROOMS.iter().find(|(room_letter, _)| *room_letter == self.letter).map_or("red", |room| room.1)
    }

    /// As Spatial Intercom sends it (`node.rooms`, `-rooms.modify`); the keys are its wire names.
    pub fn to_json(&self) -> serde_json::Value {
        let attenuation: serde_json::Map<String, serde_json::Value> = WALLS
            .iter()
            .zip(self.attenuation)
            .map(|(wall, level)| (wall.to_string(), level.into()))
            .collect();
        serde_json::json!({"letter": self.letter, "enabled": self.enabled, "reflections": self.reflections,
            "room": {"size": self.size, "depth": self.depth, "height": self.height, "width": self.width},
            "attn": attenuation,
            "eq": {"high": {"freq": self.high_frequency_hertz, "gain": self.high_gain_decibels},
                   "low": {"freq": self.low_frequency_hertz, "gain": self.low_gain_decibels}}})
    }

    /// Changes from a Spatial Intercom `RoomData` (whole or in part), each value checked against its slider's range.
    /// A `letter` in it moves the room.
    pub fn set_json(&mut self, settings: &serde_json::Value) -> Result<(), String> {
        let settings_object = settings.as_object().ok_or("a room is an object (RoomData)")?;
        let mut updated = *self;
        let checked_number = |path: &str, value: &serde_json::Value, lowest: f64, highest: f64| -> Result<f64, String> {
            let number = value.as_f64().ok_or_else(|| format!("room {path} must be a number"))?;
            if (lowest..=highest).contains(&number) {
                Ok(number)
            } else {
                Err(format!("room {path} {number} is outside {lowest} … {highest}"))
            }
        };
        let nested_object = |key: &str| {
            settings_object
                .get(key)
                .map(|value| value.as_object().ok_or_else(|| format!("room {key} must be an object")))
                .transpose()
        };
        for (key, value) in settings_object {
            match key.as_str() {
                "letter" => {
                    updated.letter = Room::new(value.as_str().unwrap_or(""))
                        .ok_or_else(|| format!("room letter {value} is not one of A … E"))?
                        .letter
                }
                "enabled" => updated.enabled = value.as_bool().ok_or("room enabled must be true or false")?,
                "reflections" => updated.reflections = checked_number(key, value, 0.0, 236.0)?.round(),
                "room" | "attn" | "eq" => {}
                _ => return Err(format!("a room has no '{key}'")),
            }
        }
        if let Some(shape) = nested_object("room")? {
            for (key, value) in shape {
                match key.as_str() {
                    "size" => updated.size = checked_number("size", value, 5.0, 20.0)?,
                    "depth" => updated.depth = checked_number("depth", value, 0.0, 1.0)?,
                    "height" => updated.height = checked_number("height", value, 0.0, 1.0)?,
                    "width" => updated.width = checked_number("width", value, 0.0, 1.0)?,
                    _ => return Err(format!("a room's shape has no '{key}'")),
                }
            }
        }
        if let Some(attenuations) = nested_object("attn")? {
            for (key, value) in attenuations {
                let wall_index =
                    WALLS.iter().position(|wall| wall == key).ok_or_else(|| format!("a room has no wall '{key}'"))?;
                updated.attenuation[wall_index] = checked_number(key, value, 0.0, 1.0)?;
            }
        }
        if let Some(equaliser) = nested_object("eq")? {
            for (band, band_value) in equaliser {
                let band_settings =
                    band_value.as_object().ok_or_else(|| format!("room eq {band} must be an object"))?;
                for (key, value) in band_settings {
                    match (band.as_str(), key.as_str()) {
                        ("high", "freq") => {
                            updated.high_frequency_hertz = checked_number("eq.high.freq", value, 1000.0, 10000.0)?
                        }
                        ("high", "gain") => updated.high_gain_decibels = checked_number("eq.high.gain", value, -15.0, 5.0)?,
                        ("low", "freq") => updated.low_frequency_hertz = checked_number("eq.low.freq", value, 20.0, 600.0)?,
                        ("low", "gain") => updated.low_gain_decibels = checked_number("eq.low.gain", value, -15.0, 5.0)?,
                        _ => return Err(format!("a room's eq has no '{band}.{key}'")),
                    }
                }
            }
        }
        *self = updated;
        Ok(())
    }
}

fn peak(samples: &[f64]) -> f64 {
    samples.iter().fold(0.0, |largest, sample| largest.max(sample.abs()))
}

/// `audio.delay`: round(sample count) zeros in front.
fn delay(signal: &[f64], sample_count: f64) -> Vec<f64> {
    let sample_count = sample_count.round().max(0.0) as usize;
    let mut output = vec![0.0; sample_count + signal.len()];
    output[sample_count..].copy_from_slice(signal);
    output
}

/// `audio.fractional_delay` (mode 'conv'), quirks and all.
fn fractional_delay(signal: &[f64], time: f64, sample_rate: f64) -> Vec<f64> {
    let samples = time * sample_rate;
    if samples.fract() == 0.0 {
        return delay(signal, samples);
    }
    let reference = peak(signal);
    let (fraction, whole) = (samples.fract(), samples.trunc());
    let delayed = delay(signal, whole);
    // np.convolve(delayed, [fraction, whole - fraction], "same"): a 2-tap kernel, "same" keeps the first
    // length(delayed) of the full convolution
    let mut output: Vec<f64> = (0..delayed.len())
        .map(|sample_index| {
            fraction * delayed[sample_index]
                + if sample_index > 0 { (whole - fraction) * delayed[sample_index - 1] } else { 0.0 }
        })
        .collect();
    let output_peak = peak(&output);
    if output_peak > 0.0 {
        output.iter_mut().for_each(|sample| *sample *= reference / output_peak);
    }
    output
}

/// One pass of a first-order filter (scipy `lfilter`, transposed direct form II) from state `state`.
fn linear_filter(
    input_gain: f64,
    previous_input_gain: f64,
    previous_output_gain: f64,
    input: &[f64],
    mut state: f64,
) -> Vec<f64> {
    input
        .iter()
        .map(|&sample| {
            let output = input_gain * sample + state;
            state = previous_input_gain * sample - previous_output_gain * output;
            output
        })
        .collect()
}

/// scipy `filtfilt(b, a, x)` for a first-order filter: odd padding of 3 × maximum(length a, length b) = 6
/// samples, the steady-state start (`lfilter_zi`) scaled by the edge, forward, then backward.
pub fn zero_phase_filter(input_gain: f64, previous_input_gain: f64, previous_output_gain: f64, input: &[f64]) -> Vec<f64> {
    let sample_count = input.len();
    let padding = 6;
    if sample_count <= padding {
        // scipy refuses (the length of the input must be more than the padding); the Python never gets here with
        // real audio
        return input.to_vec();
    }
    let initial_state = (previous_input_gain - previous_output_gain * input_gain) / (1.0 + previous_output_gain);
    let mut extended = Vec::with_capacity(sample_count + 2 * padding);
    extended.extend((1..=padding).rev().map(|offset| 2.0 * input[0] - input[offset]));
    extended.extend_from_slice(input);
    extended.extend((2..padding + 2).map(|offset| 2.0 * input[sample_count - 1] - input[sample_count - offset]));
    let forward = linear_filter(input_gain, previous_input_gain, previous_output_gain, &extended, initial_state * extended[0]);
    let reversed: Vec<f64> = forward.iter().rev().copied().collect();
    let back = linear_filter(input_gain, previous_input_gain, previous_output_gain, &reversed, initial_state * reversed[0]);
    back.iter().rev().skip(padding).take(sample_count).copied().collect()
}

/// `recursive_cancel`: the cancel copies, in order, until one falls under −70 decibels of `reference` (that one
/// dropped). `maximum_passes` only guards a geometry that would never die away.
fn recursive_cancel(
    signal: &[f64],
    reference: f64,
    delay_seconds: f64,
    attenuation: f64,
    shadow: (f64, f64, f64),
    sample_rate: f64,
    maximum_passes: usize,
) -> Vec<Vec<f64>> {
    let mut copies = Vec::new();
    let mut current = signal.to_vec();
    for _ in 0..maximum_passes {
        let inverted: Vec<f64> =
            fractional_delay(&current, delay_seconds, sample_rate).iter().map(|sample| -sample).collect();
        let mut cancel_copy = zero_phase_filter(shadow.0, shadow.1, shadow.2, &inverted);
        cancel_copy.iter_mut().for_each(|sample| *sample *= attenuation);
        let level_decibels = 20.0 * (peak(&cancel_copy) / reference).log10();
        if level_decibels < THRESHOLD_DECIBELS {
            break;
        }
        copies.push(cancel_copy.clone());
        current = cancel_copy;
    }
    copies
}

/// `audio.sum_signals`: zero-padded to the longest.
fn sum_signals(signals: &[&[f64]]) -> Vec<f64> {
    let longest = signals.iter().map(|signal| signal.len()).max().unwrap_or(0);
    let mut sum = vec![0.0; longest];
    for signal in signals {
        sum.iter_mut().zip(signal.iter()).for_each(|(total, sample)| *total += sample);
    }
    sum
}

/// `cancel_crosstalk`: (near-ear copies summed, far-ear copies summed) for one channel, and how many passes it took.
pub fn cancel_crosstalk(signal: &[f64], paths: Paths, shadow: (f64, f64, f64), sample_rate: f64) -> (Vec<f64>, Vec<f64>, usize) {
    let reference = peak(signal);
    if reference == 0.0 {
        return (Vec::new(), Vec::new(), 0);
    }
    let copies =
        recursive_cancel(signal, reference, paths.delay_seconds(), paths.attenuation(), shadow, sample_rate, 10_000);
    let far_ear_copies: Vec<&[f64]> = copies.iter().step_by(2).map(|copy| copy.as_slice()).collect();
    let near_ear_copies: Vec<&[f64]> = copies.iter().skip(1).step_by(2).map(|copy| copy.as_slice()).collect();
    (sum_signals(&near_ear_copies), sum_signals(&far_ear_copies), copies.len())
}

/// The whole of the Python's `process_file` between reading and writing: a binaural pair in, the speaker feeds out
/// (longer than the input by the cancelling tail, normalised to just under full scale).
pub fn cancel_file(left: &[f64], right: &[f64], sample_rate: f64, placement: Geometry) -> [Vec<f64>; 2] {
    let paths = geometry(placement);
    let shadow = head_shadow(paths.azimuth, placement.head_diameter_metres / 2.0, sample_rate);
    let (left_into_left, left_into_right, _) = cancel_crosstalk(left, paths, shadow, sample_rate);
    let (right_into_right, right_into_left, _) = cancel_crosstalk(right, paths, shadow, sample_rate);
    let mut left_feed = sum_signals(&[&left_into_left, &right_into_left, left]);
    let mut right_feed = sum_signals(&[&left_into_right, &right_into_right, right]);
    let sample_count = left_feed.len().max(right_feed.len());
    left_feed.resize(sample_count, 0.0);
    right_feed.resize(sample_count, 0.0);
    // `audio.write_wav(norm=True)`: normalised to the peak
    let normalising_peak = peak(&left_feed).max(peak(&right_feed)) + 0.00003;
    left_feed.iter_mut().chain(right_feed.iter_mut()).for_each(|sample| *sample /= normalising_peak);
    [left_feed, right_feed]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worked numbers in inserts/reference/XTC.md.
    #[test]
    fn worked_numbers() {
        let to_decibels = |gain: f64| 20.0 * gain.log10();
        let paths = geometry(Geometry::PYTHON);
        assert!((paths.path_difference() - 0.0573).abs() < 0.0005, "{}", paths.path_difference());
        assert!((paths.delay_seconds() * 1e6 - 167.0).abs() < 1.0);
        assert!((to_decibels(paths.attenuation()) + 0.85).abs() < 0.02);
        assert!((paths.delay_seconds() * 48000.0 - 8.0).abs() < 0.05);
        let spatial_intercom = SpatialIntercom::default();
        let paths = geometry(spatial_intercom.to_geometry());
        assert!((paths.path_difference() - 0.0724).abs() < 0.0005, "{}", paths.path_difference());
        assert!((paths.delay_seconds() * 1e6 - 211.0).abs() < 1.0);
        assert!((to_decibels(paths.attenuation()) + 0.98).abs() < 0.02);
        assert!((paths.delay_seconds() * 48000.0 - 10.1).abs() < 0.05);
    }

    #[test]
    fn rooms_as_spatial_intercom_has_them() {
        let mut room = Room::new("c").unwrap();
        assert_eq!((room.letter, room.colour()), ("C", "green"));
        // defaultRoom round trip
        let room_json = room.to_json();
        assert_eq!(room_json["room"]["size"], 10.0);
        assert_eq!(room_json["eq"]["high"]["freq"], 8000.0);
        let mut back = Room::new("A").unwrap();
        back.set_json(&room_json).unwrap();
        assert_eq!(back, room);
        room.set_json(&serde_json::json!({"enabled": true, "reflections": 120, "attn": {"ceiling": 0.4}, "eq": {"low": {"gain": -6}}}))
            .unwrap();
        assert!(room.enabled && room.reflections == 120.0 && room.attenuation[4] == 0.4 && room.low_gain_decibels == -6.0);
        // out of range or unknown: refused, nothing changed
        assert!(room.set_json(&serde_json::json!({"reflections": 300})).is_err());
        assert!(room.set_json(&serde_json::json!({"room": {"size": 4}})).is_err());
        assert!(room.set_json(&serde_json::json!({"attn": {"roof": 0.1}})).is_err());
        assert!(Room::new("F").is_none());
        assert_eq!(room.reflections, 120.0);
    }

    #[test]
    fn zero_phase_filter_is_zero_phase_and_unity_at_direct_current() {
        let (input_gain, previous_input_gain, previous_output_gain) = head_shadow(0.27, 0.1075, 44100.0);
        // a constant through a shelf of unity gain at direct current, forward and back, stays put (scipy's
        // steady-state start)
        let output = zero_phase_filter(input_gain, previous_input_gain, previous_output_gain, &vec![0.5; 64]);
        assert!(output.iter().all(|sample| (sample - 0.5).abs() < 1e-9));
        // a centred click stays centred
        let mut click = vec![0.0; 201];
        click[100] = 1.0;
        let output = zero_phase_filter(input_gain, previous_input_gain, previous_output_gain, &click);
        let peak_index = output
            .iter()
            .enumerate()
            .fold((0, 0.0), |best, (sample_index, sample)| {
                if sample.abs() > best.1 { (sample_index, sample.abs()) } else { best }
            })
            .0;
        assert_eq!(peak_index, 100);
        assert!((0..100).all(|offset| (output[100 - offset] - output[100 + offset]).abs() < 1e-9));
    }

    #[test]
    fn recursion_runs_down_to_minus_70() {
        // a click: about 80 passes at the Python's defaults (−0.85 decibels a pass), then the file is normalised
        let sample_rate = 44100.0;
        let mut click = vec![0.0; 4410];
        for sample_index in 0..32 {
            click[100 + sample_index] = (std::f64::consts::PI * sample_index as f64 / 32.0).sin().powi(2);
        }
        let paths = geometry(Geometry::PYTHON);
        let shadow = head_shadow(paths.azimuth, Geometry::PYTHON.head_diameter_metres / 2.0, sample_rate);
        let (near, far, passes) = cancel_crosstalk(&click, paths, shadow, sample_rate);
        assert!((40..200).contains(&passes), "{passes}");
        // the first copy is upside down on the far side
        assert!(far.iter().fold(0.0f64, |lowest, &sample| lowest.min(sample)) < -0.5);
        assert!(!near.is_empty());
        let [left_feed, right_feed] = cancel_file(&click, &vec![0.0; 4410], sample_rate, Geometry::PYTHON);
        assert_eq!(left_feed.len(), right_feed.len());
        assert!(left_feed.len() > click.len());
        let output_peak = peak(&left_feed).max(peak(&right_feed));
        assert!(output_peak < 1.0 && output_peak > 0.999);
    }
}
