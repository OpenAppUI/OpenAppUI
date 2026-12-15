//! REGRESSION WITNESS — **a bare `scroll_area(..)` inside a rebuildable
//! (`dynamic`/`show`) subtree must not hard-panic when the subtree rebuilds.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS GATES (CRITICAL / P0 — "scroll_area is unusable inside dynamic")
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `ScrollController::new` used to mint its `offset` / `content_size` /
//! `viewport_size` signals with plain `Signal::new` (`scroll.rs`). Those cells
//! were owned by whatever reactive scope was active at construction — i.e. the
//! `dynamic`/`show` CHILD scope when a bare `scroll_area(child)` is built inside
//! the build closure. On a key flip the [`dynamic`](openapp_widget::dynamic)
//! node disposes that child scope (`reactive.rs` step 5), but the OLD
//! `ScrollArea` survives one more frame in the arena (deferred removal, G2) and
//! is still polled once during the swap: the damage pass
//! (`compute_damage_set` → `map_content_rect_to_window`) walks a paint-dirty
//! descendant's rect UP through this viewport and calls `ScrollArea::scroll_offset`,
//! which reads `self.controller.content_size().get()`. On the disposed scope that
//! read tripped the debug assertion in `Signal::get`:
//!
//! ```text
//! openapp-signals: Signal::get on a signal whose owning scope was already dropped
//!   at crates/openapp-signals/src/signal.rs:261
//!   from <openapp_widgets::scroll::ScrollArea<C> as Widget>::scroll_offset
//! ```
//!
//! So `ScrollArea` could not be used inside any rebuildable subtree without the
//! caller hoisting an external `ScrollController` to a longer-lived scope
//! (`examples/model-chat` hit this on a simple theme toggle and had to hoist both
//! its controllers onto app state).
//!
//! THE FIX (C-2, current): mint the default controller's three cells as
//! `SharedDisposableSignal` guards held in a private `_reclaim` tuple, and store
//! their `.signal()` `Copy` handles in the public fields
//! (`scroll.rs::ScrollController::new`). The cells are now owned by the WIDGET
//! (the guard tuple lives inside the slotted `ScrollArea` value), which provably
//! outlives the frame-N damage poll: the widget Box — and with it the guards —
//! drops only at the frame-N+1 Step-1 deferred-removal drain, STRICTLY AFTER the
//! poll. So the disposed-scope read cannot fire, AND (unlike the prior
//! `Signal::new_process_global` fix) the cells reclaim when the last controller
//! clone drops instead of leaking for the process lifetime — the leak that
//! `behav_scroll_controller_reclaim_soak` gates.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS
//!
//! 1. `bare_scroll_area_survives_dynamic_key_flip` — the exact repro: a BARE
//!    `scroll_area` (no `.with_controller`) over a descendant that reads the
//!    Dynamic's key in its `paint` body (so the SAME flip that swaps the subtree
//!    also paint-dirties the OLD descendant, driving the damage-map poll of the
//!    old viewport). Before the fix this HARD-PANICS inside `harness.tick_n(..)`;
//!    after it, the swap completes and the new arm's `scroll_area` is live and
//!    its `scroll_offset()` is readable. This is the band-aid-immune acceptance
//!    gate — see the AP#18 note below.
//!
//! 2. `hoisted_controller_preserves_offset_across_dynamic_swap` — the sanctioned
//!    offset-PRESERVATION pattern: an external `ScrollController` declared OUTSIDE
//!    the build closure and passed via `.with_controller(..)`. Scroll it, flip the
//!    key, and the offset SURVIVES the rebuild. (A bare controller cannot preserve
//!    offset across a key flip — `dynamic` DISCARDS transient subtree state by
//!    design, `reactive.rs`; the new arm mints a fresh zeroed controller. So
//!    "preserve offset across the rebuild" is a property of the HOISTED pattern,
//!    which this locks in; the fix's job for the bare case is to stop the panic,
//!    not to smuggle state across a documented reset.)
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay (armed by construction — a band-aid-immune PINCER)
//!
//! Revert `ScrollController::new`'s three `SharedDisposableSignal` guards back to
//! plain `Signal::new` → the default controller's cells are owned by (and
//! orphaned with) the disposed `dynamic` child scope → the swap-time
//! `scroll_offset` poll re-trips the `Signal::get` assertion → test (1)
//! re-panics (RED). Reverting instead to `Signal::new_process_global` keeps THIS
//! file green but re-REDs the leak soak in
//! `behav_scroll_controller_reclaim_soak` (the immortal-cell churn returns) — so
//! no single revert greens both files. DO NOT delete / `#[ignore]` / weaken this
//! file.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::{scroll_area, ScrollController};

// ── `on_main` single-worker serializer (canonical crate template; the runtime is
//    main-thread-pinned via `assert_main_thread`, so every body runs on ONE worker
//    thread to avoid the thread-affinity flake task_7cb0d392). The
//    `paint_build` wrap matches the ambient-build-cx tests. ───────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

/// A tall leaf that READS `key` in its `paint` body, registering the P3.6
/// widget-side subscription edge. A `key.set()` therefore paint-dirties THIS
/// leaf — and because it is nested in a `scroll_area`, `compute_damage_set` maps
/// its dirty rect UP through the enclosing viewport (calling that viewport's
/// `scroll_offset`). This is what drives the swap-time poll of the OLD, being-torn-
/// down viewport — the exact trigger in the model-chat theme-toggle repro, where
/// the same signal both swaps the subtree and dirties every reader inside it.
struct KeyReadingLeaf {
    key: Signal<i32>,
}

const LEAF_SIZE: Size = Size {
    width: 200.0,
    height: 4000.0,
};

impl Renderable for KeyReadingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribe this widget's paint to `key` (the P3.6 widget-side edge) so a
        // `key.set()` enqueues a PaintOnly dirty for this leaf's WidgetId.
        let _ = self.key.get();
    }
}

impl Widget for KeyReadingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "KeyReadingLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(LEAF_SIZE))
    }
}
fn live_scroll_offset(
    rt: &Runtime,
    root: WidgetId,
) -> Option<openapp_geo::space::Point<openapp_geo::space::Content>> {
    let sa = rt
        .find(openapp_platform::query::Query::type_name("ScrollArea").in_subtree(root))
        .first()
        .copied()?;
    rt.published_child_scroll_for_test(sa)
}

// ═════════════════════════════════════════════════════════════════════════════
//  (1) CORE FIX WITNESS — bare scroll_area survives a dynamic key flip.
// ═════════════════════════════════════════════════════════════════════════════

/// A bare `scroll_area` (default widget-owned controller) inside a `dynamic`
/// whose key flips must NOT panic during the swap, and the freshly-built arm's
/// `ScrollArea` must be live + queryable afterward.
#[test]
fn bare_scroll_area_survives_dynamic_key_flip() {
    let offset_after = on_main(|| {
        let key = Signal::new(0i32);
        let app = {
            let key = key.clone();
            WidgetApp::new(move || {
                let leaf_key = key.clone();
                WidgetApp::root(dynamic(
                    key.clone(),
                    (),
                    move |_k: &i32, _| -> Box<dyn Widget> {
                        // NO `.with_controller(..)` — the default controller is minted
                        // inside this transient `dynamic` child scope. The leaf reads
                        // `key` in paint, so the flip that swaps the subtree ALSO
                        // paint-dirties the OLD leaf (the model-chat theme-toggle shape).
                        Box::new(scroll_area(KeyReadingLeaf {
                            key: leaf_key.clone(),
                        }))
                    },
                ))
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Flip the key -> the Dynamic disposes the old child scope (which owned
        // the default ScrollController's signals) while the old ScrollArea is
        // still polled once during the swap. Pre-fix this HARD-PANICS here.
        key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root mounted");
        live_scroll_offset(rt, root)
    });

    // Reaching here at all means no panic fired inside the swap ticks. The new
    // arm's ScrollArea must be present and its offset readable — a fresh
    // widget-owned controller starts at (0,0) (dynamic RESETS transient state on a
    // key flip; the bare case does not carry offset across the rebuild — that is
    // by design, see the hoisted test below).
    let off = offset_after.expect(
        "post-swap: the new arm's ScrollArea must be live in the arena and its \
         scroll_offset() readable (the fix keeps the default controller's signals \
         valid across the transient-scope teardown)",
    );
    assert!(
        off.x.abs() < 0.01 && off.y.abs() < 0.01,
        "a freshly-built bare scroll_area starts at offset (0,0) after a dynamic \
         key flip (transient state is reset by design). Got {off:?}."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  (2) OFFSET-PRESERVATION WITNESS — the sanctioned hoisted-controller pattern.
// ═════════════════════════════════════════════════════════════════════════════

/// An EXTERNAL `ScrollController`, declared OUTSIDE the build closure and passed
/// via `.with_controller(..)`, PRESERVES its scroll offset across a `dynamic` key
/// flip (and — like the bare case post-fix — does not panic). This is the pattern
/// a caller uses when scroll position must survive a rebuild; the fix does not
/// change it, and this locks it in.
#[test]
fn hoisted_controller_preserves_offset_across_dynamic_swap() {
    let (offset_before, offset_after) = on_main(|| {
        // Declared HERE (the long-lived test-body / default scope), NOT inside the
        // build closure — so its signals outlive every dynamic child scope.
        let controller = ScrollController::new();
        let key = Signal::new(0i32);
        let app = {
            let controller = controller.clone();
            let key = key.clone();
            WidgetApp::new(move || {
                let controller = controller.clone();
                let leaf_key = key.clone();
                WidgetApp::root(dynamic(
                    key.clone(),
                    (),
                    move |_k: &i32, _| -> Box<dyn Widget> {
                        Box::new(
                            scroll_area(KeyReadingLeaf {
                                key: leaf_key.clone(),
                            })
                            .with_controller(controller.clone()),
                        )
                    },
                ))
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Scroll to a non-zero, in-bounds offset (content 4000 tall, viewport 600
        // ⇒ max ~3400). Read it back through the live trait method after a settle
        // tick so the assertion baselines the actual clamped value.
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 120.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let before = controller.offset_signal().get();

        // Flip the key -> the subtree rebuilds; the new arm re-adopts the SAME
        // external controller, so the offset must carry across.
        key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let after = controller.offset_signal().get();
        (before, after)
    });

    assert!(
        (offset_before.y - 120.0).abs() < 0.01,
        "sanity: the external controller must hold the scrolled offset (120) before \
         the flip. Got {offset_before:?}."
    );
    assert!(
        (offset_after.y - offset_before.y).abs() < 0.01,
        "a hoisted external ScrollController must PRESERVE its offset across a \
         dynamic key flip. before={offset_before:?} after={offset_after:?}."
    );
}
