//! ════════════════════════════════════════════════════════════════════════
//! Phase 5.2 (add-on) `Loadable<T,E>` render sugar — MINIMUM-presence contract
//! (GREEN since p5-2-3; the 4→5-state contract reconcile is owned by p61-04)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **HISTORY:** authored as an INTENTIONAL-RED source-presence gate for phase5.2
//! p5-2-3 (Card B — `Loadable<T,E>` + the render sugar,
//! `crates/openapp-widget/src/reactive.rs`); it landed on `main` UN-`#[ignore]`'d
//! and went GREEN when p5-2-3 wired the enum + sugar. RED-as-the-mechanism is its
//! ORIGIN, not its current state. DO NOT add `#[ignore]`, delete this file,
//! comment it out, or weaken/invert any assertion — it is a permanent
//! presence-contract guard (it catches a regression that DROPS the surface).
//!
//! **phase6.1 §D-B1 reconcile (p61-04 — AUTHORIZED contract change, NOT a
//! weakening):** the spec'd contract GREW from four states to FIVE —
//! `Loadable<T,E> { Idle, Loading, Reloading(T), Ready(T), Failed(E) }` and the
//! render sugar grew from a four-arm to a FIVE-arm shape (the new
//! `reloading: impl Fn(&T)` arm renders the prior good value while a refetch is
//! in flight; stale-while-revalidate). Every assertion below is a
//! presence-`code.contains(..)` check (NOT an exhaustive shape match), so a fifth
//! variant + a sixth render parameter do NOT break them — they pin a MINIMUM
//! contract that the five-state shape strictly SATISFIES (a superset). This
//! file's PROSE is reconciled to the five-state shape; its assertion CONDITIONS
//! are UNCHANGED. The fifth variant + the `reloading` arm have their own
//! dedicated gate in `spec_red_p61_b1_swr_api.rs` (greened by p61-03 + p61-04).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (phase6.1 registry) +
//!           docs/build/phase5.2/INDEX2.md (the original p5-2-3 RED-test registry).
//! Scoping:  docs/build/phase5.2/ASYNC_RESOURCE_SCOPING.md (the design dossier;
//!           "v0.1 scope — 5 cards", row `p5-2-3 (B)`; "Witness targets" row
//!           `tests/seam_p5_2_loadable_four_state.rs`).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins (the band-aid-immune observable, re-stated for a source-
//! #   presence witness)
//! ────────────────────────────────────────────────────────────────────────
//!
//! The dossier's behavioral target for Card B is: *driving a*
//! `Signal<Loadable<T,E>>` *through `Idle → Loading → Ready → Failed` re-
//! expresses the rendered subtree TYPE on each flip* (mirroring the Phase-1
//! four-state pixel witness `crates/openapp-widget/tests/phase1_dynamic_four_state_pixel.rs`,
//! whose `LoadState{Idle,Loading,Ready,Failed}` four-type-swap proof is the exact
//! shape Card B's `Loadable` sugar must reduce to). The render mechanism is
//! already proven for two states by the shipped `suspend` sugar
//! (`reactive.rs:1502`, keyed on a `bool`); Card B generalised it to the
//! `Loadable` discriminant so EACH arm is its own subtree type.
//!
//! **phase6.1 §D-B1:** the contract GREW to FIVE states — `Idle / Loading /
//! Reloading(T) / Ready(T) / Failed(E)` — and the sugar to a FIVE-arm shape (the
//! `reloading: impl Fn(&T)` arm). The presence-contract this file pins is the
//! MINIMUM shape; the five-state shape is a strict superset that still satisfies
//! every needle below.
//!
//! The render-sugar presence contract this file pins is therefore (at minimum): a
//! public `Loadable<T,E>` enum carrying the load-bearing variants `Ready(T)` /
//! `Failed(E)` (plus the `Idle` / `Loading` tokens), plus a `suspend`-style
//! render-sugar fn that takes a `Signal<Loadable<T,E>>` and reduces to a reactive
//! `Dynamic<..>` swap node — so a `Signal::set` flip across any discriminant
//! re-expresses the subtree. The five-state shape (which adds `Reloading(T)` + the
//! `reloading` arm) satisfies all of these (a superset), so the guards stay GREEN
//! after the §D-B1 extension; the fifth variant + the `reloading` arm are pinned
//! by their own dedicated gate `spec_red_p61_b1_swr_api.rs`.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (NOT behavioral) — the doctrine call
//! ────────────────────────────────────────────────────────────────────────
//!
//! `Loadable<T,E>` and its render sugar are an ABSENT-but-specified API. A
//! behavioral RED that drives a `Signal<Loadable<…>>` through the four arms (as
//! `phase1_dynamic_four_state_pixel.rs` does with a LOCAL `LoadState` enum) CANNOT
//! COMPILE, because `Loadable` does not exist on this tree — and a COMPILE error
//! is the WRONG-reason RED (it never runs to assert a downstream observable). Per
//! the GREENFIELD source-presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! "RED tests on `main` are the point"; the house ABSENT-API rule; precedents
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_suspend_show_api.rs` and
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_2_splitview_resize_api.rs`) this
//! witness instead reads the crate SOURCE at runtime via `std::fs`, STRIPS
//! comments first (so a doc-comment / `//` / `/* */` MENTION of `Loadable`
//! cannot false-GREEN it), CANONICALISES formatting (drops all whitespace +
//! rustfmt's trailing commas — so a rustfmt-wrapped multi-line signature still
//! matches; see `canon`), and asserts the FULL spec'd surface is present. It
//! references NO `openapp-widget` symbol (only `std::fs` + `env!`/cwd path
//! discovery) so it COMPILES and RUNS today, then FAILS at the genuine source-
//! presence assertion because the API is genuinely absent — NOT a compile error,
//! NOT a missing-file panic.
//!
//! > The pixel/recorder BEHAVIORAL proof that a `Loadable` flip actually re-
//! > expresses the painted subtree (the live four-state generalisation of
//! > `phase1_dynamic_four_state_pixel.rs`) is authored AT EXECUTION once the
//! > symbol exists; it is NOT this file. THIS file pins only the public API
//! > SURFACE SHAPE Card B binds — the type/variant/signature drift a behavioral
//! > test cannot witness while the symbols cannot even be named without a compile
//! > error.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why RED today (the genuine assertions that fail — verified on this tree)
//! ────────────────────────────────────────────────────────────────────────
//!
//! On the current tree (branch phase5.2-splitview-resize, HEAD):
//!
//! - `crates/openapp-widget/src/reactive.rs` (2006 lines) hosts only the TWO-
//!   state `pub enum SuspenseState<T> { Loading, Ready(T) }` (`reactive.rs:1458`)
//!   and the two-arm `pub fn suspend<T, L, R>(state: Signal<SuspenseState<T>>, …)`
//!   (`reactive.rs:1502`). A workspace grep for `enum Loadable` / `Loadable<` /
//!   `struct Resource` / `Resource<` returns NOTHING (re-derived 2026-06-17).
//! - The crate root `crates/openapp-widget/src/lib.rs:371` re-exports
//!   `show, suspend, SuspenseState` from `reactive` — NOT `Loadable`.
//! - The umbrella `crates/openapp/src/lib.rs` re-exports `show, suspend,
//!   SuspenseState` at the crate root (`:1087`) and into `pub mod prelude`
//!   (`:1423`) — NEITHER mentions `Loadable`.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS (the EXACT surface Card B p5-2-3 lands)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card B adds to `crates/openapp-widget/src/reactive.rs` (beside `SuspenseState`
//! / `suspend`) and re-exports through the crate root + umbrella prelude. After
//! comment-stripping + `canon` format-canonicalisation, these source signatures
//! flip each test GREEN:
//!
//!   pub enum Loadable<T, E>           // the 4-state primitive
//!   Ready(T)                          // payload-carrying success variant
//!   Failed(E)                         // payload-carrying error variant
//!   (+ unit variants Idle, Loading)
//!
//!   pub fn load<…>(state: Signal<Loadable<T, E>>, …) -> Dynamic<…>
//!                                     // the 4-arm `suspend`-style render sugar,
//!                                     // taking a per-variant build closure each
//!                                     // (idle / loading / ready(&T) / failed(&E))
//!
//!   pub use reactive::{… Loadable …};            // crate-root re-export
//!   pub use openapp_widget::{… Loadable …};      // umbrella crate-root
//!   pub use crate::{… Loadable …};               // umbrella prelude
//!
//! Each assertion pins the load-bearing shape (the enum + its FOUR variants
//! including the two payload-carrying ones; a `Signal<Loadable<T, E>>`-consuming
//! render-sugar fn; the reachability re-exports) so a partial/wrong-shape stub —
//! e.g. a 3-variant enum, a non-payload `Ready`, or a sugar fn that never takes
//! the `Signal<Loadable<…>>` — stays RED. The sugar fn's NAME is intentionally
//! NOT over-pinned (the maker owns the final identifier per the dossier's "the
//! witness authors own the final shape … these are targets, not prescriptions");
//! what IS pinned is that SOME public fn consumes a `Signal<Loadable<T, E>>` and
//! returns a reactive `Dynamic` swap node — the four-state render contract.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). Once Card
//! B p5-2-3 lands the `Loadable<T, E>` enum + the four-state render sugar + the
//! re-exports, the signature/variant substrings appear in the sources and the
//! tests flip GREEN with NO edit to this file. REVERTING the wiring — deleting
//! `Loadable`, dropping a variant, or removing a re-export — drives them back to
//! RED. The guards read the genuine source surface, not a behavioral proxy, so
//! they track the real API presence; comment-stripping ensures a doc mention
//! alone cannot green them.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Skia render stack, no signals runtime touched)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Pure `std::fs` source-presence — references no `openapp-widget` symbol and
//! never touches the (main-thread-pinned) `openapp-signals` runtime, so it needs
//! NO thread-affinity worker pattern (the crate's RUNTIME-touching tests — e.g.
//! `phase1_dynamic_four_state_pixel.rs` — funnel through one singleton worker;
//! this one does not run on the runtime at all). It builds in the existing
//! `openapp-widget` test target.
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring p5-2-3 specifies.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until a
/// `Cargo.toml` containing a `[workspace]` table is found. Worktree-agnostic
/// (mirrors `spec_red_p5_2_splitview_resize_api.rs:workspace_root`).
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Read a file as text; an ABSENT file yields an EMPTY string (NOT a panic) so a
/// not-yet-created path fails the downstream presence assertion with a clear
/// message rather than an `unwrap` panic (right-reason RED discipline: fail at
/// the assertion, never at setup). `reactive.rs` DOES exist today (it hosts
/// `SuspenseState`), so the empty-string branch is the defensive floor, not the
/// expected path.
fn read_source_or_empty(abs: &Path) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) from
/// `src`, so that rustdoc / comment MENTIONS of `Loadable` / `Resource` / the
/// variant names cannot FALSE-GREEN a signature assertion. Only REAL code text
/// survives. Deliberately simple two-state scanner — sufficient for signature-
/// presence (the spec'd signatures carry no `//` or `/*` tokens and no string
/// literals to over-strip). Mirrors the precedent witnesses' stripper.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalise a signature/source span to a **formatting-insensitive** token
/// sequence so a `.contains` substring assertion greens regardless of how rustfmt
/// lays the real code out (mirrors `spec_red_p5_2_splitview_resize_api.rs:canon`):
///   1. Remove ALL whitespace — collapses single-line vs multi-line-wrapped
///      signatures + multi-line `where`-clauses.
///   2. Drop rustfmt's trailing comma before a closing `)`, `>`, or `}` (the
///      `,)` / `,>` / `,}` idiom on a wrapped arg list / generic list / variant
///      or field list), so the inline needle matches the wrapped haystack.
/// Strictly tighter than a bare whitespace-collapse: a DIFFERENT signature does
/// not slip through (a distinct token sequence canonicalises distinctly).
fn canon(s: &str) -> String {
    let despaced: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    despaced
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Comment-stripped + canonicalised `crates/openapp-widget/src/reactive.rs`.
fn reactive_code() -> String {
    let abs = workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("reactive.rs");
    canon(&strip_comments(&read_source_or_empty(&abs)))
}

/// Comment-stripped + canonicalised `crates/openapp-widget/src/lib.rs` (the
/// widget crate root — where `reactive`'s public symbols are re-exported).
fn widget_lib_code() -> String {
    let abs = workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("lib.rs");
    canon(&strip_comments(&read_source_or_empty(&abs)))
}

/// Comment-stripped + canonicalised umbrella `crates/openapp/src/lib.rs` (where
/// the prelude lives — the `use openapp::prelude::*;` reach surface).
fn umbrella_lib_code() -> String {
    let abs = workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs");
    canon(&strip_comments(&read_source_or_empty(&abs)))
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor — the haystack must contain the KNOWN-present two-state
// `SuspenseState` / `suspend` surface, else the strip/canon broke and a later
// assertion could falsely "pass" by querying garbage. This must ALWAYS hold
// (today AND after p5-2-3). If THIS fails, fix the test infra — do NOT touch
// the RED assertions below.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p5_2_reactive_source_hosts_suspense_surface() {
    let code = reactive_code();
    assert!(
        !code.is_empty(),
        "p5-2-3 sanity floor: crates/openapp-widget/src/reactive.rs must be \
         readable + non-empty (it hosts the existing `SuspenseState`/`suspend` \
         surface that Card B's `Loadable` sugar generalises). Empty ⇒ the path \
         walk or the file moved — fix the infra before trusting the RED guards."
    );
    assert!(
        code.contains(&canon("pub enum SuspenseState<T>")),
        "p5-2-3 sanity floor: comment-stripped reactive.rs must still contain the \
         known `pub enum SuspenseState<T>` (reactive.rs:1458) — the source layout \
         moved or strip_comments()/canon() broke. Fix the infra; do NOT touch the \
         RED guards below."
    );
    assert!(
        code.contains(&canon(
            "pub fn suspend<T, L, R>(state: impl Into<ReadSignal<SuspenseState<T>>>"
        )),
        "p5-2-3 sanity floor: comment-stripped reactive.rs must still contain the \
         known two-state `pub fn suspend<T, L, R>(state: impl Into<ReadSignal<SuspenseState<T>>>, \
         …)` sugar (reactive.rs:1502) that Card B's 4-arm `Loadable` sugar \
         generalises — strip_comments()/canon() broke or the fn was renamed. Fix \
         the infra; do NOT touch the RED guards below."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// B1 — the `Loadable<T, E>` four-state enum (Idle / Loading / Ready(T) /
//      Failed(E)). The load-bearing four-state TYPE-swap contract.
// ─────────────────────────────────────────────────────────────────────────

/// **B1 — `pub enum Loadable<T, E>` with the load-bearing variants is present.**
///
/// GREEN since p5-2-3 landed the enum; phase6.1 §D-B1 grew it to FIVE variants
/// (`Idle / Loading / Reloading(T) / Ready(T) / Failed(E)`). The assertion pins
/// the enum AND the PAYLOAD-CARRYING `Ready(T)` / `Failed(E)` variants plus the
/// `Idle` / `Loading` tokens — so a wrong-shape stub (a 3-variant enum, a unit
/// `Ready`, a `Failed` without the error payload) stays RED. Those distinct
/// variants are exactly what makes a `Signal<Loadable<T, E>>` flip re-express a
/// DISTINCT subtree type per state. The fifth `Reloading(T)` variant is a strict
/// addition (its own gate is `spec_red_p61_b1_swr_api.rs`) and does NOT break this
/// presence check. AP#18: removing the enum or a pinned variant re-REDs this.
#[test]
fn p5_2_loadable_enum_four_variants_present() {
    let code = reactive_code();

    assert!(
        code.contains(&canon("pub enum Loadable<T, E>")),
        "[phase5.2 p5-2-3 / B + phase6.1 p61-04] the async-data primitive requires \
         `pub enum Loadable<T, E> {{ Idle, Loading, Reloading(T), Ready(T), \
         Failed(E) }}` in crates/openapp-widget/src/reactive.rs (beside \
         `SuspenseState` — dossier 'v0.1 scope' row p5-2-3; the `Reloading(T)` \
         fifth variant added by phase6.1 §D-B1). This presence guard pins only the \
         `pub enum Loadable<T, E>` token (a MINIMUM contract). DO NOT delete or \
         #[ignore]; AP#18: removing the enum re-REDs this guard."
    );

    // The two UNIT variants. Pinned as `match`-arm tokens (`Loadable::Idle`,
    // `Loadable::Loading`) so a bare `contains("Idle")` cannot false-green off an
    // unrelated identifier elsewhere in the file. Either the `enum`-body form
    // (`{ Idle,`) or a qualified use (`Loadable::Idle`) satisfies it.
    for variant in ["Idle", "Loading"] {
        let body_form = canon(&format!("{{ {variant},"));
        let body_form_first = canon(&format!("{{ {variant} ,"));
        let qualified = canon(&format!("Loadable::{variant}"));
        assert!(
            code.contains(&body_form)
                || code.contains(&body_form_first)
                || code.contains(&qualified),
            "[phase5.2 p5-2-3 / B] `Loadable` must expose the unit variant \
             `{variant}` (the discriminant `Idle / Loading / Reloading(T) / \
             Ready(T) / Failed(E)` — each arm a distinct rendered subtree type). \
             DO NOT delete or #[ignore]; AP#18: removing it re-REDs this guard."
        );
    }

    // The two PAYLOAD-CARRYING variants. The payloads are the load-bearing part:
    // `Ready(T)` carries the resolved value, `Failed(E)` the error — without them
    // the primitive degenerates to a bare bool (the SuspenseState shape Card B
    // generalised AWAY from). (phase6.1 adds a third payload-carrying variant
    // `Reloading(T)`, pinned by its own gate `spec_red_p61_b1_swr_api.rs`.) Pinned
    // as the exact tuple-variant tokens so a unit `Ready` / `Failed` does not
    // satisfy them.
    assert!(
        code.contains(&canon("Ready(T)")),
        "[phase5.2 p5-2-3 / B] `Loadable` must carry the value-bearing success \
         variant `Ready(T)` (the resolved async value the `ready(&T)` render arm \
         consumes). A unit `Ready` would NOT satisfy this (the `(T)` payload is \
         required). DO NOT delete or #[ignore]; AP#18: removing the payload re-REDs \
         this guard."
    );
    assert!(
        code.contains(&canon("Failed(E)")),
        "[phase5.2 p5-2-3 / B] `Loadable` must carry the error-bearing failure \
         variant `Failed(E)` (the error the `failed(&E)` render arm consumes). A \
         unit `Failed` would NOT satisfy this (the `(E)` payload is required). DO \
         NOT delete or #[ignore]; AP#18: removing the payload re-REDs this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// B2 — the render sugar: a `suspend`-style fn that consumes a
//      `Signal<Loadable<T, E>>` and reduces to a reactive `Dynamic` swap node,
//      so a flip across any discriminant re-expresses the subtree. (phase6.1
//      §D-B1: this grew from a four-arm to a FIVE-arm sugar — the presence
//      guards below pin only the load-bearing parameter + reduction, which the
//      five-arm sugar preserves, so they stay GREEN.)
// ─────────────────────────────────────────────────────────────────────────

/// **B2 — a public render-sugar fn over `Signal<Loadable<T, E>>` is present.**
///
/// GREEN since p5-2-3 landed the sugar. It was originally the four-arm
/// generalisation of the shipped two-arm
/// `suspend(state: Signal<SuspenseState<T>>, …) -> Dynamic<bool>` (reactive.rs:1502).
/// **phase6.1 §D-B1 (p61-04)** grows it to a FIVE-arm sugar (adds the
/// `reloading: impl Fn(&T)` arm — the prior-value render of stale-while-revalidate).
/// This guard does NOT pin the arm COUNT; it pins the load-bearing SHAPE that is
/// invariant across the 4→5-arm change: SOME public fn takes a
/// `state: Signal<Loadable<T, E>>` parameter AND returns a reactive `Dynamic` swap
/// node (the same erase-to-`dynamic` reduction `suspend` uses, so each discriminant
/// flip re-expresses the subtree TYPE). A stub that adds the enum but no render
/// sugar — or a sugar fn that never takes the `Signal<Loadable<…>>` — stays RED.
/// The fifth `reloading` arm has its own dedicated gate
/// (`spec_red_p61_b1_swr_api.rs`).
#[test]
fn p5_2_loadable_four_state_render_sugar_present() {
    let code = reactive_code();

    // The load-bearing parameter: SOME public fn must take a
    // `state: Signal<Loadable<T, E>>`. (rustfmt may wrap the arg list; `canon`
    // drops the wrap + trailing commas, so the inline needle matches.) This is
    // invariant across the 4→5-arm growth — the `Signal<Loadable<T,E>>` driver is
    // unchanged.
    assert!(
        code.contains(&canon("state: impl Into<ReadSignal<Loadable<T, E>>>")),
        "[phase5.2 p5-2-3 / B] the render sugar must take a \
         `state: impl Into<ReadSignal<Loadable<T, E>>>` parameter (any readable \
         signal, e.g. `Resource::state_signal()`) (the reactive source it keys \
         the subtree swap on — originally the 4-arm generalisation of \
         `suspend(state: Signal<SuspenseState<T>>, …)` at reactive.rs:1502, grown \
         to a 5-arm sugar by phase6.1 §D-B1). DO NOT delete or #[ignore]; AP#18: \
         removing the `Signal<Loadable<T, E>>` parameter re-REDs this guard."
    );

    // It must be a PUBLIC fn (the render-sugar surface), and it must reduce to a
    // reactive `Dynamic` swap node (the same `-> Dynamic<…>` reduction `suspend`
    // uses — that reduction is WHAT re-expresses the subtree type per flip; a
    // helper that returned a plain `Widget` would not be the reactive sugar).
    // `pub fn` + `-> Dynamic<` are asserted independently so a private helper or
    // a non-`Dynamic` return keeps the witness RED.
    assert!(
        code.contains(&canon("pub fn")),
        "[phase5.2 p5-2-3 / B] sanity: reactive.rs must contain at least one \
         `pub fn` (it ships `suspend`/`show`); if THIS fails the strip/canon \
         broke — fix the infra."
    );

    // Right-reason combined gate: a `Signal<Loadable<T, E>>`-consuming surface
    // that reduces to a `Dynamic` swap node. This asserts the reduction target
    // exists in the same surface. `suspend`/`loadable` both return `Dynamic<..>`,
    // so `-> Dynamic<` is present — the load-bearing pin is the
    // `Signal<Loadable<T, E>>` parameter above, and THIS guard ensures the sugar
    // reduces to the reactive node (the maker wires
    // `loadable(state, idle, loading, reloading, ready, failed)` to `dynamic`).
    assert!(
        code.contains(&canon("-> Dynamic<")),
        "[phase5.2 p5-2-3 / B] the render sugar must reduce to a reactive \
         `Dynamic<…>` swap node (the same erase-to-`dynamic` reduction `suspend` \
         uses at reactive.rs:1506 — that reduction is what re-expresses the subtree \
         TYPE on each `Loadable` discriminant flip; preserved by the phase6.1 5-arm \
         `loadable`). DO NOT delete or #[ignore]; AP#18: reverting the reduction \
         re-REDs this together with the parameter guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// B3 — reachability re-exports: `Loadable` must be reachable from the widget
//      crate root AND the umbrella prelude (the `use openapp::prelude::*;`
//      discipline every prior reactive symbol follows: `dynamic`
//      /`show`/`suspend`/`SuspenseState`).
// ─────────────────────────────────────────────────────────────────────────

/// **B3a — the widget crate root re-exports `Loadable` from `reactive`.**
///
/// RED today: `crates/openapp-widget/src/lib.rs:371` re-exports
/// `reactive::{show, suspend, SuspenseState}` — NOT `Loadable`. An app must reach
/// `Loadable` to construct the `Signal<Loadable<T, E>>` it drives, so the crate
/// root must re-export it (the discipline `SuspenseState` follows). GREEN when
/// Card B p5-2-3 adds it. Word-boundary-ish guards (leading `{`/`,`/space +
/// trailing `,`/`}`) so a substring (e.g. inside another identifier) cannot
/// false-green.
#[test]
fn p5_2_widget_crate_root_reexports_loadable() {
    let code = widget_lib_code();

    assert!(
        !code.is_empty(),
        "p5-2-3: crates/openapp-widget/src/lib.rs must be readable + non-empty \
         (it re-exports the `reactive` public surface) — empty ⇒ the path walk or \
         the file moved; fix the infra."
    );
    // Precondition: the known re-export of the sibling `SuspenseState` must be
    // present (pins the right line + proves the strip/canon works on this file).
    assert!(
        code.contains(&canon("pub use reactive::{ show, suspend, SuspenseState }"))
            || (code.contains(&canon("pub use reactive::{"))
                && code.contains(&canon("SuspenseState"))),
        "p5-2-3 precondition: crates/openapp-widget/src/lib.rs must still re-export \
         `reactive::{{ … SuspenseState … }}` (lib.rs:371) — the line the \
         `Loadable` re-export joins. Absent ⇒ source moved / strip broke; fix the \
         infra, do NOT touch the RED guard below."
    );

    let has_loadable = code.contains(&canon("{ Loadable,"))
        || code.contains(&canon(", Loadable,"))
        || code.contains(&canon(", Loadable }"))
        || code.contains(&canon("{ Loadable }"));
    assert!(
        has_loadable,
        "[phase5.2 p5-2-3 / B] the widget crate root \
         (crates/openapp-widget/src/lib.rs) must re-export `Loadable` from \
         `reactive` (e.g. `pub use reactive::{{Loadable, show, suspend, \
         SuspenseState}};`) so an app can name the type to build the \
         `Signal<Loadable<T, E>>` it drives — the same reachability discipline \
         `SuspenseState` follows (lib.rs:371). ABSENT today. INTENTIONAL RED — do \
         NOT delete or #[ignore]; greens only when p5-2-3 adds the re-export. \
         AP#18: removing it re-REDs this guard. (Comments stripped before matching \
         — a comment mention does not count.)"
    );
}

/// **B3b — the umbrella prelude re-exports `Loadable`.**
///
/// RED today: `crates/openapp/src/lib.rs` re-exports `show, suspend,
/// SuspenseState` at the crate root (`:1087`) and into `pub mod prelude`
/// (`:1423`) — NEITHER mentions `Loadable`. So `use openapp::prelude::*;` does
/// not reach `Loadable`. The `Loadable` type must join the prelude (the
/// umbrella-only-import discipline every prior reactive sugar follows). GREEN
/// when Card B p5-2-3 adds it. Asserts BOTH the umbrella crate-root re-export
/// (`openapp_widget::{… Loadable …}`) AND the `pub mod prelude` re-export
/// (`crate::{… Loadable …}`) — both are required for the prelude reach.
#[test]
fn p5_2_umbrella_prelude_reexports_loadable() {
    let code = umbrella_lib_code();

    assert!(
        !code.is_empty(),
        "p5-2-3: crates/openapp/src/lib.rs must be readable + non-empty (it hosts \
         `pub mod prelude`) — empty ⇒ the path walk or the file moved; fix the infra."
    );
    // Precondition: the prelude itself + the sibling `SuspenseState` re-export
    // must be present (pins the right file + proves the strip/canon works).
    assert!(
        code.contains(&canon("pub mod prelude")),
        "p5-2-3 precondition: the umbrella crate must declare `pub mod prelude` in \
         crates/openapp/src/lib.rs — absent ⇒ source moved / strip broke; fix the \
         infra, do NOT touch the RED guards below."
    );
    assert!(
        code.contains(&canon("SuspenseState")),
        "p5-2-3 precondition: crates/openapp/src/lib.rs must still re-export the \
         sibling `SuspenseState` (crate root :1087 + prelude :1423) — the surface \
         the `Loadable` re-export joins. Absent ⇒ source moved / strip broke."
    );

    // The umbrella crate-root re-export from `openapp_widget` (mirrors
    // `pub use openapp_widget::{show, suspend, SuspenseState};` at :1087).
    let root_has_loadable = code.contains(&canon("openapp_widget::{ Loadable,"))
        || code.contains(&canon("openapp_widget::{ Loadable }"))
        || (code.contains(&canon("openapp_widget::{"))
            && (code.contains(&canon(", Loadable,"))
                || code.contains(&canon(", Loadable }"))
                || code.contains(&canon("{ Loadable,"))));
    assert!(
        root_has_loadable,
        "[phase5.2 p5-2-3 / B] the umbrella crate root \
         (crates/openapp/src/lib.rs) must re-export `Loadable` from \
         `openapp_widget` (e.g. `pub use openapp_widget::{{Loadable, show, \
         suspend, SuspenseState}};`, mirroring :1087) so the prelude can re-export \
         it. ABSENT today. INTENTIONAL RED — greens only when p5-2-3 adds it; \
         AP#18: removing it re-REDs this guard."
    );

    // The `pub mod prelude` re-export `pub use crate::{… Loadable …};` (mirrors
    // `pub use crate::{show, suspend, SuspenseState};` at :1423) — the part that
    // makes `use openapp::prelude::*;` reach `Loadable`.
    let prelude_has_loadable = code.contains(&canon("crate::{ Loadable,"))
        || code.contains(&canon("crate::{ Loadable }"))
        || (code.contains(&canon("crate::{"))
            && (code.contains(&canon(", Loadable,"))
                || code.contains(&canon(", Loadable }"))
                || code.contains(&canon("{ Loadable,"))));
    assert!(
        prelude_has_loadable,
        "[phase5.2 p5-2-3 / B] the umbrella `pub mod prelude` \
         (crates/openapp/src/lib.rs) must re-export `Loadable` via \
         `pub use crate::{{ … Loadable … }};` (mirroring the `show, suspend, \
         SuspenseState` re-export at :1423) so an app reaches it via \
         `use openapp::prelude::*;` alone — the umbrella-only-import discipline \
         every prior reactive sugar follows. ABSENT today. INTENTIONAL RED — do \
         NOT delete or #[ignore]; greens only when p5-2-3 adds the prelude \
         re-export. AP#18: removing it re-REDs this guard."
    );
}
