//! **P4.13 coverage probe — Column (flex) per-child loose pre-measure
//! does NOT subtract padding from `parent_c.max` (positive-path
//! correctness; RED-or-GREEN on landing).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/flex_helper.rs`
//! (`compute_child_layouts_from_arena_inner`, ~:233-244) pre-measures
//! each arena-resident child at `BoxConstraints { min: 0, max:
//! parent_c.max }` — i.e. the FULL parent (viewport) extent, with NO
//! padding / gap subtraction. The non-arena sibling
//! `compute_child_layouts` (~:110) does the same via
//! `BoxConstraints::loose(parent_c.max)`. The module docstring
//! (`flex_helper.rs` ~:84-85) FALSELY claims the loose constraints are
//! "derived from the parent's (subtracting padding)". Contrast
//! `Container::__lay_out_children` (`container.rs` ~:589-612), which
//! DOES deflate the child's `max` by `padding.left + padding.right` /
//! `top + bottom` before pre-measuring — the behavior the flex helper's
//! docstring claims but does not perform.
//!
//! The pre-measured intrinsic size then becomes a FIXED-`Length` Taffy
//! leaf (`leaf_style_from_constraints`, `layout_ctx.rs` ~:62-71 sets
//! `Dimension::Length(c.max.width/height)`); the parent flex node
//! carries the padding (`compute_flex_inner` ~:553 `set_style`). Taffy
//! does not shrink a fixed-`Length` leaf back inside the padded content
//! box, so a child pre-measured at the full viewport width keeps that
//! width — overflowing the padded content region.
//!
//! Driven through `Runtime::layout(viewport)` with the production tight
//! root viewport (`runtime.rs` ~:5477-5479,
//! `BoxConstraints { min == max == viewport }`). The resolved per-child
//! bounds are read via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` (NOT the corrupted
//! `bounds_snapshot_for_test`, DEFECT E).
//!
//! # The shaping oracle (no defect)
//!
//! `openapp_text::TextLayoutEngine::layout(s, &style, width)` shapes the
//! same `(text, font_size, color)` triple production `Text::layout`
//! shapes, so it is a faithful ground truth for two facts:
//!
//!   * `layout(s, &style, f32::INFINITY).intrinsic_size().width` — the
//!     TRUE natural single-line width (no wrapping). This is what the
//!     flex helper's full-width pre-measure produces.
//!   * `layout(s, &style, content_box_width)` — the layout the child
//!     WOULD get if it were correctly pre-measured at the deflated
//!     content-box width: `line_count() >= 2` (it wraps) and
//!     `intrinsic_size().width <= content_box_width`.
//!
//! The viewport is chosen RELATIVE to the measured natural width so the
//! natural single-line width lands strictly BETWEEN the padded content
//! box (`viewport.width - 2P`) and the full viewport width — the only
//! regime in which the non-subtraction is observable as a content-box
//! overflow.
//!
//! # What this probe asserts (positive-path correctness, band-aid-immune)
//!
//! A `Column` with large uniform padding `P` and ONE single-line `Text`
//! child whose natural width exceeds the padded content box but fits the
//! viewport, laid out under a GENEROUS-HEIGHT viewport (so the DEFECT-A
//! flex_shrink crush cannot fire — summed child height << viewport
//! height). After `Runtime::layout`, read the child's bounds rect and
//! assert the CORRECT behavior:
//!
//!   * `child.size.width <= (viewport.width - 2P) + EPS` — the child is
//!     confined to the padded content box (it was measured at the
//!     deflated width and either wrapped or was clamped to the content
//!     box).
//!
//! This is the real downstream observable: measured `Rect` geometry from
//! the runtime's `WidgetBounds` sidecar, not a return value / trace /
//! source grep. It would FAIL if the child were pre-measured at the full
//! viewport width (single line, width > content box) and that width
//! survived into the resolved bounds.
//!
//! # CURRENT vs CORRECT
//!
//! - CORRECT: the child is confined to the padded content box → GREEN.
//! - CURRENT (if the seam under-allocates): the full-width single-line
//!   pre-measure becomes a fixed leaf wider than the content box and
//!   survives → the child width exceeds `viewport.width - 2P` → RED, a
//!   VALID witness of the latent measure-at-wrong-width seam (the
//!   docstring/behavior discrepancy at `flex_helper.rs` ~:84-85).
//!
//! Either outcome is a legitimate committed probe; the assertion is NOT
//! weakened to force green and the child is NOT `#[ignore]`d.
//!
//! # EXISTING (do not duplicate)
//!
//! `probe_p413_layout_container_padding_inset.rs` covers CONTAINER
//! (which deflates correctly) — NOT Column/Row flex pre-measure. No
//! existing probe targets the flex pre-measure padding non-subtraction
//! or the `flex_helper.rs` "subtracting padding" docstring discrepancy.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout/measure; kind=positive-path-correctness; mechanism=
//! Column-with-large-uniform-padding-and-one-single-line-Text-child-
//! whose-natural-width-exceeds-the-padded-content-box-but-fits-the-
//! viewport-must-confine-the-child-to-the-padded-content-box (flex
//! per-child loose pre-measure does-not-subtract-padding from
//! parent_c.max; flex_helper.rs ~:233-244 vs the docstring's
//! "subtracting padding" claim ~:84-85); read via
//! bounds_for_test_support (DEFECT-E-correct)`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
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

/// Font size shared by the ground-truth engine layout and the Text child
/// under test, so the two shaping paths share an identical `(text,
/// font_size, color)` triple. (Mirrors
/// `probe_p413_layout_container_padding_inset.rs::FONT_SIZE`.)
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned explicitly so both shaping paths agree on the
/// color channel.
const BLACK: Color = Color::rgb(0, 0, 0);

/// A LONG single-line body string. At natural width it is far wider than
/// any reasonable padded content box, so by sizing the viewport relative
/// to its measured natural width we can land the natural width strictly
/// between the padded content box and the full viewport width.
const CHILD_TEXT: &str =
    "The quick brown fox jumps over the lazy dog while pangrams stretch a single line very wide";

/// Uniform padding applied to all four edges (logical px). Large so the
/// padded content box (`viewport.width - 2P`) is meaningfully narrower
/// than the viewport — the gap in which the natural single-line width
/// must land.
const PAD: f32 = 60.0;

/// Vertical gap (irrelevant with a single child, pinned for clarity).
const GAP: f32 = 0.0;

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain + Skia shaping is not user-observable;
/// far smaller than the defect signal (a full-width single-line child
/// would exceed the content box by the full `2P = 120 px` slack, less
/// whatever the wrapped width saves — tens to a hundred-plus px).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children).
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

/// Find the single Text leaf id reachable from `root`.
fn find_single_text_id(arena: &WidgetArena, root: WidgetId) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let text_ids: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Text")
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        text_ids.len(),
        1,
        "P4.13 flex-pad-premeasure — expected exactly ONE Text leaf reachable \
         from the Column root after layout; found {found}.",
        found = text_ids.len(),
    );
    text_ids[0]
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support` — NOT the corrupted
/// `bounds_snapshot_for_test` which enumerates synthetic ids, DEFECT E).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 flex-pad-premeasure — Text child `{label}` (id {id_raw}) has NO \
                 entry in the WidgetBounds sidecar after Runtime::layout({viewport:?}). \
                 The Column flex rects-out path did not reach this widget — see \
                 flex_helper.rs + column.rs::Column::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout/measure; kind=positive-path-correctness; mechanism=Column-with-large-uniform-padding-and-one-single-line-Text-child-whose-natural-width-exceeds-the-padded-content-box-but-fits-the-viewport-must-confine-the-child-to-the-padded-content-box (flex per-child loose pre-measure does-not-subtract-padding from parent_c.max)
#[test]
fn flex_padded_column_confines_child_to_padded_content_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping oracle: the child's TRUE natural single-line
            //    width (no wrapping). This is exactly what the flex
            //    helper's full-viewport-width pre-measure produces.
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let natural = engine.layout(
                CHILD_TEXT,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            );
            let natural_size = natural.intrinsic_size();
            let natural_width = natural_size.width;

            // Font-availability guard: if the host font collection yields
            // zero-size glyphs there is no intrinsic extent and the seam
            // cannot be witnessed. HOST-CAPABILITY skip, NOT a
            // success-faking weakening — on a normal host (system fonts
            // present) the natural single-line width is hundreds of px
            // and the canonical assertion below runs.
            if natural_width <= 1.0 || natural_size.height <= 1.0 {
                eprintln!(
                    "P4.13 flex-pad-premeasure INCONCLUSIVE on this host: Text natural \
                     size ≈ 0 ({natural_size:?}). Host font collection likely yields \
                     zero-size glyph metrics; the padded pre-measure seam cannot be \
                     witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            // ── Choose the viewport RELATIVE to the measured natural
            //    width so the natural single-line width lands STRICTLY
            //    between the padded content box and the full viewport:
            //
            //        content_box = viewport.width - 2P  <  natural_width
            //                                             <  viewport.width
            //
            //    Pick viewport.width so the content box is comfortably
            //    NARROWER than the natural width (forces wrapping when
            //    measured correctly) yet the natural width still fits the
            //    viewport (so the child is NOT cross-axis-overflowing the
            //    window — the padding region is the only thing it can
            //    overflow). With 2P = 120, put the content box at
            //    natural_width - 80 (so natural is 80 px past the content
            //    box) and the full viewport 40 px past the natural width.
            let content_box_target = natural_width - 80.0;
            let viewport_width = content_box_target + 2.0 * PAD; // = natural - 80 + 120 = natural + 40
                                                                 // Generous HEIGHT — far taller than one line so the DEFECT-A
                                                                 // flex_shrink crush cannot fire (summed child height is one
                                                                 // or two line-heights, << viewport height).
            let viewport = Size {
                width: viewport_width,
                height: 800.0,
            };
            let content_box_width = viewport.width - 2.0 * PAD;

            // ── Setup invariants — the regime must actually hold, else
            //    the assertion would be vacuous.
            assert!(
                content_box_width > 1.0,
                "P4.13 flex-pad-premeasure setup — content box width \
                 ({content_box_width}) must be positive; enlarge the viewport or \
                 shrink PAD."
            );
            assert!(
                natural_width > content_box_width + 20.0,
                "P4.13 flex-pad-premeasure setup invariant — the natural single-line \
                 width ({natural_width}) must clearly exceed the padded content box \
                 ({content_box_width}) so a correctly-deflated pre-measure would WRAP \
                 / clamp and the overflow is observable. Lengthen CHILD_TEXT or \
                 enlarge PAD."
            );
            assert!(
                natural_width < viewport.width,
                "P4.13 flex-pad-premeasure setup invariant — the natural single-line \
                 width ({natural_width}) must fit the full viewport ({vw}) so the ONLY \
                 thing a full-width pre-measure overflows is the padded content box, \
                 not the window. Widen the viewport.",
                vw = viewport.width,
            );

            // ── Oracle: at the DEFLATED content-box width the child WOULD
            //    wrap to 2+ lines. This pins that "correct pre-measure"
            //    (at the deflated width) materially differs from the
            //    full-viewport pre-measure (a single line) — the regime
            //    in which the non-subtraction is observable.
            //
            //    NOTE on the metric: Skia's `max_intrinsic_width()` (what
            //    `intrinsic_size().width` reports) is the width needed to
            //    avoid wrapping — it does NOT shrink when a max width is
            //    imposed, so it is NOT a faithful proxy for the wrapped
            //    laid-out extent. The wrapping SIGNAL we can trust is the
            //    line count: >= 2 lines at the content-box width means a
            //    correctly-deflated pre-measure produces a child that
            //    fits inside the content box (its laid-out width is
            //    bounded by the max width it was given). The resolved
            //    child BOUNDS width below is the real downstream
            //    observable.
            let wrapped = engine.layout(
                CHILD_TEXT,
                &style,
                content_box_width,
                openapp_geo::LayoutDirection::Ltr,
            );
            assert!(
                wrapped.line_count() >= 2,
                "P4.13 flex-pad-premeasure oracle — at the deflated content-box width \
                 ({content_box_width}) the Text MUST wrap to >= 2 lines (got \
                 {lines}); otherwise the deflated-vs-full pre-measure produces the \
                 same single line and the seam is unobservable. Lengthen CHILD_TEXT.",
                lines = wrapped.line_count(),
            );

            // ── Build: a Column with large uniform padding and ONE
            //    single-line Text child, driven through the production
            //    Runtime layout walk (NOT the __test-support helper).
            let pad = Insets {
                top: PAD,
                right: PAD,
                bottom: PAD,
                left: PAD,
            };
            let mut runtime = make_runtime(0x0413_0413);
            let root = runtime.scope_run(|| {
                column()
                    .padding(pad)
                    .gap(GAP)
                    .child(text(CHILD_TEXT).font_size(FONT_SIZE).color(BLACK))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let text_id = find_single_text_id(&runtime.arena(), root_id);
            let child_rect = bounds_of(&runtime, text_id, CHILD_TEXT, viewport);

            // ── CANONICAL ASSERTION (positive-path correctness):
            //    the child is confined to the padded content box. CORRECT
            //    behavior pre-measures the child at the deflated width, so
            //    it wraps / clamps to <= content_box_width. The latent
            //    seam pre-measures at the FULL viewport width, producing a
            //    single line whose width == natural_width > content box,
            //    which (as a fixed-Length Taffy leaf) survives into the
            //    resolved bounds — RED.
            assert!(
                child_rect.size.width <= content_box_width + EPS,
                "P4.13 flex-pad-premeasure — padded-content-box confinement FAILED.\n\
                 \n\
                 Column child {label:?} resolved to a width that EXCEEDS the padded \
                 content box (`viewport.width - 2P`):\n\
                 \n\
                   resolved child width   : {gw}\n\
                   padded content box     : {content_box_width}   (viewport.width - 2P)\n\
                   natural single-line w  : {natural_width}   (engine @ INFINITY)\n\
                   wraps @ content box     : {lines} lines   (engine @ content box width)\n\
                   resolved child rect    : {child_rect:?}\n\
                   viewport               : {viewport:?}\n\
                   padding (uniform)      : {PAD}\n\
                 \n\
                 The flex per-child loose pre-measure \
                 (flex_helper.rs::compute_child_layouts_from_arena_inner ~:233-244) \
                 used `parent_c.max` (the FULL viewport width) directly — it did NOT \
                 subtract padding, despite the module docstring's claim that the loose \
                 constraints are 'derived from the parent's (subtracting padding)' \
                 (flex_helper.rs ~:84-85). The full-width pre-measure produced a \
                 single line at the natural width, which became a fixed-Length Taffy \
                 leaf wider than the padded content box and overflowed it. CORRECT \
                 behavior (cf. Container::__lay_out_children, container.rs ~:589-612) \
                 deflates the child's max by 2P first, so the child wraps to \
                 {lines} lines at width <= {content_box_width}.\n\
                 \n\
                 If the resolved width ≈ {natural_width} above, the seam under-\
                 allocated and this is a VALID RED witness (do not fix here — \
                 test-pass-only).",
                label = CHILD_TEXT,
                gw = child_rect.size.width,
                lines = wrapped.line_count(),
            );
        });
    });
}
