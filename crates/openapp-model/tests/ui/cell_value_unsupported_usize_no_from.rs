//! MTB/cell_value fixture — `usize` has no `From<…> for CellValue` (DD-B / DD-C).
//!
//! `usize` is platform-width: on a 64-bit target it aliases `u64`'s DD-C footgun
//! (it can exceed `i64`'s positive range, so a `From<usize>` would silently
//! truncate), and its width is target-dependent regardless. `CellValue`'s
//! explicit per-type `From` set (DD-B) deliberately omits it, so `1usize.into()`
//! is a compile error. The shipped unsupported fixture probes only a local
//! `struct`; this closes the std-type enumeration for a width-lossy primitive,
//! killing an "accidental `From<usize>`" mutant.

use openapp_model::CellValue;

fn main() {
    let _: CellValue = 1usize.into();
}
