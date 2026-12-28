//! INTENTIONAL RED — EXPECTED TO FAIL until phase5.3 p5-3 Phase-0 count-accessors card.
//!
//! ## Gap
//! `crates/openapp-signals/src/runtime.rs` — `SignalRuntime` exposes NO
//! reactive-CELL count accessors. Verified absent on the target ref: a grep
//! for `fn signal_count` / `fn computation_count` / `fn derived_count` /
//! `fn effect_count` / `fn scope_count` over `crates/openapp-signals/src/`
//! returns nothing. The graph slotmaps (`g.signals`, `g.computations`,
//! `g.scopes`) are `pub(crate)`, so there is no callable surface that reports
//! live cell cardinality.
//!
//! ## What this witness pins (PLAN §3.4, the HARD Phase-0 prerequisite)
//! `SignalRuntime` must gain five __test-support CELL-count accessors, gated
//! behind `cfg(any(test, feature = "__test-support"))` (the `__test-support`
//! feature already exists — `crates/openapp-signals/Cargo.toml:17`):
//!   pub fn signal_count() -> usize;        // g.signals.len()
//!   pub fn computation_count() -> usize;   // g.computations.len()
//!   pub fn derived_count() -> usize;       // by ComputationKind::Derived
//!   pub fn effect_count() -> usize;        // by ComputationKind::Effect  ← LOAD-BEARING
//!   pub fn scope_count() -> usize;         // g.scopes.len()
//!
//! `effect_count()` is the load-bearing column. The two EXISTING helpers
//! `widget_subscription_count` (runtime.rs:455) and
//! `signal_widget_subscriber_count` (runtime.rs:468) count subscription
//! EDGES, not reactive CELLS — so a no-leak witness built on only those
//! FALSE-GREENS the effect-cell leak (`effect()` never pushes into
//! `g.scopes`, so `SignalScope::drop` has no scope-effect list to sweep:
//! PLAN §3.2). Only a per-kind CELL-count accessor catches the inert,
//! flush-invisible orphaned effect. This witness therefore asserts all FIVE
//! accessor signatures are present in `src/` — `effect_count` included.
//!
//! ## Why RED now (for the RIGHT reason)
//! This is a SOURCE-PRESENCE spec_red (the canonical idiom in
//! `tests/spec_red_arch-s4-signals.rs`): the API is a GREENFIELD primitive —
//! ABSENT — so a behavioral RED cannot compile. Instead this test reads the
//! crate's OWN source via `std::fs::read_to_string`, STRIPS `//` line and
//! `/* */` block comments (so a doc-comment mention here or in the source
//! cannot false-GREEN it), and asserts the FULL spec'd signature of each
//! accessor is present in the comment-stripped source. It FAILS NOW at the
//! genuine presence assertion because the symbols are genuinely absent — it
//! is NOT a compile error and NOT a missing-file panic dressed up as the
//! assertion (the source files are read defensively; an absent file makes the
//! assertion fail with a clear message, never an `unwrap` panic).
//!
//! ## AP#18 revert-replay
//! When the p5-3 Phase-0 card lands the five accessors, this test GREENS.
//! Deleting any landed accessor (e.g. removing `fn effect_count`) must
//! re-RED this test — the presence assertion is the falsifiable gate.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//! A RED status here is NOT a CI failure to be "fixed" by editing the test;
//! it is the executable acceptance gate for the count-accessors card. Flip it
//! GREEN only by landing the real production accessors the card specifies.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md

use std::fs;

/// Read a source file under this crate's `src/` by repo-relative path.
/// Returns `None` if the file does not exist (a not-yet-created module like
/// `src/reactive.rs`) so the caller can fail the PRESENCE assertion cleanly
/// rather than `unwrap`-panicking the harness.
fn try_read_src(relative: &str) -> Option<String> {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).ok()
}

/// Strip `//` line comments and `/* ... */` block comments from Rust source
/// so a doc-comment or `//`-comment mention of an accessor name cannot
/// false-GREEN a presence assertion. (Naive but sufficient here: the source
/// under test has no string literals containing `//` or `/*`; the goal is
/// only to prevent comment text from satisfying a signature match.)
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse runs of ASCII whitespace to a single space so a signature match
/// is insensitive to line breaks / indentation between tokens.
fn squeeze_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The comment-stripped, whitespace-squeezed UNION of every `openapp-signals`
/// source file. The accessors may land on the `impl SignalRuntime` block in
/// `runtime.rs` or in a new `src/reactive.rs` module — search them all so the
/// witness greens wherever the card chooses to put the symbols.
fn signals_source_haystack() -> String {
    let files = [
        "src/runtime.rs",
        "src/reactive.rs", // may not exist yet — read defensively
        "src/graph.rs",
        "src/lib.rs",
    ];
    let mut joined = String::new();
    for f in files {
        if let Some(text) = try_read_src(f) {
            joined.push_str(&squeeze_ws(&strip_comments(&text)));
            joined.push(' ');
        }
    }
    joined
}

/// All five reactive-CELL count accessors must be present (FULL spec'd
/// signature, comment-stripped), AND they must be gated behind the
/// __test-support cfg. `effect_count` is the load-bearing column whose absence
/// would let an effect-cell leak slip past an edge-count-only no-leak witness.
#[test]
fn signal_runtime_exposes_reactive_cell_count_accessors() {
    let hay = signals_source_haystack();

    // FULL spec'd signatures (PLAN §3.4). These are STATIC associated fns
    // (no `&self` receiver) — matching the existing `flush()` /
    // `widget_subscription_count` static trampolines on `SignalRuntime`.
    let required: [(&str, &str); 5] = [
        (
            "fn signal_count() -> usize",
            "live signal-CELL count (g.signals.len())",
        ),
        (
            "fn computation_count() -> usize",
            "live computation-CELL count (g.computations.len())",
        ),
        (
            "fn derived_count() -> usize",
            "live Derived-kind computation count",
        ),
        (
            "fn effect_count() -> usize",
            "live Effect-kind computation count — THE load-bearing column \
             (edge-count helpers false-green the effect-cell leak)",
        ),
        (
            "fn scope_count() -> usize",
            "live scope-CELL count (g.scopes.len())",
        ),
    ];

    let missing: Vec<String> = required
        .iter()
        .filter(|(sig, _)| !hay.contains(sig))
        .map(|(sig, what)| format!("  - `pub {sig};`  ({what})"))
        .collect();

    assert!(
        missing.is_empty(),
        "PLAN §3.4 (HARD Phase-0 prerequisite) requires `SignalRuntime` to \
         expose these __test-support reactive-CELL count accessors (gated \
         `cfg(any(test, feature = \"__test-support\"))`; the feature exists at \
         openapp-signals Cargo.toml:17). The following spec'd accessor \
         signatures are ABSENT from the comment-stripped openapp-signals \
         source:\n{}\n\
         These count CELLS, not the subscription EDGES that the existing \
         `widget_subscription_count`/`signal_widget_subscriber_count` count — \
         an edge-count-only no-leak witness FALSE-GREENS the effect-cell leak.",
        missing.join("\n")
    );

    // The accessors must be test-support-gated (PLAN §3.4). Pin the cfg gate's
    // presence so a future un-gated `pub fn signal_count()` (which would leak
    // the introspection surface into the public release API) does not satisfy
    // this witness. The existing edge-count helpers are NOT gated, so this
    // string is genuinely introduced by the count-accessors card.
    assert!(
        hay.contains("cfg(any(test, feature = \"__test-support\"))"),
        "PLAN §3.4 requires the new CELL-count accessors be gated behind \
         `#[cfg(any(test, feature = \"__test-support\"))]` (the feature exists \
         at openapp-signals Cargo.toml:17). No such cfg gate was found in the \
         comment-stripped openapp-signals source — the accessors must not leak \
         into the public release surface."
    );
}
