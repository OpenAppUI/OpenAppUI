//! **The runtime-input door**: input to
//! a bare [`Runtime`] — a popup mounted on a runtime without a harness —
//! built on `openapp_platform::input_recipe`. A test or fixture calls these
//! instead of wrapping `Runtime::dispatch_event` itself.

use openapp_platform::{input_recipe, Key, Modifiers, MouseButton};
use openapp_widget::{EventResult, Runtime};

/// A window-local point (what the runtime's input takes).
type Point = openapp_geo::Point;

/// What a press answered: the press's dispatch result and the release's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed {
    /// The `MouseDown`'s result (a menu runs its command on the press).
    pub down: EventResult,
    /// The `MouseUp`'s result (a popup list commits on the release).
    pub up: EventResult,
}

/// The pointer moves to `pos`; the move's dispatch result.
pub fn hover(rt: &mut Runtime, pos: Point) -> EventResult {
    rt.dispatch_event(
        &input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    )
}

/// A primary press at `pos`: the pointer moves there, presses and releases
/// (the order real input arrives in).
pub fn press(rt: &mut Runtime, pos: Point) -> Pressed {
    press_button(rt, pos, MouseButton::Left)
}

/// A `button` press at `pos`: the pointer moves there, presses and releases.
pub fn press_button(rt: &mut Runtime, pos: Point, button: MouseButton) -> Pressed {
    let _ = hover(rt, pos);
    let down = rt.dispatch_event(
        &input_recipe::MouseDown {
            pos,
            button,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let up = rt.dispatch_event(
        &input_recipe::MouseUp {
            pos,
            button,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    Pressed { down, up }
}

/// A key press (no modifiers); its dispatch result.
pub fn key(rt: &mut Runtime, key: Key) -> EventResult {
    rt.dispatch_event(
        &input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    )
}
