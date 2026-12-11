//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 6.1 (App Primitives) §D-B4 one-shot `timeout`
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase6.1 p61-05 (B4 one-shot timeout + debounce).**
//! This file lands on `main` UN-`#[ignore]`'d and STAYS RED until the execution
//! card wires the production API. RED is the entire mechanism here — a
//! falsifiable, executable acceptance gate that proves the *designed-but-absent*
//! one-shot timer surface genuinely does not exist yet. DO NOT add `#[ignore]`,
//! delete this file, comment it out, or weaken/invert any assertion. The ONLY
//! sanctioned green is the production code landing the spec'd signature (see
//! "How it GREENS" below).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (RED-test registry).
//! Design brief: docs/build/phase6.1-AppPrimitives/DECISIONS.md §D-B4.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (re-derived at HEAD 142b10c5, do not trust stale line cites)
//! ────────────────────────────────────────────────────────────────────────
//!
//! `crates/openapp-widget/src/timer.rs` ships ONLY a REPEATING `interval()`
//! builder (`pub fn interval(period: Duration, action: impl FnMut() + 'static)
//! -> IntervalHandle`, re-derived at timer.rs:378) backed by a single-shape
//! `TimerEntry`/`TimerInner` whose `tick()` (timer.rs:108-159) ALWAYS re-anchors
//! `next_fire = now + period` after firing (J3 re-arm). There is NO fire-once
//! timer: a workspace grep for `pub fn timeout` / `fn debounce` / `TimerHandle`
//! over `crates/openapp-widget/src/` returns NOTHING on this tree. The module's
//! own `TimerTickable` rustdoc (timer.rs:53-55) even names the gap — it leaves
//! "room for a future one-shot `timeout()` entry shape (deferred — Decision 3)".
//! (`ARCHITECTURE.md` row 153, docs/ARCHITECTURE.md:1470, documents only the
//! repeating `interval`; the deferred ASYNC timer wheel is the SEPARATE row 82,
//! docs/ARCHITECTURE.md:1469 — this card is the SYNCHRONOUS one-shot, not that.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins (the spec'd public surface — DECISIONS.md §D-B4)
//! ────────────────────────────────────────────────────────────────────────
//!
//! ```text
//! pub fn timeout(delay: Duration, f: impl FnOnce() + 'static) -> TimerHandle;
//! // one-shot: arms a NON-REPEATING entry on the per-runtime TimerRegistry; the
//! // tick that fires it REMOVES it (does NOT re-anchor next_fire). The returned
//! // handle disarms it on drop / explicit cancel.
//! ```
//!
//! The wiring (from the investigation): a one-shot rides the SAME `TimerRegistry`
//! / TLS-scope / `tick_all` machinery `interval` uses, so a `timeout()` action
//! is ticked by `Runtime::advance_intervals_at` (runtime.rs:1574) inside the same
//! `with_timer_scope` push. The fire-once semantics live in the `TimerEntry::tick`
//! firing arm (timer.rs:132-158): for a non-repeating entry the firing tick
//! reports `(true, None)` and self-evicts instead of re-anchoring — this is the
//! exact site DECISIONS.md §D-B4 open-Q4 asks the card to add the non-repeating
//! armed entry. `TimerHandle` is the one-shot analogue of `IntervalHandle`
//! (timer.rs:307); cancel-on-drop mirrors `IntervalHandle::Drop` (timer.rs:350).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! ────────────────────────────────────────────────────────────────────────
//!
//! `timeout` / `TimerHandle` are an ABSENT-but-specified API. A behavioral RED
//! that *calls* `timeout(..)` cannot COMPILE (the symbol does not exist), so it
//! could never RUN to assert a downstream observable — a compile error is the
//! WRONG-reason RED. Per the house GREENFIELD source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on `main` are the point";
//! in-crate precedent `crates/openapp-widget/tests/spec_red_p5_2_loadable_resource_api.rs`)
//! this witness reads the crate SOURCE at runtime via `std::fs`, STRIPS comments
//! first (so a doc-comment MENTION of `timeout`/`TimerHandle` — and the module's
//! existing "future one-shot `timeout()`" rustdoc — cannot false-GREEN it),
//! canonicalizes formatting (so a rustfmt-wrapped signature still matches), and
//! asserts the FULL spec'd shape is present. It references NO `openapp-widget`
//! symbol (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today,
//! and FAILS today at the genuine presence assertion because the API is genuinely
//! absent — NOT a compile error, NOT a missing-file panic.
//!
//! The BEHAVIORAL gate for this card (the spy `Cell<u32>` that fires EXACTLY ONCE
//! after the delay and ZERO times if cancelled, driving the timer wheel via
//! `tick_all` / `advance_intervals_at` — mirroring the inline interval tests'
//! `Rc<Cell<u32>>` counter idiom at timer.rs:414-424) is authored by the
//! EXECUTION maker WHEN the API exists, fully specified inside card p61-05. THIS
//! file is ONLY the public-surface source-presence gate.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card p61-05 adds `pub fn timeout(delay: Duration, f: impl FnOnce() + 'static)
//! -> TimerHandle` + `pub struct TimerHandle` to
//! `crates/openapp-widget/src/timer.rs`. After comment-stripping + the `canon`
//! format-canonicalization these source tokens flip each test GREEN.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). Once card
//! p61-05 lands `timeout` + `TimerHandle`, the signature tokens appear in
//! `timer.rs` and the tests flip GREEN with NO edit to this file. REVERTING the
//! wiring — removing the `timeout` fn or the `TimerHandle` type — drives the
//! guard back to RED. The guard catches the public-surface regression directly.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Skia render stack / no signals runtime touched)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Pure `std::fs` source-presence — references no `openapp-widget` symbol and
//! touches no `openapp-signals` runtime, so it needs NO thread-affinity worker
//! pattern (the crate's runtime-touching tests use one; this one does not run on
//! the runtime at all). It builds in the existing `openapp-widget` test target.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until a
/// `Cargo.toml` containing a `[workspace]` table is found. Worktree-agnostic.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widget/src/timer.rs` — the module that owns
/// `interval`/`IntervalHandle` today and gains `timeout`/`TimerHandle`
/// (DECISIONS.md §Crate layering: `timeout` needs `TimerRegistry` (timer.rs)).
fn timer_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("timer.rs")
}

/// Read `timer.rs` as text; an ABSENT/unreadable file yields an EMPTY string
/// (NOT a panic) so a missing module fails the downstream presence assertion
/// with a clear message rather than an `unwrap` panic (right-reason RED
/// discipline: fail at the assertion, never at setup).
fn timer_src_or_empty() -> String {
    std::fs::read_to_string(timer_src_path()).unwrap_or_default()
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) from
/// `src`, so the doc-comment MENTIONS of `timeout` / `TimerHandle` (the module's
/// existing "future one-shot `timeout()`" rustdoc at timer.rs:53-55, and this
/// card's docs once landed) cannot FALSE-GREEN a signature assertion. Only REAL
/// code text survives. Deliberately simple two-state scanner — sufficient for
/// signature presence: it does not honor `//`/`/*` inside string/char literals,
/// which do not occur in the spec'd signatures.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize a signature span to a **formatting-insensitive** token sequence
/// so a `.contains` substring assertion greens regardless of how rustfmt lays
/// the real code out: remove all whitespace, then drop rustfmt's trailing comma
/// before a closing `)`, `>`, or `}`.
fn canon(s: &str) -> String {
    let despaced: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    despaced
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Comment-stripped + format-canonicalized `timer.rs` source — the canonical
/// haystack every assertion below queries via `.contains(&canon(needle))`.
fn timer_code() -> String {
    canon(&strip_comments(&timer_src_or_empty()))
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor — the haystack must contain the KNOWN-present sibling surface
// (`pub fn interval` + `pub struct IntervalHandle`), else the read/strip/canon
// infra broke and a later RED assertion could falsely "pass" by querying
// garbage. This must always hold (today AND after p61-05 lands). If THIS fails,
// fix the test infra; do NOT touch the RED assertions below.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p61_b4_timer_source_hosts_known_interval_surface() {
    let code = timer_code();
    assert!(
        !code.is_empty(),
        "p61-B4 sanity floor: crates/openapp-widget/src/timer.rs read empty — the \
         module moved or the reader broke. Resolve the infra before trusting the RED \
         assertions."
    );
    assert!(
        code.contains(&canon(
            "pub fn interval(period: Duration, action: impl FnMut() + 'static) -> IntervalHandle"
        )),
        "p61-B4 sanity floor: comment-stripped timer.rs must still contain the \
         known-present repeating `pub fn interval(..) -> IntervalHandle` (timer.rs:378) — \
         the source layout moved or strip_comments()/canon() broke. Fix the infra; do \
         NOT touch the RED guards."
    );
    assert!(
        code.contains(&canon("pub struct IntervalHandle")),
        "p61-B4 sanity floor: comment-stripped timer.rs must still contain the \
         known-present `pub struct IntervalHandle` (timer.rs:307) — the strip/canon \
         infra broke or it was renamed. Fix the infra; do NOT touch the RED guards."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Card p61-05 (B4) — the one-shot `timeout` fn + `TimerHandle` type.
// ─────────────────────────────────────────────────────────────────────────

/// **B4 — the one-shot `pub fn timeout(delay, f) -> TimerHandle` is present.**
///
/// RED today: no `pub fn timeout` exists anywhere under
/// `crates/openapp-widget/src/` (grep-confirmed at HEAD 142b10c5). The assertion
/// pins the fn name + the `delay: Duration` param + the `impl FnOnce() + 'static`
/// action (a ONE-shot `FnOnce`, distinct from `interval`'s repeating `FnMut`) +
/// the `-> TimerHandle` return, so a re-use of `interval`'s `FnMut`/`IntervalHandle`
/// shape, or a name-only doc mention, stays RED. GREEN when card p61-05 lands it.
#[test]
fn p61_b4_timeout_fn_present() {
    let code = timer_code();
    assert!(
        code.contains(&canon("pub fn timeout(")),
        "[phase6.1 p61-05 / B4] The one-shot timer requires \
         `pub fn timeout(delay: Duration, f: impl FnOnce() + 'static) -> TimerHandle` \
         in crates/openapp-widget/src/timer.rs (beside the repeating `interval` at \
         timer.rs:378) — ABSENT on this tree. INTENTIONAL RED — do NOT delete or \
         #[ignore]; greens only when p61-05 lands the fn. AP#18: removing it re-REDs \
         this guard."
    );
    // The one-shot action is `FnOnce` (it fires exactly once), NOT the repeating
    // `FnMut` `interval` takes — pins fire-once semantics into the signature so a
    // copy-pasted `interval`-shaped stub does not vacuously green.
    assert!(
        code.contains(&canon("delay: Duration"))
            && code.contains(&canon("impl FnOnce() + 'static")),
        "[phase6.1 p61-05 / B4] `timeout` must take a `delay: Duration` + a ONE-shot \
         `f: impl FnOnce() + 'static` action (NOT the repeating `impl FnMut()` that \
         `interval` takes) — the `FnOnce` is the fire-once discriminator. Absent on \
         this tree. INTENTIONAL RED — greens only when p61-05 lands the fn; AP#18: \
         removing it re-REDs this guard."
    );
    // The return type is the one-shot handle (cancel-on-drop), distinct from
    // `interval`'s `IntervalHandle`.
    assert!(
        code.contains(&canon("-> TimerHandle")),
        "[phase6.1 p61-05 / B4] `timeout` must return `-> TimerHandle` (the one-shot \
         cancel-on-drop handle, distinct from `interval`'s `IntervalHandle`) — absent \
         on this tree. INTENTIONAL RED — greens only when p61-05 lands the fn; AP#18: \
         removing it re-REDs this guard."
    );
}

/// **B4 — the `pub struct TimerHandle` one-shot handle type is present.**
///
/// RED today: no `TimerHandle` type exists anywhere under
/// `crates/openapp-widget/src/` (grep-confirmed). It is the one-shot analogue of
/// `IntervalHandle` (timer.rs:307) — holds the `Rc` to the entry (the registry
/// holds a `Weak`), so dropping it disarms/self-evicts the pending one-shot
/// (cancel-on-drop, mirroring `IntervalHandle::Drop` at timer.rs:350). GREEN when
/// card p61-05 lands it.
#[test]
fn p61_b4_timer_handle_type_present() {
    let code = timer_code();
    assert!(
        code.contains(&canon("pub struct TimerHandle")),
        "[phase6.1 p61-05 / B4] The one-shot timer requires `pub struct TimerHandle` \
         in crates/openapp-widget/src/timer.rs — the cancel-on-drop handle for a \
         pending one-shot (the analogue of `IntervalHandle` at timer.rs:307; dropping \
         it disarms the entry, mirroring `IntervalHandle::Drop` at timer.rs:350). \
         ABSENT on this tree. INTENTIONAL RED — do NOT delete or #[ignore]; greens \
         only when p61-05 lands the struct. AP#18: removing it re-REDs this guard."
    );
}
