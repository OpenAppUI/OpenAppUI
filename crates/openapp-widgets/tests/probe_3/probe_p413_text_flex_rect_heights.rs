//! **P4.13 probe T4 — Column flex rects-out heights + main-axis
//! non-overlap (intended RED).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/flex_helper.rs` (the runtime flex
//! rects-out path `lay_out_flex_with_rects_runtime`, ~:563) +
//! `crates/openapp-widgets/src/column.rs` (`Column::__lay_out_children`),
//! driven through `Runtime::layout(viewport)` with the production tight
//! root viewport (`BoxConstraints { min == max == viewport }`,
//! `crates/openapp-widget/src/runtime.rs` ~:5477-5479). Per-child bounds
//! are read via the CORRECT accessor `Runtime::bounds_for_test_support()`
//! (NOT the corrupted `bounds_snapshot_for_test()`, DEFECT E).
//!
//! # The shaping oracle (no defect)
//!
//! `openapp_text::TextLayoutEngine::layout(s, &style, width)
//! .intrinsic_size().height` yields the TRUE per-line height of a Text
//! leaf. Production `Text::layout` shapes the same `(text, font_size,
//! color)` triple, so absent any downstream crush the runtime-resolved
//! rect height of each Text child MUST be >= that intrinsic height.
//!
//! # The defects this probe witnesses (DEFECT A + amplifier)
//!
//! `leaf_style_from_constraints` (openapp-layout/src/layout_ctx.rs)
//! sets `flex_grow` but leaves Taffy's DEFAULT `flex_shrink = 1.0` on
//! intrinsic leaves. Under the TIGHT root viewport, an over-tall Column
//! (summed child intrinsic height > viewport height) makes Taffy
//! PROPORTIONALLY shrink every leaf toward 0; the shrunk height
//! re-feeds and `measure_text`'s `constraints.constrain` (measure.rs)
//! LOSSILY clamps the true height DOWN — body text collapses to
//! 0/1/4 px. The amplifier (single-line shape at f32::INFINITY with no
//! per-widget clip) then climbs rows under one another (main-axis
//! overlap).
//!
//! # What this probe asserts (band-aid-immune downstream observable)
//!
//! Lay out a Column of N single-line intrinsic-tall Text leaves whose
//! SUMMED intrinsic height EXCEEDS the tight parent viewport, then for
//! each Text child read its bounds rect from `bounds_for_test_support`
//! and assert BOTH:
//!
//!   1. `rect.height >= intrinsic_height - EPS` (height preserved — not
//!      crushed toward 0), AND
//!   2. `rect[i+1].origin.y >= rect[i].origin.y + rect[i].height - EPS`
//!      (no main-axis overlap — sibling i+1 starts at or below the
//!      bottom of sibling i).
//!
//! Both observables are measured Rect geometry pulled from the runtime's
//! real bounds sidecar — NOT a return value, trace, or source grep.
//!
//! # CURRENT (broken) vs CORRECT
//!
//! - CURRENT: heights collapse to 0/1/4 px; rows climb under one another
//!   (overlap) → this probe FAILS RED at the height / non-overlap
//!   assertion.
//! - CORRECT: each rect height ~intrinsic; strictly non-overlapping →
//!   probe flips GREEN atomically with the DEFECT-A fix.
//!
//! # Pairing (HISTORY GUARD — do not re-break)
//!
//! This RED probe is paired with the GREEN
//! `seam_row_with_spacer_stays_within_parent_bounds.rs` guard. The
//! reverted `flex_shrink: 0.0` fix (8a30c48) made THIS probe green by
//! disabling shrink everywhere — but BROKE the Row+Spacer guard
//! (children overflowed the parent clip). A correct fix MUST distinguish
//! intrinsic-leaf-shrink (bad — what this probe pins) from Spacer-slack
//! absorption (good — what the guard pins).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=D3×L5; kind=diagnostic; mechanism=column-of-N-intrinsic-tall-
//! Text-leaves-under-tight-viewport-must-preserve-each-leaf-height-and-
//! stay-non-overlapping-on-the-main-axis (DEFECT A flex_shrink crush +
//! amplifier); P4.13 RED-on-landing carrier paired with the Row+Spacer
//! GREEN history guard`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Font size used by BOTH the ground-truth engine layout and the Text
/// widgets under test, so the two shaping paths share an identical
/// `(text, font_size, color)` triple. `Text` with no typography override
/// routes through `LaidOutParagraph::from_simple_string(text, font_size,
/// color)`; the ground-truth engine uses `TextStyle::plain(font_size,
/// color)` — same default weight/style/family/align/decoration and the
/// same Skia default `FontMgr`. (Mirrors
/// `seam_gate_5_text_measurefunc_width_reflow.rs::FONT_SIZE`.)
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned explicitly so both shaping paths agree on the
/// color channel (Text with no `.color(...)` resolves to the root
/// cascade's opaque black; we pin it to remove any cascade ambiguity).
const BLACK: Color = Color::rgb(0, 0, 0);

/// A short single-line body string. At natural width it fits on ONE line
/// (so the intrinsic height is ~one line-height); the Column stacks N
/// copies vertically. Distinct numbering keeps each leaf identifiable in
/// failure output.
const LEAF_TEXTS: &[&str] = &[
    "Body line 01 — alpha",
    "Body line 02 — bravo",
    "Body line 03 — charlie",
    "Body line 04 — delta",
    "Body line 05 — echo",
    "Body line 06 — foxtrot",
    "Body line 07 — golf",
    "Body line 08 — hotel",
    "Body line 09 — india",
    "Body line 10 — juliet",
    "Body line 11 — kilo",
    "Body line 12 — lima",
];

/// Vertical gap between Column children (logical px).
const GAP: f32 = 4.0;

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain + Skia shaping is not user-observable.
/// Generous enough that an EPS-sized drift never flips the verdict, far
/// smaller than the defect signal (heights crush to 0/1/4 px; correct is
/// ~one line-height ≈ 16-18 px).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope). Mirrors
/// `seam_p3_7_c5_column_layout_defect_diagnostic.rs::make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Used to locate the Text leaves in declaration order.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find every Text widget id in declaration order.
fn find_text_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Text")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test` which enumerates synthetic ids, DEFECT E).
/// Panics with a clear diagnostic if missing — but note: a missing entry
/// is itself a precondition failure, NOT the downstream observable this
/// probe witnesses; on this host every registered Text leaf DOES get a
/// bounds entry (the crush collapses the HEIGHT, it does not drop the
/// entry).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 T4 — Text leaf `{label}` (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({viewport:?}). \
                 The Column flex rects-out path did not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 column.rs::Column::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=diagnostic; mechanism=column-of-N-intrinsic-tall-Text-leaves-under-tight-viewport-must-preserve-each-leaf-height-and-stay-non-overlapping-on-the-main-axis (DEFECT A flex_shrink crush + amplifier)
#[test]
fn column_text_leaves_preserve_intrinsic_height_and_do_not_overlap() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping oracle: per-leaf TRUE single-line height.
            //    Production Text shapes at f32::INFINITY (single line);
            //    we measure the same triple through the engine. Each of
            //    these short strings fits on ONE line at natural width,
            //    so intrinsic_height ≈ one line-height (~16-18 px at
            //    14pt on a host with system fonts).
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);

            let intrinsic_heights: Vec<f32> = LEAF_TEXTS
                .iter()
                .map(|s| {
                    engine
                        .layout(s, &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr)
                        .intrinsic_size()
                        .height
                })
                .collect();

            let max_intrinsic = intrinsic_heights.iter().copied().fold(0.0_f32, f32::max);
            let summed_intrinsic: f32 =
                intrinsic_heights.iter().sum::<f32>() + GAP * (LEAF_TEXTS.len() as f32 - 1.0);

            // Font-availability guard (mirrors seam_gate_5): if the host
            // font collection yields zero-height glyphs there is no
            // intrinsic height to preserve and the seam cannot be
            // witnessed. This is a HOST-CAPABILITY skip, NOT a
            // success-faking weakening — on a normal host (system fonts
            // present) max_intrinsic is ~16-18 px and the canonical
            // assertions below run RED at HEAD.
            if max_intrinsic <= 1.0 {
                eprintln!(
                    "P4.13 T4 INCONCLUSIVE on this host: Text intrinsic height \
                     ≈ 0 (max_intrinsic = {max_intrinsic}). Host font collection \
                     likely yields zero-height glyph metrics; the DEFECT-A \
                     flex-shrink-crush seam cannot be witnessed here. Re-run on a \
                     host with system fonts."
                );
                return;
            }

            // ── TIGHT viewport whose HEIGHT is FAR below the summed
            //    intrinsic content height, so the over-tall Column forces
            //    Taffy's default flex_shrink=1.0 to proportionally crush
            //    every intrinsic leaf HARD toward 0 (DEFECT A). The
            //    smaller the viewport relative to summed_intrinsic, the
            //    more severe the proportional shrink — at viewport=40 px
            //    against ~210 px of content the per-leaf height collapses
            //    to the documented 0/1/4 px regime, a decisive RED signal
            //    immune to any EPS band-aid. Width is generous so each
            //    leaf still fits on one line (the crush is purely on the
            //    MAIN/vertical axis).
            assert!(
                summed_intrinsic > 4.0 * 40.0,
                "P4.13 T4 setup invariant — summed intrinsic content height \
                 ({summed_intrinsic} px) must FAR exceed the tight viewport height \
                 (40 px, ≥4×) so the over-tall Column triggers a SEVERE flex-shrink \
                 crush. Add more leaves or a larger font if this trips."
            );
            let viewport = Size {
                width: 600.0,
                height: 40.0,
            };

            let mut leaves = column().gap(GAP);
            let mut runtime = make_runtime(0x0413_0004);
            for s in LEAF_TEXTS {
                leaves =
                    runtime.scope_run(|| leaves.child(text(*s).font_size(FONT_SIZE).color(BLACK)));
            }

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(leaves));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let text_ids = find_text_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                text_ids.len(),
                LEAF_TEXTS.len(),
                "P4.13 T4 — Column must enumerate {expected} Text leaves under \
                 Runtime::layout({viewport:?}); found {found}.",
                expected = LEAF_TEXTS.len(),
                found = text_ids.len(),
            );

            let rects: Vec<Rect> = text_ids
                .iter()
                .enumerate()
                .map(|(i, id)| bounds_of(&runtime, *id, LEAF_TEXTS[i], viewport))
                .collect();

            // ── OBSERVABLE 1 — each resolved rect height preserves the
            //    leaf's true (shaped) intrinsic height. DEFECT A crushes
            //    these to 0/1/4 px → RED here.
            for (i, rect) in rects.iter().enumerate() {
                let intrinsic = intrinsic_heights[i];
                assert!(
                    rect.size.height >= intrinsic - EPS,
                    "P4.13 T4 — DEFECT A (flex_shrink crush) RED witness.\n\
                     \n\
                     Text leaf [{i}] {label:?} resolved to a rect height that \
                     COLLAPSED below its true shaped intrinsic height:\n\
                     \n\
                       resolved rect.height : {got} px\n\
                       true intrinsic height: {intrinsic} px (oracle: \
                       TextLayoutEngine::layout(.., INFINITY).intrinsic_size().height)\n\
                       resolved rect        : {rect:?}\n\
                       viewport (tight)     : {viewport:?}\n\
                       summed intrinsic     : {summed_intrinsic} px\n\
                     \n\
                     leaf_style_from_constraints (openapp-layout/src/layout_ctx.rs) \
                     leaves Taffy's DEFAULT flex_shrink=1.0 on intrinsic leaves; under \
                     the tight root viewport the over-tall Column makes Taffy \
                     proportionally shrink every leaf toward 0, and \
                     measure_text's constraints.constrain (openapp-layout/src/measure.rs) \
                     lossily clamps the true height DOWN. The DEFECT-A fix must stamp \
                     flex_shrink=0.0 on intrinsic leaves WITHOUT breaking \
                     seam_row_with_spacer_stays_within_parent_bounds.rs (Spacer slack \
                     absorption MUST remain).",
                    label = LEAF_TEXTS[i],
                    got = rect.size.height,
                );
            }

            // ── OBSERVABLE 2 — no main-axis overlap: sibling i+1 starts
            //    at or below the bottom of sibling i. The amplifier
            //    (single-line shape at INFINITY, no per-widget clip,
            //    crushed pitch) climbs rows under one another → RED here.
            for i in 0..rects.len() - 1 {
                let top = rects[i];
                let next = rects[i + 1];
                let top_bottom = top.origin.y + top.size.height;
                assert!(
                    next.origin.y >= top_bottom - EPS,
                    "P4.13 T4 — main-axis OVERLAP RED witness (DEFECT A amplifier).\n\
                     \n\
                     Text leaf [{j}] {next_label:?} starts ABOVE the bottom of leaf \
                     [{i}] {top_label:?} — the two siblings overlap on the vertical \
                     (main) axis:\n\
                     \n\
                       leaf[{i}] rect        : {top:?}  (bottom = {top_bottom} px)\n\
                       leaf[{j}] rect        : {next:?}  (top = {next_top} px)\n\
                       overlap               : {overlap} px\n\
                       viewport (tight)      : {viewport:?}\n\
                     \n\
                     Crushed leaf heights re-feed a tiny per-child pitch while \
                     Text::paint forwards origin-only and shapes single-line at \
                     f32::INFINITY (no per-widget clip) — so each glyph block paints \
                     over the next. A correct layout stacks every child strictly \
                     below the previous one.",
                    j = i + 1,
                    next_label = LEAF_TEXTS[i + 1],
                    top_label = LEAF_TEXTS[i],
                    next_top = next.origin.y,
                    overlap = top_bottom - next.origin.y,
                );
            }
        });
    });
}
