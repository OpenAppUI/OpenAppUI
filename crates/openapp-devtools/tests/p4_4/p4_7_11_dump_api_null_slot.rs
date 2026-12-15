//! **P4.7.11 — §15.8 dump trio, AC-5 uninstalled-sentinel arm (Test 4).**
//!
//! Card: `docs/build/phase4.7/cards/p4-7-11-dump-api.md` (§4 AC-5, §5 Test 4).
//! The acceptance-proof multi-line/tree replay arms (Tests 1–3) live in the
//! companion binary `p4_7_11_dump_api_ring_replay.rs`. THIS file is the
//! standalone Test-4 binary, split out because its precondition — a **null
//! process subscriber slot** — is unrecoverable once any sibling test installs
//! DevTools.
//!
//! # Why this MUST be its own binary (the null-slot precondition)
//!
//! The dump trio reads the process-global shared ring through
//! `with_current_subscriber` (`subscriber.rs:315`), whose backing store
//! `SHARED_SUBSCRIBER` is a `OnceLock` — first install wins and it stays set
//! for the life of the process. So the "no subscriber installed" path can only
//! be exercised in a process where `install_devtools` was NEVER called. `cargo
//! test` gives each `tests/*.rs` file its own binary (its own process); this
//! file deliberately performs **no** install, so the slot is genuinely null
//! when the three `dump_*` fns are called. (Card §5 Test 4: "Run as a
//! standalone integration binary … so the process subscriber slot starts
//! null.")
//!
//! # What it proves (AC-5) — and why it is not a proxy
//!
//! With no subscriber installed, each `dump_*` fn's
//! `with_current_subscriber(|sub| …)` returns `None`, and the fn falls to its
//! documented **non-empty sentinel** branch (card §3: "return a documented
//! one-line sentinel … a non-panicking, non-empty, stable string"). The
//! observable is the RETURNED STRING (the bug-report tool's output when it is
//! invoked before DevTools is installed) and the ABSENCE of a panic — both
//! real, user-facing facts, not a return-value proxy for a downstream effect:
//! AC-5 IS the contract that the one-shot dump is safe to call off the emit
//! path regardless of install state. A fn that panicked on the null slot, or
//! returned `""`, FAILS here.
//!
//! # Why RED at HEAD
//!
//! At HEAD (`681f177`) the trio is absent from `crates/openapp-devtools/src/`
//! (`grep -rn 'dump_recent\|dump_widget\|dump_signal' src/` → zero hits), so
//! the `use openapp_devtools::{…}` import below does not resolve and this
//! binary does not COMPILE against the symbols — the documented spec-gap. It
//! goes GREEN only when the trio lands with the null-slot sentinel branch.

#![forbid(unsafe_code)]

// The trio under test. RED at HEAD: these symbols do not exist, so this `use`
// does not resolve and the binary does not compile until the card lands the
// three free functions on the public crate path (`lib.rs:69-74` re-export).
use openapp_devtools::{dump_recent_traces, dump_signal_graph, dump_widget_tree};

use openapp_platform::WindowId;

// ════════════════════════════════════════════════════════════════════════
//  Test 4 — AC-5: each `dump_*` returns the documented non-empty sentinel
//  (and does NOT panic) when no subscriber is installed.
//
//  NO `install_devtools` anywhere in this binary → `with_current_subscriber`
//  returns `None` → each fn takes its sentinel branch. This is the ONLY test
//  in this file precisely so the OnceLock slot is guaranteed null. The dump
//  fns do not touch the `openapp-signals` runtime (they only read the ring or
//  fall to the sentinel), so no `on_main` routing is required.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dump_fns_return_sentinel_when_no_subscriber_installed() {
    // dump_recent_traces — null slot → documented non-empty sentinel, no panic.
    let recent = dump_recent_traces(60);
    assert!(
        !recent.is_empty(),
        "[P4.7.11 AC-5] dump_recent_traces(60) with NO DevTools subscriber installed must \
         return the documented non-empty sentinel string (NOT \"\"); got an empty string"
    );

    // dump_widget_tree — null slot → documented non-empty sentinel, no panic.
    let widget = dump_widget_tree(WindowId::MAIN);
    assert!(
        !widget.is_empty(),
        "[P4.7.11 AC-5] dump_widget_tree(MAIN) with NO DevTools subscriber installed must \
         return the documented non-empty sentinel string (NOT \"\"); got an empty string"
    );

    // dump_signal_graph — null slot → documented non-empty sentinel, no panic.
    let signal = dump_signal_graph();
    assert!(
        !signal.is_empty(),
        "[P4.7.11 AC-5] dump_signal_graph() with NO DevTools subscriber installed must \
         return the documented non-empty sentinel string (NOT \"\"); got an empty string"
    );

    // Reaching here at all proves the no-panic half of AC-5: none of the three
    // dump calls unwound. (A panic would abort this test before this point.)
}

// ===========================================================================
// !! INTENTIONAL RED — AP#15 rendered-text witness (§15.8 dump trio, AC-5) !!
//
// EXPECTED TO FAIL until Phase 4.7 card P4.7.11 lands the §15.8 dump trio.
// (Currently QUARANTINED under the file-level `#![cfg(any())]` above because
// the trio's symbols are absent on the re-baseline base and would break the
// build; the P4.7.11 maker REMOVES the `#![cfg(any())]` line on landing.)
//
// GAP: crates/openapp-devtools/src/ — `dump_recent_traces`, `dump_widget_tree`,
//   and `dump_signal_graph` DO NOT EXIST under `src/` (zero grep hits); they
//   live only as the commented FUTURE sketch in `docs/ARCHITECTURE.md` §15.8
//   (live L6106–L6126). No fn → no documented null-slot sentinel branch.
//
// WHY RED: with the trio absent the `use` does not resolve, so this binary does
//   not COMPILE against the symbols (the spec-gap). When the trio lands, this
//   binary — which NEVER installs DevTools, so the `OnceLock` shared-subscriber
//   slot is null — asserts the REAL fact that each `dump_*` returns its
//   documented NON-EMPTY sentinel string and does NOT panic. The observable is
//   the returned string + the no-panic, NOT a return-value proxy for a
//   downstream effect (AC-5 IS the safety contract). A fn that panicked on the
//   null slot, or returned `""`, FAILS. It goes GREEN only when the trio lands
//   with a real null-slot sentinel branch.
//
// AP#18 REVERT-REPLAY: after P4.7.11 greens this, changing the null-slot branch
//   to panic (e.g. `with_current_subscriber(...).unwrap()`) or to return `""`
//   MUST turn this witness RED again. If it stays GREEN after such a change,
//   the witness has decoupled from the real sentinel contract and must be
//   repaired, not the production code.
//
// DO NOT delete or `#[ignore]` this test. It is a frozen AP#15 witness — the
//   AC-5 safety arm that defends the one-shot dump tool against an uninstalled
//   call. Removing or ignoring it silently drops the §15.8 sentinel contract.
//
// REGISTRY: docs/build/phase4.7/INDEX.md (card P4.7.11).
// ===========================================================================
