//! Test-support recording of the complete native window protocol.
use crate::WindowSink;
use openapp_geo::{CursorIcon, Rect};
use std::{cell::RefCell, rc::Rc};

/// An ordered observation made by a complete recording window sink.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowSinkEvent {
    /// A window-logical caret rectangle published after paint.
    ImeCursorArea(Rect),
    /// The framework ended a composition and discarded native marked text.
    ImeReset,
    /// The focused editor's native composition enablement.
    ImeAllowed(bool),
    /// The focused editor's password purpose.
    ImePurpose(bool),
    /// A requested native cursor icon, including rejected attempts.
    CursorIcon(CursorIcon),
    /// The resolved title, including initial replay to a replacement sink.
    Title(String),
    /// The current value returned by a live scale pull.
    ScaleFactor(f32),
}
type Observer = Rc<dyn Fn(WindowSinkEvent) -> bool>;

/// Records a complete window bridge in call order without booting a native window.
///
/// Every method records before notifying the optional observer. The observer's
/// result acknowledges cursor application only; other notifications carry no
/// decision. A dynamic scale provider models a window moving between screens.
/// Existing fine-grained witnesses can inspect their original capture through
/// one typed observer while new witnesses compare the complete event sequence.
/// Binding this object uses the same Runtime door as a production WindowHandle.
pub struct RecordingWindowSink {
    events: RefCell<Vec<WindowSinkEvent>>,
    observer: Option<Observer>,
    scale: Rc<dyn Fn() -> f32>,
}
impl Default for RecordingWindowSink {
    fn default() -> Self {
        Self {
            events: RefCell::new(Vec::new()),
            observer: None,
            scale: Rc::new(|| 1.0),
        }
    }
}
impl RecordingWindowSink {
    /// Observe the typed protocol and optionally reject cursor applications.
    pub fn with_observer(observer: Observer) -> Self {
        Self {
            observer: Some(observer),
            ..Self::default()
        }
    }
    /// Model a live scale pull; this test adapter never caches the returned value.
    pub fn with_scale_provider(scale: Rc<dyn Fn() -> f32>) -> Self {
        Self {
            scale,
            ..Self::default()
        }
    }
    /// Snapshot the complete ordered protocol without consuming observations.
    pub fn events(&self) -> Vec<WindowSinkEvent> {
        self.events.borrow().clone()
    }
    /// Consume recorded observations while retaining the same bound sink.
    pub fn take_events(&self) -> Vec<WindowSinkEvent> {
        self.events.take()
    }
    fn record(&self, event: WindowSinkEvent) -> bool {
        self.events.borrow_mut().push(event.clone());
        self.observer.as_ref().is_none_or(|observe| observe(event))
    }
}
impl crate::window_sink::sealed::Sealed for RecordingWindowSink {}
impl WindowSink for RecordingWindowSink {
    fn ime_cursor_area(&self, rect: Rect) {
        self.record(WindowSinkEvent::ImeCursorArea(rect));
    }
    fn ime_reset(&self) {
        self.record(WindowSinkEvent::ImeReset);
    }
    fn ime_allowed(&self, allowed: bool) {
        self.record(WindowSinkEvent::ImeAllowed(allowed));
    }
    fn ime_purpose(&self, password: bool) {
        self.record(WindowSinkEvent::ImePurpose(password));
    }
    fn cursor_icon(&self, icon: CursorIcon) -> bool {
        self.record(WindowSinkEvent::CursorIcon(icon))
    }
    fn title(&self, title: &str) {
        self.record(WindowSinkEvent::Title(title.to_owned()));
    }
    fn scale_factor(&self) -> f32 {
        let scale = (self.scale)();
        self.record(WindowSinkEvent::ScaleFactor(scale));
        scale
    }
}
