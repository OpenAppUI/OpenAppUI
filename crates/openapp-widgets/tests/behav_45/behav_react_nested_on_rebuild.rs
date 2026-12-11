//! ARM 2 — **nested-on-rebuild**: a reactive node BUILT DURING A SWAP must
//! itself become reactive (its trigger must be installed), so the INNER subtree
//! it owns swaps when ITS signal changes.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; D6 rebuild-scope-wrap)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The fix installs the reactive trigger at `insert_dyn` IF a reactive-rebuild
//! queue is on the ambient scope stack. The INITIAL mount has the scope (D5/D8),
//! so arm 1's top-level Dynamic self-installs. But a Dynamic built DURING a SWAP
//! is inserted from inside `Rebuildable::rebuild` (the drain's `dispatch_rebuild`
//! path) — and that `insert_dyn` only sees the scope if the rebuild dispatch is
//! ALSO wrapped (D6). A one-shot post-`set_root` mount walk would install the
//! top-level Dynamic's trigger but would NEVER reach a Dynamic that did not yet
//! exist at mount time — so it would leave THIS witness RED.
//!
//! Structure (the realistic production nesting — the inner Dynamic is a CHILD of
//! a container, NOT the boxed root of the build, so it is stored as a CONCRETE
//! `Dynamic` whose `as_rebuildable()` the install reader can reach; a Dynamic
//! pre-boxed as `Box<dyn Widget>` becomes the arena's concrete type and
//! `as_rebuildable` is deliberately NOT forwarded through `Box<dyn Widget>`):
//!   - OUTER `dynamic(outer_key, ...)`:
//!       * outer_key == 0  ⇒  a plain leaf (Container, no reactive child).
//!       * outer_key != 0  ⇒  a `container().child(dynamic(inner_key, ...))`
//!                            — the INNER Dynamic, inner_key 0 = Container,
//!                            inner_key != 0 = Text.
//!
//! Sequence:
//!   1. Mount (outer=0 ⇒ plain leaf; the inner Dynamic does NOT exist yet).
//!   2. `outer_key.set(1)` + tick  ⇒  the OUTER swaps in the container holding the
//!      INNER Dynamic (which is `insert_dyn`'d from inside `rebuild` — the D6 path).
//!   3. `inner_key.set(1)` + tick  ⇒  the INNER subtree must swap Container→Text.
//!
//! Assertion (3): the inner Dynamic's child id CHANGES and its leaf type swaps —
//! read off the live arena. If D6 is missing, the inner Dynamic's trigger was
//! never installed (the swap-time `insert_dyn` saw no ambient queue), so the
//! inner subtree is frozen and this RE-REDs.
//!
//! AP#18: reverting the D6 dispatch-rebuild scope wrap (the 4th sibling scope
//! around `node.rebuild` in `dispatch_rebuild`) leaves step-3 frozen → re-RED.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp};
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
fn behav_react_nested_on_rebuild() {
    let (
        outer_count_after_swap,
        inner_child_before,
        inner_child_after,
        inner_type_before,
        inner_type_after,
        inner_swapped,
    ) = on_main(|| {
        let outer_key = Signal::new(0i32);
        let inner_key = Signal::new(0i32);

        let inner_signal = inner_key.clone();
        let root = || {
            WidgetApp::root(dynamic(
                outer_key.clone(),
                (),
                move |k: &i32, _| -> Box<dyn Widget> {
                    match *k {
                        0 => Box::new(container()),
                        // The B arm wraps the inner Dynamic in a container so the inner
                        // Dynamic is a CONCRETE child (single-boxed by the container's
                        // `insert_dyn`), NOT a pre-boxed `Box<dyn Widget>` (which would
                        // hide its `as_rebuildable`).
                        _ => Box::new(container().body(dynamic(
                            inner_signal.clone(),
                            (),
                            |ik: &i32, _| -> Box<dyn Widget> {
                                match *ik {
                                    0 => Box::new(container()),
                                    _ => Box::new(text("inner-swapped")),
                                }
                            },
                        ))),
                    }
                },
            ))
        };

        let app = WidgetApp::new_once(root);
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

        // Step 1: at mount the tree has ONLY the outer Dynamic (inner not built).
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            let mut dyns = Vec::new();
            all_dynamics(rt, root_id, &mut dyns);
            assert_eq!(
                dyns.len(),
                1,
                "at mount (outer=0) only the OUTER Dynamic exists (inner not yet built)"
            );
        }

        // Step 2: swap the OUTER arm in — this `insert_dyn`s the inner Dynamic
        // FROM INSIDE `rebuild` (the D6 dispatch path).
        outer_key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Identify the INNER Dynamic (the one that is NOT the root's direct child
        // — i.e. the deeper of the two Dynamics now present).
        let (root_id, inner_id, outer_count) = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            let mut dyns = Vec::new();
            all_dynamics(rt, root_id, &mut dyns);
            // After the outer swap there must be TWO Dynamics: outer (==root) +
            // inner (nested under the swapped-in container).
            let inner =
                dyns.iter().copied().find(|&d| d != root_id).expect(
                    "after the outer swap an INNER Dynamic must exist nested in the new arm",
                );
            (root_id, inner, dyns.len())
        };

        // Capture the inner Dynamic's pre-swap child id + type.
        let (inner_child_before, inner_type_before) = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let cid = child_id(rt, inner_id).expect("inner Dynamic minted its initial child");
            let ct = child_type(rt, inner_id).expect("inner child type");
            (cid, ct)
        };

        // Step 3: flip the INNER signal — the inner subtree must swap. This only
        // works if the inner Dynamic's trigger was installed at its swap-time
        // `insert_dyn` (D6).
        let _ = root_id;
        inner_key.set(1);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let inner_child_after = child_id(rt, inner_id).expect("inner child still present");
        let inner_type_after = child_type(rt, inner_id).expect("inner post-swap child type");
        let inner_swapped = inner_child_after != inner_child_before;
        (
            outer_count,
            inner_child_before,
            inner_child_after,
            inner_type_before,
            inner_type_after,
            inner_swapped,
        )
    });

    assert_eq!(
        outer_count_after_swap, 2,
        "after the outer swap both the outer + the swap-built inner Dynamic exist"
    );
    assert_eq!(
        inner_type_before, "Container",
        "inner Dynamic's initial arm (inner_key=0) is a Container"
    );
    assert!(
        inner_swapped,
        "NESTED-ON-REBUILD (D6): the INNER Dynamic — built DURING the outer swap \
         via `insert_dyn` from inside `rebuild` — must itself be reactive. Its \
         child id stayed {inner_child_before:?} -> {inner_child_after:?} after \
         `inner_key.set(1)`, so its trigger was never installed: the swap-time \
         `insert_dyn` saw no ambient reactive-rebuild queue. FIX: wrap the \
         dispatch-rebuild body in `with_reactive_queue_scope` (D6) so swap-built \
         reactive nodes self-install. A one-shot post-`set_root` mount walk leaves \
         this RED."
    );
    assert_eq!(
        inner_type_after, "Text",
        "the inner subtree must actually swap Container -> Text (live arena), got \
         {inner_type_before} -> {inner_type_after}."
    );
}
