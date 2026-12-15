//! mtb/derive (compile-FAIL fixture) — a generic `#[derive(ModelRow)]` struct whose
//! where-clause supplies the WRONG bound (`T: Into<CellValue>` instead of
//! `CellValue: From<T>`) FAILS to build.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive_gaps.rs`. The emitted
//! cell body is `CellValue::from(self.a.clone())` — `CellValue::from(..)`, NOT
//! `self.a.clone().into()` (PLAN §148). The blanket `impl<T, U: From<T>> Into<U>
//! for T` means a user `T: Into<CellValue>` bound does NOT give the compiler a
//! `CellValue: From<T>` it can *name* at the call site (the implication only
//! goes `From` ⇒ `Into`, not the reverse for an arbitrary generic `T`). So this
//! struct fails with E0277 `the trait bound CellValue: From<T> is not
//! satisfied`. The captured `.stderr` is the band-aid-immune proof that the
//! emitted conversion is `CellValue::from` and that swapping it for `.into()`
//! would flip WHICH bound compiles.
//!
//! KILLS: swapping the emitted `CellValue::from(..)` for `Clone::clone(..).into()`
//! (the `Into::into` form) — that mutant would make THIS wrong-bound struct
//! compile, so `compile_fail` would unexpectedly PASS (trybuild reports it).

use openapp_model::{CellValue, ModelRow};

#[derive(ModelRow)]
struct Pair<T>
where
    T: Clone + 'static + Into<CellValue>,
{
    a: T,
    b: T,
}

fn main() {}
