//! **`text(..).text_box_trim()` — optical text-box trim wiring.**
//!
//! Proves the widget-side wiring of the opt-in cap-alphabetic trim (the metric
//! itself — that the trimmed box centers on the cap band — is oracled by
//! `openapp-text`'s `text_box_trim_insets_center_the_box_on_the_cap_band`):
//!
//! * **layout** ([`Renderable::layout`]) reports a SHORTER box when trimmed —
//!   the reported height drops by the trim insets so a `row().align(Center)`
//!   reserves the cap-band box, not the leading-inflated line box.
//! * **paint** ([`Renderable::paint`]) shifts the drawn paragraph UP by exactly
//!   the trimmed TOP, so the caps land flush with the shortened box top.
//! * the **default** (no `.text_box_trim()`) path is byte-identical — the paint
//!   origin is `bounds.origin` verbatim.
//!
//! Host-portability: a font-less CI host shapes `cap == 0` → the metric reports
//! no trim, so the STRICT shrink/shift checks are gated behind "the text has a
//! real shaped box". The always-on invariants (default origin unchanged; trim
//! never grows the box or pushes ink DOWN) still assert on every host.
//!
//! AP#18 (on a font-present host):
//! * revert the paint offset (`draw_paragraph_cached(arc, bounds.origin)`) →
//!   `trim_shifts_ink_up` fails (origin no longer above `bounds.origin.y`).
//! * revert the layout `apply_trim` → `trim_shrinks_reported_box` fails
//!   (trimmed height no longer below the untrimmed height).

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, solved_size, MockPainter};
use openapp_geo::{BoxConstraints, Size};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::text;

fn loose() -> BoxConstraints {
    BoxConstraints {
        min: Size::default(),
        max: Size {
            width: 400.0,
            height: 200.0,
        },
    }
}

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(100.0, 50.0),
        size: Size {
            width: 400.0,
            height: 40.0,
        },
    }
}

/// The paragraph draw origin recorded by the mock (there is exactly one for a
/// non-empty single Text).
fn paragraph_origin(mock: &MockPainter) -> Point {
    mock.calls
        .iter()
        .find_map(|c| c.paragraph_origin())
        .expect("Text::paint records exactly one DrawParagraph")
}

/// `true` when the host actually shaped a real font box (dev + font-present
/// CI). Font-less hosts shape a ~zero box; there the metric is a no-op and the
/// strict trim checks are vacuous, so they are skipped.
fn has_real_font_box(h: f32) -> bool {
    h > 1.0
}

#[test]
fn trim_shrinks_reported_box_to_the_cap_band() {
    on_main(|| {
        let plain_h = solved_size(loose(), || text("Feed Ag")).height;
        let trim_h = solved_size(loose(), || text("Feed Ag").text_box_trim()).height;

        // Invariant (every host): trim never GROWS the box.
        assert!(
            trim_h <= plain_h + f32::EPSILON,
            "trimmed height {trim_h} must not exceed untrimmed {plain_h}",
        );

        if has_real_font_box(plain_h) {
            // The descent is always trimmed off the bottom, so the box is
            // STRICTLY shorter — and stays positive (the cap band has height).
            assert!(
                trim_h < plain_h - 0.5,
                "trimmed height {trim_h} must be strictly below untrimmed \
                 {plain_h} (the cap→alphabetic box drops the leading + descent)",
            );
            assert!(trim_h > 0.0, "trimmed box must keep positive height");
        }
    });
}

#[test]
fn trim_shifts_ink_up_by_the_trimmed_top() {
    on_main(|| {
        let b = bounds();
        let plain_origin = paragraph_origin(&paint_into_mock(&text("Feed Ag"), b));
        let trim_origin = paragraph_origin(&paint_into_mock(&text("Feed Ag").text_box_trim(), b));

        // Default path is byte-identical: the paragraph is drawn at the box
        // origin, unshifted.
        assert_eq!(
            plain_origin.y, b.origin.y,
            "a non-trimmed Text must draw at bounds.origin.y verbatim",
        );
        // Invariant (every host): trim never pushes the ink DOWN.
        assert!(
            trim_origin.y <= b.origin.y + f32::EPSILON,
            "trim must not shift ink below the box top",
        );
        // x is never touched by the (vertical) trim.
        assert_eq!(trim_origin.x, plain_origin.x, "trim must not move ink in x");

        if has_real_font_box(solved_size(loose(), || text("Feed Ag")).height) {
            // The caps sit flush with the box top ⇒ the paragraph is drawn
            // ABOVE bounds.origin.y by the trimmed top (the empty
            // ascent-above-caps band).
            assert!(
                trim_origin.y < b.origin.y - 0.25,
                "trimmed ink must be shifted UP (origin.y {} < box top {})",
                trim_origin.y,
                b.origin.y,
            );
        }
    });
}

/// Cross-check the two seams: the upward paint SHIFT (= top inset) must be a
/// STRICT SUBSET of the layout HEIGHT reduction (= top + bottom insets) —
/// because the bottom (descent) inset is always positive. This rules out a
/// degenerate wiring where paint and layout used mismatched insets.
#[test]
fn paint_shift_is_bounded_by_the_layout_shrink() {
    on_main(|| {
        let b = bounds();
        let plain_h = solved_size(loose(), || text("Feed Ag")).height;
        if !has_real_font_box(plain_h) {
            return; // font-less host — nothing to relate.
        }
        let trim_h = solved_size(loose(), || text("Feed Ag").text_box_trim()).height;
        let plain_origin = paragraph_origin(&paint_into_mock(&text("Feed Ag"), b));
        let trim_origin = paragraph_origin(&paint_into_mock(&text("Feed Ag").text_box_trim(), b));

        let paint_shift = plain_origin.y - trim_origin.y; // = top inset
        let layout_shrink = plain_h - trim_h; // = top + bottom insets

        assert!(paint_shift > 0.0, "top inset must be positive");
        assert!(
            paint_shift < layout_shrink - 0.25,
            "the paint shift (top inset = {paint_shift}) must be strictly less \
             than the layout shrink (top+bottom = {layout_shrink}) — the \
             descent (bottom inset) is trimmed too",
        );
    });
}
