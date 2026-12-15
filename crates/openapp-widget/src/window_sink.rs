//! The per-window native presentation bridge.
use openapp_geo::{CursorIcon, Rect};

/// Native presentation and live geometry for one runtime window.
///
/// [`crate::Runtime::bind_window_sink`] installs one complete sink when a native
/// [`openapp_platform::WindowHandle`] becomes available.
/// Replacing it replays the current title and re-arms IME/cursor publication,
/// so the replacement observes current state even without new input. IME
/// rectangles use window-logical coordinates. Scale is pulled at each context
/// build, never copied into a runtime cache. Cursor success acknowledges an
/// actual native application; rejection leaves the current icon retryable.
/// Implementations run on the runtime's owning thread and may synchronously
/// call application code; the runtime releases its sink-cell borrow first.
/// Headless runtimes use an inert sink until explicitly bound.
///
/// Sealed: the native window handle, the inert sink and the recording sink are
/// the framework's three implementations.
pub trait WindowSink: sealed::Sealed {
    /// Publish the caret rectangle in window-logical coordinates after paint.
    fn ime_cursor_area(&self, rect: Rect);
    /// Discard native marked text after the framework ends a composition.
    fn ime_reset(&self);
    /// Enable or disable native composition for the currently focused editor.
    fn ime_allowed(&self, allowed: bool);
    /// Select password (`true`) or ordinary (`false`) native input purpose.
    fn ime_purpose(&self, password: bool);
    /// Apply an icon; return `true` only when the native sink accepts it.
    fn cursor_icon(&self, icon: CursorIcon) -> bool;
    /// Set the native title to the current resolved reactive binding value.
    fn title(&self, title: &str);
    /// Pull the current live device scale for a layout or paint context.
    fn scale_factor(&self) -> f32;
}

pub(crate) mod sealed {
    /// The seal of [`super::WindowSink`].
    pub trait Sealed {}
    impl Sealed for openapp_platform::WindowHandle {}
    impl Sealed for super::UnboundWindowSink {}
}

impl WindowSink for openapp_platform::WindowHandle {
    fn ime_cursor_area(&self, rect: Rect) {
        self.set_ime_cursor_area(rect);
    }
    fn ime_reset(&self) {
        self.discard_ime_composition();
    }
    fn ime_allowed(&self, allowed: bool) {
        self.set_ime_allowed(allowed);
    }
    fn ime_purpose(&self, password: bool) {
        self.set_ime_purpose(password);
    }
    fn cursor_icon(&self, icon: CursorIcon) -> bool {
        self.try_set_cursor_icon(icon)
    }
    fn title(&self, title: &str) {
        self.set_title(title);
    }
    fn scale_factor(&self) -> f32 {
        openapp_platform::WindowHandle::scale_factor(self)
    }
}

pub(crate) struct UnboundWindowSink;
impl WindowSink for UnboundWindowSink {
    fn ime_cursor_area(&self, _: Rect) {}
    fn ime_reset(&self) {}
    fn ime_allowed(&self, _: bool) {}
    fn ime_purpose(&self, _: bool) {}
    fn cursor_icon(&self, _: CursorIcon) -> bool {
        false
    }
    fn title(&self, _: &str) {}
    fn scale_factor(&self) -> f32 {
        1.0
    }
}
