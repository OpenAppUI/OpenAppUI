//! ARM 1 — **ACCEPTANCE GATE** for the reactive-swap-prod-fix (Option A).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS GATES (CRITICAL / P0 — "reactive subtree-swap is dead in prod")
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Every reactive-swap primitive (`dynamic`/`for_each`/`loadable`/
//! `suspend`/`show`/`crossfade`/the SWR reloading path) renders its INITIAL arm
//! correctly and then NEVER updates in a real app. The node-owned `trigger`
//! effect — the ONLY writer of `Runtime.reactive_rebuild_queue` — was installed
//! exclusively by `Dynamic/CrossFade/ForEach::finalize(queue)`, and `finalize()`
//! has ZERO production callers (every `.finalize(` site is under `tests/`). The
//! per-frame drain runs but always sees an empty queue, so the subtree is frozen
//! on its initial arm. The fix (Option A) installs the trigger automatically at
//! `insert_dyn` via the first-class `as_rebuildable()` reader + an ambient
//! per-window queue scope — hook-free.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS WITNESS ASSERTS (band-aid-immune)
//!
//! Mount a `dynamic` through the REAL production mount path
//! (`WidgetApp::new_once(Box::new(dynamic(...)))` → `insert_dyn` → `set_root`),
//! drive REAL `HeadlessHarness::tick()` frames after `signal.set(1)`, and assert:
//!
//!   1. the Dynamic node's SINGLE CHILD `WidgetId` CHANGED (a rebuild mints a
//!      FRESH child id; a frozen node keeps the same id), AND
//!   2. the leaf TYPE swapped (`Container` → `Text`) — observed through the live
//!      arena's `children()` + `type_name()`, NOT a return value or a trace proxy.
//!
//! These are REAL arena-membership observables read off the live runtime — a
//! band-aid that merely returns "rebuilt" without swapping the arena child fails
//! both. NO manual `node.finalize(...)`, NO
//! `reactive_rebuild_queue_clone_for_test()` — only the real public mount + pump.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay (armed by construction)
//!
//! Reverting the D4 `insert_dyn` install step (or the D5/D8 scope wraps) leaves
//! the trigger uninstalled on the production path → the queue stays empty → the
//! child id never changes / the leaf never swaps → this witness re-REDs.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. This is the falsifiable
//! acceptance gate on the production reactive swap.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical crate template; the runtime
//    is main-thread-pinned via `assert_main_thread`, so every body runs on ONE
//    worker thread to avoid the thread-affinity flake task_7cb0d392). ──────────

use openapp_widgets_testkit::on_main;

/// The single child WidgetId currently held by the `Dynamic` node.
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("Dynamic node resident");
    let mut kids = Vec::new();
    w.children(&mut kids);
    kids.first().copied()
}

/// The `type_name()` of the Dynamic node's single child (the swapped leaf type).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let child = dynamic_child_id(rt, node_id)?;
    Some(rt.arena().get(child).expect("child resident").type_name())
}

/// Build the canonical reactive root: a `dynamic` keyed on a `Signal<i32>`
/// that builds a STRUCTURALLY DIFFERENT child per key (key 0 = a Container,
/// any other key = a Text). Distinct `type_name()`s let the swap be observed
/// through the live arena, not a return value.
fn build_reactive_root() -> (Box<dyn Widget>, Signal<i32>) {
    let key = Signal::new(0i32);
    let root = dynamic(key.clone(), (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    });
    (Box::new(root) as Box<dyn Widget>, key)
}

#[test]
fn behav_react_swap_real_mount() {
    let (child_before, child_after, type_before, type_after, key_now, swapped) = on_main(|| {
        let (root, key) = build_reactive_root();
        let app = WidgetApp::new_once(move || WidgetApp::root(root));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Warm up: mint the initial arm + let registration-time effects settle.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let node_id = {
            (rt).find(openapp_platform::query::Query::of::<Dynamic<i32>>().in_subtree(root_id))
                .first()
                .copied()
        }
        .expect("Dynamic<i32> node mounted");
        let child_before = dynamic_child_id(rt, node_id).expect("initial child minted");
        let type_before = dynamic_child_type(rt, node_id).expect("initial child type");

        // Flip the key and pump REAL frames (the swap lands one frame after the
        // write; pump generously so the deferred teardown also settles).
        key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let child_after = dynamic_child_id(rt, node_id).expect("child still present");
        let type_after = dynamic_child_type(rt, node_id).expect("post-swap child type");
        let key_now = key.get();
        let swapped = child_after != child_before;
        (
            child_before,
            child_after,
            type_before,
            type_after,
            key_now,
            swapped,
        )
    });

    assert_eq!(key_now, 1, "Signal::set(1) must have taken effect");

    // (1) The single child id must have CHANGED — a rebuild mints a fresh id; a
    //     frozen (un-finalized) node keeps the same id forever.
    assert!(
        swapped,
        "ACCEPTANCE GATE (reactive swap dead in prod): the Dynamic child id must \
         change on a real production mount + signal.set + tick, but it stayed \
         {child_before:?} -> {child_after:?}. The node-owned `trigger` effect (the \
         only writer of `Runtime.reactive_rebuild_queue`) was never installed on \
         the production mount path. FIX: install it at `insert_dyn` via the \
         first-class `as_rebuildable()` reader + the ambient per-window queue scope \
         (D4/D5/D8)."
    );

    // (2) The leaf TYPE must have swapped Container -> Text (read off the live
    //     arena, band-aid-immune).
    assert_eq!(
        type_before, "Container",
        "initial arm (key=0) must build a Container"
    );
    assert_eq!(
        type_after, "Text",
        "post-swap arm (key=1) must build a Text — the live arena child type must \
         actually swap, not merely re-mint the same arm. type {type_before} -> \
         {type_after}."
    );
}
