//! mtb/derive (W-21.3 family, compile-FAIL fixture) — `#[derive(ModelRow)]` on a
//! UNION is rejected by the DD-F input-shape guard.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive_gaps.rs`. A union has no
//! named-column semantics for a table row, so the `expand` match's
//! `Data::Enum(_) | Data::Union(_)` arm (`openapp-model-derive/src/lib.rs:84`)
//! emits the DD-F `compile_error!("#[derive(ModelRow)] requires a struct with named
//! fields")`. Only the enum + tuple-struct halves of DD-F were tested before;
//! this fixture exercises the `Data::Union(_)` half.
//!
//! KILLS: removing the `Data::Union(_)` from the rejection arm (the macro would
//! then fall through / ICE on a union instead of emitting the clean error), and
//! changing the `compile_error!` message (the captured `.stderr` would diverge).

use openapp_model::ModelRow;

#[derive(ModelRow)]
union U {
    a: u32,
    b: f32,
}

fn main() {}
