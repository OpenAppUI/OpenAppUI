//! **Card T2 — shared e2e harness helpers for the Controls-family
//! pointer / keyboard / pseudo-state / a11y witnesses.**
//!
//! Every T2 module drives the REAL stack — `WidgetApp` → `Runtime` through
//! `HeadlessHarness::dispatch_event` / `tick` — never `widget.handle()`
//! directly. The observables are committed `widget_bounds` via the runtime,
//! the arena pseudo-state bytes (`pseudo_state_bits`), bound `Signal` values
//! via `peek()`, the published AccessKit tree, and `on_click` fire counters.
//!
//! Not a `#[test]` module: it is `mod`-declared in `main.rs` so the sibling
//! T2 files can `use crate::behav_t2_common::*;`. `#![allow(dead_code)]`
//! because any one T2 file exercises only a subset of these helpers.

#![allow(dead_code)]
#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, ScrollPhase, UiEvent, WindowId};
use openapp_widget::{Runtime, WidgetApp};

/// A comfortable window for a small control matrix.
pub const WIN: Size = Size {
    width: 480.0,
    height: 640.0,
};

/// The `--full` control-variant / list-row count from the §7 card. Live count
/// is `n_scaled(N_CTRL_FULL)` so a divisor of 10 collapses the 40-control
/// matrix to a 4-cell smoke while `--full` (divisor 1) runs the whole thing.
/// The event matrix itself (press/release × 3 buttons, Tab/Space/Enter, hover,
/// wheel) is FIXED — never divided.
pub const N_CTRL_FULL: usize = 40;
/// The `--full` hoverable-list row count.
pub const N_ROWS_FULL: usize = 30;

/// `OPENAPP_STRESS_DIVISOR` (workspace default 10; `--full` = 1). Reads the
/// env — a plain read, never `set_var` — so it is edition-2024-safe.
pub fn divisor() -> usize {
    std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(10)
        .max(1)
}

/// Divide a `--full` count by the divisor, flooring at 1.
pub fn n_scaled(full: usize) -> usize {
    (full / divisor()).max(1)
}

/// The main-thread router used by every T2 body (mirrors the widgets-crate
/// `common::on_main` idiom).
pub use crate::common::on_main;

// ── Runtime / arena introspection ────────────────────────────────────────

/// Borrow the MAIN runtime.
pub fn rt(h: &HeadlessHarness<WidgetApp>) -> &Runtime {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime present")
}

/// The pseudo-state byte on `id` (0 when the widget is unknown).
pub fn bits(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> openapp_widget::PseudoBits {
    rt(h).arena().pseudo_state_bits(id)
}

pub fn has_bit(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bit: openapp_widget::PseudoBits,
) -> bool {
    bits(h, id) & bit != 0
}

/// Center of a laid-out rect.
pub fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Committed bounds of `id` through the runtime (panics if unmapped — tick
/// first).
pub fn bounds(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .unwrap_or_else(|| panic!("widget {id:?} has no laid-out bounds; tick first"))
}

/// Document-order DFS from the window root collecting every widget whose
/// `type_name()` contains `needle` (a `::`-qualified fragment such as
/// `"Button"`, `"chip::"`, `"segmented_control::"`). Order is stable
/// (explicit stack, children pushed in reverse so the first match is the
/// document-first widget of that kind).
pub fn find_all_by_type(h: &HeadlessHarness<WidgetApp>, needle: &str) -> Vec<WidgetId> {
    rt(h).find(openapp_platform::query::Query::type_name(needle))
}

/// The single widget of kind `needle` (panics on zero / more than one).
pub fn find_one_by_type(h: &HeadlessHarness<WidgetApp>, needle: &str) -> WidgetId {
    let all = find_all_by_type(h, needle);
    match all.len() {
        1 => all[0],
        n => panic!("expected exactly one `{needle}` widget, found {n}: {all:?}"),
    }
}

/// The first widget of kind `needle` in document order (panics on zero).
pub fn find_first_by_type(h: &HeadlessHarness<WidgetApp>, needle: &str) -> WidgetId {
    let all = find_all_by_type(h, needle);
    *all.first()
        .unwrap_or_else(|| panic!("no `{needle}` widget in the tree"))
}

/// Center of the first published AX node of `role` (panics if none / no
/// bounds). Reaches SYNTHETIC per-item nodes (radio options, rows, segments)
/// that have no `WidgetId` — the geometry-exact click target the raw widget
/// bounds cannot give.
pub fn first_role_center(h: &HeadlessHarness<WidgetApp>, role: openapp_a11y::AxRole) -> Point {
    let hits = h
        .find(openapp_platform::query::Query::role(role, None))
        .into_ax();
    let hit = hits
        .first()
        .unwrap_or_else(|| panic!("no {role:?} AX node published"));
    center(
        hit.bounds
            .unwrap_or_else(|| panic!("{role:?} AX node has no published bounds")),
    )
}

// ── Event drivers (through the runtime dispatch path) ─────────────────────

// One frame of settle time.

/// Dispatch a press+release of `button` at `pos`, then tick. Mirrors the
/// production two-event pointer gesture (`click_at` but for an arbitrary
/// button).
pub fn press_release_at(h: &mut HeadlessHarness<WidgetApp>, button: MouseButton, pos: Point) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = h.tick();
}

/// Press+release `button` at the CENTER of `id`'s committed bounds.
pub fn press_release_center(h: &mut HeadlessHarness<WidgetApp>, button: MouseButton, id: WidgetId) {
    let c = center(bounds(h, id));
    press_release_at(h, button, c);
}

/// Dispatch a MouseMove to `pos` + tick (hover resolution runs on the move).
pub fn move_to(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = h.tick();
}

/// Dispatch a wheel Scroll at `pos` (pointer STILL — no MouseMove) + tick.
pub fn scroll_at(h: &mut HeadlessHarness<WidgetApp>, pos: Point, delta_y: f32) {
    let _ = h.dispatch_event(&UiEvent::Scroll {
        pos,
        delta_x: 0.0,
        delta_y,
        modifiers: Modifiers::NONE,
        phase: ScrollPhase::Moved,
    });
    let _ = h.tick();
}
pub fn tab(h: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_h = &mut *(h);
        let __w606_key = Key::Tab;
        let __w606_mods = Modifiers::NONE;
        let _ = {
            let _ = __w606_h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: __w606_key.clone(),
                    modifiers: __w606_mods,
                    repeat: false,
                }
                .build(),
            );
            __w606_h.tick()
        };
        let _ = {
            let _ = __w606_h.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key: __w606_key,
                    modifiers: __w606_mods,
                }
                .build(),
            );
            __w606_h.tick()
        };
    };
}

/// Tab forward until the focused widget's `type_name()` contains `needle`
/// (bounded; panics if never reached — a real reachability failure). Returns
/// the focused id.
pub fn tab_to_type(h: &mut HeadlessHarness<WidgetApp>, needle: &str) -> WidgetId {
    for _ in 0..48 {
        tab(h);
        if let Some(id) = h.focused_widget() {
            if rt(h)
                .arena()
                .get(id)
                .map(|w| w.type_name().contains(needle))
                .unwrap_or(false)
            {
                return id;
            }
        }
    }
    panic!("Tab walk never reached a `{needle}` — not keyboard-reachable");
}
