//! INTENTIONAL RED — source-presence witness for the Phase 5.3 `suspend` / `show`
//! async/Suspense sugar API.
//!
//! EXPECTED TO FAIL until phase5.3 p5-3-12 (`suspend()`/`show()` sugar over `dynamic`).
//!
//! # What this pins
//! Phase 5.3 (Reactive Subtree Swapping) Phase 3 specifies a thin pair of
//! ergonomic constructors layered OVER the Phase-1 `dynamic` primitive — the
//! Leptos `<Show>` / `<Suspense>` shapes (PLAN.md §7 "PHASE 3", §8; INDEX
//! BEHAVIORAL registry B17 "Suspense pixel re-expression"). Both live in the
//! SAME module the Phase-1 `dynamic` card created, `crates/openapp-widget/src/reactive.rs`:
//!
//! ```text
//! // Leptos <Show> — render `then` when the condition reads true, an empty
//! // placeholder when false. Keyed on `bool`, so it reduces to `dynamic`.
//! pub fn show<W>(
//!     cond: impl Fn() -> bool + 'static,
//!     then: impl Fn() -> W + 'static,
//! ) -> Dynamic<bool>
//! where W: Widget + 'static;
//!
//! // Leptos <Suspense> — render `loading` until the async state resolves, then
//! // `ready(&value)`. Keyed on the resolved-ness of the state, reduces to `dynamic`.
//! pub fn suspend<T, L, R>(
//!     state: Signal<SuspenseState<T>>,
//!     loading: impl Fn() -> L + 'static,
//!     ready: impl Fn(&T) -> R + 'static,
//! ) -> Dynamic<bool>
//! where T: Clone + PartialEq + 'static, L: Widget + 'static, R: Widget + 'static;
//! ```
//!
//! Both must be re-exported from the umbrella prelude
//! (`crates/openapp/src/lib.rs` `pub mod prelude`) so an app reaches them via
//! `use openapp::prelude::*;` alone — the umbrella-only-import discipline the
//! Phase-1 `dynamic` re-export (and the Phase-4.6 / P4.14.5
//! prelude additions) all follow.
//!
//! # The gap (ground-truth verified on this tree, branch phase5.3-reactive-subtree)
//! `crates/openapp-widget/src/reactive.rs` does NOT exist on `main` (the module
//! is greenfield — the Phase-1 `dynamic` card p5-3-06 creates it; the Phase-3
//! sugar card p5-3-12 then ADDS `show` / `suspend` into it). A workspace grep for
//! `fn show`/`fn suspend`/`struct SuspenseState`/`mod reactive` returns nothing.
//! The umbrella prelude block (`crates/openapp/src/lib.rs` line ~1251) re-exports
//! `derived`/`effect`/`Signal`/… and (after p5-3-06) `dynamic`,
//! but neither `show` nor `suspend`.
//!
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! `show`/`suspend`/`SuspenseState` are an ABSENT-but-specified API. A behavioral
//! RED that *calls* them cannot COMPILE (the symbols do not exist), so it could
//! never run to assert a downstream observable. Per the GREENFIELD source-
//! presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on `main`
//! are the point"; precedent `spec_red_p5_3_dynamic_api.rs` /
//! `spec_red_arch-s3-interaction-primitives.rs`) this witness instead reads the
//! crate SOURCE at runtime via `std::fs::read_to_string`, STRIPS comments first
//! (so a doc-comment or `//`/`/* */` mention cannot false-GREEN it), and asserts
//! the FULL spec'd signatures + the prelude re-export are present. It references
//! no crate symbols (only `std::fs` + `concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget")`) so it COMPILES
//! today, and it FAILS today at the genuine presence assertion because the API is
//! genuinely absent — NOT a compile error, NOT a missing-file panic (the source
//! readers below are defensive: an absent file yields an empty string so the
//! assertion fails with a clear message, never an `unwrap` panic).
//!
//! The BEHAVIORAL gate for this card (B17 — the 4-state panel re-expressed via
//! `suspend()` matching the Phase-1 pixel witness B6) is authored AT EXECUTION
//! per the card; it is NOT this file. This file is ONLY the source-presence gate.
//!
//! # AP#18 revert-replay
//! When p5-3-12 lands `show` / `suspend` / `SuspenseState` in `src/reactive.rs` +
//! the prelude re-export, these assertions flip GREEN. Reverting that production
//! code (deleting the `show`/`suspend` fns or removing their prelude re-export)
//! must RE-RED this witness — that is the falsifiable acceptance gate, the
//! band-aid-immune part: the assertion tracks the genuine API presence, not a
//! proxy. Comment-stripping ensures a doc-comment mention alone cannot green it.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring p5-3-12 specifies.
//!
//! # Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md

/// Read a file relative to a base dir; an ABSENT file yields an EMPTY string
/// (NOT a panic) so a not-yet-created `src/reactive.rs` fails the downstream
/// presence assertion with a clear message rather than an `unwrap` panic
/// (right-reason RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `show` / `suspend` cannot false-GREEN the
/// presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping / multi-line `where`-clauses in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-widget source
/// file (relative to this crate's manifest dir).
fn widget_src_norm(relative_path: &str) -> String {
    let abs = format!(
        "{}/{}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget"),
        relative_path
    );
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

/// Comment-stripped + whitespace-normalized view of the SIBLING umbrella crate's
/// `src/lib.rs`. The witness lives in `crates/openapp-widget/tests/`, so the
/// umbrella prelude is reached relative to this crate's manifest dir:
/// `crates/openapp-widget/` + `../openapp/src/lib.rs` → `crates/openapp/src/lib.rs`.
fn umbrella_lib_norm() -> String {
    let abs = format!(
        "{}/../openapp/src/lib.rs",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget")
    );
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

// SPEC-RED(phase5.3 p5-3-12): `pub fn show` with the full spec'd signature must
// exist in crates/openapp-widget/src/reactive.rs (PLAN.md §7 PHASE 3 — Leptos
// <Show> shape, sugar over `dynamic`). Absent today; greens when p5-3-12 lands.
#[test]
fn reactive_show_fn_signature_present() {
    let norm = widget_src_norm("src/reactive.rs");

    // Right-reason guard: distinguish "file absent / module not started" from a
    // present-but-divergent signature, so a setup gap reads as a clear message
    // rather than a confusing substring miss.
    assert!(
        !norm.is_empty(),
        "phase5.3 p5-3-12: crates/openapp-widget/src/reactive.rs does not exist \
         yet (it is created by the Phase-1 `dynamic` card p5-3-06; p5-3-12 ADDS \
         `pub fn show` / `pub fn suspend` into it). Land the module + the sugar fns."
    );

    // FULL spec'd signature (comment-stripped source). `show` keys on a `bool`
    // condition and renders `then` when true — it REDUCES to `dynamic` over the
    // bool key (so its return type IS `Dynamic<bool>`, the thin-sugar proof).
    assert!(
        norm.contains(
            "pub fn show<W>( cond: impl Fn() -> bool + 'static, \
             then: impl Fn() -> W + 'static, ) -> Dynamic<bool>"
        ),
        "phase5.3 p5-3-12 (PLAN.md §7 PHASE 3): src/reactive.rs must expose \
         `pub fn show<W>(cond: impl Fn() -> bool + 'static, \
         then: impl Fn() -> W + 'static) -> Dynamic<bool>` — the Leptos <Show> \
         shape, sugar over `dynamic` (keyed on the bool, hence the `Dynamic<bool>` \
         return). The comment-stripped signature is absent or divergent. Green \
         ONLY by landing the real fn (p5-3-12); a doc-comment mention does not \
         count (comments are stripped before matching)."
    );
    assert!(
        norm.contains("where W: Widget + 'static"),
        "phase5.3 p5-3-12: `show` must carry the `where W: Widget + 'static` bound \
         (the rendered `then` branch is a `Widget`). Bound absent or divergent."
    );
}

// SPEC-RED(phase5.3 p5-3-12): `pub fn suspend` + `SuspenseState<T>` with the full
// spec'd signature must exist in crates/openapp-widget/src/reactive.rs (PLAN.md
// §7 PHASE 3 — Leptos <Suspense> shape, sugar over `dynamic`). Absent today.
#[test]
fn reactive_suspend_fn_signature_present() {
    let norm = widget_src_norm("src/reactive.rs");

    assert!(
        !norm.is_empty(),
        "phase5.3 p5-3-12: crates/openapp-widget/src/reactive.rs does not exist \
         yet (created by p5-3-06; p5-3-12 ADDS `pub fn suspend` into it)."
    );

    // The resolved/unresolved state enum the suspend keys on (the <Suspense>
    // payload). Pinned so `suspend` cannot vacuously green over a bare `bool`.
    assert!(
        norm.contains("pub enum SuspenseState<T>") || norm.contains("pub enum SuspenseState <T>"),
        "phase5.3 p5-3-12 (PLAN.md §7 PHASE 3): src/reactive.rs must expose the \
         `pub enum SuspenseState<T>` payload (Loading / Ready(T)) that `suspend` \
         keys on. Absent or divergent — green ONLY by landing the real enum."
    );

    // FULL spec'd signature: loading until resolved, then ready(&value). Reduces
    // to `dynamic` over the resolved-ness bool, hence `-> Dynamic<bool>`.
    assert!(
        norm.contains(
            "pub fn suspend<T, L, R>( state: impl Into<ReadSignal<SuspenseState<T>>>, \
             loading: impl Fn() -> L + 'static, \
             ready: impl Fn(&T) -> R + 'static, ) -> Dynamic<bool>"
        ),
        "phase5.3 p5-3-12 (PLAN.md §7 PHASE 3): src/reactive.rs must expose \
         `pub fn suspend<T, L, R>(state: impl Into<ReadSignal<SuspenseState<T>>>, \
         loading: impl Fn() -> L + 'static, ready: impl Fn(&T) -> R + 'static) \
         -> Dynamic<bool>` — the Leptos <Suspense> shape, sugar over `dynamic` \
         (keyed on the resolved-ness bool, hence the `Dynamic<bool>` return). The \
         comment-stripped signature is absent or divergent. Green ONLY by landing \
         the real fn (p5-3-12)."
    );
    assert!(
        norm.contains(
            "where T: Clone + PartialEq + 'static, L: Widget + 'static, R: Widget + 'static"
        ),
        "phase5.3 p5-3-12: `suspend` must carry the \
         `where T: Clone + PartialEq + 'static, L: Widget + 'static, R: Widget + 'static` \
         bound (the resolved payload must Clone+PartialEq to ride the key/build \
         split; both branches are `Widget`). Bound absent or divergent."
    );
}

// SPEC-RED(phase5.3 p5-3-12): BOTH `show` and `suspend` must be re-exported from
// the umbrella prelude (`crates/openapp/src/lib.rs` `pub mod prelude`) so an app
// reaches them via `use openapp::prelude::*;` alone (PLAN.md §7 Phase-3; the
// umbrella-only-import discipline). Absent today; greens when p5-3-12 adds them.
#[test]
fn umbrella_prelude_reexports_show_and_suspend() {
    let norm = umbrella_lib_norm();

    assert!(
        !norm.is_empty(),
        "phase5.3 p5-3-12: failed to read the sibling umbrella crate source \
         (crates/openapp/src/lib.rs via ../openapp/src/lib.rs from the \
         openapp-widget manifest dir) — expected to exist on this tree."
    );

    // The prelude itself must still exist (precondition; pins the right file).
    assert!(
        norm.contains("pub mod prelude"),
        "precondition: the umbrella crate must declare `pub mod prelude` in \
         crates/openapp/src/lib.rs (the `dynamic` re-export the \
         Phase-1 card adds lives here too)."
    );

    // A prelude re-export of a crate-root symbol uses `pub use crate::{ … }`
    // (the same idiom the Phase-1 `dynamic` re-export follows).
    // Word-boundary-ish guards (leading delimiter + trailing `,`/` `/`}`) so a
    // substring cannot satisfy the assertion.
    let has_show = norm.contains(" show,")
        || norm.contains("{show,")
        || norm.contains("{ show,")
        || norm.contains(" show }")
        || norm.contains(" show,}");
    assert!(
        has_show,
        "phase5.3 p5-3-12 (PLAN.md §7 Phase-3): the umbrella prelude \
         (crates/openapp/src/lib.rs `pub mod prelude`) must re-export `show` \
         (e.g. `pub use crate::{{show, suspend, ...}};`) so app code reaches it \
         via `use openapp::prelude::*;` alone. The re-export is absent today \
         (comments stripped before matching, so a comment mention does not count). \
         Green ONLY by adding the real prelude re-export."
    );
    let has_suspend = norm.contains(" suspend,")
        || norm.contains("{suspend,")
        || norm.contains("{ suspend,")
        || norm.contains(" suspend }")
        || norm.contains(" suspend,}");
    assert!(
        has_suspend,
        "phase5.3 p5-3-12 (PLAN.md §7 Phase-3): the umbrella prelude must ALSO \
         re-export `suspend` (the <Suspense> sugar). Absent today. Green ONLY by \
         adding the real prelude re-export; deleting or #[ignore]-ing this witness \
         is a band-aid (AP#18), not a fix."
    );
}
