// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! For the tests: a screen without a window, and a host that writes down what a face asks of it.
//!
//! - [`Screen`] runs egui frames with made-up pointer events and gives the shapes each frame painted.
//! - [`RecordingHost`] stands where a plug-in host stands behind `ParamSetter`. It cannot set a parameter (nih-plug
//!   keeps that to its own wrappers), so a parameter keeps its default and the writes themselves are what a test reads.

use crate::egui::{self, Color32, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Ui, Vec2};
use nih_plug::prelude::{GuiContext, ParamPtr, PluginApi, PluginState};
use std::sync::Mutex;

/// One call a face made to the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum HostCall {
    Begin(ParamPtr),
    Set(ParamPtr, f32),
    End(ParamPtr),
}

#[derive(Default)]
pub(crate) struct RecordingHost {
    calls: Mutex<Vec<HostCall>>,
}

impl RecordingHost {
    /// Gives the calls since the last time, and forgets them.
    pub(crate) fn take(&self) -> Vec<HostCall> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
    fn note(&self, call: HostCall) {
        self.calls.lock().unwrap().push(call);
    }
}

impl GuiContext for RecordingHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }
    fn request_resize(&self) -> bool {
        false
    }
    unsafe fn raw_begin_set_parameter(&self, parameter: ParamPtr) {
        self.note(HostCall::Begin(parameter));
    }
    unsafe fn raw_set_parameter_normalized(&self, parameter: ParamPtr, normalized: f32) {
        self.note(HostCall::Set(parameter, normalized));
    }
    unsafe fn raw_end_set_parameter(&self, parameter: ParamPtr) {
        self.note(HostCall::End(parameter));
    }
    fn get_state(&self) -> PluginState {
        unreachable!("a face never asks for the state")
    }
    fn set_state(&self, _state: PluginState) {
        unreachable!("a face never sets the state")
    }
}

/// The three calls of one whole write: begin, set, end.
pub(crate) fn whole_write(parameter: ParamPtr, normalized: f32) -> Vec<HostCall> {
    vec![HostCall::Begin(parameter), HostCall::Set(parameter, normalized), HostCall::End(parameter)]
}

/// The values written, in order, whatever the parameter.
pub(crate) fn values_set(calls: &[HostCall]) -> Vec<f32> {
    calls.iter().filter_map(|call| if let HostCall::Set(_, value) = call { Some(*value) } else { None }).collect()
}

/// A screen with no window: `draw` paints one frame of it.
pub(crate) struct Screen<Draw: FnMut(&mut Ui)> {
    context: egui::Context,
    size: Vec2,
    seconds: f64,
    pub(crate) modifiers: Modifiers,
    draw: Draw,
}

impl<Draw: FnMut(&mut Ui)> Screen<Draw> {
    /// A screen of `size` points that has drawn twice. Why: a face loads its font in its first frame, and egui finds
    /// what is under the pointer from where the parts were in the frame before.
    pub(crate) fn new(size: Vec2, draw: Draw) -> Self {
        let mut screen = Screen { context: egui::Context::default(), size, seconds: 0.0, modifiers: Modifiers::NONE, draw };
        screen.frame(vec![]);
        screen.frame(vec![]);
        screen
    }

    /// Runs one frame, a sixtieth of a second after the last, with these events, and gives what it painted.
    pub(crate) fn frame(&mut self, events: Vec<Event>) -> Vec<Shape> {
        self.seconds += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.seconds),
            modifiers: self.modifiers,
            events,
            ..Default::default()
        };
        let draw = &mut self.draw;
        let output = self.context.run(input, |context| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(context, |ui| draw(ui));
        });
        output.shapes.into_iter().map(|clipped| clipped.shape).collect()
    }

    pub(crate) fn move_to(&mut self, position: Pos2) {
        self.frame(vec![Event::PointerMoved(position)]);
    }
    fn button(&mut self, position: Pos2, pressed: bool) -> Vec<Shape> {
        self.frame(vec![Event::PointerButton { pos: position, button: PointerButton::Primary, pressed, modifiers: self.modifiers }])
    }
    pub(crate) fn press(&mut self, position: Pos2) {
        self.move_to(position);
        self.button(position, true);
    }
    pub(crate) fn release(&mut self, position: Pos2) {
        self.button(position, false);
    }
    pub(crate) fn click(&mut self, position: Pos2) {
        self.press(position);
        self.release(position);
    }
    /// Turns the wheel one notch over `position`: up for a positive `notch`.
    pub(crate) fn scroll(&mut self, position: Pos2, notch: f32) {
        self.move_to(position);
        self.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, notch), modifiers: self.modifiers }]);
    }
    /// Puts the pointer off the screen. Why: the next frame then shows the face with nothing under the pointer.
    pub(crate) fn rest(&mut self) -> Vec<Shape> {
        self.frame(vec![Event::PointerGone]);
        self.frame(vec![])
    }
}

/// Every text among `shapes`, in the order painted.
pub(crate) fn texts(shapes: &[Shape]) -> Vec<String> {
    shapes.iter().filter_map(|shape| if let Shape::Text(text) = shape { Some(text.galley.text().to_string()) } else { None }).collect()
}

/// The ends of every line segment of `colour` among `shapes`.
pub(crate) fn segments(shapes: &[Shape], colour: Color32) -> Vec<[Pos2; 2]> {
    shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::LineSegment { points, stroke } if stroke.color == colour => Some(*points),
            _ => None,
        })
        .collect()
}

/// The shapes that lie wholly within `reach` of `centre`. Why: one part of a face, without its neighbours.
pub(crate) fn shapes_near(shapes: &[Shape], centre: Pos2, reach: f32) -> Vec<Shape> {
    let area = Rect::from_center_size(centre, Vec2::splat(2.0 * reach));
    shapes.iter().filter(|shape| area.contains_rect(shape.visual_bounding_rect())).cloned().collect()
}
