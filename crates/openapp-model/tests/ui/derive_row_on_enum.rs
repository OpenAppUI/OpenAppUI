//! W-21.3 (compile-FAIL fixture) — `#[derive(ModelRow)]` on an enum is rejected with
//! the DD-F input-shape guard's `compile_error!`.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive.rs`. A `ModelRow` needs named
//! fields to derive column labels; an enum has none, so the derive emits
//! `compile_error!("#[derive(ModelRow)] requires a struct with named fields")`
//! captured in the `.stderr` snapshot. RED if the derive ICEs (panics the
//! compiler) or silently emits nothing.

use openapp_model::ModelRow;

#[derive(ModelRow)]
enum E {
    A,
    B,
}

fn main() {}
