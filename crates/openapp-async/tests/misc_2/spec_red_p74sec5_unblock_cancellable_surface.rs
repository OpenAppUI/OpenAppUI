//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — source-presence witness for Phase 7.4 Security-Hardening
//! SEC-5 (cooperative mid-transfer cancel — stop leaking workers on drop).
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase7.4-security SEC-5 (card 05a) lands the
//! `unblock_cancellable` offload primitive + its returned future's drop→cancel
//! guard (+ the `src/lib.rs` re-export).**
//!
//! This file lands on the phase branch `phase7.4-security-plan` UN-`#[ignore]`'d
//! and STAYS RED until the execution card wires the production API. RED is the
//! entire mechanism here — a falsifiable, executable acceptance gate that proves
//! the spec'd-but-absent cancellable-offload surface genuinely does not exist
//! yet. (See `docs/build/WORKFLOW_PLANNING_GUIDE.md`, section "RED tests are the
//! point — branch-housed reds gate the merge — do NOT 'fix' them".) DO NOT add
//! `#[ignore]`, delete this file, comment it out, or weaken/invert any assertion.
//! The ONLY sanctioned green is the production code landing the spec'd surface
//! (see "How it GREENS" + "AP#18" below).
//!
//! Registry:
//! $WORKTREE/docs/build/phase7.4-security/INDEX.md
//! (RED-test registry + card SEC-5 / 05a).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins (the SEC-5 mechanism, ARCHITECTURE.md §13.5 dec 7)
//! ────────────────────────────────────────────────────────────────────────
//!
//! §13.5 dec 7 — restated VERBATIM by this crate's own module doc at
//! `crates/openapp-async/src/unblock.rs:40-43`: "Dropping the future abandons the
//! await: the worker still runs to completion (worker threads cannot be
//! preempted — the `CancelFlag` cooperative bound) …". So a slow / hostile server
//! ties up a `spawn_blocking` worker for the FULL timeout even after the UI
//! dropped the `Resource`. SEC-5 makes the offload cooperatively cancellable so a
//! dropped fetch stops leaking its worker. The async-layer primitive SEC-5 adds
//! to `crates/openapp-async` is `unblock_cancellable`:
//!
//!   (a) `pub fn unblock_cancellable` whose WORKER parameter receives a
//!       `CancelFlag` — `F: FnOnce(CancelFlag) -> …`, mirroring the existing
//!       `spawn_blocking_cancellable` bound at `src/lib.rs:339` — and which
//!       RETURNS A FUTURE (mirroring `unblock`'s `-> impl Future<Output = T>` at
//!       `src/unblock.rs:87`). The worker's output is the result-bearing payload:
//!       `openapp-net::fetch` instantiates `T = Result<Response, NetError>` and
//!       the worker returns `Err(NetError::Cancelled)` when it observes the flag,
//!       so the future is "result-bearing" at the caller (the async layer stays
//!       generic — do NOT over-prescribe a literal `Result` in this signature;
//!       genericity is what keeps the primitive reusable and greenable).
//!
//!   (b) the future RETURNED by `unblock_cancellable` carries an `impl Drop`
//!       guard whose body FIRES the flag (`.cancel()` / `request_cancel`). This
//!       is the load-bearing wiring: DROPPING the future (the UI dropping the
//!       `Resource`, which drops the fetch future) requests cooperative cancel,
//!       so the `UreqClient` chunked-read loop
//!       (`crates/openapp-net/src/ureq_client.rs` ~178-189) observes
//!       `is_cancelled()` between 64 KiB chunks and returns early instead of
//!       leaking the worker for the full timeout. Today `unblock`'s returned
//!       future (`struct Unblock<T>`, `src/unblock.rs:123`) has NO `Drop` impl —
//!       its ONLY impl is `impl<T> Future for Unblock<T>` (`src/unblock.rs:127`);
//!       dropping it merely abandons the await (the leak §13.5 dec 7 names).
//!
//! Plus the public re-export in `crates/openapp-async/src/lib.rs`, beside the
//! existing `pub use unblock::unblock;` (`src/lib.rs:77`).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral) — the house idiom
//! ────────────────────────────────────────────────────────────────────────
//!
//! `unblock_cancellable` and its returned future's `Drop` guard are an ABSENT-
//! but-specified API. A behavioral RED that CALLS `unblock_cancellable`,
//! constructs a `CancelFlag`, drops the future and observes the flag fire cannot
//! COMPILE — the symbol does not exist yet, so naming it is a compile error, and
//! a compile error is a WRONG-reason RED (the file never runs to assert a
//! downstream observable). Per the established GREENFIELD source-presence idiom
//! in THIS crate (`tests/spec_red_p5_2_spawn_cancel_handle_api.rs`) and the wider
//! "metal-painter" precedent (`openapp-paint`'s
//! `tests/p7j_u1_metal_present_spans_source_presence.rs`), this witness instead
//! reads the crate's OWN source at runtime via `env!("CARGO_MANIFEST_DIR")` +
//! `std::fs`, STRIPS comments first (so a doc-comment / `//` / `/* */` mention of
//! the future API cannot false-GREEN it — THIS very banner names
//! `unblock_cancellable` and `.cancel()`), and normalizes whitespace (so rustfmt
//! line-wrapping cannot break the match). It references NO `openapp-async` symbol
//! (only `std::fs` + `env!`), so it COMPILES and RUNS today and FAILS at the
//! genuine presence assertions — NOT a compile error, NOT a missing-file panic (a
//! moved/renamed source file yields an empty string so the failure lands at the
//! presence assertion with a clear message, never an `unwrap`).
//!
//! The BEHAVIORAL companion — a `noop_spawner`/real-spawner test that DROPS an
//! `unblock_cancellable` future mid-body and observes a spy `CancelFlag` /
//! `AtomicBool` fire (a bounded chunk count under a fake transfer) — is authored
//! by the EXEC maker once the symbol can compile. THIS file pins ONLY the public
//! surface + the drop→cancel wiring SHAPE that a behavioral test cannot witness
//! before the symbol exists.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth RE-DERIVED on this tree)
//! ────────────────────────────────────────────────────────────────────────
//!
//!   * `crates/openapp-async/src/unblock.rs` — a workspace grep for
//!     `unblock_cancellable` returns NOTHING; the only offload fn is
//!     `pub fn unblock<T, F>(work: F) -> impl Future<Output = T> + 'static` with
//!     `F: FnOnce() -> T` (`:87`, a ZERO-arg worker — no `CancelFlag`), and the
//!     returned `struct Unblock<T>` (`:123`) has NO `Drop` impl (only
//!     `impl<T> Future for Unblock<T>` at `:127`).
//!   * `crates/openapp-async/src/lib.rs:77` — `pub use unblock::unblock;` re-
//!     exports ONLY `unblock`, not `unblock_cancellable`.
//!   * `impl Drop for` appears in `openapp-async/src` exactly ONCE — for
//!     `CancelHandle` in `lib.rs:136`, NOT for any `unblock` future (and it is in
//!     `lib.rs`, not `unblock.rs`, so it is not matched here).
//!   (Re-derived 2026-07-12 against the `phase7.4-security-plan` worktree.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS  /  AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card 05a lands `pub fn unblock_cancellable` (worker `FnOnce(CancelFlag) -> …`,
//! returning a future) + its returned future's `impl Drop` whose body fires the
//! flag + the `src/lib.rs` re-export → all three assertions flip GREEN. Reverting
//! ANY of them — removing the fn, dropping the `CancelFlag` worker arg (back to a
//! bare `FnOnce()`), deleting the `Drop` impl, gutting the `.cancel()` call from
//! the `Drop` body, or removing the re-export — RE-REDs this witness. The
//! assertions track the GENUINE source presence of the fn signature + the REAL
//! `Drop` impl + its cancel call (scoped to the `Drop` block, not a bare
//! file-wide `contains("cancel")`), never a return-value / trace / source-string
//! proxy. Comment-stripping ensures a doc-comment mention alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring SEC-5 card 05a specifies.
//! ────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

/// Read a file relative to a base dir; an ABSENT file yields an EMPTY string
/// (NOT a panic) so a moved/renamed source file fails the downstream presence
/// assertion with a clear message rather than an `unwrap` panic (right-reason
/// RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `unblock_cancellable` / `.cancel()` cannot
/// false-GREEN the presence assertions (the AP#15 idiom — this banner names both
/// tokens). Simple two-state scanner; sufficient for signature + call-site
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to rustfmt line-wrapping / multi-line generic bounds + where-clauses.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-async source file
/// (relative to this crate's manifest dir).
fn async_src_norm(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    normalize_ws(&strip_comments(&read_source_or_empty(abs.as_str())))
}

/// The signature window of a free fn: the substring from `needle` (e.g.
/// `pub fn unblock_cancellable`) up to (not including) the first `{` after it —
/// i.e. the generics + args + return type + `where` clause, but NOT the body.
/// Returns `None` if the needle is absent. Because the return type / where clause
/// use `<…>` / `->` (never `{`), the first `{` after the fn keyword is the body
/// brace, so the window is exactly the signature.
fn fn_signature_window<'a>(src: &'a str, needle: &str) -> Option<&'a str> {
    let start = src.find(needle)?;
    let after = &src[start..];
    let brace = after.find('{').unwrap_or(after.len());
    Some(&after[..brace])
}

/// True iff `src` (comment-stripped, ws-normalized) contains a `Drop for …`
/// impl block whose BODY contains a real `.cancel(` or `request_cancel` call.
/// Scans EVERY `… Drop for …` impl occurrence and brace-matches each block, so a
/// bare `impl Drop for X {}` (empty body) or a `.cancel()` elsewhere in the file
/// does NOT green it — the cancel call must live INSIDE a `Drop` impl block. This
/// is the "not a bare string" pin: it requires the REAL drop→cancel wiring.
///
/// The anchor is `Drop for` (NOT `impl Drop for`) so a GENERIC drop impl on the
/// returned future — `impl<T> Drop for UnblockCancellable<T>`, the natural shape
/// (the future struct is generic, mirroring `unblock`'s private `Unblock<T>`) —
/// is matched; anchoring on the literal `impl Drop for` would miss the `<T>` and
/// leave the witness un-greenable by the planned mechanism.
fn a_drop_impl_body_fires_cancel(src: &str) -> bool {
    let needle = "Drop for";
    let bytes = src.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = src[search_from..].find(needle) {
        let hit = search_from + rel;
        // Find the block open-brace after this `impl Drop for …` header.
        if let Some(open_rel) = src[hit..].find('{') {
            let open = hit + open_rel;
            // Brace-walk to the matching close (depth returns to 0).
            let mut depth = 0usize;
            let mut end = open;
            let mut j = open;
            while j < bytes.len() {
                match bytes[j] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = j;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let block = &src[open..=end.min(bytes.len().saturating_sub(1))];
            if block.contains(".cancel(") || block.contains("request_cancel") {
                return true;
            }
            // Advance past this block and keep scanning for another `impl Drop`.
            search_from = end.max(hit + needle.len());
        } else {
            break;
        }
    }
    false
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED (a): `pub fn unblock_cancellable` exists, its WORKER receives a
// `CancelFlag` (`F: FnOnce(CancelFlag) -> …`, NOT a bare `FnOnce()`), and it
// RETURNS A FUTURE — mirroring `spawn_blocking_cancellable` (worker bound) +
// `unblock` (future return). On HEAD the symbol is entirely absent.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn unblock_cancellable_declares_flag_receiving_worker_and_future_return() {
    let src = async_src_norm("src/unblock.rs");

    // Right-reason guard: distinguish "file absent / moved" from a present-but-
    // unchanged source, so a setup gap reads as a clear message.
    assert!(
        !src.is_empty(),
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/unblock.rs could \
         not be read (absent/moved) — expected to exist on this tree. RE-DERIVE \
         the path."
    );

    // Precondition: `unblock` (the existing zero-arg-worker offload) is still
    // here — so this witness is pinned against the right file/module.
    assert!(
        src.contains("pub fn unblock<") || src.contains("pub fn unblock <"),
        "precondition: crates/openapp-async/src/unblock.rs must still declare the \
         existing `pub fn unblock<…>` offload (the sibling `unblock_cancellable` \
         extends). Not found — the module was renamed/moved; RE-DERIVE."
    );

    // The signature window of the NEW fn (generics + args + return + where, up to
    // the body brace). Absent today → RED at the genuine presence assertion.
    let sig = fn_signature_window(&src, "pub fn unblock_cancellable");
    assert!(
        sig.is_some(),
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/unblock.rs must \
         declare `pub fn unblock_cancellable` — the cancellable offload primitive \
         SEC-5 adds so a dropped fetch stops leaking its `spawn_blocking` worker \
         for the full timeout (ARCHITECTURE.md §13.5 dec 7; the leak is restated \
         at src/unblock.rs:40-43). ABSENT on HEAD (grep `unblock_cancellable` = 0, \
         checked comment-stripped). Land card 05a. (Green ONLY by landing the real \
         fn — a doc-comment mention does not count.)"
    );
    let sig = sig.unwrap();

    // (a.1) The worker receives the flag: `FnOnce(CancelFlag)` (by value, matching
    // `spawn_blocking_cancellable`'s `F: FnOnce(CancelFlag)` at lib.rs:339) — and
    // NOT a bare `FnOnce()`. Tolerate a by-ref `&CancelFlag` form AND a
    // `crate::`-qualified path (a maker who omits `use crate::CancelFlag;` writes
    // the fully-qualified `FnOnce(crate::CancelFlag)`) — both name the same type.
    let worker_receives_flag = sig.contains("FnOnce(CancelFlag")
        || sig.contains("FnOnce(&CancelFlag")
        || sig.contains("FnOnce(& CancelFlag")
        || sig.contains("FnOnce(crate::CancelFlag")
        || sig.contains("FnOnce(crate :: CancelFlag")
        || sig.contains("FnOnce(&crate::CancelFlag")
        || sig.contains("FnOnce(& crate :: CancelFlag");
    assert!(
        worker_receives_flag,
        "phase7.4-security SEC-5 (05a): `unblock_cancellable`'s WORKER must \
         receive a `CancelFlag` so the offloaded body can poll `is_cancelled()` \
         and bail — the worker bound must be `F: FnOnce(CancelFlag) -> …` \
         (mirroring `spawn_blocking_cancellable`, src/lib.rs:339), NOT the bare \
         zero-arg `FnOnce()` `unblock` uses (src/unblock.rs:90). Without the flag \
         arg the worker can never observe a cancel request — the SEC-5 mechanism \
         would be un-wireable. Got signature window: `{sig}`."
    );

    // (a.2) It returns a FUTURE — mirroring `unblock`'s `-> impl Future<Output =
    // T>` (src/unblock.rs:87). The worker's output is the result-bearing payload
    // (fetch → `Result<Response, NetError>`); the async layer stays generic, so
    // we pin "returns a future", not a literal `Result` (over-prescribing the
    // Output would make the natural generic impl un-greenable).
    assert!(
        sig.contains("->") && sig.contains("Future"),
        "phase7.4-security SEC-5 (05a): `unblock_cancellable` must RETURN A FUTURE \
         (the awaitable worker-offload result), mirroring `unblock`'s \
         `-> impl Future<Output = T> + 'static` at src/unblock.rs:87. Its \
         signature must carry a `-> … Future …` return (the worker's output is \
         the result-bearing payload — fetch instantiates `Result<Response, \
         NetError>` with the new `Cancelled` arm). Got signature window: `{sig}`."
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED (b): the future RETURNED by `unblock_cancellable` has an `impl Drop`
// guard whose body FIRES the flag (`.cancel()` / `request_cancel`) — so dropping
// the fetch future requests cooperative cancel (the drop→cancel wiring). On HEAD
// `src/unblock.rs` has NO `Drop` impl at all (the `Unblock<T>` future's only
// impl is `impl<T> Future`); this is the exact gap §13.5 dec 7 names.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn returned_future_drop_guard_fires_cancel() {
    let src = async_src_norm("src/unblock.rs");
    assert!(
        !src.is_empty(),
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/unblock.rs could \
         not be read (absent/moved) — RE-DERIVE the path."
    );

    assert!(
        a_drop_impl_body_fires_cancel(&src),
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/unblock.rs must \
         contain an `impl Drop for <the future unblock_cancellable returns>` whose \
         body FIRES the cancel flag — a real `.cancel()` (CancelFlag::cancel, \
         src/lib.rs:171) or `request_cancel` call INSIDE the `Drop` block. This is \
         the load-bearing SEC-5 wiring: DROPPING the returned future (the UI \
         dropping the `Resource`) requests cooperative cancel, so the UreqClient \
         chunked-read loop (crates/openapp-net/src/ureq_client.rs ~178-189) bails \
         between 64 KiB chunks instead of leaking the worker for the full timeout. \
         On HEAD `unblock`'s returned `struct Unblock<T>` (src/unblock.rs:123) has \
         NO `Drop` impl — its only impl is `impl<T> Future for Unblock<T>` \
         (src/unblock.rs:127); dropping it merely abandons the await (the leak \
         §13.5 dec 7 names, restated at src/unblock.rs:40-43). Land card 05a's \
         drop-guard. (The cancel call must live INSIDE a `Drop` impl block — a \
         bare file-wide `cancel` mention, an empty `Drop` body, or a `.cancel()` \
         elsewhere does NOT satisfy this; checked comment-stripped + brace-scoped.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED (+ lib.rs pub use): `unblock_cancellable` is re-exported from the
// crate root beside `pub use unblock::unblock;` (src/lib.rs:77), so the public
// surface actually exposes it. On HEAD only `unblock` is re-exported.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn unblock_cancellable_reexported_from_crate_root() {
    let lib = async_src_norm("src/lib.rs");
    assert!(
        !lib.is_empty(),
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/lib.rs could not \
         be read (absent/moved) — RE-DERIVE the path."
    );

    // Precondition: the existing `unblock` re-export anchor is still here.
    assert!(
        lib.contains("pub use unblock::"),
        "precondition: crates/openapp-async/src/lib.rs must still re-export from \
         the `unblock` module (`pub use unblock::…`, src/lib.rs:77). Not found — \
         RE-DERIVE."
    );

    // Accept the standalone form `pub use unblock::unblock_cancellable;` OR a
    // grouped `pub use unblock::{unblock, unblock_cancellable};` — either exposes
    // the symbol at the crate root. Comment-stripped, so a doc mention won't count.
    let reexported = lib.contains("unblock::unblock_cancellable")
        || (lib.contains("pub use unblock::{") && lib.contains("unblock_cancellable"));
    assert!(
        reexported,
        "phase7.4-security SEC-5 (05a): crates/openapp-async/src/lib.rs must \
         re-export `unblock_cancellable` at the crate root, beside \
         `pub use unblock::unblock;` (src/lib.rs:77) — otherwise the new offload \
         primitive is not reachable by `openapp-net::fetch`. On HEAD only \
         `unblock` is re-exported. Land the re-export in card 05a. (Green ONLY by \
         landing the real `pub use` — checked comment-stripped.)"
    );
}
