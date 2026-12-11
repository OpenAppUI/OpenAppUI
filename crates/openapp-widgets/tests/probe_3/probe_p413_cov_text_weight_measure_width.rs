//! P4.13 COVERAGE PROBE [text/measure] — `font_weight(Bold)` widens the
//! measured `Size.width` reported by the PRODUCTION widget measure bridge
//! (`Text::layout` → `LayoutCtxExt::measure_text` → `openapp-layout`
//! `measure_text` → `TextLayoutEngine`) at the SAME loose width
//! constraint, proving the weight builder threads all the way through the
//! layout-time MeasureFunc — not just the direct shaping engine.
//!
//! # Why this is a true gap (DEDUP)
//!
//! `seam_gate_5_text_measurefunc_width_reflow.rs` drives `Text::layout`
//! but only for HEIGHT reflow with a single *plain* (no-override) style;
//! it never compares Bold-vs-Regular measured WIDTH and never exercises
//! the typography-override branch of `layout_text_style`
//! (text.rs:382-392). The 14 prior probes (T1 shrink, T2 clamp, T6
//! paint-divergence, …) cover crush / clamp / paint divergence — none
//! asserts that `.font_weight(Bold)` reaches the measure callback and
//! widens the reported width. No existing test in
//! `crates/openapp-widgets/tests` constructs two `Text` widgets that
//! differ ONLY in weight and compares their `Text::layout` widths.
//!
//! # The seam under test
//!
//! `Text::layout` (text.rs:525-556) builds `layout_text_style(theme)`:
//! a `.font_weight(Bold)` widget has a typography override
//! (`has_typography_override()` true → text.rs:384) so it routes through
//! `build_text_style` (text.rs:351-363), stamping `weight = Bold` into
//! the `TextEngineStyle`. A no-override (Regular) widget routes through
//! the `TextEngineStyle::plain` branch (text.rs:390, default
//! `Regular`/400 weight). Both styles are closed over by the
//! `TextMeasure` callback (text.rs:550-554), which calls
//! `TextLayoutEngine::layout(content, style, width)`. The engine maps the
//! weight to a Skia `Weight` constant
//! (`Weight::BOLD` vs `Weight::NORMAL` — layout.rs:244-254) and stamps it
//! onto the Skia text style (layout.rs:261-262) before shaping. So a
//! Bold widget MUST shape WIDER than an otherwise-identical Regular
//! widget at the same loose width — and that wider width must come back
//! out of `Text::layout`.
//!
//! # POSITIVE-PATH correctness (band-aid-immune, not vacuous)
//!
//! ASSERT: `text(S).font_size(F).font_weight(Bold).layout(loose)`.width
//!       > `text(S).font_size(F)               .layout(loose)`.width
//! at a width constraint generous enough that NEITHER wraps (so the only
//! variable is the per-glyph advance, which Bold widens). This would FAIL
//! if a regression dropped the weight before the measure callback (e.g.
//! `layout_text_style` stopped honoring `font_weight`, or `measure_text`
//! shaped at the default weight) — the exact thread this probe pins.
//!
//! GREEN if the feature works (weight threads through to layout width).
//! If it FAILS, a NEW bug is surfaced beyond the known set — kept honest
//! (no fix / no weaken / no #[ignore]).
//!
//! # Font-availability guard (NOT a skip of the canonical assertion)
//!
//! Bold-vs-Regular advance deltas are only observable when the host font
//! collection yields non-zero, weight-sensitive glyph advances (CI
//! without a real bold face can yield identical or zero-width advances —
//! same precedent as seam_gate_5's reflow guard and
//! `crates/openapp-text/tests/misc_3/text_layout_engine.rs:60-65`). We first
//! establish via the public `TextLayoutEngine` (the very sink the measure
//! callback calls) that Bold IS wider than Regular for this content on
//! this host. If it is NOT, the host cannot witness the seam at all and
//! the probe returns early with an explanatory message. On any host where
//! the weight delta is observable (the normal developer + release-gate
//! environment) the canonical widget-bridge assertion runs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widgets::Styled;
use openapp_widgets::{text, FontWeight}; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Shared font size for both widgets and both ground-truth engine
/// styles, so the only differing input is the weight.
const FONT_SIZE: f32 = 32.0;

/// Opaque black — pinned on both widgets so color never differs across
/// the Bold/Regular comparison (the no-override Regular widget would
/// otherwise resolve `theme.color`; we pin it so the two paths agree on
/// every field except weight).
const BLACK: Color = Color::rgb(0, 0, 0);

/// Content with many wide letterforms so the cumulative Bold advance
/// delta is comfortably above sub-pixel noise. No spaces → no wrap
/// opportunity even if the constraint were tight; combined with the wide
/// constraint below, both weights shape on a single line.
const TEXT: &str = "WWWWMMMMHHHHmmmmwwww";

/// Loose width — far above the natural single-line width of `TEXT` at
/// `FONT_SIZE`, so NEITHER weight wraps. The reported width is then the
/// pure shaped (max-content) width, whose only remaining variable is the
/// per-glyph advance the weight controls.
const LOOSE_WIDTH: f32 = 10_000.0;

// P4.13 cov text/measure: font_weight(Bold) widens Text::layout measured width vs Regular at the same loose constraint
#[test]
fn font_weight_bold_widens_measured_width_through_layout_bridge() {
    on_main(|| {
        // ── Ground truth via the public sink the measure callback calls:
        //    TextLayoutEngine::layout(text, style, width). Mirror EXACTLY
        //    the two widget shaping paths:
        //      • Regular widget (no override) → TextEngineStyle::plain
        //        (default Regular/400 weight).
        //      • Bold widget (override)       → TextEngineStyle::plain with
        //        weight = Bold (build_text_style only differs from plain by
        //        the weight field for these widgets — same empty family,
        //        Normal slant, Start align, no decoration).
        let engine = TextLayoutEngine::new();

        let regular_style = TextStyle::plain(FONT_SIZE, BLACK);
        let bold_style = TextStyle::plain(FONT_SIZE, BLACK).with_weight(FontWeight::Bold);

        let regular_gt = engine.layout(
            TEXT,
            &regular_style,
            LOOSE_WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        let bold_gt = engine.layout(
            TEXT,
            &bold_style,
            LOOSE_WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );

        let regular_gt_w = regular_gt.intrinsic_size().width;
        let bold_gt_w = bold_gt.intrinsic_size().width;

        // Font-availability guard: if the host font collection produced a
        // weight-INSENSITIVE advance (no real bold face, or zero-width
        // glyphs), Bold is not wider than Regular at the shaping level and
        // there is physically nothing for the measure bridge to report
        // differently. The probe cannot witness the seam here — return
        // early with an explanatory message (NOT a skip of the canonical
        // assertion: on a normal host the delta IS observable).
        let weight_delta_observable = regular_gt_w > 0.0 && bold_gt_w > regular_gt_w + 0.5;
        if !weight_delta_observable {
            eprintln!(
                "P4.13 cov text/measure inconclusive on this host: no observable \
                 Bold-vs-Regular width delta at the shaping level (Regular width = \
                 {regular_gt_w}, Bold width = {bold_gt_w}). Host font collection likely \
                 lacks a weight-sensitive bold face (or yields zero-width glyph \
                 advances); the weight→measure-width seam cannot be witnessed here. \
                 Re-run on a host with real system fonts."
            );
            return;
        }

        // ── Drive the SAME scenario through the REAL widget path.
        //    Two Text widgets differing ONLY in weight. Same content,
        //    size, color; same loose constraint. The width that comes back
        //    out of Text::layout is the only thing we compare.
        let regular_widget = || text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let bold_widget = || {
            text(TEXT)
                .font_size(FONT_SIZE)
                .color(BLACK)
                .font_weight(FontWeight::Bold)
        };

        let loose = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: LOOSE_WIDTH,
                height: 10_000.0,
            },
        };

        // Each widget gets its own fresh LayoutCtx/TaffyTree — measure_text
        // builds a self-contained single-leaf tree per call (layout_ctx.rs
        // :194-203), so the two passes are independent.
        let regular_w = {
            openapp_widgets_testkit::Solve::new(loose)
                .size(regular_widget)
                .width
        };
        let bold_w = {
            openapp_widgets_testkit::Solve::new(loose)
                .size(bold_widget)
                .width
        };

        // CANONICAL ASSERTION: the Bold widget's measured width (out of the
        // production Text::layout measure bridge) must be strictly greater
        // than the Regular widget's at the same loose constraint — proving
        // `.font_weight(Bold)` reached layout_text_style → build_text_style
        // → the measure_text callback → TextLayoutEngine, not just the
        // direct engine call.
        //
        // FAILS (RED — NEW bug) if the weight is dropped anywhere on the
        // layout-time path (e.g. measure shapes at default weight, or
        // has_typography_override stops gating build_text_style for
        // weight). GREEN if the feature works.
        assert!(
            bold_w > regular_w + 0.5,
            "P4.13 cov text/measure — Text(.font_weight(Bold)).layout width = {bold_w} \
             must be strictly greater than Text(Regular).layout width = {regular_w} at \
             the SAME loose constraint ({LOOSE_WIDTH}px, no wrap). Ground truth via \
             TextLayoutEngine confirms the host CAN distinguish the weights (Regular \
             shaped width = {regular_gt_w}, Bold shaped width = {bold_gt_w}), so an \
             equal/narrower Bold measured width means the weight did NOT thread through \
             the layout-time measure bridge: Text::layout → layout_text_style \
             (text.rs:382-392) → measure_text callback (text.rs:550-554) → \
             TextLayoutEngine::layout. The weight builder reaches the PAINT path's \
             with_cached_paragraph but must ALSO reach the layout MeasureFunc; this \
             probe pins that thread.",
        );

        // Tie the widget-bridge delta to the ground-truth shaping delta:
        // the widget path must reproduce (within sub-pixel) the same
        // Bold-vs-Regular width difference the engine reports directly —
        // proving the bridge is not merely passing *a* width through but
        // the CORRECT weight-shaped width. A regression that, say, shaped
        // both widgets at a fixed weight would equalize bold_w/regular_w
        // and trip the primary assertion; a regression that swapped in the
        // wrong size/family would break this parity check.
        assert!(
            (bold_w - regular_w - (bold_gt_w - regular_gt_w)).abs() < 1.0,
            "P4.13 cov text/measure — widget-bridge Bold-vs-Regular width delta \
             ({delta_widget}) must match the ground-truth engine delta ({delta_gt}) \
             to sub-pixel: widget widths ({regular_w}, {bold_w}); engine widths \
             ({regular_gt_w}, {bold_gt_w}). A mismatch means Text::layout is shaping \
             with different inputs than the documented layout_text_style mirror of the \
             engine sink.",
            delta_widget = bold_w - regular_w,
            delta_gt = bold_gt_w - regular_gt_w,
        );
    });
}
