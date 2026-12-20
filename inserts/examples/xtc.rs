// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! xtc: Colin Fahy's crosstalk_cancellation.py as a Rust command (the library is `wbs_inserts::xtc`).
//!
//! Reads a stereo binaural WAV (PCM 16/24/32 or float 32), cancels the crosstalk for speakers SPKR apart with the
//! listener DIST from their midpoint and ears HEAD apart, writes a normalised 16-bit WAV, as the Python does. The
//! Python resamples to 44.1 kHz first; this keeps the file's rate.
//!
//! Usage: cargo run --release -p wbs-inserts --example xtc -- in.wav out.wav [-s 0.3048] [-l 0.5588] [-e 0.215]
//!        (metres, the Python's options and defaults; Spatial Intercom's centimetres: --cm 42 60 21.5)

use std::{env, fs, process::exit};
use wbs_inserts::xtc::{self, Geometry};

fn read_wav(b: &[u8]) -> Result<(u32, Vec<f64>, Vec<f64>), String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a WAV".into());
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " {
            fmt = Some(body);
        } else if id == b"data" {
            data = Some(body);
        }
        i += 8 + n + (n & 1);
    }
    let (fmt, data) = (fmt.ok_or("no fmt chunk")?, data.ok_or("no data chunk")?);
    let u16at = |o: usize| u16::from_le_bytes([fmt[o], fmt[o + 1]]);
    let (mut tag, ch, sr, bits) = (u16at(0), u16at(2) as usize, u32::from_le_bytes(fmt[4..8].try_into().unwrap()), u16at(14));
    if tag == 0xFFFE && fmt.len() >= 26 {
        tag = u16at(24);
    }
    if ch != 2 {
        return Err(format!("{ch} channels: a binaural pair (2) is needed"));
    }
    let w = bits as usize / 8;
    let s = |f: &[u8]| -> f64 {
        match (tag, bits) {
            (1, 16) => i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, f[0], f[1], f[2]]) >> 8) as f64 / 8388608.0,
            (1, 32) => i32::from_le_bytes(f.try_into().unwrap()) as f64 / 2147483648.0,
            (3, 32) => f32::from_le_bytes(f.try_into().unwrap()) as f64,
            _ => f64::NAN,
        }
    };
    if s(&vec![0; w]).is_nan() {
        return Err(format!("format {tag}, {bits} bits: PCM 16/24/32 or float 32 only"));
    }
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for fr in data.chunks_exact(2 * w) {
        l.push(s(&fr[..w]));
        r.push(s(&fr[w..]));
    }
    Ok((sr, l, r))
}

fn write_wav(path: &str, sr: u32, l: &[f64], r: &[f64]) -> std::io::Result<()> {
    let n = l.len() * 4;
    let mut b = Vec::with_capacity(44 + n);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&sr.to_le_bytes());
    b.extend_from_slice(&(sr * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(n as u32).to_le_bytes());
    for (a, c) in l.iter().zip(r) {
        // the Python's buf_to_int: scale and truncate
        b.extend_from_slice(&((a * 32768.0) as i16).to_le_bytes());
        b.extend_from_slice(&((c * 32768.0) as i16).to_le_bytes());
    }
    fs::write(path, b)
}

fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    let mut g = Geometry::PYTHON;
    let mut files = Vec::new();
    let mut i = 0;
    let num = |s: Option<&String>| s.and_then(|v| v.parse::<f64>().ok()).unwrap_or_else(|| { eprintln!("a number is needed"); exit(2) });
    while i < a.len() {
        match a[i].as_str() {
            "-s" | "--spkr_to_spkr" => { g.speaker_spacing_metres = num(a.get(i + 1)); i += 1 }
            "-l" | "--lstnr_to_spkr" => { g.listener_distance_metres = num(a.get(i + 1)); i += 1 }
            "-e" | "--ear_to_ear" => { g.head_diameter_metres = num(a.get(i + 1)); i += 1 }
            "--cm" => {
                g = xtc::SpatialIntercom { speaker_spacing_centimetres: num(a.get(i + 1)), listener_distance_centimetres: num(a.get(i + 2)), head_diameter_centimetres: num(a.get(i + 3)), ..Default::default() }.to_geometry();
                i += 3
            }
            "-h" | "--help" => { println!("xtc in.wav out.wav [-s SPKR_m] [-l DIST_m] [-e HEAD_m] | [--cm SPKR DIST HEAD]"); return }
            _ => files.push(a[i].clone()),
        }
        i += 1;
    }
    let [inp, out] = files.as_slice() else { eprintln!("xtc in.wav out.wav (see --help)"); exit(2) };
    let b = fs::read(inp).unwrap_or_else(|e| { eprintln!("{inp}: {e}"); exit(1) });
    let (sr, l, r) = read_wav(&b).unwrap_or_else(|e| { eprintln!("{inp}: {e}"); exit(1) });
    let p = xtc::geometry(g);
    eprintln!("d1 {:.4} m, d2 {:.4} m, delay {:.1} µs, attenuation {:.2} dB", p.near_ear_metres, p.far_ear_metres, p.delay_seconds() * 1e6, 20.0 * p.attenuation().log10());
    let [ol, or] = xtc::cancel_file(&l, &r, sr as f64, g);
    write_wav(out, sr, &ol, &or).unwrap_or_else(|e| { eprintln!("{out}: {e}"); exit(1) });
}
