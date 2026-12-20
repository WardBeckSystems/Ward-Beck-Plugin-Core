// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WBS LTC Generator: every LTC generator of the Audio Tap's LTC rack (the XTM's TIMING ▸ LTC: TC24 … TC100 by
//! UTC / COMPUTER / OFFSET, and TC100 TAI) in one plugin (user, 2026-12-14: "all the time code generators in a VST").
//!
//! - RATE: TC24, TC25, TC29 (29.97 DF), TC30, TC59 (59.94 DF), TC60, TC100 (wbs_generators::ltc::RATES).
//! - REFERENCE: UTC; COMPUTER (the computer's own zone); OFFSET (a zone from the Tap's OFFSET list); TAI (UTC + 37 s,
//!   as the Tap's TC100 TAI); TRANSPORT (the DAW's playhead from 00:00:00:00, silent while it stops).
//! - LEVEL: the peak, dBFS (−6 as the Tap's). RUN: on / silent. DATE: the date and zone in the user bits (ST 309).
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
pub const REFS: [&str; 5] = ["UTC", "COMPUTER", "OFFSET", "TAI", "TRANSPORT"];
pub const REF_COMPUTER: i32 = 1;
pub const REF_OFFSET: i32 = 2;
pub const REF_TAI: i32 = 3;
pub const REF_TRANSPORT: i32 = 4;
/// TAI − UTC, seconds (since 2017).
pub const TAI_OFFSET_SEC: i64 = 37;

/// The zones of the OFFSET list, minutes east of UTC (the Tap's LTC.WBSps.ca OFFSETS_MIN).
pub const OFFSETS_MIN: [i64; 38] = [
    -720, -660, -600, -570, -540, -480, -420, -360, -300, -240, -210, -180, -120, -60, 0, 60, 120, 180, 210, 240, 270,
    300, 330, 345, 360, 390, 420, 480, 525, 540, 570, 600, 630, 660, 720, 765, 780, 840,
];
/// UTC±00:00 in OFFSETS_MIN.
const OFFSET_ZERO: i32 = 14;

/// "UTC+05:30". Why: the OFFSET list and the panel show a zone so.
pub fn zone_text(min: i64) -> String {
    if min == 0 {
        return "UTC±00:00".into();
    }
    format!("UTC{}{:02}:{:02}", if min < 0 { '-' } else { '+' }, min.abs() / 60, min.abs() % 60)
}

#[derive(Params)]
pub struct LtcParams {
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

impl Default for LtcParams {
    fn default() -> Self {
        LtcParams {
            editor_state: editor::default_state(),
            run: BoolParam::new("RUN", true),
            rate: IntParam::new("RATE", 3, IntRange::Linear { min: 0, max: RATES.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| RATES.get(v as usize).map(|r| format!("{} ({} fps)", r.model, r.name())).unwrap_or_default()))
                .with_string_to_value(Arc::new(|t| RATES.iter().position(|r| t.trim().eq_ignore_ascii_case(r.model) || t.trim() == r.key).map(|i| i as i32))),
            reference: IntParam::new("REFERENCE", 0, IntRange::Linear { min: 0, max: REFS.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| REFS.get(v as usize).copied().unwrap_or("").to_string()))
                .with_string_to_value(Arc::new(|t| REFS.iter().position(|r| r.eq_ignore_ascii_case(t.trim())).map(|i| i as i32))),
            offset: IntParam::new("OFFSET", OFFSET_ZERO, IntRange::Linear { min: 0, max: OFFSETS_MIN.len() as i32 - 1 })
                .with_value_to_string(Arc::new(|v| zone_text(OFFSETS_MIN[(v.max(0) as usize).min(OFFSETS_MIN.len() - 1)])))
                .with_string_to_value(Arc::new(|t| OFFSETS_MIN.iter().position(|m| zone_text(*m) == t.trim()).map(|i| i as i32))),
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
fn local_offset_s() -> i64 {
    // SAFETY: localtime_r writes only the tm it is given
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff
    }
}
#[cfg(windows)]
fn local_offset_s() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: GetTimeZoneInformation fills the struct it is given
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        let dst = if r == 2 { tz.DaylightBias } else { 0 };
        -((tz.Bias + dst) as i64) * 60
    }
}
#[cfg(not(any(unix, windows)))]
fn local_offset_s() -> i64 {
    0
}

/// The civil date of day `days` since 1970-01-01 (H. Hinnant's days_from_civil, backwards).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The distance between two samples of the day, around midnight.
fn apart(a: u64, b: u64, day: u64) -> u64 {
    let d = a.abs_diff(b) % day;
    d.min(day - d)
}

pub struct LtcGen {
    params: Arc<LtcParams>,
    shared: Arc<Shared>,
    ltc: Ltc,
    rate_i: usize,
    sr: u32,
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

impl Default for LtcGen {
    fn default() -> Self {
        LtcGen {
            params: Arc::new(LtcParams::default()),
            shared: Arc::new(Shared::default()),
            ltc: Ltc::new(RATES[3], 48000),
            rate_i: 3,
            sr: 48000,
            next: None,
            reference: 0,
            scratch: Vec::new(),
            local: 0,
            to_local: 0,
            check_in: None,
        }
    }
}

impl LtcGen {
    /// The shift of a clock reference from UTC, seconds.
    fn shift(&self, reference: i32) -> i64 {
        match reference {
            REF_COMPUTER => self.local,
            REF_OFFSET => OFFSETS_MIN[(self.params.offset.value().max(0) as usize).min(OFFSETS_MIN.len() - 1)] * 60,
            REF_TAI => TAI_OFFSET_SEC,
            _ => 0,
        }
    }
}

impl Plugin for LtcGen {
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

    fn editor(&mut self, _e: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(&mut self, _l: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        // the check-in with the local Audio Tap, once for each instance (user, 2026-12-19: plug-ins running in a DAW
        // (Digital Audio Workstation) "check in" with the local Audio Tap, so the XTM's M5212 DOWNLOADS can list them)
        if self.check_in.is_none() {
            self.check_in = Some(wbs_panel::CheckIn::start("LTC", "Generator", wbs_panel::format_of(context.plugin_api()), Self::VERSION));
        }
        self.sr = config.sample_rate.round().max(1.0) as u32;
        self.rate_i = (self.params.rate.value().max(0) as usize).min(RATES.len() - 1);
        self.ltc = Ltc::new(RATES[self.rate_i], self.sr);
        self.scratch = vec![0.0; config.max_buffer_size as usize];
        self.next = None;
        self.local = local_offset_s();
        self.shared.sample_rate.store(self.sr, Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.next = None;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, ctx: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let n = buffer.samples();
        let sr = self.sr as u64;
        let day = DAY_S * sr;
        let rate_i = (self.params.rate.value().max(0) as usize).min(RATES.len() - 1);
        if rate_i != self.rate_i {
            self.rate_i = rate_i;
            self.ltc = Ltc::new(RATES[rate_i], self.sr);
            self.next = None;
        }
        self.shared.rate.store(rate_i as u32, Ordering::Relaxed);
        let reference = self.params.reference.value();
        if reference != self.reference {
            self.reference = reference;
            self.next = None;
        }
        if self.to_local <= n as u32 {
            self.to_local = self.sr;
            self.local = local_offset_s();
        } else {
            self.to_local -= n as u32;
        }

        // where this block starts in the day, or None for silence
        let mut user = UserBits::NONE;
        let at: Option<u64> = if !self.params.run.value() {
            None
        } else if reference == REF_TRANSPORT {
            let t = ctx.transport();
            if t.playing {
                t.pos_samples().map(|p| p.max(0) as u64).or_else(|| t.pos_seconds().map(|s| (s.max(0.0) * sr as f64) as u64)).map(|p| p % day)
            } else {
                None
            }
        } else {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let shift = self.shift(reference);
            let secs = now.as_secs() as i64 + shift;
            let target = secs.rem_euclid(DAY_S as i64) as u64 * sr + now.subsec_nanos() as u64 * sr / 1_000_000_000;
            if self.params.date.value() {
                let (y, m, d) = civil(secs.div_euclid(DAY_S as i64));
                let zone = if matches!(reference, REF_COMPUTER | REF_OFFSET) { (shift / 60) as i32 } else { 0 };
                user = UserBits::st309(y as u32, m, d, zone);
            }
            let r = RATES[rate_i];
            let frame = sr * r.den / r.num;
            Some(match self.next {
                Some(nx) if apart(nx, target, day) <= frame => nx,
                _ => target,
            })
        };
        let chans = buffer.as_slice();
        match at {
            Some(at) => {
                self.ltc.set_user(user);
                let m = n.min(self.scratch.len());
                let out = &mut self.scratch[..m];
                self.ltc.fill(at, out);
                let g = util::db_to_gain(self.params.level.value()) as f64 / LEVEL;
                for c in chans.iter_mut() {
                    for (s, v) in c.iter_mut().zip(out.iter()) {
                        *s = (*v * g) as f32;
                    }
                }
                self.next = Some((at + n as u64) % day);
                self.shared.day_sample.store(at, Ordering::Relaxed);
                self.shared.sounding.store(true, Ordering::Relaxed);
            }
            None => {
                chans.iter_mut().for_each(|c| c.fill(0.0));
                self.next = None;
                self.shared.sounding.store(false, Ordering::Relaxed);
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for LtcGen {
    const CLAP_ID: &'static str = "ca.ward-beck.ltc-generator";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Ward-Beck LTC Generator: SMPTE ST 12-1 timecode from UTC, the computer's clock, a zone, TAI or the transport");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://xtm.wbsps.ca");
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Utility, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for LtcGen {
    const VST3_CLASS_ID: [u8; 16] = *b"WBS-LTC-Generatr";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Generator, Vst3SubCategory::Tools];
}

nih_export_clap!(LtcGen);
nih_export_vst3!(LtcGen);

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
        assert_eq!(OFFSETS_MIN[OFFSET_ZERO as usize], 0);
        assert_eq!(apart(10, DAY_S * 48000 - 10, DAY_S * 48000), 20);
    }

    /// What the plugin writes is read back by the Tap's own reader at every rate.
    #[test]
    fn the_taps_reader_reads_it() {
        for r in RATES {
            let mut l = Ltc::new(r, 48000);
            let start = (12 * 3600 + 34 * 60 + 56) * 48000;
            let mut buf = vec![0.0f64; 48000];
            l.fill(start, &mut buf);
            let mut d = Decoder::new(48000);
            let pcm: Vec<f32> = buf.iter().map(|s| *s as f32).collect();
            let words = d.push(&pcm);
            assert!(!words.is_empty(), "{}: no word read", r.model);
        }
    }
}
