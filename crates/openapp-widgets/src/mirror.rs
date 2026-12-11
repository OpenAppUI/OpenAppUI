//! Directional text/alignment policy shared by labels and editors.
//! These four helpers choose enum values or scalar leading spacing; they do
//! not transport Point/Rect carriers, paint images, or manufacture frames.
//! Geometry reflection remains on the typed owner/placement APIs.

use openapp_geo::{Alignment, LayoutDirection};

/// **THE resolution of "start" against the window's direction**.
/// A label (every widget's text, `Text`) and a single-line field
/// start at the window's start whatever their content; a multi-line editor's
/// paragraph with a strong character starts at its own start, one with none at
/// the window's. Every placement and alignment of text resolves "start" here:
/// [`align`] for a content-sized label placed in a band, [`text_align`] for a
/// paragraph aligned inside its own box, [`start_offset`] for a single-line
/// field's line — all through [`start_is_left`].
pub(crate) fn start_is_left(direction: LayoutDirection) -> bool {
    !direction.is_rtl()
}

/// An alignment written for a left-to-right window (…Left = the start), as it
/// stands in a window of `direction`: left and right swap in a right-to-left
/// window; top, centre and bottom stay.
pub(crate) fn align(direction: LayoutDirection, written_for_ltr: Alignment) -> Alignment {
    if start_is_left(direction) {
        return written_for_ltr;
    }
    written_for_ltr.mirrored_horizontally()
}

/// The `TextAlign` to hand a paragraph so that `align` lands where the ruling
/// puts it. Skia reads Start / End against the paragraph's OWN base direction
/// (`paragraph_rtl`); the ruling's start is the window's — or, for a
/// multi-line editor's paragraph with a strong character (`keeps_own_start`),
/// the paragraph's own. Start and End swap when the two disagree.
pub(crate) fn text_align(
    direction: LayoutDirection,
    align: openapp_style::TextAlign,
    paragraph_rtl: bool,
    keeps_own_start: bool,
) -> openapp_style::TextAlign {
    let start_left = if keeps_own_start {
        !paragraph_rtl
    } else {
        start_is_left(direction)
    };
    // The paragraph's own start is left when it is not right-to-left.
    if start_left != paragraph_rtl {
        return align;
    }
    openapp_style::__private::TextAlignTable {
        start: openapp_style::TextAlign::End,
        center: openapp_style::TextAlign::Center,
        end: openapp_style::TextAlign::Start,
        justify: openapp_style::TextAlign::Justify,
    }
    .pick(align)
}

/// The room a start-aligned single line leaves BEFORE it (from the box's left
/// edge) when `slack` is left over: none when the start is the left, all of it
/// when the start is the right.
pub(crate) fn start_offset(direction: LayoutDirection, slack: f32) -> f32 {
    if start_is_left(direction) {
        0.0
    } else {
        slack
    }
}
