//! The per-window intents a window was opened with, read
//! back on its [`WindowHandle`](crate::WindowHandle).
//!
//! A window's intents ride its [`WindowConfig`](crate::WindowConfig) and are
//! consumed by the widget app (`openapp-widget`, ABOVE this crate) at
//! `App::window_created`; that app keeps owning the intent maps and resolves
//! them per frame. It publishes each window's intent here as it consumes the
//! config, so the handle can answer without a crate cycle — the
//! `window_size_registry` layering. An entry retires when its window closes
//! (the platform's framework close hook); a window no app has opened reads the
//! defaults.

use std::cell::RefCell;
use std::collections::HashMap;

use openapp_geo::LayoutDirection;

use crate::window::{ThemeIntent, WindowId};

#[derive(Clone)]
struct Intents {
    direction: LayoutDirection,
    theme: ThemeIntent,
}

impl Default for Intents {
    fn default() -> Self {
        Self {
            direction: LayoutDirection::Auto,
            theme: ThemeIntent::FollowSystem,
        }
    }
}

thread_local! {
    static INTENTS: RefCell<HashMap<WindowId, Intents>> = RefCell::new(HashMap::new());
}

#[cfg_attr(debug_assertions, inline(never))]
fn retire(window: WindowId) {
    INTENTS.with(|m| {
        m.borrow_mut().remove(&window);
    });
}

#[cfg_attr(debug_assertions, inline(never))]
fn publish(window: WindowId, write: Box<dyn FnOnce(&mut Intents)>) {
    crate::window::register_window_close_hook(retire);
    INTENTS.with(|m| write(m.borrow_mut().entry(window).or_default()));
}

/// Framework plumbing: record the layout-direction intent (`Auto | Ltr | Rtl`)
/// `window` was opened with. Called by the widget app when it consumes the
/// window's config; apps set the intent with `WindowConfig::layout_direction`.
#[doc(hidden)]
pub fn publish_layout_direction(window: WindowId, direction: LayoutDirection) {
    publish(window, Box::new(move |i| i.direction = direction));
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn layout_direction(window: WindowId) -> LayoutDirection {
    INTENTS.with(|m| {
        m.borrow()
            .get(&window)
            .map_or(LayoutDirection::Auto, |i| i.direction)
    })
}

/// Framework plumbing: record the theme intent `window` resolved to when the
/// widget app created it. Apps set the intent with `WindowConfig::theme`.
#[doc(hidden)]
pub fn publish_theme_intent(window: WindowId, intent: ThemeIntent) {
    publish(window, Box::new(move |i| i.theme = intent));
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn theme_intent(window: WindowId) -> ThemeIntent {
    INTENTS.with(|m| {
        m.borrow()
            .get(&window)
            .map_or(ThemeIntent::FollowSystem, |i| i.theme.clone())
    })
}
