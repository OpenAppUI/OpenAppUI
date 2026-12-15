//! **P4.13 coverage probe — NESTED padded Containers COMPOUND their
//! padding offsets: a leaf that is the padded child of an INNER Container
//! which is itself the padded child of an OUTER Container lands at the
//! absolute origin `(outer.pad.left + inner.pad.left, outer.pad.top +
//! inner.pad.top)` through the production `Runtime::layout` walk (absolute
//! origin accumulation across two stacked Container padding insets).
//! Positive-path / correctness — expected GREEN if the feature works.**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/container.rs`
//! (`Container::__lay_out_children`, ~:529-626). Each `Container` places
//! its single child at the padding-inset LOCAL origin:
//! `Rect::new(self.padding.left, self.padding.top, child_size.w,
//! child_size.h)` (~:620). The runtime's recursive layout walk
//! (`runtime.rs::layout_subtree_children` → `layout_subtree_at_known_rect`)
//! converts each LOCAL rect to an ABSOLUTE origin via
//! `child_origin = origin + local_rect.origin`, so two nested padded
//! Containers must ADD their local padding offsets: the inner Container
//! lands at `outer.pad`, and the innermost leaf lands at
//! `outer.pad + inner.pad`. Driven through the production
//! `Runtime::layout(viewport)` entry (runtime.rs ~:5357); geometry read
//! back via the CORRECT accessor `Runtime::bounds_for_test_support()`
//! (runtime.rs ~:6350 — the real `WidgetBounds` sidecar keyed by canonical
//! arena ids, NOT the corrupted `bounds_snapshot_for_test` which
//! enumerates synthetic keys and omits real child bounds, DEFECT E).
//!
//! # Fixture
//!
//! ```text
//! Container(padding = OUTER_PAD)              // outer, origin (0,0) at root
//! └─ Container(padding = INNER_PAD)           // inner  -> origin (OUTER_PAD, OUTER_PAD)
//!    └─ Text("…")                             // leaf   -> origin (OUTER_PAD+INNER_PAD, ...)
//! ```
//!
//! Under a GENEROUS viewport (far larger than the intrinsic Text + both
//! pad rings) there is ZERO flex-shrink pressure — DEFECT A cannot fire —
//! so each padding inset is pure placement, not a crush artifact. Uniform
//! pads keep left==top at each level, so the compounded origin is
//! `(OUTER_PAD + INNER_PAD, OUTER_PAD + INNER_PAD)` on both axes.
//!
//! With OUTER_PAD = 20 and INNER_PAD = 8:
//!   - inner Container origin == (20, 20)   (one outer inset)
//!   - innermost Text leaf origin == (28, 28)  (BOTH insets summed)
//!
//! 20 ≠ 28 and 28 ≠ 0, so neither a no-padding collapse (both at 0,0) nor
//! a single-level placement (both at 20) nor a doubled-inner
//! (leaf at 36) can satisfy the pair.
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//!   1. inner Container origin within EPS of `(OUTER_PAD, OUTER_PAD)` — the
//!      OUTER padding inset reached the inner Container (one level).
//!   2. innermost Text leaf origin within EPS of
//!      `(OUTER_PAD + INNER_PAD, OUTER_PAD + INNER_PAD)` — the LOAD-BEARING
//!      assertion: BOTH padding insets were accumulated. Dropping the outer
//!      inset → leaf at (8,8); dropping the inner inset → leaf at (20,20)
//!      (== inner origin, no compounding); double-counting the inner →
//!      (28→36). Each defect moves the coordinate by ≥ 8 px (>> EPS).
//!   3. the leaf has STRICTLY positive area (no zero-area phantom), so the
//!      origin assertion is about a real placed rect.
//!
//! All observables are measured `Rect` geometry pulled from the runtime's
//! real `WidgetBounds` sidecar after a full production `layout` walk — NOT
//! a return value, trace, or source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): inner origin == (20,20); leaf origin ==
//!   (28,28). GREEN when the recursive absolute-origin accumulation
//!   compounds nested Container padding.
//! - If the nesting does NOT compound (e.g. the inner Container's own
//!   padding is dropped, the outer inset is not propagated to the leaf, or
//!   the placement collapses to the root origin), this probe FAILS RED — a
//!   NEW bug beyond the known set. The RED is honest and is NOT to be
//!   weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `probe_p413_layout_container_padding_inset.rs` (L3) covers a
//!   SINGLE-level Container: child origin == (P, P). It never nests a
//!   second padded Container, so it cannot witness compounding.
//! - `probe_p413_cov_layout_deep_nest_absolute_origin_accumulates.rs`
//!   accumulates origins across THREE nested FLEX levels (Column>Row>Column)
//!   driven by preceding-sibling stacks + gaps — it uses `column()`/`row()`
//!   and NO Container padding. Different mechanism (flex main-axis stack vs.
//!   Container padding inset).
//! - `container_paint.rs` nests `container().child(container(..))` ONLY to
//!   assert FillRrect paint counts / backgrounds (double-paint guard) and
//!   applies padding to a SINGLE-level inline container with a test_box; it
//!   never asserts nested-padding ORIGIN compounding through Runtime
//!   bounds.
//!
//! This probe is the FIRST to pin that two STACKED Container padding insets
//! ADD through the production `Runtime::layout` + `bounds_for_test_support`
//! walk.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×bounds; kind=correctness; mechanism=a-leaf-that-is-the-
//! padded-child-of-an-inner-Container-which-is-itself-the-padded-child-of-
//! an-outer-Container-must-land-at-the-absolute-origin-equal-to-the-SUM-of-
//! both-padding-insets-(outer.pad+inner.pad)-while-the-inner-Container-
//! lands-at-outer.pad-through-the-production-Runtime-bounds; P4.13
//! positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{container, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Uniform padding on the OUTER Container (logical px). Distinct from the
/// inner pad so the single-inset (inner) origin and the compounded (leaf)
/// origin are unambiguously different values.
const OUTER_PAD: f32 = 20.0;
/// Uniform padding on the INNER Container (logical px).
const INNER_PAD: f32 = 8.0;

/// Expected inner-Container absolute origin: ONE outer inset.
const EXPECT_INNER: f32 = OUTER_PAD; // 20.0
/// Expected innermost-leaf absolute origin: BOTH insets summed.
const EXPECT_LEAF: f32 = OUTER_PAD + INNER_PAD; // 28.0

/// Font size for the leaf Text. Only used so the leaf has a real,
/// non-degenerate intrinsic size; the assertion is on ORIGIN, not size.
const FONT_SIZE: f32 = 14.0;
/// Opaque black for the leaf Text.
const BLACK: Color = Color::rgb(0, 0, 0);
/// A short single-line body — fits well within the padded inner box under
/// the generous viewport, so no wrap/crush perturbs placement.
const LEAF_TEXT: &str = "nested-pad leaf";

/// Generous viewport — far larger than the intrinsic Text + both pad rings
/// so Taffy/Container apply ZERO shrink pressure (DEFECT A cannot fire) and
/// the compounded origin is pure placement.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain is not user-observable; far smaller than
/// the smallest defect signal (a dropped inset moves the origin by ≥ 8 px).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime`. Mirrors the L3 / deep-nest `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pull a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the recursive placement path failed to reach the
/// widget), surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov nested-pad — widget '{label}' (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The recursive Container placement path \
                 (container.rs::__lay_out_children -> \
                 runtime.rs::layout_subtree_children) did not reach this widget.",
                id_raw = id.raw().get(),
            )
        })
}

/// Return the child ids of `parent` in declaration order via the canonical
/// `Widget::children` walk.
fn children_of(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut buf);
    }
    buf
}

// SEAM-TEST-TAXONOMY: cell=layout × bounds; kind=correctness; mechanism=a-leaf-that-is-the-padded-child-of-an-inner-Container-which-is-itself-the-padded-child-of-an-outer-Container-must-land-at-the-absolute-origin-equal-to-the-SUM-of-both-padding-insets-(outer.pad+inner.pad)-while-the-inner-Container-lands-at-outer.pad-through-the-production-Runtime-bounds
#[test]
fn nested_container_padding_compounds_absolute_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping-availability guard. If the host font collection
            //    yields zero-size glyphs the leaf has no real extent, so
            //    the "strictly positive area" precondition cannot hold and
            //    the seam cannot be witnessed. HOST-CAPABILITY skip (NOT a
            //    success-faking weakening) — on a normal host with system
            //    fonts the intrinsic is one line tall and the canonical
            //    origin assertions below run.
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let intrinsic = engine
                .layout(
                    LEAF_TEXT,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();
            if intrinsic.height <= 1.0 || intrinsic.width <= 1.0 {
                eprintln!(
                    "P4.13 cov nested-pad INCONCLUSIVE on this host: Text intrinsic \
                     size ≈ 0 ({intrinsic:?}). Host font collection likely yields \
                     zero-size glyph metrics; the nested-padding-compounding seam \
                     cannot be witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            let outer_pad = Insets {
                top: OUTER_PAD,
                right: OUTER_PAD,
                bottom: OUTER_PAD,
                left: OUTER_PAD,
            };
            let inner_pad = Insets {
                top: INNER_PAD,
                right: INNER_PAD,
                bottom: INNER_PAD,
                left: INNER_PAD,
            };

            // ── Build Container(pad=OUTER){ Container(pad=INNER){ Text } }.
            let mut runtime = make_runtime(0x0413_C0DE);
            let inner_container = runtime.scope_run(|| {
                container()
                    .padding(inner_pad)
                    .body(text(LEAF_TEXT).font_size(FONT_SIZE).color(BLACK))
            });
            let outer_container =
                runtime.scope_run(|| container().padding(outer_pad).body(inner_container));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer_container));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport -> recursive
            // Container __lay_out_children padding-inset placement ->
            // child_origin accumulation -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Descend the known tree shape: outer Container's single
            //    child is the inner Container; the inner Container's single
            //    child is the leaf Text.
            let outer_children = children_of(&runtime.arena(), root_id);
            assert_eq!(
                outer_children.len(),
                1,
                "P4.13 cov nested-pad — outer Container must enumerate exactly ONE \
                 child (the inner Container) after Runtime::layout; got {n}: \
                 {outer_children:?}",
                n = outer_children.len(),
            );
            let inner_id = outer_children[0];

            let inner_children = children_of(&runtime.arena(), inner_id);
            assert_eq!(
                inner_children.len(),
                1,
                "P4.13 cov nested-pad — inner Container must enumerate exactly ONE \
                 child (the leaf Text) after Runtime::layout; got {n}: \
                 {inner_children:?}",
                n = inner_children.len(),
            );
            let leaf_id = inner_children[0];

            let inner_rect = bounds_of(&runtime, inner_id, "inner Container");
            let leaf_rect = bounds_of(&runtime, leaf_id, "leaf Text");

            // ── PRECONDITION — the leaf was resolved to a real,
            //    positive-area rect (no zero-area phantom), so the origin
            //    assertion is about an actually-placed widget.
            assert!(
                leaf_rect.size.width > EPS && leaf_rect.size.height > EPS,
                "P4.13 cov nested-pad — leaf Text must resolve to a strictly \
                 positive-area rect under the generous viewport (no crush / no \
                 zero-area phantom); got size {size:?}. Full rect = {leaf_rect:?}.",
                size = leaf_rect.size,
            );

            // ── OBSERVABLE 1 — the inner Container landed at the OUTER
            //    padding inset (one level). The outer Container's own
            //    origin is (0,0) at the root, so the inner Container's
            //    absolute origin is exactly (OUTER_PAD, OUTER_PAD).
            assert!(
                (inner_rect.origin.x - EXPECT_INNER).abs() <= EPS
                    && (inner_rect.origin.y - EXPECT_INNER).abs() <= EPS,
                "P4.13 cov nested-pad — inner Container absolute origin WRONG.\n\
                 \n\
                   expected origin : ({EXPECT_INNER}, {EXPECT_INNER})  (= the OUTER \
                   Container's uniform padding {OUTER_PAD})\n\
                   measured origin : ({ix}, {iy})\n\
                   inner rect      : {inner_rect:?}\n\
                   viewport        : {VIEWPORT:?}\n\
                 \n\
                 Container::__lay_out_children (container.rs ~:620) places its child \
                 at (self.padding.left, self.padding.top); the runtime accumulates \
                 that local origin onto the outer Container's absolute origin (0,0). \
                 A measured (0,0) means the outer padding inset was dropped.",
                ix = inner_rect.origin.x,
                iy = inner_rect.origin.y,
            );

            // ── OBSERVABLE 2 (LOAD-BEARING) — the innermost leaf landed at
            //    the COMPOUNDED inset: OUTER_PAD + INNER_PAD on both axes.
            //    Dropping the outer inset → (INNER_PAD, INNER_PAD); dropping
            //    the inner inset → (OUTER_PAD, OUTER_PAD) == inner origin
            //    (no compounding); double-counting the inner → +INNER_PAD.
            //    Each defect moves the coordinate by ≥ 8 px (>> EPS).
            assert!(
                (leaf_rect.origin.x - EXPECT_LEAF).abs() <= EPS
                    && (leaf_rect.origin.y - EXPECT_LEAF).abs() <= EPS,
                "P4.13 cov nested-pad — innermost leaf absolute origin WRONG \
                 (nested Container padding did NOT compound).\n\
                 \n\
                   expected origin : ({EXPECT_LEAF}, {EXPECT_LEAF})  (= OUTER_PAD + \
                   INNER_PAD = {OUTER_PAD} + {INNER_PAD}; BOTH padding insets summed)\n\
                   measured origin : ({lx}, {ly})\n\
                   inner origin    : ({ix}, {iy})  (= OUTER_PAD, for reference)\n\
                   leaf rect       : {leaf_rect:?}\n\
                   viewport        : {VIEWPORT:?}\n\
                 \n\
                 The leaf is the padded child of the inner Container, which is itself \
                 the padded child of the outer Container, so its absolute origin must \
                 ADD both insets: (OUTER_PAD + INNER_PAD). A measured ({INNER_PAD}, \
                 {INNER_PAD}) means the OUTER inset was lost; ({OUTER_PAD}, \
                 {OUTER_PAD}) (== inner origin) means the INNER Container's padding \
                 was dropped (no compounding); (0,0) means the whole nesting \
                 collapsed to the root.",
                lx = leaf_rect.origin.x,
                ly = leaf_rect.origin.y,
                ix = inner_rect.origin.x,
                iy = inner_rect.origin.y,
            );
        });
    });
}
