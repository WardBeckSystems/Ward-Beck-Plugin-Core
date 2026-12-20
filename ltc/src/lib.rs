// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WBS (Ward-Beck Systems) LTC (Linear Timecode) Generator: every LTC generator of the Audio Tap's LTC rack (TIMING ▸ LTC on the XTM (Ward-Beck XTM console): TC24 … TC100 by
//! UTC (Coordinated Universal Time) / COMPUTER / OFFSET, and TC100 TAI (International Atomic Time)) in one plugin (user, 2026-12-14: "all the time code generators in a VST").
//!
//! - RATE: TC24, TC25, TC29 (29.97 DF), TC30, TC59 (59.94 DF), TC60, TC100 (wbs_generators::ltc::RATES).
//! - REFERENCE: UTC; COMPUTER (the computer's own zone); OFFSET (a zone from the Tap's OFFSET list); TAI (UTC + 37 s,
//!   as the Tap's TC100 TAI); TRANSPORT (the DAW's playhead from 00:00:00:00, silent while it stops).
//! - LEVEL: the peak, decibels relative to full scale (−6 as the Tap's). RUN: on / silent. DATE: the date and zone in the user bits (ST 309).
//!
//! The encoder is the Tap's (one source for every LTC word Ward-Beck makes). A clock reference reads the wall clock at
//! each block and keeps the code running sample by sample; it follows the clock again only when the two part by more
//! than a frame (a clock step, or the audio crystal's drift). Mono or stereo: the same code on both sides.

mod editor;

use nih_plug::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use wbs_generators::ltc::{Ltc, UserBits, DAY_S, LEVEL, RATES};

/// The references, as the REFERENCE list shows them.
pub const REFERENCES: [&str; 5] = ["UTC", "COMPUTER", "OFFSET", "TAI", "TRANSPORT"];
pub const REFERENCE_COMPUTER: i32 = 1;
pub const REFERENCE_OFFSET: i32 = 2;
pub const REFERENCE_TAI: i32 = 3;
pub const REFERENCE_TRANSPORT: i32 = 4;
/// TAI − UTC, seconds (since 2017).
pub const TAI_OFFSET_SECONDS: i64 = 37;

/// The zones of the OFFSET list, minutes east of UTC (the Tap's LTC.WBSps.ca OFFSETS_MIN).
pub const OFFSETS_MINUTES: [i64; 38] = [
    -720, -660, -600, -570, -540, -480, -420, -360, -300, -240, -210, -180, -120, -60, 0, 60, 120, 180, 210, 240, 270,
    300, 330, 345, 360, 390, 420, 480, 525, 540, 570, 600, 630, 660, 720, 765, 780, 840,
];
/// UTC±00:00 in OFFSETS_MINUTES.
const OFFSET_ZERO: i32 = 14;

/// "UTC+05:30". Why: the OFFSET list and the panel show a zone so.
pub fn zone_text(minutes: i64) -> String {
    if minutes == 0 {
        return "UTC±00:00".into();
    }
    format!("UTC{}{:02}:{:02}", if minutes < 0 { '-' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60)
}

#[derive(Params)]
pub struct LtcParameters {
    #[persist = "editor-state"]
    pub editor_state: Arc<wbs_panel::nih_plug_egui::EguiState>,
    #[id = "run"]
    pub run: BoolParam,
    #[id = "rate"]
    pub rate: IntParam,
    #[id = "ref"]
    pub reference: IntParam,
    #[id = "offset"]
    pub offset: IntParam,
    #[id = "level"]
    pub level: FloatParam,
    #[id = "date"]
    pub date: BoolParam,
}

impl Default for LtcParameters {
    fn default() -> Self {
        LtcParameters {
            editor_state: editor::default_state(),
            run: BoolParam::new("RUN", true),
            rate: IntParam::new("RATE", 3, IntRange::Linear { min: 0, max: RATES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|index| RATES.get(index as usize).map(|rate| format!("{} ({} fps)", rate.model, rate.name())).unwrap_or_default()))
                .with_string_to_value(Arc::new(|text| RATES.iter().position(|rate| text.trim().eq_ignore_ascii_case(rate.model) || text.trim() == rate.key).map(|index| index as i32))),
            reference: IntParam::new("REFERENCE", 0, IntRange::Linear { min: 0, max: REFERENCES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|index| REFERENCES.get(index as usize).copied().unwrap_or("").to_string()))
                .with_string_to_value(Arc::new(|text| REFERENCES.iter().position(|reference| reference.eq_ignore_ascii_case(text.trim())).map(|index| index as i32))),
            offset: IntParam::new("OFFSET", OFFSET_ZERO, IntRange::Linear { min: 0, max: OFFSETS_MINUTES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|index| zone_text(OFFSETS_MINUTES[(index.max(0) as usize).min(OFFSETS_MINUTES.len() - 1)])))
                .with_string_to_value(Arc::new(|text| OFFSETS_MINUTES.iter().position(|minutes| zone_text(*minutes) == text.trim()).map(|index| index as i32))),
            level: FloatParam::new("LEVEL", -6.0, FloatRange::Linear { min: -40.0, max: 0.0 })
                .with_unit(" dBFS")
                .with_step_size(0.5),
            date: BoolParam::new("DATE (ST 309)", false),
        }
    }
}

/// What the panel reads: the sample of the day now and the rate it counts in.
#[derive(Default)]
pub struct Shared {
    pub day_sample: AtomicU64,
    pub sample_rate: AtomicU32,
    pub rate: AtomicU32,
    pub sounding: AtomicBool,
}

/// The computer's zone now, seconds east of UTC.
#[cfg(unix)]
fn local_offset_seconds() -> i64 {
    // SAFETY: localtime_r writes only the tm it is given
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff
    }
}
#[cfg(windows)]
fn local_offset_seconds() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: GetTimeZoneInformation fills the struct it is given
    unsafe {
        let mut zone: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let result = GetTimeZoneInformation(&mut zone);
        let daylight_bias = if result == 2 { zone.DaylightBias } else { 0 };
        -((zone.Bias + daylight_bias) as i64) * 60
    }
}
#[cfg(not(any(unix, windows)))]
fn local_offset_seconds() -> i64 {
    0
}

/// The civil date of day `days` since 1970-01-01 (H. Hinnant's days_from_civil, backwards).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let shifted_days = days + 719_468;
    let era = shifted_days.div_euclid(146_097);
    let day_of_era = shifted_days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_from_march + 2) / 5 + 1) as u32;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 } as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// The distance between two samples of the day, around midnight.
fn apart(first: u64, second: u64, day: u64) -> u64 {
    let distance = first.abs_diff(second) % day;
    distance.min(day - distance)
}

pub struct LtcGenerator {
    params: Arc<LtcParameters>,
    shared: Arc<Shared>,
    ltc: Ltc,
    rate_index: usize,
    sample_rate: u32,
    /// the sample of the day the next block starts at (None: read the clock)
    next: Option<u64>,
    reference: i32,
    scratch: Vec<f64>,
    /// the computer's zone, seconds, read again about once a second
    local: i64,
    to_local: u32,
    /// the check-in with the local Audio Tap (None until the host first activates the plug-in)
    check_in: Option<wbs_panel::CheckIn>,
}

impl Default for LtcGenerator {
    fn default() -> Self {
        LtcGenerator {
            params: Arc::new(LtcParameters::default()),
            shared: Arc::new(Shared::default()),
            ltc: Ltc::new(RATES[3], 48000),
            rate_index: 3,
            sample_rate: 48000,
            next: None,
            reference: 0,
            scratch: Vec::new(),
            local: 0,
            to_local: 0,
            check_in: None,
        }
    }
}

impl LtcGenerator {
    /// The shift of a clock reference from UTC, seconds.
    fn shift(&self, reference: i32) -> i64 {
        match reference {
            REFERENCE_COMPUTER => self.local,
            REFERENCE_OFFSET => OFFSETS_MINUTES[(self.params.offset.value().max(0) as usize).min(OFFSETS_MINUTES.len() - 1)] * 60,
            REFERENCE_TAI => TAI_OFFSET_SECONDS,
            _ => 0,
        }
    }
}

impl Plugin for LtcGenerator {
    const NAME: &'static str = "WBS LTC Generator";
    const VENDOR: &'static str = "Ward-Beck Systems";
    const URL: &'static str = "https://ward-beck.ca";
    const EMAIL: &'static str = "info@ward-beck.ca";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, configuration: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        // the check-in with the local Audio Tap, once for each instance (user, 2026-12-19: plug-ins running in a DAW
        // (Digital Audio Workstation) "check in" with the local Audio Tap, so the XTM's M5212 DOWNLOADS can list them)
        if self.check_in.is_none() {
            self.check_in = Some(wbs_panel::CheckIn::start("LTC", "Generator", wbs_panel::format_of(context.plugin_api()), Self::VERSION));
        }
        self.sample_rate = configuration.sample_rate.round().max(1.0) as u32;
        self.rate_index = (self.params.rate.value().max(0) as usize).min(RATES.len() - 1);
        self.ltc = Ltc::new(RATES[self.rate_index], self.sample_rate);
        self.scratch = vec![0.0; configuration.max_buffer_size as usize];
        self.next = None;
        self.local = local_offset_seconds();
        self.shared.sample_rate.store(self.sample_rate, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.next = None;
    }

    fn process(&mut self, buffer: &mut Buffer, _auxiliary: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let sample_count = buffer.samples();
        let sample_rate = self.sample_rate as u64;
        let day = DAY_S * sample_rate;
        let rate_index = (self.params.rate.value().max(0) as usize).min(RATES.len() - 1);
        if rate_index != self.rate_index {
            self.rate_index = rate_index;
            self.ltc = Ltc::new(RATES[rate_index], self.sample_rate);
            self.next = None;
        }
        self.shared.rate.store(rate_index as u32, Ordering::Relaxed);
        let reference = self.params.reference.value();
        if reference != self.reference {
            self.reference = reference;
            self.next = None;
        }
        if self.to_local <= sample_count as u32 {
            self.to_local = self.sample_rate;
            self.local = local_offset_seconds();
        } else {
            self.to_local -= sample_count as u32;
        }

        // where this block starts in the day, or None for silence
        let mut user = UserBits::NONE;
        let at: Option<u64> = if !self.params.run.value() {
            None
        } else if reference == REFERENCE_TRANSPORT {
            let transport = context.transport();
            if transport.playing {
                transport.pos_samples().map(|position| position.max(0) as u64).or_else(|| transport.pos_seconds().map(|seconds| (seconds.max(0.0) * sample_rate as f64) as u64)).map(|position| position % day)
            } else {
                None
            }
        } else {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let shift = self.shift(reference);
            let seconds = now.as_secs() as i64 + shift;
            let target = seconds.rem_euclid(DAY_S as i64) as u64 * sample_rate + now.subsec_nanos() as u64 * sample_rate / 1_000_000_000;
            if self.params.date.value() {
                let (year, month, day) = civil(seconds.div_euclid(DAY_S as i64));
                let zone = if matches!(reference, REFERENCE_COMPUTER | REFERENCE_OFFSET) { (shift / 60) as i32 } else { 0 };
                user = UserBits::st309(year as u32, month, day, zone);
            }
            let rate = RATES[rate_index];
            let frame = sample_rate * rate.den / rate.num;
            Some(match self.next {
                Some(next) if apart(next, target, day) <= frame => next,
                _ => target,
            })
        };
        let channels = buffer.as_slice();
        match at {
            Some(at) => {
                self.ltc.set_user(user);
                let length = sample_count.min(self.scratch.len());
                let out = &mut self.scratch[..length];
                self.ltc.fill(at, out);
                let gain = util::db_to_gain(self.params.level.value()) as f64 / LEVEL;
                for channel in channels.iter_mut() {
                    for (sample, value) in channel.iter_mut().zip(out.iter()) {
                        *sample = (*value * gain) as f32;
                    }
                }
                self.next = Some((at + sample_count as u64) % day);
                self.shared.day_sample.store(at, Ordering::Relaxed);
                self.shared.sounding.store(true, Ordering::Relaxed);
            }
            None => {
                channels.iter_mut().for_each(|channel| channel.fill(0.0));
                self.next = None;
                self.shared.sounding.store(false, Ordering::Relaxed);
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for LtcGenerator {
    const CLAP_ID: &'static str = "ca.ward-beck.ltc-generator";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Ward-Beck LTC Generator: SMPTE ST 12-1 timecode from UTC, the computer's clock, a zone, TAI or the transport");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://xtm.wbsps.ca");
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Utility, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for LtcGenerator {
    const VST3_CLASS_ID: [u8; 16] = *b"WBS-LTC-Generatr";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Generator, Vst3SubCategory::Tools];
}

nih_export_clap!(LtcGenerator);
nih_export_vst3!(LtcGenerator);

#[cfg(test)]
mod tests {
    use super::*;
    use wbs_generators::ltc::Decoder;

    #[test]
    fn dates_and_zones() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_801), (2026, 12, 14));
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(zone_text(330), "UTC+05:30");
        assert_eq!(zone_text(-210), "UTC-03:30");
        assert_eq!(zone_text(0), "UTC±00:00");
        assert_eq!(OFFSETS_MINUTES[OFFSET_ZERO as usize], 0);
        assert_eq!(apart(10, DAY_S * 48000 - 10, DAY_S * 48000), 20);
    }

    /// What the plugin writes is read back by the Tap's own reader at every rate.
    #[test]
    fn the_taps_reader_reads_it() {
        for rate in RATES {
            let mut generator = Ltc::new(rate, 48000);
            let start = (12 * 3600 + 34 * 60 + 56) * 48000;
            let mut samples = vec![0.0f64; 48000];
            generator.fill(start, &mut samples);
            let mut decoder = Decoder::new(48000);
            let pcm: Vec<f32> = samples.iter().map(|sample| *sample as f32).collect();
            let words = decoder.push(&pcm);
            assert!(!words.is_empty(), "{}: no word read", rate.model);
        }
    }
}
