//! W-22.3 fixture — a type with no `From<…> for CellValue` must fail to convert.
//!
//! This mirrors what the p5m-21 derive emits for an unsupported field type
//! (`field.into()`). Because `CellValue` has an EXPLICIT per-type `From` set
//! (DD-B), `NotConvertible` has no `From<…> for CellValue` in scope, so `.into()`
//! is a structural compile error — the band-aid-immune proof cells are typed.

use openapp_model::CellValue;

struct NotConvertible;

fn main() {
    let _: CellValue = NotConvertible.into();
}
