//! P4.13 COVERAGE PROBE [layout/layout] — re-layout with IDENTICAL inputs
//! is deterministic when read through the CANONICAL bounds accessor keyed
//! by REAL arena ids (real-id determinism, NOT the corrupted synthetic-key
//! snapshot).
//!
//! # Seam under test
//!
//! `crates/openapp-widget/src/runtime.rs` `Runtime::layout(viewport)`
//! (re-derived on this worktree @ ~:5357) lays the root out under
//! `BoxConstraints::tight(viewport)` and stores each placed widget's
//! resolved `Rect` into the per-window `WidgetBounds` store. This probe
//! drives `Runtime::layout` TWICE over the SAME tree with NO intervening
//! signal write, then reads back EVERY real arena child's stored rect via
//! the CANONICAL accessor
//! [`Runtime::bounds_for_test_support`]`().get(real_id)`
//! (`runtime.rs` @ ~:6350 → returns `&hit_test::WidgetBounds`, whose
//! `get(WidgetId) -> Option<Rect>` is keyed by REAL ids; `hit_test.rs`
//! @ ~:80).
//!
//! # What's already covered — and the GAP this fills (DEDUP)
//!
//! `crates/openapp-widget/tests/taffy_node_relayout_determinism_proptest.rs`
//! DOES drive `Runtime::layout` twice and compares bit patterns — BUT it
//! reads `Runtime::bounds_snapshot_for_test()`. Per Defect E (probe L6),
//! `bounds_snapshot_for_test` enumerates the SYNTHETIC `widget_to_node`
//! keys and OMITS the real flex-child ids, so that proptest does NOT
//! actually compare any real flex child's rect across the two passes — it
//! only re-checks whatever synthetic-keyed entries happen to be present.
//! The two measure-level determinism probes
//! (`crates/openapp-layout/tests/misc_2/probe_p413_cov_text_measure_determinism.rs`
//! and `crates/openapp-widgets/tests/probe_3/probe_p413_cov_text_layout_determinism.rs`)
//! call a SINGLE `measure_text` / `Text::layout` twice — they never drive
//! the full `Runtime::layout` tree-placement path, and they never read the
//! `WidgetBounds` store at all. So a real-id, full-tree, two-pass
//! `Runtime::layout` determinism probe read through the CANONICAL accessor
//! is a genuine gap.
//!
//! # What this probe asserts (meaningful, band-aid-immune)
//!
//! Build a multi-child flex tree (a `Column` of three `Row`s, each Row
//! carrying two `Text` leaves → 1 + 3 + 6 = 10 real arena widgets), run
//! `Runtime::layout(viewport)` twice with NO signal write between the
//! calls, and for EVERY real arena child id — collected by recursing the
//! `Widget::children` walk from the root — assert that
//! `bounds_for_test_support().get(id)` is present on BOTH passes and is
//! BIT-IDENTICAL across the two passes (`f32::to_bits` on `origin.x`,
//! `origin.y`, `size.width`, `size.height`). Exact bit equality (NOT an
//! epsilon band) is the right contract: determinism means re-running the
//! same inputs reproduces the same bits; any drift — even one mantissa bit
//! from HashMap-iteration-order nondeterminism in the flex compute, or a
//! stale rect left over from the first pass — changes at least one bit and
//! FAILS.
//!
//! This is NOT vacuous and NOT a proxy: it reads the FINAL stored geometry
//! of REAL flex children (the very ids the existing proptest's corrupted
//! snapshot misses), and it would FAIL if the second layout pass ever
//! produced a different rect for any real child.
//!
//! # POSITIVE-PATH / GREEN-IF-CORRECT
//!
//! A pure layout pass over an unchanged tree is expected to be
//! reproducible, so this SHOULD be GREEN — and as a GREEN regression guard
//! it pins real-flex-child determinism that the existing snapshot-based
//! proptest cannot. If any real child's rect differs across the two passes
//! it surfaces a NEW non-determinism beyond the known defect set: a valid
//! band-aid-immune RED witness (record, do NOT fix, do NOT weaken).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widget::Styled;
use openapp_widgets::{column, row, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The Runtime + arena machinery is `!Send`/thread-affine, so every body
// runs on ONE dedicated worker thread — same shape as
// `tests/probe_p413_layout_sibling_id_distinctness.rs`.

use openapp_widgets_testkit::on_main;

/// Explicit font size so each Text leaf has a comfortably non-degenerate
/// intrinsic size — the tree resolves to real, distinct rects rather than
/// a degenerate all-zero placement that would make determinism vacuous.
const PROBE_FONT_SIZE: f32 = 18.0;

/// Bit-pattern comparison of two `Rect`s using `f32::to_bits` for each
/// scalar field — catches sub-ULP non-determinism that approximate float
/// equality would mask.
fn rect_bits_equal(a: Rect, b: Rect) -> bool {
    a.origin.x.to_bits() == b.origin.x.to_bits()
        && a.origin.y.to_bits() == b.origin.y.to_bits()
        && a.size.width.to_bits() == b.size.width.to_bits()
        && a.size.height.to_bits() == b.size.height.to_bits()
}

/// Recurse the `Widget::children` walk from `start` and collect EVERY
/// reachable real arena id (including `start` itself). This is the REAL-id
/// enumeration the corrupted `bounds_snapshot_for_test` cannot give us.
fn collect_real_ids(runtime: &Runtime, start: WidgetId) -> Vec<WidgetId> {
    let arena = runtime.arena();
    let mut out = Vec::new();
    let mut stack = vec![start];
    while let Some(id) = stack.pop() {
        out.push(id);
        if let Some(w) = arena.get(id) {
            let mut kids = Vec::new();
            w.children(&mut kids);
            // Push in a fixed order; collection order does not affect the
            // per-id comparison below.
            for k in kids {
                stack.push(k);
            }
        }
    }
    out
}

/// PROBE — real-id re-layout determinism through the CANONICAL accessor.
///
/// Tree (one Runtime; `Runtime::layout` driven TWICE, tight viewport):
///
/// ```text
/// Column
///  ├─ Row 0  [ text("r0c0"), text("r0c1") ]
///  ├─ Row 1  [ text("r1c0"), text("r1c1") ]
///  └─ Row 2  [ text("r2c0"), text("r2c1") ]
/// ```
///
/// 1 Column + 3 Rows + 6 Text = 10 real arena widgets. For EVERY real id
/// (collected by recursing `children()` from the root) assert the stored
/// rect via `bounds_for_test_support().get(id)` is present on BOTH passes
/// and BIT-IDENTICAL across the two passes.
#[test]
fn probe_p413_relayout_real_id_bounds_are_bit_identical() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a Column of three sibling Rows,
            //    each Row with two Text leaves. ─────────────────────────
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(
                        row()
                            .child(text("r0c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r0c1").font_size(PROBE_FONT_SIZE)),
                    )
                    .child(
                        row()
                            .child(text("r1c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r1c1").font_size(PROBE_FONT_SIZE)),
                    )
                    .child(
                        row()
                            .child(text("r2c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r2c1").font_size(PROBE_FONT_SIZE)),
                    )
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);

            // Roomy viewport: NO flex_shrink crush (Defect A) engages, so
            // the tree resolves to positive, distinct rects — the
            // determinism comparison reads real geometry, not a degenerate
            // all-zero placement.
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };

            // ── Collect the REAL arena ids ONCE (the arena topology is
            //    identical across the two layout passes; same ids). ──────
            let real_ids = collect_real_ids(&runtime, root_id);
            assert_eq!(
                real_ids.len(),
                10,
                "precondition: the Column/Row/Text tree should register 1 + 3 + 6 = 10 \
                 real arena widgets via the register_children walk; got {}. If this \
                 trips the probe is mis-wired — fix the SETUP, not the assertion.",
                real_ids.len()
            );

            // ── PASS 1: layout, snapshot each real id's stored rect ────
            runtime.layout(viewport);
            let frame1: Vec<(WidgetId, Rect)> = real_ids
                .iter()
                .map(|&id| {
                    let r = runtime
                        .bounds_for_test_support()
                        .get(id)
                        .unwrap_or_else(|| {
                            panic!(
                                "[P4.13 cov] PASS 1: real arena id {} has NO stored bounds \
                             entry via bounds_for_test_support() after Runtime::layout. \
                             Every real widget in this tree is placed under a roomy \
                             viewport — a missing entry is itself a defect. (If this \
                             trips it is a real-id-coverage failure, surfaced as a \
                             precondition.)",
                                id.raw().get()
                            )
                        });
                    (id, r)
                })
                .collect();

            // Determinism would be vacuous if every rect were degenerate.
            // Require at least one real, non-degenerate placed rect so the
            // comparison below has real geometry to reproduce.
            assert!(
                frame1
                    .iter()
                    .any(|(_, r)| r.size.width > 0.0 && r.size.height > 0.0),
                "[P4.13 cov] PASS 1: every stored rect is degenerate (zero-area) — the \
                 determinism comparison would be vacuous. Under an 800x600 viewport the \
                 Rows/Text must resolve to positive area. Fix the SETUP, not the \
                 assertion."
            );

            // ── PASS 2: layout AGAIN with NO intervening signal write ──
            //    (identical inputs → must reproduce identical bits). ─────
            runtime.layout(viewport);

            // ── Per-real-id bit-identical comparison ───────────────────
            for (id, r1) in frame1 {
                let r2 = runtime
                    .bounds_for_test_support()
                    .get(id)
                    .unwrap_or_else(|| {
                        panic!(
                            "[P4.13 cov] PASS 2: real arena id {} had a stored bounds entry \
                         on pass 1 but NONE on pass 2 — re-layout DROPPED a real child's \
                         rect. NEW non-determinism witness (record, do NOT fix).",
                            id.raw().get()
                        )
                    });
                assert!(
                    rect_bits_equal(r1, r2),
                    "[P4.13 cov] real arena id {} stored rect DIFFERS bit-pattern across \
                     two identical Runtime::layout passes (no signal write between): \
                     frame1=({},{},{},{}) frame2=({},{},{},{}). Re-layout with identical \
                     inputs MUST reproduce identical bits when read through the canonical \
                     bounds_for_test_support() accessor keyed by REAL ids. A difference \
                     is a NEW non-determinism beyond the known defect set (e.g. \
                     HashMap-iteration-order in the flex compute, or a stale rect leaking \
                     from pass 1). Record the RED witness; do NOT fix, do NOT weaken.",
                    id.raw().get(),
                    r1.origin.x,
                    r1.origin.y,
                    r1.size.width,
                    r1.size.height,
                    r2.origin.x,
                    r2.origin.y,
                    r2.size.width,
                    r2.size.height,
                );
            }
        });
    })
}
