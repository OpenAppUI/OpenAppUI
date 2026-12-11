//! P4.13 COVERAGE PROBE [text/measure] — EMPTY-content measure through the
//! PRODUCTION widget measure bridge: `text("").layout(ctx, constraints)`
//! returns a finite, non-negative, clamp-respecting `Size` (no panic, no
//! NaN/Inf, no clamp violation) — the degenerate measure input on the
//! REAL widget path. Intended GREEN (positive-path correctness).
//!
//! SEAM (the full bridge, end to end):
//!   `Text::layout` (text.rs:525) reads `content = self.content.get()`
//!     (here `""`) → builds the engine `TextStyle` via `layout_text_style`
//!     → constructs the `measure` callback (text.rs:550-554) that calls
//!       `TextLayoutEngine::layout("", &style, width.unwrap_or(INFINITY))`
//!       and returns `paragraph.intrinsic_size()`
//!     → `ctx.measure_text(c, measure)` (LayoutCtxExt → openapp-layout
//!       `measure_text`, measure.rs) drives the callback inside a fresh
//!       single-leaf Taffy tree and returns the reflowed `Size` through
//!       `BoxConstraints::constrain` (the clamp).
//!
//! WHY THIS IS A REAL GAP (DEDUP — checked against the whole suite):
//!   * `probe_p413_cov_text_empty_string_shape.rs` exercises the SHAPING
//!     level only — `engine.layout("")` direct, asserting the raw
//!     `intrinsic_size()` / `line_count()` of the Skia paragraph. It does
//!     NOT pass through `Text::layout`, the `measure_text` bridge, the
//!     `BoxConstraints` clamp, or the Taffy single-leaf tree.
//!   * `paragraph::tests::intrinsic_size_for_empty_paragraph_is_zero`
//!     covers `LaidOutParagraph::new_empty()` (the all-zero `None`-skia
//!     constructor), not the engine-shaped empty path and not the widget.
//!   * `probe_p413_cov_text_caret_rect_empty_paragraph_zero_bar_at_origin`
//!     covers the CARET geometry of an empty paragraph, not a measured
//!     `Size` and not the widget measure bridge.
//!   * `probe_p413_text_measure_clamp.rs` (T2) drives `measure_text` with a
//!     SYNTHETIC oracle callback and NON-empty modelled height — it never
//!     constructs a `Text` widget nor shapes real empty content.
//!   * `probe_p413_cov_text_weight_measure_width.rs` drives
//!     `Text::layout` but with NON-empty content (weight delta).
//!   No probe drives EMPTY content through `Text::layout` and asserts the
//!   returned `Size` is finite / non-negative / within the max budget.
//!   This probe closes that gap.
//!
//! ASSERT (meaningful correctness — band-aid-immune, not vacuous):
//!   For `text("").font_size(F).layout(ctx, loose)` returning `Size{w,h}`:
//!     (1) `w` and `h` are FINITE (not NaN, not ±Inf).
//!     (2) `w >= 0` and `h >= 0` (no negative degenerate size).
//!     (3) `w <= max.width` and `h <= max.height` (the bridge HONORS the
//!         `BoxConstraints` clamp — `constrain` is actually applied).
//!     (4) `w` is ~0 (empty content has no glyph advance): a tight upper
//!         bound `w <= 1.0` px. This would FAIL if empty content somehow
//!         shaped to a positive advance — a real correctness regression in
//!         the degenerate path.
//!   Crucially, the call must NOT PANIC — reaching the asserts at all is
//!   itself part of the contract (the degenerate empty input must be
//!   handled, not unwrapped/divided-by-zero somewhere in the bridge).
//!
//!   The width upper-bound (4) is the load-bearing, NON-vacuous assertion:
//!   a clamp test alone could pass trivially for any value <= max, but
//!   pinning `w` to the empty-advance band rejects a spurious positive
//!   width while remaining host-font-robust (it asserts a RANGE, not exact
//!   glyph bytes — per the PIXEL-CAUTION guidance).
//!
//! EXPECTED (correct behavior): finite `w` in `[0, max.width]` with
//!   `w <= 1.0`; finite `h` in `[0, max.height]`; no panic. (At authoring,
//!   empty content shapes to width 0 and a one-line-slot height ~font_size,
//!   well under the generous height budget.)
//!
//! OUTCOME CONTRACT: GREEN if the empty degenerate input is handled
//!   correctly. If it PANICS, or returns NaN/Inf, or a negative size, or a
//!   clamp-violating size, or a non-zero width — that is a NEW bug beyond
//!   the known set: keep the RED honest (do NOT fix production, do NOT
//!   weaken the assertion, do NOT #[ignore]).

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Font size for the empty Text. A normal display size so the (empty)
/// one-line-slot height the engine reserves is a realistic line box.
const FONT_SIZE: f32 = 32.0;

/// Generous, DEFINITE width/height budget — far above anything empty
/// content could ever measure to, so the clamp does not artificially mask
/// a too-large return: any value we observe is the bridge's genuine output,
/// and the `<= max` asserts test that `constrain` is wired, not that it had
/// to truncate.
const MAX_WIDTH: f32 = 10_000.0;
const MAX_HEIGHT: f32 = 10_000.0;

/// Empty content shapes to no glyph advance. Allow a sub-pixel slack to
/// absorb any rounding in the shaper, but keep the band tight enough that a
/// real positive advance (a regression) would trip it.
const EMPTY_WIDTH_EPS: f32 = 1.0;

// P4.13 cov text/measure: empty-content Text::layout returns a finite, non-negative, clamp-respecting Size (no panic)
#[test]
fn empty_content_measure_bridge_returns_finite_in_range_size() {
    on_main(|| {
        // The degenerate input: a Text widget whose resolved content is the
        // empty string. Routed through the SAME production measure bridge as
        // any other Text.
        let empty_widget = || text("").font_size(FONT_SIZE);

        // A loose, DEFINITE constraint. min=0 (no floor), generous max.
        let loose = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: MAX_WIDTH,
                height: MAX_HEIGHT,
            },
        };

        // Drive the REAL widget layout path. A fresh LayoutCtx/TaffyTree —
        // `measure_text` builds its own self-contained single-leaf tree per
        // call. Reaching past this line at all proves "no panic on the
        // degenerate empty input".
        let size = openapp_widgets_testkit::Solve::new(loose).size(empty_widget);

        // (1) FINITE — never NaN / ±Inf. A NaN/Inf would mean the empty
        //     paragraph's metrics leaked an undefined value through the
        //     bridge.
        assert!(
            size.width.is_finite(),
            "empty-content measured width must be finite; got {}",
            size.width
        );
        assert!(
            size.height.is_finite(),
            "empty-content measured height must be finite; got {}",
            size.height
        );

        // (2) NON-NEGATIVE — a measured size is never negative.
        assert!(
            size.width >= 0.0,
            "empty-content measured width must be >= 0; got {}",
            size.width
        );
        assert!(
            size.height >= 0.0,
            "empty-content measured height must be >= 0; got {}",
            size.height
        );

        // (3) CLAMP RESPECTED — the bridge applies `BoxConstraints::constrain`.
        //     The returned size must not exceed the supplied max budget.
        assert!(
            size.width <= MAX_WIDTH,
            "empty-content measured width must respect the max budget \
             {MAX_WIDTH}; got {} (clamp violation)",
            size.width
        );
        assert!(
            size.height <= MAX_HEIGHT,
            "empty-content measured height must respect the max budget \
             {MAX_HEIGHT}; got {} (clamp violation)",
            size.height
        );

        // (4) WIDTH ~ 0 — the load-bearing, non-vacuous correctness pin.
        //     Empty content has no glyph advance, so the measured width must
        //     sit in the empty-advance band. A positive width here would be
        //     a NEW correctness bug in the degenerate path (the bridge
        //     fabricating a non-zero extent for no glyphs).
        assert!(
            size.width <= EMPTY_WIDTH_EPS,
            "empty content has no glyph advance — measured width must be ~0 \
             (<= {EMPTY_WIDTH_EPS}); got {}. A positive width for empty \
             content is a NEW degenerate-path defect.",
            size.width
        );
    });
}
