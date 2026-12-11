//! **CARD B — `scroll_area` reveals its focused descendant (focus-scrolls-
//! into-view).**
//!
//! When focus moves to a widget INSIDE a `scroll_area` that is off-screen
//! (Tab, click, or a widget's `auto_focus` at mount), the enclosing
//! `scroll_area` must scroll it into view — the runtime, on a focus CHANGE,
//! walks the ancestor chain of the newly-focused widget, and for every
//! enclosing scroll viewport computes the focused widget's rect in that
//! viewport's CONTENT coordinate space (its offset-free committed bounds
//! minus the viewport's own committed origin — the same offset-free frame the
//! AX window-mapping / hit-test descent consume) and asks the viewport to
//! reveal it via the generic `Widget::reveal_descendant` hook, which
//! `ScrollArea` implements as `ScrollController::ensure_visible`.
//!
//! ## What this pins (band-aid-immune)
//!
//! - **B-1 (reveal):** an off-screen focusable descendant, once focused,
//!   scrolls into the viewport — the controller offset advances so the
//!   descendant's content-space rect falls inside `[offset, offset+viewport]`.
//!   At HEAD nothing wires focus → scroll, so `offset.y` stays 0 and the
//!   descendant stays below the fold → RED.
//! - **B-2 (already-visible ⇒ no scroll):** focusing a descendant that is
//!   ALREADY inside the viewport does NOT move the offset (`ensure_visible`
//!   is a no-op when the rect is already visible).
//! - **B-3 (a user scroll is not overridden on the next unrelated frame):**
//!   the reveal fires ONLY on a focus CHANGE. After the reveal, a user scroll
//!   that moves the focused widget back off-screen is NOT undone by the next
//!   frame — the focus id is unchanged, so no re-reveal fights the user.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the runtime focus-change reveal driver (or the `ScrollArea`
//! `reveal_descendant` override) leaves `offset.y == 0` after focus → re-RED
//! B-1. Reverting the FOCUS-CHANGE guard (revealing every frame) re-reveals
//! after the user scroll → re-RED B-3.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_widget::{Runtime, Sizable, Widget, WidgetHandle};
use openapp_widgets::{button, column, container, scroll_area, spacer_of, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 200.0,
};

fn focus(runtime: &mut Runtime, id: WidgetId) {
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
}

// ─────────────────────────────────────────────────────────────────────────
// B-1 — focusing an OFF-SCREEN descendant scrolls it into view.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b1_focusing_offscreen_descendant_scrolls_it_into_view() {
    on_main(|| {
        let controller = ScrollController::new();
        let mut runtime = Runtime::new(wid(9101));
        let c = controller.clone();
        // A tall column: an 800px spacer pushes the button far below a 200px
        // viewport, so the button starts off-screen.
        let root = runtime.scope_run(move || {
            scroll_area(column().child(spacer_of(800.0)).child(button("Deep"))).with_controller(c)
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "B-1 baseline: unfocused, the viewport is at the top"
        );

        // Focus the off-screen button, then run one production frame.
        let button_id = {
            runtime
                .find(openapp_platform::query::Query::type_name("Button").in_subtree(root_id))
                .first()
                .copied()
                .expect("find_button: declared query target is present")
        };
        focus(&mut runtime, button_id);
        runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);

        let off = controller.offset_signal().get().y;
        assert!(
            off > 0.0,
            "B-1: focusing the off-screen button must scroll it into view \
             (offset.y advances from 0), got {off}. At HEAD focus is not wired \
             to scroll → offset stays 0 → the button stays below the fold → RED."
        );
        // The revealed rect must actually be inside the viewport window:
        // content-space button top ≈ 800; a correct reveal bottom-aligns it,
        // so the offset lands between (800 - viewport) and 800.
        assert!(
            off <= 800.0 + 0.5,
            "B-1: the reveal must not overscroll past the button (offset ≈ \
             content_top - or bounded by content_top), got {off}"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// B-2 — focusing an ALREADY-VISIBLE descendant does NOT scroll.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b2_focusing_visible_descendant_does_not_scroll() {
    on_main(|| {
        let controller = ScrollController::new();
        let mut runtime = Runtime::new(wid(9102));
        let c = controller.clone();
        // Button FIRST (at content-y 0, inside the 200px viewport), then a
        // 2000px spacer so the content still OVERFLOWS (a scroll range exists,
        // but the button does not need it).
        let root = runtime.scope_run(move || {
            scroll_area(column().child(button("Top")).child(spacer_of(2000.0))).with_controller(c)
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        let button_id = {
            runtime
                .find(openapp_platform::query::Query::type_name("Button").in_subtree(root_id))
                .first()
                .copied()
                .expect("find_button: declared query target is present")
        };
        focus(&mut runtime, button_id);
        runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);

        let off = controller.offset_signal().get().y;
        assert!(
            off.abs() <= 0.5,
            "B-2: focusing an already-visible descendant must NOT scroll \
             (ensure_visible is a no-op when the rect is already in view), \
             got offset.y = {off}."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// B-3 — a user scroll is NOT overridden on the next (no-focus-change) frame.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b3_user_scroll_not_overridden_without_focus_change() {
    on_main(|| {
        let controller = ScrollController::new();
        let mut runtime = Runtime::new(wid(9103));
        let c = controller.clone();
        let root = runtime.scope_run(move || {
            scroll_area(column().child(spacer_of(800.0)).child(button("Deep"))).with_controller(c)
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // Focus the off-screen button + one frame → it reveals (offset > 0).
        let button_id = {
            runtime
                .find(openapp_platform::query::Query::type_name("Button").in_subtree(root_id))
                .first()
                .copied()
                .expect("find_button: declared query target is present")
        };
        focus(&mut runtime, button_id);
        runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
        assert!(
            controller.offset_signal().get().y > 0.0,
            "B-3 setup: the initial focus must reveal the button"
        );

        // The USER scrolls back to the top (a wheel scroll up) — the focused
        // button is now off-screen again, but focus did NOT change.
        let _ = runtime.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(150.0, 100.0),
            delta_x: 0.0,
            delta_y: -10_000.0,
            modifiers: Modifiers::NONE,
        });
        assert!(
            controller.offset_signal().get().y.abs() <= 0.5,
            "B-3 setup: the user wheel-scroll returns the viewport to the top"
        );

        // Another frame — NO focus change. The reveal must fire only on a
        // focus CHANGE, so it must NOT drag the viewport back to the button.
        runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
        let off = controller.offset_signal().get().y;
        assert!(
            off.abs() <= 0.5,
            "B-3: with no focus change, the reveal must NOT re-scroll and fight \
             the user's scroll — offset must stay where the user left it (0), \
             got {off}. Revealing every frame (dropping the focus-change guard) \
             yanks it back → RED."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// B-4 — NESTED viewports: reveal only the NEAREST, never mis-scroll the OUTER.
//
// A widget inside an inner scroll_area is focused. The nearest (inner) viewport
// must reveal it; the OUTER viewport must NOT move. The offset-free committed
// rect the reveal driver reads is valid CONTENT geometry for the nearest
// viewport only — once the inner viewport scrolls to reveal the widget, the
// widget's visible position within the outer content is the (scrolled) inner-
// viewport box, NOT the widget's raw offset-free point. Handing that raw rect
// to the outer viewport scrolls it to the wrong region and pushes the just-
// focused widget OFF the top — strictly worse than leaving the outer at rest.
//
// AP#18: delete the `return` in `scroll_focused_descendant_into_view`
// (restoring the "reveal EVERY enclosing viewport" walk) and the outer viewport
// scrolls to ~content_y(button) ≈ 800 → the `outer_off.abs() <= 0.5` assert
// flips RED (the nested double-scroll bug this pins).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b4_nested_viewports_reveal_only_the_nearest_not_the_outer() {
    on_main(|| {
        let inner_c = ScrollController::new();
        let outer_c = ScrollController::new();
        let mut runtime = Runtime::new(wid(9104));
        let ic = inner_c.clone();
        let oc = outer_c.clone();
        // OUTER scroll_area → column[ INNER 200px-tall scroll_area whose content
        // OVERFLOWS (spacer 800 + button, so the button is below the inner
        // viewport), then a 2000px spacer so the OUTER also has a scroll range ].
        let root = runtime.scope_run(move || {
            scroll_area(
                column()
                    .child(
                        container().height(200.0).body(
                            scroll_area(column().child(spacer_of(800.0)).child(button("Deep")))
                                .with_controller(ic),
                        ),
                    )
                    .child(spacer_of(2000.0)),
            )
            .with_controller(oc)
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        let button_id = {
            runtime
                .find(openapp_platform::query::Query::type_name("Button").in_subtree(root_id))
                .first()
                .copied()
                .expect("find_button: declared query target is present")
        };
        focus(&mut runtime, button_id);
        runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);

        let inner_off = inner_c.offset_signal().get().y;
        let outer_off = outer_c.offset_signal().get().y;
        // The NEAREST (inner) viewport reveals the button.
        assert!(
            inner_off > 0.0,
            "B-4: the nearest (inner) viewport must reveal the focused button \
             (inner offset.y advances from 0), got {inner_off}."
        );
        // The OUTER viewport must stay put — nearest-only.
        assert!(
            outer_off.abs() <= 0.5,
            "B-4: the OUTER viewport must NOT scroll for a widget nested in an \
             inner viewport, got outer offset.y = {outer_off}. A non-zero value \
             means the reveal walked past the nearest viewport and mis-scrolled \
             the outer — the nested double-scroll bug (revealing the widget's \
             offset-free rect, which is NOT its visible position after the inner \
             viewport scrolled)."
        );
    });
}
