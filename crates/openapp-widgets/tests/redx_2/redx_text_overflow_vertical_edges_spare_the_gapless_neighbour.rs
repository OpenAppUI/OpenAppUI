//! **The vertical twin of the FINDING-3 ink-overhang fix must NOT exist.**
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! `Text` declares the ink it paints OUTSIDE its committed bounds via
//! [`openapp_widget::Widget::paint_overflow`] so a content change under
//! engaged partial repaint can ERASE the escaped ink instead of
//! fossilizing it (the sibling witness
//! `redx_text_ink_overhang_fossil_partial_vs_full`).
//!
//! That declaration was originally ONE SCALAR applied to all four edges:
//! `1.0 + trim`. But the outset is not free. It is exactly the band
//! partial repaint re-CLEARS, and `paint_subtree`'s `skip_self` is
//! intersection-based, so EVERY clean widget the band touches is dragged
//! back into the repaint. Labels stack GAPLESSLY — a `column()` with no
//! spacing, a list row, a form field under its caption — so the neighbour's
//! first row sits 0 logical px below the label's box, and a blanket `1.0`
//! on `top`/`bottom` put it inside the damage of every text change.
//!
//! The observed consequence (the defect this file pins): in
//! `phase1_counter_e2e`, a click that changes ONLY the count label repainted
//! the untouched `Button` below it — 3 `widget::paint` spans per frame where
//! partial repaint should produce 2. Pixels stayed correct (the neighbour
//! repainted over the band it had just been cleared out of), so goldens were
//! silent: this is an OVER-INVALIDATION regression, invisible to every pixel
//! oracle, and the only thing standing between it and the whole framework is
//! this declaration.
//!
//! The honest model is PER EDGE:
//!   - HORIZONTAL: a glyph's ink box is not its ADVANCE box (negative LSB,
//!     italic overhang), and the AA fragment lands up to a device pixel past
//!     the line box — including at an INTEGER edge, where the damage device
//!     snap is the identity and cannot cover it. So `left`/`right` keep the
//!     `1.0` spill outset.
//!   - VERTICAL: the paragraph's height IS the font's ascent + descent +
//!     leading band, so a non-trimmed line's ink is inside the box
//!     top-to-bottom by construction. The ONE vertical escape is the optical
//!     `.text_box_trim()` band (cap→baseline), whose descender genuinely
//!     hangs below — and THAT is declared, per edge, from the trim insets.
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid immunity
//! ════════════════════════════════════════════════════════════════════
//!
//! The cheap way to green [`plain_text_declares_no_vertical_ink_overflow`]
//! is to return `Insets::ZERO` and delete the fossil fix. Two live controls
//! forbid it:
//!   - [`plain_text_still_declares_the_horizontal_glyph_spill`] — the
//!     horizontal outset must SURVIVE;
//!   - [`trimmed_text_declares_the_descender_it_hangs_below_its_box`] — the
//!     optical-trim label must STILL declare its vertical hang, so the
//!     vertical zero is a statement about non-trimmed text, not a blanket
//!     surrender of the vertical axis.
//!
//! And [`a_gapless_neighbour_is_outside_a_plain_labels_damage`] pins the
//! CONSEQUENCE rather than the constant: it runs the runtime's own
//! contribution arithmetic (`bounds ⊕ paint_overflow`) over a real
//! `column()`-style gapless stack and asserts the neighbour's rect does not
//! intersect it — the exact predicate `skip_self` evaluates. A future edge
//! value that is merely SMALL but non-zero still trips it.

#![deny(unsafe_code)]

use openapp_geo::{BoxConstraints, Insets, Rect, Size};
use openapp_widget::{Styled, Widget};
use openapp_widgets::text;

use super::common::{paint_into_mock, solved_size};

/// Wide enough that the fixture label lays out on ONE line.
const WIDE: BoxConstraints = BoxConstraints {
    min: Size {
        width: 0.0,
        height: 0.0,
    },
    max: Size {
        width: 320.0,
        height: 200.0,
    },
};

/// `Rect::intersects` is strict `<`, and it is the SSOT predicate
/// `paint_subtree`'s `skip_self` filter evaluates against the damage bbox.
/// Mirror the runtime's per-edge inflate (`Runtime::inflate_by_overflow`)
/// so this witness pins the COMPOSED geometry, not a constant.
fn inflate(rect: Rect, o: Insets) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            rect.origin.x - o.left.max(0.0),
            rect.origin.y - o.top.max(0.0),
        ),
        size: Size {
            width: rect.size.width + o.left.max(0.0) + o.right.max(0.0),
            height: rect.size.height + o.top.max(0.0) + o.bottom.max(0.0),
        },
    }
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=blanket-vertical-paint-overflow-over-invalidates-the-gapless-neighbour
/// A plain (non-trimmed) label inks NOTHING above or below its box, so it
/// must declare NOTHING there — anything else damages its neighbour.
#[test]
fn plain_text_declares_no_vertical_ink_overflow() {
    let label = text("Increment");
    let o = Widget::paint_overflow(&label);
    assert_eq!(
        (o.top, o.bottom),
        (0.0, 0.0),
        "a non-trimmed Text inks within its ascent+descent band, so a NON-ZERO \
         top/bottom paint_overflow only re-clears the gapless neighbour's first \
         row and forces it to repaint on every text change (the \
         phase1_counter_e2e 3-spans-per-frame regression). Got {o:?}"
    );
}

/// Live control #1 — the FINDING-3 horizontal fix must survive.
#[test]
fn plain_text_still_declares_the_horizontal_glyph_spill() {
    let label = text("/Users/w");
    let o = Widget::paint_overflow(&label);
    assert!(
        o.left > 0.0 && o.right > 0.0,
        "a glyph's ink box is not its advance box (a leading `/`'s AA fragment \
         lands one device column left of an INTEGER left edge, where the damage \
         device-snap is the identity), so the horizontal outset must stay \
         declared or the fossil returns. Got {o:?}"
    );
}

/// Live control #2 — the vertical zero is about NON-TRIMMED text. An
/// optical-trim label really does hang its descender below the box, and that
/// hang must still reach the damage set.
#[test]
fn trimmed_text_declares_the_descender_it_hangs_below_its_box() {
    let label_build = || text("Ay").font_size(28.0).text_box_trim();
    let label = label_build();
    // The trim insets are read off the CACHED paragraph, so the label must
    // have laid out + painted once (the paint-once-first contract; before
    // that the cache is empty and the honest answer is 0.0 because the first
    // frame is a full repaint).
    let size = solved_size(WIDE, label_build);
    let _ = paint_into_mock(
        &label,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size,
        },
    );
    let o = Widget::paint_overflow(&label);
    assert!(
        o.bottom > 0.0,
        "a `.text_box_trim()` label's box is the cap→baseline band, so the `y` \
         descender inks BELOW it; dropping the per-edge trim term re-fossilizes \
         that ink under partial repaint \
         (redx_text_ink_overhang_fossil_partial_vs_full). Got {o:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=blanket-vertical-paint-overflow-over-invalidates-the-gapless-neighbour
/// The CONSEQUENCE, in the runtime's own arithmetic: a label's damage
/// contribution must not reach the widget stacked flush beneath it.
#[test]
fn a_gapless_neighbour_is_outside_a_plain_labels_damage() {
    let label_build = || text("299");
    let label = label_build();
    let size = solved_size(WIDE, label_build);
    let label_bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size,
    };
    // A `column()` with no spacing places the next child flush at the
    // label's bottom edge — the shape `phase1_counter_e2e` mounts.
    let neighbour = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, size.height),
        size: Size {
            width: size.width,
            height: 28.0,
        },
    };
    // Non-vacuity: the fixture really IS gapless, so the assertion below is
    // about the outset and not about an accidental gap.
    assert_eq!(
        neighbour.origin.y,
        label_bounds.origin.y + label_bounds.size.height,
        "non-vacuity: the neighbour must sit FLUSH under the label for this \
         witness to say anything"
    );
    let damage = inflate(label_bounds, Widget::paint_overflow(&label));
    assert!(
        !neighbour.intersects(damage),
        "the label's damage contribution {damage:?} reaches into the gapless \
         neighbour {neighbour:?}, so `paint_subtree`'s intersection-based \
         skip_self repaints that CLEAN widget on every text change — partial \
         repaint silently disengaged for the most common layout there is, with \
         no pixel oracle able to see it"
    );
}
