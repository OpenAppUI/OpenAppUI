//! **P4.13 probe T6 — Text::paint measure/paint shaping-width divergence
//! (INTENDED RED).**
//!
//! SEAM (re-derived on this worktree @ phase4.13-tests):
//!
//! - `Text::layout` (`crates/openapp-widgets/src/text.rs:525`) routes
//!   sizing through `ctx.measure_text`, whose closure shapes at the
//!   *constrained* width — `engine.layout(&content, &style,
//!   width.unwrap_or(f32::INFINITY))` (text.rs:552) — so a Text reflows
//!   (wraps, grows in height) to the Taffy-resolved width.
//! - `Text::paint` (`text.rs:558`) calls `with_cached_paragraph` →
//!   `build_paragraph` (`text.rs:400`), which on the typography-override
//!   path shapes **single-line at `f32::INFINITY`** — literally
//!   `TextLayoutEngine::new().layout(content, &style, f32::INFINITY)`
//!   (text.rs:411). The constrained width that `layout` reflowed at is
//!   never forwarded to paint.
//!
//! DIVERGENCE: measure reflows at width W → a multi-line box (height =
//! N line-heights); paint shapes the SAME text single-line at INFINITY
//! → a one-line box (height = 1 line-height). Measure and paint do NOT
//! shape the same way. The painted glyph block is one tall line where
//! the laid-out box is several short lines — the latent measure/paint
//! width-divergence the card calls out (and the geometric root of the
//! "full glyph block paints over the shrunk pitch" amplifier).
//!
//! WITNESS MECHANISM (band-aid-immune downstream observable): a
//! recording `MockPainter` captures the `intrinsic_size()` of the
//! `Arc<dyn Paragraph>` that `Text::paint` actually hands to the
//! painter (via the default `draw_paragraph_cached` → `draw_paragraph`
//! delegation, which records `paragraph.intrinsic_size()`). We assert
//! the **painted** paragraph's height is consistent with the laid-out
//! (measured) box height. Because paint shapes single-line@INFINITY,
//! the painted height stays one line while the measured box is
//! multi-line → the assertion FAILS at a measured Size height (NOT a
//! compile/setup error). That RED is the correct witness.
//!
//! CORRECT (post-fix) behavior: `Text::paint` shapes at the same
//! constrained width `measure` used, so the painted paragraph wraps to
//! the same multi-line height as the laid-out box → assertion GREEN.
//!
//! HARD-RULE compliance: TEST-ONLY (no production change); asserts a
//! REAL measured-Size observable (not a return-value/trace/source
//! proxy); fails downstream at the height comparison, not at setup.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Painter, Paragraph};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle as TextEngineStyle};
use openapp_widget::WidgetArena;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Long single-paragraph content with many wrap opportunities (spaces)
/// so that at a narrow constrained width Taffy/Skia reflows it into
/// several visual lines.
const CONTENT: &str =
    "The quick brown fox jumps over the lazy dog while the sphinx of black quartz judges my vow";

const FONT_SIZE: f32 = 16.0;
/// A constraint width far narrower than the single-line max-content
/// width of `CONTENT` at `FONT_SIZE`, so measure must wrap into many
/// lines (height ≫ one line).
const CONSTRAINT_W: f32 = 120.0;
/// Generous height so the height constraint never clamps the reflowed
/// (taller) measured box — we want the divergence to be width-driven.
const CONSTRAINT_H: f32 = 4000.0;

/// Recompute the engine `TextStyle` the way `Text::layout_text_style`
/// does for a typography-override widget (Bold weight here), so the
/// oracle below shapes identically to the production measure/paint
/// builders. Mirrors `text.rs:382` / `build_text_style` for the
/// resolved (font_size, color, weight) tuple.
fn oracle_style(theme: &ComputedStyle) -> TextEngineStyle {
    // The widget under test sets .font_size + .font_weight(Bold); that
    // makes `has_typography_override()` true, so both measure and paint
    // build a full `TextEngineStyle`. We reconstruct the *plain*-ish
    // style (system family, resolved size, theme color, Bold weight) to
    // probe magnitudes; exact metric parity is not required — the
    // witness compares the production measured box vs. the production
    // painted paragraph, both of which the runtime itself produces.
    let _ = theme;
    TextEngineStyle::plain(FONT_SIZE, Color::rgba(0, 0, 0, 255))
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=defect-witness (INTENDED RED);
// mechanism=Text::paint shapes single-line@INFINITY (text.rs:411) while
// Text::layout reflows at the constrained width (text.rs:552) — the
// painted paragraph's intrinsic height is one line where the laid-out
// box is multi-line. Band-aid-immune observable: the recorded painted
// paragraph's intrinsic_size().height vs the measured box height.
#[test]
fn text_paint_shapes_at_same_constrained_width_as_measure() {
    on_main(|| {
        // A typography-override Text (Bold) → both measure and paint
        // take the `TextEngineStyle` path (NOT the from_simple_string
        // fast path), so the seam under test is exercised.
        let widget_build = || {
            text(CONTENT)
                .font_size(FONT_SIZE)
                .font_weight(openapp_style::FontWeight::Bold)
        };
        let widget = widget_build();

        let theme_fixture =
            openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
        let theme = theme_fixture.computed_style().clone();

        // ── 1. LAYOUT at the narrow constraint → the *measured* box. ──
        let measured: Size = {
            openapp_widgets_testkit::Solve::new(BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: CONSTRAINT_W,
                    height: CONSTRAINT_H,
                },
            })
            .theme(&theme)
            .size(widget_build)
        };

        // ── 2. ORACLE sanity: confirm the constrained width genuinely
        //       wraps this content into MORE THAN ONE line, i.e. the
        //       measured box is taller than a single line. This proves
        //       the divergence is *reachable* with these inputs (NOT a
        //       precondition assertion masquerading as the witness —
        //       the real witness is the painted-height compare below).
        let engine = TextLayoutEngine::new();
        let style = oracle_style(&theme);
        let single_line = engine.layout(
            CONTENT,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let wrapped = engine.layout(
            CONTENT,
            &style,
            CONSTRAINT_W,
            openapp_geo::LayoutDirection::Ltr,
        );
        let single_h = single_line.intrinsic_size().height;
        let wrapped_h = wrapped.intrinsic_size().height;
        let single_lines = single_line.line_count();
        let wrapped_lines = wrapped.line_count();
        assert!(
            wrapped_lines > single_lines && wrapped_h > single_h * 1.5,
            "PROBE PRECONDITION (reachability, not the witness): the \
             oracle must wrap CONTENT@{CONSTRAINT_W}px into more lines \
             than single-line@INFINITY. Got single_line={single_lines} \
             lines (h={single_h}), wrapped={wrapped_lines} lines \
             (h={wrapped_h}). If this fires, widen CONTENT or narrow \
             CONSTRAINT_W — the divergence is not yet reachable.",
        );
        // The measured box (production layout) must itself be the tall,
        // wrapped box — height comparable to the oracle's wrapped run,
        // not the single-line run. (Sanity that `measure_text` reflowed.)
        assert!(
            measured.height > single_h * 1.5,
            "PROBE PRECONDITION: production Text::layout must report the \
             *reflowed* (multi-line) height at the narrow constraint. \
             Got measured.height={} but single-line height is {single_h}. \
             If equal, measure_text did not reflow — investigate \
             text.rs:552 before reading the witness.",
            measured.height,
        );

        // ── 3. PAINT with a recording painter → capture the paragraph
        //       Text::paint actually shapes & hands to the painter. ──
        let mut painter = MockPainter::new();
        let arena = WidgetArena::new();
        let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: measured,
        };
        {
            let mut ctx = theme_fixture.clone().scale_factor(1.0).context(
                &mut painter as &mut dyn Painter,
                widget_id,
                &arena,
            );
            let _geometry_owner =
                prepared_body_fixture::paint(&widget, &mut ctx, bounds, bounds.size);
        }

        // Pull the single DrawParagraph the painter recorded. The
        // MockPainter's default `draw_paragraph_cached` delegates to
        // `draw_paragraph`, which records `paragraph.intrinsic_size()`
        // of the *painted* paragraph.
        let painted_size: Size = painter
            .calls
            .iter()
            .find_map(|c| c.paragraph_intrinsic_size())
            .expect(
                "Text::paint must emit exactly one draw_paragraph(_cached) \
                 call — the recording painter captured none.",
            );

        // ── 4. THE WITNESS (band-aid-immune downstream observable). ──
        // If measure and paint shape the SAME way, the painted
        // paragraph reflows to the same multi-line height as the
        // measured/laid-out box. Allow a modest tolerance for
        // metric/rounding slack, but a single-line paint (≈ one line
        // height) cannot satisfy it when the box is multi-line.
        let tolerance = single_h.max(2.0); // ~one line of slack
        assert!(
            (painted_size.height - measured.height).abs() <= tolerance,
            "P4.13 T6 WITNESS (INTENDED RED until Text::paint shapes at \
             the constrained width): the PAINTED paragraph's height \
             ({painted}) must match the laid-out box height ({box_h}) — \
             i.e. paint must reflow at the SAME constrained width \
             ({CONSTRAINT_W}px) that measure used. Instead paint shapes \
             single-line@INFINITY (text.rs:411), so the painted block is \
             ~one line ({painted}) while the box is multi-line ({box_h}). \
             single-line oracle height = {single_h}, wrapped oracle \
             height = {wrapped_h}. The full single-line glyph block \
             paints over the shrunk/wrapped pitch.",
            painted = painted_size.height,
            box_h = measured.height,
        );
    });
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
