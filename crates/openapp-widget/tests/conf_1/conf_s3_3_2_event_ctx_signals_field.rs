//! §3.2 CONFORMANCE — `EventCtx::signals` is `pub(crate)` field + public
//! `signals()` accessor, NOT a bare-`pub` field (SA28 accessor pattern).
//!
//! AP#15 HARD-RED source-presence guard (NOT trybuild — the prior `ui/`
//! compile-PASS driver was deleted; re-authored to the canonical
//! source-presence form per the `spec_red_arch-s3-interaction-primitives.rs`
//! precedent).
//!
//! **Provenance (stated honestly).** The ARCH_CALLS_BRIEF's 3-0 §3.2 ruling
//! covers the `focus` FIELD only — the `signals` pub-vs-accessor question was
//! NEVER panel-adjudicated (it sits in SCORECARD.md's §3.2 "decisions pending"
//! bucket). This guard pins the SHIPPED design on its own merits: the SA28
//! accessor-pattern lesson ("the accessor pattern fits stateless lookups:
//! focus, signal scope, painter") + the §3.2 hide-mutable-internals
//! convention. The field is `pub(crate) signals: &'a SignalScope` (event.rs:62)
//! and external code reaches the scope through the public `signals()` accessor
//! (event.rs:297), never the field directly. FORMAL ratification of the
//! signals presentation rides the consolidated §3 ARCHITECTURE.md doc PR
//! (arch-s3-doc-wave) — the stale doc text declared a bare-`pub` field.
//!
//! - Code contract: `crates/openapp-widget/src/event.rs:62` declares
//!   `pub(crate) signals: &'a SignalScope`, and `event.rs:297` provides
//!   `pub fn signals(&self) -> &SignalScope`.
//! - This guard GREENS on the shipped accessor-pattern design and would FLIP
//!   RED if the code regressed to the stale bare-`pub` field shape OR dropped
//!   the public `signals()` accessor.
//!
//! This is a SOURCE-PRESENCE test: it references no crate symbols (so it
//! always COMPILES), reads the owning crate source via `std::fs`, strips
//! line-comments so a doc-comment mention cannot false-green it, normalizes
//! whitespace, and asserts the SHIPPED accessor-pattern shape (pub(crate)
//! field + public `signals()` accessor; no bare-`pub` field).

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop whole-line comments (lines whose trimmed start is `//`, which covers
/// `//`, `///`, and `//!`) so a doc-comment containing the literal cannot
/// false-green the scan.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// SPEC (shipped design; SA28 accessor pattern + §3.2 hide-mutable-internals —
// NOT a panel ruling; formal ratification rides the §3 doc PR): EventCtx::signals
// must be a `pub(crate)` field reached via a public `signals()` accessor, NOT a
// bare-`pub` field. The stale doc spec'd bare `pub signals: &'a
// SignalScope`; the shipped design is `pub(crate) signals: &'a SignalScope`
// (event.rs:62) + `pub fn signals(&self) -> &SignalScope` (event.rs:297). The
// guard normalizes whitespace and strips line-comments, then asserts the
// pub(crate) field + the public accessor are present AND the bare-`pub` field
// is absent. It FLIPS RED if the code regresses to bare `pub` or drops the
// accessor.
#[test]
fn event_ctx_signals_uses_pub_crate_field_and_public_accessor() {
    let src = read_crate_source("src/event.rs");
    let code = strip_line_comments(&src);
    assert!(
        code.contains("struct EventCtx"),
        "precondition: EventCtx struct should exist in src/event.rs"
    );
    let norm = normalize_ws(&code);
    // Code-right contract (1): the field is crate-private, the shipped shape.
    assert!(
        norm.contains("pub(crate) signals: &'a SignalScope"),
        "ARCH §3.2 (shipped SA28 accessor-pattern design; ratification rides the \
         §3 doc PR): EventCtx must declare the field as `pub(crate) signals: &'a \
         SignalScope` (event.rs:62), the hide-mutable-internals form — not a \
         bare-`pub` field."
    );
    // Code-right contract (2): there must be NO bare-`pub` signals field. The
    // `pub(crate) signals` form (matched above) does NOT contain the substring
    // `pub signals` (the qualifier is `pub(crate)`), so this catches a true
    // regression to bare `pub signals: &'a SignalScope`.
    assert!(
        !norm.contains("pub signals: &'a SignalScope"),
        "ARCH §3.2 (shipped accessor-pattern design): EventCtx::signals must NOT \
         be a bare-`pub` field (that's the stale doc spec). External code reaches the scope via \
         the `signals()` accessor, not the field — re-promoting the field to \
         bare `pub` is a regression to the rejected public-field shape."
    );
    // Code-right contract (3): the public accessor MUST exist so external code
    // can reach the scope through the method.
    assert!(
        norm.contains("pub fn signals(&self) -> &SignalScope"),
        "ARCH §3.2 (accessor pattern): EventCtx must provide the public \
         `pub fn signals(&self) -> &SignalScope` accessor (event.rs:297) — the \
         supported path to the signal scope that replaces the stale bare-`pub` \
         field."
    );
}
