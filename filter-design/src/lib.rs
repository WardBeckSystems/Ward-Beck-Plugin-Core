// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The filter sections the Ward-Beck DSP (Digital Signal Processing) modules share (moved here from Variable-Filter.WBSps.ca on 2026-12-13 so that
//! no module repository imports another: shared code is Plugin-Core's).
//!
//! - [`biquad`]: second-order sections in f64, their response, a cascade over planar audio that never allocates
//! - [`prototype`]: the analogue prototypes (Butterworth and Linkwitz-Riley to order 16, Bessel to 8) and their sections
//! - [`matched`]: sections whose magnitude is the prototype's up to Nyquist (no bilinear cramping)
//! - [`rbj`]: bell, shelves, notch and band pass (the M462 family's sections)
//! - [`THIRD_OCTAVES`]: the 31 ISO (International Organization for Standardization) third-octave centres
//!
//! Used by: the M464V Variable Filter, M462P Parametric Equalizer, M402G Graphic Equalizer and M418 Crossover
//! (their own repositories' rust/ crates).

pub mod biquad;
pub mod matched;
pub mod prototype;
pub mod rbj;

/// The 31 ISO third-octave centres, 20 hertz … 20 kilohertz. Why: the points of the known-answer tests and the graphic
/// equaliser's bands.
pub const THIRD_OCTAVES: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0,
    1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
