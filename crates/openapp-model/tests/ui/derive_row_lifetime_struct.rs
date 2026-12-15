//! mtb/derive (compile-FAIL fixture) — a borrowing (lifetime-parametric) struct
//! cannot `#[derive(ModelRow)]` because `ModelRow: 'static` (`row.rs:55`) rejects the
//! non-`'static` lifetime.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive_gaps.rs`. The derive
//! threads the struct's generics (incl. lifetimes) through `impl #impl_generics
//! ModelRow for #struct_ident #ty_generics`, so it ATTEMPTS `impl<'a> ModelRow for
//! Ref<'a>`. But `ModelRow: 'static` requires `Ref<'a>: 'static`, which forces
//! `'a: 'static`; a struct borrowing a non-static `&'a str` therefore fails to
//! satisfy the bound (the borrow "does not outlive the static lifetime"). The
//! docs claim generics are threaded — this fixture pins the boundary: generics
//! are threaded, but the `'static` row contract still rejects a borrowing row.
//!
//! KILLS: a mutant that drops `#ty_generics` / `#where_clause` from the emitted
//! `impl` would change the SHAPE of this lifetime error (the captured `.stderr`
//! would diverge), so the snapshot pins that the generics ARE threaded into the
//! `impl` header.

use openapp_model::ModelRow;

#[derive(ModelRow)]
struct Ref<'a> {
    x: &'a str,
}

fn main() {}
