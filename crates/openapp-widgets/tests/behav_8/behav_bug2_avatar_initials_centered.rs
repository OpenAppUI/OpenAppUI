//! CARD B (support-desk framework fixes) — Avatar initials-fallback
//! centering witness.
//!
//! # Defect
//!
//! `Avatar::paint` placed the initials paragraph with a HARDCODED
//! `self.size * 0.25` inset on both axes instead of centering off the
//! measured paragraph metrics:
//!
//! ```ignore
//! let origin = Point::new (
//!      bounds.origin.x + self.size * 0.25,
//!      bounds.origin.y + self.size * 0.25,
//! );
//! ```
//!
//! For 2-char initials (e.g. "MC" for "Maya Chen") at font =
//! `size * 0.4`, the shaped width exceeds `size * 0.5`, so the fixed
//! `0.25` inset shoves the glyphs top-right (the visible "up-and-right"
//! symptom). The paragraph is already laid out, and
//! `Paragraph::intrinsic_size()` reports its width/height — the SAME
//! metric `tab_panel` centers its header labels with
//! (`tab_panel.rs`: `(header_rect.size.height - intr.height) * 0.5`).
//!
//! # Witness
//!
//! Capture the `draw_paragraph(origin)` call for the initials fallback
//! via a `MockPainter` (the `PaintCall::DrawParagraph` variant records
//! `origin` + the paragraph's `intrinsic_size()` at draw-time), then
//! assert the paragraph's geometric CENTER lands on the avatar's center
//! within ~1px on BOTH axes. Deterministic-origin assertion = the
//! machine gate; the framedump `dump_png` LOOK is the human gate.
//!
//! At the pre-fix HEAD the `0.25` inset misses center (the 160px "MC"
//! arm is off by several px horizontally) → RED. Post-fix (center off
//! the measured intrinsic size) → GREEN. AP#18: reverting the
//! production centering to the `0.25` inset re-reddens the 160px arms.

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::avatar;

/// Render `avatar(name).size(size)` (no image → initials fallback) into
/// a `MockPainter` at the given `bounds` and return the recorded draw: its
/// origin, its advance size, and the INK box the paragraph reports (w3-06 —
/// initials are a graphic, so what the eye centres is the ink, not the
/// leading-inflated advance box).
///
/// Panics if the avatar drew zero or more than one paragraph (the
/// initials fallback draws exactly one).
fn capture_initials_draw(
    name: &str,
    size: f32,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> (
    openapp_geo::space::Point<openapp_geo::space::Committed>,
    Size,
    openapp_geo::space::Rect<openapp_geo::space::Local>,
) {
    let mut painter = MockPainter::new();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    // No `.image(..)` → the paint body takes the deterministic-color +
    // initials fallback branch and emits exactly one `draw_paragraph`.
    let av = avatar(name.to_string()).size(size);
    av.paint(&mut ctx, bounds);
    drop(ctx);

    let records = &painter.paragraph_records;
    assert_eq!(
        records.len(),
        1,
        "initials fallback for {name:?} must draw exactly one paragraph; got {}",
        records.len()
    );
    let r = &records[0];
    (r.origin, r.intrinsic_size, r.ink_bounds)
}

/// Assert the drawn initials paragraph is centered within `tol` px of the
/// avatar's center on BOTH axes.
fn assert_centered(name: &str, size: f32, tol: f32) {
    // Non-zero bounds origin — a fix that centers only in local
    // `size`-space (forgetting `bounds.origin`) would still fail here.
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(12.0, 34.0),
        size: Size {
            width: size,
            height: size,
        },
    };
    let (origin, intr, ink) = capture_initials_draw(name, size, bounds);

    // A non-empty shaped paragraph reports a positive intrinsic size;
    // guard against a degenerate (zero-metric) shape making the center
    // assertion vacuously pass.
    assert!(
        intr.width > 0.0 && intr.height > 0.0,
        "shaped initials for {name:?} @ {size}px must have non-zero \
         intrinsic size; got {intr:?}"
    );

    // w3-06 RE-POINT (not a weakening): the same "the glyphs sit on the
    // avatar's centre" claim, measured on the INK the avatar paints — the box
    // this widget now places (`TextBox::Ink`). Reverting the production
    // centring to the advance box re-REDs these arms.
    let glyph_center_x = origin.x + ink.origin.x + ink.size.width * 0.5;
    let glyph_center_y = origin.y + ink.origin.y + ink.size.height * 0.5;
    let avatar_center_x = bounds.origin.x + size * 0.5;
    let avatar_center_y = bounds.origin.y + size * 0.5;

    let dx = (glyph_center_x - avatar_center_x).abs();
    let dy = (glyph_center_y - avatar_center_y).abs();

    assert!(
        dx <= tol,
        "initials {name:?} @ {size}px NOT horizontally centered: \
         glyph center x={glyph_center_x:.3}, avatar center x={avatar_center_x:.3}, \
         |dx|={dx:.3} > tol={tol} (origin={origin:?}, intrinsic={intr:?})"
    );
    assert!(
        dy <= tol,
        "initials {name:?} @ {size}px NOT vertically centered: \
         glyph center y={glyph_center_y:.3}, avatar center y={avatar_center_y:.3}, \
         |dy|={dy:.3} > tol={tol} (origin={origin:?}, intrinsic={intr:?})"
    );
}

/// PRIMARY WITNESS — the exact card fixture: `avatar("Maya Chen").size(160)`
/// → "MC". At font 64px the shaped "MC" width exceeds `size * 0.5`, so the
/// pre-fix `0.25` inset pushes the glyphs right (and up). RED at HEAD.
#[test]
fn maya_chen_mc_initials_centered_at_160() {
    assert_centered("Maya Chen", 160.0, 1.0);
}

/// 1-char arm — `avatar("Alice").size(160)` → "A". A single narrow glyph
/// at the `0.25` inset lands LEFT-of-center (the error flips sign vs the
/// wide 2-char case), so a fixed-inset heuristic cannot satisfy both. RED
/// at HEAD.
#[test]
fn single_char_a_initials_centered_at_160() {
    assert_centered("Alice", 160.0, 1.0);
}

/// Small-size arm — `avatar("Maya Chen").size(24)` → "MC" at the 10px font
/// floor. Proves the measured-metrics centering holds at the low end where
/// the font-size clamp (`(size * 0.4).max(10.0)`) applies.
#[test]
fn maya_chen_mc_initials_centered_at_24() {
    assert_centered("Maya Chen", 24.0, 1.0);
}
