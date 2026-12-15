//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-14-text-paragraph-layout.
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md §1 (docs/WIDGETS.md:82) specifies `Text::line_height(f32)`:
//!
//! ```rust,ignore
//! pub fn line_height(self, h: f32) -> Self;   // Phase 2 (openapp-text shaping engine)
//! ```
//!
//! `line_height(h)` sets the inter-line spacing multiplier (the CSS
//! `line-height` analogue / Skia's `TextStyle::set_height` + height-override).
//! For a MULTI-LINE paragraph, doubling the line-height multiplier MUST make
//! the laid-out paragraph materially TALLER (more vertical space between
//! lines). The DOWNSTREAM OBSERVABLE is the height of the paragraph
//! `Text::paint` shapes and hands to the painter (`MockPainter` captures
//! `paragraph.intrinsic_size()` = Skia `fHeight`).
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! - `crates/openapp-widgets/src/text.rs` has NO `fn line_height` builder
//!   and no line-height field on `Text`. `build_paragraph` (text.rs:~620)
//!   feeds a 7-field `TextStyle` (text.rs `build_text_style` /
//!   `plain_fallback_style`) that has NO line-height member
//!   (`crates/openapp-text/src/style.rs` `TextStyle` is the 7-field struct:
//!   font_size/color/font_family/weight/style/align/direction/decoration —
//!   no `height`/`line_height`).
//! - `crates/openapp-text/src/layout.rs` `build_skia_paragraph` (layout.rs:458)
//!   never calls `TextStyle::set_height` / `set_height_override` (the
//!   skia-safe 0.93.1 knobs at text_style.rs:496/510 are available but unused).
//!
//! So today `.line_height(2.0)` does NOT COMPILE (no such builder) — a RED
//! for the right reason: the production API is absent.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-14-text-paragraph-layout:
//!   * add `Text::line_height(f32)` builder + struct field;
//!   * thread the multiplier into `build_paragraph` → engine `layout` →
//!     `build_skia_paragraph` (`SkTextStyle::set_height(mult)` +
//!     `set_height_override(true)`); add to the cache fingerprint.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `set_height` thread re-RED's this: tall and default
//! line-height paragraphs collapse to the same height and `tall_h >
//! normal_h * 1.4` fails.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::{on_main, paint_into_mock};

/// Multi-word string so it wraps to several lines at BOX_W (inter-line
/// spacing only changes the height when there are >= 2 lines).
const MULTI: &str = "alpha bravo charlie delta echo foxtrot golf hotel india \
juliet kilo lima mike november oscar papa";
const BOX_W: f32 = 90.0;
const FONT: f32 = 14.0;

fn bounds(w: f32, h: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn painted_height(widget: &openapp_widgets::Text) -> f32 {
    let mock = paint_into_mock(widget, bounds(BOX_W, 4000.0));
    mock.calls
        .iter()
        .find_map(|c| c.paragraph_intrinsic_size())
        .expect("Text::paint must emit exactly one draw_paragraph(_cached) call")
        .height
}

#[test]
fn p64_text_line_height_2x_makes_multiline_paragraph_taller() {
    on_main(|| {
        // Default line-height (1.0 / inherited) baseline.
        let normal = text(MULTI).font_size(FONT);
        let normal_h = painted_height(&normal);

        // Doubled inter-line spacing.
        let tall = text(MULTI).font_size(FONT).line_height(2.0);
        let tall_h = painted_height(&tall);

        // Sanity: MULTI genuinely wraps to >= 2 lines at BOX_W (single-line
        // text would not respond to a line-height multiplier).
        let single_mock = paint_into_mock(&text("alpha").font_size(FONT), bounds(BOX_W, 4000.0));
        let single_h = single_mock
            .calls
            .iter()
            .find_map(|c| c.paragraph_intrinsic_size())
            .expect("single-line draw")
            .height;
        assert!(
            normal_h > single_h * 1.5,
            "harness sanity: MULTI must wrap to >= 2 lines at {BOX_W}px so a \
             line-height change is observable; got normal_h={normal_h}, \
             single_h={single_h}"
        );

        // THE WITNESS: doubling the line-height multiplier makes a multi-line
        // paragraph materially taller. A 1.4x floor is well below the ~2x the
        // multiplier produces on >=2 lines, yet far above metric noise.
        assert!(
            tall_h > normal_h * 1.4,
            "P64 WITNESS (INTENDED RED until p64-14 threads \
             TextStyle::set_height into build_skia_paragraph): line_height(2.0) \
             must make the multi-line paragraph materially taller (> {} ), but \
             tall_h={tall_h} vs normal_h={normal_h} — the line-height \
             multiplier is being dropped before Skia shaping.",
            normal_h * 1.4
        );
    });
}
