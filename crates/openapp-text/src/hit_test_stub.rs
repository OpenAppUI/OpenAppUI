//! `not(feature = "skia")` compile-parity stub for the free-function
//! paragraph hit-test (wasm compile-parity sweep — see
//! `docs/WEB_PORT.md`).

use crate::paragraph::LaidOutParagraph;
use openapp_geo::space::{Local, Point as SpacePoint};
type Point = SpacePoint<Local>;

/// Stub twin of the real `hit_test_paragraph`: with no shaped glyph
/// geometry every point resolves to byte offset 0 (total, panic-free —
/// mirroring the real function's clamped-total contract, not its
/// geometry).
/// ```compile_fail
/// use openapp_geo::space::{Window, Point};
/// fn window_is_not_paragraph_local(paragraph: &openapp_text::LaidOutParagraph) {
///     openapp_text::hit_test_paragraph(paragraph, Point::<Window>::new(3.0, 4.0));
/// }
/// ```
pub fn hit_test_paragraph(laid_out: &LaidOutParagraph, local_point: Point) -> usize {
    let _ = (laid_out, local_point);
    0
}

/// Stub twin of the real `hit_test_paragraph_placed`: byte
/// 0, Downstream.
pub fn hit_test_paragraph_placed(
    laid_out: &LaidOutParagraph,
    local_point: Point,
) -> (usize, crate::caret::Affinity) {
    (
        hit_test_paragraph(laid_out, local_point),
        crate::caret::Affinity::Downstream,
    )
}
