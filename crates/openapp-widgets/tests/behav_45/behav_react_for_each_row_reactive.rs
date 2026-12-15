//! ARM 3 — **for_each rows are reactive**: each `for_each` row that contains a
//! reactive node must have that node's trigger installed — for rows present at
//! mount AND for rows pushed AFTER mount.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; per-row recursive install)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A `for_each` over a `Signal<Vec<Key>>` where each row's view contains a
//! `dynamic(row_signal, ...)`. The rows are `insert_dyn`'d:
//!   - the INITIAL rows during the initial mount (D5/D8 scope active), and
//!   - a row pushed after mount during the `ForEach::rebuild` add-diff (D6 scope
//!     active — the same dispatch-rebuild wrap as arm 2).
//!
//! Sequence:
//!   1. Mount 2 rows (keys 0, 1). Each row's inner Dynamic is on key=0 ⇒ Container.
//!   2. `row_signals[0].set(1)` + tick ⇒ row 0's inner Dynamic swaps Container→Text.
//!   3. Push a 3rd row (key 2) by writing the items signal + tick ⇒ the new row's
//!      inner Dynamic is built during `ForEach::rebuild`.
//!   4. `row_signals[2].set(1)` + tick ⇒ the NEW row's inner Dynamic swaps.
//!
//! Assertions (2) and (4): the addressed row's inner Dynamic child id changes +
//! its leaf type swaps — read off the live arena. (4) is the load-bearing one:
//! the row added AFTER mount must still self-install (its `insert_dyn` ran inside
//! the D6 dispatch-rebuild scope).
//!
//! AP#18: reverting D4 (install at insert) re-REDs step 2; reverting D6 (the
//! dispatch-rebuild scope wrap) re-REDs step 4 (the post-mount row stays frozen).
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, for_each, Dynamic, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical template). ──────────────────

use openapp_widgets_testkit::on_main;

/// Whether `id` is a `Dynamic<i32>` node.
fn is_dynamic(rt: &Runtime, id: WidgetId) -> bool {
    rt.arena()
        .get(id)
        .map(|w| {
            (w as &dyn std::any::Any)
                .downcast_ref::<Dynamic<i32>>()
                .is_some()
        })
        .unwrap_or(false)
}

/// All `Dynamic<i32>` node ids in the subtree under `id`, in pre-order.
fn all_dynamics(rt: &Runtime, id: WidgetId, out: &mut Vec<WidgetId>) {
    let arena_ref = rt.arena();
    let Some(w) = arena_ref.get(id) else {
        return;
    };
    if is_dynamic(rt, id) {
        out.push(id);
    }
    let mut kids = Vec::new();
    w.children(&mut kids);
    for k in kids {
        all_dynamics(rt, k, out);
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
fn behav_react_for_each_row_reactive() {
    on_main(|| {
        // Per-row inner signals, addressable by row key (== the index). Pre-mint
        // a generous pool so a row pushed after mount has a stable signal handle.
        let row_signals: Vec<Signal<i32>> = (0..8).map(|_| Signal::new(0i32)).collect();
        // The reactive item list. Each Key is a usize index into `row_signals`.
        // `Signal<Vec<usize>>` is `Copy`, so `keys` (kept here) and the clone
        // moved into the `items` closure drive the SAME cell — pushing onto
        // `keys` from the test re-fires the for_each diff.
        let keys = Signal::new(vec![0usize, 1usize]);
        let keys_for_items = keys.clone();

        let row_signals_for_view = row_signals.clone();
        let body = || {
            WidgetApp::root(for_each(
                move || keys_for_items.get(),
                |k: &usize| *k,
                // Return the `Dynamic<i32>` DIRECTLY (W = Dynamic<i32>) so `for_each`
                // boxes it ONCE. Returning a `Box<dyn Widget>` here would store a
                // `Box<Box<dyn Widget>>` whose concrete type is `Box<dyn Widget>`,
                // not `Dynamic<i32>` — the row would not be a recognizable reactive
                // node (and `as_rebuildable` would never reach it).
                move |k: &usize| -> Dynamic<i32> {
                    let sig = row_signals_for_view[*k].clone();
                    dynamic(sig, (), |ik: &i32, _| -> Box<dyn Widget> {
                        match *ik {
                            0 => Box::new(container()),
                            _ => Box::new(text("row-swapped")),
                        }
                    })
                },
            ))
        };

        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Step 1: two rows ⇒ two inner Dynamics at mount.
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            let mut dyns = Vec::new();
            all_dynamics(rt, root_id, &mut dyns);
            assert_eq!(
                dyns.len(),
                2,
                "two for_each rows ⇒ two inner Dynamics at mount, got {}",
                dyns.len()
            );
        }

        // Helper: address row `k`'s inner Dynamic by walking to the row whose
        // inner Dynamic currently builds the arm we expect. Since each row's
        // inner Dynamic is the ONLY Dynamic under that row, we resolve by index
        // into the ordered `all_dynamics` list, which `for_each` keeps in key
        // order.
        fn nth_dynamic(harness: &HeadlessHarness<WidgetApp>, n: usize) -> WidgetId {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            let mut dyns = Vec::new();
            all_dynamics(rt, root_id, &mut dyns);
            *dyns
                .get(n)
                .unwrap_or_else(|| panic!("expected at least {} Dynamics", n + 1))
        }

        // Step 2: swap row 0's inner Dynamic.
        let row0_dyn = nth_dynamic(&harness, 0);
        let (row0_before, row0_type_before) = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            (
                child_id(rt, row0_dyn).expect("row0 inner child"),
                child_type(rt, row0_dyn).expect("row0 inner type"),
            )
        };
        row_signals[0].set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let row0_after = child_id(rt, row0_dyn).expect("row0 inner child present");
            let row0_type_after = child_type(rt, row0_dyn).expect("row0 post-swap type");
            assert_eq!(row0_type_before, "Container", "row0 initial arm");
            assert!(
                row0_after != row0_before,
                "FOR_EACH ROW (mount row): row 0's inner Dynamic must swap. id \
                 stayed {row0_before:?} -> {row0_after:?}. The per-row reactive node \
                 minted at the INITIAL mount must self-install at `insert_dyn` (D4)."
            );
            assert_eq!(
                row0_type_after, "Text",
                "row0 inner subtree must swap Container -> Text"
            );
        }

        // Step 3: push a 3rd row (key 2). Its inner Dynamic is built during
        // `ForEach::rebuild` (the D6 dispatch-rebuild path). `keys` drives the
        // same cell the `items` closure reads.
        {
            let mut v = keys.get();
            v.push(2usize);
            keys.set(v);
        }
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            let mut dyns = Vec::new();
            all_dynamics(rt, root_id, &mut dyns);
            assert_eq!(
                dyns.len(),
                3,
                "after pushing a 3rd row there must be 3 inner Dynamics, got {}",
                dyns.len()
            );
        }

        // Step 4: swap the NEW (post-mount) row's inner Dynamic. This is the
        // load-bearing assertion — it proves the row built during rebuild
        // self-installed (D6).
        let row2_dyn = nth_dynamic(&harness, 2);
        let (row2_before, row2_type_before) = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            (
                child_id(rt, row2_dyn).expect("row2 inner child"),
                child_type(rt, row2_dyn).expect("row2 inner type"),
            )
        };
        row_signals[2].set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let row2_after = child_id(rt, row2_dyn).expect("row2 inner child present");
            let row2_type_after = child_type(rt, row2_dyn).expect("row2 post-swap type");
            assert_eq!(row2_type_before, "Container", "row2 initial arm");
            assert!(
                row2_after != row2_before,
                "FOR_EACH ROW (post-mount row, D6): the row pushed AFTER mount must \
                 still be reactive. Its inner Dynamic id stayed {row2_before:?} -> \
                 {row2_after:?} after `row_signals[2].set(1)`. The row's `insert_dyn` \
                 ran inside `ForEach::rebuild` (the dispatch-rebuild path) — it \
                 self-installs ONLY if that path is wrapped in \
                 `with_reactive_queue_scope` (D6). FIX: add the 4th sibling scope \
                 around `node.rebuild` in `dispatch_rebuild`."
            );
            assert_eq!(
                row2_type_after, "Text",
                "row2 inner subtree must swap Container -> Text"
            );
        }
    });
}
