//! Free-function selection-rect entry point.
//!
//! One-line forwarder around [`crate::LaidOutParagraph::selection_rects`];
//! provides the module-level entry point.

extern crate alloc;

use alloc::vec::Vec;

use crate::paragraph::LaidOutParagraph;
use openapp_geo::space::{Local, Rect as SpaceRect};
type Rect = SpaceRect<Local>;

/// Compute selection rectangles for a byte range against a laid-out
/// paragraph. Returns one `Rect` per visual line the range spans.
///
/// One-line forwarder around
/// [`LaidOutParagraph::selection_rects`]; provides the module-level
/// entry point.
///
/// # Reachability
///
/// Production callers: the `TextField` and `TextArea`
/// selection-highlight paint impls call this when
/// drawing the highlighted-range overlay.
/// Returned rectangles are paragraph-local, even though the eventual painter
/// consumes Committed rectangles after positioning the paragraph.
/// ```compile_fail
/// use openapp_geo::space::{Committed, Rect};
/// fn already_placed(paragraph: &openapp_text::LaidOutParagraph) -> Vec<Rect<Committed>> {
///     openapp_text::selection_rects(paragraph, 0..1)
/// }
/// ```
pub fn selection_rects(laid_out: &LaidOutParagraph, range: core::ops::Range<usize>) -> Vec<Rect> {
    laid_out.selection_rects(range)
}
