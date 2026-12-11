// SPEC-RED tests for shard arch-s8-style-tokens (openapp-geo).
//
// These are HARD-RED source-presence guards: they read the owning crate's
// source via CARGO_MANIFEST_DIR and assert that a DOCUMENTED-but-missing
// symbol is present. They COMPILE today (they reference no production symbol,
// only `std::fs`), they FAIL today (the symbol is absent), and they turn GREEN
// once the feature is implemented per docs/ARCHITECTURE.md.

use std::fs;

/// SPEC-RED: `Insets::ZERO` named const — ARCH §8.3 L2620
///
/// ARCHITECTURE.md §8.3 documents `Insets::ZERO` as a named const that is zero
/// on all sides (parallel to the existing `Point::ZERO`). Today `Insets` in
/// crates/openapp-geo/src/insets.rs only derives `Default` and exposes no
/// `pub const ZERO`; call-sites such as cascade.rs use `unwrap_or_default()`
/// instead. This guard fails until a `pub const ZERO` associated const is added
/// to `Insets`.
#[test]
fn insets_has_zero_const_arch_s8_3() {
    let src = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/insets.rs"))
        .expect("openapp-geo: src/insets.rs must be readable");

    // Normalize whitespace so `pub const ZERO :` and `pub const ZERO:` both match.
    let normalized: String = src.split_whitespace().collect::<Vec<_>>().join(" ");

    assert!(
        normalized.contains("pub const ZERO"),
        "ARCH §8.3 L2620: `Insets` must expose a named `pub const ZERO` \
         (zero on all sides), parallel to `Point::ZERO`. None found in \
         src/insets.rs — call-sites still rely on `unwrap_or_default()`."
    );
}
