//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 6.1 (App Primitives) §D-B4 `debounce` combinator
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase6.1 p61-05 (B4 one-shot timeout + debounce).**
//! This file lands on `main` UN-`#[ignore]`'d and STAYS RED until the execution
//! card wires the production API. RED is the entire mechanism here — a
//! falsifiable, executable acceptance gate that proves the *designed-but-absent*
//! debounce combinator genuinely does not exist yet. DO NOT add `#[ignore]`,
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
//! There is NO `debounce` combinator anywhere in `openapp-widget`: a workspace
//! grep for `fn debounce` over `crates/openapp-widget/src/` returns NOTHING on
//! this tree. The only debounce in the repo is the UNRELATED `notify-debouncer-full`
//! filesystem watcher in `openapp-style`'s hot-reload pipeline (a background
//! thread coalescing fs events — NOT a Signal combinator; ARCHITECTURE.md rows
//! 132-134). The reactive primitives `debounce` composes over ALL ship today:
//! `derived(f) -> Signal<T>` (crates/openapp-signals/src/derived.rs:43),
//! `effect(f) -> EffectHandle` (crates/openapp-signals/src/effect.rs:84), and
//! `Signal::new/get/set` (crates/openapp-signals/src/signal.rs:143/244/539) —
//! `reactive.rs` already `use`s `effect`/`Signal` (reactive.rs:39). What is
//! missing is the COMBINATOR that marries them to the one-shot `timeout` (this
//! same card) to produce a settle-after-pause derived signal.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins (the spec'd public surface — DECISIONS.md §D-B4)
//! ────────────────────────────────────────────────────────────────────────
//!
//! ```text
//! pub fn debounce<T: Clone + 'static>(input: Signal<T>, delay: Duration) -> Signal<T>;
//! // a derived signal that re-arms a `timeout` on EVERY `input` change and only
//! // writes the OUTPUT signal when `delay` elapses with no further change
//! // (settles after a pause). The output is the LAST input value.
//! ```
//!
//! The wiring (from the investigation): `debounce` is an `effect` that READS
//! `input` (subscribing to its changes) and, on each change, cancels the prior
//! one-shot and arms a fresh `timeout(delay, …)` (this card's one-shot — same
//! `TimerRegistry`/`tick_all` machinery); when the timeout fires it `set`s an
//! internal output `Signal<T>` to the last-seen input value. `debounce` returns
//! that output `Signal<T>`. It lives in `openapp-widget` (DECISIONS.md §Crate
//! layering: `debounce` needs `TimerRegistry` (timer.rs) + `Signal`) — it takes
//! and returns `openapp_signals::Signal`, a crate `openapp-widget` already
//! depends on (no new dep edge, no layering violation).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! ────────────────────────────────────────────────────────────────────────
//!
//! `debounce` is an ABSENT-but-specified API. A behavioral RED that *calls*
//! `debounce(..)` cannot COMPILE (the symbol does not exist), so it could never
//! RUN to assert a downstream observable — a compile error is the WRONG-reason
//! RED. Per the house GREENFIELD source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md`; in-crate precedent
//! `crates/openapp-widget/tests/spec_red_p5_2_loadable_resource_api.rs`) this
//! witness reads the crate SOURCE at runtime via `std::fs`, STRIPS comments first
//! (so a doc-comment MENTION of `debounce` cannot false-GREEN it), canonicalizes
//! formatting, and asserts the FULL spec'd shape is present. It references NO
//! `openapp-widget` symbol (only `std::fs`), so it COMPILES today and FAILS today
//! at the genuine presence assertion because the API is genuinely absent — NOT a
//! compile error, NOT a missing-file panic.
//!
//! The BEHAVIORAL gate for this card (a rapid input BURST settles to exactly ONE
//! trailing output equal to the LAST input — driving the timer wheel via
//! `tick_all`/`advance_intervals_at` between bursts and asserting the output
//! signal fired once with the final value) is authored by the EXECUTION maker
//! WHEN the API exists, fully specified inside card p61-05. THIS file is ONLY the
//! public-surface source-presence gate.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card p61-05 adds `pub fn debounce<T: Clone + 'static>(input: Signal<T>,
//! delay: Duration) -> Signal<T>` to `crates/openapp-widget/src/timer.rs` (or a
//! sibling module re-exported from `lib.rs` beside `interval`/`timeout`). After
//! comment-stripping + `canon` these source tokens flip each test GREEN.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). Once card
//! p61-05 lands `debounce`, the signature tokens appear in the source and the
//! tests flip GREEN with NO edit to this file. REVERTING the wiring — removing
//! the `debounce` fn — drives the guard back to RED.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Skia render stack / no signals runtime touched)
//! ────────────────────────────────────────────────────────────────────────
//!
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

/// Absolute path to `crates/openapp-widget/src/timer.rs` — the module that owns
/// `interval`/`IntervalHandle` today and gains `timeout`/`debounce` (DECISIONS.md
/// §Crate layering: `debounce` needs `TimerRegistry` (timer.rs) + `Signal`).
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
/// `src`, so the doc-comment MENTIONS of `debounce` (this card's docs once
/// landed, and the cross-references in `interval`'s rustdoc) cannot FALSE-GREEN a
/// signature assertion. Only REAL code text survives. Deliberately simple
/// two-state scanner — sufficient for signature presence.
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
// (`pub fn interval`), else the read/strip/canon infra broke and a later RED
// assertion could falsely "pass" by querying garbage. If THIS fails, fix the
// test infra; do NOT touch the RED assertions below.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p61_b4_timer_source_hosts_known_interval_surface_for_debounce() {
    let code = timer_code();
    assert!(
        !code.is_empty(),
        "p61-B4 sanity floor: crates/openapp-widget/src/timer.rs read empty — the \
         module moved or the reader broke. Resolve the infra before trusting the RED \
         assertion."
    );
    assert!(
        code.contains(&canon("pub fn interval(")),
        "p61-B4 sanity floor: comment-stripped timer.rs must still contain the \
         known-present repeating `pub fn interval(` (timer.rs:378) — the source layout \
         moved or strip_comments()/canon() broke. Fix the infra; do NOT touch the RED \
         guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Card p61-05 (B4) — the `debounce` combinator.
// ─────────────────────────────────────────────────────────────────────────

/// **B4 — `pub fn debounce<T: Clone + 'static>(input: Signal<T>, delay) ->
/// Signal<T>` is present.**
///
/// RED today: no `fn debounce` exists anywhere under `crates/openapp-widget/src/`
/// (grep-confirmed at HEAD 142b10c5). The assertion pins the fn name + the
/// `input: Signal<T>` driver param + the `delay: Duration` param + the
/// `-> Signal<T>` derived-output return, so a name-only doc mention, or a stub
/// missing the `Signal<T>` in/out shape, stays RED. GREEN when card p61-05 lands
/// the combinator.
#[test]
fn p61_b4_debounce_fn_present() {
    let code = timer_code();
    assert!(
        code.contains(&canon("pub fn debounce")),
        "[phase6.1 p61-05 / B4] The typing-pause combinator requires \
         `pub fn debounce<T: Clone + 'static>(input: Signal<T>, delay: Duration) -> \
         Signal<T>` in crates/openapp-widget/src/timer.rs — a derived signal that \
         re-arms a `timeout` on every `input` change and writes the output only after \
         `delay` elapses with no further change. ABSENT on this tree (the only \
         `debounce` in the repo is the unrelated `notify-debouncer-full` fs watcher in \
         openapp-style). INTENTIONAL RED — do NOT delete or #[ignore]; greens only \
         when p61-05 lands the fn. AP#18: removing it re-REDs this guard."
    );
    // It is DRIVEN by an `input: Signal<T>` (the reactive source it tracks) and
    // RETURNS a derived `Signal<T>` (the settled output) — pins the Signal-in /
    // Signal-out shape so a non-reactive or wrong-shape stub stays RED.
    assert!(
        code.contains(&canon("input: impl Into<openapp_signals::ReadSignal<T>>")),
        "[phase6.1 p61-05 / B4] `debounce` must take an `input` driver that is any \
         readable signal (`impl Into<ReadSignal<T>>`: a `Signal`, a `derived` output, a \
         getter) — the reactive source it tracks via an `effect`."
    );
    assert!(
        code.contains(&canon("delay: Duration")),
        "[phase6.1 p61-05 / B4] `debounce` must take a `delay: Duration` settle window \
         (it re-arms a `timeout(delay, …)` per change) — absent on this tree. \
         INTENTIONAL RED — greens only when p61-05 lands the fn; AP#18: removing it \
         re-REDs this guard."
    );
    // Re-pointed by w5-191: the settled output goes out READ-ONLY (the bridge
    // effect is its one writer).
    assert!(
        code.contains(&canon("-> openapp_signals::ReadSignal<T>")),
        "[phase6.1 p61-05 / B4, w5-191] `debounce` must RETURN the derived, read-only \
         `-> openapp_signals::ReadSignal<T>` (the settled output, set to the last input \
         after the pause; its bridge effect is the one writer) — absent on this tree. \
         The Signal-in / ReadSignal-out shape is the combinator discriminator. Do NOT \
         delete or #[ignore]; AP#18: removing it re-REDs this guard."
    );
}
