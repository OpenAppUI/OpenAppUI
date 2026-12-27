//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — source-presence witness for the Phase 5.2 (AsyncResource
//! add-on) async cancellation-handle public API.
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase5.2 p5-2-2 (Card A — cancellation handle).**
//! This file lands on `main` UN-`#[ignore]`'d and STAYS RED until the execution
//! card wires the production API. RED is the entire mechanism here — a
//! falsifiable, executable acceptance gate that proves the documented-but-absent
//! cancellation surface genuinely does not exist yet. DO NOT add `#[ignore]`,
//! delete this file, comment it out, or weaken/invert any assertion. The ONLY
//! sanctioned green is the production code landing the spec'd signatures (see
//! "How it GREENS" below).
//!
//! Registry: docs/build/phase5.2/INDEX2.md (RED-test registry + card p5-2-2).
//! Scoping:  docs/build/phase5.2/ASYNC_RESOURCE_SCOPING.md (Card A row of the
//!           "v0.1 scope" table + the "Witness targets" table).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins
//! ────────────────────────────────────────────────────────────────────────
//!
//! The AsyncResource add-on's foundational card (`p5-2-2`, Card A, crate
//! `openapp-async`) un-freezes the deferred channel-bridge handle by giving the
//! spawner a *cancellation surface*:
//!
//! - **`spawn_local` returns a DROPPABLE cancellation handle** (not `()` as it
//!   does today). Dropping the handle cancels the future at its next await
//!   (drop the future → drop glue runs the captured `Drop`s, the spawner sheds
//!   the task). The handle type is the primitive `Resource`'s scope-tied
//!   disposal (Card E, `p5-2-6`) later drops to abort an in-flight fetch.
//! - **`spawn_blocking` grows a cooperative cancel-flag surface.** A worker
//!   thread cannot be preempted (the dossier's locked non-goal #1 — cooperative
//!   only), so the spec is a cancel FLAG the worker body polls and a handle that
//!   *requests* cancellation (sets the flag). This is the honest cooperative
//!   contract, not true preemption.
//!
//! Both signatures live in `crates/openapp-async/src/lib.rs` beside the existing
//! free-fn ergonomic surface (`spawn_local`/`spawn_blocking`/`main_thread_post`/
//! `drain_main_thread_queue`).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! ────────────────────────────────────────────────────────────────────────
//!
//! The cancellation-handle TYPE and the `spawn_blocking` cancel-flag surface are
//! an ABSENT-but-specified API. A behavioral RED that *constructs* the handle,
//! drops it, and observes the cancellation cannot COMPILE — the handle type does
//! not exist yet, so naming it is a compile error, and a COMPILE error is the
//! WRONG-reason RED (it never runs to assert a downstream observable). Per the
//! house GREENFIELD source-presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! "RED tests on `main` are the point"; precedents
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_suspend_show_api.rs` and
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_2_splitview_resize_api.rs`) this
//! witness instead reads the crate SOURCE at runtime via `std::fs`, STRIPS
//! comments first (so a doc-comment or `//`/`/* */` mention of the spec cannot
//! false-GREEN it), normalizes whitespace (so rustfmt line-wrapping cannot break
//! the match), and asserts the FULL spec'd signature shape is present. It
//! references NO `openapp-async` symbol (only `std::fs` + `env!`), so it COMPILES
//! and RUNS today, and FAILS today at the genuine presence assertion because the
//! cancellation surface is genuinely absent — NOT a compile error, NOT a
//! missing-file panic (the reader is defensive: an absent file yields an empty
//! string so the assertion fails with a clear message, never an `unwrap` panic).
//!
//! The BEHAVIORAL gate for this card — dropping a real `spawn_local` handle
//! leaves a spy `AtomicBool` UNSET after the await (future cancelled at the
//! await) — is the SEPARATE `tests/seam_p5_2_spawn_cancel_handle.rs` witness,
//! authored once the handle type can compile. THIS file pins ONLY the public
//! API surface shape: the signature/return-type drift a behavioral test cannot
//! witness (an absent type cannot be named in code without a compile error).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth RE-DERIVED on this tree against HEAD)
//! ────────────────────────────────────────────────────────────────────────
//!
//! `crates/openapp-async/src/lib.rs` on HEAD:
//!   - `:140` — `pub fn spawn_local<F: std::future::Future<Output = ()> + 'static>(fut: F) {`
//!     — returns `()` (the signature has NO `->`; the body ends `;}` after the
//!     `with_spawner` dispatch). No droppable handle is returned.
//!   - `:156` — `pub fn spawn_blocking<F: FnOnce() + Send + 'static>(work: F) {`
//!     — returns `()`; the closure receives NO cancel-flag argument and there is
//!     no companion cancel-flag / cancel-handle type.
//! A workspace grep for a `CancelHandle` / `SpawnHandle` / `CancelFlag` /
//! `CancelToken` cancellation type in `openapp-async/src` returns nothing.
//! (Re-derived 2026-06-17; the dossier's relayed `:140/:156` citations match.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When p5-2-2 lands the cancellation handle (a `spawn_local` return type that
//! is not `()` + a `spawn_blocking` cooperative-cancel surface), these
//! assertions flip GREEN. Reverting that production code — restoring
//! `spawn_local`'s `-> ()` and removing the cancel-flag surface — must RE-RED
//! this witness. That is the falsifiable acceptance gate: the assertions track
//! the genuine API-presence in source, not a return-value/trace/`NextWake`
//! proxy. Comment-stripping ensures a doc-comment mention of the future API
//! alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring p5-2-2 specifies.
//! ────────────────────────────────────────────────────────────────────────

/// Read a file relative to a base dir; an ABSENT file yields an EMPTY string
/// (NOT a panic) so a moved/renamed `src/lib.rs` fails the downstream presence
/// assertion with a clear message rather than an `unwrap` panic (right-reason
/// RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of the cancellation surface cannot false-GREEN
/// the presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to rustfmt line-wrapping / multi-line generic bounds in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-async source file
/// (relative to this crate's manifest dir).
fn async_src_norm(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    normalize_ws(&strip_comments(&read_source_or_empty(abs.as_str())))
}

/// Whole comment-stripped + normalized `openapp-async/src/` tree, so a
/// cancellation TYPE the maker puts in a sibling module (e.g. `src/cancel.rs`)
/// is still seen. Walks the `src/` dir one level deep (the crate is flat).
fn async_src_tree_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    if let Ok(entries) = std::fs::read_dir(&src_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(contents) = std::fs::read_to_string(&path) {
                    combined.push_str(&contents);
                    combined.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&combined))
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase5.2 p5-2-2): `pub fn spawn_local` must return a DROPPABLE
// cancellation handle — NOT `()` as on HEAD. ASYNC_RESOURCE_SCOPING.md Card A:
// "`spawn_local` returns a droppable handle whose drop cancels the future at its
// next await". The genuine presence-of-a-return-type is the band-aid-immune
// observable: today the signature has no `->`.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn spawn_local_returns_droppable_cancel_handle() {
    let norm = async_src_norm("src/lib.rs");

    // Right-reason guard: distinguish "file absent / moved" from a present-but-
    // unchanged signature, so a setup gap reads as a clear message rather than a
    // confusing substring miss.
    assert!(
        !norm.is_empty(),
        "phase5.2 p5-2-2: crates/openapp-async/src/lib.rs could not be read \
         (absent/moved) — expected to exist on this tree. RE-DERIVE the path."
    );

    // Precondition: pin the right function so this cannot vacuously pass over an
    // unrelated `-> ` elsewhere in the file. The generic param + `(fut:` segment
    // identify the public free fn (matches HEAD `:140`, rustfmt-stable modulo
    // whitespace which is normalized away).
    let sig_start = norm.find("pub fn spawn_local<F:");
    assert!(
        sig_start.is_some(),
        "precondition: crates/openapp-async/src/lib.rs must still declare the \
         public free fn `pub fn spawn_local<F: ...>(fut: F)` (the spawn ergonomic \
         surface). Not found — the function was renamed/moved; RE-DERIVE."
    );
    let sig_start = sig_start.unwrap();

    // The HEAD signature is `...(fut: F) {` — returns unit, NO `->` between the
    // closing arg paren and the opening body brace. Card A must insert a return
    // type: `...(fut: F) -> <Handle> {`. We inspect the signature window from the
    // fn keyword up to its opening body brace and require an `->` arrow inside
    // it. This is the genuine, band-aid-immune observable: a `()` return cannot
    // satisfy it; only a real declared handle type can.
    let after = &norm[sig_start..];
    let brace = after.find('{').unwrap_or(after.len());
    let signature = &after[..brace];
    assert!(
        signature.contains("->"),
        "phase5.2 p5-2-2 (ASYNC_RESOURCE_SCOPING.md Card A): \
         `crates/openapp-async/src/lib.rs` `pub fn spawn_local` must RETURN a \
         droppable cancellation handle (a return type, i.e. an `->` in its \
         signature) instead of `()`. On HEAD the signature is `(fut: F) {{` with \
         NO return arrow — the future cannot be cancelled because there is no \
         handle to drop. Land the Card-A handle return type. Got signature: \
         `{signature}`. (Comments are stripped before matching, so a doc-comment \
         mention does not count; green ONLY by landing the real return type.)"
    );

    // Band-aid guard: the maker MUST NOT green this by adding a meaningless
    // `-> ()` (which would satisfy a naive `->` check while still being
    // uncancellable). Require the declared return type to NOT be the unit type.
    let ret = signature.split("->").nth(1).unwrap_or("").trim();
    assert!(
        !ret.starts_with("()"),
        "phase5.2 p5-2-2: `spawn_local`'s return type must be a real droppable \
         cancellation handle, NOT `-> ()` (a unit return is uncancellable and is \
         a band-aid, AP#18 — it does not satisfy Card A). Got return type \
         `{ret}`."
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase5.2 p5-2-2): the crate must declare a cancellation HANDLE /
// FLAG type (the thing `spawn_local`'s return / a `Resource` scope-disposal
// drops, and the thing `spawn_blocking`'s worker polls cooperatively). On HEAD
// no such type exists anywhere in `openapp-async/src/`.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn cancellation_handle_type_declared() {
    let tree = async_src_tree_norm();

    assert!(
        !tree.is_empty(),
        "phase5.2 p5-2-2: crates/openapp-async/src/ produced no readable Rust \
         source — expected to exist on this tree. RE-DERIVE the path."
    );

    // The maker owns the exact type NAME; pin a tolerant family of the
    // spec-mandated cancellation vocabulary so the witness does not over-
    // prescribe one name while still requiring a GENUINE cancellation type to
    // exist (not just a doc mention — comments are stripped). The handle/flag is
    // the droppable thing Card E (`p5-2-6`) later drops on scope disposal.
    let declares_cancel_type = ["struct Cancel", "struct SpawnHandle", "struct TaskHandle"]
        .iter()
        .any(|needle| tree.contains(needle))
        || tree.contains("pub struct CancelFlag")
        || tree.contains("pub struct CancelHandle")
        || tree.contains("pub struct CancelToken")
        || tree.contains("pub struct SpawnHandle")
        || tree.contains("pub struct TaskHandle")
        // tolerate an enum/type-alias form too
        || tree.contains("enum Cancel")
        || tree.contains("type CancelFlag")
        || tree.contains("type CancelHandle");
    assert!(
        declares_cancel_type,
        "phase5.2 p5-2-2 (ASYNC_RESOURCE_SCOPING.md Card A): crates/openapp-async \
         must declare a cancellation handle/flag type — the droppable thing \
         `spawn_local` returns and a `Resource`'s scope-tied disposal (Card E) \
         later drops to abort an in-flight fetch, plus the cooperative cancel \
         FLAG `spawn_blocking`'s worker body polls. No `Cancel*`/`*Handle` \
         cancellation type exists in `openapp-async/src/` on HEAD. Land the \
         Card-A type. (Comments stripped before matching; green ONLY by landing \
         the real type.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase5.2 p5-2-2): `spawn_blocking` must grow a COOPERATIVE
// cancel-flag surface — the honest contract for a thread that cannot be
// preempted (dossier non-goal #1). The worker either receives a cancel flag it
// can poll OR a companion cancellable-spawn fn is added; either way the public
// `spawn_blocking` surface must expose a cancellation point. On HEAD the
// closure receives NO flag and there is no cooperative-cancel companion.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn spawn_blocking_exposes_cooperative_cancel_surface() {
    let lib = async_src_norm("src/lib.rs");
    let tree = async_src_tree_norm();

    assert!(
        !lib.is_empty(),
        "phase5.2 p5-2-2: crates/openapp-async/src/lib.rs could not be read \
         (absent/moved) — RE-DERIVE the path."
    );

    // Pin the right function (HEAD `:156`): `pub fn spawn_blocking<F: FnOnce() ...`.
    assert!(
        lib.contains("pub fn spawn_blocking<F:"),
        "precondition: crates/openapp-async/src/lib.rs must still declare \
         `pub fn spawn_blocking<F: ...>` — not found; RE-DERIVE."
    );

    // The HEAD closure bound is exactly `F: FnOnce() + Send + 'static` — a
    // ZERO-argument closure, so the worker body has NO way to observe a cancel
    // request. Card A's cooperative-cancel surface makes the cancellation point
    // reachable. The maker owns the exact shape; accept ANY of the honest
    // cooperative forms, but require the surface to genuinely appear:
    //
    //   (a) `spawn_blocking`'s closure now RECEIVES a cancel handle/flag arg, i.e.
    //       its bound becomes `FnOnce(<CancelFlag>)` (an arg between the `(` and
    //       `)`), OR
    //   (b) a companion cancellable-spawn free fn is added
    //       (`spawn_blocking_cancellable` / `spawn_blocking_with_cancel` / a
    //       `*_cancellable` sibling), OR
    //   (c) a cooperative-cancel METHOD exists on the cancel handle/flag type
    //       (`fn is_cancelled` / `fn cancel` / `fn cancelled` — the flag the
    //       worker polls).
    //
    // At least ONE must hold; today none does (the only `FnOnce()` is the empty
    // bound, there is no `*cancellable*` fn, and no cancel-flag method exists).
    let closure_takes_flag = lib.contains("pub fn spawn_blocking<F: FnOnce(")
        && !lib.contains("pub fn spawn_blocking<F: FnOnce()");
    let cancellable_companion = tree.contains("fn spawn_blocking_cancellable")
        || tree.contains("fn spawn_blocking_with_cancel")
        || tree.contains("fn spawn_cancellable")
        || tree.contains("spawn_blocking_with_cancel(")
        || tree.contains("_cancellable(");
    let flag_poll_method = tree.contains("fn is_cancelled")
        || tree.contains("fn cancelled")
        || tree.contains("fn is_canceled")
        || tree.contains("fn cancel(");

    assert!(
        closure_takes_flag || cancellable_companion || flag_poll_method,
        "phase5.2 p5-2-2 (ASYNC_RESOURCE_SCOPING.md Card A; non-goal #1 — \
         cooperative-only): crates/openapp-async must expose a COOPERATIVE \
         cancel surface for `spawn_blocking` (a worker thread cannot be \
         preempted, so cancellation is a flag the body polls). On HEAD the \
         closure bound is the zero-arg `FnOnce() + Send + 'static` — the worker \
         can never observe a cancel request, and there is no cancellable \
         companion fn and no cancel-flag poll method. Land Card A's cooperative \
         surface (the closure takes a cancel flag, OR a `spawn_blocking_*cancel*` \
         companion fn, OR a `fn is_cancelled`/`fn cancel` on the flag type). \
         (Comments stripped before matching; green ONLY by landing the real \
         surface — AP#18 revert-replay re-REDs it.)"
    );
}
