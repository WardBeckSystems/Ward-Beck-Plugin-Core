// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M705C (its id: CTC-1), a crosstalk canceller for a pair of loudspeakers (user, 2026-12-12: "echo cancelation … these should be in
//! the process rack", after github.com/Curly-Mo/crosstalk_cancellation, MIT): each speaker's sound also reaches the far
//! ear, a little later and a little darker; the CTC sends each speaker an upside-down copy of the other speaker's feed,
//! late and dark by the same amount, so the copy meets the crosstalk at the far ear and cancels it. Binaural
//! recordings then play over speakers as they do over headphones.
//!
//! The geometry (as the Python's `compute_geometry`): speakers SPKR m apart, the listener DIST m from the line between
//! them, ears HEAD m apart. The near ear hears its speaker over d1, the far ear over d2 = d1 + r(π − 2θ) (round the
//! head), so the crosstalk is (d2 − d1) / c late and d1 / d2 as loud, darkened by the head shadow (the Python's
//! one-pole shelf on the angle to the speaker).
//!
//! The Python sums the cancellation signals one by one until they fall under −70 dB: each feed minus the other
//! feed's cancelled copy. That series is this recursion, run sample by sample (the delay is never under a sample):
//!
//! ```text
//!   yL = L − A·H·LC·z^−D · yR        yR = R − A·H·LC·z^−D · yL
//! ```
//!
//! A = d1/d2 × DEPTH, H the head shadow, LC a first-order low cut (LOW CUT Hz) in the cancelling path only: below a
//! few hundred hertz the two ears hear nearly the same thing and cancelling would only pile up bass (the Python
//! normalises the file afterwards; a live stream cannot). The loop gain is kept under 0.95. Channels go in pairs
//! (1/2, 3/4 …), an odd last channel straight through. IN out: straight through.
//!
//! The geometry, the head shadow and the Python itself (rewritten for files, filtfilt and all) are `xtc.rs`; the notes
//! (Spatial Intercom's XTC, the worked numbers, what live differs from the file version, the references) are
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

use super::{flag_setting, number_setting, Dsp};
use serde_json::{json, Map, Value};
use std::f32::consts::PI;

const C: f32 = super::xtc::SPEED_OF_SOUND as f32;
use super::xtc::{Room, ROOMS};
/// the delay line, samples (≥ the largest crosstalk delay at 192 kHz)
const LINE: usize = 1024;

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    spkr_m: f32,
    dist_m: f32,
    head_m: f32,
}

/// The Python's compute_geometry (xtc.rs): (d1, d2, θ to the speaker).
fn geometry(g: Geometry) -> (f32, f32, f32) {
    let p = super::xtc::geometry(super::xtc::Geometry { speaker_spacing_metres: g.spkr_m as f64, listener_distance_metres: g.dist_m as f64, head_diameter_metres: g.head_m as f64 });
    (p.near_ear_metres as f32, p.far_ear_metres as f32, p.azimuth as f32)
}

/// The Python's headshadow_filter_coefficients (xtc.rs): b0, b1, a1 (y = b0 x + b1 x₋₁ − a1 y₋₁).
fn headshadow(theta: f32, r: f32, sr: f32) -> (f32, f32, f32) {
    let (b0, b1, a1) = super::xtc::head_shadow(theta as f64, r as f64, sr as f64);
    (b0 as f32, b1 as f32, a1 as f32)
}

/// One cancelling path's state: the head shadow and the low cut.
#[derive(Clone, Default)]
struct Path {
    hx: f32,
    hy: f32,
    lx: f32,
    ly: f32,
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
pub struct Ctc {
    insert: bool,
    /// which room the speakers are in, A … E
    room: &'static str,
    /// the five rooms, A … E (Spatial Intercom's RoomData)
    rooms: [Room; 5],
    /// Spatial Intercom's `accuracy`, carried
    accuracy: f32,
    geo: Geometry,
    depth: f32,
    low_hz: f32,
    rate: u32,
    w: usize,
    pairs: Vec<Pair>,
    // what the geometry gives at this rate
    delay: f32,
    atten: f32,
    hs: (f32, f32, f32),
    lc: f32,
    level: f32,
}

impl Ctc {
    /// Makes a crosstalk canceller, IN lit, in room A, with the defaults: speakers 0.3048 m apart, 0.5588 m away, DEPTH 70 %, LOW CUT 200 Hz.
    pub fn new() -> Ctc {
        let mut c = Ctc {
            insert: true,
            room: "A",
            rooms: ROOMS.map(|(l, _)| Room::new(l).unwrap()),
            accuracy: 1000.0,
            // the Python's defaults: laptop speakers a foot apart, 22 in away, a 21.5 cm head
            geo: Geometry { spkr_m: 0.3048, dist_m: 0.5588, head_m: 0.215 },
            depth: 70.0,
            low_hz: 200.0,
            rate: 0,
            w: 0,
            pairs: Vec::new(),
            delay: 1.0,
            atten: 0.0,
            hs: (1.0, 0.0, 0.0),
            lc: 0.0,
            level: 0.0,
        };
        c.design(48000);
        c
    }

    fn design(&mut self, sr: u32) {
        let fs = sr as f32;
        let (d1, d2, theta) = geometry(self.geo);
        self.delay = ((d2 - d1) / C * fs).clamp(1.0, (LINE - 2) as f32);
        self.hs = headshadow(theta, self.geo.head_m / 2.0, fs);
        // the shelf's loudest (DC is 1, the top is alpha): keep A·|H|max under 0.95
        let (b0, b1, a1) = self.hs;
        let hf = ((b0 - b1) / (1.0 - a1)).abs().max(1.0);
        self.atten = (d1 / d2 * self.depth / 100.0).min(0.95 / hf);
        // the low cut's pole (one-pole high pass, matched)
        self.lc = (-2.0 * PI * self.low_hz / fs).exp();
    }
}

impl Dsp for Ctc {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 {
            return;
        }
        let pairs = chans.len() / 2;
        if sample_rate != self.rate || self.pairs.len() != pairs {
            self.rate = sample_rate;
            self.pairs = vec![Pair::new(); pairs];
            self.w = 0;
            self.design(sample_rate);
        }
        if !self.insert {
            return;
        }
        let (b0, b1, a1) = self.hs;
        let (a, lc) = (self.atten, self.lc);
        let di = self.delay.floor() as usize;
        let fr = self.delay - di as f32;
        let frames = chans.first().map_or(0, |c| c.len());
        let mut peak = 0f32;
        for (p, pair) in self.pairs.iter_mut().enumerate() {
            let (lo, hi) = chans.split_at_mut(2 * p + 1);
            let (l, r) = (&mut *lo[2 * p], &mut *hi[0]);
            let mut w = self.w;
            for n in 0..frames {
                // each side's past output, D late (linear between samples)
                let late = |line: &Vec<f32>| {
                    let i0 = (w + LINE - di) % LINE;
                    let i1 = (w + LINE - di - 1) % LINE;
                    line[i0] * (1.0 - fr) + line[i1] * fr
                };
                let mut out = [0f32; 2];
                let ins = [l[n], r[n]];
                for side in 0..2 {
                    // the cancelling copy of the OTHER side's output: head shadow, low cut, attenuated, upside down
                    let x = late(&pair.line[1 - side]);
                    let st = &mut pair.path[side];
                    let h = b0 * x + b1 * st.hx - a1 * st.hy;
                    st.hx = x;
                    st.hy = h;
                    let y = lc * (st.ly + h - st.lx);
                    st.lx = h;
                    st.ly = y;
                    out[side] = ins[side] - a * y;
                }
                pair.line[0][w] = out[0];
                pair.line[1][w] = out[1];
                l[n] = out[0];
                r[n] = out[1];
                peak = peak.max((out[0] - ins[0]).abs()).max((out[1] - ins[1]).abs());
                w = (w + 1) % LINE;
            }
        }
        self.w = (self.w + frames) % LINE;
        // how much it is cancelling (the copies' peak), held and let go slowly
        self.level = peak.max(self.level * 0.9);
    }
    fn settings(&self) -> Value {
        let rooms: Map<String, Value> = self.rooms.iter().map(|r| (r.letter.to_string(), r.to_json())).collect();
        json!({"insert": self.insert, "room": self.room, "rooms": rooms, "spkr_m": self.geo.spkr_m, "dist_m": self.geo.dist_m, "head_m": self.geo.head_m,
               "depth": self.depth, "low_hz": self.low_hz})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        // Spatial Intercom's XTCSettings as one object: its fields, set as if given here
        let mut flat = c.clone();
        if let Some(x) = flat.remove("xtc") {
            for (k, v) in x.as_object().ok_or("xtc must be an object of Spatial Intercom XTC settings")? {
                flat.entry(k.clone()).or_insert(v.clone());
            }
        }
        let mut geo = self.geo;
        let (mut depth, mut low) = (self.depth, self.low_hz);
        let mut insert = self.insert;
        let (mut room, mut accuracy, mut rooms) = (self.room, self.accuracy, self.rooms);
        let (mut bin, mut st) = (None, None);
        for (k, v) in &flat {
            match k.as_str() {
                "insert" => insert = flag_setting(k, v)?,
                "room" => {
                    let s = v.as_str().ok_or("room must be a letter, A … E")?.trim().to_ascii_uppercase();
                    let s = s.strip_prefix("ROOM").unwrap_or(&s).trim().to_string();
                    room = Room::new(&s).ok_or_else(|| format!("room '{s}' is not one of A … E"))?.letter;
                }
                // Spatial Intercom's rooms: {"A": RoomData, …}, a node.rooms list, or one RoomData with its letter
                "rooms" | "room_data" => {
                    let list: Vec<(Option<String>, &Value)> = match v {
                        Value::Array(a) => a.iter().map(|r| (None, r)).collect(),
                        Value::Object(o) if o.contains_key("letter") => vec![(None, v)],
                        Value::Object(o) => o.iter().map(|(l, r)| (Some(l.clone()), r)).collect(),
                        _ => return Err(format!("{k} must be Spatial Intercom RoomData")),
                    };
                    for (key, data) in list {
                        let letter = key.or_else(|| data.get("letter").and_then(|l| l.as_str()).map(str::to_string))
                            .ok_or("a room without its letter")?;
                        let i = ROOMS.iter().position(|(l, _)| l.eq_ignore_ascii_case(letter.trim()))
                            .ok_or_else(|| format!("room '{letter}' is not one of A … E"))?;
                        let mut d = data.clone();
                        if let Some(o) = d.as_object_mut() {
                            o.remove("letter");
                        }
                        rooms[i].set_json(&d)?;
                    }
                }
                // Spatial Intercom's XTCSettings, centimetres
                "dist_spk" => geo.spkr_m = number_setting(k, v, 10.0, 500.0)? / 100.0,
                "dist_listener" => geo.dist_m = number_setting(k, v, 20.0, 500.0)? / 100.0,
                "dist_ears" => geo.head_m = number_setting(k, v, 12.0, 30.0)? / 100.0,
                "enabled_bin" => bin = Some(flag_setting(k, v)?),
                "enabled_st" => st = Some(flag_setting(k, v)?),
                "accuracy" => accuracy = number_setting(k, v, 0.0, 1e9)?,
                "spkr_m" => geo.spkr_m = number_setting(k, v, 0.1, 5.0)?,
                "dist_m" => geo.dist_m = number_setting(k, v, 0.2, 5.0)?,
                "head_m" => geo.head_m = number_setting(k, v, 0.12, 0.3)?,
                "depth" => depth = number_setting(k, v, 0.0, 100.0)?,
                "low_hz" => low = number_setting(k, v, 20.0, 1000.0)?,
                _ => return Err(format!("M705C has no control '{k}'")),
            }
        }
        // the head must fit between the speakers
        if geo.head_m >= geo.spkr_m {
            return Err(format!("HEAD {} m is not less than SPKR {} m", geo.head_m, geo.spkr_m));
        }
        if bin.is_some() || st.is_some() {
            insert = bin.unwrap_or(false) || st.unwrap_or(false);
        }
        self.insert = insert;
        self.room = room;
        self.rooms = rooms;
        self.accuracy = accuracy;
        self.geo = geo;
        self.depth = depth;
        self.low_hz = low;
        self.design(if self.rate > 0 { self.rate } else { 48000 });
        Ok(())
    }
    fn meters(&self) -> Value {
        let fs = if self.rate > 0 { self.rate } else { 48000 } as f32;
        json!({"lamp": self.insert, "room": self.room, "delay_us": (self.delay / fs * 1e6).round(), "atten": self.atten,
               "cancel_db": 20.0 * self.level.max(1e-6).log10(), "active": self.insert && self.level > 0.001})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pythons_geometry() {
        let (d1, d2, theta) = geometry(Geometry { spkr_m: 0.3048, dist_m: 0.5588, head_m: 0.215 });
        assert!((d1 - 0.5606).abs() < 0.001, "{d1}");
        assert!((d2 - d1 - 0.0571).abs() < 0.001, "{}", d2 - d1);
        assert!((theta - 0.2662).abs() < 0.001, "{theta}");
    }

    #[test]
    fn cancels_the_crosstalk_at_the_far_ear() {
        // a click on the left only, through the CTC, then a model of the room: each ear hears its own speaker and the
        // other one D late, A as loud and head-shadowed. At the right ear the left click must (mostly) be gone.
        let mut c = Ctc::new();
        c.set(json!({"depth": 100.0, "low_hz": 20.0}).as_object().unwrap()).unwrap();
        let n = 4800;
        let mut l = vec![0f32; n];
        let mut r = vec![0f32; n];
        // band-limited click (a short Hann burst) so the fractional delay is fair
        for i in 0..32 {
            l[100 + i] = (PI * i as f32 / 32.0).sin().powi(2);
        }
        let dry = l.clone();
        for blk in 0..n / 480 {
            let s = blk * 480..(blk + 1) * 480;
            let (mut a, mut b) = (l[s.clone()].to_vec(), r[s.clone()].to_vec());
            c.process(48000, &mut [&mut a, &mut b]);
            l[s.clone()].copy_from_slice(&a);
            r[s].copy_from_slice(&b);
        }
        // the room: the right ear = R + A·H·z^-D·L (the same model the CTC inverts, without the low cut)
        let (a, d, (b0, b1, a1)) = (c.atten, c.delay, c.hs);
        let room = |src: &[f32]| {
            let (mut hx, mut hy) = (0f32, 0f32);
            (0..n).map(|i| {
                let t = i as f32 - d;
                let x = if t < 1.0 { 0.0 } else { let k = t.floor() as usize; let f = t - k as f32; src[k] * (1.0 - f) + src[k + 1] * f };
                let h = b0 * x + b1 * hx - a1 * hy;
                hx = x;
                hy = h;
                a * h
            }).collect::<Vec<f32>>()
        };
        let pk = |v: &[f32]| v.iter().fold(0f32, |m, s| m.max(s.abs()));
        let without: Vec<f32> = room(&dry);
        let with: Vec<f32> = room(&l).iter().zip(&r).map(|(x, y)| x + y).collect();
        assert!(pk(&with) < 0.35 * pk(&without), "crosstalk {} → {}", pk(&without), pk(&with));
        assert!(l.iter().chain(r.iter()).all(|s| s.is_finite() && s.abs() < 4.0));
    }

    #[test]
    fn spatial_intercom_settings_and_room() {
        let mut c = Ctc::new();
        assert_eq!(c.settings()["room"], "A");
        let xtc = json!({"xtc": {"enabled_bin": false, "enabled_st": true, "dist_spk": 42, "dist_ears": 21.5,
                                 "dist_listener": 60, "accuracy": 1000}, "room": "ROOM c"});
        c.set(xtc.as_object().unwrap()).unwrap();
        let s = c.settings();
        assert_eq!(s["room"], "C");
        assert_eq!(s["insert"], true);
        assert!((s["spkr_m"].as_f64().unwrap() - 0.42).abs() < 1e-6 && (s["dist_m"].as_f64().unwrap() - 0.6).abs() < 1e-6);
        // Spatial Intercom's desk: 211 µs of crosstalk
        assert!((c.meters()["delay_us"].as_f64().unwrap() - 211.0).abs() <= 1.0);
        assert!(c.set(json!({"room": "F"}).as_object().unwrap()).is_err());
        // the rooms page: one room by its letter, the rest as they were; a bad value changes nothing
        c.set(json!({"rooms": [{"letter": "C", "enabled": true, "reflections": 64, "room": {"size": 12.5}}]}).as_object().unwrap()).unwrap();
        let s = c.settings();
        assert_eq!(s["rooms"]["C"]["reflections"], 64.0);
        assert_eq!(s["rooms"]["C"]["room"]["size"], 12.5);
        assert_eq!(s["rooms"]["A"]["enabled"], false);
        assert!(c.set(json!({"room": "B", "rooms": {"B": {"attn": {"floor": 2}}}}).as_object().unwrap()).is_err());
        assert_eq!(c.settings()["room"], "C");
        // what it says it is, it takes back
        let all = c.settings();
        let mut d = Ctc::new();
        d.set(all.as_object().unwrap()).unwrap();
        assert_eq!(d.settings(), all);
        assert!(c.set(json!({"room": ""}).as_object().unwrap()).is_err());
        c.set(json!({"enabled_bin": false, "enabled_st": false}).as_object().unwrap()).unwrap();
        assert_eq!(c.settings()["insert"], false);
    }

    #[test]
    fn out_is_straight_through_and_checked() {
        let mut c = Ctc::new();
        c.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let (mut a, mut b) = (vec![0.3f32; 64], vec![-0.2f32; 64]);
        c.process(48000, &mut [&mut a, &mut b]);
        assert!(a.iter().all(|&s| s == 0.3) && b.iter().all(|&s| s == -0.2));
        assert!(c.set(json!({"head_m": 0.29, "spkr_m": 0.2}).as_object().unwrap()).is_err());
    }
}
