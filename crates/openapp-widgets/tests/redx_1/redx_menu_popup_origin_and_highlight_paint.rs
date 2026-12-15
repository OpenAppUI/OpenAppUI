//! **bughunt-58 / MENU — confirmed-latent Menu defects (#4 HIGH, #11 MED).**
//!
//! `Menu` is mounted as `Popup<Menu>` at a NON-zero anchor; `Menu::paint`
//! lays its rows at `bounds.origin.y + i*ROW_HEIGHT`, and `Popup<W>`
//! forwards events to the inner widget with NO coordinate translation
//! (the runtime supplies the WINDOW-local pointer position). Two bugs
//! follow from the same root — the body never learns its own paint
//! origin:
//!
//!   - **#4 (HIGH) — MouseDown resolves the WRONG row.** `Menu::handle`
//!     computed `row = (pos.y / row_h()).floor()` treating the window-local
//!     `pos.y` as menu-local. At a popup origin of (0,0) this is correct
//!     by accident — and the existing `prop_s3_menu_hit_test_geometry`
//!     suite clicks against an implicit origin=(0,0), MASKING the bug.
//!     Paint the menu at origin.y = 200 (a real popup anchor), then click
//!     at the SCREEN-y of the first visible row; the first row must fire.
//!
//!   - **#11 (MED) — keyboard highlight is never PAINTED, and the
//!     highlight field is a non-reactive `Cell`.** ArrowDown advances the
//!     highlight, but `Menu::paint` drew no fill for the highlighted row,
//!     and because the field was a `Cell` (not a `Signal` read via
//!     `.get()` in paint) an ArrowDown write registered no
//!     widget-tracking edge — so it never marked the menu paint-dirty,
//!     i.e. the highlight change would not even schedule a repaint on the
//!     connected tree.
//!
//! Both witnesses are band-aid-immune: #4 pins the FIRED ROW at a
//! non-zero origin (a one-sided "+200 to the click" hack that didn't
//! also mirror the paint geometry would still mis-fire), and #11 pins
//! BOTH the painted highlight fill (over the correct row band) AND the
//! reactive paint-dirty subscription edge (the `Signal.get()` discipline
//! the container-cascade seam uses).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Key, Modifiers};

use openapp_platform_services::MenuItem;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::Menu;

// Card `w6-05b1` RE-POINT (not a weakening): a Menu's rows are its ITEMS — the
// RUNTIME resolves the row under a press through the menu's one item geometry
// over its committed bounds — so the #4 press arms mount the menu as a popup at
// the real non-zero anchor on a runtime (`MenuOnARuntime`) and press there.
#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;

use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

/// `menu` mounted as a popup anchored at window `(60, origin_y)`; the anchor
/// is pinned as a precondition (a clamped/flipped popup would make every
/// screen-y below meaningless).
fn mounted_at(seed: u64, menu: Menu, origin_y: f32) -> MenuOnARuntime {
    let m = MenuOnARuntime::mount(seed, menu, menu_on_a_runtime::Point::new(60.0, origin_y));
    let b = m.bounds();
    assert_eq!(
        (b.origin.x, b.origin.y),
        (60.0, origin_y),
        "precondition: the popup sits at its anchor"
    );
    m
}

/// The stock Small row (the Small row type × the density).
fn row_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

/// **GAPS G83 re-pin.** The panel reserves a vertical content inset above its
/// first row (`menu_chrome::MENU_PANEL_INSET_Y`), so row `i`'s band top is
/// `bounds.origin.y + PANEL_INSET_Y + i * ROW_H`. The contract this file pins
/// — the highlight fill is ONE row tall and sits on the HIGHLIGHTED row's
/// band, killing a hardcoded-row-0 band-aid — is unchanged.
const PANEL_INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;

/// Window-local top of row `i`'s band for a panel painted at `origin_y`.
fn row_top(origin_y: f32, i: f32) -> f32 {
    origin_y + PANEL_INSET_Y + i * row_h()
}

/// Build a fresh `EventCtx` (legacy 4-arg constructor) and run `f` with it.
fn with_ctx<R>(f: impl FnOnce(&mut EventCtx<'_>) -> R) -> R {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::default();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus);
    f(&mut ectx)
}

/// Bounds anchored at a NON-zero popup origin — the real `Popup<Menu>`
/// mount shape (`PopupAnchor::AtPoint`/`AtWidget` resolves to a non-zero
/// `origin.y`). 200-px-wide, N rows tall.
fn popup_bounds(origin_y: f32, n_rows: usize) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(60.0, origin_y),
        size: Size {
            // GAPS G83 — the panel's own height includes its vertical content
            // inset on both edges, so the full-bounds surface fill stays
            // distinguishable from a one-row-tall highlight band.
            width: 200.0,
            height: n_rows as f32 * row_h() + 2.0 * PANEL_INSET_Y,
        },
    }
}

/// Build an N-row all-enabled-Action menu + a shared index-aligned
/// fire-counter vec.
fn enabled_menu_with_counters(n: usize) -> (Menu, Rc<RefCell<Vec<u32>>>) {
    let fired = Rc::new(RefCell::new(vec![0u32; n]));
    let items = (0..n)
        .map(|i| {
            let fired = Rc::clone(&fired);
            {
        let __u48_label = format!("row{i}");
        let __u48_shortcut = None;
        let __u48_callback = move || {
                fired.borrow_mut()[i] += 1;
            };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.redx_1.redx_menu_popup_origin_and_highlight_paint.rs:127", __u48_sink)
    }
        })
        .collect();
    (Menu::new(items), fired)
}

/// All FILL rects recorded, in draw order.
fn fill_rects(mock: &MockPainter) -> Vec<Rect> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, .. } => Some(*rect),
            // Card `w6-05b1`: a menu row's fill is painted by the one item
            // paint door (`paint_item`) as a SQUARE rounded fill (radius 0 —
            // the menu family's square row look).
            PaintCall::FillRrect { rect, radius, .. } if *radius == 0.0 => Some(*rect),
            _ => None,
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────
// #4 (HIGH) — MouseDown at a non-zero popup origin resolves the right row
// ─────────────────────────────────────────────────────────────────────

/// Paint the menu at popup origin.y = 200, then dispatch a MouseDown at
/// the SCREEN-y of the FIRST visible row. The first row (and ONLY the
/// first row) must fire.
///
/// With the masked-origin bug, `row = (200 + 4) / 24 = 8` ⇒ out of
/// bounds for a 3-row menu ⇒ NOTHING fires (Ignored). The witness
/// REQUIRES the menu to remember its paint origin and subtract it.
#[test]
fn mousedown_at_nonzero_popup_origin_fires_first_visible_row() {
    on_main(|| {
        let origin_y = 200.0_f32;
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted_at(5_8401, menu, origin_y);

        // Click the vertical center of the FIRST visible row, in WINDOW
        // (screen) coordinates: origin.y + 0*`row_h()` + `row_h()`/2.
        let screen_y = origin_y + row_h() / 2.0;
        let result =
            runtime_input::press(&mut m.rt, menu_on_a_runtime::Point::new(70.0, screen_y)).down;

        assert_eq!(
            result,
            EventResult::Handled,
            "a click at the screen-y of the first visible row (origin.y={origin_y}) \
             must be Handled — the menu must map the window-local pos.y back into \
             its own painted bounds, not treat it as menu-local"
        );
        assert_eq!(
            fired.borrow().as_slice(),
            &[1, 0, 0],
            "the FIRST visible row must fire (row 0). With the masked-origin bug \
             `row = floor((origin.y+12)/24)` lands out of bounds ⇒ no row fires."
        );
    });
}

/// At a non-zero popup origin, clicking the screen-y of the SECOND
/// visible row fires exactly row 1 (pins that the origin subtraction is
/// the EXACT paint origin, not an off-by-one or a fixed fudge).
#[test]
fn mousedown_at_nonzero_popup_origin_fires_second_visible_row() {
    on_main(|| {
        let origin_y = 200.0_f32;
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted_at(5_8402, menu, origin_y);

        // Center of the SECOND visible row.
        let screen_y = origin_y + row_h() + row_h() / 2.0;
        let result =
            runtime_input::press(&mut m.rt, menu_on_a_runtime::Point::new(70.0, screen_y)).down;

        assert_eq!(result, EventResult::Handled);
        assert_eq!(
            fired.borrow().as_slice(),
            &[0, 1, 0],
            "second visible row (row 1) must fire at screen-y = origin.y + 1.5*row_h()"
        );
    });
}

/// A click ABOVE the painted popup (screen-y < origin.y) is out of the
/// menu's bounds and must NOT fire any row — the bounds-contains guard.
/// Under the masked-origin bug this y maps to a positive in-bounds row
/// and would spuriously fire.
#[test]
fn mousedown_above_popup_origin_fires_nothing() {
    on_main(|| {
        let origin_y = 200.0_f32;
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted_at(5_8403, menu, origin_y);

        // y = 30: well above the popup's top edge (origin.y = 200).
        let result =
            runtime_input::press(&mut m.rt, menu_on_a_runtime::Point::new(70.0, 30.0)).down;

        // Card `w6-05b1` RE-POINT: on a runtime a press outside the popup is
        // the popup's OUTSIDE click — the runtime dismisses the menu; the
        // menu's own contract is that no row fires.
        let _ = result;
        assert_eq!(
            m.rt.popup_stack_depth(),
            0,
            "the above-popup press dismisses the menu"
        );
        assert_eq!(
            fired.borrow().as_slice(),
            &[0, 0, 0],
            "no row fires for an above-popup click"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// #11 (MED) — keyboard highlight is painted + marks the menu paint-dirty
// ─────────────────────────────────────────────────────────────────────

/// After ArrowDown highlights row 0, `Menu::paint` must emit a highlight
/// FILL rect over row 0's band — distinct from the full-bounds surface
/// fill and the (hairline) separators. Before the fix, NO highlight fill
/// was painted, so the keyboard-selected row was invisible.
#[test]
fn arrow_down_highlight_is_painted_over_the_selected_row() {
    on_main(|| {
        let origin_y = 200.0_f32;
        let (menu, _fired) = enabled_menu_with_counters(3);

        // Drive ArrowDown so the highlight lands on row 0.
        with_ctx(|ctx| {
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r, EventResult::Handled);
        });
        assert_eq!(menu.highlighted_for_test(), Some(0));

        let bounds = popup_bounds(origin_y, 3);
        let mock = paint_into_mock(&menu, bounds);

        // Row 0's band starts at the panel's content inset.
        let row0_top = row_top(origin_y, 0.0);

        // A highlight fill is a NON-full-bounds fill confined to row 0's
        // band (height ≈ `row_h()`, NOT the full menu height; NOT a ~1px
        // separator hairline). The full-bounds surface fill spans all 3
        // rows (height = 72), so it is excluded by the band check.
        let has_row0_highlight = fill_rects(&mock).iter().any(|r| {
            let within_row0 = r.origin.y >= row0_top - 0.5 && r.origin.y <= row0_top + 0.5;
            let one_row_tall = (r.size.height - row_h()).abs() <= 1.0;
            within_row0 && one_row_tall
        });

        assert!(
            has_row0_highlight,
            "ArrowDown highlighted row 0, so Menu::paint must emit a one-row-tall \
             highlight fill at the top of the painted bounds (y≈{row0_top}, \
             height≈{}). Recorded fills: {:?}",
            row_h(),
            fill_rects(&mock)
        );
    });
}

/// The painted highlight tracks the HIGHLIGHTED row: ArrowDown twice
/// puts the highlight on row 1, and the highlight fill must move to
/// row 1's band (not stay on row 0). Kills a hardcoded-row-0 band-aid.
#[test]
fn highlight_fill_follows_the_highlighted_row() {
    on_main(|| {
        let origin_y = 100.0_f32;
        let (menu, _fired) = enabled_menu_with_counters(3);

        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> row 0
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> row 1
        });
        assert_eq!(menu.highlighted_for_test(), Some(1));

        let mock = paint_into_mock(&menu, popup_bounds(origin_y, 3));

        let row1_top = row_top(origin_y, 1.0);
        let on_row1 = fill_rects(&mock).iter().any(|r| {
            let within_row1 = (r.origin.y - row1_top).abs() <= 0.5;
            let one_row_tall = (r.size.height - row_h()).abs() <= 1.0;
            within_row1 && one_row_tall
        });
        let on_row0 = fill_rects(&mock).iter().any(|r| {
            let within_row0 = (r.origin.y - row_top(origin_y, 0.0)).abs() <= 0.5;
            let one_row_tall = (r.size.height - row_h()).abs() <= 1.0;
            within_row0 && one_row_tall
        });

        assert!(
            on_row1,
            "highlight on row 1 must paint a fill at y≈{row1_top}. Fills: {:?}",
            fill_rects(&mock)
        );
        assert!(
            !on_row0,
            "highlight moved to row 1 — no one-row-tall fill should remain on row 0's band"
        );
    });
}

/// The highlight field is reactive: painting the menu under a P3.6
/// widget-tracking scope registers a `(menu_id, PaintOnly)` edge via the
/// `highlighted.get()` read in `Menu::paint`, so a subsequent ArrowDown
/// (which WRITES `highlighted`) enqueues `(menu_id, PaintOnly)` onto the
/// pending-widget-dirty queue — i.e. the highlight change marks the menu
/// paint-dirty.
///
/// Under the original non-reactive `Cell`, paint reads no signal, so no
/// edge is registered, and the ArrowDown write enqueues NOTHING → RED.
/// This is the exact `.get()`-subscription discipline pinned by
/// `seam_d5_l3_container_signal_flip_cascade`.
#[test]
fn arrow_down_marks_the_menu_paint_dirty() {
    on_main(|| {
        let origin_y = 200.0_f32;
        let (menu, _fired) = enabled_menu_with_counters(3);
        let menu_id = WidgetId::from_raw(NonZeroU64::new(0x4E55).unwrap());

        // Paint under a widget-tracking scope so `highlighted.get()` in
        // Menu::paint registers a (menu_id, PaintOnly) auto-tracking edge.
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(menu_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&menu, popup_bounds(origin_y, 3));
        }
        SignalRuntime::clear_pending_widget_dirty();

        // The ArrowDown WRITE to `highlighted` must enqueue the menu's
        // paint-dirty entry via propagate_signal_write_to_widget_dirty.
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
        });

        let marked_dirty = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == menu_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        assert!(
            marked_dirty,
            "ArrowDown writes `highlighted`; with `highlighted` a Signal READ via \
             `.get()` in Menu::paint (under a widget-tracking scope), that write \
             must enqueue (menu_id, PaintOnly) onto the pending-widget-dirty queue \
             so the menu repaints with the new highlight. A non-reactive Cell \
             registers no subscription edge and marks nothing dirty."
        );
    });
}
