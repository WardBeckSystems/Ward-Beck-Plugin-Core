// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! xtc: Colin Fahy's crosstalk_cancellation.py as a Rust command (the library is `wbs_inserts::xtc`).
//!
//! Reads a stereo binaural WAV (Waveform Audio File Format; PCM (Pulse-Code Modulation) 16/24/32 or float 32), cancels the crosstalk for speakers the spacing (-s) apart with the
//! listener the distance (-l) from their midpoint and ears the head width (-e) apart, writes a normalised 16-bit WAV, as the Python does. The
//! Python resamples to 44.1 kilohertz first; this keeps the file's rate.
//!
//! Usage: cargo run --release -p wbs-inserts --example xtc -- in.wav out.wav [-s 0.3048] [-l 0.5588] [-e 0.215]
//!        (metres, the Python's options and defaults; Spatial Intercom's centimetres: --cm 42 60 21.5)

use std::{env, fs, process::exit};
use wbs_inserts::xtc::{self, Geometry};

fn read_wav(bytes: &[u8]) -> Result<(u32, Vec<f64>, Vec<f64>), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV".into());
    }
    let (mut format_chunk, mut data) = (None, None);
    let mut position = 12;
    while position + 8 <= bytes.len() {
        let id = &bytes[position..position + 4];
        let chunk_length = u32::from_le_bytes(bytes[position + 4..position + 8].try_into().unwrap()) as usize;
        let body = &bytes[position + 8..(position + 8 + chunk_length).min(bytes.len())];
        if id == b"fmt " {
            format_chunk = Some(body);
        } else if id == b"data" {
            data = Some(body);
        }
        position += 8 + chunk_length + (chunk_length & 1);
    }
    let (format_chunk, data) = (format_chunk.ok_or("no fmt chunk")?, data.ok_or("no data chunk")?);
    let unsigned_16_at = |offset: usize| u16::from_le_bytes([format_chunk[offset], format_chunk[offset + 1]]);
    let (mut tag, channel_count, sample_rate, bits) = (unsigned_16_at(0), unsigned_16_at(2) as usize, u32::from_le_bytes(format_chunk[4..8].try_into().unwrap()), unsigned_16_at(14));
    if tag == 0xFFFE && format_chunk.len() >= 26 {
        tag = unsigned_16_at(24);
    }
    if channel_count != 2 {
        return Err(format!("{channel_count} channels: a binaural pair (2) is needed"));
    }
    let sample_width = bits as usize / 8;
    let sample_of = |frame_bytes: &[u8]| -> f64 {
        match (tag, bits) {
            (1, 16) => i16::from_le_bytes([frame_bytes[0], frame_bytes[1]]) as f64 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, frame_bytes[0], frame_bytes[1], frame_bytes[2]]) >> 8) as f64 / 8388608.0,
            (1, 32) => i32::from_le_bytes(frame_bytes.try_into().unwrap()) as f64 / 2147483648.0,
            (3, 32) => f32::from_le_bytes(frame_bytes.try_into().unwrap()) as f64,
            _ => f64::NAN,
        }
    };
    if sample_of(&vec![0; sample_width]).is_nan() {
        return Err(format!("format {tag}, {bits} bits: PCM 16/24/32 or float 32 only"));
    }
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for frame in data.chunks_exact(2 * sample_width) {
        left.push(sample_of(&frame[..sample_width]));
        right.push(sample_of(&frame[sample_width..]));
    }
    Ok((sample_rate, left, right))
}

fn write_wav(path: &str, sample_rate: u32, left: &[f64], right: &[f64]) -> std::io::Result<()> {
    let data_length = left.len() * 4;
    let mut bytes = Vec::with_capacity(44 + data_length);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_length as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_length as u32).to_le_bytes());
    for (left_sample, right_sample) in left.iter().zip(right) {
        // the Python's buf_to_int: scale and truncate
        bytes.extend_from_slice(&((left_sample * 32768.0) as i16).to_le_bytes());
        bytes.extend_from_slice(&((right_sample * 32768.0) as i16).to_le_bytes());
    }
    fs::write(path, bytes)
}

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let mut geometry = Geometry::PYTHON;
    let mut files = Vec::new();
    let mut argument_index = 0;
    let number_argument = |argument: Option<&String>| argument.and_then(|text| text.parse::<f64>().ok()).unwrap_or_else(|| { eprintln!("a number is needed"); exit(2) });
    while argument_index < arguments.len() {
        match arguments[argument_index].as_str() {
            "-s" | "--spkr_to_spkr" => { geometry.speaker_spacing_metres = number_argument(arguments.get(argument_index + 1)); argument_index += 1 }
            "-l" | "--lstnr_to_spkr" => { geometry.listener_distance_metres = number_argument(arguments.get(argument_index + 1)); argument_index += 1 }
            "-e" | "--ear_to_ear" => { geometry.head_diameter_metres = number_argument(arguments.get(argument_index + 1)); argument_index += 1 }
            "--cm" => {
                geometry = xtc::SpatialIntercom { speaker_spacing_centimetres: number_argument(arguments.get(argument_index + 1)), listener_distance_centimetres: number_argument(arguments.get(argument_index + 2)), head_diameter_centimetres: number_argument(arguments.get(argument_index + 3)), ..Default::default() }.to_geometry();
                argument_index += 3
            }
            "-h" | "--help" => { println!("xtc in.wav out.wav [-s SPKR_m] [-l DIST_m] [-e HEAD_m] | [--cm SPKR DIST HEAD]"); return }
            _ => files.push(arguments[argument_index].clone()),
        }
        argument_index += 1;
    }
    let [input_path, output_path] = files.as_slice() else { eprintln!("xtc in.wav out.wav (see --help)"); exit(2) };
    let bytes = fs::read(input_path).unwrap_or_else(|error| { eprintln!("{input_path}: {error}"); exit(1) });
    let (sample_rate, left, right) = read_wav(&bytes).unwrap_or_else(|error| { eprintln!("{input_path}: {error}"); exit(1) });
    let paths = xtc::geometry(geometry);
    eprintln!("d1 {:.4} m, d2 {:.4} m, delay {:.1} µs, attenuation {:.2} dB", paths.near_ear_metres, paths.far_ear_metres, paths.delay_seconds() * 1e6, 20.0 * paths.attenuation().log10());
    let [output_left, output_right] = xtc::cancel_file(&left, &right, sample_rate as f64, geometry);
    write_wav(output_path, sample_rate, &output_left, &output_right).unwrap_or_else(|error| { eprintln!("{output_path}: {error}"); exit(1) });
}
