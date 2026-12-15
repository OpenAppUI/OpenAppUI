//! MTB/cell_value fixture — `char` has no `From<…> for CellValue` (DD-B).
//!
//! `CellValue` has an EXPLICIT per-type `From` set (DD-B), not a blanket
//! `impl<T: Display> From<T>`. `char` is a common std type a derive user might
//! field, yet it is intentionally unconvertible (it would have to pick a
//! Text-vs-Int semantics — out of scope for v0.1). The shipped unsupported
//! fixture probes only a LOCAL `struct NotConvertible`; this fixture proves a
//! common foreign std type is also rejected, killing an "accidental `From<char>`"
//! / blanket-impl wrong-fix that a local struct alone cannot enumerate.

use openapp_model::CellValue;

fn main() {
    let _: CellValue = 'x'.into();
}
