//! **phase6.4-airtight [TEXT] bug #6 (P1) — measure==paint for paragraph
//! options.** RED-first, band-aid-immune.
//!
//! # The bug (the measure/paint divergence)
//!
//! `Text`'s `max_lines` / `truncation` / `line_height` paragraph options are
//! applied on the PAINT path (`Text::build_paragraph` →
//! `layout_with_paragraph_options(opts)`) but NOT on the MEASURE path:
//! `Renderable::layout` (text.rs) → `memo_routed_measure` (text.rs) →
//! `MeasureMemo::shape_with` (measure_memo.rs) shapes through the
//! default-forward `TextLayoutEngine::layout()` with `ParagraphOptions::
//! default()` — NO cap, NO ellipsis, NO line-height. So Taffy reserves the
//! UNCLAMPED / natural box while paint draws the CLAMPED / re-spaced one:
//!   * `max_lines(2)` reserves the full N-line wrap (~8.5× too tall) but
//!     paints ~2 lines;
//!   * `line_height(2.0)` reserves the 1× natural height but paints 2× and
//!     overflows siblings.
//!
//! # The band-aid-immune observable
//!
//! Drive the measure door (the MEASURE seam, the closure the solve calls at
//! a definite width; heat 3 / U5-1: was `Renderable::layout` via `lay_out_leaf`) and `Text::paint` (the PAINT seam, via `paint_into_mock`,
//! reading the painted `Paragraph::intrinsic_size().height`) at the SAME
//! width. The reserved box height (measure) MUST equal the painted intrinsic
//! height (paint) within one line-height. Both are REAL committed observables
//! — the layout-return `Size` and the MockPainter `DrawParagraph` intrinsic
//! size — neither a source string.
//!
//! # Why RED today
//!
//! The measure path ignores the options, so the measured height is the
//! UNCAPPED / 1×-spaced height while the painted height is CAPPED / 2×-spaced
//! — they diverge by far more than one line-height. A sanity gate first
//! proves the uncapped wrap is >4 lines so the divergence is real.
//!
//! # Greens on
//!
//! Threading `self.paragraph_options()` through `memo_routed_measure` →
//! `MeasureMemo::shape_with` → `layout_with_paragraph_options`, AND folding
//! the options into `MemoKey` so a cap / line-height change is not served
//! stale.
//!
//! # AP#18 revert-replay
//!
//! Reverting the measure-path options thread re-diverges measure from paint;
//! the `(measured - painted).abs() <= one_line` assertions re-fail.
//!
//! DO NOT delete, #[ignore], or weaken this test.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait
use openapp_widgets::{text, TruncationMode};
use proptest::prelude::*;

use common::{on_main, paint_into_mock};

/// A long, soft-wrappable string: many short words so it wraps into MANY
/// lines at a narrow width (so a 2-line clamp / 2× line-height is a large,
/// unambiguous height change).
const LONG: &str = "alpha bravo charlie delta echo foxtrot golf hotel india \
juliet kilo lima mike november oscar papa quebec romeo sierra tango uniform \
victor whiskey xray yankee zulu one two three four five six seven eight nine";

const BOX_W: f32 = 90.0;
const FONT: f32 = 14.0;

fn full_bounds(w: f32, h: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// MEASURE seam: the height the widget's measure door reserves at a definite
/// width `w` — the closure the connected solve calls when Taffy reflows the
/// Text leaf at `w` (heat 3 / U5-1: was `Renderable::layout` through
/// `lay_out_leaf`; the door is now the one measure path).
fn measured_height(widget: &openapp_widgets::Text, w: f32) -> f32 {
    let theme = openapp_style::ComputedStyle::root_default();
    let ctx = openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    let measure = openapp_widget::Widget::measure_context(widget, &ctx)
        .expect("Text declares a measure door");
    measure(openapp_widget::MeasureInput::new(Some(w), None))
        .size
        .height
}

/// PAINT seam: the painted paragraph's intrinsic height at box width `w`.
fn painted_height(widget: &openapp_widgets::Text, w: f32) -> f32 {
    let mock = paint_into_mock(widget, full_bounds(w, 100_000.0));
    mock.calls
        .iter()
        .find_map(|c| c.paragraph_intrinsic_size())
        .expect("Text::paint must emit one draw_paragraph(_cached) call")
        .height
}

/// One-line height baseline at the same font (a single short word laid out
/// wide so it never wraps) — the metric tolerance for "within one line".
fn one_line_height() -> f32 {
    let single = text("alpha").font_size(FONT);
    painted_height(&single, 4000.0)
}

#[test]
fn p64_text_measure_equals_paint_for_max_lines_ellipsis() {
    on_main(|| {
        let one_line = one_line_height();

        // Sanity gate: LONG genuinely wraps to many (>4) lines at BOX_W, so a
        // 2-line cap is a real, large height reduction (non-vacuous).
        let uncapped = text(LONG).font_size(FONT);
        let uncapped_h = painted_height(&uncapped, BOX_W);
        assert!(
            uncapped_h > one_line * 4.0,
            "harness sanity: LONG must wrap to >4 lines at {BOX_W}px; got \
             uncapped_h={uncapped_h}, one_line={one_line}"
        );

        let capped = text(LONG)
            .font_size(FONT)
            .max_lines(2)
            .truncation(TruncationMode::Ellipsis);

        let m = measured_height(&capped, BOX_W);
        let p = painted_height(&capped, BOX_W);

        // THE WITNESS: the reserved box (measure) matches the painted box
        // (paint) within one line-height. Pre-fix the measure path ignores
        // max_lines, so `m` is the full ~10-line wrap while `p` is ~2 lines —
        // a divergence of MANY line-heights.
        assert!(
            (m - p).abs() <= one_line + 0.5,
            "BUG #6 WITNESS (measure must honor max_lines like paint): a \
             max_lines(2) Text measured {m}px but paints {p}px — they must \
             agree within one line ({one_line}px). The measure path is \
             reserving the UNCAPPED wrap (uncapped paint = {uncapped_h}px) \
             while paint draws the 2-line clamp."
        );
    });
}

#[test]
fn p64_text_measure_equals_paint_for_line_height() {
    on_main(|| {
        let one_line = one_line_height();

        let respaced = text(LONG).font_size(FONT).line_height(2.0);

        let m = measured_height(&respaced, BOX_W);
        let p = painted_height(&respaced, BOX_W);

        // Sanity gate: a 2× line-height genuinely makes the painted paragraph
        // materially taller than the natural-spaced wrap (so the divergence is
        // non-vacuous: measure reserves 1× while paint draws 2×).
        let natural = text(LONG).font_size(FONT);
        let natural_p = painted_height(&natural, BOX_W);
        assert!(
            p > natural_p + one_line,
            "harness sanity: line_height(2.0) must paint materially taller \
             than natural spacing; got respaced_p={p}, natural_p={natural_p}"
        );

        // THE WITNESS: measure honors the line-height multiplier exactly as
        // paint does. Pre-fix `m` is the natural (1×) height while `p` is ~2×
        // — a divergence of many line-heights.
        assert!(
            (m - p).abs() <= one_line + 0.5,
            "BUG #6 WITNESS (measure must honor line_height like paint): a \
             line_height(2.0) Text measured {m}px but paints {p}px — they \
             must agree within one line ({one_line}px). The measure path is \
             reserving the 1× natural height while paint draws 2×."
        );
    });
}

// ─── PROPTEST: measure == paint over arbitrary text / width / options ──────

/// A multi-word phrase (3..=10 short words) so a narrow width genuinely wraps.
fn phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        proptest::collection::vec(
            prop::sample::select("abcdefghijklmnopqrstuvwxyz".chars().collect::<Vec<_>>()),
            2..=8usize,
        )
        .prop_map(|cs| cs.into_iter().collect::<String>()),
        3..=10usize,
    )
    .prop_map(|words| words.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// MEASURE-seam height == PAINTED intrinsic height within a one-line
    /// metric tolerance, for ANY text / width / paragraph-option combination.
    /// This is the totality invariant the card names: the two passes shape the
    /// SAME paragraph, so they must report the SAME height.
    #[test]
    fn measure_equals_paint_any_options(
        body in phrase(),
        w in 30.0_f32..400.0,
        cap in prop::option::of(1usize..6),
        ell in any::<bool>(),
        lh in prop::option::of(1.0_f32..3.0),
    ) {
        let (m, p, one_line) = on_main(move || {
            let mut wdg = text(body.clone()).font_size(FONT);
            if let Some(n) = cap {
                wdg = wdg.max_lines(n);
                if ell {
                    wdg = wdg.truncation(TruncationMode::Ellipsis);
                }
            }
            if let Some(h) = lh {
                wdg = wdg.line_height(h);
            }
            let m = measured_height(&wdg, w);
            let p = painted_height(&wdg, w);
            (m, p, one_line_height())
        });
        prop_assert!(
            (m - p).abs() <= one_line + 0.5,
            "measure ({m}) and paint ({p}) heights diverged by more than one \
             line ({one_line}) — the measure path is not honoring the \
             paragraph options the paint path applies"
        );
    }

    /// MAX_LINES CLAMP MONOTONICITY: the painted height is non-decreasing in
    /// the cap `k`, never exceeds the uncapped height, and is >= one line for
    /// k>=1. Run on the PAINT seam (which already honors the cap) so this is
    /// the sibling invariant the fix must not break.
    #[test]
    fn max_lines_clamp_monotone(
        body in phrase(),
        w in 30.0_f32..120.0,
    ) {
        let (heights, uncapped, one_line) = on_main(move || {
            let heights: Vec<f32> = (1..=5usize)
                .map(|k| painted_height(&text(body.clone()).font_size(FONT).max_lines(k), w))
                .collect();
            let uncapped = painted_height(&text(body.clone()).font_size(FONT), w);
            (heights, uncapped, one_line_height())
        });
        // non-decreasing in k
        for win in heights.windows(2) {
            prop_assert!(
                win[1] >= win[0] - 0.5,
                "painted height must be non-decreasing in the line cap: {win:?}"
            );
        }
        // never exceeds uncapped, and >= ~one line for k>=1
        for (i, &h) in heights.iter().enumerate() {
            prop_assert!(
                h <= uncapped + 0.5,
                "capped height {h} (k={}) must not exceed uncapped {uncapped}",
                i + 1
            );
            prop_assert!(
                h >= one_line - 0.5,
                "capped height {h} (k={}) must be >= one line {one_line}",
                i + 1
            );
        }
    }
}
