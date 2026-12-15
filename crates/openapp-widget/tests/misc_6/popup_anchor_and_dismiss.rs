//! PLAN §8.5 #37 — Generalized Popup<W> anchor positions + dismiss-on-
//! outside-click + click-inside-no-dismiss + Esc-dismiss.
//!
//! Per `docs/build/phase4/p4-3-popup-primitive.md` §"Sub-deliverable F".
//!
//! Five sub-cases — one composite `#[test]`:
//!
//! | Sub-case | Setup | Assertion |
//! |---|---|---|
//! | (a) Anchor Below | trigger `(100, 100, 50, 30)`; popup `(200, 100)` | origin `(100, 130)` |
//! | (b) Anchor Above | same trigger; popup `(200, 100)` | origin `(100, 0)` |
//! | (c) Anchor Left | same trigger; popup `(80, 100)` | origin `(20, 100)` |
//! | (d) Anchor Right | same trigger; popup `(80, 100)` | origin `(150, 100)` |
//! | (e) Outside-click dismiss + click-inside-no-dismiss | popup open at `(100, 130, 200, 100)`; MouseDown at `(50, 50)` → dismissed; reopen + MouseDown at `(150, 150)` → still open | `popup_stack` len transitions correctly |
//!
//! Sub-cases (a)-(d) verify `openapp_widget::resolve_anchor` directly
//! against the four directional variants. Sub-case (e) drives the full
//! runtime dispatch path: the popup's
//! [`openapp_widget::Popup::__p4_3_mount`] pushes onto
//! `Runtime::popup_stack`, the runtime's `dispatch_event` MouseDown arm
//! routes outside-click to `dismiss_topmost_popup`, and an inside-click
//! falls through without dismissing.
//!
//! **Mutation target.** Revert the popup-stack dispatch arm in
//! `Runtime::dispatch_event` (line ~2256-2300; the
//! `dismiss_topmost_popup` call); sub-case (e) MUST fail because the
//! outside-click stops dismissing the popup.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::{
    resolve_anchor, PaintCtx, Popup, PopupAnchor, PopupDismissReason, Renderable, Runtime, Widget,
};

// ─── Singleton main-thread worker (mirror of dialog_dismiss_paths.rs) ──

use openapp_test_worker::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── Sub-case (a) — Anchor Below ──────────────────────────────────────

fn check_anchor_below() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup_size = Size {
        width: 200.0,
        height: 100.0,
    };
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup_size,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(100.0, 130.0),
        "(a) Below: popup origin must be (target.x, target.bottom)"
    );
    assert_eq!(r.size, popup_size, "(a) Below: popup size preserved");
}

// ─── Sub-case (b) — Anchor Above ──────────────────────────────────────

fn check_anchor_above() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup_size = Size {
        width: 200.0,
        height: 100.0,
    };
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::above(),
        target,
        popup_size,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(100.0, 0.0),
        "(b) Above: popup origin must be (target.x, target.top - popup.height)"
    );
}

// ─── Sub-case (c) — Anchor Left ───────────────────────────────────────

fn check_anchor_left() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup_size = Size {
        width: 80.0,
        height: 100.0,
    };
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::left(),
        target,
        popup_size,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(20.0, 100.0),
        "(c) Left: popup origin must be (target.left - popup.width, target.y)"
    );
}

// ─── Sub-case (d) — Anchor Right ──────────────────────────────────────

fn check_anchor_right() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup_size = Size {
        width: 80.0,
        height: 100.0,
    };
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::right(),
        target,
        popup_size,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(150.0, 100.0),
        "(d) Right: popup origin must be (target.right, target.y)"
    );
}

// ─── Sub-case (e) — Outside-click dismiss + click-inside-no-dismiss + Esc ──

/// Popup content rect for sub-case (e). Mirrors sub-case (a)'s resolved
/// anchor for Below (`(100, 130, 200, 100)`).
const POPUP_CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

fn check_outside_click_dismiss_and_inside_click_no_dismiss() {
    let mut runtime = fresh_runtime();

    // Insert a root widget into the arena. The production `push_popup<W>`
    // wrapper inserts the popup widget itself and returns its `PopupId`; the
    // test inspects `popup_stack_depth()` to verify the transitions.
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let popup: Popup = Popup::new(EmptyLeaf)
        .dismiss_on_outside_click(true)
        .dismiss_on_escape(true);

    // Mount via the production wrapper (PU-1), then seed the popup's content
    // bounds via the already-public setter (PU-6 migration).
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    // Pre-state checks.
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(e) pre-state: popup_stack_depth == 1 after mount"
    );
    assert_eq!(
        runtime.popup_stack_topmost_id(),
        Some(id),
        "(e) pre-state: topmost popup id matches the id the wrapper minted"
    );

    // ── Outside-click → dismiss ──
    let outside_pos = Point::new(50.0, 50.0);
    assert!(
        outside_pos.x < POPUP_CONTENT_RECT.origin.x || outside_pos.y < POPUP_CONTENT_RECT.origin.y,
        "test setup: outside_pos must be outside the popup's rect"
    );
    let outside_event = openapp_platform::input_recipe::MouseDown {
        pos: outside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "(e) outside-click must be consumed by the popup-stack arm"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "(e) post-outside-click: popup_stack_depth == 0 (popup dismissed)"
    );

    // ── Re-mount (a fresh popup — `push_popup` consumed the first by value) +
    //    verify click-inside-no-dismiss ──
    let popup2: Popup = Popup::new(EmptyLeaf)
        .dismiss_on_outside_click(true)
        .dismiss_on_escape(true);
    let id2 = runtime.push_popup(popup2, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id2, POPUP_CONTENT_RECT);
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(e) re-mount: popup_stack_depth == 1"
    );

    let inside_pos = Point::new(150.0, 150.0);
    assert!(
        inside_pos.x >= POPUP_CONTENT_RECT.origin.x
            && inside_pos.x < POPUP_CONTENT_RECT.origin.x + POPUP_CONTENT_RECT.size.width
            && inside_pos.y >= POPUP_CONTENT_RECT.origin.y
            && inside_pos.y < POPUP_CONTENT_RECT.origin.y + POPUP_CONTENT_RECT.size.height,
        "test setup: inside_pos must be inside the popup's rect"
    );
    let inside_event = openapp_platform::input_recipe::MouseDown {
        pos: inside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let _ = runtime.dispatch_event(&inside_event);
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(e) post-inside-click: popup STILL on stack (inside-click does NOT dismiss)"
    );

    // ── Esc → dismiss ──
    let esc_event = openapp_platform::input_recipe::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
        repeat: false,
    }
    .build();
    let result = runtime.dispatch_event(&esc_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "(e) Esc must be handled by the popup-stack arm"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "(e) post-Esc: popup_stack_depth == 0 (popup dismissed)"
    );

    // No trailing cleanup pop (PU-6): post-PU-2 the canonical dispatch-dismiss
    // path (the Esc dismiss above) pops the focus scope ITSELF, so an explicit
    // trailing unmount here would DOUBLE-POP the scope stack. The Esc dismiss
    // already balanced both stacks.
}

// ─── Sub-case (f) — popup-over-modal: popup intercepts outside-click FIRST ──
//
// ARCH §3.11 L1478 (dispatch ordering BINDING): the popup-stack arm
// runs BEFORE the dialog-stack arm. A popup mounted on top of an open
// modal dialog intercepts an outside-click and dismisses BEFORE the
// modal scrim swallows it. ARCH §5.2/§5.5 L1925: the ordered
// interception ladder is popup → dialog → FindBar.
//
// This is the ONLY shape with BOTH stacks non-empty, so it is the only
// witness of the relative popup-vs-dialog ordering. The click point
// lies OUTSIDE both the popup content rect AND the dialog content rect
// (in the dialog scrim margin) so both arms compete for it:
//   - Normal order  → popup arm dismisses the popup first (depth 1→0),
//     returns Handled, and the dialog arm never runs (dialog stays 1).
//   - Perturbed (dialog arm moved above popup arm) → the dialog arm
//     sees the click outside its content rect, consumes + returns
//     Handled FIRST, so the popup arm never runs and the popup stays
//     mounted (depth stays 1) → assertion (1) flips RED.

/// Dialog content rect for sub-case (f)/(g). Disjoint from
/// `POPUP_CONTENT_RECT` so a single click can be outside BOTH.
const DIALOG_CONTENT_RECT: Rect = Rect {
    origin: Point::new(300.0, 300.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

fn check_popup_over_modal_outside_click_wins() {
    let mut runtime = fresh_runtime();

    let (dialog_widget_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // Push a modal DIALOG first (default policy: esc + outside-click
    // both true). Seed its content bounds so the dialog arm hit-tests
    // against a real rect.
    let _dialog_id = runtime.push_dialog(
        dialog_widget_id,
        openapp_widget::OverlayDismissPolicy::default(),
        Some(DIALOG_CONTENT_RECT),
        Box::new(|| {}),
    );

    // Mount a popup ON TOP of the modal with outside-click dismissal (PU-1
    // wrapper mints the popup widget + returns its `PopupId`).
    let popup: Popup = Popup::new(EmptyLeaf).dismiss_on_outside_click(true);
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(f) pre-state: popup on top of modal (popup_stack_depth == 1)"
    );
    assert_eq!(
        runtime.dialog_stack_depth(),
        1,
        "(f) pre-state: modal dialog underneath (dialog_stack_depth == 1)"
    );

    // Click OUTSIDE both the popup rect AND the dialog content rect.
    let outside_pos = Point::new(50.0, 50.0);
    assert!(
        !rect_in(POPUP_CONTENT_RECT, outside_pos),
        "(f) setup: click must be outside the popup rect"
    );
    assert!(
        !rect_in(DIALOG_CONTENT_RECT, outside_pos),
        "(f) setup: click must be outside the dialog content rect (in the scrim margin)"
    );

    let outside_event = openapp_platform::input_recipe::MouseDown {
        pos: outside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside_event);

    // (1) The POPUP intercepts and dismisses FIRST — popup_stack_depth
    //     transitions 1→0. Under the perturbation (dialog arm above the
    //     popup arm), the modal scrim consumes the outside-click first,
    //     the popup arm never runs, and this stays 1 → RED.
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "(f) ARCH §3.11 L1478 ordering: the popup-stack arm runs BEFORE \
         the dialog-stack arm, so the popup intercepts the outside-click \
         and dismisses FIRST (popup_stack_depth 1→0). If the dialog arm \
         ran first it would consume the click before the popup arm and \
         the popup would stay mounted."
    );
    // (2) The modal is NOT dismissed by this same click — the popup arm
    //     consumed it before the dialog arm could see it.
    assert_eq!(
        runtime.dialog_stack_depth(),
        1,
        "(f) the modal dialog is NOT touched by the popup's outside-click \
         (the popup arm consumed the event before the dialog arm ran)"
    );
    // (3) The event is consumed.
    assert_eq!(
        result,
        EventResult::Handled,
        "(f) outside-click on a popup-over-modal is Handled"
    );

    // No trailing cleanup pop (PU-6): the outside-click dismiss above already
    // popped the popup (depth 1→0) AND, post-PU-2, its focus scope — an
    // explicit trailing dismiss here would double-pop. `id` is bound only to
    // document what was mounted; the dispatch dismiss owns the teardown.
    let _ = id;
}

// ─── Sub-case (g) — popup outside-click is consumed regardless of policy ──
//
// ARCH §5.5 L1925: "modals capture all mouse events outside their
// bounds; popups capture the next mouse-up" — the outside-click is
// CONSUMED (Handled) regardless of the dismiss policy. The popup arm's
// `return EventResult::Handled` (runtime.rs:3114) is UNCONDITIONAL; the
// `dismiss_topmost_popup` call is gated on `outside_click_allowed`, but
// the consume is not. With `dismiss_on_outside_click(false)` an
// outside-click must still be Handled AND must NOT dismiss the popup.
//
// Perturbation: gate the consume (return Handled) on
// `outside_click_allowed`. With policy OFF the consume would not fire →
// result != Handled → assertion (a) flips RED.

fn check_popup_outside_click_consumed_even_with_policy_off() {
    let mut runtime = fresh_runtime();

    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // Policy OFF: dismiss_on_outside_click(false). PU-1 wrapper mints the
    // popup widget + returns its `PopupId`.
    let popup: Popup = Popup::new(EmptyLeaf).dismiss_on_outside_click(false);
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(g) pre-state: popup mounted with dismiss_on_outside_click(false)"
    );

    let outside_pos = Point::new(50.0, 50.0);
    assert!(
        !rect_in(POPUP_CONTENT_RECT, outside_pos),
        "(g) setup: click must be outside the popup rect"
    );
    let outside_event = openapp_platform::input_recipe::MouseDown {
        pos: outside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside_event);

    // (a) Outside-click is STILL consumed (ARCH §5.5: popups capture the
    //     outside-click regardless of dismiss policy). Under the
    //     perturbation that gates the consume on `outside_click_allowed`,
    //     a policy-OFF popup would let the click fall through → RED.
    assert_eq!(
        result,
        EventResult::Handled,
        "(g) ARCH §5.5 L1925: a popup CONSUMES the outside-click \
         regardless of dismiss policy (the `return Handled` at \
         runtime.rs:3114 is unconditional); policy-OFF must NOT let the \
         click fall through"
    );
    // (b) Popup NOT dismissed because the policy is off.
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "(g) policy off: the popup is NOT dismissed (only the consume is \
         unconditional; dismiss_topmost_popup is gated on the policy bit)"
    );

    // Genuine teardown (the popup is STILL mounted — the policy-off outside
    // click did not dismiss it): the canonical by-id `dismiss_popup` (PU-2)
    // pops the stack entry + focus scope.
    runtime.dismiss_popup(id, PopupDismissReason::Programmatic);
}

/// Local point-in-rect helper (mirrors the runtime's `rect_contains`
/// half-open semantics used by the dispatch arms).
fn rect_in(r: Rect, p: Point) -> bool {
    p.x >= r.origin.x
        && p.x < r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y < r.origin.y + r.size.height
}

// ─── Composite test (PLAN §8.5 #37) ────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=ship-gate; mechanism=Runtime::dispatch_event popup_stack arm at runtime.rs ~line 2280 calls dismiss_topmost_popup on outside-click + Esc; resolve_anchor variants compute_preferred_rect per direction
#[test]
fn seam_popup_anchor_positions_and_dismiss_on_outside_click() {
    on_main(|| {
        check_anchor_below();
        check_anchor_above();
        check_anchor_left();
        check_anchor_right();
        check_outside_click_dismiss_and_inside_click_no_dismiss();
        check_popup_over_modal_outside_click_wins();
        check_popup_outside_click_consumed_even_with_policy_off();
    });
}

#[test]
fn popup_inside_click_outside_modal_panel_preserves_both_overlays() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (dialog_widget, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        let (root, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root);
        runtime.push_dialog(
            dialog_widget,
            openapp_widget::OverlayDismissPolicy::default(),
            Some(DIALOG_CONTENT_RECT),
            Box::new(|| {}),
        );
        let popup =
            runtime.push_popup(Popup::new(EmptyLeaf), openapp_widget::OverlayOrigin::Window);
        runtime.set_popup_bounds(popup, POPUP_CONTENT_RECT);
        let pos = Point::new(150.0, 150.0);
        assert!(rect_in(POPUP_CONTENT_RECT, pos));
        assert!(!rect_in(DIALOG_CONTENT_RECT, pos));
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(runtime.popup_stack_depth(), 1, "click belongs to the popup");
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "popup content is not the dialog scrim"
        );
    });
}
