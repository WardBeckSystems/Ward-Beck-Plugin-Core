// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Crosstalk cancellation (XTC), the library under the M705C: the geometry, the head shadow, and Colin Fahy's
//! crosstalk_cancellation (2016, MIT, kept unchanged in `inserts/reference/crosstalk_cancellation/`) rewritten in Rust,
//! step for step, for files (user, 2026-12-12: "if we can find a rust library or rewrite the python"; no XTC crate
//! was found, so this is the rewrite). The live insert is `ctc.rs`; the notes (both XTCs, worked numbers,
//! references) are `inserts/reference/XTC.md`.
//!
//! What the Python does, and so `cancel_file`:
//!
//! 1. `compute_geometry`: S = half the speaker spacing, L = the listener's distance from the speakers' midpoint,
//!    r = head radius. d1 = √(L² + (S − r)²) near ear; θ = acos(S / √(L² + S²)); Δd = r(π − 2θ) round the head;
//!    d2 = d1 + Δd far ear; the azimuth atan(S / L) sets the head shadow.
//! 2. `cancel_crosstalk`: delay Δd / 343.2 s, attenuation d1 / d2, the reference = the channel's peak.
//! 3. `recursive_cancel`: invert, `fractional_delay`, `filtfilt` the head shadow, attenuate; again on that, until a
//!    copy's peak is under −70 dB of the reference (that last copy is dropped: the generator `return`s it). Copies
//!    0, 2, 4 … go to the far ear's channel, 1, 3, 5 … to the near one.
//! 4. `process_file`: each channel = itself + its own near copies + the other channel's far copies, zero-padded to
//!    the longest, then the whole file normalised (peak + 0.00003).
//!
//! Kept as the Python has them, on purpose (so the output matches): `fractional_delay` pads round(i) zeros then
//! convolves with [f, i − f] (not [f, 1 − f]) and puts the peak back where it was; `filtfilt` runs the shelf
//! forward and back (zero phase, the shelf squared), scipy's odd padding of 3 × 2 samples and steady-state start.
//! Not kept: the Python resamples to 44.1 kHz first; here the file's own rate is used (the geometry is in seconds).

use std::f64::consts::PI;

/// The speed of sound the Python uses, m/s.
pub const C: f64 = 343.2;
/// `recursive_cancel`'s stop: a copy's peak under this, dB from the channel's peak.
pub const THRESHOLD_DB: f64 = -70.0;

/// Where the speakers and the listener are, metres (the Python's -s, -l, -e).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geometry {
    /// between the two speakers (-s, `spkr_to_spkr`)
    pub spkr_m: f64,
    /// from the speakers' midpoint to the head (-l, `lstnr_to_spkr`)
    pub dist_m: f64,
    /// ear to ear, the head's diameter (-e, `ear_to_ear`)
    pub head_m: f64,
}

impl Geometry {
    /// The Python's defaults: laptop speakers a foot apart, 22 in away, a 21.5 cm head.
    pub const PYTHON: Geometry = Geometry { spkr_m: 0.3048, dist_m: 0.5588, head_m: 0.215 };
}

/// What the geometry gives (`compute_geometry` and `cancel_crosstalk`'s first lines).
#[derive(Clone, Copy, Debug)]
pub struct Paths {
    /// speaker to the near ear, m
    pub d1: f64,
    /// speaker to the far ear, m
    pub d2: f64,
    /// the azimuth to the speaker, rad (the head shadow's angle)
    pub azimuth: f64,
}

impl Paths {
    /// Δd, the extra path round the head, m
    pub fn delta_d(&self) -> f64 {
        self.d2 - self.d1
    }
    /// the crosstalk's delay, s
    pub fn delay_s(&self) -> f64 {
        self.delta_d().abs() / C
    }
    /// the crosstalk's level (inverse distance), as a gain
    pub fn attenuation(&self) -> f64 {
        self.d1 / self.d2
    }
}

/// The Python's `compute_geometry`.
pub fn geometry(g: Geometry) -> Paths {
    let s = g.spkr_m / 2.0;
    let l = g.dist_m;
    let r = g.head_m / 2.0;
    let theta = (s / (l * l + s * s).sqrt()).acos();
    let delta_d = r * (PI - 2.0 * theta);
    let d1 = (l * l + (s - r) * (s - r)).sqrt();
    Paths { d1, d2: d1 + delta_d, azimuth: (s / l).atan() }
}

/// The Python's `headshadow_filter_coefficients` (Zölzer, DAFX 2011, pp. 155-157): a one-pole shelf, 1 at DC and
/// alpha at the top. Returns (b0, b1, a1) for y = b0 x + b1 x₋₁ − a1 y₋₁.
pub fn headshadow(azimuth: f64, r: f64, sr: f64) -> (f64, f64, f64) {
    let theta = azimuth + PI / 2.0;
    let (theta0, alpha_min) = (2.618, 0.5);
    let w0 = C / r;
    let alpha = 1.0 + alpha_min / 2.0 + (1.0 - alpha_min / 2.0) * (theta * PI / theta0).cos();
    let k = w0 / sr;
    ((alpha + k) / (1.0 + k), (-alpha + k) / (1.0 + k), -(1.0 - k) / (1.0 + k))
}

/// Spatial Intercom's per-user XTC settings (`XTCSettings`, Admin › Users › user › XTC), centimetres. It sends them
/// to its C++ `advanced_binaural_decoder` (`remote.set('xtc', …)`); that DSP is not public, so what it does with them
/// is not known. The three distances are exactly the Python's three, so the M705C takes them as they are (see
/// `to_geometry`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpatialIntercom {
    /// XTC on the binaural decoder's output (Enable for Binaural)
    pub enabled_bin: bool,
    /// XTC on the stereo "ref" bus, stereo sources that skip the binaural rendering (Enable for Stereo)
    pub enabled_st: bool,
    /// between the two speakers, cm
    pub dist_spk: f64,
    /// ear to ear, cm
    pub dist_ears: f64,
    /// from the speakers' midpoint to the head, cm
    pub dist_listener: f64,
    /// sent to the DSP, not on the editor, undocumented (a filter length or a precision?); carried, not used
    pub accuracy: f64,
}

impl Default for SpatialIntercom {
    /// Its defaults: a desk, speakers 42 cm apart, the listener 60 cm away, a 21.5 cm head, both paths off.
    fn default() -> Self {
        SpatialIntercom { enabled_bin: false, enabled_st: false, dist_spk: 42.0, dist_ears: 21.5, dist_listener: 60.0, accuracy: 1000.0 }
    }
}

impl SpatialIntercom {
    pub fn to_geometry(&self) -> Geometry {
        Geometry { spkr_m: self.dist_spk / 100.0, dist_m: self.dist_listener / 100.0, head_m: self.dist_ears / 100.0 }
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
    /// Attenuation of each surface 0 … 1 (default 0): front, back, left, right, ceiling, floor
    pub attn: [f64; 6],
    /// High Band (a high shelf on the reflections): 1000 … 10000 Hz (default 8000), −15 … +5 dB (default 0)
    pub high_hz: f64,
    pub high_db: f64,
    /// Low Band (a low shelf): 20 … 600 Hz (default 100), −15 … +5 dB (default 0)
    pub low_hz: f64,
    pub low_db: f64,
}

/// The attenuation keys, in `Room::attn`'s order.
pub const WALLS: [&str; 6] = ["front", "back", "left", "right", "ceiling", "floor"];

impl Room {
    /// `defaultRoom(letter)`; None for a letter that is not A … E.
    pub fn new(letter: &str) -> Option<Room> {
        let letter = ROOMS.iter().find(|(l, _)| l.eq_ignore_ascii_case(letter.trim()))?.0;
        Some(Room { letter, enabled: false, reflections: 0.0, size: 10.0, depth: 0.5, height: 0.5, width: 0.5, attn: [0.0; 6],
                    high_hz: 8000.0, high_db: 0.0, low_hz: 100.0, low_db: 0.0 })
    }

    /// The badge colour (A red, B blue, C green, D pink, E amber).
    pub fn colour(&self) -> &'static str {
        ROOMS.iter().find(|(l, _)| *l == self.letter).map_or("red", |r| r.1)
    }

    /// As Spatial Intercom sends it (`node.rooms`, `-rooms.modify`).
    pub fn to_json(&self) -> serde_json::Value {
        let attn: serde_json::Map<String, serde_json::Value> = WALLS.iter().zip(self.attn).map(|(k, v)| (k.to_string(), v.into())).collect();
        serde_json::json!({"letter": self.letter, "enabled": self.enabled, "reflections": self.reflections,
            "room": {"size": self.size, "depth": self.depth, "height": self.height, "width": self.width},
            "attn": attn,
            "eq": {"high": {"freq": self.high_hz, "gain": self.high_db}, "low": {"freq": self.low_hz, "gain": self.low_db}}})
    }

    /// Changes from a Spatial Intercom `RoomData` (whole or in part), each value checked against its slider's range.
    /// A `letter` in it moves the room.
    pub fn set_json(&mut self, v: &serde_json::Value) -> Result<(), String> {
        let o = v.as_object().ok_or("a room is an object (RoomData)")?;
        let mut r = *self;
        let num = |path: &str, v: &serde_json::Value, lo: f64, hi: f64| -> Result<f64, String> {
            let x = v.as_f64().ok_or_else(|| format!("room {path} must be a number"))?;
            if (lo..=hi).contains(&x) { Ok(x) } else { Err(format!("room {path} {x} is outside {lo} … {hi}")) }
        };
        let sub = |k: &str| o.get(k).map(|v| v.as_object().ok_or_else(|| format!("room {k} must be an object"))).transpose();
        for (k, v) in o {
            match k.as_str() {
                "letter" => r.letter = Room::new(v.as_str().unwrap_or("")).ok_or_else(|| format!("room letter {v} is not one of A … E"))?.letter,
                "enabled" => r.enabled = v.as_bool().ok_or("room enabled must be true or false")?,
                "reflections" => r.reflections = num(k, v, 0.0, 236.0)?.round(),
                "room" | "attn" | "eq" => {}
                _ => return Err(format!("a room has no '{k}'")),
            }
        }
        if let Some(s) = sub("room")? {
            for (k, v) in s {
                match k.as_str() {
                    "size" => r.size = num("size", v, 5.0, 20.0)?,
                    "depth" => r.depth = num("depth", v, 0.0, 1.0)?,
                    "height" => r.height = num("height", v, 0.0, 1.0)?,
                    "width" => r.width = num("width", v, 0.0, 1.0)?,
                    _ => return Err(format!("a room's shape has no '{k}'")),
                }
            }
        }
        if let Some(a) = sub("attn")? {
            for (k, v) in a {
                let i = WALLS.iter().position(|w| w == k).ok_or_else(|| format!("a room has no wall '{k}'"))?;
                r.attn[i] = num(k, v, 0.0, 1.0)?;
            }
        }
        if let Some(e) = sub("eq")? {
            for (band, v) in e {
                let b = v.as_object().ok_or_else(|| format!("room eq {band} must be an object"))?;
                for (k, v) in b {
                    match (band.as_str(), k.as_str()) {
                        ("high", "freq") => r.high_hz = num("eq.high.freq", v, 1000.0, 10000.0)?,
                        ("high", "gain") => r.high_db = num("eq.high.gain", v, -15.0, 5.0)?,
                        ("low", "freq") => r.low_hz = num("eq.low.freq", v, 20.0, 600.0)?,
                        ("low", "gain") => r.low_db = num("eq.low.gain", v, -15.0, 5.0)?,
                        _ => return Err(format!("a room's eq has no '{band}.{k}'")),
                    }
                }
            }
        }
        *self = r;
        Ok(())
    }
}

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// `audio.delay`: round(n) zeros in front.
fn delay(y: &[f64], n: f64) -> Vec<f64> {
    let n = n.round().max(0.0) as usize;
    let mut out = vec![0.0; n + y.len()];
    out[n..].copy_from_slice(y);
    out
}

/// `audio.fractional_delay` (mode 'conv'), quirks and all.
fn fractional_delay(y: &[f64], time: f64, sr: f64) -> Vec<f64> {
    let samples = time * sr;
    if samples.fract() == 0.0 {
        return delay(y, samples);
    }
    let reference = peak(y);
    let (f, i) = (samples.fract(), samples.trunc());
    let d = delay(y, i);
    // np.convolve(d, [f, i - f], "same"): a 2-tap kernel, "same" keeps the first len(d) of the full convolution
    let mut out: Vec<f64> = (0..d.len()).map(|k| f * d[k] + if k > 0 { (i - f) * d[k - 1] } else { 0.0 }).collect();
    let p = peak(&out);
    if p > 0.0 {
        out.iter_mut().for_each(|s| *s *= reference / p);
    }
    out
}

/// One pass of a first-order filter (scipy `lfilter`, transposed direct form II) from state `z`.
fn lfilter(b0: f64, b1: f64, a1: f64, x: &[f64], mut z: f64) -> Vec<f64> {
    x.iter()
        .map(|&s| {
            let y = b0 * s + z;
            z = b1 * s - a1 * y;
            y
        })
        .collect()
}

/// scipy `filtfilt(b, a, x)` for a first-order filter: odd padding of 3 × max(len a, len b) = 6 samples, the
/// steady-state start (`lfilter_zi`) scaled by the edge, forward, then backward.
pub fn filtfilt(b0: f64, b1: f64, a1: f64, x: &[f64]) -> Vec<f64> {
    let n = x.len();
    let pad = 6;
    if n <= pad {
        // scipy refuses (len(x) must be > padlen); the Python never gets here with real audio
        return x.to_vec();
    }
    let zi = (b1 - a1 * b0) / (1.0 + a1);
    let mut ext = Vec::with_capacity(n + 2 * pad);
    ext.extend((1..=pad).rev().map(|k| 2.0 * x[0] - x[k]));
    ext.extend_from_slice(x);
    ext.extend((2..pad + 2).map(|k| 2.0 * x[n - 1] - x[n - k]));
    let fwd = lfilter(b0, b1, a1, &ext, zi * ext[0]);
    let rev: Vec<f64> = fwd.iter().rev().copied().collect();
    let back = lfilter(b0, b1, a1, &rev, zi * rev[0]);
    back.iter().rev().skip(pad).take(n).copied().collect()
}

/// `recursive_cancel`: the cancel copies, in order, until one falls under −70 dB of `reference` (that one dropped).
/// `max_passes` only guards a geometry that would never die away.
fn recursive_cancel(sig: &[f64], reference: f64, time: f64, atten: f64, hs: (f64, f64, f64), sr: f64, max_passes: usize) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    let mut cur = sig.to_vec();
    for _ in 0..max_passes {
        let inv: Vec<f64> = fractional_delay(&cur, time, sr).iter().map(|s| -s).collect();
        let mut c = filtfilt(hs.0, hs.1, hs.2, &inv);
        c.iter_mut().for_each(|s| *s *= atten);
        let db = 20.0 * (peak(&c) / reference).log10();
        if db < THRESHOLD_DB {
            break;
        }
        out.push(c.clone());
        cur = c;
    }
    out
}

/// `audio.sum_signals`: zero-padded to the longest.
fn sum_signals(sigs: &[&[f64]]) -> Vec<f64> {
    let n = sigs.iter().map(|s| s.len()).max().unwrap_or(0);
    let mut y = vec![0.0; n];
    for s in sigs {
        y.iter_mut().zip(s.iter()).for_each(|(a, b)| *a += b);
    }
    y
}

/// `cancel_crosstalk`: (near-ear copies summed, far-ear copies summed) for one channel, and how many passes it took.
pub fn cancel_crosstalk(signal: &[f64], p: Paths, hs: (f64, f64, f64), sr: f64) -> (Vec<f64>, Vec<f64>, usize) {
    let reference = peak(signal);
    if reference == 0.0 {
        return (Vec::new(), Vec::new(), 0);
    }
    let sigs = recursive_cancel(signal, reference, p.delay_s(), p.attenuation(), hs, sr, 10_000);
    let contra: Vec<&[f64]> = sigs.iter().step_by(2).map(|v| v.as_slice()).collect();
    let ipsi: Vec<&[f64]> = sigs.iter().skip(1).step_by(2).map(|v| v.as_slice()).collect();
    (sum_signals(&ipsi), sum_signals(&contra), sigs.len())
}

/// The whole of the Python's `process_file` between reading and writing: a binaural pair in, the speaker feeds out
/// (longer than the input by the cancelling tail, normalised to just under full scale).
pub fn cancel_file(left: &[f64], right: &[f64], sr: f64, g: Geometry) -> [Vec<f64>; 2] {
    let p = geometry(g);
    let hs = headshadow(p.azimuth, g.head_m / 2.0, sr);
    let (l_left, l_right, _) = cancel_crosstalk(left, p, hs, sr);
    let (r_right, r_left, _) = cancel_crosstalk(right, p, hs, sr);
    let mut l = sum_signals(&[&l_left, &r_left, left]);
    let mut r = sum_signals(&[&l_right, &r_right, right]);
    let n = l.len().max(r.len());
    l.resize(n, 0.0);
    r.resize(n, 0.0);
    // audio.write_wav(norm=True)
    let pk = peak(&l).max(peak(&r)) + 0.00003;
    l.iter_mut().chain(r.iter_mut()).for_each(|s| *s /= pk);
    [l, r]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worked numbers in inserts/reference/XTC.md.
    #[test]
    fn worked_numbers() {
        let db = |g: f64| 20.0 * g.log10();
        let p = geometry(Geometry::PYTHON);
        assert!((p.delta_d() - 0.0573).abs() < 0.0005, "{}", p.delta_d());
        assert!((p.delay_s() * 1e6 - 167.0).abs() < 1.0);
        assert!((db(p.attenuation()) + 0.85).abs() < 0.02);
        assert!((p.delay_s() * 48000.0 - 8.0).abs() < 0.05);
        let si = SpatialIntercom::default();
        let p = geometry(si.to_geometry());
        assert!((p.delta_d() - 0.0724).abs() < 0.0005, "{}", p.delta_d());
        assert!((p.delay_s() * 1e6 - 211.0).abs() < 1.0);
        assert!((db(p.attenuation()) + 0.98).abs() < 0.02);
        assert!((p.delay_s() * 48000.0 - 10.1).abs() < 0.05);
    }

    #[test]
    fn rooms_as_spatial_intercom_has_them() {
        let mut r = Room::new("c").unwrap();
        assert_eq!((r.letter, r.colour()), ("C", "green"));
        // defaultRoom round trip
        let d = r.to_json();
        assert_eq!(d["room"]["size"], 10.0);
        assert_eq!(d["eq"]["high"]["freq"], 8000.0);
        let mut back = Room::new("A").unwrap();
        back.set_json(&d).unwrap();
        assert_eq!(back, r);
        r.set_json(&serde_json::json!({"enabled": true, "reflections": 120, "attn": {"ceiling": 0.4}, "eq": {"low": {"gain": -6}}})).unwrap();
        assert!(r.enabled && r.reflections == 120.0 && r.attn[4] == 0.4 && r.low_db == -6.0);
        // out of range or unknown: refused, nothing changed
        assert!(r.set_json(&serde_json::json!({"reflections": 300})).is_err());
        assert!(r.set_json(&serde_json::json!({"room": {"size": 4}})).is_err());
        assert!(r.set_json(&serde_json::json!({"attn": {"roof": 0.1}})).is_err());
        assert!(Room::new("F").is_none());
        assert_eq!(r.reflections, 120.0);
    }

    #[test]
    fn filtfilt_is_zero_phase_and_unity_at_dc() {
        let (b0, b1, a1) = headshadow(0.27, 0.1075, 44100.0);
        // a constant through a DC-unity shelf, forward and back, stays put (scipy's steady-state start)
        let y = filtfilt(b0, b1, a1, &vec![0.5; 64]);
        assert!(y.iter().all(|s| (s - 0.5).abs() < 1e-9));
        // a centred click stays centred
        let mut x = vec![0.0; 201];
        x[100] = 1.0;
        let y = filtfilt(b0, b1, a1, &x);
        let at = y.iter().enumerate().fold((0, 0.0), |m, (i, s)| if s.abs() > m.1 { (i, s.abs()) } else { m }).0;
        assert_eq!(at, 100);
        assert!((0..100).all(|k| (y[100 - k] - y[100 + k]).abs() < 1e-9));
    }

    #[test]
    fn recursion_runs_down_to_minus_70() {
        // a click: about 80 passes at the Python's defaults (−0.85 dB a pass), then the file is normalised
        let sr = 44100.0;
        let mut l = vec![0.0; 4410];
        for i in 0..32 {
            l[100 + i] = (std::f64::consts::PI * i as f64 / 32.0).sin().powi(2);
        }
        let p = geometry(Geometry::PYTHON);
        let hs = headshadow(p.azimuth, Geometry::PYTHON.head_m / 2.0, sr);
        let (near, far, passes) = cancel_crosstalk(&l, p, hs, sr);
        assert!((40..200).contains(&passes), "{passes}");
        // the first copy is upside down on the far side
        assert!(far.iter().fold(0.0f64, |m, &s| m.min(s)) < -0.5);
        assert!(!near.is_empty());
        let [ol, or] = cancel_file(&l, &vec![0.0; 4410], sr, Geometry::PYTHON);
        assert_eq!(ol.len(), or.len());
        assert!(ol.len() > l.len());
        let pk = peak(&ol).max(peak(&or));
        assert!(pk < 1.0 && pk > 0.999);
    }
}
