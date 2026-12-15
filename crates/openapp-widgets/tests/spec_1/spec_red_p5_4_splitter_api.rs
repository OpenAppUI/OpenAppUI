//! INTENTIONAL RED — EXPECTED TO FAIL until phase5.4-splitter p5-4-01a.
//!
//! SOURCE-PRESENCE guard pinning the full spec'd public surface of the NEW
//! N-pane `Splitter` widget (`crates/openapp-widgets/src/splitter.rs`,
//! re-exported from `crates/openapp-widgets/src/lib.rs:301`).
//!
//! # Why RED today
//! `crates/openapp-widgets/src/splitter.rs` DOES NOT EXIST at HEAD
//! (`phase4.7c-exec @ 38dceb93`); no `Splitter` type, no `splitter()` free-fn,
//! and no re-export are present (verified: `grep -rn 'struct Splitter' crates/
//! openapp-widgets/src/` is empty). The N-ary widget is specced only as prose
//! (`WIDGETS.md:2359-2363,2460,2487` Phase-8 Qt-parity catalog; named at
//! `PLAN.md:41,163,248,895,1680`) — its constructor / builder surface is a
//! blank slate (no API specced). The motivating gap is `architectural_debt.md`
//! Entry 29 R4 (`docs/architectural_debt.md:1919`): *"an N-ary / absolute-size
//! SplitView for genuine independent-per-pane resize (the binary one-fraction
//! model re-scales the whole trailing column when an OUTER nested divider is
//! dragged)."*
//!
//! # Why SOURCE-PRESENCE, not BEHAVIORAL
//! The `Splitter` type and its methods are ABSENT, so a compiling behavioral
//! RED is impossible: referencing `Splitter::new(..)` in test code would be a
//! COMPILE error (E0433 unresolved import), NOT a right-reason runtime RED.
//! Per the ABSENT-API witness idiom (precedent:
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`),
//! this guard reads the target source as TEXT via `std::fs`, strips comments
//! (so rustdoc MENTIONS of `splitter` / `collapsible` / `sizes` cannot
//! false-green), strips ALL whitespace (so the matcher is robust to rustfmt's
//! no-space-around-punctuation output and multiline trailing commas), and
//! asserts the EXACT spec'd public signatures are present. The file references no crate symbols (only `std::fs`
//! + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and FAILS today
//! (`splitter.rs` cannot be read). The genuine BEHAVIORAL acceptance gates
//! (N-child non-overlapping placement, conserved find-seam drag, snap-to-min,
//! collapse-to-zero/re-expand, per-gutter cursor band, the N-min over-
//! subscription render solver) are SPECIFIED in the cards as execution-author
//! witnesses — authored AT EXECUTION once the type exists, NOT in this file.
//!
//! # Greens on
//! The phase5.4-splitter widget being built to spec: `splitter.rs` ships the
//! `Splitter` struct with the seven builders below + the `splitter()` free-fn
//! (house convention, mirrors `split_view` at `sidebar.rs:2171`), and the
//! re-export `pub use splitter::{splitter, Splitter};` is added beside the
//! `SplitView` re-export at `lib.rs:301`.
//!
//! # AP#18 revert-replay
//! Reverting the phase5.4-splitter wiring (deleting `splitter.rs` / its
//! re-export) MUST re-RED this guard: the source read fails / the signatures
//! disappear.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase5.4-splitter/INDEX.md`.
//!
//! # Anti-extraction caveat (LOCKED)
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_2_splitview_resize_api.rs:153-258`
//! reads `sidebar.rs` SOURCE TEXT for the SplitView builder signatures, so the
//! execution maker must NOT extract shared clamp helpers (`clamp_leading_extent`)
//! OUT of `sidebar.rs` to satisfy this guard — DUPLICATE them in `splitter.rs`.

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/splitter.rs` — the NEW file the
/// phase5.4-splitter widget card creates. Absent at HEAD.
fn splitter_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("splitter.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the re-export site).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so
/// that rustdoc/comment MENTIONS of `splitter` / `sizes` / `collapsible` etc.
/// cannot false-green a signature-presence assertion. Deliberately simple —
/// sufficient for signature presence (the spec'd signatures carry no comment
/// tokens). Mirrors the stripper in `spec_red_p5_2_splitview_resize_api.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for signature matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND to rustfmt's multiline trailing commas. Applied to BOTH the
/// source haystack and every needle (the `canon(..)` calls below). The earlier
/// "collapse whitespace runs to one space" approach was UN-GREENABLE: rustfmt
/// emits NO space around `(`/`<`/`:`, so hand-spaced needles (e.g. `pub fn new (`)
/// never matched a correctly-built, rustfmt'd `splitter.rs`. Mirrors the matcher
/// idiom in `spec_red_p5_2_splitview_resize_api.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read `splitter.rs` as comment-stripped, fully-canonicalized text (see
/// `canon`). The read itself FAILS today (file absent) — that is the
/// right-reason RED.
fn splitter_canon() -> String {
    let path = splitter_src_path();
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "phase5.4-splitter p5-4-01a: failed to read {} — the Splitter widget file does not \
             exist yet (this is the INTENTIONAL RED; greens when splitter.rs is built to spec): {e}",
            path.display()
        )
    });
    canon(&strip_comments(&raw))
}

/// SPEC-RED: the full spec'd public `Splitter` surface is present in
/// `crates/openapp-widgets/src/splitter.rs`.
///
/// Pins (after comment-stripping + ws-canonicalization), per
/// `docs/build/phase5.4-splitter/SPLITTER_PRELIM_SCOPE.md` §2:
/// - `pub fn new(panes: Vec<...>) -> Self`           (N children, vs `SplitView::new(leading, trailing)`)
/// - `pub fn orientation(self, ...: Orientation) -> Self`  (reused shared enum)
/// - `pub fn sizes(self, ...: Signal<Vec<f32>>) -> Self`   (the LOCKED N-weight model)
/// - `pub fn mins(self, ...: Vec<f32>) -> Self`            (per-pane min px → snap-to-min)
/// - `pub fn resizable(self, ...: bool) -> Self`           (gates all N−1 gutters)
/// - `pub fn divider_style(self, ...: HairlineStyle) -> Self` (the gutter PART —
///   hairline-parts re-point: was `divider(self, ...: DividerStyle)`, the retired
///   per-widget bag; now the shared HAIRLINE kind, same as `SplitView`)
/// - `pub fn collapsible(self, ...: bool) -> Self`         (NET-NEW collapse-to-zero affordance)
///
/// Each `contains` pins the load-bearing signature fragment (the `Vec`/
/// `Signal<Vec<f32>>`/`HairlineStyle`/`Orientation` types), not just the method
/// name, so a wrong-typed builder cannot false-green.
#[test]
fn splitter_public_builder_surface_present() {
    let code = splitter_canon();

    assert!(
        code.contains(&canon("pub struct Splitter")),
        "phase5.4-splitter p5-4-01a: splitter.rs must declare `pub struct Splitter` \
         (SPLITTER_PRELIM_SCOPE.md §2; gap architectural_debt.md:1919 Entry 29 R4)"
    );

    // Constructor: N children as a Vec (the N-ary contract — distinct from
    // SplitView's binary `new(leading, trailing)`).
    assert!(
        code.contains(&canon("pub fn new(panes: Vec<")),
        "phase5.4-splitter p5-4-01a: Splitter must expose `pub fn new(panes: Vec<impl Widget>) -> Self` \
         (the N-child constructor, SPLITTER_PRELIM_SCOPE.md §2)"
    );

    // Orientation builder, reused shared enum.
    assert!(
        code.contains(&canon("pub fn orientation(")) && code.contains(&canon(": Orientation) -> Self")),
        "phase5.4-splitter p5-4-01a: Splitter must expose `pub fn orientation(self, o: Orientation) -> Self`"
    );

    // The LOCKED sizing model: one Signal<Vec<f32>> of N weights.
    assert!(
        code.contains(&canon("pub fn sizes("))
            && code.contains(&canon(": impl Into<openapp_signals::SignalBinding<Vec<f32>>>")),
        "phase5.4-splitter p5-4-01a: Splitter must expose `pub fn sizes(self, s: Signal<Vec<f32>>) -> Self` \
         — the LOCKED N-weight sizing model (SPLITTER_PRELIM_SCOPE.md §2; Taffy-flex is a verified \
         category error per shadow.rs apply_structural_child_placement)"
    );

    // Per-pane minimum extents (snap-to-min).
    assert!(
        code.contains(&canon("pub fn mins(")) && code.contains(&canon(": Vec<f32>) -> Self")),
        "phase5.4-splitter p5-4-01a: Splitter must expose `pub fn mins(self, m: Vec<f32>) -> Self` \
         (per-pane min px → snap-to-min)"
    );

    // Resizable gate (reused).
    assert!(
        code.contains(&canon("pub fn resizable(")) && code.contains(&canon(": bool) -> Self")),
        "phase5.4-splitter p5-4-01a: Splitter must expose `pub fn resizable(self, on: bool) -> Self`"
    );

    // Divider gutter PART (the shared HAIRLINE kind, as on SplitView).
    assert!(
        code.contains(&canon("pub fn divider_style("))
            && code.contains(&canon(": HairlineStyle) -> Self")),
        "phase5.4-splitter p5-4-01a (hairline-parts re-point): Splitter must expose \
         `pub fn divider_style(self, style: HairlineStyle) -> Self`"
    );

    // NET-NEW collapse-to-zero affordance gate.
    assert!(
        code.contains(&canon("pub fn collapsible(")),
        "phase5.4-splitter p5-4-01b: Splitter must expose `pub fn collapsible(self, on: bool) -> Self` \
         (NET-NEW collapse-to-zero affordance — SPLITTER_PRELIM_SCOPE.md decision #2)"
    );
}

/// SPEC-RED: the lowercase free-fn constructor `splitter(...)` (house
/// convention, mirrors `split_view` at `sidebar.rs:2171`) is present in
/// `splitter.rs` AND the type + free-fn are re-exported from `lib.rs:301`
/// beside `SplitView` (coexist, do NOT subsume — SPLITTER_PRELIM_SCOPE.md
/// decision: frozen "Stable from v0.1", `WIDGETS.md:1165`).
#[test]
fn splitter_free_fn_and_reexport_present() {
    let code = splitter_canon();

    // The free-fn constructor in splitter.rs, returning Splitter (NOT Self —
    // it is a free function, so the return-type token pins it distinctly from
    // the inherent `new`).
    assert!(
        code.contains(&canon("pub fn splitter(")) && code.contains(&canon("-> Splitter")),
        "phase5.4-splitter p5-4-01b: splitter.rs must expose the free-fn \
         `pub fn splitter(panes: Vec<impl Widget>) -> Splitter` (house convention, mirrors \
         `split_view` in split_view.rs)"
    );

    // The crate-root re-export beside SplitView (coexist, lib.rs:301).
    let lib_path = widgets_lib_path();
    let lib_raw = std::fs::read_to_string(&lib_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", lib_path.display()));
    let lib_code = canon(&strip_comments(&lib_raw));
    assert!(
        lib_code.contains(&canon("pub use splitter::")) && lib_code.contains("Splitter"),
        "phase5.4-splitter p5-4-01b: lib.rs must re-export the Splitter surface, e.g. \
         `pub use splitter::{{splitter, Splitter}};` beside the existing \
         `pub use split_view::{{split_view, SplitView}};` \
         (coexist, do NOT subsume SplitView)"
    );
}
