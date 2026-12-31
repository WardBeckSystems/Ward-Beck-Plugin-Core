// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M705C (its id: CTC-1), a crosstalk canceller for a pair of loudspeakers (user, 2026-12-12: "echo cancelation … these should be in
//! the process rack", after github.com/Curly-Mo/crosstalk_cancellation, MIT): each speaker's sound also reaches the far
//! ear, a little later and a little darker; the CTC (crosstalk cancellation) sends each speaker an upside-down copy of the other speaker's feed,
//! late and dark by the same amount, so the copy meets the crosstalk at the far ear and cancels it. Binaural
//! recordings then play over speakers as they do over headphones.
//!
//! The geometry (as the Python's `compute_geometry`): speakers SPEAKERS m apart, the listener DISTANCE m from the line between
//! them, ears HEAD m apart. The near ear hears its speaker over d1, the far ear over d2 = d1 + r(π − 2θ) (round the
//! head), so the crosstalk is (d2 − d1) / c late and d1 / d2 as loud, darkened by the head shadow (the Python's
//! one-pole shelf on the angle to the speaker).
//!
//! The Python sums the cancellation signals one by one until they fall under −70 decibels: each feed minus the other
//! feed's cancelled copy. That series is this recursion, run sample by sample (the delay is never under a sample):
//!
//! ```text
//!   outputLeft = L − A·H·LC·z^−D · outputRight        outputRight = R − A·H·LC·z^−D · outputLeft
//! ```
//!
//! A = d1/d2 × DEPTH, H the head shadow, LC a first-order low cut (LOW CUT hertz) in the cancelling path only: below a
//! few hundred hertz the two ears hear nearly the same thing and cancelling would only pile up bass (the Python
//! normalises the file afterwards; a live stream cannot). The loop gain is kept under 0.95. Channels go in pairs
//! (1/2, 3/4 …), an odd last channel straight through. IN out: straight through.
//!
//! The geometry, the head shadow and the Python itself (rewritten for files, filtfilt and all) are `xtc.rs`; the notes
//! (Spatial Intercom's XTC (crosstalk cancellation), the worked numbers, what live differs from the file version, the references) are
//! `inserts/reference/XTC.md`, the Python and its paper `inserts/reference/crosstalk_cancellation/`.
//!
//! ROOM (user, 2026-12-12: "its important that there is a room designation there"): every CTC-1 says which room its
//! speakers are in, A … E, as Spatial Intercom's users and inputs do (A red, B blue, C green, D pink, E amber). The
//! geometry belongs to that room's speakers, and the reflections of the room decide how well it cancels. Never blank.
//! Each M705C also keeps the five rooms themselves as Spatial Intercom's Rooms page has them (xtc::Room: simulation
//! on/off, reflection count, size/depth/height/width, six surface attenuations, high and low shelves), `rooms` in its
//! settings: kept and handed on with the module; the cancelling does not use them (in Spatial Intercom they drive the
//! encoder's reflections, before the XTC).
//!
//! Spatial Intercom's per-user XTCSettings are taken as they are (centimetres): `dist_spk`, `dist_ears`,
//! `dist_listener`, `enabled_bin` / `enabled_st` (either on = IN), `accuracy` (undocumented there: carried, not used),
//! `room` (the user's room), or all of them as one object under `xtc`.

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};
use std::f32::consts::PI;

const SPEED_OF_SOUND: f32 = super::xtc::SPEED_OF_SOUND as f32;
use super::xtc::{Room, ROOMS};
/// the delay line, samples (≥ the largest crosstalk delay at 192 kilohertz)
const LINE: usize = 1024;

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    speaker_spacing_metres: f32,
    listener_distance_metres: f32,
    head_diameter_metres: f32,
}

/// The Python's compute_geometry (xtc.rs): (near ear distance, far ear distance, θ to the speaker).
fn geometry(geometry_in: Geometry) -> (f32, f32, f32) {
    let paths = super::xtc::geometry(super::xtc::Geometry { speaker_spacing_metres: geometry_in.speaker_spacing_metres as f64, listener_distance_metres: geometry_in.listener_distance_metres as f64, head_diameter_metres: geometry_in.head_diameter_metres as f64 });
    (paths.near_ear_metres as f32, paths.far_ear_metres as f32, paths.azimuth as f32)
}

/// The Python's headshadow_filter_coefficients (xtc.rs): numerator 0, numerator 1, denominator 1 (output = b0 input + b1 input₋₁ − a1 output₋₁).
fn head_shadow_coefficients(theta: f32, head_radius: f32, sample_rate: f32) -> (f32, f32, f32) {
    let (numerator_0, numerator_1, denominator_1) = super::xtc::head_shadow(theta as f64, head_radius as f64, sample_rate as f64);
    (numerator_0 as f32, numerator_1 as f32, denominator_1 as f32)
}

/// One cancelling path's state: the head shadow and the low cut.
#[derive(Clone, Default)]
struct Path {
    shadow_input: f32,
    shadow_output: f32,
    low_cut_input: f32,
    low_cut_output: f32,
}

#[derive(Clone)]
struct Pair {
    /// each output's past, for the other side's cancelling copy
    line: [Vec<f32>; 2],
    path: [Path; 2],
}

impl Pair {
    fn new() -> Pair {
        Pair { line: [vec![0.0; LINE], vec![0.0; LINE]], path: [Path::default(), Path::default()] }
    }
}

/// The M705C Crosstalk Canceller: channels in pairs (1/2, 3/4 …), one geometry for all of them.
pub struct CrosstalkCanceller {
    insert: bool,
    /// which room the speakers are in, A … E
    room: &'static str,
    /// the five rooms, A … E (Spatial Intercom's RoomData)
    rooms: [Room; 5],
    /// Spatial Intercom's `accuracy`, carried
    accuracy: f32,
    geometry_now: Geometry,
    depth: f32,
    low_cut_hertz: f32,
    rate: u32,
    write_position: usize,
    pairs: Vec<Pair>,
    // what the geometry gives at this rate
    delay: f32,
    attenuation: f32,
    head_shadow: (f32, f32, f32),
    low_cut_pole: f32,
    level: f32,
}

impl CrosstalkCanceller {
    /// Makes a crosstalk canceller, IN lit, in room A, with the defaults: speakers 0.3048 m apart, 0.5588 m away, DEPTH 70 %, LOW CUT 200 hertz.
    pub fn new() -> CrosstalkCanceller {
        let mut canceller = CrosstalkCanceller {
            insert: true,
            room: "A",
            rooms: ROOMS.map(|(letter, _)| Room::new(letter).unwrap()),
            accuracy: 1000.0,
            // the Python's defaults: laptop speakers a foot apart, 22 in away, a 21.5 cm head
            geometry_now: Geometry { speaker_spacing_metres: 0.3048, listener_distance_metres: 0.5588, head_diameter_metres: 0.215 },
            depth: 70.0,
            low_cut_hertz: 200.0,
            rate: 0,
            write_position: 0,
            pairs: Vec::new(),
            delay: 1.0,
            attenuation: 0.0,
            head_shadow: (1.0, 0.0, 0.0),
            low_cut_pole: 0.0,
            level: 0.0,
        };
        canceller.design(48000);
        canceller
    }

    fn design(&mut self, sample_rate: u32) {
        let rate = sample_rate as f32;
        let (near_ear_metres, far_ear_metres, theta) = geometry(self.geometry_now);
        self.delay = ((far_ear_metres - near_ear_metres) / SPEED_OF_SOUND * rate).clamp(1.0, (LINE - 2) as f32);
        self.head_shadow = head_shadow_coefficients(theta, self.geometry_now.head_diameter_metres / 2.0, rate);
        // the shelf's loudest (DC is 1, the top is alpha): keep A·|H| (its maximum) under 0.95
        let (numerator_0, numerator_1, denominator_1) = self.head_shadow;
        let highest_gain = ((numerator_0 - numerator_1) / (1.0 - denominator_1)).abs().max(1.0);
        self.attenuation = (near_ear_metres / far_ear_metres * self.depth / 100.0).min(0.95 / highest_gain);
        // the low cut's pole (one-pole high pass, matched)
        self.low_cut_pole = (-2.0 * PI * self.low_cut_hertz / rate).exp();
    }
}

impl InsertProcessor for CrosstalkCanceller {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 {
            return;
        }
        let pairs = channels.len() / 2;
        if sample_rate != self.rate || self.pairs.len() != pairs {
            self.rate = sample_rate;
            self.pairs = vec![Pair::new(); pairs];
            self.write_position = 0;
            self.design(sample_rate);
        }
        if !self.insert {
            return;
        }
        let (numerator_0, numerator_1, denominator_1) = self.head_shadow;
        let (attenuation, low_cut_pole) = (self.attenuation, self.low_cut_pole);
        let whole_delay = self.delay.floor() as usize;
        let fraction = self.delay - whole_delay as f32;
        let frames = channels.first().map_or(0, |channel| channel.len());
        let mut peak = 0f32;
        for (pair_index, pair) in self.pairs.iter_mut().enumerate() {
            let (lower, upper) = channels.split_at_mut(2 * pair_index + 1);
            let (left, right) = (&mut *lower[2 * pair_index], &mut *upper[0]);
            let mut write_position = self.write_position;
            for frame_index in 0..frames {
                // each side's past output, D late (linear between samples)
                let late = |line: &Vec<f32>| {
                    let newer = (write_position + LINE - whole_delay) % LINE;
                    let older = (write_position + LINE - whole_delay - 1) % LINE;
                    line[newer] * (1.0 - fraction) + line[older] * fraction
                };
                let mut output = [0f32; 2];
                let input = [left[frame_index], right[frame_index]];
                for side in 0..2 {
                    // the cancelling copy of the OTHER side's output: head shadow, low cut, attenuated, upside down
                    let late_copy = late(&pair.line[1 - side]);
                    let path_state = &mut pair.path[side];
                    let shadowed = numerator_0 * late_copy + numerator_1 * path_state.shadow_input - denominator_1 * path_state.shadow_output;
                    path_state.shadow_input = late_copy;
                    path_state.shadow_output = shadowed;
                    let cut = low_cut_pole * (path_state.low_cut_output + shadowed - path_state.low_cut_input);
                    path_state.low_cut_input = shadowed;
                    path_state.low_cut_output = cut;
                    output[side] = input[side] - attenuation * cut;
                }
                pair.line[0][write_position] = output[0];
                pair.line[1][write_position] = output[1];
                left[frame_index] = output[0];
                right[frame_index] = output[1];
                peak = peak.max((output[0] - input[0]).abs()).max((output[1] - input[1]).abs());
                write_position = (write_position + 1) % LINE;
            }
        }
        self.write_position = (self.write_position + frames) % LINE;
        // how much it is cancelling (the copies' peak), held and let go slowly
        self.level = peak.max(self.level * 0.9);
    }
    fn settings(&self) -> Value {
        let rooms: Map<String, Value> = self.rooms.iter().map(|room| (room.letter.to_string(), room.to_json())).collect();
        json!({"insert": self.insert, "room": self.room, "rooms": rooms, "spkr_m": self.geometry_now.speaker_spacing_metres, "dist_m": self.geometry_now.listener_distance_metres, "head_m": self.geometry_now.head_diameter_metres,
               "depth": self.depth, "low_hz": self.low_cut_hertz})
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        // Spatial Intercom's XTCSettings as one object: its fields, set as if given here
        let mut flat = changes.clone();
        if let Some(settings_object) = flat.remove("xtc") {
            for (key, value) in settings_object.as_object().ok_or("xtc must be an object of Spatial Intercom XTC settings")? {
                flat.entry(key.clone()).or_insert(value.clone());
            }
        }
        let mut geometry_staged = self.geometry_now;
        let (mut depth, mut low_hertz) = (self.depth, self.low_cut_hertz);
        let mut insert = self.insert;
        let (mut room, mut accuracy, mut rooms) = (self.room, self.accuracy, self.rooms);
        let (mut binaural, mut stereo) = (None, None);
        for (key, value) in &flat {
            match key.as_str() {
                "insert" => insert = flag_setting(key, value)?,
                "room" => {
                    let letter = value.as_str().ok_or("room must be a letter, A … E")?.trim().to_ascii_uppercase();
                    let letter = letter.strip_prefix("ROOM").unwrap_or(&letter).trim().to_string();
                    room = Room::new(&letter).ok_or_else(|| format!("room '{letter}' is not one of A … E"))?.letter;
                }
                // Spatial Intercom's rooms: {"A": RoomData, …}, a node.rooms list, or one RoomData with its letter
                "rooms" | "room_data" => {
                    let list: Vec<(Option<String>, &Value)> = match value {
                        Value::Array(array) => array.iter().map(|room_data| (None, room_data)).collect(),
                        Value::Object(object) if object.contains_key("letter") => vec![(None, value)],
                        Value::Object(object) => object.iter().map(|(letter_key, room_data)| (Some(letter_key.clone()), room_data)).collect(),
                        _ => return Err(format!("{key} must be Spatial Intercom RoomData")),
                    };
                    for (key, data) in list {
                        let letter = key.or_else(|| data.get("letter").and_then(|letter_value| letter_value.as_str()).map(str::to_string))
                            .ok_or("a room without its letter")?;
                        let room_index = ROOMS.iter().position(|(candidate, _)| candidate.eq_ignore_ascii_case(letter.trim()))
                            .ok_or_else(|| format!("room '{letter}' is not one of A … E"))?;
                        let mut room_data = data.clone();
                        if let Some(object) = room_data.as_object_mut() {
                            object.remove("letter");
                        }
                        rooms[room_index].set_json(&room_data)?;
                    }
                }
                // Spatial Intercom's XTCSettings, centimetres
                "dist_spk" => geometry_staged.speaker_spacing_metres = number_setting(key, value, 10.0, 500.0)? / 100.0,
                "dist_listener" => geometry_staged.listener_distance_metres = number_setting(key, value, 20.0, 500.0)? / 100.0,
                "dist_ears" => geometry_staged.head_diameter_metres = number_setting(key, value, 12.0, 30.0)? / 100.0,
                "enabled_bin" => binaural = Some(flag_setting(key, value)?),
                "enabled_st" => stereo = Some(flag_setting(key, value)?),
                "accuracy" => accuracy = number_setting(key, value, 0.0, 1e9)?,
                "spkr_m" => geometry_staged.speaker_spacing_metres = number_setting(key, value, 0.1, 5.0)?,
                "dist_m" => geometry_staged.listener_distance_metres = number_setting(key, value, 0.2, 5.0)?,
                "head_m" => geometry_staged.head_diameter_metres = number_setting(key, value, 0.12, 0.3)?,
                "depth" => depth = number_setting(key, value, 0.0, 100.0)?,
                "low_hz" => low_hertz = number_setting(key, value, 20.0, 1000.0)?,
                _ => return Err(format!("M705C has no control '{key}'")),
            }
        }
        // the head must fit between the speakers
        if geometry_staged.head_diameter_metres >= geometry_staged.speaker_spacing_metres {
            return Err(format!("HEAD {} m is not less than SPKR {} m", geometry_staged.head_diameter_metres, geometry_staged.speaker_spacing_metres));
        }
        if binaural.is_some() || stereo.is_some() {
            insert = binaural.unwrap_or(false) || stereo.unwrap_or(false);
        }
        self.insert = insert;
        self.room = room;
        self.rooms = rooms;
        self.accuracy = accuracy;
        self.geometry_now = geometry_staged;
        self.depth = depth;
        self.low_cut_hertz = low_hertz;
        self.design(if self.rate > 0 { self.rate } else { 48000 });
        Ok(())
    }
    fn meters(&self) -> Value {
        let rate = if self.rate > 0 { self.rate } else { 48000 } as f32;
        json!({"lamp": self.insert, "room": self.room, "delay_us": (self.delay / rate * 1e6).round(), "atten": self.attenuation,
               "cancel_db": 20.0 * self.level.max(1e-6).log10(), "active": self.insert && self.level > 0.001})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pythons_geometry() {
        let (near_ear_metres, far_ear_metres, theta) = geometry(Geometry { speaker_spacing_metres: 0.3048, listener_distance_metres: 0.5588, head_diameter_metres: 0.215 });
        assert!((near_ear_metres - 0.5606).abs() < 0.001, "{near_ear_metres}");
        assert!((far_ear_metres - near_ear_metres - 0.0571).abs() < 0.001, "{}", far_ear_metres - near_ear_metres);
        assert!((theta - 0.2662).abs() < 0.001, "{theta}");
    }

    #[test]
    fn cancels_the_crosstalk_at_the_far_ear() {
        // a click on the left only, through the CTC, then a model of the room: each ear hears its own speaker and the
        // other one D late, A as loud and head-shadowed. At the right ear the left click must (mostly) be gone.
        let mut canceller = CrosstalkCanceller::new();
        canceller.set(json!({"depth": 100.0, "low_hz": 20.0}).as_object().unwrap()).unwrap();
        let sample_count = 4800;
        let mut left = vec![0f32; sample_count];
        let mut right = vec![0f32; sample_count];
        // band-limited click (a short Hann burst) so the fractional delay is fair
        for sample_index in 0..32 {
            left[100 + sample_index] = (PI * sample_index as f32 / 32.0).sin().powi(2);
        }
        let dry = left.clone();
        for block_index in 0..sample_count / 480 {
            let span = block_index * 480..(block_index + 1) * 480;
            let (mut left_block, mut right_block) = (left[span.clone()].to_vec(), right[span.clone()].to_vec());
            canceller.process(48000, &mut [&mut left_block, &mut right_block]);
            left[span.clone()].copy_from_slice(&left_block);
            right[span].copy_from_slice(&right_block);
        }
        // the room: the right ear = R + A·H·z^-D·L (the same model the CTC inverts, without the low cut)
        let (attenuation, delay, (numerator_0, numerator_1, denominator_1)) = (canceller.attenuation, canceller.delay, canceller.head_shadow);
        let room = |source: &[f32]| {
            let (mut shadow_input, mut shadow_output) = (0f32, 0f32);
            (0..sample_count).map(|sample_index| {
                let position = sample_index as f32 - delay;
                let interpolated = if position < 1.0 { 0.0 } else { let whole = position.floor() as usize; let fraction = position - whole as f32; source[whole] * (1.0 - fraction) + source[whole + 1] * fraction };
                let shadowed = numerator_0 * interpolated + numerator_1 * shadow_input - denominator_1 * shadow_output;
                shadow_input = interpolated;
                shadow_output = shadowed;
                attenuation * shadowed
            }).collect::<Vec<f32>>()
        };
        let peak = |samples: &[f32]| samples.iter().fold(0f32, |running, sample| running.max(sample.abs()));
        let without: Vec<f32> = room(&dry);
        let with: Vec<f32> = room(&left).iter().zip(&right).map(|(left_ear, right_ear)| left_ear + right_ear).collect();
        assert!(peak(&with) < 0.35 * peak(&without), "crosstalk {} → {}", peak(&without), peak(&with));
        assert!(left.iter().chain(right.iter()).all(|sample| sample.is_finite() && sample.abs() < 4.0));
    }

    #[test]
    fn spatial_intercom_settings_and_room() {
        let mut canceller = CrosstalkCanceller::new();
        assert_eq!(canceller.settings()["room"], "A");
        let xtc = json!({"xtc": {"enabled_bin": false, "enabled_st": true, "dist_spk": 42, "dist_ears": 21.5,
                                 "dist_listener": 60, "accuracy": 1000}, "room": "ROOM c"});
        canceller.set(xtc.as_object().unwrap()).unwrap();
        let settings = canceller.settings();
        assert_eq!(settings["room"], "C");
        assert_eq!(settings["insert"], true);
        assert!((settings["spkr_m"].as_f64().unwrap() - 0.42).abs() < 1e-6 && (settings["dist_m"].as_f64().unwrap() - 0.6).abs() < 1e-6);
        // Spatial Intercom's desk: 211 microseconds of crosstalk
        assert!((canceller.meters()["delay_us"].as_f64().unwrap() - 211.0).abs() <= 1.0);
        assert!(canceller.set(json!({"room": "F"}).as_object().unwrap()).is_err());
        // the rooms page: one room by its letter, the rest as they were; a bad value changes nothing
        canceller.set(json!({"rooms": [{"letter": "C", "enabled": true, "reflections": 64, "room": {"size": 12.5}}]}).as_object().unwrap()).unwrap();
        let settings = canceller.settings();
        assert_eq!(settings["rooms"]["C"]["reflections"], 64.0);
        assert_eq!(settings["rooms"]["C"]["room"]["size"], 12.5);
        assert_eq!(settings["rooms"]["A"]["enabled"], false);
        assert!(canceller.set(json!({"room": "B", "rooms": {"B": {"attn": {"floor": 2}}}}).as_object().unwrap()).is_err());
        assert_eq!(canceller.settings()["room"], "C");
        // what it says it is, it takes back
        let all = canceller.settings();
        let mut reloaded = CrosstalkCanceller::new();
        reloaded.set(all.as_object().unwrap()).unwrap();
        assert_eq!(reloaded.settings(), all);
        assert!(canceller.set(json!({"room": ""}).as_object().unwrap()).is_err());
        canceller.set(json!({"enabled_bin": false, "enabled_st": false}).as_object().unwrap()).unwrap();
        assert_eq!(canceller.settings()["insert"], false);
    }

    #[test]
    fn out_is_straight_through_and_checked() {
        let mut canceller = CrosstalkCanceller::new();
        canceller.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let (mut left, mut right) = (vec![0.3f32; 64], vec![-0.2f32; 64]);
        canceller.process(48000, &mut [&mut left, &mut right]);
        assert!(left.iter().all(|&sample| sample == 0.3) && right.iter().all(|&sample| sample == -0.2));
        assert!(canceller.set(json!({"head_m": 0.29, "spkr_m": 0.2}).as_object().unwrap()).is_err());
    }
}
