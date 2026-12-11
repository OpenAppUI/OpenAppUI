//! LEAK GATE — **a churned `ScrollController` must reclaim its three backing
//! signal cells; a bare `scroll_area` inside a rebuildable subtree must not
//! grow `signal_count()` without bound.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE LEAK THIS GATES (C-2 — ScrollController last-clone reclaim retrofit)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `ScrollController::new` used to mint its `offset` / `content_size` /
//! `viewport_size` cells with [`openapp_signals::Signal::new_process_global`]
//! (`scroll.rs`) — anchored to the never-disposed thread-local default scope so
//! a bare `scroll_area(child)` inside a `dynamic`/`show` subtree survived the
//! swap-time damage poll (see `behav_scroll_area_survives_rebuildable_subtree`).
//! But process-global cells are IMMORTAL: every rebuild that mints a fresh
//! default controller (and every builder-replaced default — `.with_controller`,
//! `ListView`, `VirtualList`) leaked THREE cells that never reclaimed. A subtree
//! that key-flips N times leaked `3·N` cells for the process lifetime.
//!
//! THE FIX (C-2): `ScrollController::new` mints three
//! [`openapp_signals::SharedDisposableSignal`] guards, stores their `.signal()`
//! `Copy` handles in the (unchanged) public fields, and holds the guards in a
//! private `_reclaim` tuple. The cells now live exactly as long as the LAST
//! surviving clone of the controller (Rc-shared guards): a widget-owned
//! controller's cells reclaim when the old `ScrollArea` widget Box drops at the
//! frame-N+1 Step-1 deferred-removal drain (strictly AFTER the frame-N damage
//! poll — so the survival witness stays green), and a builder-replaced default's
//! cells reclaim immediately (pre-mount).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS
//!
//!  (a) `bare_area_churn_reclaims_controller_cells` — a BARE `scroll_area` inside
//!      a `dynamic` whose key flips 100 times settles to EXACTLY the warmed
//!      `signal_count()` snapshot. Pre-fix: `snapshot + 300` (3 immortal cells
//!      per flip). [CELL-COUNT INDEX — the leak gate.]
//!
//!  (b) `hoisted_controller_churn_flat_and_offset_preserved` — a hoisted external
//!      `.with_controller(..)` across 100 flips leaves `signal_count()` flat (each
//!      rebuild's DISCARDED default controller reclaims its 3 cells, a leak that
//!      also existed pre-fix) AND the external controller's offset is preserved
//!      across every flip. [CELL-COUNT + BEHAVIOR INDEX — guards the count-only
//!      false-green: a flat count with a corrupted offset must still fail.]
//!
//!  (c) `escaped_clone_keeps_cells_alive_then_reclaims` — a `ScrollController`
//!      clone captured OUT of the widget (the `area.controller().clone()` shape)
//!      keeps the three cells alive past the widget's teardown: the offset reads
//!      back correctly through the stash with NO panic while the widget is gone,
//!      and dropping the stash reclaims the cells back to baseline. [BEHAVIOR +
//!      CELL-COUNT INDEX — pins last-clone-reclaims, not drop-on-widget-teardown.]
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay PINCER (this file + the survival witness)
//!
//!  * Revert `ScrollController::new`'s guarded mint back to
//!    `Signal::new_process_global` → the per-flip cells go immortal again →
//!    arm (a) settles at `snapshot + 300` (RED) while the survival witness stays
//!    GREEN.
//!  * Revert instead to plain `Signal::new` → the survival witness's arm 1
//!    re-panics on the disposed-scope damage poll (RED) while THIS file's arm (a)
//!    would still be green.
//!  The two files are a band-aid-immune pincer: no single revert greens both.
//!  DO NOT delete / `#[ignore]` / weaken this file.
//!
//!  SINGLE `HeadlessHarness` per process: every body runs on ONE serializer
//!  worker thread (the runtime is main-thread-pinned, and two live harnesses
//!  cross-talk through the process-global signal runtime), and each body creates
//!  + drops its own harness before returning.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{dynamic, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{scroll_area, ScrollController};

// ── `on_main` single-worker serializer (canonical crate template; mirrors
//    `behav_scroll_area_survives_rebuildable_subtree`). ────────────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

/// A tall leaf that READS `key` in `paint` (the P3.6 widget-side edge), so a
/// `key.set()` paint-dirties it and `compute_damage_set` maps its rect UP
/// through the enclosing viewport — driving the swap-time poll of the OLD,
/// being-torn-down `ScrollArea` (identical to the survival witness).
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

/// Ticks per flip. >= 2 frames so the frame-N+1 Step-1 deferred-removal drain
/// fires (the old `ScrollArea` widget Box drops there, reclaiming its
/// controller's cells).
const TICKS_PER_FLIP: u64 = 4;
/// Extra settle ticks to drain the final flip's deferred removal.
const SETTLE_TICKS: u64 = 6;
/// Number of measured flips. Pre-fix leaks `3 · FLIPS` immortal cells.
const FLIPS: usize = 100;

// ═════════════════════════════════════════════════════════════════════════════
//  (a) CELL-COUNT LEAK GATE — bare scroll_area churn reclaims controller cells.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn bare_area_churn_reclaims_controller_cells() {
    on_main(|| {
        let key = Signal::new(0i32);
        let app = {
            let key = key.clone();
            WidgetApp::new(move || {
                let leaf_key = key.clone();
                WidgetApp::root(dynamic(
                    key.clone(),
                    (),
                    move |_k: &i32, _| -> Box<dyn Widget> {
                        // BARE — no `.with_controller`; the default controller is minted
                        // fresh inside this transient `dynamic` child scope every flip.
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

        // Warm up two flips + settle so first-touch runtime singletons stabilise.
        for _ in 0..2 {
            key.set(key.get() + 1);
            {
                let __w606_frame_count: u64 = TICKS_PER_FLIP;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let snapshot = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // 100 more DISTINCT-key flips (the `Dynamic` `last_key` guard rebuilds
        // only on a changed key), each with enough ticks for the N+1 drain.
        for _ in 0..FLIPS {
            key.set(key.get() + 1);
            {
                let __w606_frame_count: u64 = TICKS_PER_FLIP;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let after = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        assert_eq!(
            after,
            snapshot,
            "bare scroll_area churn must reclaim every rebuilt ScrollController's \
             three cells: signal_count must return EXACTLY to the warmed snapshot \
             after {FLIPS} flips. Pre-fix (new_process_global) this is \
             snapshot+{} immortal cells.",
            3 * FLIPS
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  (b) CELL-COUNT + BEHAVIOR — hoisted controller churn is flat AND preserves
//      offset (guards the count-only false-green).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn hoisted_controller_churn_flat_and_offset_preserved() {
    on_main(|| {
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
                        // Each rebuild mints a fresh DEFAULT controller inside
                        // `scroll_area(..)`, then `.with_controller` REPLACES it with
                        // the external one — so the discarded default's three cells
                        // must reclaim (a builder-replaced-default leak that also
                        // existed pre-fix).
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

        // Scroll to a non-zero, in-bounds offset (content 4000, viewport ~600).
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 120.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        for _ in 0..2 {
            key.set(key.get() + 1);
            {
                let __w606_frame_count: u64 = TICKS_PER_FLIP;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let snapshot = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        let offset_snapshot = controller.offset_signal().get();

        for _ in 0..FLIPS {
            key.set(key.get() + 1);
            {
                let __w606_frame_count: u64 = TICKS_PER_FLIP;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let after = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        let offset_after = controller.offset_signal().get();

        assert_eq!(
            after,
            snapshot,
            "hoisted-controller churn must stay flat: every rebuild's discarded \
             default controller must reclaim its three cells. Pre-fix: \
             snapshot+{} immortal cells.",
            3 * FLIPS
        );
        // BEHAVIOR index — a flat count with a lost/zeroed offset must still fail.
        assert!(
            (offset_snapshot.y - 120.0).abs() < 0.01,
            "sanity: the hoisted controller must hold the scrolled offset (120) at \
             the snapshot. Got {offset_snapshot:?}."
        );
        assert!(
            (offset_after.y - offset_snapshot.y).abs() < 0.01,
            "a hoisted external ScrollController must PRESERVE its offset across \
             {FLIPS} flips. snapshot={offset_snapshot:?} after={offset_after:?}."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  (c) BEHAVIOR + CELL-COUNT — an escaped controller clone keeps the cells alive
//      past widget teardown, reads back correctly, and reclaims on stash drop.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn escaped_clone_keeps_cells_alive_then_reclaims() {
    on_main(|| {
        let key = Signal::new(0i32);
        let mounted = Signal::new(false);
        // The escaped clone: the build closure captures a `ScrollController` clone
        // OUT of the mounted widget into this stash, which outlives the widget.
        let stash: Rc<RefCell<Option<ScrollController>>> = Rc::new(RefCell::new(None));

        let app = {
            let stash = stash.clone();
            let mounted = mounted.clone();
            let key = key.clone();
            WidgetApp::new(move || {
                let stash = stash.clone();
                let leaf_key = key.clone();
                WidgetApp::root(dynamic(
                    mounted.clone(),
                    (),
                    move |m: &bool, _| -> Box<dyn Widget> {
                        if *m {
                            let area = scroll_area(KeyReadingLeaf {
                                key: leaf_key.clone(),
                            });
                            *stash.borrow_mut() = Some(area.controller().clone());
                            Box::new(area)
                        } else {
                            Box::new(KeyReadingLeaf {
                                key: leaf_key.clone(),
                            })
                        }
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

        // WARM UP: one mount/unmount so any first-touch singletons settle, then
        // clear the warm-up stash so its cells reclaim before we baseline.
        mounted.set(true);
        {
            let __w606_frame_count: u64 = TICKS_PER_FLIP;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        mounted.set(false);
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        *stash.borrow_mut() = None;
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // BASELINE: unmounted, empty stash, singletons warm.
        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // Mount, capture a fresh escaped clone, scroll it to a known offset.
        mounted.set(true);
        {
            let __w606_frame_count: u64 = TICKS_PER_FLIP;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        stash
            .borrow()
            .as_ref()
            .expect("mounted arm captured a controller clone")
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 50.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Unmount the widget. Its widget-owned controller drops at the N+1 drain,
        // but the escaped clone in `stash` keeps the three cells ALIVE.
        mounted.set(false);
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // BEHAVIOR: the offset reads back correctly through the stash with the
        // widget GONE — no disposed-cell panic.
        let off_after_unmount = stash
            .borrow()
            .as_ref()
            .expect("stash still holds the escaped clone")
            .offset_signal()
            .get();
        assert!(
            (off_after_unmount.y - 50.0).abs() < 0.01,
            "the escaped clone must read the scrolled offset (50) back correctly \
             after the widget is unmounted. Got {off_after_unmount:?}."
        );

        // CELL-COUNT: the escaped clone kept exactly the controller's cells
        // alive past teardown — offset / content_size / viewport_size, the
        // two generations, (w5-14a) `user_scroll` and (w5-81)
        // `scroll_activity`, (w5-115) the committed horizontal-bar
        // `band`, (D-08) the committed vertical-bar `trailing_band` and the
        // scroll-command generation `commanded` a vertical link follows:
        // EIGHT (the scope-owned autohide signal reclaimed).
        let mounted_alive = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        assert_eq!(
            mounted_alive,
            baseline + 8,
            "an escaped ScrollController clone must keep its EIGHT cells alive \
             after the widget unmounts (baseline+8: offset, content_size, \
             viewport_size, user_scroll, scroll_activity, commanded, band, trailing_band). Got {mounted_alive} vs baseline {baseline}."
        );

        // Drop the stash → last clone of the controller drops → cells reclaim.
        *stash.borrow_mut() = None;

        let reclaimed = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        assert_eq!(
            reclaimed, baseline,
            "dropping the last (escaped) clone of the controller must reclaim its \
             eight cells back to baseline. Pre-fix (new_process_global) the cells \
             are immortal and this stays above baseline."
        );
    });
}
