//! REGRESSION witness — segmented_control-2: the leading-icon width
//! reservation in `intrinsic_size()` must give EVERY segment, after the
//! uniform paint-time split, enough room for the worst-case icon block at
//! the REAL paint-time font size.
//!
//! # Defect (pre-fix) — two coupled bugs
//!
//!  1. **Smearing.** `intrinsic_size()` added `icon_reservation *
//!     icon_segments` to the TOTAL control width, but `paint()` distributes
//!     width UNIFORMLY (`seg_width = bounds.size.width / count`, no variable
//!     rects). So the per-icon reservation was split `M/N` across ALL
//!     segments: an icon segment received only `icon_reservation * M / N`
//!     of the `icon_reservation` it needs. A 2-segment control with one
//!     icon segment had intrinsic `80*2 + 17 = 177`, so `seg_width = 88.5`
//!     — the centered `icon_box + gap + label` block could overflow its
//!     cell and the leading glyph spilled LEFT past the segment edge,
//!     violating the "reserve, do not overlap" invariant the code claims.
//!
//!  2. **Constant mismatch.** The reservation used `button_icon_box(13.0)`
//!     but `paint()` sizes the real glyph from
//!     `button_icon_box(ctx.theme.font_size)`, and the default
//!     `ComputedStyle.font_size` / `Theme.font_size_body` is `14.0`
//!     (computed.rs:111). Even an all-icon row under-reserved by exactly
//!     1px/segment.
//!
//! # Band-aid-immune observable (no Skia metrics)
//!
//! Lay the control out through its GENUINE production `Renderable::layout`
//! at a generous loose constraint (which returns `c.constrain(intrinsic_
//! size())` = the IntrinsicLeaf width the connected solve reads), then
//! drive the production `paint()` at exactly that intrinsic width and read
//! each segment's cell via `segment_rect_for_test(idx)`. The contract: at
//! intrinsic width, EVERY segment's cell width must clear the worst-case
//! icon block base `80 + button_icon_box(14.0) + ICON_LABEL_GAP = 80 + 14 +
//! 4 = 98`. Pre-fix a 2-segment / 1-icon control gave 88.5 < 98 (RED);
//! post-fix every cell is `(80 + 18) = 98 >= 98` (GREEN).
//!
//! `button_icon_box(14.0)` and `ICON_LABEL_GAP` are `pub(crate)`, so this
//! external test inlines their values (`14.0` and `4.0`) — they are the
//! frozen design constants the production paint loop resolves.
//!
//! # AP#18 REVERT-REPLAY
//!
//! Reverting `intrinsic_size()` to the smeared `icon_reservation *
//! icon_segments` total (or the `button_icon_box(13.0)` constant) re-REDs:
//! the per-segment cell at intrinsic width drops below `98`. Do NOT delete,
//! `#[ignore]`, weaken, or invert these assertions.
//!
//! Run (single named target only — never the whole-crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_p62_segmented_control_icon_intrinsic_width
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Icon as IconResource};
use openapp_signals::Signal;
use openapp_widgets::{segmented_control, SegmentedControl};

// ── Singleton main-thread worker (signal thread-affinity, P1.1) ───────

use openapp_widgets_testkit::on_main;

// The frozen design constants the production paint loop resolves at the
// default theme: `button_icon_box(font_size=14.0) = font_size.max(2.0) =
// 14.0` and `ICON_LABEL_GAP = 4.0` (both `pub(crate)` in `button.rs`).
const ICON_BOX_AT_DEFAULT_FONT: f32 = 14.0;
const ICON_LABEL_GAP: f32 = 4.0;
const SEGMENT_BASE: f32 = 80.0;

// A solid white rect SVG masked to RED — a valid `Icon` resource.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

/// Lay the control out through its GENUINE production `Renderable::layout`
/// at a generous loose constraint → returns the intrinsic (IntrinsicLeaf)
/// size the connected solve assigns.
fn production_intrinsic_size(ctrl: impl FnOnce() -> SegmentedControl<u8>) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints::loose(Size {
        width: 100_000.0,
        height: 100_000.0,
    }))
    .size(ctrl)
}

/// Keep the canonical fixture alive through both paint and geometry readback.
fn paint_at(
    ctrl: &mut SegmentedControl<u8>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_widgets_testkit::FixtureGeometry {
    let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
    geometry.prepare(ctrl, bounds);
    let _paint = geometry.paint_into_mock(ctrl);
    geometry
}

/// The minimum cell width every segment must clear at intrinsic width so a
/// worst-case `icon_box + gap + label` block never overflows its uniform
/// cell. The block base (icon_box + gap) plus the segment's own label
/// allowance (`SEGMENT_BASE`).
fn min_required_cell_width() -> f32 {
    SEGMENT_BASE + ICON_BOX_AT_DEFAULT_FONT + ICON_LABEL_GAP // 98.0
}

// ─────────────────────────────────────────────────────────────────────────
// (1) Mixed icon/text row: the icon segment's cell at intrinsic width must
//     clear the worst-case icon block — the smearing defect under-sized it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn icon_segment_cell_clears_icon_block_at_intrinsic_width() {
    on_main(|| {
        // 2-segment control, one icon segment + one text-only sibling.
        let selected: Signal<u8> = Signal::new(0);
        let ctrl_build = || {
            segmented_control(selected.clone())
                .segment_with_icon(0u8, red_icon(), "Documents")
                .segment(1u8, "Documents")
        };
        let mut ctrl = ctrl_build();

        let intrinsic = production_intrinsic_size(ctrl_build);
        // Paint at exactly the intrinsic width — the worst case the layout
        // can assign (the connected solve reads this same IntrinsicLeaf).
        let _geometry = paint_at(
            &mut ctrl,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: intrinsic,
            },
        );

        let min = min_required_cell_width();
        let seg0 = ctrl
            .segment_rect_for_test(0)
            .expect("segment 0 canonical rect remains published");
        let seg1 = ctrl
            .segment_rect_for_test(1)
            .expect("segment 1 canonical rect remains published");

        // The icon segment's cell must clear the worst-case icon block.
        assert!(
            seg0.size.width + 1e-3 >= min,
            "segmented_control-2: at the control's intrinsic width \
             ({iw}), the ICON segment's cell ({w0}) must be >= {min} so its \
             centered `icon_box + gap + label` block does not overflow and the \
             leading glyph never spills left of the segment edge. Pre-fix the \
             icon reservation was smeared across all segments \
             (icon_reservation * M smeared over N cells) AND used \
             button_icon_box(13.0), so a 2-seg/1-icon row gave 88.5 < 98. \
             AP#18: revert intrinsic_size() → this RE-REDs.",
            iw = intrinsic.width,
            w0 = seg0.size.width,
            min = min,
        );
        // Every other segment must clear it too (uniform distribution).
        assert!(
            seg1.size.width + 1e-3 >= min,
            "segmented_control-2: every segment cell ({w1}) must clear {min} \
             at intrinsic width (the reservation is per-segment, not smeared)",
            w1 = seg1.size.width,
            min = min,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Constant-alignment + over-reservation arithmetic: a single-icon row's
//     intrinsic width must be sized so EVERY uniform cell clears the block —
//     pins both the 13.0→14.0 fix and the smear→per-segment fix as a closed
//     numeric contract independent of the paint readback.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn intrinsic_width_reserves_per_segment_for_any_icon() {
    on_main(|| {
        // One icon segment among three text segments — the worst smearing
        // case (M=1, N=3): pre-fix only 1/3 of the reservation reached the
        // icon segment.
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = || {
            segmented_control(selected.clone())
                .segment_with_icon(0u8, red_icon(), "A")
                .segment(1u8, "B")
                .segment(2u8, "C")
        };

        let intrinsic = production_intrinsic_size(ctrl);
        let count = 3.0_f32;
        let per_cell = intrinsic.width / count;
        let min = min_required_cell_width();

        assert!(
            per_cell + 1e-3 >= min,
            "segmented_control-2: with ANY icon segment, intrinsic_size().width \
             ({iw}) divided by the segment count ({count}) = {per_cell} must be \
             >= {min}. Pre-fix the reservation `(button_icon_box(13.0)+4)*M` was \
             added to the TOTAL and split M/N across N cells: for M=1,N=3 the \
             icon cell got 80 + 17/3 ≈ 85.7 < 98. AP#18: revert intrinsic_size() \
             (smear total / 13.0 constant) → this RE-REDs.",
            iw = intrinsic.width,
            count = count as u32,
            per_cell = per_cell,
            min = min,
        );

        // Constant fix specifically: a single all-icon segment must reserve
        // the 14.0 icon box, not 13.0. intrinsic for 1 icon segment =
        // 80 + button_icon_box(14)+4 = 98 (not 80 + 13 + 4 = 97).
        let sel1: Signal<u8> = Signal::new(0);
        let one = || segmented_control(sel1.clone()).segment_with_icon(0u8, red_icon(), "X");
        let one_intrinsic = production_intrinsic_size(one);
        assert!(
            (one_intrinsic.width - (SEGMENT_BASE + ICON_BOX_AT_DEFAULT_FONT + ICON_LABEL_GAP))
                .abs()
                < 1e-3,
            "segmented_control-2: a single icon segment must reserve \
             button_icon_box(14.0)=14 (matching the paint-time font size), not \
             13 — intrinsic width = {iw}, expected {exp} (80 + 14 + 4). Pre-fix \
             the hard-coded button_icon_box(13.0) gave 97 (1px short).",
            iw = one_intrinsic.width,
            exp = SEGMENT_BASE + ICON_BOX_AT_DEFAULT_FONT + ICON_LABEL_GAP,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) Text-only control is UNCHANGED (no reservation regression): a control
//     with no icon segments keeps the bare 80px/segment intrinsic.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn text_only_control_keeps_base_intrinsic() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = || {
            segmented_control(selected.clone())
                .segment(0u8, "All")
                .segment(1u8, "Active")
                .segment(2u8, "Done")
        };

        let intrinsic = production_intrinsic_size(ctrl);
        assert!(
            (intrinsic.width - SEGMENT_BASE * 3.0).abs() < 1e-3,
            "a text-only control reserves NO icon space — intrinsic width = {iw}, \
             expected {exp} (80 * 3). The icon reservation must be byte-identical \
             to the pre-icon-sweep text-only width when no segment has an icon.",
            iw = intrinsic.width,
            exp = SEGMENT_BASE * 3.0,
        );
    });
}
