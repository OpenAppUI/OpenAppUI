//! SEC-5 · SOURCE-PRESENCE witness — cooperative mid-transfer cancel plumbing.
//! (phase7.4-security, entry SEC-5; greenfield COMPANION to the behavioral
//!  drop-path witness — the sibling `AtomicUsize` chunk-count witness that fires
//!  the CancelFlag mid-body and asserts the worker read loop STOPS promptly.)
//!
//! ================= INTENTIONAL RED (is_red = true) ==========================
//! EXPECTED TO FAIL until phase7.4-security **SEC-5 (card 05b —
//! cancellable-read-loop: the `NetError::Cancelled` variant + its `variant_name`
//! arm, the read-loop `is_cancelled()` bail, and `fetch`'s `unblock_cancellable`
//! routing)**. This witness is committed to the phase branch
//! (`phase7.4-security-plan`) UN-`#[ignore]`'d and STAYS RED until the production
//! wiring greens it — that is the entire mechanism, per WORKFLOW_PLANNING_GUIDE
//! §"RED tests are the point — branch-housed reds gate the merge". Greening it by
//! execution is the gate for merging the phase branch to `main`; a `#[ignore]` or
//! a hacked green is unacceptable. (This is the branch-housed successor to the
//! former "RED tests on `main` are the point" section — same DO-NOT protection.)
//!
//! WHY A SOURCE-PRESENCE COMPANION (not the whole story of SEC-5). The planned
//! mechanism makes `fetch`'s worker offload cooperatively cancellable end-to-end
//! (ARCHITECTURE.md §13.5 decision 7): dropping the `fetch` future fires a
//! `CancelFlag`, and the UreqClient chunked-read loop consults `is_cancelled()`
//! between 64 KiB chunks and bails to a new `NetError::Cancelled`. The BEHAVIORAL
//! half witnesses the STOP directly — a spy `AtomicUsize` on chunks-read stays
//! bounded after cancel. But that behavioral observable CANNOT surface these
//! particular pieces: when the future is DROPPED, its `Result` (and therefore any
//! `NetError::Cancelled` value) is discarded unobserved, and the offload-routing +
//! the enum arm never reach a caller-visible value. So the drop path never
//! "surfaces" the Cancelled variant, its `variant_name` arm, the read-loop
//! `is_cancelled()` bail, or the `unblock_cancellable` offload — those pieces are
//! pinned HERE, as executable source-presence gates on the COMMENT-STRIPPED
//! production text. This is the standard AP#15-companion idiom: a behavioral
//! witness for the observable effect, plus a source-presence companion for the
//! wiring the observable cannot reach. It references NO crate symbols — it reads
//! the production SOURCE TEXT via `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it
//! compiles under ANY feature set and can never regress into a compile-gap
//! false-RED. (The sibling SEC-3 W1 `sec3_https_only_downgrade_seam.rs` is the
//! same is_red=true source-presence idiom.)
//!
//! THE GAP (RED today — grep-verified: zero `Cancelled`, zero `is_cancelled`,
//! zero `unblock_cancellable` in `crates/openapp-net/src`):
//!   (a) crates/openapp-net/src/error.rs:16-64 — the `pub enum NetError` has NO
//!       `Cancelled` variant, and its `variant_name` match at
//!       crates/openapp-net/src/error.rs:73-85 has NO `Cancelled => "Cancelled"`
//!       arm (it ends at `Encoding { .. } => "Encoding"`).
//!   (b) crates/openapp-net/src/ureq_client.rs:178-189 — the chunked read loop
//!       (`loop { let n = reader.read(&mut chunk) … }`) reads to EOF or the
//!       `TooLarge` cap with NO cooperative-cancel check; a dropped Resource
//!       therefore leaks the `spawn_blocking` worker for the whole
//!       `timeout_global` deadline.
//!   (c) crates/openapp-net/src/lib.rs:104 — `fetch` offloads via
//!       `openapp_async::unblock(move || fetch_blocking(&request)).await`, whose
//!       rustdoc (crates/openapp-net/src/lib.rs:82-86) documents the exact leak:
//!       "Dropping the future abandons the await; the worker transfer still runs
//!       to completion and its result is dropped." That is §13.5 dec 7's leak.
//!
//! WHAT GREENS IT (the SEC-5 card-05b wiring), design-agnostic:
//!   (a) add a `Cancelled` variant to `NetError` (mirroring the unit variant
//!       `Timeout`) and a `NetError::Cancelled => "Cancelled"` arm to
//!       `variant_name`;
//!   (b) thread cooperative cancel into `UreqClient`'s read loop (either an
//!       `execute_cancellable(&self, request, cancel: &CancelFlag)` override OR a
//!       cancel param on `execute`) so the `loop { … }` calls `cancel.is_cancelled()`
//!       between chunks and returns `Err(NetError::Cancelled)`;
//!   (c) route `fetch`'s offload through `openapp_async::unblock_cancellable(…)`
//!       (the new drop→cancel offload) instead of the non-cancellable `unblock`.
//! `openapp-async` already ships the `CancelFlag` / `is_cancelled()` /
//! `spawn_blocking_cancellable` surface (crates/openapp-async/src/lib.rs); card
//! 05b adds `unblock_cancellable` and this net-side wiring. NOTE the cross-touch
//! with the fix wave's Card 1 (ureq_client.rs read loop) and error.rs — sequence
//! SEC-5 to base on the post-fix tree.
//!
//! BAND-AID IMMUNITY / MUTATION RESISTANCE (AP#15). Every arm runs against the
//! COMMENT-STRIPPED source (a `//`/`///`/`//!` doc-prose mention of `Cancelled`,
//! `is_cancelled`, or `unblock_cancellable` can NEVER false-green a check — the
//! stripper is itself gated by an in-file self-test). Arm (a) pins BOTH the enum
//! declaration (a `Cancelled` token inside the `enum NetError { … }` body, not
//! merely somewhere in the file) AND the exact `variant_name` arm shape
//! `Cancelled => "Cancelled"`, so a Display-only mention cannot green it. Arm (b)
//! pins the `is_cancelled(` check WITHIN the read-loop region (from the read
//! `loop {` onward) AND the `Cancelled` bail target it returns to, with a
//! `reader.read(` control proving the read loop still exists — so the check is
//! anchored to the read path, not a stray token. Arm (c) pins the
//! `unblock_cancellable(` OFFLOAD-CALL form (not the bare `unblock`), with an
//! `.await` control proving the offload structure persists.
//!
//! AP#18 REVERT-REPLAY. After SEC-5 greens this, reverting any part re-REDs its
//! arm: drop the `Cancelled` variant/arm → arm (a) RED; drop the read-loop
//! `is_cancelled()` bail → arm (b) RED; route `fetch` back through `unblock`
//! (drop `unblock_cancellable`) → arm (c) RED. A green here therefore cannot be
//! faked without the genuine, drop-cancellable wiring the behavioral sibling
//! observes.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT comment it out. DO NOT
//! weaken or invert its assertions. Its RED status is NOT a CI failure to be
//! "fixed" by editing the test — it is the executable acceptance gate for SEC-5
//! card 05b, greened ONLY by landing the production wiring described above, never
//! by editing the test.
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)
//!
//! Hermetic: reads three production source files from disk via
//! `env!("CARGO_MANIFEST_DIR")` — no crate symbols, no sockets, no external net,
//! no feature gate (compiles under any feature set).

use std::fs;
use std::path::PathBuf;

// ==========================================================================
// Source access + comment stripping.
//
// error.rs / ureq_client.rs / lib.rs use only line/doc comments (`//`, `///`,
// `//!`) — verified: zero `/*` in any of the three — so a line-comment stripper
// that respects string/char-literal state is sufficient (mirrors the sibling
// `sec3_https_only_downgrade_seam.rs` idiom). Stripping doc PROSE ensures an
// identifier merely *mentioned in a comment* cannot false-satisfy a PRESENT
// check, while a real identifier in CODE is preserved and caught.
// ==========================================================================

fn crate_src(rel: &str) -> PathBuf {
    // CARGO_MANIFEST_DIR == <workspace>/crates/openapp-net
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn read(path: &PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Strip a `//`-line-comment (incl. `///` / `//!`) from a single source line,
/// respecting that `//` inside a string/char literal is NOT a comment (tracks
/// `"`/`'` state with backslash escaping).
fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut in_char = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        match c {
            '\\' if in_str || in_char => escaped = true,
            '"' if !in_char => in_str = !in_str,
            '\'' if !in_str => in_char = !in_char,
            '/' if !in_str && !in_char && i + 1 < bytes.len() && bytes[i + 1] as char == '/' => {
                return line[..i].to_string();
            }
            _ => {}
        }
        i += 1;
    }
    line.to_string()
}

/// The comment-stripped source as a single joined string (each original line
/// reduced to its CODE portion). Doc-comment prose can never satisfy a check.
fn code_only(src: &str) -> String {
    src.lines()
        .map(strip_line_comment)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The comment-stripped source with ALL ASCII whitespace removed — a single
/// contiguous token stream. Flattening makes the presence + region checks robust
/// to however rustfmt lays the enum / builder / read loop out (an arm wrapped
/// across lines, spaces around `=>`, a call on its own line, …).
fn flatten(src: &str) -> String {
    code_only(src)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

// ==========================================================================
// Self-test — the stripper is trustworthy (non-vacuity guard). A comment
// mention of a needle is REMOVED; a code use is KEPT. If this regresses, every
// presence assertion below is suspect, so it is gated here.
// ==========================================================================

#[test]
fn strip_comments_removes_prose_keeps_code() {
    let sample = "\
        // TODO: add a Cancelled variant and unblock_cancellable someday\n\
        //! doc: is_cancelled() would go here\n\
        let msg = \"Cancelled => not a real arm\"; // trailing is_cancelled comment\n\
        NetError::Cancelled => \"Cancelled\",\n";
    let flat = flatten(sample);

    // The line-comment mentions of the needles are stripped …
    assert!(
        !flat.contains("addaCancelledvariant"),
        "self-test: the `// TODO: add a Cancelled variant` comment must be stripped"
    );
    assert!(
        !flat.contains("doc:is_cancelled"),
        "self-test: the `//!` doc mention of is_cancelled must be stripped"
    );
    assert!(
        !flat.contains("trailingis_cancelledcomment"),
        "self-test: a trailing `// … is_cancelled` comment must be stripped"
    );
    // … while the REAL code arm survives (the exact shape arm (a) asserts) …
    assert!(
        flat.contains("Cancelled=>\"Cancelled\""),
        "self-test: a real `NetError::Cancelled => \"Cancelled\"` code arm must survive stripping"
    );
    // … and a string literal on a code line is preserved (the `//` inside is not
    // a comment; the trailing real comment after it IS stripped).
    assert!(
        flat.contains("\"Cancelled=>notarealarm\""),
        "self-test: a string literal on a code line must be preserved, not truncated"
    );
}

// ==========================================================================
// Arm (a) — error.rs declares the `Cancelled` NetError variant AND its
// `variant_name` match has the `Cancelled => "Cancelled"` arm.
// ==========================================================================

#[test]
fn error_declares_cancelled_variant_and_variant_name_arm() {
    let flat = flatten(&read(&crate_src("src/error.rs")));

    // The variant DECLARATION lives in the `enum NetError { … }` body — bracketed
    // by the enum opener and the inherent `impl NetError` block that follows it.
    // Asserting the token inside THIS region (not merely somewhere in the file)
    // pins the variant declaration specifically, distinct from the arm / Display.
    let enum_start = flat
        .find("enumNetError{")
        .expect("SEC-5 arm (a): `enum NetError {` must exist in error.rs");
    let impl_start = flat
        .find("implNetError")
        .expect("SEC-5 arm (a): `impl NetError` (the variant_name impl) must exist in error.rs");
    let enum_body = &flat[enum_start..impl_start];

    assert!(
        enum_body.contains("Cancelled"),
        "SEC-5 arm (a) (RED until card 05b): `pub enum NetError` \
         (crates/openapp-net/src/error.rs:16-64) declares NO `Cancelled` variant — a dropped \
         mid-transfer fetch has no owned error to report the cooperative-cancel bail. Add a \
         `Cancelled` variant (mirroring the unit variant `Timeout`)."
    );

    // The `variant_name` arm maps the variant to the static name `"Cancelled"`.
    // Flattened, the arm `NetError::Cancelled => \"Cancelled\",` contains the
    // needle `Cancelled=>\"Cancelled\"`. Distinct from the Display arm, which
    // maps to a sentence (`=> write!(…)`), so a Display-only mention can't green.
    assert!(
        flat.contains("Cancelled=>\"Cancelled\""),
        "SEC-5 arm (a) (RED until card 05b): `NetError::variant_name` \
         (crates/openapp-net/src/error.rs:73-85) has NO `Cancelled => \"Cancelled\"` arm (it ends \
         at `Encoding {{ .. }} => \"Encoding\"`), so the redaction-safe emit cannot name the new \
         failure mode. Add the arm so the drop→cancel path reports `\"Cancelled\"` by name."
    );
}

// ==========================================================================
// Arm (b) — ureq_client.rs's chunked read loop consults `is_cancelled()` and
// bails to `Cancelled`. Design-agnostic: matches an `execute_cancellable`
// override OR a cancel param on `execute` — either way the check lands inside
// the read `loop { … }`, so the region "from the read loop onward" must carry it.
// ==========================================================================

#[test]
fn ureq_client_read_loop_checks_is_cancelled_and_bails_to_cancelled() {
    let flat = flatten(&read(&crate_src("src/ureq_client.rs")));

    // CONTROL (green now + after): the chunked read loop still exists. This keeps
    // the region below meaningful — the cancel check must live where the bytes
    // are actually read, not in some unrelated corner.
    assert!(
        flat.contains("reader.read("),
        "SEC-5 arm (b) control: ureq_client.rs must still contain the chunked read loop \
         (`reader.read(&mut chunk)`) — the read path the cooperative cancel check belongs to \
         (crates/openapp-net/src/ureq_client.rs:178-189)."
    );

    // Region = from the read `loop {` onward (to EOF). The cooperative-cancel
    // check lands INSIDE this loop under either planned design; today the region
    // carries neither `is_cancelled(` nor a `Cancelled` bail.
    let loop_start = flat
        .find("loop{")
        .expect("SEC-5 arm (b): the read `loop {` must exist in ureq_client.rs:178");
    let read_region = &flat[loop_start..];

    assert!(
        read_region.contains("is_cancelled("),
        "SEC-5 arm (b) (RED until card 05b): the UreqClient chunked read loop \
         (crates/openapp-net/src/ureq_client.rs:178-189) never consults `is_cancelled()` between \
         chunks, so a dropped Resource leaks the `spawn_blocking` worker for the whole \
         `timeout_global` deadline (§13.5 dec 7). Thread a `CancelFlag` (an `execute_cancellable` \
         override or a cancel param on `execute`) and check `cancel.is_cancelled()` between the \
         64 KiB chunks."
    );

    assert!(
        read_region.contains("Cancelled"),
        "SEC-5 arm (b) (RED until card 05b): the read-loop cancel check must RETURN/BREAK to \
         `NetError::Cancelled` — no `Cancelled` bail target exists in ureq_client.rs's read region \
         today. `is_cancelled()` must bail with `Err(NetError::Cancelled)` (or drop the \
         connection to it), so a mid-transfer cancel is a real, owned, reported outcome."
    );
}

// ==========================================================================
// Arm (c) — lib.rs's `fetch` offloads via the cancellable `unblock_cancellable`
// (the drop→cancel offload), not the non-cancellable `unblock`.
// ==========================================================================

#[test]
fn fetch_offloads_via_unblock_cancellable() {
    let flat = flatten(&read(&crate_src("src/lib.rs")));

    // CONTROL (green now + after): `fetch` still offloads to a worker and resumes
    // at an await — the structure the cancellable offload must preserve.
    assert!(
        flat.contains(".await"),
        "SEC-5 arm (c) control: lib.rs `fetch` must still offload the blocking transfer and \
         resume at an `.await` (crates/openapp-net/src/lib.rs:104)."
    );

    assert!(
        flat.contains("unblock_cancellable("),
        "SEC-5 arm (c) (RED until card 05b): `fetch` offloads via the NON-cancellable \
         `openapp_async::unblock(move || fetch_blocking(&request)).await` \
         (crates/openapp-net/src/lib.rs:104), whose rustdoc (lib.rs:82-86) documents the leak \
         (\"the worker transfer still runs to completion and its result is dropped\"). Route the \
         offload through `openapp_async::unblock_cancellable(…)` so DROPPING the future fires the \
         `CancelFlag` the read-loop bail (arm b) observes — closing §13.5 dec 7's worker leak."
    );
}
