// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! **Adversarial-conformance card F, cell 2 — `TabPanel` × C2
//! (mid-interaction source mutation of a live detachable tear).**
//!
//! Condition class C2: begin a detachable tear on a live tab, then mutate the
//! reactive state the tear reads (the caller-owned selection `Signal<T>`, or a
//! concurrent detach of the SAME / a DIFFERENT tab) WHILE the tear is in flight,
//! then continue + terminate the tear through the real production mouse-path
//! (`MouseDown → arm → MouseMove(threshold) → MouseUp` → the registered
//! `TabTearPayload<T>` drop → `perform_detach`).
//!
//! # Model-shape note (why the mutation is on `selected` / the detach set)
//!
//! `TabPanel`'s tab SET is a STATIC builder collection (`tabs: Vec<(T,String)>`)
//! — there is NO `Signal<Vec<tab>>` to shrink mid-tear. WIDGETS.md §A.1.7 is
//! explicit that the caller owns the tab model and rebuilds on removal ("the
//! `closable` caller-owned idiom"; `on_detach` hands the torn value back for the
//! app to re-home). So the reactive state that CAN change under a live tear is
//! (a) the caller-owned `selected: Signal<T>` and (b) the widget's own
//! detached/closed sets (a concurrent detach through the same `perform_detach`
//! body the app would drive). These witnesses mutate BOTH mid-tear.
//!
//! # The oracle (documented behavior — band-aid-immune observables)
//!
//! From the §A.1.7 tear contract + the `perform_detach` rustdoc:
//!   1. **Idempotent detach fence** — `perform_detach` "Reject[s] a value … already
//!      closed/detached (idempotent — a duplicate drop is a no-op)". So a tab
//!      concurrently detached mid-tear joins the detached set EXACTLY ONCE.
//!   2. **Selection never silently blanks** — a torn SELECTED tab auto-moves the
//!      bound selection to the first live tab; an externally-set selection is
//!      honored (the content pane shows a live tab body, never nothing when a
//!      live tab remains).
//!   3. **Finite geometry, no crash** — every resolved tab-body arena rect stays
//!      finite; the drop hit-test + registered handler run against the mutated
//!      reactive state without panic.
//!
//! The observable is the REAL resolved arena rect from
//! `Runtime::bounds_for_test_support()` + the `detached_values_for_test()` /
//! `selected.peek()` peeks (the `behav_tab_panel_tear_off_float.rs` idiom), never
//! a dispatch return value. DO NOT weaken or `#[ignore]`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{tab_panel, TabPanel, TabPosition};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// The Top tab bar band: the Body label's R15 line box + 18, never under 32
/// (`tab_panel.rs` `tab_row_thickness`).
fn bar() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn with_panel<R>(runtime: &Runtime, id: WidgetId, f: impl FnOnce(&TabPanel<u32>) -> R) -> R {
    let arena = runtime.arena();
    let widget = arena.get(id).expect("TabPanel root in arena");
    let panel = (widget as &dyn std::any::Any)
        .downcast_ref::<TabPanel<u32>>()
        .expect("root is the mounted TabPanel<u32>");
    f(panel)
}

/// A tab body's resolved arena rect if placed, else `None` (a detached body
/// still resolves — to the float rect — but guard against any missing entry so
/// the adversarial path never `expect`-panics).
fn body_rect_opt(
    runtime: &Runtime,
    panel_id: WidgetId,
    idx: usize,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let node = TabPanel::<u32>::body_node_id_for_test_support(runtime, panel_id, idx)?;
    runtime.bounds_for_test_support().get(node)
}

fn finite_nonneg<S>(r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}

fn moved<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    (a.origin.x - b.origin.x).abs() > 1.0
        || (a.origin.y - b.origin.y).abs() > 1.0
        || (a.size.width - b.size.width).abs() > 1.0
        || (a.size.height - b.size.height).abs() > 1.0
}

/// Mount a THREE-tab detachable panel (values 0/1/2, selected=0). Returns the
/// runtime, the panel arena id, the caller-bound selection `Signal`, and the
/// `detached()` spy (records EVERY value it fires with, to catch a double-fire).
type DetachLog = Rc<std::cell::RefCell<Vec<u32>>>;
fn mount_detachable3(window_raw: u64) -> (Runtime, WidgetId, Signal<u32>, DetachLog) {
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).unwrap());
    let mut runtime = Runtime::new(window);
    let (panel, selected, log) = runtime.scope_run(|| {
        let selected = Signal::new(0_u32);
        let log: DetachLog = Rc::new(std::cell::RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let panel = tab_panel(selected.clone())
            .position(TabPosition::Top)
            .detachable(true)
            .tab(0_u32, "Alpha", test_box(50.0, 50.0))
            .tab(1_u32, "Bravo", test_box(50.0, 50.0))
            .tab(2_u32, "Carol", test_box(50.0, 50.0));
        // Owner ruling #1: the detach is the `detached()` one-shot; the
        // subscription is persisted into the runtime's scope.
        panel
            .detached()
            .listen(move |v| log_in.borrow_mut().push(*v));
        (panel, selected, log)
    });
    let (panel_id, _h) = runtime.insert_dyn_scoped(Box::new(panel));
    runtime.set_root(panel_id);
    runtime.layout(VIEWPORT);
    (runtime, panel_id, selected, log)
}

/// The panel's committed frame and native drop point. This fixture mounts the
/// panel directly as an untransformed, unscrolled window root.
fn frame_and_tear_point(
    runtime: &Runtime,
    panel_id: WidgetId,
) -> (
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    Point,
) {
    let frame = runtime
        .bounds_for_test_support()
        .get(panel_id)
        .expect("root panel resolved rect");
    let tear = openapp_geo::space::Point::new(
        frame.origin.x + frame.size.width * 0.5,
        frame.origin.y + bar() + (frame.size.height - bar()) * 0.5,
    );
    (frame, tear)
}

/// Assert every registered tab body resolves to a finite rect (no corruption).
fn assert_all_bodies_finite(runtime: &Runtime, panel_id: WidgetId, n: usize) {
    for idx in 0..n {
        if let Some(r) = body_rect_opt(runtime, panel_id, idx) {
            assert!(
                finite_nonneg(r),
                "tab body {idx} resolved rect must be finite/non-negative, got {r:?}"
            );
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// (1) Tear the SELECTED tab; externally re-point `selected` mid-tear; complete.
//     The external selection is honored, the torn body floats, geometry finite.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn external_selection_change_mid_tear_is_honored_and_finite() {
    on_main(|| {
        let (mut runtime, panel_id, selected, log) = mount_detachable3(0x0ADF_7A01);
        let docked0 = body_rect_opt(&runtime, panel_id, 0).expect("tab 0 docked");
        let (frame, tear) = frame_and_tear_point(&runtime, panel_id);

        // Begin the tear of tab 0 (the selected tab): press + arm + cross threshold.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + 10.0;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        with_panel(&runtime, panel_id, |p| p.arm_tear_for_test(0));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        // ADVERSITY — external selection change mid-tear: the app re-points the
        // caller-owned selection Signal to tab 2 WHILE tab 0's tear is in flight.
        selected.set(2_u32);
        let _ = runtime.flush_signals();

        // Terminate the tear over the content region.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: tab 0 detached exactly once; on_detach fired once.
        with_panel(&runtime, panel_id, |p| {
            assert_eq!(
                p.detached_values_for_test(),
                vec![0_u32],
                "the torn tab 0 must join the detached set exactly once"
            );
        });
        assert_eq!(
            *log.borrow(),
            vec![0_u32],
            "`detached` must fire exactly once with the torn value"
        );
        // The externally-set selection (2) is honored — perform_detach only
        // auto-moves when the TORN tab was selected, and here selection had moved
        // off tab 0 mid-tear, so tab 2 stays selected (the content pane shows a
        // live body, never blanks).
        assert_eq!(
            selected.peek(),
            2_u32,
            "an external selection change mid-tear must be honored (no clobber to \
             the tear's auto-move target)"
        );
        // Geometry: tab 0's body floated off the content box; tab 2's body holds
        // the content box; all bodies finite.
        let floated0 = body_rect_opt(&runtime, panel_id, 0).expect("torn body resolves");
        assert!(
            moved(floated0, docked0),
            "the torn tab 0 body must move off the content box into the float layer, \
             {docked0:?} → {floated0:?}"
        );
        let body2 = body_rect_opt(&runtime, panel_id, 2).expect("tab 2 body resolves");
        assert!(
            (body2.origin.y - bar()).abs() < 2.0,
            "the selected tab 2 body must occupy the content box (below the bar), \
             got {body2:?}"
        );
        assert_all_bodies_finite(&runtime, panel_id, 3);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (2) Concurrent detach of the SAME tab mid-tear — the idempotent fence: the
//     tab joins the detached set exactly once, on_detach fires once, no crash.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn concurrent_detach_of_same_tab_mid_tear_is_idempotent() {
    on_main(|| {
        let (mut runtime, panel_id, selected, log) = mount_detachable3(0x0ADF_7A02);
        let (frame, tear) = frame_and_tear_point(&runtime, panel_id);

        // Begin the tear of tab 1.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + 10.0;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        with_panel(&runtime, panel_id, |p| p.arm_tear_for_test(1));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        // ADVERSITY — a CONCURRENT detach of the SAME tab 1 through the app-driven
        // detach path (the same perform_detach body an app that removes the tab
        // out from under the tear would hit), mid-tear.
        with_panel(&runtime, panel_id, |p| p.detach_for_test(1));
        let _ = runtime.flush_signals();

        // Terminate the tear — the drop re-issues perform_detach(1) on an
        // ALREADY-detached tab → the fence makes it a no-op.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: tab 1 detached EXACTLY ONCE (no double-push), on_detach fired once.
        with_panel(&runtime, panel_id, |p| {
            assert_eq!(
                p.detached_values_for_test(),
                vec![1_u32],
                "a tab detached concurrently mid-tear must join the detached set \
                 exactly once (the idempotent fence), got a double-push"
            );
        });
        assert_eq!(
            *log.borrow(),
            vec![1_u32],
            "on_detach must fire exactly once despite the concurrent + terminal \
             detach of the same tab"
        );
        // Selection coherent — tab 0 was selected and never detached, so it holds.
        assert_eq!(
            selected.peek(),
            0_u32,
            "the un-torn selection must be untouched"
        );
        assert_all_bodies_finite(&runtime, panel_id, 3);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (3) Tear tab X while a DIFFERENT tab Y is concurrently detached mid-tear —
//     the live set shrinks from under the tear. Both detach, the sole remaining
//     tab shows, geometry finite, no crash.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn concurrent_detach_of_other_tab_mid_tear_shrinks_live_set_coherently() {
    on_main(|| {
        let (mut runtime, panel_id, selected, log) = mount_detachable3(0x0ADF_7A03);
        // Select tab 0 (default). We tear tab 0 and concurrently detach tab 1.
        let (frame, tear) = frame_and_tear_point(&runtime, panel_id);

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + 10.0;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        with_panel(&runtime, panel_id, |p| p.arm_tear_for_test(0));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        // ADVERSITY — concurrently detach a DIFFERENT live tab (tab 1) mid-tear,
        // shrinking the live set the terminal auto-move will choose from.
        with_panel(&runtime, panel_id, |p| p.detach_for_test(1));
        let _ = runtime.flush_signals();

        // Terminate the tear of tab 0.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = tear.x;
            let __w606_input_1 = tear.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: both tab 1 (concurrent) and tab 0 (tear) are detached; the sole
        // remaining live tab is 2, and the auto-move landed selection on it (the
        // torn tab 0 WAS selected, so selection auto-moved to the first live tab,
        // which after tab 1's concurrent detach is tab 2 — never a detached value,
        // never blank while a live tab remains).
        with_panel(&runtime, panel_id, |p| {
            let d = p.detached_values_for_test();
            assert_eq!(d.len(), 2, "exactly two tabs detached, got {d:?}");
            assert!(
                d.contains(&0) && d.contains(&1),
                "tabs 0 and 1 detached, got {d:?}"
            );
        });
        assert_eq!(
            selected.peek(),
            2_u32,
            "tearing the selected tab 0 (with tab 1 concurrently gone) must \
             auto-move selection to the sole live tab 2, not a detached value"
        );
        // on_detach fired for both, once each (order: concurrent 1 then tear 0).
        assert_eq!(
            *log.borrow(),
            vec![1_u32, 0_u32],
            "on_detach must fire once per real detach, in order"
        );
        // The live tab 2 body holds the content box; all bodies finite.
        let body2 = body_rect_opt(&runtime, panel_id, 2).expect("tab 2 body resolves");
        assert!(
            (body2.origin.y - bar()).abs() < 2.0,
            "the promoted live tab 2 body must occupy the content box, got {body2:?}"
        );
        assert_all_bodies_finite(&runtime, panel_id, 3);
    });
}
