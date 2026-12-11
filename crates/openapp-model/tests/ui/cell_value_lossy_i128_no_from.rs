//! MTB/cell_value fixture — a LOSSY integer (`i128`) must fail to convert (DD-C).
//!
//! `i128` exceeds `i64`'s range, so converting it into `CellValue::Int` would
//! silently truncate. This crate DELIBERATELY provides no `From<i128> for
//! CellValue` (DD-C, module doc lines 20-29), so `1i128.into()` is a compile
//! error — not silent data loss. The shipped `u64` fixture pins only 1/3 of the
//! DD-C family; this fixture closes the `i128` third, killing an "add a silently-
//! truncating `From<i128>`" mutant — the exact irreversible footgun DD-C forbids.

use openapp_model::CellValue;

fn main() {
    let _: CellValue = 1i128.into();
}
