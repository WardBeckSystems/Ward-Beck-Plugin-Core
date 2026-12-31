// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! State: what a face drives. A setting's binding to the plugin's parameters, its value now, writing it back, and where
//! that value sits on a knob's travel. Parts the XTM (Ward-Beck XTM console) has and the plugin
//! lacks are drawn at rest; a VU (volume unit) meter reads VU decibels.

use super::layout::Knob;
use crate::egui::{Id, Ui};
use nih_plug::prelude::{Param, ParamPtr, ParamSetter};

// ---------------------------------------------------------------------------------------------
// What the face drives

/// What a setting of the face is in the plugin.
#[derive(Clone)]
pub enum Bind {
    /// a parameter; `to` turns its plain value into the face's setting, `from` back (both the identity by default)
    Param { parameter_pointer: ParamPtr, to: fn(f32) -> f32, from: fn(f32) -> f32 },
    /// interlocked keys, one parameter (a BoolParam) for each value 0, 1, 2 … of the face's setting
    Radio(Vec<ParamPtr>),
    /// kept by the panel alone (a meter's own keys), starting at this value
    Local(f32),
}

impl Bind {
    pub fn parameter<Parameter: Param>(parameter: &Parameter) -> Self {
        Bind::Param { parameter_pointer: parameter.as_ptr(), to: |value| value, from: |value| value }
    }
    /// a parameter whose plain value is not the face's setting (an index into the setting's values, and so on)
    pub fn mapped<Parameter: Param>(parameter: &Parameter, to: fn(f32) -> f32, from: fn(f32) -> f32) -> Self {
        Bind::Param { parameter_pointer: parameter.as_ptr(), to, from }
    }
    pub fn radio<Parameter: Param>(parameters: &[&Parameter]) -> Self {
        Bind::Radio(parameters.iter().map(|parameter| parameter.as_ptr()).collect())
    }
}

/// The plugin's side of a face: its settings by the face's keys, its meters by name.
pub trait Wiring {
    /// The parameter behind setting `key`; None: the part is drawn, at rest, and does nothing (the XTM has it, the
    /// plugin does not).
    fn bind(&self, key: &str) -> Option<Bind>;
    /// Meter `name` now: a lamp is lit above 0.5; a VU meter reads VU decibels.
    fn meter(&self, name: &str) -> f32;
}

pub(super) fn set(setter: &ParamSetter, parameter_pointer: ParamPtr, normalized: f32) {
    // SAFETY: the pointers come from the plugin's own `Params`, alive for as long as its editor
    unsafe {
        setter.raw_context.raw_begin_set_parameter(parameter_pointer);
        setter.raw_context.raw_set_parameter_normalized(parameter_pointer, normalized);
        setter.raw_context.raw_end_set_parameter(parameter_pointer);
    }
}

pub(super) fn plain(parameter_pointer: ParamPtr) -> f32 {
    // SAFETY: as `set`
    unsafe { parameter_pointer.modulated_plain_value() }
}

/// A setting's value now, as the face counts it.
pub(super) fn setting(binding: &Bind, ui: &Ui, id: Id) -> f32 {
    match binding {
        Bind::Param { parameter_pointer, to, .. } => to(plain(*parameter_pointer)),
        Bind::Radio(parameters) => parameters.iter().position(|parameter| plain(*parameter) > 0.5).unwrap_or(0) as f32,
        Bind::Local(default_value) => ui.ctx().data(|storage| storage.get_temp::<f32>(id)).unwrap_or(*default_value),
    }
}

pub(super) fn put(binding: &Bind, ui: &Ui, setter: &ParamSetter, id: Id, value: f32) {
    match binding {
        Bind::Param { parameter_pointer, from, .. } => {
            // SAFETY: as `set`
            let normalized = unsafe { parameter_pointer.preview_normalized(from(value)) };
            set(setter, *parameter_pointer, normalized);
        }
        Bind::Radio(parameters) => {
            let chosen = value.round().max(0.0) as usize;
            for (key_index, parameter) in parameters.iter().enumerate() {
                let want = if key_index == chosen { 1.0 } else { 0.0 };
                if (plain(*parameter) > 0.5) != (want > 0.5) || key_index == chosen {
                    set(setter, *parameter, want);
                }
            }
        }
        Bind::Local(_) => ui.ctx().data_mut(|storage| storage.insert_temp(id, value)),
    }
}

/// A local setting is kept under the key's own id, shared by every key of its set.
pub(super) fn id_of(key: &str, _id: Id) -> Id {
    Id::new(("wbs-local", key.to_string()))
}

/// 0 … 1 along a knob's travel for `setting`.
pub(super) fn travel_of(knob: &Knob, setting: f32) -> f32 {
    let travel = if knob.log {
        (setting / knob.minimum).ln() / (knob.maximum / knob.minimum).ln()
    } else {
        (setting - knob.minimum) / (knob.maximum - knob.minimum)
    };
    let travel = if knob.reverse { 1.0 - travel } else { travel };
    if travel.is_finite() {
        travel.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(super) fn setting_at(knob: &Knob, travel: f32) -> f32 {
    let travel = travel.clamp(0.0, 1.0);
    let travel = if knob.reverse { 1.0 - travel } else { travel };
    let setting = if knob.log {
        knob.minimum * (knob.maximum / knob.minimum).powf(travel)
    } else {
        knob.minimum + travel * (knob.maximum - knob.minimum)
    };
    match knob.step {
        Some(step) if step > 0.0 => ((setting / step).round() * step).clamp(knob.minimum.min(knob.maximum), knob.maximum.max(knob.minimum)),
        _ => setting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knob_travel_round_trips() {
        let knob: Knob = serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":0.1,"max":5,"log":true}"#).unwrap();
        for setting in [0.1f32, 0.5, 2.0, 5.0] {
            assert!((setting_at(&knob, travel_of(&knob, setting)) - setting).abs() < 1e-4);
        }
        let reversed: Knob =
            serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":1.5,"max":10,"log":true,"reverse":true,"step":0.1}"#).unwrap();
        assert!(travel_of(&reversed, 10.0) < 1e-6 && (travel_of(&reversed, 1.5) - 1.0).abs() < 1e-6);
    }
}
