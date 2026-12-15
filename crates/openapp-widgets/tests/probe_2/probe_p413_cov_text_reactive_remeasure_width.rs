//! P4.13 COVERAGE PROBE [text/measure] — a reactive `MaybeSignal<String>`
//! content of DIFFERENT length yields a DIFFERENT measured intrinsic
//! `Size.width` out of `Text::layout` after `signal.set(longer)` — proving
//! the layout-time measure callback RE-READS `content.get()` on every
//! `layout()` call (the reflow seam consults the live signal value), not
//! just at construction time and not only on the paint path.
//!
//! # Why this is a true gap (DEDUP)
//!
//! The reactive-content → MEASURE-width path is unprobed:
//!
//! - `text_reactive.rs` drives 100 writes but only asserts the
//!   `derived::recompute` span COUNT + a final-frame PAINT golden; it
//!   never calls `Text::layout` and never compares a measured width across
//!   a signal write. It exercises the paint path (`Text::paint` →
//!   `with_cached_paragraph`), not the layout-time measure bridge.
//! - `seam_gate_5_text_measurefunc_width_reflow.rs` calls `Text::layout`
//!   once, with STATIC content, for HEIGHT reflow — never with a signal,
//!   never across a `.set()`.
//! - `probe_p413_cov_text_weight_measure_width.rs` compares Bold-vs-Regular
//!   widths of TWO distinct STATIC widgets — it never re-measures the SAME
//!   widget after mutating a signal it closes over.
//! - The 14 prior probes (T1 shrink … L6 snapshot) and the other cov
//!   probes cover crush / clamp / paint-divergence / shaping oracles —
//!   none re-measures a `text(signal)` widget after a `signal.set()`.
//!
//! No existing test in `crates/openapp-widgets/tests` re-measures a Text
//! after a signal write. This probe fills that gap.
//!
//! # The seam under test
//!
//! `Text::layout` (text.rs:548) calls `self.content.get()` INSIDE the
//! layout pass, then closes that resolved `String` into the `TextMeasure`
//! callback (text.rs:550-554), which shapes via `TextLayoutEngine::layout`
//! and returns the laid-out `intrinsic_size`. Because `content` is a
//! `MaybeSignal::signal`, `get()` reads the live cell value — and
//! `Signal::set` writes the cell SYNCHRONOUSLY (signal.rs:283
//! `cell.value = Box::new(value)`; flush only re-runs subscribers, not the
//! cell write). So a second `Text::layout` call AFTER `signal.set(longer)`
//! must shape the LONGER string and report a WIDER intrinsic width than the
//! first call shaped from the shorter string.
//!
//! # POSITIVE-PATH correctness (band-aid-immune, not vacuous)
//!
//! ASSERT: build `text(signal)`; `widget.layout(loose)` → `width_short`;
//!         `signal.set(longer)`; `widget.layout(loose)` → `width_long`;
//!         assert `width_long > width_short`.
//! At a loose width constraint so NEITHER value wraps — the only variable
//! is the content length the measure callback re-reads. This FAILS if a
//! regression hoisted the `content.get()` out of the per-call measure
//! closure (e.g. resolved content once at construction, or the measure
//! callback shaped a cached/stale string): then both calls would report the
//! same width regardless of the `.set()`. The exact reactive-re-read
//! thread this probe pins.
//!
//! GREEN if the feature works (layout re-reads the signal each call). If it
//! FAILS, a NEW bug is surfaced beyond the known set — kept honest (no fix
//! / no weaken / no #[ignore]).
//!
//! # Font-availability guard (NOT a skip of the canonical assertion)
//!
//! A longer string is only WIDER when the host font collection yields
//! non-zero glyph advances (CI without system fonts can yield zero-width
//! glyphs — same precedent as seam_gate_5's reflow guard and
//! `crates/openapp-text/tests/misc_3/text_layout_engine.rs:60-65`). We first
//! establish via the public `TextLayoutEngine` (the very sink the measure
//! callback calls) that the LONG string shapes wider than the SHORT string
//! on this host. If it does NOT, the host cannot witness the seam and the
//! probe returns early with an explanatory message. On any host where the
//! length delta is observable (the normal developer + release-gate
//! environment) the canonical widget-bridge assertion runs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Shared font size for the widget and both ground-truth engine layouts,
/// so the only differing input across the two `Text::layout` calls is the
/// signal's content length.
const FONT_SIZE: f32 = 24.0;

/// Opaque black — pinned on the widget and the ground-truth styles so the
/// color channel never differs across the short/long comparison (an
/// unpinned no-override Text would resolve `theme.color`; we pin it so both
/// the widget path and the engine ground truth agree on every field except
/// the content string).
const BLACK: Color = Color::rgb(0, 0, 0);

/// The SHORT initial signal value. No spaces → no wrap opportunity even
/// under a tight constraint; combined with the loose constraint below it
/// shapes on a single line.
const SHORT: &str = "ab";

/// The LONG value written via `signal.set(...)`. A strict superset of the
/// short string's letterforms plus many more wide glyphs, so its
/// single-line shaped width is comfortably greater than the short value's
/// (above sub-pixel noise). Still spaceless → single line at LOOSE_WIDTH.
const LONG: &str = "abWWWWMMMMHHHHmmmmwwww";

/// Loose width — far above the natural single-line width of `LONG` at
/// `FONT_SIZE`, so NEITHER value wraps. The reported width is then the pure
/// shaped (max-content) width, whose only remaining variable is the content
/// the measure callback re-reads from the signal.
const LOOSE_WIDTH: f32 = 10_000.0;

/// Loose constraint reused by both `Text::layout` calls.
const LOOSE: BoxConstraints = BoxConstraints {
    min: Size {
        width: 0.0,
        height: 0.0,
    },
    max: Size {
        width: LOOSE_WIDTH,
        height: 10_000.0,
    },
};

/// The width the widget's measure door answers at the LOOSE width — a fresh
/// door per call, as the connected solve asks one per reconcile. Heat 3 /
/// U5-1 b2: was `Renderable::layout` on a fresh hand-built `LayoutCtx`.
fn door_width(widget: &openapp_widgets::Text, theme: &ComputedStyle) -> f32 {
    let ctx = openapp_widget::MeasureCtx::new(theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    let measure = openapp_widget::Widget::measure_context(widget, &ctx)
        .expect("Text declares a measure door");
    measure(openapp_widget::MeasureInput::new(
        Some(LOOSE.max.width),
        None,
    ))
    .size
    .width
}

// P4.13 cov text/measure: a Text(signal) re-measures WIDER after signal.set(longer) — Text::layout re-reads content.get() each call
#[test]
fn text_layout_remeasures_wider_after_signal_set_to_longer_content() {
    on_main(|| {
        // ── Ground truth via the public sink the measure callback calls:
        //    TextLayoutEngine::layout(text, style, width). Mirror EXACTLY
        //    the widget's no-override shaping path (TextStyle::plain — same
        //    default weight/style/family/align/decoration as a Text with
        //    only .font_size/.color set).
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, BLACK);

        let short_gt = engine.layout(
            SHORT,
            &style,
            LOOSE_WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        let long_gt = engine.layout(LONG, &style, LOOSE_WIDTH, openapp_geo::LayoutDirection::Ltr);

        let short_gt_w = short_gt.intrinsic_size().width;
        let long_gt_w = long_gt.intrinsic_size().width;

        // Font-availability guard: if the host font collection yields
        // zero-width glyph advances, the long string is not wider than the
        // short one at the shaping level and there is physically nothing for
        // the measure bridge to report differently across the .set(). The
        // probe cannot witness the seam here — return early with an
        // explanatory message (NOT a skip of the canonical assertion: on a
        // normal host the delta IS observable).
        let length_delta_observable = short_gt_w >= 0.0 && long_gt_w > short_gt_w + 0.5;
        if !length_delta_observable {
            eprintln!(
                "P4.13 cov text/measure inconclusive on this host: no observable \
                 short-vs-long shaped-width delta (SHORT width = {short_gt_w}, LONG \
                 width = {long_gt_w}). Host font collection likely yields zero-width \
                 glyph advances; the reactive-content → measure-width seam cannot be \
                 witnessed here. Re-run on a host with real system fonts."
            );
            return;
        }

        // ── Drive the SAME scenario through the REAL widget path inside a
        //    SignalScope (which owns the signal cells). A SINGLE
        //    `text(signal)` widget is layout()'d twice, straddling a
        //    signal.set(LONG). Both calls re-read content.get() from the
        //    same live cell.
        let scope = SignalScope::new();
        scope.run(|| {
            // `Signal<String>` is Clone (not Copy — String isn't Copy); the
            // From<Signal<T>> for MaybeSignal<T> impl moves the clone into
            // the Text. We keep `content` to write the longer value below.
            let content: Signal<String> = Signal::new(SHORT.to_string());
            let widget = text(content.clone()).font_size(FONT_SIZE).color(BLACK);

            let theme = ComputedStyle::root_default();

            // First measure — widget reads content.get() == SHORT.
            // measure_text builds a self-contained single-leaf Taffy tree
            // per call (layout_ctx.rs), so each pass is independent; a fresh
            // ctx/tree per call mirrors seam_gate_5 / the weight cov probe.
            let width_short = door_width(&widget, &theme);

            // Mutate the signal to the LONGER value. `set` writes the cell
            // synchronously (signal.rs); no flush is needed for the next
            // `content.get()` inside Text::layout to observe LONG.
            content.set(LONG.to_string());

            // Second measure — the SAME widget reads content.get() == LONG.
            let width_long = door_width(&widget, &theme);

            // CANONICAL ASSERTION: the second measured width (after
            // set(LONG)) must be strictly greater than the first (SHORT) —
            // proving Text::layout re-read content.get() on the second call
            // and re-shaped the longer string through the measure_text
            // bridge, rather than caching/hoisting the resolved content.
            //
            // FAILS (RED — NEW bug) if the content.get() were hoisted out of
            // the per-call measure closure, or if the measure callback
            // shaped a stale/cached string: both widths would be equal
            // despite the .set(). GREEN if the feature works.
            assert!(
                width_long > width_short + 0.5,
                "P4.13 cov text/measure — Text(signal).layout width AFTER \
                 signal.set(LONG) = {width_long} must be strictly greater than the width \
                 BEFORE the set (content == SHORT) = {width_short}, at the SAME loose \
                 constraint ({LOOSE_WIDTH}px, neither value wraps). Ground truth via \
                 TextLayoutEngine confirms the host CAN distinguish the lengths (SHORT \
                 shaped width = {short_gt_w}, LONG shaped width = {long_gt_w}), so equal \
                 widget widths mean Text::layout did NOT re-read content.get() on the \
                 second call: the live `MaybeSignal<String>` value (text.rs:548) is \
                 supposed to be resolved INSIDE the layout pass and closed into the \
                 measure_text callback (text.rs:550-554) every call. A regression that \
                 resolved content once (at construction) or shaped a cached string would \
                 trip this. This probe pins the reactive-content → layout-measure thread \
                 (distinct from the paint-path re-read that text_reactive.rs covers).",
            );

            // Tie the widget-bridge delta to the ground-truth shaping delta:
            // the widget path's short→long width growth must reproduce
            // (within sub-pixel) the same delta the engine reports directly
            // for the same two strings — proving the bridge re-shaped the
            // CORRECT content, not merely a different width. A regression
            // that shaped the long value at the wrong size/family would
            // break this parity check even if the primary inequality held.
            assert!(
                (width_long - width_short - (long_gt_w - short_gt_w)).abs() < 1.0,
                "P4.13 cov text/measure — widget-bridge short→long width delta \
                 ({delta_widget}) must match the ground-truth engine delta ({delta_gt}) \
                 to sub-pixel: widget widths ({width_short}, {width_long}); engine widths \
                 ({short_gt_w}, {long_gt_w}). A mismatch means Text::layout re-shaped the \
                 reactive content with different inputs than the documented \
                 TextStyle::plain mirror of the engine sink.",
                delta_widget = width_long - width_short,
                delta_gt = long_gt_w - short_gt_w,
            );
        });
    });
}
