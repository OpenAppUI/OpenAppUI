//! HARD-RED architecture-conformance guard for the `arch-s6-layout#1`
//! audit chunk — the `BoxConstraints::loose` constructor.
//!
//! SOURCE-PRESENCE check: reads `openapp-geo/src/constraints.rs` and
//! asserts the spec'd `loose` constructor exists. Compiles today, FAILS
//! today (no `loose` constructor — only `constrain`), greens when the
//! constructor is added per ARCHITECTURE.md §6.1.

use std::fs;

// SPEC-RED: BoxConstraints::loose(max) constructor — ARCH §6.1 L1981-1982
//
// ARCHITECTURE.md §6.1 layout example calls:
//     .child(self.title_id, BoxConstraints::loose(c.max))
//     .child(self.body_id,  BoxConstraints::loose(c.max))
// i.e. an associated constructor `BoxConstraints::loose(max)` that builds
// a `{ min: zero, max }` constraint. The shipped `impl BoxConstraints`
// exposes ONLY `constrain`; there is no `loose` constructor, and all
// callers build struct literals `BoxConstraints { min, max }`. A call to
// the nonexistent `BoxConstraints::loose(..)` would not compile, so this
// is asserted at the source level. Greens when `fn loose` is added.
#[test]
fn box_constraints_has_loose_constructor() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/constraints.rs");
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    assert!(
        src.contains("fn loose"),
        "ARCH §6.1 L1981-1982 uses `BoxConstraints::loose(c.max)`; the \
         shipped impl BoxConstraints in openapp-geo/src/constraints.rs has \
         no `loose` constructor (only `constrain`)."
    );
}
