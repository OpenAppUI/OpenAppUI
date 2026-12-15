//! W-21.2 (compile-FAIL fixture) — `#[derive(ModelRow)]` on a struct with an
//! UNSUPPORTED field type fails the build with the documented bound error.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_derive.rs`. `Blob` has no
//! `From<Blob> for CellValue` (the `CellValue` `From` set is explicit + per-type,
//! DD-B), so the derive's emitted `CellValue::from(self.blob.clone())` is a
//! structural compile error — the band-aid-immune proof derived cells are TYPED,
//! not stringly/`Any`. RED under the wrong-fix of emitting a `Debug`/`Any`
//! fallback for every field type (then this would unexpectedly compile and
//! `compile_fail` fails).

use openapp_model::ModelRow;

/// A type with NO `From<…> for CellValue` and no `Display`/`ToString`.
#[derive(Clone)]
struct Blob;

#[derive(ModelRow)]
struct Bad {
    blob: Blob,
}

fn main() {}
