//! P4.13 COVERAGE PROBE [text/measure] — under a NARROW width that forces
//! a WRAP, the production widget measure bridge reports a `Size.width`
//! CLAMPED to `max.width` (NOT the natural single-line width), while the
//! `Size.height` is the taller WRAPPED height. The underlying engine's
//! `intrinsic_size().width` (== `max_intrinsic_width`, the single-line
//! natural width) is queried directly as the ORACLE and is STRICTLY
//! GREATER than the narrow budget — proving it is the `constrain` clamp
//! (`openapp-layout` `measure.rs:154`) that bounds the width while the
//! height reflows, NOT the natural intrinsic width leaking through.
//!
//! # The seam under test
//!
//! Two production seams interact:
//!
//! 1. `openapp-text` `LaidOutParagraph::intrinsic_size` (paragraph.rs:635)
//!    returns `(max_intrinsic_width(), height())` — the SINGLE-LINE natural
//!    width even after a wrapping `layout(narrow)`. So the value the
//!    `TextMeasure` callback closes over (`Text::layout` → measure callback
//!    → `TextLayoutEngine::layout(..).intrinsic_size()`) reports the *natural*
//!    width as its `Size.width`, which would exceed the narrow budget.
//! 2. `openapp-layout` `measure_text` (measure.rs:90) runs that callback
//!    inside a Taffy measure pass at the narrow available width and then
//!    pipes the result through `BoxConstraints::constrain` (measure.rs:154),
//!    whose contract (rustdoc measure.rs:82-86) is: the WIDTH is bounded by
//!    `c.max.width`; the HEIGHT comes from the reflow (a narrow width yields
//!    a taller height — the §6.2 invariant).
//!
//! So through the REAL `Text` widget at a narrow width the measured width
//! must be `<=` the narrow budget (the clamp wins), even though the engine's
//! `intrinsic_size().width` (the oracle) is the larger natural width.
//!
//! # Why this is a true gap (DEDUP)
//!
//! - `crates/openapp-text/tests/misc_3/text_layout_engine.rs` pins
//!   `max_intrinsic_width == layout(INFINITY).intrinsic_size().width` and
//!   `min <= max`, but NEVER the WRAPPED-case width-vs-clamp interaction
//!   through `measure_text` / the `Text` widget.
//! - `seam_gate_5_text_measurefunc_width_reflow.rs` asserts only the HEIGHT
//!   reflow.
//! - `crates/openapp-layout/tests/misc_2/probe_p413_text_measure_clamp.rs` (T2)
//!   asserts the HEIGHT clamp under a tight `max.height` with a synthetic
//!   non-reflowing callback — it never exercises the WIDTH clamp and never
//!   uses the real engine.
//! - `crates/openapp-layout/tests/misc_2/probe_p413_cov_text_measure_huge_definite_width_no_wrap.rs`
//!   tests the WIDE (no-wrap) Definite branch with a synthetic callback —
//!   the opposite (no-wrap) case, no real engine, no width clamp.
//! - `probe_p413_cov_text_weight_measure_width.rs` /
//!   `probe_p413_cov_text_reactive_remeasure_width.rs` compare widget
//!   widths at a LOOSE (no-wrap) constraint — neither wraps and neither
//!   pins the clamp.
//!
//! No existing test asserts the wrapped-case "width is the CONSTRAINED
//! value, not the natural one, while height reflows taller" through the
//! real `Text` measure bridge. This probe fills that gap.
//!
//! # POSITIVE-PATH correctness (band-aid-immune, not vacuous)
//!
//! ASSERT (through the real `Text` widget at a NARROW width):
//!   (a) `measured.width <= NARROW_WIDTH`   — the `constrain` clamp wins.
//!   (b) ORACLE `engine.layout(TEXT, style, NARROW).intrinsic_size().width`
//!       `> NARROW_WIDTH`                    — the natural width exceeds it.
//!   (c) `measured.height > single_line_height`
//!                                           — the reflow produced a taller
//!                                             (wrapped) height.
//!
//! These would FAIL (RED — NEW bug) if a regression dropped the `constrain`
//! width clamp (the natural width leaks through, breaking (a)), or if
//! `measure_text` stopped reflowing on width (height stays single-line,
//! breaking (c)). GREEN if the feature works.
//!
//! # Font-availability guard (NOT a skip of the canonical assertion)
//!
//! A multi-word string only wraps at a narrow width — and the natural width
//! only EXCEEDS the narrow budget — when the host font collection yields
//! non-zero glyph advances (CI without system fonts can yield zero-width
//! glyphs). Same precedent as seam_gate_5's reflow guard and
//! `crates/openapp-text/tests/misc_3/text_layout_engine.rs:60-65`. We first
//! establish, via the public `TextLayoutEngine` (the very sink the measure
//! callback calls), that on this host (i) the natural single-line width
//! exceeds the narrow budget and (ii) the narrow layout actually wraps to a
//! taller height. If EITHER does not hold the host cannot witness the seam
//! and the probe returns early with an explanatory message. On a normal
//! host the wrap IS observable and the canonical assertions run.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Font size shared by the widget and the ground-truth engine layout, so
/// the only varying axis between the oracle and the widget bridge is the
/// width constraint.
const FONT_SIZE: f32 = 24.0;

/// Opaque black — pinned on the widget and the oracle style so the color
/// channel never differs (a no-override `Text` would resolve `theme.color`;
/// we pin it so the widget path and the engine oracle agree on every field
/// except, by construction, nothing — same content, size, style).
const BLACK: Color = Color::rgb(0, 0, 0);

/// Multi-WORD content with explicit spaces (legal break opportunities) so a
/// narrow width genuinely wraps to multiple lines, while its single-line
/// natural width is far wider than the narrow budget below.
const TEXT: &str = "wrap me across several lines please now";

/// A deliberately NARROW width budget — well below the single-line natural
/// width of `TEXT` at `FONT_SIZE`, so the text must wrap. The clamp must
/// bound the measured width AT this value.
const NARROW_WIDTH: f32 = 80.0;

/// Generous height budget — large enough that the WRAPPED height is never
/// itself clamped (this probe isolates the WIDTH clamp + the height reflow,
/// not the height clamp that T2 already covers).
const TALL_HEIGHT: f32 = 100_000.0;

// P4.13 cov text/measure: narrow-width Text measures width CLAMPED to max.width (not the natural width) while height reflows taller
#[test]
fn narrow_width_text_measures_clamped_width_with_wrapped_height() {
    on_main(|| {
        // ── ORACLE via the public sink the measure callback calls:
        //    TextLayoutEngine::layout(text, style, width). TextStyle::plain
        //    mirrors EXACTLY the no-override shaping path of a Text with
        //    only .font_size/.color set (same default weight/style/family/
        //    align/decoration).
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, BLACK);

        // (i) The SINGLE-LINE natural width — the upper bound Taffy's
        //     measure pass treats as max-content. Equal to
        //     layout(INFINITY).intrinsic_size().width (layout.rs:189-198).
        let natural_width = engine.measure_intrinsic_max_width(TEXT, &style);

        // (ii) Lay out at the NARROW width (forces the wrap). Per
        //      paragraph.rs:635, intrinsic_size().width here is STILL the
        //      max_intrinsic_width (the natural single-line width), NOT the
        //      wrapped/used width — so it must EXCEED the narrow budget.
        let narrow_layout = engine.layout(
            TEXT,
            &style,
            NARROW_WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        let narrow_oracle_width = narrow_layout.intrinsic_size().width;
        let wrapped_height = narrow_layout.intrinsic_size().height;

        // (iii) The single-line height (no-wrap baseline) for the height
        //       reflow comparison: layout at INFINITY -> one line.
        let single_line_height = engine
            .layout(
                TEXT,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .height;

        // Font-availability guard: the seam is only witnessable if the host
        // produced (a) a natural width wider than the narrow budget AND
        // (b) a genuine wrap (wrapped height taller than the single-line
        // height). If either fails the host font collection cannot exercise
        // the wrap/clamp interaction — return early with an explanatory
        // message (NOT a skip of the canonical assertion; on a normal host
        // both hold).
        let natural_exceeds_narrow = natural_width > NARROW_WIDTH + 1.0;
        let wraps_taller = wrapped_height > single_line_height + 1.0;
        if !(natural_exceeds_narrow && wraps_taller) {
            eprintln!(
                "P4.13 cov text/measure inconclusive on this host: cannot witness the \
                 narrow-width wrap/clamp interaction (natural single-line width = \
                 {natural_width}, narrow budget = {NARROW_WIDTH}; wrapped height = \
                 {wrapped_height}, single-line height = {single_line_height}). The host \
                 font collection likely yields zero-width glyph advances, so the text \
                 neither overflows the narrow budget nor wraps taller. Re-run on a host \
                 with real system fonts."
            );
            return;
        }

        // ORACLE PIN (band-aid-immune): the engine's intrinsic_size().width
        // at the NARROW layout is the natural width — STRICTLY GREATER than
        // the narrow budget. This is the value the measure callback closes
        // over; it is what the clamp must bound. (paragraph.rs:635 returns
        // max_intrinsic_width, not the wrapped width.)
        assert!(
            narrow_oracle_width > NARROW_WIDTH + 1.0,
            "ORACLE: engine.layout(TEXT, style, {NARROW_WIDTH}).intrinsic_size().width = \
             {narrow_oracle_width} must EXCEED the narrow budget {NARROW_WIDTH} — \
             intrinsic_size reports the single-line max_intrinsic_width even after a \
             wrapping layout (paragraph.rs:635), so the natural width is what the \
             measure callback would surface absent the constrain clamp.",
        );
        // The narrow-layout oracle width must match the no-wrap natural
        // width (both are max_intrinsic_width) — confirms intrinsic_size is
        // wrap-invariant, the precondition that makes the clamp (not the
        // engine) responsible for the bounded measured width.
        assert!(
            (narrow_oracle_width - natural_width).abs() < 1.0,
            "ORACLE: narrow-layout intrinsic width ({narrow_oracle_width}) must equal the \
             single-line natural width ({natural_width}) — intrinsic_size().width is the \
             wrap-invariant max_intrinsic_width.",
        );

        // ── Drive the SAME content through the REAL widget measure bridge:
        //    Text::layout -> LayoutCtxExt::measure_text -> openapp-layout
        //    measure_text -> constrain. NARROW width, generous height.
        let widget = || text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let narrow = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: NARROW_WIDTH,
                height: TALL_HEIGHT,
            },
        };
        let measured = {
            // measure_text builds a self-contained single-leaf Taffy tree
            // per call (layout_ctx.rs); a fresh ctx/tree mirrors the sibling
            // widget probes.
            openapp_widgets_testkit::Solve::new(narrow).size(widget)
        };

        // CANONICAL ASSERTION (a): the measured width is CLAMPED to the
        // narrow budget — NOT the natural width. Allow a 1px epsilon for
        // sub-pixel rounding at the constrain boundary.
        //
        // FAILS (RED — NEW bug) if the constrain width clamp (measure.rs:154)
        // were dropped: the natural width (~{natural_width}) would leak
        // through, and measured.width would land near the oracle width
        // instead of <= {NARROW_WIDTH}.
        assert!(
            measured.width <= NARROW_WIDTH + 1.0,
            "P4.13 cov text/measure — measured width = {} must be CLAMPED to the narrow \
             max.width {NARROW_WIDTH} (the constrain clamp wins). The engine's natural \
             single-line width is {natural_width} (oracle narrow-layout width \
             {narrow_oracle_width}); a measured width near that natural value means the \
             constrain clamp (openapp-layout measure.rs:154) was dropped and the natural \
             intrinsic width leaked through the measure bridge.",
            measured.width,
        );

        // CANONICAL ASSERTION (c): the measured HEIGHT is the WRAPPED
        // (taller) height — the reflow happened, the narrow width did NOT
        // simply produce a single line. Compare against the no-wrap
        // single-line height; the measured height must be strictly taller.
        //
        // FAILS (RED — NEW bug) if measure_text stopped reflowing on width
        // (e.g. shaped at max-content regardless of the narrow budget): the
        // height would equal the single-line height.
        assert!(
            measured.height > single_line_height + 1.0,
            "P4.13 cov text/measure — measured height = {} must be the WRAPPED (taller) \
             height: strictly greater than the single-line (no-wrap) height \
             {single_line_height}. The oracle's wrapped height at {NARROW_WIDTH}px is \
             {wrapped_height}; a measured height at or below the single-line height means \
             the narrow width did not reflow the text through the measure bridge.",
            measured.height,
        );

        // PARITY PIN: the measured wrapped height must reproduce (within a
        // small tolerance) the engine oracle's wrapped height at the same
        // narrow width — proving the bridge reflowed the CORRECT content at
        // the CORRECT width, not merely *some* taller height. A regression
        // that shaped the wrong size/family would break this even if (c)
        // held by accident.
        assert!(
            (measured.height - wrapped_height).abs() <= 2.0,
            "P4.13 cov text/measure — measured wrapped height ({}) must match the engine \
             oracle's wrapped height at {NARROW_WIDTH}px ({wrapped_height}) within 2px. A \
             mismatch means the measure bridge reflowed with different inputs than the \
             TextStyle::plain mirror of the engine sink.",
            measured.height,
        );
    });
}
