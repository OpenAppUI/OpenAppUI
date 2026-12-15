//! W-21.3 family (compile-FAIL fixture) — `#[derive(ModelRow)]` on a TUPLE struct is
//! rejected by the DD-F input-shape guard.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive.rs`. A tuple struct has
//! unnamed fields → no column labels, so the derive emits the same DD-F
//! `compile_error!("#[derive(ModelRow)] requires a struct with named fields")`. This
//! pins that the guard covers the unnamed-fields case, not just enums.

use openapp_model::ModelRow;

#[derive(ModelRow)]
struct Bad(String, u32);

fn main() {}
