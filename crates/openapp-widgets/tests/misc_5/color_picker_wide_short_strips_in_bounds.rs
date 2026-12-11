//! **CP-2 (P2) regression — the hue/alpha strips + thumbs must stay INSIDE the
//! painted bounds on a wide-short surface.**
//!
//! Before the fix, `paint()` derived `sv_side = bounds.width.min(bounds.height)`
//! for the SV field HEIGHT and then laid the hue strip at `y = sv_bottom + GAP`
//! (alpha a further `GAP + STRIP` below). On any bounds where `width >= height`
//! (a wide/landscape allocation, e.g. a color picker in a fixed-height row),
//! `sv_side == height`, so the strips started at `height + GAP` — entirely
//! BELOW `bounds.height`. A plain leaf gets NO clip from `paint_subtree`, so the
//! strip gradients + thumbs overdrew sibling space.
//!
//! Repro from the ledger: bounds 300×50 → `hue_rect.origin.y == 58`, spanning
//! `[58, 74)`, i.e. `y + height = 74 > bounds.height = 50`.
//!
//! The fix reserves the strip budget from the available height first and caps
//! the SV side to the remainder, so SV + gaps + strips fit within
//! `bounds.height`. This witness paints into a wide-short surface (300×50) with
//! alpha both OFF and ON and asserts the hue/alpha strip rects (the cached hit
//! geometry that also drives the gradient + thumb positions) stay within
//! `bounds.height`.
//!
//! **Band-aid-immune.** It reads the REAL cached `hue_rect_for_test` /
//! `alpha_rect_for_test` populated by the production `paint()` body, not a
//! recomputed proxy. AP#18: reverting the strip-budget subtraction in `paint()`
//! re-REDs these (the strips land at `height + GAP`, below bounds).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_wide_short_strips_in_bounds
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{color_picker, ColorPicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A WIDE-SHORT surface — width > height, and height (50) far below the picker's
// 184px intrinsic, so the constraint legitimately hands paint() a too-short
// bounds (BoxConstraints::constrain contracts DOWN to max).
const WIDE: f32 = 300.0;
const SHORT: f32 = 50.0;

fn prepare_and_paint_wide_short(picker: &ColorPicker) {
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: WIDE,
            height: SHORT,
        },
    };
    openapp_widgets_testkit::refresh_widget_geometry(picker, bounds);
    let _ = paint_into_mock(picker, bounds);
}

#[test]
fn hue_strip_stays_in_bounds_on_wide_short_surface() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker = color_picker(color);
            prepare_and_paint_wide_short(&picker);

            let hue = picker.hue_rect_for_test();
            let hue_bottom = hue.origin.y + hue.size.height;
            assert!(
                hue_bottom <= SHORT + 0.01,
                "CP-2: the hue strip must stay INSIDE the painted bounds on a wide-short surface. \
                 Got hue_rect bottom = {hue_bottom} (origin.y = {}, height = {}) but bounds.height \
                 = {SHORT}. Before the fix the strip landed at y = height + GAP = 58, spanning \
                 [58, 74) — overdrawing siblings.",
                hue.origin.y,
                hue.size.height
            );
            // The SV field must still occupy non-degenerate space (the fix
            // shrinks it, it must not collapse to zero on a height that still
            // exceeds the strip budget of 24px).
            let sv = picker.sv_rect_for_test();
            assert!(
                sv.size.height > 0.0,
                "CP-2: the SV field must keep a positive height after shrinking to fit the strips. \
                 Got sv_rect height = {}.",
                sv.size.height
            );
        });
    });
}

#[test]
fn alpha_strip_stays_in_bounds_on_wide_short_surface() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgba(0x20, 0x80, 0xC0, 0x80));
            let picker = color_picker(color).alpha(true);
            prepare_and_paint_wide_short(&picker);

            let hue = picker.hue_rect_for_test();
            let alpha = picker.alpha_rect_for_test();
            let hue_bottom = hue.origin.y + hue.size.height;
            let alpha_bottom = alpha.origin.y + alpha.size.height;

            assert!(
                hue_bottom <= SHORT + 0.01,
                "CP-2 (alpha on): the hue strip must stay INSIDE bounds. Got hue bottom = \
                 {hue_bottom}, bounds.height = {SHORT}."
            );
            assert!(
                alpha_bottom <= SHORT + 0.01,
                "CP-2 (alpha on): the alpha strip must stay INSIDE bounds. Got alpha bottom = \
                 {alpha_bottom} (origin.y = {}, height = {}), bounds.height = {SHORT}. Before the \
                 fix the alpha strip landed even lower than the hue strip, well below bounds.",
                alpha.origin.y,
                alpha.size.height
            );
        });
    });
}
