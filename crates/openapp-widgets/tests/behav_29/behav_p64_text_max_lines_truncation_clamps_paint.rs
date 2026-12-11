//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-14-text-paragraph-layout.
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md §1 (docs/WIDGETS.md:84-85, :101-102) specifies the `Text`
//! paragraph builders `max_lines(usize)` + `truncation(TruncationMode)`:
//!
//! ```rust,ignore
//! text("…long…")
//!     .max_lines(2)
//!     .truncation(TruncationMode::Ellipsis)
//! ```
//!
//! A long string laid out into a narrow box with `max_lines(2)` MUST clamp
//! the laid-out paragraph to AT MOST 2 visible lines (and, with
//! `TruncationMode::Ellipsis`, append an ellipsis on the truncated last
//! line). The DOWNSTREAM OBSERVABLE is the **height of the paragraph
//! `Text::paint` actually shapes and hands to the painter**: a 2-line clamp
//! produces a ~2-line-tall paragraph, materially shorter than the unclamped
//! N-line wrap of the same long string at the same narrow width.
//! `MockPainter` captures `paragraph.intrinsic_size()` whose height is
//! Skia's `fHeight` — the CLAMPED visible height once `set_max_lines` applies.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! - `crates/openapp-widgets/src/text.rs` has NO `fn max_lines` / `fn
//!   truncation` builder and the `Text` struct carries no such field
//!   (struct fields end at `measure_memo`, text.rs:~163; builders end at
//!   `font_family`, text.rs:~358). `Text::build_paragraph` (text.rs:~620)
//!   calls `TextLayoutEngine::new().layout(content, &style, paint_width)`
//!   with NO line cap.
//! - `crates/openapp-text/src/layout.rs` `build_skia_paragraph`
//!   (layout.rs:458) constructs a `ParagraphStyle` and never calls
//!   `set_max_lines` / `set_ellipsis` (the skia-safe 0.93.1
//!   `ParagraphStyle::set_max_lines` / `set_ellipsis` knobs at
//!   paragraph_style.rs:251/262 are available but unused — see the comment
//!   at layout.rs:124 which already notes only `set_max_lines` exists).
//! - `TruncationMode` does not exist anywhere in `crates/openapp-widgets/src`
//!   (only named in the `spec_red_widgets-catalog-controls_1.rs` C11 guard).
//!
//! So today `Text` with `.max_lines(2)` does NOT COMPILE (no such builder).
//! This witness FAILS TO COMPILE until the builders land — a RED for the
//! right reason: the production API is absent. Once p64-14 adds the builders
//! + threads `set_max_lines`/`set_ellipsis` into `build_skia_paragraph`,
//! this compiles and the height clamp assertion passes.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-14-text-paragraph-layout:
//!   * add `Text::max_lines(usize)` + `Text::truncation(TruncationMode)`
//!     builders + struct fields + `TruncationMode` enum (export from both
//!     widgets `lib.rs` and the umbrella prelude);
//!   * thread the cap into `Text::build_paragraph` → engine `layout` →
//!     `build_skia_paragraph` `ParagraphStyle::set_max_lines(Some(n))` +
//!     (for `Ellipsis`) `set_ellipsis("…")`;
//!   * add the new params to the widget-side cache fingerprint
//!     (`with_cached_paragraph`).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `set_max_lines` thread in `build_skia_paragraph` re-RED's
//! this: the painted paragraph re-expands to the full N-line wrap and the
//! `capped_h <= two_line_ceiling` assertion fails again.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::Styled;
use openapp_widgets::{text, TruncationMode}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::{on_main, paint_into_mock};

/// A long, soft-wrappable string: many short words so it wraps into MANY
/// lines at a narrow width (so a 2-line clamp is a large, unambiguous height
/// reduction).
const LONG: &str = "alpha bravo charlie delta echo foxtrot golf hotel india \
juliet kilo lima mike november oscar papa quebec romeo sierra tango uniform \
victor whiskey xray yankee zulu one two three four five six seven eight nine";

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

/// Drive `Text::paint` through a `MockPainter` and return the painted
/// paragraph's intrinsic-size HEIGHT (the band-aid-immune observable).
fn painted_height(widget: &openapp_widgets::Text, b: Rect) -> f32 {
    let mock = paint_into_mock(widget, b);
    mock.calls
        .iter()
        .find_map(|c| c.paragraph_intrinsic_size())
        .expect("Text::paint must emit exactly one draw_paragraph(_cached) call")
        .height
}

#[test]
fn p64_text_max_lines_two_with_ellipsis_clamps_painted_height() {
    on_main(|| {
        // Baseline: the SAME long text at the SAME narrow width with NO line
        // cap wraps into many lines → a tall paragraph.
        let uncapped = text(LONG).font_size(FONT);
        let uncapped_h = painted_height(&uncapped, bounds(BOX_W, 4000.0));

        // The clamped widget: max 2 lines, ellipsis on truncation.
        let capped = text(LONG)
            .font_size(FONT)
            .max_lines(2)
            .truncation(TruncationMode::Ellipsis);
        let capped_h = painted_height(&capped, bounds(BOX_W, 4000.0));

        // Establish the gap is real: LONG genuinely wraps to well more than
        // 2 lines at BOX_W (so the clamp is observable, not vacuous).
        let single = text("alpha").font_size(FONT);
        let one_line_h = painted_height(&single, bounds(4000.0, 4000.0));
        assert!(
            uncapped_h > one_line_h * 4.0,
            "harness sanity: LONG must wrap to many (>4) lines at {BOX_W}px so \
             a 2-line clamp is a real reduction; got uncapped_h={uncapped_h}, \
             one_line_h={one_line_h}"
        );

        // THE WITNESS (band-aid-immune): the painted clamped paragraph is at
        // most ~2 lines tall — far shorter than the uncapped N-line wrap. A
        // 3-line ceiling (2 content lines + generous metric slack) cannot be
        // satisfied by the uncapped many-line paragraph.
        let two_line_ceiling = one_line_h * 3.0;
        assert!(
            capped_h <= two_line_ceiling,
            "P64 WITNESS (INTENDED RED until p64-14 threads \
             ParagraphStyle::set_max_lines into build_skia_paragraph): a \
             max_lines(2) Text must paint a paragraph clamped to ~2 lines \
             (height <= {two_line_ceiling}), but the painted height was \
             {capped_h} — the uncapped wrap is {uncapped_h} (one line \
             ~{one_line_h}). The cap is being dropped at the engine layout \
             site."
        );
    });
}
