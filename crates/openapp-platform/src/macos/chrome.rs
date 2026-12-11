//! [`WindowChrome::Custom`](crate::WindowChrome::Custom) on macOS.
//!
//! The window keeps AppKit's titled frame (rounded corners, shadow, resize
//! edges, the traffic lights) with a transparent, title-less band and a
//! full-size content view, so the app's content covers the band (the winit
//! attributes in `OpenAppHandler::build_attributes`). This module does the two
//! things winit has no attribute for:
//!
//! - AppKit must not drag the band by itself: the chrome's draggable regions
//!   decide what moves the window, so the window is not `movable` and a move
//!   the chrome routes is started explicitly ([`begin_move`]);
//! - the traffic lights are laid out where [`ChromeFrame`] says they are —
//!   vertically centred in the app's title bar, at its leading inset. AppKit
//!   re-lays the title band out on resize and on key changes, so the platform
//!   loop calls [`layout_traffic_lights`] again after those.

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow, NSWindowButton, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::chrome::{ChromeFrame, TRAFFIC_LIGHT_PITCH};

/// The live `NSWindow` behind a winit window.
fn ns_window(window: &winit::window::Window) -> Option<Retained<NSWindow>> {
    let view = crate::macos::accesskit_adapter::ns_view_ptr_from_winit(window)?;
    // TESTED-BY: openapp-widget::native_window_macos::custom_chrome_window_extends_content_under_a_transparent_title_bar
    // SAFETY: extraction returns the NSView owned by this live winit window;
    // the platform loop holds the window for the duration of this call and
    // no reference escapes it. AppKit calls stay on the main thread.
    let view = unsafe { &*view.cast::<NSView>() };
    view.window()
}

/// Make a freshly created custom-chrome window ready: AppKit stops dragging
/// the band, and the traffic lights move into the app's title bar.
pub(crate) fn install(window: &winit::window::Window, chrome: &ChromeFrame) {
    let Some(ns) = ns_window(window) else { return };
    ns.setMovable(false);
    layout(&ns, chrome);
}

/// Lay the traffic lights out again (AppKit restores its own layout on resize
/// and on key-state changes).
pub(crate) fn layout_traffic_lights(window: &winit::window::Window, chrome: &ChromeFrame) {
    if let Some(ns) = ns_window(window) {
        layout(&ns, chrome);
    }
}

/// Start the OS move of a custom-chrome window from the current press. The
/// window is movable only for the start of the drag, so AppKit never drags
/// the band on its own.
pub(crate) fn begin_move(window: &winit::window::Window) -> Result<(), String> {
    let ns = ns_window(window);
    if let Some(ns) = &ns {
        ns.setMovable(true);
    }
    let started = window.drag_window().map_err(|error| error.to_string());
    if let Some(ns) = &ns {
        ns.setMovable(false);
    }
    started
}

fn layout(ns: &NSWindow, chrome: &ChromeFrame) {
    if !chrome.shows_controls() || ns.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let buttons = [
        NSWindowButton::NSWindowCloseButton,
        NSWindowButton::NSWindowMiniaturizeButton,
        NSWindowButton::NSWindowZoomButton,
    ]
    .map(|kind| ns.standardWindowButton(kind));
    let [Some(close), ..] = &buttons else { return };
    let bar = f64::from(chrome.title_bar_height());
    let inset = f64::from(chrome.traffic_light_inset());
    let window_height = ns.frame().size.height;
    // TESTED-BY: openapp-widget::native_window_macos::custom_chrome_window_extends_content_under_a_transparent_title_bar
    // SAFETY: `superview` / `setFrame` / `setFrameOrigin` on the standard
    // window buttons and the title-band views AppKit owns for this live
    // window, called on the main thread while the platform loop holds it.
    // AppKit nests each button in the title-bar view inside the title-bar
    // container; when that shape is absent nothing is moved.
    unsafe {
        let Some(title_bar) = close.superview() else {
            return;
        };
        let Some(container) = title_bar.superview() else {
            return;
        };
        let band = bar.max(close.frame().size.height);
        let mut frame = container.frame();
        frame.size.height = band;
        frame.origin.y = window_height - band;
        container.setFrame(frame);
        title_bar.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(frame.size.width, band),
        ));
        for (index, button) in buttons.iter().enumerate() {
            let Some(button) = button else { continue };
            let height = button.frame().size.height;
            let x = inset + index as f64 * f64::from(TRAFFIC_LIGHT_PITCH);
            button.setFrameOrigin(NSPoint::new(x, (band - height) / 2.0));
        }
    }
}
