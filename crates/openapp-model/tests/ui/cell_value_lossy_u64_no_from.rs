//! W-22.3 fixture — a LOSSY integer (`u64`) must fail to convert (DD-C).
//!
//! `u64` exceeds `i64`'s positive range, so converting it into `CellValue::Int`
//! would silently truncate. This card DELIBERATELY provides no `From<u64> for
//! CellValue` (DD-C), so `1u64.into()` is a compile error — not silent data loss.
//! `i128`/`u128` are rejected for the same reason.

use openapp_model::CellValue;

fn main() {
    let _: CellValue = 1u64.into();
}
