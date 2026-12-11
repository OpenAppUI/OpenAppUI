//! ARM 4 — **MANDATORY multi-window guard** (the D9 factory trap).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; per-window queue partitioning + D9)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `WidgetId` is PER-ARENA, not global: two windows both mint `WidgetId(1)` for
//! their first widget. Each `Runtime` owns its OWN `reactive_rebuild_queue` Rc.
//! The fix keys NOTHING on a global `WidgetId`; instead the ambient per-window
//! queue scope (pushed around each window's mount + rebuild) partitions
//! correctness for free. This witness mounts TWO windows through the REAL
//! per-window FACTORY path (`WidgetApp::with_per_window_body` → `window_created`
//! → `scope_run(factory)` → `insert_dyn` — the D9 site), both arenas minting
//! overlapping ids, and asserts:
//!
//!   - setting ONLY window A's signal swaps A's subtree and DOES NOT touch B, AND
//!   - (symmetric) setting ONLY window B's signal swaps B and DOES NOT touch A.
//!
//! This is the arm that catches a "factory path still frozen" regression that
//! would otherwise ship green (the MAIN-window D8 path could be wired while the
//! D9 factory path is not) AND a "global-WidgetId sink cross-fires the other
//! window" regression (window A's swap spuriously rebuilding window B's
//! same-id node).
//!
//! AP#18: reverting the D9 factory-mount scope wrap leaves BOTH factory windows
//! frozen → every swap assertion re-REDs. Reverting to a global `WidgetId`-keyed
//! sink would cross-fire (B's id-1 node rebuilds when A's id-1 signal changes) →
//! the "B did NOT swap" assertions re-RED.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical template). ──────────────────

use openapp_widgets_testkit::on_main;

/// A trivial leaf for the MAIN window (constructed by `WidgetApp::new`; MAIN is
/// not part of the factory test — only the two secondary windows are).
struct MainLeaf;
impl openapp_widget::Renderable for MainLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MainLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "MainLeaf"
    }
}

/// The single child WidgetId currently held by `node_id`.
fn child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    kids.first().copied()
}

/// The `type_name()` of `node_id`'s single child.
fn child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let child = child_id(rt, node_id)?;
    Some(rt.arena().get(child).expect("child resident").type_name())
}

#[test]
fn behav_react_two_window_no_cross_rebuild() {
    on_main(|| {
        // Two secondary window ids. Both arenas independently mint WidgetId(1)
        // for their first widget — the overlap the per-window queue must
        // partition.
        let win_a = WindowId::from_raw(NonZeroU64::new(2).expect("nz"));
        let win_b = WindowId::from_raw(NonZeroU64::new(3).expect("nz"));

        // Per-window signals, keyed by WindowId. The factory reads the signal
        // for the window it is building.
        let sig_a = Signal::new(0i32);
        let sig_b = Signal::new(0i32);
        let mut signals: HashMap<WindowId, Signal<i32>> = HashMap::new();
        signals.insert(win_a, sig_a.clone());
        signals.insert(win_b, sig_b.clone());
        let signals = Rc::new(RefCell::new(signals));

        let signals_for_factory = Rc::clone(&signals);
        let mut app =
            WidgetApp::new(|| WidgetApp::root(MainLeaf)).with_per_window_body(move |wid| {
                let sig = signals_for_factory
                    .borrow()
                    .get(&wid)
                    .expect("per-window signal registered before window_created")
                    .clone();
                Box::new(dynamic(sig, (), |k: &i32, _| -> Box<dyn Widget> {
                    match *k {
                        0 => Box::new(container()),
                        _ => Box::new(text("swapped")),
                    }
                })) as Box<dyn Widget>
            });

        // Mount BOTH secondary windows through the REAL factory path (the same
        // hook the platform drain calls — D9 site).
        let cfg = WindowConfig::default();
        let handle_a = empty_window_handle_for_test_support(win_a);
        let handle_b = empty_window_handle_for_test_support(win_b);
        app.window_created(win_a, &cfg, &handle_a);
        app.window_created(win_b, &cfg, &handle_b);

        // Settle both windows' initial mint.
        for wid in [win_a, win_b] {
            let rt = app.runtime_mut(wid).expect("window runtime");
            rt.drive_reactive_rebuilds_for_test_support();
        }

        // Resolve each window's Dynamic node + its initial child.
        let node_a = {
            let rt = app.runtime(win_a).expect("win A runtime");
            let root = rt.root().expect("win A root");
            {
                (rt).find(openapp_platform::query::Query::of::<Dynamic<i32>>().in_subtree(root))
                    .first()
                    .copied()
            }
            .expect("win A Dynamic mounted")
        };
        let node_b = {
            let rt = app.runtime(win_b).expect("win B runtime");
            let root = rt.root().expect("win B root");
            {
                (rt).find(openapp_platform::query::Query::of::<Dynamic<i32>>().in_subtree(root))
                    .first()
                    .copied()
            }
            .expect("win B Dynamic mounted")
        };

        // Both windows minted overlapping ids (the structural premise).
        assert_ne!(
            node_a.raw(),
            node_b.raw(),
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );

        let (a_child_0, a_type_0) = {
            let rt = app.runtime(win_a).expect("win A");
            (
                child_id(rt, node_a).expect("A child"),
                child_type(rt, node_a).expect("A type"),
            )
        };
        let (b_child_0, b_type_0) = {
            let rt = app.runtime(win_b).expect("win B");
            (
                child_id(rt, node_b).expect("B child"),
                child_type(rt, node_b).expect("B type"),
            )
        };
        assert_eq!(a_type_0, "Container", "A initial arm");
        assert_eq!(b_type_0, "Container", "B initial arm");

        // ── Set ONLY window A's signal. Drive BOTH windows' drains. ──────────
        sig_a.set(1);
        for wid in [win_a, win_b] {
            let rt = app.runtime_mut(wid).expect("window runtime");
            rt.drive_reactive_rebuilds_for_test_support();
        }

        let (a_child_1, a_type_1) = {
            let rt = app.runtime(win_a).expect("win A");
            (
                child_id(rt, node_a).expect("A child"),
                child_type(rt, node_a).expect("A type"),
            )
        };
        let (b_child_1, b_type_1) = {
            let rt = app.runtime(win_b).expect("win B");
            (
                child_id(rt, node_b).expect("B child"),
                child_type(rt, node_b).expect("B type"),
            )
        };

        // A swapped.
        assert!(
            a_child_1 != a_child_0 && a_type_1 == "Text",
            "TWO-WINDOW (factory D9): window A's signal changed, so window A must \
             swap. child {a_child_0:?} -> {a_child_1:?}, type {a_type_0} -> {a_type_1}. \
             The factory-mounted reactive node never self-installed: the D9 \
             `insert_dyn` was not wrapped in `with_reactive_queue_scope`."
        );
        // B did NOT swap (it shares A's id but lives in a different arena +
        // queue; A's write must not cross-fire B).
        assert!(
            b_child_1 == b_child_0 && b_type_1 == "Container",
            "TWO-WINDOW (no cross-rebuild): window A's signal changed, so window B \
             must NOT swap (it shares A's WidgetId but in a SEPARATE arena + queue). \
             B changed: child {b_child_0:?} -> {b_child_1:?}, type {b_type_0} -> \
             {b_type_1}. A global-WidgetId sink would cross-fire B here."
        );

        // ── Symmetric: set ONLY window B's signal. ──────────────────────────
        sig_b.set(1);
        for wid in [win_a, win_b] {
            let rt = app.runtime_mut(wid).expect("window runtime");
            rt.drive_reactive_rebuilds_for_test_support();
        }

        let (a_child_2, a_type_2) = {
            let rt = app.runtime(win_a).expect("win A");
            (
                child_id(rt, node_a).expect("A child"),
                child_type(rt, node_a).expect("A type"),
            )
        };
        let (b_child_2, b_type_2) = {
            let rt = app.runtime(win_b).expect("win B");
            (
                child_id(rt, node_b).expect("B child"),
                child_type(rt, node_b).expect("B type"),
            )
        };

        // B swapped on its own write.
        assert!(
            b_child_2 != b_child_1 && b_type_2 == "Text",
            "TWO-WINDOW (factory D9, symmetric): window B's signal changed, so B \
             must swap. child {b_child_1:?} -> {b_child_2:?}, type {b_type_1} -> \
             {b_type_2}."
        );
        // A unchanged by B's write (already swapped at step 1; must stay put).
        assert!(
            a_child_2 == a_child_1 && a_type_2 == "Text",
            "TWO-WINDOW (no cross-rebuild, symmetric): window B's signal changed, so \
             window A must NOT rebuild. A changed: child {a_child_1:?} -> \
             {a_child_2:?}, type {a_type_1} -> {a_type_2}."
        );
    });
}
