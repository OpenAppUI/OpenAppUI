//! W6 — the documented `BoxConstraints::tight(size)` constructor must exist.
//!
//! SOURCE-PRESENCE guard (matches the two shipped `spec_red_*` files): reads
//! `openapp-geo/src/constraints.rs` and asserts a `fn tight` constructor is
//! present. Compiles today (references only `std::fs`), FAILS today (`tight`
//! is absent — the impl exposes only `constrain` and `loose`), and greens once
//! the constructor is added.
//!
//! WHY DOCUMENTED-BUT-MISSING: `BoxConstraints::tight(viewport)` is named in
//! ARCHITECTURE.md §3.1 (the root's constraints) and in
//! `openapp-widget/src/runtime.rs` doc-comments, but the runtime actually
//! builds the struct literal `BoxConstraints { min: viewport, max: viewport }`.
//! A behavioral call to the nonexistent `BoxConstraints::tight(..)` would not
//! compile, so the gap is asserted at the source level (Author/Verify phases
//! cannot ship a non-compiling test).
//!
//! CLASSIFICATION: RED_NEEDS_WIRING (wire-now candidate — trivial, additive,
//! self-contained to constraints.rs):
//! ```ignore
//! /// Construct tight constraints: `min == max == size` (forces an exact size).
//! #[inline]
//! pub fn tight(size: Size) -> Self { Self { min: size, max: size } }
//! ```
//! NOTE: repointing the `runtime.rs` literal to `tight(viewport)` is OUT OF
//! SCOPE for this area's Wire phase (it edits openapp-widget) — leave it.

use std::fs;

#[test]
fn box_constraints_has_tight_constructor() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/constraints.rs");
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    assert!(
        src.contains("fn tight"),
        "BoxConstraints::tight(size) is documented (ARCH §3.1, \
         openapp-widget/src/runtime.rs doc-comment) but absent from \
         openapp-geo/src/constraints.rs — the impl exposes only `constrain` \
         and `loose`, and the runtime builds the `{{ min: vp, max: vp }}` \
         literal instead. Add `pub fn tight(size: Size) -> Self`."
    );
}
