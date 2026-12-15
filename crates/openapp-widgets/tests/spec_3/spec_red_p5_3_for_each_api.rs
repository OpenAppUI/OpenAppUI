//! INTENTIONAL RED — source-presence witness for the Phase 5.3 `for_each` reactive-list API.
//!
//! EXPECTED TO FAIL until phase5.3 p5-3 Phase-2 for_each card.
//!
//! ## Gap
//! `for_each` is a GREENFIELD primitive that does not exist yet. Per the plan
//! (`docs/build/phase5.3-ReactiveSubtree/PLAN.md` §1.1, Phase 2 / §8 witness #6),
//! `crates/openapp-widget/src/reactive.rs` (a NEW module — the file is ABSENT on `main`
//! today) must expose:
//!
//! ```ignore
//! pub fn for_each<T, I, K, W>(
//!     items: impl Fn() -> I + 'static,        // reactive read of the collection
//!     key:   impl Fn(&T) -> K + 'static,      // per-item identity
//!     view:  impl Fn(&T) -> W + 'static,      // per-item subtree; &T to match item_template
//! ) -> ForEach<K>
//! where I: IntoIterator<Item = T>, K: Eq + std::hash::Hash + Clone + 'static, W: Widget + 'static;
//! ```
//!
//! …and that symbol must be re-exported from the umbrella prelude
//! (`crates/openapp/src/lib.rs`, `pub mod prelude { ... }` at ~:1251), so app code reaches it
//! via `use openapp::prelude::*;` alone (PLAN §1.1 "re-exported by the umbrella prelude";
//! Phase 2 builds the public fn + re-export).
//!
//! ## Why this is a SOURCE-PRESENCE witness (not behavioral)
//! The API is ABSENT, so a behavioral RED cannot compile (there is no `for_each` to call, no
//! `reactive` module, no `ForEach` type). The repo's established idiom for an absent-but-specified
//! API (`crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`,
//! `spec_red_runtime_scale_factor.rs`) is a SOURCE-PRESENCE guard: read the owning crate source
//! via `std::fs::read_to_string`, strip comments, and assert the FULL spec'd signature/symbol is
//! present in live code. This file references NO crate symbols (only `std::fs` +
//! `concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget")`), so it COMPILES today and FAILS today at the genuine presence
//! assertion — NOT a compile error, NOT a missing-file panic dressed as the assertion.
//!
//! ## Why it is RED right now
//! `crates/openapp-widget/src/reactive.rs` does not exist (verified absent on `main`). The
//! defensive read returns `None`, and the first assertion fails with a clear "module absent"
//! message — the gap, observed structurally.
//!
//! ## Band-aid immunity
//! Comments (`//` line comments AND `/* */` block comments) are STRIPPED from BOTH source files
//! BEFORE matching, so writing the signature in a doc-comment or a commented-out stub cannot
//! false-GREEN this. The FULL spec'd signature (generics + every param + return type + every
//! where-bound) is pinned in fragments, not a loose substring — a partial or divergent signature
//! stays RED.
//!
//! ## AP#18 revert-replay
//! Once the Phase-2 `for_each` card lands the real `pub fn for_each` in `src/reactive.rs` + the
//! prelude re-export, this witness greens. Deleting (reverting) either the landed `for_each`
//! signature OR its prelude re-export must re-RED this witness — that is the falsifiability
//! contract that proves the symbol is load-bearing, not a string the test happens to match.
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO NOT weaken/invert
//! its assertions. It is an intentional RED acceptance gate on `main`; it flips GREEN ONLY when
//! the real production wiring (the Phase-2 `for_each` card) lands. Its RED status is NOT a CI
//! failure to be "fixed" by editing the test.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md

/// Read a file relative to this crate's manifest dir (crates/openapp-widget).
/// Returns `None` if the file is absent — so an absent NEW module surfaces as a clean
/// presence-assertion failure, NOT an `unwrap` panic dressed up as the assertion.
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!(
        "{}/{}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget"),
        relative_path
    );
    std::fs::read_to_string(&abs).ok()
}

/// Strip `//`-style line comments AND `/* */` block comments from `src` before matching, so a
/// doc-comment / commented-out mention of the spec'd signature can never false-GREEN a guard.
/// Handles nested-free `/* ... */` blocks (Rust block comments do nest, but a single non-nesting
/// scan is sufficient here — we only need to remove commented prose, and any leftover `*/` after a
/// nested open is harmless since it cannot reconstruct the signature tokens we match on).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is robust to
/// formatting / line-wrapping / rustfmt choices in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — `pub fn for_each` lands in crates/openapp-widget/src/reactive.rs
//           with the FULL spec'd signature (PLAN §1.1).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn for_each_public_fn_present_with_full_signature_in_reactive_module() {
    let src = match try_read_relative("src/reactive.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widget/src/reactive.rs is ABSENT — the Phase 5.3 \
             greenfield reactive module has not been created yet. Phase-2 `for_each` card must \
             add it. (PLAN §1.1; INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };

    // Comments stripped BEFORE matching: a doc-comment / commented-out signature cannot green this.
    let norm = normalize_ws(&strip_comments(&src));

    // Function head + generics (the symbol itself).
    assert!(
        norm.contains("pub fn for_each<T, I, K, W>("),
        "PLAN §1.1: src/reactive.rs must declare `pub fn for_each<T, I, K, W>(` (the keyed \
         reactive-list primitive), but no such public fn head is present in live (comment-stripped) \
         code. Found neither the symbol nor its generics."
    );

    // Each parameter, exactly as spec'd (impl-Trait + 'static, &T for key/view per item_template).
    assert!(
        norm.contains("items: impl Fn() -> I + 'static"),
        "PLAN §1.1: for_each's first param must be `items: impl Fn() -> I + 'static` (the reactive \
         read of the collection), but that exact parameter is absent in live code."
    );
    assert!(
        norm.contains("key: impl Fn(&T) -> K + 'static"),
        "PLAN §1.1: for_each's second param must be `key: impl Fn(&T) -> K + 'static` (per-item \
         identity / change-guard), but that exact parameter is absent in live code."
    );
    assert!(
        norm.contains("view: impl Fn(&T) -> W + 'static"),
        "PLAN §1.1: for_each's third param must be `view: impl Fn(&T) -> W + 'static` (per-item \
         subtree; `&T` to match the documented item_template), but that exact parameter is absent \
         in live code."
    );

    // Return type — the keyed node, generic over K (NOT Box<dyn Any>; PLAN §1.1 decision).
    assert!(
        norm.contains(") -> ForEach<K>"),
        "PLAN §1.1: for_each must return `ForEach<K>` (the keyed node, generic over the key type), \
         but the spec'd return type is absent in live code."
    );

    // The full where-clause bounds — the load-bearing trait wall that makes the keyed diff sound:
    // K is Eq+Hash (the change-guard), W is a Widget, I is an iterable of T.
    assert!(
        norm.contains("I: IntoIterator<Item = T>"),
        "PLAN §1.1: for_each's where-clause must bound `I: IntoIterator<Item = T>`, but that bound \
         is absent in live code."
    );
    assert!(
        norm.contains("K: Eq + std::hash::Hash + Clone + 'static"),
        "PLAN §1.1: for_each's where-clause must bound `K: Eq + std::hash::Hash + Clone + 'static` \
         (the keyed change-guard — Eq+Hash for the diff, Clone+'static for the cached key sequence), \
         but that exact bound is absent in live code."
    );
    assert!(
        norm.contains("W: Widget + 'static"),
        "PLAN §1.1: for_each's where-clause must bound `W: Widget + 'static` (each per-item view is \
         a real Widget erased into an arena slot), but that bound is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `for_each` is re-exported from the umbrella prelude
//           (crates/openapp/src/lib.rs, `pub mod prelude`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn for_each_reexported_from_umbrella_prelude() {
    // From crates/openapp-widget the umbrella crate is the sibling crates/openapp.
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected the umbrella crate at crates/openapp/src/lib.rs (sibling of \
             openapp-widget) — re-anchor this witness if the umbrella crate moved. \
             (INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };

    // Comments stripped BEFORE matching, then collapse the whole file to one whitespace-normalized
    // string so a multi-line `pub use crate::{ ... for_each ... };` re-export block matches
    // regardless of where rustfmt wraps the list.
    let norm = normalize_ws(&strip_comments(&src));

    // Precondition: the prelude module itself must still exist (re-anchor, don't silently pass).
    assert!(
        norm.contains("pub mod prelude {"),
        "precondition: crates/openapp/src/lib.rs must still declare `pub mod prelude {{` — if it \
         was renamed/restructured, re-anchor this witness; do NOT delete it."
    );

    // The re-export: `for_each` must be brought into the prelude via a `pub use crate::{ ... }`
    // line. We require BOTH the prelude-side `pub use crate::` route AND the `for_each` token in
    // live (comment-stripped) code. The Phase-2 card adds it; absent today => RED.
    let prelude_reexports_for_each = norm.contains("pub use crate::{")
        && norm.split("pub use crate::{").skip(1).any(|seg| {
            // Look only inside the brace list (up to the closing `};`) of each re-export block.
            let list = seg.split("};").next().unwrap_or(seg);
            // Match `for_each` as a whole item (comma/space/brace bounded), not a substring of
            // some longer identifier like `for_each_window`.
            list.split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == "for_each")
        });

    assert!(
        prelude_reexports_for_each,
        "PLAN §1.1: the umbrella prelude (crates/openapp/src/lib.rs, `pub mod prelude`) must \
         re-export `for_each` via a `pub use crate::{{ ... for_each ... }};` line so app code reaches \
         it through `use openapp::prelude::*;` alone — but `for_each` is NOT re-exported from the \
         prelude in live (comment-stripped) code. (Phase-2 for_each card; AP#18: deleting this \
         re-export must re-RED this guard. INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
    );
}
