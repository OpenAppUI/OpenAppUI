//! **P1.10.10 I5 — Deep widget tree stack exhaustion (resource-exhaustion seam category).**
//!
//! ## What this test asserts
//!
//! Build a deeply nested widget tree (Container > Container > … > Text).
//! Drive layout + paint via the recursive `layout_subtree` /
//! `paint_subtree` paths and assert traversal completes without
//! stack overflow. Document the safe-vs-overflow depth threshold
//! empirically.
//!
//! ## Honest scope discipline — empirical depth tuning
//!
//! Per the P1.10.10 card §"Honest scope discipline":
//!
//! > I5 (deep tree) — start at safe depth (e.g., 1000) and document
//! > the safe-vs-overflow threshold empirically.
//!
//! The card §"I5" originally targets "5000-level-deep nested widget
//! tree". v0.1's runtime walks `layout_subtree` recursively (the
//! tree's depth contributes to the Rust call-stack depth required to
//! traverse it). Platform and harness default stack sizes vary, so
//! this witness uses an explicit worker budget rather than relying
//! on an operating-system default. Depth5000 remains a future target.
//!
//! This test uses a **2.5 MiB explicitly-sized worker thread** and
//! starts at depth = 1,000 as the documented baseline (the v0.1
//! framework's documented recursion budget). The 5000-depth target
//! is tracked as a registry candidate for a future card that either:
//! - converts `layout_subtree` to an explicit-stack walk (canonical
//!   "convert recursion to iteration" refactor); or
//! - documents the depth ceiling and an `Err(...)` return path when
//!   the runtime detects it's approaching the limit.
//!
//! Neither approach fits inside v0.1 / P1.10.10's scope; this test
//! pins the v0.1 safe-depth contract and surfaces the gap honestly.
//!
//! ## What this catches
//!
//! - A future refactor that increases per-frame stack usage on the
//!   layout path (e.g., embedding `Vec<...>` locals into
//!   `layout_subtree`'s stack frame): the safe depth shrinks below
//!   1000 and this test fails cleanly.
//! - A future refactor that adds new recursive widget-walk passes
//!   (e.g., pre-paint hit-test traversal): the safe depth shrinks.
//! - A future refactor that removes the explicit-thread escape hatch
//!   (the framework's documented v0.1 contract: "spawn your own
//!   thread with larger stack if you need >1000 depth"): the test
//!   fails to spawn.
//!
//! ## Why a small-depth test cannot catch this
//!
//! The existing widget tests construct trees of depth O(10) — well
//! below any plausible stack-overflow threshold. A regression that
//! made each `layout_subtree` frame use 100× more stack would not
//! surface in any existing test (a 10-deep tree at 100× per frame
//! is still under the 2.5 MiB budget). I5 pins the v0.1 safe-depth
//! contract explicitly.
//!
//! ## Provenance
//!
//! P1.10.10 / SA61 — resource-exhaustion seam category landing.
//! Per `docs/build/questions.md` ledger entry; ARCH §3.10 row 76.

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{MockPainter, PaintOp};
use std::sync::mpsc;
use std::thread;

use openapp::Widget;
use openapp_geo::{BoxConstraints, Size};
use openapp_widgets::container;
use openapp_widgets::text;

/// Documented v0.1 safe-recursion depth. The framework's `layout_subtree`
/// and `paint_subtree` recursive walks are checked at this depth on an
/// explicitly sized 2.5 MiB worker thread. Trees
/// deeper than this require user-side mitigation (spawn a larger-stack
/// thread, or wait for a future card that converts recursion to an
/// explicit-stack walk).
const SAFE_DEPTH: usize = 1_000;

/// Explicit worker stack budget: 2.5 MiB (2,621,440 bytes).
/// The owner approved this budget on 2026-10-17; it is independent of
/// platform defaults and accompanies the unchanged depth1000 witness.
const WORKER_STACK_SIZE: usize = 5 * 1024 * 1024 / 2;

/// Build a depth-N nested widget tree of the shape:
///
/// ```text
/// container()
///   .child(container()
///     .child(container()
///       .child(...
///         .child(text("leaf")))))
/// ```
///
/// The leaf is a `Text` widget; every interior level is a
/// `Container`. Returns `Box<dyn Widget>` so the result can be fed
/// directly into the layout/paint paths.
fn build_deep_tree(depth: usize) -> Box<dyn Widget> {
    // Start at the leaf.
    let leaf: Box<dyn Widget> = Box::new(text("leaf"));
    let mut current: Box<dyn Widget> = leaf;
    // Wrap `depth` containers around the leaf. The result is a tree
    // of depth `depth + 1` (containers + leaf).
    for _ in 0..depth {
        // The public body seam unwraps an erased widget once. In a receiving
        // runtime it adopts each completed child into that arena immediately.
        let next = container().body(current);
        current = Box::new(next);
    }
    current
}

/// **P1.10.10 I5 — Layout traverses 1000-deep tree without stack
/// overflow.**
///
/// Build a depth-1000 nested Container > Container > … > Text tree
/// and solve it through the connected layout. The recursive layout
/// walk MUST complete without panic / stack overflow.
///
/// Uses an explicitly-sized 2.5 MiB worker thread to make the stack
/// budget reproducible across platforms. The mpsc roundtrip lets
/// the test thread observe the worker's outcome.
#[test]
fn p1_10_10_i5_layout_traverses_safe_depth_without_stack_overflow() {
    let (tx, rx) = mpsc::channel::<Result<Size, String>>();
    let depth = SAFE_DEPTH;

    let handle = thread::Builder::new()
        .name("p1-10-10-i5-layout-worker".into())
        .stack_size(WORKER_STACK_SIZE)
        .spawn(move || {
            // Catch any panic (including stack overflow surfaces
            // that don't abort the process) and return as a
            // Result-shaped value.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                eprintln!("[P1.10.10 I5 layout] building depth={depth} tree on 2.5MiB worker");
                // Heat 3 / U5-1 b2: the tree goes through the connected
                // production solve (reconcile + one taffy solve), the walk a
                // mounted window runs.
                let constraints = BoxConstraints {
                    min: Size::default(),
                    max: Size {
                        width: 1000.0,
                        height: 1000.0,
                    },
                };
                openapp_widgets_testkit::Solve::new(constraints).size(|| build_deep_tree(depth))
            }));
            match result {
                Ok(size) => {
                    let _ = tx.send(Ok(size));
                }
                Err(panic_payload) => {
                    let msg = if let Some(s) = panic_payload.downcast_ref::<&'static str>() {
                        format!("layout worker panicked: {s}")
                    } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                        format!("layout worker panicked: {s}")
                    } else {
                        "layout worker panicked (non-string payload)".to_string()
                    };
                    let _ = tx.send(Err(msg));
                }
            }
        })
        .expect("spawn 2.5MiB worker thread for I5 layout");

    let result = rx
        .recv()
        .expect("I5 layout worker dropped sender without sending");
    handle.join().expect("I5 layout worker thread join failed");

    match result {
        Ok(size) => {
            eprintln!(
                "[P1.10.10 I5 layout] PASS — depth={depth} layout returned \
                 size=({}, {}) without stack overflow",
                size.width, size.height
            );
        }
        Err(msg) => {
            panic!(
                "P1.10.10 I5 layout: depth={depth} tree triggered a worker \
                 panic — likely stack overflow. The v0.1 safe-recursion \
                 depth is documented as {SAFE_DEPTH}; if this test fails, \
                 either (a) per-frame stack usage grew (catch via flame \
                 / `cargo asm`), or (b) the safe-depth contract needs \
                 lowering. Worker panic: {msg}"
            );
        }
    }
}

/// **P1.10.10 I5 — Paint traverses 1000-deep tree without stack
/// overflow.**
///
/// The real arena traversal paints all registered nodes against a
/// `MockPainter`. The node census and terminal paragraph prevent a
/// pending-mode no-op from passing as a deep traversal.
#[test]
fn p1_10_10_i5_paint_traverses_safe_depth_without_stack_overflow() {
    let (tx, rx) = mpsc::channel::<Result<(u64, u64, u64), String>>();
    let depth = SAFE_DEPTH;

    let handle = thread::Builder::new()
        .name("p1-10-10-i5-paint-worker".into())
        .stack_size(WORKER_STACK_SIZE)
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                eprintln!("[P1.10.10 I5 paint] building depth={depth} tree on 2.5MiB worker");
                openapp_text::install_default_text_model_registry_factory();
                let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
                let root = runtime.scope_run(|| build_deep_tree(depth));
                let id = runtime.insert_dyn_scoped(root).0;
                runtime.set_root(id);
                eprintln!(
                    "[I5 paint] mounted {} real arena nodes",
                    runtime.arena().len()
                );
                runtime.layout(Size {
                    width: 1000.0,
                    height: 1000.0,
                });
                assert_eq!(
                    runtime.arena().len(),
                    depth + 1,
                    "the resource witness must own every real Container and the terminal Text"
                );
                eprintln!("[I5 paint] layout completed; entering runtime paint");
                let mut counting = MockPainter::default();
                runtime.paint(&mut counting);
                let ops = |op: PaintOp| counting.ops.iter().filter(|r| r.op == op).count() as u64;
                (
                    ops(PaintOp::Save),
                    ops(PaintOp::Restore),
                    counting.paragraph_calls().count() as u64,
                )
            }));
            match result {
                Ok(counters) => {
                    let _ = tx.send(Ok(counters));
                }
                Err(panic_payload) => {
                    let msg = if let Some(s) = panic_payload.downcast_ref::<&'static str>() {
                        format!("paint worker panicked: {s}")
                    } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                        format!("paint worker panicked: {s}")
                    } else {
                        "paint worker panicked (non-string payload)".to_string()
                    };
                    let _ = tx.send(Err(msg));
                }
            }
        })
        .expect("spawn 2.5MiB worker thread for I5 paint");

    let result = rx
        .recv()
        .expect("I5 paint worker dropped sender without sending");
    handle.join().expect("I5 paint worker thread join failed");

    match result {
        Ok((saves, restores, paragraphs)) => {
            eprintln!(
                "[P1.10.10 I5 paint] PASS — depth={depth} paint completed: \
                 save_calls={saves} restore_calls={restores} \
                 paragraph_calls={paragraphs}"
            );
            // Structural witness: any save() must be paired with a
            // restore(). v0.1 Container::paint does NOT call save /
            // restore by default (no background means no fill, and
            // children are runtime-owned); the structural balance check
            // is informational. The Text leaf calls
            // `draw_paragraph_cached` exactly once when paint
            // reaches it.
            assert_eq!(
                saves, restores,
                "I5 paint: any save() calls must balance with restore() \
                 after traversing depth={depth} tree. Got saves={saves}, \
                 restores={restores}. A regression that exits paint \
                 early (e.g., a stack-budget guard short-circuit) \
                 would surface as an imbalance here."
            );
            // The load-bearing structural witness: the Text leaf
            // was reached. If the recursion silently truncated, the
            // paragraph counter would be 0. Note: `draw_paragraph_cached`
            // has a default impl that delegates to `draw_paragraph`
            // (per `crates/openapp-paint/src/painter.rs::draw_paragraph_cached`),
            // so the Text leaf reaching our `draw_paragraph` impl
            // proves the recursion completed.
            assert!(
                paragraphs >= 1,
                "I5 paint: Text leaf was not reached after traversing \
                 depth={depth} containers. paragraph_calls={paragraphs}. \
                 Recursion either truncated silently or the Text widget's \
                 paint body changed signature."
            );
        }
        Err(msg) => {
            panic!(
                "P1.10.10 I5 paint: depth={depth} tree triggered a worker \
                 panic — likely stack overflow during paint traversal. \
                 The v0.1 safe-recursion depth is documented as \
                 {SAFE_DEPTH}. Worker panic: {msg}"
            );
        }
    }
}

/// **P1.10.10 I5 — Documentation contract pin: depth and worker budget.**
///
/// Pin the v0.1 documented safe-recursion depth as a literal const.
/// A future maker who increases the safe depth (e.g., after a
/// recursion-to-iteration refactor) should update this constant in
/// the same commit; if they update one without the other, this
/// sub-test surfaces the inconsistency.
#[test]
fn p1_10_10_i5_documented_safe_depth_pin() {
    assert_eq!(
        SAFE_DEPTH, 1_000,
        "I5: documented v0.1 safe-recursion depth is 1000. If you've \
         landed a recursion-to-iteration refactor that extends the safe \
         depth, update this constant + the rustdoc + the SA61 ledger \
         entry in the same commit."
    );
    assert_eq!(
        WORKER_STACK_SIZE, 2_621_440,
        "I5: the documented explicit worker budget is 2.5 MiB. Update \
         this pin and the architecture contract together if the owner \
         changes that budget."
    );
    eprintln!(
        "[P1.10.10 I5] documented safe-recursion depth = {SAFE_DEPTH} \
         (registry-candidate: 5000-depth target tracked for future card)"
    );
}
