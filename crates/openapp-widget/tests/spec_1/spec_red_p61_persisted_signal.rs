//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 6.1 (App Primitives) B2-prefs `persisted_signal`
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase6.1 p61-08 (`persisted_signal` reactive wrapper, widget).**
//! This file lands on `main` UN-`#[ignore]`'d and STAYS RED until the execution
//! card wires the production `persisted_signal` free function. RED is the entire
//! mechanism here — a falsifiable, executable acceptance gate that proves the
//! *designed-but-absent* persistence-marries-reactivity primitive genuinely does
//! not exist yet. DO NOT add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert any assertion. The ONLY sanctioned green is the production code
//! landing the spec'd signature (see "How it GREENS" below).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (re-derived on this tree @ 142b10c5 — do not trust stale line cites)
//! ────────────────────────────────────────────────────────────────────────
//!
//! There is **no** `persisted_signal` anywhere in the tree (confirmed
//! `grep -rn persisted_signal crates/` returns nothing outside this witness).
//! `crates/openapp-widget/src/reactive.rs` is the reactive home where `Signal`,
//! `Resource`, `Loadable`, `SuspenseState` already live (it `use`s
//! `openapp_signals::{… Signal …}` at `reactive.rs:39`), mirroring the Phase 5.2
//! precedent that placed `Resource`/`Loadable` there — but `persisted_signal` is
//! absent from it. DECISIONS.md §D-B2 (lines 181-204) specifies the surface and
//! its HOME crate:
//!   - `pub fn persisted_signal<T>(key: &str, default: T) -> Signal<T>`
//!     **in `openapp-widget`** (the §Crate-layering table, line 36: "marries
//!     `Signal` (widget) to `Preferences` (services); widget is ABOVE services");
//!   - on construction it LOADS the persisted value from `Preferences` (services)
//!     or falls back to `default` (DECISIONS.md line 193);
//!   - its `.set()` **debounced-flushes** (via the §D-B4 `timeout`/`debounce`,
//!     card p61-05) back to `Preferences` to coalesce rapid writes (line 192);
//!   - the string/bytes layer constrains `T` to a small encodable set; typed `T`
//!     rides the OPTIONAL `serde` feature (DECISIONS.md §D-B2 line 189 / §D-DEP).
//!
//! NO new dependency edge is introduced: `openapp-widget` already depends on
//! `openapp-platform-services` (`Cargo.toml:110`, home of `Preferences`) AND owns
//! `Signal` (re-exported from `openapp-signals`, `src/reactive.rs:39`) AND owns the
//! `TimerRegistry`/`interval` machinery the §D-B4 `timeout`/`debounce` extends
//! (`src/timer.rs:378`). The §D-B3 layering trap (window is BELOW services) does
//! NOT touch B2 — `persisted_signal` reads services from above, no
//! `platform → services` edge.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral) — RIGHT-reason RED
//! ────────────────────────────────────────────────────────────────────────
//!
//! `persisted_signal` is an ABSENT-but-specified API. A behavioral RED that
//! *calls* `persisted_signal(..)` cannot COMPILE (the symbol does not exist), so
//! it could never RUN to assert a downstream observable — a compile error is the
//! WRONG-reason RED. Per the house GREENFIELD source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md`; in-crate precedent
//! `crates/openapp-widget/tests/spec_red_p5_2_loadable_resource_api.rs`,
//! `tests/spec_red_p61_b4_debounce_api.rs`) this witness reads the crate SOURCE at
//! runtime via `std::fs`, STRIPS line/block comments FIRST (so a doc-comment
//! MENTION of `persisted_signal` cannot false-GREEN it), canonicalizes formatting,
//! and asserts the FULL spec'd shape is present. It references NO `openapp-widget`
//! symbol (only `std::fs`/`std::path`), so it COMPILES today and FAILS today at the
//! genuine presence assertion because the API is genuinely absent — NOT a compile
//! error, NOT a missing-file panic (an absent/unreadable source file maps to the
//! empty string, so each assertion fails at its source-presence claim).
//!
//! The BEHAVIORAL AP#15 observable for B2 is authored by the EXECUTION maker WHEN
//! the API exists (fully specified in card p61-08), driving the PRODUCTION path:
//!   (1) `persisted_signal(key, default)` on a FIRST runtime, `.set(v)`; a SECOND
//!       fresh runtime `persisted_signal(key, default)` returns `v` (survives a
//!       reload — NOT `default`), via the on-disk `Preferences` (a REAL
//!       persistence observable, not a return value);
//!   (2) a rapid `.set()` burst (v1,v2,v3) → a write-count `Cell`/`AtomicUsize`
//!       spied on a test `Preferences` seam shows EXACTLY ONE coalesced flush
//!       carrying the LAST value (debounce coalescing).
//! THIS file is ONLY the public-surface source-presence gate (so the signature can
//! not drift from the frozen DECISIONS.md surface); the behavioral pair is NOT run
//! now under the planning-only constraint.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS (production mechanism — card p61-08)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card **p61-08** greens this by landing the real symbol in
//! `crates/openapp-widget/src/reactive.rs` (beside `Signal`/`Resource`/`Loadable`):
//!   `pub fn persisted_signal<T>(key: &str, default: T) -> Signal<T>`
//! that (1) constructs `Signal::new(Preferences::load(app_id).get_str(key)
//! .and_then(decode).unwrap_or(default))` and (2) installs an `effect`
//! (`openapp_signals::effect`, effect.rs:84) that reads the signal (subscribing)
//! and on each change re-arms the §D-B4 `debounce`/`timeout` whose fire writes the
//! new value back via `Preferences::set_str`/`set_bytes`. `lib.rs`/`reactive.rs`
//! re-export so `persisted_signal` reaches the prelude alongside `signal` /
//! `Resource`. After comment-stripping + `canon` those source tokens flip each test
//! GREEN with NO edit to this file. (Depends on §D-C3 `app_data_dir` +
//! `FileSystemService::read_file`/`write_file`, and §D-B4 `timeout`/`debounce`.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). Once card
//! p61-08 lands `persisted_signal`, the signature tokens appear in the source and
//! the tests flip GREEN. REVERTING the wiring — removing the `persisted_signal`
//! fn — drives every guard below back to RED (the substring vanishes with the
//! symbol). The behavioral card witness additionally proves: reverting the
//! debounced-flush wiring → the value does NOT survive a reload
//! (DECISIONS.md §D-B2 AP#18 note, line 200).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete / DO NOT `#[ignore]`
//! ────────────────────────────────────────────────────────────────────────
//!
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions. It is
//! RED **by design** and flips GREEN ONLY when card p61-08 lands the real
//! production wiring. Its RED status is not a CI failure to "fix" by editing the
//! test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point").
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Registry
//! ────────────────────────────────────────────────────────────────────────
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; work-area
//! B2-prefs, card p61-08). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-B2 (lines 181-204; depends
//! on §D-C3 + §D-B4; home crate per §Crate-layering line 36).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Skia render stack / no signals runtime touched)
//! ────────────────────────────────────────────────────────────────────────
//! Pure `std::fs` source-presence — references no `openapp-widget` symbol and
//! touches no `openapp-signals` runtime, so it needs NO thread-affinity worker
//! pattern. It builds in the existing `openapp-widget` test target.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until a
/// `Cargo.toml` containing a `[workspace]` table is found. Worktree-agnostic.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widget/src/reactive.rs` — the reactive home
/// where `Signal`/`Resource`/`Loadable` already live and where the §D-B2
/// `persisted_signal` free fn lands (it marries `Signal` (widget) to `Preferences`
/// (services); widget is ABOVE services).
fn reactive_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("reactive.rs")
}

/// Read `reactive.rs` as text; an ABSENT/unreadable file yields an EMPTY string
/// (NOT a panic) so a missing module fails the downstream presence assertion with
/// a clear message rather than an `unwrap` panic (right-reason RED discipline:
/// fail at the assertion, never at setup).
fn reactive_src_or_empty() -> String {
    std::fs::read_to_string(reactive_src_path()).unwrap_or_default()
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) from
/// `src`, so a doc-comment MENTION of `persisted_signal` (this card's docs once
/// landed, or a cross-reference in some rustdoc) cannot FALSE-GREEN a signature
/// assertion. Only REAL code text survives. Deliberately simple two-state scanner
/// — sufficient for signature presence.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize a signature span to a **formatting-insensitive** token sequence so
/// a `.contains` substring assertion greens regardless of how rustfmt lays the real
/// code out: remove all whitespace, then drop rustfmt's trailing comma before a
/// closing `)`, `>`, or `}`.
fn canon(s: &str) -> String {
    let despaced: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    despaced
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Comment-stripped + format-canonicalized `reactive.rs` source — the canonical
/// haystack every assertion below queries via `.contains(&canon(needle))`.
fn reactive_code() -> String {
    canon(&strip_comments(&reactive_src_or_empty()))
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor (GREEN infra, NOT a RED spec test) — the haystack must contain
// the KNOWN-present sibling surface (`Signal` from `openapp_signals`), else the
// read/strip/canon infra broke and a later RED assertion could falsely "pass" by
// querying garbage, or fail for the WRONG reason. If THIS fails, fix the test
// infra; do NOT touch the RED assertions below.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p61_b2_reactive_source_hosts_known_signal_surface() {
    let code = reactive_code();
    assert!(
        !code.is_empty(),
        "p61-B2 sanity floor: crates/openapp-widget/src/reactive.rs read empty — the \
         module moved or the reader broke. Resolve the infra before trusting the RED \
         assertions."
    );
    // `reactive.rs` is the reactive home: it imports `Signal` from `openapp_signals`
    // (reactive.rs:39). If this known-present token is gone, the source layout moved
    // or strip_comments()/canon() broke — fix the infra, do NOT touch the RED guards.
    assert!(
        code.contains(&canon("openapp_signals::")) && code.contains(&canon("Signal")),
        "p61-B2 sanity floor: comment-stripped reactive.rs must still reference the \
         known-present `openapp_signals::{{… Signal …}}` import (reactive.rs:39) — the \
         source layout moved or strip_comments()/canon() broke. Fix the infra; do NOT \
         touch the RED guards."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Card p61-08 (B2-prefs) — the `persisted_signal` reactive wrapper.
// ─────────────────────────────────────────────────────────────────────────

/// **SPEC-RED (a): `pub fn persist_signal` is declared in `src/reactive.rs`.**
///
/// DECISIONS.md §D-B2 (lines 191-196) + §Crate-layering (line 36), re-pointed by
/// w5-191: the primitive no longer mints the signal (`persisted_signal(key,
/// default) -> Signal<T>` handed a writable handle out); it binds the APP's
/// signal. The assertion pins the `pub fn` item — a name-only doc mention does
/// NOT satisfy it (comments are stripped first). AP#18: removing it re-REDs this
/// guard.
#[test]
fn persisted_signal_free_fn_is_declared_per_decisions_db2() {
    let code = reactive_code();
    assert!(
        code.contains(&canon("pub fn persist_signal")),
        "[phase6.1 p61-08 / B2-prefs, w5-191] a free function \
         `pub fn persist_signal<T>(key: &str, signal: &Signal<T>)` in \
         `crates/openapp-widget/src/reactive.rs` (the reactive home crate — `openapp-widget` \
         owns `Signal` AND depends on `openapp-platform-services` where `Preferences` lives, \
         so it marries the two with ZERO new dep edge). ABSENT (checked comment-stripped). \
         Do NOT delete or #[ignore]. AP#18: removing it re-REDs this guard."
    );
}

/// **SPEC-RED (b): the FULL signature is present** — generic `<T>`,
/// `key: &str`, the app-owned `signal: &Signal<T>`, and NO returned handle.
///
/// Owned state goes out read-only, so the app passes in the writable it owns.
/// The FULL signature is asserted (comment-stripped + format-canonicalized) so a
/// drifted signature — a stub missing the `key: &str` driver or taking the
/// signal by value, or one that mints and returns a handle again — can NOT
/// false-green it. AP#18: removing it re-REDs this guard.
#[test]
fn persisted_signal_full_signature_per_decisions_db2() {
    let code = reactive_code();
    let has_signature = code.contains(&canon(
        "pub fn persist_signal<T>(key: &str, signal: &Signal<T>) where",
    ));
    let no_minting_twin = !code.contains(&canon("pub fn persisted_signal"));
    assert!(
        has_signature && no_minting_twin,
        "[phase6.1 p61-08 / B2-prefs, w5-191] the FULL signature \
         `pub fn persist_signal<T>(key: &str, signal: &Signal<T>)` (no return value) in \
         `crates/openapp-widget/src/reactive.rs` — seeds the app's signal from disk, \
         debounced-flush on `.set()`; the minting `persisted_signal` is gone. Today \
         (checked comment-stripped, format-canonicalized): signature={has_signature}, \
         minting twin absent={no_minting_twin}. Do NOT delete or #[ignore]. AP#18: removing \
         it re-REDs this guard."
    );
}
