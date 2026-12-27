//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 5.2 (add-on) `spawn_local` drop-cancellation handle
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase5.2 p5-2-2** (Card A — the async cancellation
//! handle in `openapp-async`). This file lands on `main` UN-`#[ignore]`'d and
//! STAYS RED until the execution card wires the production handle. RED is the
//! entire mechanism — a falsifiable, executable acceptance gate proving the
//! drop-cancellation contract genuinely does not exist yet. DO NOT add
//! `#[ignore]`, DO NOT delete this file, DO NOT comment it out, DO NOT
//! weaken/invert any assertion. The ONLY sanctioned green is the production code
//! landing the spec'd handle + `Drop`-cancel semantics (see "How it GREENS").
//!
//! Registry: docs/build/phase5.2/INDEX2.md (RED-test registry + card p5-2-2).
//! Scoping:  docs/build/phase5.2/ASYNC_RESOURCE_SCOPING.md (Card A row + the
//!           "Witness targets" table — this is the `seam_p5_2_spawn_cancel_handle.rs`
//!           row, `behavioral-if-feasible`).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins (Card A — `p5-2-2`)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card A makes `spawn_local` return a **droppable cancellation handle** whose
//! `Drop` cancels the spawned `!Send` future at its next await (drop the future →
//! it is never polled again → the work AFTER the suspended await never runs), and
//! adds a **cooperative cancel-flag surface** for `spawn_blocking` (worker threads
//! cannot be preempted — cancellation there is cooperative-only; ASYNC_RESOURCE_
//! SCOPING.md "The deepest honest caveat"). This un-freezes the deferred
//! channel-bridge handle (CRATES.md Crate 16 carve-out).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness — the behavioral observable is INFEASIBLE
//! #   at HEAD (the doctrine fallback, NOT a shortcut)
//! ────────────────────────────────────────────────────────────────────────
//!
//! The Card-A band-aid-immune BEHAVIORAL observable (per the dossier) is: *drop
//! the handle returned by `spawn_local`, and a spy `AtomicBool` that the future
//! would set AFTER an await stays `false` — the future was cancelled at the await
//! before the executor advanced.* That witness is structurally impossible to
//! COMPILE on the current tree, for TWO independent reasons — and a COMPILE error
//! is NOT a valid RED (`docs/build/WORKFLOW_PLANNING_GUIDE.md`, "ABSENT-API
//! witnesses"):
//!
//!   (1) **No handle type exists.** `spawn_local` returns `()` today
//!       (`crates/openapp-async/src/lib.rs:140` —
//!       `pub fn spawn_local<F: std::future::Future<Output = ()> + 'static>(fut: F)`,
//!       no return type). A test that writes `let h = spawn_local(fut); drop(h);`
//!       and expects cancellation binds `h: ()`; dropping `()` cancels nothing.
//!       The handle *type* the behavioral assertion needs cannot be NAMED in code
//!       without a compile error.
//!
//!   (2) **The reference spawners actively DETACH.** Even if a handle type were
//!       grafted on, the shipped executors deliberately make the spawned task
//!       OUTLIVE any handle: the tokio spawner spawns onto the `LocalSet` then
//!       `drop(handle)` ("Detach: tokio tasks keep running after their JoinHandle
//!       drops", `crates/openapp-async/src/tokio_spawner.rs:134-138`), and the
//!       smol spawner calls `.detach()` ("spawn it detached", "detach`ed so it is
//!       not cancelled on handle drop", `crates/openapp-async/src/smol_spawner.rs:98`
//!       + module doc `:10-11`). So there is no cancellation to observe — the spy
//!       `AtomicBool` would flip regardless of any drop. A behavioral RED here
//!       could only ever be a wrong-reason RED (compile / staged).
//!
//! Per the house GREENFIELD source-presence idiom (precedents
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_suspend_show_api.rs`,
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_2_splitview_resize_api.rs`) this
//! witness instead reads the `openapp-async` SOURCE at runtime via
//! `std::fs::read_to_string`, STRIPS comments first (so a doc-comment / `//` /
//! `/* */` MENTION of "cancel" / a handle name cannot false-GREEN it), normalizes
//! whitespace, and asserts the FULL spec'd drop-cancellation SURFACE is present.
//! It references NO `openapp-async` symbol (only `std::fs` + `env!`), so it
//! COMPILES today and FAILS at the genuine source-presence assertion — a
//! right-reason RED, not a compile / setup / proxy error (the source readers are
//! defensive: an absent file yields an empty string so the assertion fails with a
//! clear message, never an `unwrap` panic).
//!
//! **This file owns the drop-cancellation CONTRACT (the handle's `Drop` =
//! cancel, the detach removal, the cooperative `spawn_blocking` surface) — the
//! behavioral observable rendered as source presence.** The bare absent-API
//! signature shape is pinned SEPARATELY by the sibling
//! `tests/spec_red_p5_2_spawn_cancel_handle_api.rs`. Once the handle type
//! compiles, the EXECUTION card replaces THIS file's source-presence body with
//! the true behavioral spy-`AtomicBool` test (the dossier's
//! "fall back … if the handle type can't compile yet" clause) — but until then a
//! source-presence RED is the only right-reason RED available.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth re-derived against HEAD, branch
//! #   phase5.2-splitview-resize)
//! ────────────────────────────────────────────────────────────────────────
//!
//!   - `crates/openapp-async/src/lib.rs:140` — `spawn_local` returns `()` (no
//!     handle, no `-> impl/struct`); `:156` — `spawn_blocking` returns `()` (no
//!     cooperative cancel surface).
//!   - `crates/openapp-async/src/spawner.rs:31-38` — `trait Spawner`'s
//!     `spawn_local`/`spawn_blocking` both return `()`.
//!   - `crates/openapp-async/src/tokio_spawner.rs:134-138` — the spawned handle is
//!     `drop`ped (detach); `crates/openapp-async/src/smol_spawner.rs:98` —
//!     `.detach()`. A grep for `CancelHandle` / `SpawnHandle` / `TaskHandle` /
//!     `CancellationHandle` over `crates/openapp-async/src/` returns nothing.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS (the surface Card `p5-2-2` lands)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card A lands, in `crates/openapp-async/src/`:
//!   - `spawn_local` returns a public droppable cancellation handle type (named
//!     `…CancelHandle` / `…SpawnHandle` / `…TaskHandle` per the card; this witness
//!     accepts any of the documented handle names so it does not over-constrain
//!     the maker's naming — see `HANDLE_NAMES`);
//!   - that handle type carries an `impl Drop` whose body performs the cancel
//!     (drops the spawned future so it is never polled past its suspended await);
//!   - the reference spawners NO LONGER unconditionally detach the spawned task
//!     out from under the handle (the `drop(handle)` / `.detach()` that today
//!     orphans the task is replaced by handing ownership to the cancel handle);
//!   - `spawn_blocking` exposes a cooperative cancel-flag surface (a `Send + Sync`
//!     shared flag the worker closure can poll — `is_cancelled` / `cancel`).
//!
//! These source facts (comment-stripped + whitespace-normalized) flip each test
//! GREEN. The behavioral spy-`AtomicBool` test the card ALSO authors (once the
//! handle type compiles) is the true band-aid-immune gate; this source-presence
//! file is the right-reason RED that holds until then.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). When card
//! `p5-2-2` lands the handle type + its `Drop`-cancel + removes the unconditional
//! detach + adds the cooperative `spawn_blocking` cancel surface, the substrings
//! appear in `openapp-async/src/` and these tests flip GREEN with NO edit to this
//! file. REVERTING the wiring — restoring `spawn_local -> ()`, re-detaching, or
//! deleting the cooperative surface — drives them back to RED. The guard tracks
//! the genuine source surface, not a return-value / trace / `NextWake` proxy;
//! comment-stripping ensures a doc mention alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Spawner runtime touched)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Pure `std::fs` source-presence — references no `openapp-async` symbol and
//! never resolves the main-thread-only `Spawner` `thread_local!` slot, so it
//! needs NO thread-affinity worker pattern (the crate's runtime-touching tests —
//! `cancellation_drop_clean.rs`, `phase5_spawn_local_thread_affinity.rs` — use
//! one via `with_main_thread`/`shared_lock`; this one does not run on the runtime
//! at all). It builds in the existing `openapp-async` test target.

#![forbid(unsafe_code)]

/// Read a source file under this crate's manifest dir; an ABSENT file yields an
/// EMPTY string (NOT a panic) so a not-yet-present surface fails the downstream
/// presence assertion with a clear message rather than an `unwrap` panic
/// (right-reason RED discipline: fail at the assertion, never at setup).
fn read_src_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).unwrap_or_default()
}

/// Strip `//` line comments (covers `///` and `//!`) and `/* … */` block
/// comments (covers `/** */` and `/*! */` doc blocks) from Rust source so a
/// doc-comment / comment MENTION of "cancel" / a handle name cannot false-GREEN
/// the presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd surface carries no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping / multi-line generic & where clauses.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an `openapp-async` source
/// file (relative to this crate's manifest dir).
fn async_src_norm(relative_path: &str) -> String {
    normalize_ws(&strip_comments(&read_src_or_empty(relative_path)))
}

/// The documented candidate names for the cancellation handle type Card A
/// returns from `spawn_local`. The witness accepts ANY of these so it does not
/// over-constrain the maker's exact naming (the dossier specifies the SHAPE — a
/// droppable handle whose `Drop` cancels — not a single locked name). The
/// sibling `spec_red_p5_2_spawn_cancel_handle_api.rs` pins the final chosen name.
const HANDLE_NAMES: [&str; 4] = [
    "CancelHandle",
    "SpawnHandle",
    "TaskHandle",
    "CancellationHandle",
];

/// True if `code` contains a `pub struct <H>` for any documented handle name.
fn declares_handle_struct(code: &str) -> bool {
    HANDLE_NAMES
        .iter()
        .any(|h| code.contains(&format!("pub struct {h}")))
}

/// True if `code` contains a `pub fn spawn_local` whose signature RETURNS one of
/// the documented handle names (i.e. `-> …Handle` somewhere before the body `{`).
/// Robust to a wrapped signature (whitespace normalized) and to generic params
/// between the name and the return arrow.
fn spawn_local_returns_handle(code: &str) -> bool {
    // Find each `pub fn spawn_local` occurrence and inspect the slice up to the
    // first `{` (the body opener) for a `-> …Handle` return.
    let mut search_from = 0;
    while let Some(rel) = code[search_from..].find("pub fn spawn_local") {
        let start = search_from + rel;
        let body = code[start..]
            .find('{')
            .map(|b| start + b)
            .unwrap_or(code.len());
        let sig = &code[start..body];
        if sig.contains("->") && HANDLE_NAMES.iter().any(|h| sig.contains(h)) {
            return true;
        }
        search_from = start + "pub fn spawn_local".len();
    }
    false
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor — the haystack must contain the KNOWN-present surface, else the
// strip/normalize broke (or the file moved) and a later assertion could falsely
// "pass" by querying garbage. This must always hold (today AND after p5-2-2).
// ─────────────────────────────────────────────────────────────────────────

/// Guard the discriminator: confirm `lib.rs` still hosts the free `spawn_local`
/// surface AND `spawner.rs` still hosts the `Spawner` trait, and that the strip/
/// normalize did not eat the code. If THIS fails, the source layout moved or the
/// stripper is broken — fix the test infra; do NOT touch the RED guards below.
#[test]
fn p5_2_async_source_hosts_spawn_surface() {
    let lib = async_src_norm("src/lib.rs");
    assert!(
        !lib.is_empty(),
        "p5-2 sanity floor: crates/openapp-async/src/lib.rs must be readable + \
         non-empty after comment-stripping — the source layout moved or \
         strip_comments()/normalize_ws() broke. Resolve the infra before \
         trusting the RED assertions."
    );
    assert!(
        lib.contains("pub fn spawn_local"),
        "p5-2 sanity floor: comment-stripped src/lib.rs must still contain the \
         free fn `pub fn spawn_local` — the source layout moved or the stripper \
         is broken. Fix the infra; do NOT touch the RED guards."
    );
    assert!(
        lib.contains("pub fn spawn_blocking"),
        "p5-2 sanity floor: comment-stripped src/lib.rs must still contain the \
         free fn `pub fn spawn_blocking`."
    );
    let spawner = async_src_norm("src/spawner.rs");
    assert!(
        spawner.contains("pub trait Spawner"),
        "p5-2 sanity floor: comment-stripped src/spawner.rs must still contain \
         `pub trait Spawner` (the runtime-HANDLE seam). Fix the infra; do NOT \
         touch the RED guards."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A1 — `spawn_local` returns a droppable cancellation handle type.
// ─────────────────────────────────────────────────────────────────────────

/// **A1 — the free `spawn_local` returns a public droppable cancellation handle
/// (not `()`).**
///
/// RED today: `spawn_local` returns `()` (`crates/openapp-async/src/lib.rs:140` —
/// `pub fn spawn_local<F: ...>(fut: F)`, no return type). Card A makes it return a
/// public handle type (`…CancelHandle`/`…SpawnHandle`/`…TaskHandle`/
/// `…CancellationHandle`) the caller can drop to cancel. This asserts BOTH that a
/// `pub struct <Handle>` is declared AND that the free `spawn_local` signature
/// RETURNS it — so a stub handle type that `spawn_local` does not actually return
/// stays RED. Comment-stripping removes every doc/`//` mention of "cancel" /
/// "handle", so only a real code declaration + return can satisfy this.
#[test]
fn p5_2_spawn_local_returns_droppable_cancel_handle() {
    let lib = async_src_norm("src/lib.rs");

    assert!(
        declares_handle_struct(&lib),
        "[phase5.2 p5-2-2 / Card A] `spawn_local` drop-cancellation requires a \
         PUBLIC cancellation handle type (one of {names:?}) declared in \
         crates/openapp-async/src/lib.rs — ABSENT today (`spawn_local` returns `()` \
         at lib.rs:140; no `pub struct …Handle` exists anywhere under \
         crates/openapp-async/src/). The handle's drop is the cancel mechanism. \
         INTENTIONAL RED — do NOT delete or #[ignore]; greens only when p5-2-2 \
         lands the handle. AP#18: removing it re-REDs this guard.",
        names = HANDLE_NAMES
    );
    assert!(
        spawn_local_returns_handle(&lib),
        "[phase5.2 p5-2-2 / Card A] the free `pub fn spawn_local` must RETURN the \
         cancellation handle (a `-> …Handle` return, one of {names:?}) so the \
         caller can drop it to cancel the future at its next await — today it \
         returns `()` (crates/openapp-async/src/lib.rs:140). A `pub struct …Handle` \
         that `spawn_local` does NOT return does not satisfy this. INTENTIONAL RED \
         — do NOT delete or #[ignore]; greens only when p5-2-2 wires the return. \
         AP#18: reverting `spawn_local` to `-> ()` re-REDs this guard.",
        names = HANDLE_NAMES
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A2 — the handle's `Drop` IS the cancel (the behavioral observable, rendered
//      as source presence: drop the handle → the future is cancelled).
// ─────────────────────────────────────────────────────────────────────────

/// **A2 — the cancellation handle carries an `impl Drop` (the cancel mechanism)
/// AND the reference spawners no longer unconditionally orphan the spawned task.**
///
/// This is the source-presence rendering of the BEHAVIORAL observable
/// (dropping the handle cancels the future at its next await). Two facts:
///
///   (a) an `impl Drop for <Handle>` exists (dropping the handle runs cancel
///       logic) — RED today: there is no handle, hence no such `Drop`;
///   (b) the reference spawners NO LONGER unconditionally detach the spawned task
///       out from under the handle — today the tokio spawner does
///       `let handle = ...spawn_local(wrapped); drop(handle);`
///       (`tokio_spawner.rs:134-138`) and the smol spawner does `.detach()`
///       (`smol_spawner.rs:98`), which orphans the task so NO drop could ever
///       cancel it. Card A replaces that orphaning with handing the task's
///       lifetime to the cancel handle. We assert the orphaning idiom is GONE:
///       the literal `drop(handle)` (tokio) and `.detach()` (smol) no longer
///       appear in the comment-stripped spawner source.
///
/// If the maker added a handle + `Drop` but left the spawners detaching, the
/// behavior would still be uncancellable — so (b) keeps this band-aid-immune: a
/// handle whose drop is a no-op because the task was already detached stays RED.
#[test]
fn p5_2_cancel_handle_drop_cancels_and_spawners_stop_orphaning() {
    let lib = async_src_norm("src/lib.rs");

    // (a) some handle type has an `impl Drop` — dropping the handle runs cancel.
    let handle_has_drop = HANDLE_NAMES
        .iter()
        .any(|h| lib.contains(&format!("impl Drop for {h}")));
    assert!(
        handle_has_drop,
        "[phase5.2 p5-2-2 / Card A] the cancellation handle must carry an \
         `impl Drop for <Handle>` (one of {names:?}) — dropping the handle is the \
         cancel mechanism (drop the spawned future so it is never polled past its \
         suspended await). ABSENT today (no handle type, hence no such `Drop`, in \
         crates/openapp-async/src/lib.rs). This is the source-presence rendering of \
         the behavioral observable (drop handle → spy-AtomicBool stays false after \
         the await). INTENTIONAL RED — do NOT delete or #[ignore]; greens only when \
         p5-2-2 lands the handle's `Drop`-cancel. AP#18: removing the `Drop` impl \
         re-REDs this guard.",
        names = HANDLE_NAMES
    );

    // (b) the tokio reference spawner no longer DETACHES (orphans) the spawned
    //     task out from under the handle. Today: `drop(handle)` at
    //     tokio_spawner.rs:134-138. (Comment-stripped, so the doc "Detach:" line
    //     does not count — only the real `drop(handle)` statement.)
    let tokio = async_src_norm("src/tokio_spawner.rs");
    assert!(
        !tokio.is_empty(),
        "p5-2 sanity floor: crates/openapp-async/src/tokio_spawner.rs must be \
         readable + non-empty after comment-stripping."
    );
    assert!(
        !tokio.contains("drop(handle)"),
        "[phase5.2 p5-2-2 / Card A] the tokio reference spawner must NO LONGER \
         orphan the spawned task with `drop(handle)` (today at \
         crates/openapp-async/src/tokio_spawner.rs:134-138 — 'Detach: tokio tasks \
         keep running after their JoinHandle drops'). A detached task cannot be \
         cancelled by dropping the handle, so the cancel contract would be a no-op. \
         Card A hands the task's lifetime to the cancel handle instead. INTENTIONAL \
         RED — do NOT delete or #[ignore]; greens only when p5-2-2 removes the \
         orphaning. AP#18: re-detaching re-REDs this guard."
    );

    // (b cont.) the smol reference spawner no longer `.detach()`es the task.
    let smol = async_src_norm("src/smol_spawner.rs");
    assert!(
        !smol.is_empty(),
        "p5-2 sanity floor: crates/openapp-async/src/smol_spawner.rs must be \
         readable + non-empty after comment-stripping."
    );
    assert!(
        !smol.contains(".detach()"),
        "[phase5.2 p5-2-2 / Card A] the smol reference spawner must NO LONGER \
         `.detach()` the spawned task (today at \
         crates/openapp-async/src/smol_spawner.rs:98 — 'spawn it detached … so it \
         is not cancelled on handle drop'). A detached task cannot be cancelled by \
         dropping the handle. Card A hands the task's lifetime to the cancel handle \
         instead. INTENTIONAL RED — do NOT delete or #[ignore]; greens only when \
         p5-2-2 removes the detach. AP#18: re-detaching re-REDs this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A3 — `spawn_blocking` cooperative cancel surface (workers cannot be
//      preempted — cancellation there is cooperative-only).
// ─────────────────────────────────────────────────────────────────────────

/// **A3 — `spawn_blocking` exposes a cooperative cancel-flag surface.**
///
/// RED today: `spawn_blocking` returns `()` (`crates/openapp-async/src/lib.rs:156`
/// — `pub fn spawn_blocking<F: ...>(work: F)`, no return type, no cancel flag).
/// Card A adds a cooperative cancel surface (a `Send + Sync` shared flag the
/// worker closure can poll): `spawn_blocking` returns a handle whose `cancel()`
/// sets the flag, and the worker observes it via `is_cancelled()`. Worker threads
/// CANNOT be preempted (ASYNC_RESOURCE_SCOPING.md "The deepest honest caveat:
/// `spawn_blocking` … cannot be preempted — cancellation is cooperative only"), so
/// this is a flag, not a hard abort.
///
/// We assert the cooperative surface vocabulary is present in the comment-stripped
/// source: BOTH a `cancel`-named method/fn AND an `is_cancelled` poll the worker
/// reads. Comment-stripping removes the prose mentions, so only real code
/// satisfies it. (The exact handle/method names are pinned tighter by the sibling
/// `spec_red_p5_2_spawn_cancel_handle_api.rs`; this guard pins the cooperative-
/// cancel CONTRACT — a settable flag + a worker-readable poll.)
#[test]
fn p5_2_spawn_blocking_has_cooperative_cancel_surface() {
    let lib = async_src_norm("src/lib.rs");

    // A worker-readable cancellation poll (the cooperative half — the closure
    // checks this to bail early). `fn is_cancelled` covers `pub fn is_cancelled`
    // / a method on the handle / on a passed-in token.
    assert!(
        lib.contains("fn is_cancelled"),
        "[phase5.2 p5-2-2 / Card A] `spawn_blocking` must expose a COOPERATIVE \
         cancel surface the worker can poll — a `fn is_cancelled(..)` the worker \
         closure reads to bail early (workers cannot be preempted; cancellation is \
         cooperative-only, ASYNC_RESOURCE_SCOPING.md 'The deepest honest caveat'). \
         ABSENT today (`spawn_blocking` returns `()` at \
         crates/openapp-async/src/lib.rs:156). INTENTIONAL RED — do NOT delete or \
         #[ignore]; greens only when p5-2-2 lands the cooperative surface. AP#18: \
         removing `is_cancelled` re-REDs this guard."
    );

    // A way to REQUEST cancellation (the other half — set the flag). A `fn cancel`
    // on the handle/token. Distinct from `is_cancelled` so a stub exposing only
    // the poll (with no way to set it) stays RED.
    assert!(
        lib.contains("fn cancel"),
        "[phase5.2 p5-2-2 / Card A] the cooperative `spawn_blocking` surface must \
         also expose a `fn cancel(..)` that SETS the shared cancel flag (the \
         requester half — the worker observes it via `is_cancelled`). ABSENT today \
         (crates/openapp-async/src/lib.rs:156). A poll-only surface with no way to \
         request cancellation does not satisfy this. INTENTIONAL RED — do NOT \
         delete or #[ignore]; greens only when p5-2-2 lands `cancel`. AP#18: \
         removing it re-REDs this guard."
    );
}
