// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The inserts whose DSP lives in their own module repo `<Function>.WBSps.ca/rust` (user, 2026-12-13: "each deserves
//! its own repo"): the crate has the JSON settings itself (`process`, `settings`, `set`, `meters`), so the insert here
//! only hands them on.
//!
//! - M425 Trim Module (Trim.WBSps.ca, wbs-m425)
//!
//! Why one file: every one of them is the same four lines; a new one is one `repo_insert!` line.

use super::Dsp;
use serde_json::{Map, Value};

/// Makes insert `$name` over the repo crate's type `$ty`. Why: the crates share the shape of the Dsp trait, without
/// depending on this crate (no cycle: Plugin-Core takes them by git URL).
macro_rules! repo_insert {
    ($name:ident, $ty:ty) => {
        pub struct $name(pub $ty);
        impl Dsp for $name {
            fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
                self.0.process(sample_rate, chans)
            }
            fn settings(&self) -> Value {
                self.0.settings()
            }
            fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
                self.0.set(c)
            }
            fn meters(&self) -> Value {
                self.0.meters()
            }
        }
    };
}

repo_insert!(M425, wbs_m425::Trim);

#[cfg(test)]
mod tests {
    use crate::Insert;
    use serde_json::json;

    #[test]
    fn m425_is_an_insert_with_its_settings() {
        let mut i = Insert::new("M425").expect("M425 is listed");
        i.dsp.set(json!({"sel": 2, "invert": true}).as_object().unwrap()).unwrap();
        let s = i.dsp.settings();
        assert_eq!((s["sel"].clone(), s["invert"].clone(), s["pre_gain_db"].clone()), (json!(2), json!(true), json!(0.0)));
        let mut a = vec![0.5f32; 64];
        let mut b = vec![0.5f32; 64];
        i.dsp.process(48000, &mut [&mut a, &mut b]);
        assert_eq!((a[10], b[10]), (0.5, -0.5));
    }
}
