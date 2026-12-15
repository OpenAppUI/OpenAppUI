//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 5.2 SplitView interactive divider-resize public API
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase5.2 p5-2-1.** This file lands on `main`
//! UN-`#[ignore]`'d and STAYS RED until the execution card wires the production
//! API. RED is the entire mechanism here — a falsifiable, executable acceptance
//! gate that proves the documented-but-absent builder surface genuinely does not
//! exist yet. DO NOT add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert any assertion. The ONLY sanctioned green is the production code
//! landing the spec'd signatures (see "How it GREENS" below).
//!
//! Registry: docs/build/phase5.2/INDEX.md (RED-test registry + card p5-2-1).
//! Scoping:  docs/build/phase5.2/SPLITVIEW_INTERACTIVE_RESIZE_SCOPING.md
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins
//! ────────────────────────────────────────────────────────────────────────
//!
//! Phase 5.2 un-defers the v0.2 `SplitView` drag handle. The plan's two LOCKED
//! user decisions add a *public* builder surface to `SplitView` that does not
//! exist on the current tree:
//!
//! - **R1 (resizable):** a 6th additive builder
//!   `pub fn resizable(self, on: bool) -> Self` (default `true`). When `false`,
//!   `handle()` early-returns `Ignored` and `cursor_icon()` early-returns `None`,
//!   mirroring the `Sidebar` gate.
//! - **R2 (divider):** a user-configured CSS-gutter-style property —
//!   `pub fn divider(self, style: DividerStyle) -> Self` + a public
//!   `DividerStyle { pub width: f32, pub color: Option<Color> }` (default
//!   `width 0.0` = no gutter, preserving today's zero-gap abutting geometry).
//!   **hairline-parts:** R2 is now `pub fn divider_style(self, style:
//!   HairlineStyle) -> Self` (the shared PART kind) and the `DividerStyle` bag
//!   is retired; the R2 arms below pin the new shape (see the R2 section).
//!
//! This is the **AP#15 SOURCE-PRESENCE idiom** (precedent:
//! `crates/openapp-widgets/tests/spec_red_widgets-catalog-layout-containers.rs`,
//! `crates/openapp-geo/tests/ap15_structural_is_dark_cascade_single_definition.rs`).
//! The pinned symbols are *absent* today, so a compiling call to them is
//! impossible — a behavioral witness would be a COMPILE error (the wrong-reason
//! RED). Instead this test reads `crates/openapp-widgets/src/sidebar.rs` as
//! TEXT via `std::fs`, strips comments, canonicalizes formatting (drops all
//! whitespace + rustfmt's trailing commas — so a rustfmt-wrapped signature
//! still matches; see `canon`), and asserts the FULL spec'd public signatures
//! are present. It references NO `openapp-widgets` symbol, so it COMPILES and
//! RUNS, then fails at the genuine source-presence assertion (a right-reason
//! RED — not a compile/setup/proxy error).
//!
//! > The *behavioral* correctness of the drag (the `fraction` Signal moves, the
//! > region rects re-split, the resize cursor fires) is witnessed SEPARATELY by
//! > the plan's behavioral RED witness that drives `Runtime::dispatch_event`.
//! > THIS file pins only the **public API surface shape** R1+R2 binds — the
//! > signature/name drift a behavioral test cannot witness (the absent symbols
//! > cannot even be named in code without a compile error).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why RED today (the genuine assertion that fails)
//! ────────────────────────────────────────────────────────────────────────
//!
//! On the current tree `crates/openapp-widgets/src/sidebar.rs`:
//!
//! - `SplitView` (struct at `sidebar.rs:1467`) exposes exactly five builders —
//!   `new` / `orientation` / `split` / `min_leading` / `min_trailing`
//!   (`sidebar.rs:1523-1569`). There is **NO** `resizable` builder and **NO**
//!   `divider` builder on `SplitView`.
//! - `Widget::handle` for `SplitView` is a no-op stub returning
//!   `EventResult::Ignored` — the gap (`sidebar.rs:1673`, the
//!   "v0.2 drag handle would add a MouseDown/Move/Up state machine" comment).
//! - There is **NO** `DividerStyle` type anywhere under
//!   `crates/openapp-widgets/src` (the only `divider`-named items are the
//!   unrelated free fns `divider()` / `divider_horizontal()` /
//!   `divider_vertical()` in `src/divider.rs`, which return `Divider`, NOT a
//!   consuming `SplitView` builder).
//!
//! **Collision guard (why these asserts are exact, not loose substrings):**
//! `sidebar.rs` ALSO houses `Sidebar`, which HAS its own
//! `pub fn resizable(mut self, resizable: bool) -> Self` (`sidebar.rs:581`) and
//! mentions `resizable` / `divider` throughout its rustdoc. A bare
//! `contains("fn resizable")` would FALSE-GREEN on Sidebar's builder. So each
//! assertion pins the EXACT spec'd signature string after comment-stripping:
//!   - `fn resizable(self, on: bool) -> Self` — note `self` (NOT Sidebar's
//!     `mut self`) and the param name `on` (NOT Sidebar's `resizable`).
//!   - `fn divider(self, style: DividerStyle) -> Self` — note the consuming
//!     `self` + `DividerStyle` param (NOT `divider.rs`'s `fn divider() -> Divider`).
//!   - `struct DividerStyle` + `pub width: f32` + `pub color: Option<Color>`.
//! Comment-stripping removes the rustdoc/`//` mentions of these names so only a
//! REAL code signature can satisfy the assertion (band-aid-immune to a doc edit).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS (the EXACT signature strings the card adds)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Card p5-2-1 adds to `impl SplitView` (and a public `DividerStyle` type) in
//! `crates/openapp-widgets/src/sidebar.rs`. These source signatures (after
//! comment-stripping + the `canon` format-canonicalization — so rustfmt
//! wrapping/trailing-commas do not matter) flip each test GREEN:
//!
//!   pub fn resizable(self, on: bool) -> Self          // R1 builder
//!   pub fn divider(self, style: DividerStyle) -> Self // R2 builder
//!   pub struct DividerStyle                            // R2 type
//!   pub width: f32                                     // R2 field
//!   pub color: Option<Color>                           // R2 field
//!
//! (`Color` is `openapp_paint::Color`, re-exported at
//! `crates/openapp-paint/src/lib.rs:29`.) Each test asserts the FULL signature,
//! not just the method name, so a partial/wrong-shape implementation stays RED.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! These guards land RED (no production change in the planning phase). Once
//! card p5-2-1 lands the builders + `DividerStyle`, the signature substrings
//! appear in `sidebar.rs` and the tests flip GREEN with NO edit to this file.
//! REVERTING the wiring — removing the `resizable` / `divider` builders or the
//! `DividerStyle` type — drives them back to RED. The guard catches the
//! public-surface regression directly: it reads the signatures in the source,
//! not a behavioral proxy.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Lightweight (no Skia render stack touched)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Pure `std::fs` source-presence — references no `openapp-widgets` symbol and
//! touches no `openapp-signals` runtime, so it needs NO thread-affinity worker
//! pattern (the crate's runtime-touching tests use one; this one does not run on
//! the runtime at all). It builds in the existing `openapp-widgets` test target.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until a
/// `Cargo.toml` containing a `[workspace]` table is found. Worktree-agnostic
/// (mirrors `ap15_structural_is_dark_cascade_single_definition.rs:workspace_root`).
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/split_view.rs`, the file that
/// owns `SplitView`. R1 + R2 (the `resizable` / `divider` builders) landed in
/// `sidebar.rs` per the scoping brief §7; split-view-file moved `SplitView` out
/// of `sidebar.rs` into its own file, and the haystack follows it.
fn split_view_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("splitter.rs")
}

/// Read `split_view.rs` as text.
fn split_view_src() -> String {
    let path = split_view_src_path();
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("openapp-widgets: {} must be readable: {e}", path.display()))
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) from
/// `src`, so that rustdoc/comment MENTIONS of `resizable` / `divider` /
/// `DividerStyle` (which pepper `Sidebar`'s and `SplitView`'s docs) cannot
/// FALSE-GREEN a signature assertion. Only REAL code text survives.
///
/// This is a deliberately simple stripper sufficient for signature-presence:
/// it does not honor `//` or `/*` appearing inside string/char literals, which
/// do not occur in the spec'd builder signatures (they contain no `//` or
/// `/*`). The whole-file strip is conservative — at worst it removes a code
/// span that contained a comment-opener inside a string, which would only make
/// the test MORE likely to (correctly) stay RED, never falsely GREEN, because
/// the spec'd signatures themselves carry no comment tokens.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize a signature/source span to a **formatting-insensitive** token
/// sequence so a `.contains` substring assertion greens regardless of how
/// rustfmt lays the real code out. Two transforms:
///   1. Remove ALL whitespace — collapses single-line vs multi-line-wrapped
///      signatures (`fn divider(\n  self,\n  style: DividerStyle,\n) -> Self`
///      and `fn divider(self, style: DividerStyle) -> Self` canonicalize equal).
///   2. Drop rustfmt's trailing comma before a closing `)`, `>`, or `}` (the
///      `,)` / `,>` / `,}` idiom rustfmt emits on a wrapped arg list, generic
///      arg list, or struct-field list), so the inline needle (no trailing
///      comma) matches the wrapped haystack.
/// This is strictly tighter than a bare whitespace-collapse: it does NOT let a
/// DIFFERENT signature slip through — `fn resizable(mut self, resizable: bool)`
/// canonicalizes to a distinct token sequence from `fn resizable(self, on: bool)`,
/// so the Sidebar collision is still rejected (proven by the greenability trace
/// in the planning notes). It is the minimal extra robustness the layout-
/// containers precedent's `normalize_ws` lacks — needed here because a `divider`
/// signature can rustfmt-wrap.
fn canon(s: &str) -> String {
    let despaced: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    despaced
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Comment-stripped + format-canonicalized `split_view.rs` source — the canonical
/// haystack every assertion below queries via `.contains(&canon(needle))`.
fn split_view_code() -> String {
    canon(&strip_comments(&split_view_src()))
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor — the haystack must contain the KNOWN-present `SplitView`
// surface, else the strip/normalize broke and a later assertion could falsely
// "pass" by querying garbage. This must always hold (today AND after p5-2-1).
// ─────────────────────────────────────────────────────────────────────────

/// Guard the discriminator: confirm `split_view.rs` still hosts `SplitView` and
/// its known five builders survive comment-stripping. If THIS fails, the
/// source layout moved or the stripper is broken — fix the test infra, do not
/// touch the RED assertions below.
#[test]
fn p5_2_split_view_source_hosts_splitview_surface() {
    let code = split_view_code();
    assert!(
        code.contains(&canon("pub struct Splitter")),
        "p5-2 sanity floor: comment-stripped split_view.rs must still contain \
         `pub struct SplitView` — the source layout moved or strip_comments() \
         broke. (Resolve the infra before trusting the RED assertions.)"
    );
    // The five known-present builders (spec §7 baseline) must survive the strip.
    for sig in [
        "fn orientation(mut self, o: impl Into<openapp_widget::MaybeSignal<Orientation>>) -> Self",
        "fn sizes(mut self, s: impl Into<openapp_signals::SignalBinding<Vec<f32>>>) -> Self",
        "fn mins(mut self, m: Vec<f32>) -> Self",
    ] {
        assert!(
            code.contains(&canon(sig)),
            "p5-2 sanity floor: comment-stripped split_view.rs must still contain the \
             known SplitView builder `{sig}` — strip_comments()/canon() broke or the \
             builder was renamed. Fix the infra; do NOT touch the RED guards."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// R1 — resizable(bool) builder (LOCKED user decision R1; default true).
// ─────────────────────────────────────────────────────────────────────────

/// **R1 — `SplitView::resizable(self, on: bool) -> Self` is present.**
///
/// RED today: `SplitView` has no `resizable` builder. The EXACT spec'd
/// signature (`self`, NOT `mut self`; param `on`, NOT `resizable`) is absent —
/// so this does NOT collide with `Sidebar`'s
/// `pub fn resizable(mut self, resizable: bool) -> Self` (`sidebar.rs:581`),
/// which differs in BOTH the receiver and the param name. Comment-stripping
/// removes every rustdoc mention of `resizable`, so only a real code signature
/// can satisfy this. GREEN when card p5-2-1 adds the builder.
#[test]
fn p5_2_splitview_resizable_builder_present() {
    let code = split_view_code();
    assert!(
        code.contains(&canon("fn resizable(self, on: bool) -> Self")),
        "[phase5.2 p5-2-1 / R1] SplitView interactive resize requires the additive \
         builder `pub fn resizable(self, on: bool) -> Self` (default true; when false, \
         handle() early-returns Ignored + cursor_icon() early-returns None) — ABSENT \
         from crates/openapp-widgets/src/split_view.rs today (the SplitView impl ships \
         only new/orientation/split/min_leading/min_trailing at sidebar.rs:1523-1569). \
         The EXACT signature is required so this does NOT match Sidebar's distinct \
         `fn resizable(mut self, resizable: bool) -> Self` at sidebar.rs:581. \
         INTENTIONAL RED — do NOT delete or #[ignore]; greens only when p5-2-1 lands \
         the builder. AP#18: removing it re-REDs this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// R2 — the divider gutter builder.
//
// hairline-parts (re-pointed; the R2 contract — "SplitView carries a
// user-configured divider gutter builder" — is unchanged): the p5-2-1 shape
// `divider(self, style: DividerStyle)` + the per-widget `DividerStyle { width,
// color }` bag was retired by the owner's three-axes ruling (no per-widget
// style bags). The gutter is now the PARTS-axis builder
// `divider_style(self, style: HairlineStyle)`, typed by the shared HAIRLINE
// kind (`width` → `thickness`, `color` → `color`, plus `inset`).
// ─────────────────────────────────────────────────────────────────────────

/// **R2a — `SplitView::divider_style(self, style: HairlineStyle) -> Self` is
/// present.** The EXACT consuming signature is required: it does NOT collide
/// with the unrelated free fns `fn divider() -> Divider` /
/// `fn divider_horizontal()` / `fn divider_vertical()` in `src/divider.rs` (a
/// DIFFERENT file this test never reads). AP#18: removing it re-REDs this guard.
#[test]
fn p5_2_splitview_divider_builder_present() {
    let code = split_view_code();
    assert!(
        code.contains(&canon(
            "fn divider_style(self, style: HairlineStyle) -> Self"
        )),
        "[phase5.2 p5-2-1 / R2, re-pointed by hairline-parts] SplitView's user-configured \
         divider gutter is the PARTS-axis builder \
         `pub fn divider_style(self, style: HairlineStyle) -> Self` — ABSENT from \
         crates/openapp-widgets/src/split_view.rs. Do NOT delete or #[ignore]."
    );
}

/// **R2b — the gutter is typed by the shared HAIRLINE kind, and the retired
/// per-widget `DividerStyle` bag stays gone.** A `struct DividerStyle` (or its
/// `pub width: f32` / `pub color: Option<Color>` fields) reappearing in
/// `split_view.rs` is a second, informal style vocabulary for the same part —
/// RED. AP#18: re-adding the bag re-REDs this guard.
#[test]
fn p5_2_dividerstyle_type_present() {
    let code = split_view_code();
    assert!(
        !code.contains(&canon("struct DividerStyle")),
        "[hairline-parts] the per-widget `DividerStyle` bag was retired (owner ruling: \
         per-instance styling only through Styled / Styleable / kind-typed parts) — \
         a `struct DividerStyle` is back in crates/openapp-widgets/src/split_view.rs."
    );
    assert!(
        code.contains(&canon("divider_style: Option<HairlineStyle>")),
        "[hairline-parts] SplitView must hold its gutter as the shared HAIRLINE part \
         (`divider_style: Option<HairlineStyle>` — `None` = no gutter, the zero-blast \
         default) — absent from crates/openapp-widgets/src/split_view.rs."
    );
}
