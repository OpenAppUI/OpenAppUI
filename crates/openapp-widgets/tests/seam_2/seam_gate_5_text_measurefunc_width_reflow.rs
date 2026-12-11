//! SEAM-GATE #5: Text MeasureFunc width-reflow (§6.2) — ARCH docs/ARCHITECTURE.md
//! §6.2 "Text as MeasureFunc" (lines 2005-2030) — RED until migration
//! (architectural_debt.md).
//!
//! # The unwired canonical path
//!
//! ARCH §6.2 specifies that `Text` widgets register a Taffy `MeasureFunc`
//! that re-shapes the text at the constrained width and reports the
//! *reflowed* (wrapped) height:
//!
//! ```ignore
//! // ARCHITECTURE.md §6.2 lines 2009-2027 (abridged):
//! fn layout(&self, ctx, constraints) -> Size {
//!     let measure = |known, available| -> taffy::Size<f32> {
//!         let width = known.width.unwrap_or(available.width.into_width());
//!         let paragraph = ctx.text_engine.layout(&text, &style, width); // <-- reflow at `width`
//!         taffy::Size { width, height: paragraph.height }               // <-- wrapped height
//!     };
//!     ctx.taffy.compute_with_measure(/* ... */);
//! }
//! ```
//!
//! What ships at HEAD (the legacy/stub path with the canonical seam
//! UNWIRED):
//!
//! - `crates/openapp-widgets/src/text.rs:489-510` — `Text::layout`
//!   calls `with_cached_paragraph(...)` (which builds the paragraph at
//!   `f32::INFINITY` — single logical line, no wrapping — via
//!   `build_paragraph` at text.rs:369-383 / `from_simple_string` at
//!   `openapp-text/src/paragraph.rs:154-207`, both `layout(f32::INFINITY)`)
//!   and returns `c.constrain(arc.intrinsic_size())`. `c.constrain`
//!   only *clamps* the width to `c.max.width`; it never re-shapes the
//!   paragraph at the narrow width, so the reported **height stays the
//!   single-line height** regardless of how narrow the constraint is.
//! - `crates/openapp-layout/src/layout_ctx.rs:61-70`
//!   `leaf_style_from_constraints` sizes every leaf to `c.max` (no
//!   `MeasureFunc`); text leaves are built via bare `new_leaf`
//!   (layout_ctx.rs:469/484) with no node-context / measure closure.
//! - `crates/openapp-text/src/layout.rs:178-198`
//!   `measure_intrinsic_min_width` / `measure_intrinsic_max_width` — the
//!   methods the §6.2 MeasureFunc is meant to consume — have **zero
//!   production callers** (only tests).
//!
//! # What this gate drives + asserts (behavioral, public-API)
//!
//! A `Text` whose intrinsic (single-line) width exceeds a narrow width
//! constraint MUST, per §6.2, report the *reflowed* height — i.e. the
//! taller, multi-line height the same text wraps to at that width. The
//! ground-truth wrapped height is established independently through the
//! public `TextLayoutEngine::layout(text, style, width)` API (the very
//! sink the MeasureFunc is specified to call). The gate then drives the
//! real `Text::layout` through a __test-support `LayoutCtx` at the *same*
//! narrow width and asserts the reported height matches the wrapped
//! height — NOT the single-line height.
//!
//! - TODAY (canonical path unwired): `Text::layout` returns the
//!   single-line height (it shaped at `f32::INFINITY` then only clamped
//!   the width). The assertion FAILS → RED. ✔ ship-gate is RED today.
//! - AFTER the migration wires the §6.2 MeasureFunc: `Text::layout`
//!   re-shapes at the constrained width and reports the wrapped height.
//!   The assertion PASSES → GREEN.
//!
//! Both the driving API (`Text::layout` via `LayoutCtx`) and the sink
//! (`TextLayoutEngine::layout`) exist at HEAD — only the wiring between
//! them is missing — so this file COMPILES today and FAILS today.
//!
//! # Font-availability guard (NOT a skip of the canonical assertion)
//!
//! Wrapping is only observable when the host font collection yields
//! non-zero glyph advances (CI without system fonts can yield zero-width
//! glyphs — see the precedent at
//! `crates/openapp-text/tests/misc_3/text_layout_engine.rs:60-65`). When the
//! ground-truth `TextLayoutEngine::layout` shows NO reflow (wrapped
//! height == single-line height / line_count doesn't grow), there is
//! physically nothing for the MeasureFunc to report differently, so the
//! gate cannot distinguish wired from unwired — the test returns early
//! with an explanatory message. On any host where wrapping IS
//! observable (the normal developer + release-gate environment), the
//! canonical assertion runs and is RED at HEAD.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Font size used by both the ground-truth engine layout and the
/// `Text` widget under test, so the two shaping paths use an identical
/// `(text, font_size, color)` triple. `Text` with no typography
/// override routes through `LaidOutParagraph::from_simple_string`
/// (text.rs:381) which takes exactly `(text, font_size, color)`; the
/// ground-truth engine uses `TextStyle::plain(font_size, color)` — the
/// same default weight/style/family/align/decoration set, and the same
/// Skia default `FontMgr` (paragraph.rs:162-163 vs layout.rs:73-74).
const FONT_SIZE: f32 = 14.0;

/// Opaque black — `from_simple_string`'s color argument and
/// `TextStyle::plain`'s color argument. (`Text` with no `.color(...)`
/// override resolves to `theme.color`, which is opaque black for the
/// root cascade; we pin it explicitly via `.color(BLACK)` so both
/// paths agree bit-for-bit on the color channel.)
const BLACK: Color = Color::rgb(0, 0, 0);

/// A line of several short words that fit comfortably on one line at
/// natural width but are forced to wrap across multiple lines under a
/// narrow width constraint. Mirrors the wrapping fixture at
/// `crates/openapp-text/tests/misc_3/text_layout_engine.rs:34`.
const TEXT: &str = "aaa bbb ccc ddd eee fff ggg hhh iii jjj";

/// The narrow width constraint (logical px). Well below the text's
/// natural single-line width, so the §6.2 MeasureFunc must wrap.
const NARROW_WIDTH: f32 = 50.0;

// SEAM-GATE #5: Text MeasureFunc width-reflow (§6.2) — ARCH docs/ARCHITECTURE.md §6.2 — RED until migration (architectural_debt.md)
#[test]
fn text_layout_reports_reflowed_height_under_narrow_width_constraint() {
    on_main(|| {
        // ── Ground truth via the public sink the §6.2 MeasureFunc is
        //    specified to call: TextLayoutEngine::layout(text, style, width).
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, BLACK);

        let single = engine.layout(
            TEXT,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let wrapped = engine.layout(
            TEXT,
            &style,
            NARROW_WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );

        let single_height = single.intrinsic_size().height;
        let wrapped_height = wrapped.intrinsic_size().height;

        // Font-availability guard: if the host font collection produced
        // zero-width glyphs (no reflow), there is nothing for the
        // MeasureFunc to report differently — the gate can't distinguish
        // wired from unwired. Skip with an explanatory message. On a
        // normal host (system fonts present) wrapping IS observable and
        // the canonical assertion below runs RED at HEAD.
        let reflow_is_observable =
            wrapped.line_count() > single.line_count() && wrapped_height > single_height + 0.5;
        if !reflow_is_observable {
            eprintln!(
                "SEAM-GATE #5 inconclusive on this host: no observable text reflow \
                 (single line_count={}, height={single_height}; wrapped line_count={}, \
                 height={wrapped_height}). Host font collection likely yields zero-width \
                 glyph advances; the §6.2 width-reflow seam cannot be witnessed here. \
                 Re-run on a host with system fonts.",
                single.line_count(),
                wrapped.line_count(),
            );
            return;
        }

        // ── Drive the canonical scenario through the REAL widget path.
        //    `Text` with no typography override takes the same
        //    `from_simple_string(text, FONT_SIZE, BLACK)` shaping path as
        //    the ground-truth engine, so absent the §6.2 MeasureFunc the
        //    height it reports is the single-line height.
        let widget = || text(TEXT).font_size(FONT_SIZE).color(BLACK);

        // Narrow width, generous height: the height clamp is a no-op so
        // the only thing that can lower/raise the reported height is the
        // shaping width — the exact §6.2 reflow seam.
        let constraints = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: NARROW_WIDTH,
                height: 10_000.0,
            },
        };

        let measured = openapp_widgets_testkit::Solve::new(constraints).size(widget);

        // CANONICAL ASSERTION (§6.2): a Text whose intrinsic width
        // exceeds the narrow constraint must report the REFLOWED
        // (wrapped) height — what the same text wraps to at NARROW_WIDTH
        // — not the single-line height.
        //
        // HEAD (unwired): `Text::layout` shaped at f32::INFINITY then
        // only clamped the width, so `measured.height == single_height`.
        // This assertion FAILS today → RED ship-gate.
        //
        // AFTER migration: the §6.2 MeasureFunc re-shapes at
        // NARROW_WIDTH so `measured.height == wrapped_height` → GREEN.
        assert!(
            (measured.height - wrapped_height).abs() < 1.0,
            "SEAM-GATE #5 (ARCH §6.2 Text-as-MeasureFunc) — Text::layout under a \
             narrow width constraint ({NARROW_WIDTH}px) must report the REFLOWED \
             (wrapped) height = {wrapped_height} (what TextLayoutEngine::layout(text, \
             style, {NARROW_WIDTH}) reports), NOT the single-line height = \
             {single_height}. Got measured.height = {measured} — this equals the \
             single-line height, proving Text::layout shaped at f32::INFINITY and only \
             clamped the width (text.rs:489-510 / from_simple_string at \
             paragraph.rs:180) instead of registering the §6.2 Taffy MeasureFunc that \
             re-shapes at the constrained width. RED until the migration wires \
             compute_layout_with_measure + a measure closure calling \
             TextLayoutEngine::layout(text, style, available.width) \
             (measure_intrinsic_min/max_width at openapp-text/src/layout.rs:178-198 \
             have zero production callers today).",
            measured = measured.height,
        );

        // Guard the inequality direction explicitly: the wrapped height
        // must be strictly TALLER than the single-line height (proven by
        // the ground-truth gate above). A regression that collapsed both
        // to the single-line value would make the primary assertion above
        // pass against the wrong target only if wrapped_height happened to
        // equal single_height — which `reflow_is_observable` already
        // excludes. This second assertion documents the load-bearing
        // direction for future readers.
        assert!(
            wrapped_height > single_height,
            "SEAM-GATE #5 invariant — ground-truth wrapped height ({wrapped_height}) \
             must exceed single-line height ({single_height}); the reflow-observable \
             guard above should have guaranteed this.",
        );
    });
}
