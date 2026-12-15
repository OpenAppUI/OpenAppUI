//! **P4.13 coverage probe — TIGHT root viewport vs LOOSE child
//! constraint at the flex boundary, through the PRODUCTION Runtime path
//! (positive-path / correctness; expected GREEN if the feature works).**
//!
//! **sizing-ssot-32 re-bless:** this probe observes the LOOSE per-child
//! cross constraint by proving the single leaf is NOT stretched to the
//! parent width. That observation requires a non-stretching cross align.
//! Pre-S3 the bare `column()` supplied that implicitly (default
//! `AlignItems::Start`); S3 flipped the bare default to `Stretch`, so the
//! `column()` below now carries an EXPLICIT `.align(AlignItems::Start)`
//! opt-out. This is an anchor, not a weaken — the loose-vs-tight
//! observable and every assertion are byte-identical to the pre-flip
//! behaviour; the prose below that once called Start "the default" now
//! reads "the explicit opt-out".
//!
//! # Seam
//!
//! `Runtime::layout(viewport)` (`crates/openapp-widget/src/runtime.rs`
//! ~:5357) drives the ROOT widget with `BoxConstraints { min: viewport,
//! max: viewport }` — a TIGHT constraint, min == max == viewport (no
//! menu bar present, runtime.rs ~:5477-5481). The root rect is stored
//! verbatim as `Rect::new(0, 0, size.w, size.h)` where
//! `size = widget.layout(.., tight)` (runtime.rs ~:7634-7638), so a
//! Column that HONORS the tight constraint resolves to EXACTLY the
//! viewport. Inside the Column's `__lay_out_children`
//! (`crates/openapp-widgets/src/column.rs`), the flex path re-derives a
//! LOOSE per-child constraint (child `min` dropped to zero —
//! `crates/openapp-widgets/src/flex_helper.rs` `constrain_child_for_flex`
//! / the tight->loose re-derivation noted in probe T4's docstring at
//! runtime.rs ~:5477-5479 + column.rs:441-444 parent_c tight ->
//! flex_helper.rs:238 child min=zero). Under the EXPLICIT
//! `AlignItems::Start` opt-out on the Column (S3 bare default is now
//! `Stretch`) the cross axis is NOT
//! stretched, so a single small-intrinsic leaf keeps its intrinsic width
//! rather than being inflated to the parent's tight viewport width. Both
//! the root rect and the child rect are read back via the CORRECT
//! accessor `Runtime::bounds_for_test_support()` (runtime.rs ~:6350 —
//! NOT the corrupted `bounds_snapshot_for_test()`, DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Drive a `Column` whose ONLY child is a single small-intrinsic `Text`
//! leaf, at a GENEROUS tight viewport: width far WIDER than the leaf's
//! natural (intrinsic) shaped width, and height far TALLER than the
//! leaf's intrinsic height (so there is zero shrink pressure — no
//! DEFECT-A crush). Then:
//!
//!   1. TIGHT HONORED AT THE PARENT (LOAD-BEARING) — the ROOT Column's
//!      resolved bounds size == the viewport EXACTLY on BOTH axes
//!      (`root.size.width == VIEWPORT.width` and
//!      `root.size.height == VIEWPORT.height`, within EPS). The root
//!      consumed the full tight constraint; it did NOT collapse to its
//!      content's intrinsic size.
//!   2. LOOSE AT THE CHILD (LOAD-BEARING) — the single Text child's
//!      resolved bounds WIDTH equals its natural intrinsic shaped width
//!      (within EPS) AND is STRICTLY, decisively NARROWER than the
//!      viewport width. Under the loose (min=zero) cross-axis constraint
//!      with the EXPLICIT `AlignItems::Start` opt-out the child was NOT
//!      stretched to fill the tight parent — it stayed at its intrinsic size.
//!   3. NON-CRUSH PRECONDITION — the child's resolved HEIGHT is >= its
//!      intrinsic height (within EPS); at this generous viewport there is
//!      no shrink pressure, so a height collapse would mean a NEW bug.
//!
//! (1) + (2) together WITNESS the tight-parent / loose-child distinction
//! at the flex boundary: the same `layout(viewport)` call that pins the
//! root to the full viewport simultaneously leaves the child free at its
//! intrinsic size. All observables are measured `Rect` geometry pulled
//! from the runtime's real bounds sidecar after a full production
//! `layout` walk — NOT a return value, a trace, or a source grep.
//!
//! The intrinsic width oracle is the SAME shaping path the production
//! `Text` widget uses: `openapp_text::TextLayoutEngine::layout(text,
//! &TextStyle::plain(font_size, color), f32::INFINITY).intrinsic_size()`
//! reports `(max_intrinsic_width, height)`. Production `Text::layout`
//! shapes the same `(text, font_size, color)` triple single-line at
//! INFINITY, so absent stretching the child's resolved width must equal
//! this oracle width. (Same oracle pattern as probe T4 / T3.)
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): root size == viewport exactly (tight
//!   honored at the parent); child width == intrinsic and `<<` viewport
//!   width (loose at the child, not stretched). This probe is GREEN when
//!   the tight->loose re-derivation works.
//! - If the ROOT collapsed to its content size (root.width far below the
//!   viewport), the tight constraint was NOT honored at the parent — RED.
//! - If the CHILD was stretched to the viewport width (child.width ~
//!   viewport.width, not ~ intrinsic), the loose re-derivation failed or
//!   the explicit AlignItems::Start opt-out stretched — RED. Either RED is
//!   a NEW bug beyond the known set; keep it honest (do NOT weaken / ignore).
//!
//! # Distinctness (DEDUP)
//!
//! - probe T4 (`probe_p413_text_flex_rect_heights.rs`) drives a Column
//!   through `Runtime::layout` + `bounds_for_test_support` but at a TIGHT
//!   OVER-TALL viewport to witness the DEFECT-A crush (RED); it never
//!   asserts the parent-tight / child-loose distinction at a GENEROUS
//!   viewport, never reads the ROOT's own bounds, and never pins the
//!   child width to its intrinsic.
//! - `probe_p413_cov_layout_row_align_stretch_production.rs` and
//!   `probe_p413_cov_layout_row_cross_axis_align_start_height.rs` pin
//!   cross-axis HEIGHT (Row main axis = x); this probe pins that the ROOT
//!   honors the TIGHT viewport size while the CHILD WIDTH stays loose
//!   (intrinsic, not stretched) on a Column — a different observable
//!   (root-tight vs child-loose), at a different seam (the tight->loose
//!   re-derivation), neither of which any existing probe asserts.
//! - The gap/stride probes pin inter-child SEPARATION, not the
//!   root-honors-viewport / child-stays-intrinsic pair.
//!
//! This probe is the FIRST to pin that the root's own resolved bounds ==
//! the tight viewport WHILE its child stays at its loose intrinsic size,
//! through `Runtime::layout` + `bounds_for_test_support`.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×measure; kind=correctness; mechanism=Column-at-a-tight-
//! generous-viewport-must-resolve-its-OWN-bounds-to-EXACTLY-the-viewport-
//! (tight-honored-at-parent)-while-its-single-small-intrinsic-Text-child-
//! resolves-to-its-INTRINSIC-width-strictly-narrower-than-the-viewport-
//! (loose-at-child-not-stretched)-through-the-production-Runtime-path;
//! P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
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
/// widget under test, so the two shaping paths share an identical
/// `(text, font_size, color)` triple. (Mirrors probe T4's `FONT_SIZE`.)
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned explicitly so both shaping paths agree on the
/// color channel (Text with no `.color(...)` resolves to the root
/// cascade's opaque black; pinning removes any cascade ambiguity).
const BLACK: Color = Color::rgb(0, 0, 0);

/// A short single-line label. At natural width it fits on ONE line, so
/// its intrinsic shaped width is small (a few dozen px at 14pt) — far
/// below the generous viewport width, making the loose-vs-stretched
/// distinction unmistakable.
const LABEL: &str = "Hi";

/// Generous TIGHT viewport. Width is FAR wider than the short label's
/// intrinsic shaped width, so if the child were stretched to fill the
/// parent its width would jump to ~600 (vs an intrinsic of a few dozen
/// px) — a decisive separation. Height is FAR taller than one line, so
/// the Column has vertical slack to spare and applies ZERO shrink
/// pressure (no DEFECT-A crush). Min == max == this size is the TIGHT
/// root constraint the runtime installs.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 800.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels; a 1.0 px window absorbs sub-pixel drift
/// without ever admitting a real regression (the root collapsing or the
/// child stretching is a multi-hundred-px miss).
const EPS: f32 = 1.0;

/// Minimum margin (logical px) by which the child width must fall short
/// of the viewport width to count as "decisively NOT stretched". At
/// 600 px viewport vs a ~20-30 px intrinsic for "Hi", the real gap is
/// hundreds of px; requiring at least this much rules out any rounding
/// fluke while staying immune to the host's exact glyph advance.
const NOT_STRETCHED_MARGIN: f32 = 100.0;

/// Mint a per-test `Runtime`. Mirrors the column-gap probe's
/// `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Used to locate the single Text leaf.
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
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the layout walk failed to reach the widget),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, what: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov tight-root/loose-child — {what} (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The production layout walk did not store this widget's rect.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × measure; kind=correctness; mechanism=Column-at-a-tight-generous-viewport-must-resolve-its-OWN-bounds-to-EXACTLY-the-viewport-while-its-single-small-intrinsic-Text-child-resolves-to-its-INTRINSIC-width-strictly-narrower-than-the-viewport
#[test]
fn tight_root_resolves_to_viewport_while_child_stays_loose_intrinsic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Intrinsic-width oracle: the production Text widget shapes
            //    single-line at f32::INFINITY; measure the same triple
            //    through the engine to get the natural (unwrapped) shaped
            //    width the loose-constrained child should resolve to.
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let oracle = engine
                .layout(
                    LABEL,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();
            let intrinsic_w = oracle.width;
            let intrinsic_h = oracle.height;

            // Host-capability precondition (mirrors probe T4 / the
            // column-gap probe): on a degenerate host with zero-metric
            // glyphs there is no intrinsic width to distinguish from a
            // stretch, so the loose-vs-stretched observable cannot be
            // witnessed. On a normal host (system fonts present) this is
            // a few dozen px and the canonical assertions below run. This
            // is a HOST-CAPABILITY skip, NOT a success-faking weakening.
            if intrinsic_w <= 1.0 || intrinsic_h <= 1.0 {
                eprintln!(
                    "P4.13 cov tight-root/loose-child INCONCLUSIVE on this host: \
                     Text {LABEL:?} intrinsic size ≈ 0 (w = {intrinsic_w}, \
                     h = {intrinsic_h}). Host font collection likely yields \
                     zero-metric glyphs; the tight-parent/loose-child distinction \
                     cannot be witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            // The intrinsic width MUST be comfortably below the viewport
            // width for the loose-vs-stretched gap to be decisive — a
            // setup invariant on the chosen LABEL/VIEWPORT, not the
            // observable.
            assert!(
                intrinsic_w + NOT_STRETCHED_MARGIN < VIEWPORT.width,
                "P4.13 cov tight-root/loose-child setup invariant — the label \
                 intrinsic width ({intrinsic_w} px) must be at least \
                 {NOT_STRETCHED_MARGIN} px below the viewport width \
                 ({vw} px) so a stretch would be unmistakable. Use a shorter \
                 label or a wider viewport if this trips.",
                vw = VIEWPORT.width,
            );

            // ── Build a Column with the EXPLICIT AlignItems::Start opt-out
            //    (S3 bare default is now Stretch) whose only child is the
            //    single small-intrinsic Text leaf. The explicit Start keeps the
            //    cross axis un-stretched so observable 2 can witness the loose
            //    per-child constraint (sizing-ssot-32 re-bless — anchor, not
            //    weaken; the observables are byte-identical).
            let mut runtime = make_runtime(0x0413_7147);
            let col = runtime.scope_run(|| {
                column()
                    .align(AlignItems::Start)
                    .child(text(LABEL).font_size(FONT_SIZE).color(BLACK))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            // Production layout walk: the runtime installs the TIGHT root
            // constraint (min == max == VIEWPORT) and drives the Column,
            // which re-derives a LOOSE per-child constraint at the flex
            // boundary.
            runtime.layout(VIEWPORT);

            // ── Locate the single Text leaf.
            let text_ids = find_text_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                text_ids.len(),
                1,
                "P4.13 cov tight-root/loose-child — Column must enumerate exactly \
                 one Text leaf under Runtime::layout({VIEWPORT:?}); found {found}.",
                found = text_ids.len(),
            );

            let root_rect = bounds_of(&runtime, root_id, "root Column");
            let child_rect = bounds_of(&runtime, text_ids[0], "Text child");

            // ── OBSERVABLE 1 (LOAD-BEARING) — TIGHT HONORED AT THE
            //    PARENT: the root Column's own resolved bounds size ==
            //    the viewport EXACTLY on BOTH axes. The root consumed the
            //    full tight (min == max == viewport) constraint; it did
            //    NOT collapse to its content's intrinsic size.
            assert!(
                (root_rect.size.width - VIEWPORT.width).abs() <= EPS
                    && (root_rect.size.height - VIEWPORT.height).abs() <= EPS,
                "P4.13 cov tight-root/loose-child — TIGHT NOT honored at the parent.\n\
                 \n\
                   root resolved size : {rw} x {rh} px\n\
                   viewport (tight)   : {vw} x {vh} px\n\
                   root rect          : {root_rect:?}\n\
                 \n\
                 The runtime drives the ROOT with BoxConstraints {{ min: viewport, \
                 max: viewport }} (runtime.rs ~:5477-5481) and stores its rect as \
                 Rect::new(0, 0, size.w, size.h). A Column that honors a tight \
                 constraint must resolve to EXACTLY the viewport on both axes. A \
                 root that collapsed to its content's intrinsic size (width far \
                 below {vw}) means the tight constraint was NOT honored at the \
                 parent — a NEW bug.",
                rw = root_rect.size.width,
                rh = root_rect.size.height,
                vw = VIEWPORT.width,
                vh = VIEWPORT.height,
            );

            // ── OBSERVABLE 3 — NON-CRUSH PRECONDITION: at this generous
            //    viewport the child keeps (at least) its intrinsic height.
            //    A height collapse here would be a NEW bug (no shrink
            //    pressure to justify it).
            assert!(
                child_rect.size.height >= intrinsic_h - EPS,
                "P4.13 cov tight-root/loose-child — child HEIGHT crushed below \
                 intrinsic at a GENEROUS viewport (NEW bug, no shrink pressure).\n\
                 \n\
                   child resolved height : {ch} px\n\
                   intrinsic height      : {intrinsic_h} px\n\
                   child rect            : {child_rect:?}\n\
                   viewport (generous)   : {VIEWPORT:?}\n\
                 \n\
                 With ~{vh} px of vertical slack against a one-line leaf there is \
                 no flex-shrink pressure; a height collapse here is a NEW defect \
                 beyond the known set.",
                ch = child_rect.size.height,
                vh = VIEWPORT.height,
            );

            // ── OBSERVABLE 2 (LOAD-BEARING) — LOOSE AT THE CHILD: the
            //    Text child's resolved WIDTH equals its intrinsic shaped
            //    width (within EPS) AND is decisively NARROWER than the
            //    viewport width. Under the loose (min=zero) cross-axis
            //    constraint with the EXPLICIT AlignItems::Start opt-out (S3
            //    bare default is now Stretch) the child was NOT stretched to
            //    fill the tight parent.
            assert!(
                (child_rect.size.width - intrinsic_w).abs() <= EPS,
                "P4.13 cov tight-root/loose-child — child WIDTH does NOT match its \
                 intrinsic shaped width (loose constraint violated).\n\
                 \n\
                   child resolved width : {cw} px\n\
                   intrinsic width      : {intrinsic_w} px (oracle: \
                   TextLayoutEngine::layout(.., INFINITY).intrinsic_size().width)\n\
                   child rect           : {child_rect:?}\n\
                   viewport width       : {vw} px\n\
                 \n\
                 Under the Column's EXPLICIT AlignItems::Start opt-out (S3 bare \
                 default is now Stretch) the flex boundary \
                 re-derives a LOOSE per-child constraint (min dropped to zero) and \
                 does NOT stretch the cross axis, so a single small-intrinsic leaf \
                 keeps its intrinsic width. A resolved width near the viewport \
                 width ({vw}) means the child was STRETCHED (loose re-derivation \
                 failed or Start stretched) — a NEW bug.",
                cw = child_rect.size.width,
                vw = VIEWPORT.width,
            );
            assert!(
                child_rect.size.width + NOT_STRETCHED_MARGIN <= VIEWPORT.width,
                "P4.13 cov tight-root/loose-child — child WIDTH is NOT decisively \
                 narrower than the viewport: the child appears STRETCHED.\n\
                 \n\
                   child resolved width : {cw} px\n\
                   viewport width       : {vw} px\n\
                   required margin      : >= {NOT_STRETCHED_MARGIN} px below viewport\n\
                   child rect           : {child_rect:?}\n\
                 \n\
                 A loose-constrained, Start-aligned child must stay at its small \
                 intrinsic width — far below the {vw} px viewport. A width within \
                 {NOT_STRETCHED_MARGIN} px of the viewport means it filled the tight \
                 parent (stretched), which is the OPPOSITE of the tight-parent / \
                 loose-child behavior under test — a NEW bug.",
                cw = child_rect.size.width,
                vw = VIEWPORT.width,
            );
        });
    });
}
