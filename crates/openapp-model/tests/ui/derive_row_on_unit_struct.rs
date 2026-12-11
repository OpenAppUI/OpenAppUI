//! mtb/derive (W-21.3 family, compile-FAIL fixture) — `#[derive(ModelRow)]` on a
//! UNIT struct is rejected by the DD-F input-shape guard.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive_gaps.rs`. A unit struct
//! (`struct Unit;`) has no fields → no column labels, so it hits the
//! `Fields::Unnamed(_) | Fields::Unit` rejection arm
//! (`openapp-model-derive/src/lib.rs:77`) and emits the DD-F
//! `compile_error!("#[derive(ModelRow)] requires a struct with named fields")`.
//! Before this fixture, only the tuple-struct (`Fields::Unnamed`) half of that
//! `|`-pattern was tested; this exercises the `Fields::Unit` half.
//!
//! KILLS: narrowing `Fields::Unnamed(_) | Fields::Unit` to drop `Fields::Unit`
//! (a unit struct would then fall through to the `Fields::Named` path and ICE /
//! emit a malformed enum instead of the clean error).

use openapp_model::ModelRow;

#[derive(ModelRow)]
struct Unit;

fn main() {}
