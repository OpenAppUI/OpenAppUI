//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 A3 (`Sizable` trait + `Sizing` alias).
//!
//! # What this pins (Stream A — Layout sizing)
//! Phase 6.6 Stream A specifies a NEW trait module
//! `crates/openapp-widget/src/sizable.rs` (greenfield — does NOT exist on this
//! tree) exposing the per-widget sizing surface
//! (`docs/build/phase6.6/INDEX.md` "Stream A — Layout sizing", lines 51-113):
//!
//! ```text
//! pub type Sizing = LayoutStyle;                 // the carrier alias
//!
//! pub trait Sizable {
//!     // 2 required accessors (the ONLY per-widget cost beyond a `sizing: Sizing` field):
//!     fn sizing(&self) -> &Sizing;
//!     fn sizing_mut(&mut self) -> &mut Sizing;
//!
//!     // 6 default builders, authored ONCE on the trait, each `impl Into<Dimension>`:
//!     fn width(self, value: impl Into<Dimension>) -> Self;
//!     fn height(self, value: impl Into<Dimension>) -> Self;
//!     fn min_width(self, value: impl Into<Dimension>) -> Self;
//!     fn min_height(self, value: impl Into<Dimension>) -> Self;
//!     fn max_width(self, value: impl Into<Dimension>) -> Self;
//!     fn max_height(self, value: impl Into<Dimension>) -> Self;
//!
//!     // default: the runtime read point (delegated from `Widget::layout_style`):
//!     fn into_layout_style(&self) -> LayoutStyle { *self.sizing() }
//! }
//! ```
//!
//! …AND both `Sizable` and `Dimension` must be re-exported from
//! `crates/openapp-widget/src/lib.rs` (`Dimension` is NOT re-exported there
//! today; `LayoutStyle` already is, at lib.rs:166-168) so the sizing surface is
//! reachable through `openapp-widget` (it then flows to the widgets prelude +
//! the umbrella per INDEX line 100-101).
//!
//! # The gap (ground-truth verified on this tree, branch claude/umbrella-reachability)
//! `crates/openapp-widget/src/sizable.rs` does NOT exist — confirmed by an `ls`
//! miss and the absence of any `mod sizable;` decl in `src/lib.rs` (the module
//! list ends at `reactive`/`reactive_queue`/`runtime`/`shadow`/… — no `sizable`).
//! `LayoutStyle` is the existing struct at `crates/openapp-widget/src/layout.rs:613`
//! (already `Clone, Copy, Debug, Default, PartialEq`) which the alias
//! `type Sizing = LayoutStyle;` will name. `Dimension` is the existing enum at
//! `crates/openapp-style/src/dimension.rs:11` (`Px`/`Percent`/`Auto`), a dep of
//! `openapp-widget` (Cargo.toml:30) but NOT re-exported from the widget crate
//! root (a grep for `Dimension` in `src/lib.rs` returns nothing).
//!
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! `Sizable` / `Sizing` / the re-exports are an ABSENT-but-specified API. A
//! behavioral RED that *names* them cannot COMPILE (the symbols do not exist),
//! so it could never run to assert a downstream observable. Per the GREENFIELD
//! source-presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on
//! `main` are the point"; precedent `spec_red_p5_3_dynamic_api.rs` and the AP#15
//! source-presence idiom) this witness instead reads the crate SOURCE at runtime
//! via `std::fs::read_to_string`, STRIPS comments first (so a doc-comment or
//! `//` / `/* */` mention of `Sizable` cannot false-GREEN it), and asserts the
//! FULL spec'd trait + alias + accessors + 6 builders + default + the re-exports
//! are present. It references no crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`) so it COMPILES today, and it FAILS today at the
//! genuine presence assertion because the API is genuinely absent — NOT a compile
//! error, NOT a missing-file panic (the source readers below are defensive: an
//! absent file yields an empty string so the assertion fails with a clear
//! message, never an `unwrap` panic).
//!
//! # AP#18 revert-replay
//! When the A3 card lands `src/sizable.rs` (`pub trait Sizable` + `pub type
//! Sizing = LayoutStyle` + the 2 accessors + 6 `impl Into<Dimension>` builders +
//! the `into_layout_style` default) and re-exports `Sizable` + `Dimension`
//! through `src/lib.rs`, these assertions flip GREEN. Reverting that production
//! code (deleting `sizable.rs`, dropping the alias, removing an accessor/builder,
//! or removing a re-export) must RE-RED this witness — that is the falsifiable
//! acceptance gate, the band-aid-immune part: the assertion tracks the genuine
//! API presence in source, not a return-value/trace proxy. Comment-stripping
//! ensures it cannot be greened by a doc-comment mention alone.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring the A3 card specifies (sizable.rs + the re-exports).
//!
//! # Registry
//! docs/build/phase6.6/INDEX.md

/// Read a file relative to a base dir; an ABSENT file yields an EMPTY string
/// (NOT a panic) so a not-yet-created `src/sizable.rs` fails the downstream
/// presence assertion with a clear message rather than an `unwrap` panic
/// (right-reason RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `Sizable` cannot false-GREEN the presence
/// assertions. Simple two-state scanner — sufficient for signature matching
/// (does not need to be a full lexer; it only over-strips inside string
/// literals, which these signatures contain none of).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping / multi-line bodies in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-widget source
/// file (relative to this crate's manifest dir).
fn widget_src_norm(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

// SPEC-RED(phase6.6 A3): the NEW module crates/openapp-widget/src/sizable.rs must
// exist and declare `pub trait Sizable` over the EXISTING `LayoutStyle` carrier.
// The arm requires the trait's accessor to return `LayoutStyle` itself AND no
// `Sizing` alias (two root names for one type) — the one-struct carrier.
#[test]
fn sizable_trait_over_the_layout_style_carrier_present() {
    let norm = widget_src_norm("src/sizable.rs");

    // Right-reason guard: distinguish "file absent / module not started" from a
    // present-but-divergent declaration, so a setup gap reads as a clear message
    // rather than a confusing substring miss.
    assert!(
        !norm.is_empty(),
        "phase6.6 A3: crates/openapp-widget/src/sizable.rs does not exist yet \
         (greenfield NEW module per INDEX line 59). The A3 card must create it \
         declaring `pub trait Sizable` over the existing `LayoutStyle`."
    );

    // The carrier (INDEX line 60): the EXISTING `LayoutStyle` struct (layout.rs)
    // — NOT a fresh duplicate type — so the reconciler reads one struct. The
    // maintainer approval was conditional on this exact carrier.
    let compact: String = norm.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact.contains("fnsizing(&self)->&LayoutStyle")
            && compact.contains("fnsizing_mut(&mutself)->&mutLayoutStyle")
            && !compact.contains("pubtypeSizing"),
        "phase6.6 A3 (INDEX line 60): src/sizable.rs's `Sizable` accessors must \
         borrow the existing `LayoutStyle` struct (NOT a new duplicate type, and \
         no `Sizing` alias: card api-root-only). Absent or divergent (comments \
         stripped before matching, so a comment mention does not count)."
    );

    // The trait itself (INDEX line 61): `pub trait Sizable`.
    assert!(
        norm.contains("pub trait Sizable"),
        "phase6.6 A3 (INDEX lines 59-66): src/sizable.rs must declare \
         `pub trait Sizable`. Absent today. Green ONLY by landing the real trait."
    );
}

// SPEC-RED(phase6.6 A3): the trait must carry the 2 REQUIRED accessors —
// `fn sizing(&self) -> &Sizing` and `fn sizing_mut(&mut self) -> &mut Sizing`
// (INDEX line 61). These are the only per-widget cost beyond a `sizing: Sizing`
// field; the 6 builders + into_layout_style are authored ONCE as defaults atop
// them. Absent today; greens when the A3 card lands the trait.
#[test]
fn sizable_required_accessors_present() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "phase6.6 A3: crates/openapp-widget/src/sizable.rs does not exist yet \
         (greenfield NEW module per INDEX line 59). The A3 card must create it \
         exposing the `sizing` / `sizing_mut` required accessors."
    );

    assert!(
        norm.contains("fn sizing(&self) -> &LayoutStyle")
            || norm.contains("fn sizing (& self) -> & LayoutStyle"),
        "phase6.6 A3 (INDEX line 61): `Sizable` must declare the required \
         accessor `fn sizing(&self) -> &LayoutStyle`. Absent or divergent."
    );
    assert!(
        norm.contains("fn sizing_mut(&mut self) -> &mut LayoutStyle")
            || norm.contains("fn sizing_mut (& mut self) -> & mut LayoutStyle"),
        "phase6.6 A3 (INDEX line 61): `Sizable` must declare the required \
         accessor `fn sizing_mut(&mut self) -> &mut LayoutStyle`. Absent or divergent."
    );
}

// SPEC-RED(phase6.6 A3): all 6 default builders — width / height / min_width /
// min_height / max_width / max_height — must be authored ONCE on the trait, each
// taking `impl Into<Dimension>` (INDEX lines 62-63). This is what makes a bare
// number = pixels ergonomic via the A1 `From<f32>/From<i32>` impls. Absent today;
// greens when the A3 card lands the trait defaults.
#[test]
fn sizable_six_into_dimension_builders_present() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "phase6.6 A3: crates/openapp-widget/src/sizable.rs does not exist yet \
         (greenfield NEW module per INDEX line 59). The A3 card must create it \
         exposing the 6 `impl Into<Dimension>` builders."
    );

    // Each builder is a consuming, `Self`-returning setter authored ONCE on the
    // trait. The load-bearing detail is the `impl Into<Dimension>` parameter (so
    // `.width(300.0)` works via the A1 From-impls) — assert builder-name +
    // `impl Into<Dimension>` together, tolerant of the parameter identifier.
    for builder in [
        "width",
        "height",
        "min_width",
        "min_height",
        "max_width",
        "max_height",
    ] {
        // Two accepted spellings of the normalized signature head: the parameter
        // name is the maker's choice (e.g. `value`/`v`/`w`), so match the fn
        // keyword + builder name immediately followed by an open paren, then
        // separately require the `impl Into<Dimension>` parameter type appears.
        let fn_head_tight = format!("fn {builder} (");
        let fn_head_compact = format!("fn {builder}(");
        assert!(
            norm.contains(&fn_head_tight) || norm.contains(&fn_head_compact),
            "phase6.6 A3 (INDEX lines 62-63): `Sizable` must declare the builder \
             `fn {builder}(self, value: impl Into<Dimension>) -> Self` (authored \
             ONCE as a trait default). The `fn {builder}(` head is absent — green \
             ONLY by landing the real builder."
        );
    }

    // The `impl Into<Dimension>` parameter type must appear — at least 6 times
    // (one per builder). Count occurrences in the normalized source so a single
    // stray mention cannot satisfy the requirement for all 6 builders.
    let into_dim_tight = "impl Into < Dimension >";
    let into_dim_compact = "impl Into<Dimension>";
    let count = norm.matches(into_dim_tight).count() + norm.matches(into_dim_compact).count();
    assert!(
        count >= 6,
        "phase6.6 A3 (INDEX lines 62-63): all 6 builders (width/height/min_width/\
         min_height/max_width/max_height) must each take `impl Into<Dimension>` — \
         found only {count} `impl Into<Dimension>` parameter(s) in src/sizable.rs \
         (need ≥ 6). A bare number = pixels relies on this + the A1 From-impls. \
         Green ONLY by landing all 6 builders."
    );
}

// SPEC-RED(phase6.6 A3): the default `fn into_layout_style(&self) -> LayoutStyle`
// must be authored on the trait (INDEX line 63: `into_layout_style() =
// *self.sizing()`). This is the SOLE runtime read point — a participating
// widget's one-line `Widget::layout_style` delegate calls it, satisfying the
// cross-cutting "zero new runtime hooks" constraint (INDEX cross-cutting #1).
// Absent today; greens when the A3 card lands the trait default.
#[test]
fn sizable_into_layout_style_default_present() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "phase6.6 A3: crates/openapp-widget/src/sizable.rs does not exist yet \
         (greenfield NEW module per INDEX line 59). The A3 card must create it \
         exposing the `into_layout_style` default."
    );

    assert!(
        norm.contains("fn into_layout_style(&self) -> LayoutStyle")
            || norm.contains("fn into_layout_style (& self) -> LayoutStyle")
            || norm.contains("fn into_layout_style(&self) -> crate::LayoutStyle")
            || norm.contains("fn into_layout_style (& self) -> crate :: LayoutStyle"),
        "phase6.6 A3 (INDEX line 63): `Sizable` must declare the default \
         `fn into_layout_style(&self) -> LayoutStyle` (= `*self.sizing()`) — the \
         SOLE runtime read point, delegated from `Widget::layout_style` so NO new \
         runtime hook is added (cross-cutting constraint #1). Absent or divergent."
    );
}

// SPEC-RED(phase6.6 A3): `Sizable` AND `Dimension` must be re-exported from
// crates/openapp-widget/src/lib.rs so the sizing surface is reachable through the
// widget crate root (INDEX lines 100-101; `LayoutStyle` already is, at
// lib.rs:166-168; `Dimension` is NOT today). Absent today; greens when the A3
// card adds the re-exports.
#[test]
fn widget_lib_reexports_sizable_and_dimension() {
    let norm = widget_src_norm("src/lib.rs");

    assert!(
        !norm.is_empty(),
        "phase6.6 A3: failed to read crates/openapp-widget/src/lib.rs — expected \
         to exist on this tree."
    );

    // `Sizable` must be re-exported (the new module's trait). Word-boundary-ish
    // guards so an unrelated identifier cannot satisfy it: it must appear as a
    // re-exported item (followed by `,` / ` ` / `}`) or in a `use sizable::`
    // path — but NOT merely as the `mod sizable;` decl alone (which does not make
    // the trait reachable through the crate root).
    let reexports_sizable = norm.contains("pub use sizable::")
        || norm.contains("pub use crate::sizable::")
        || norm.contains(" Sizable,")
        || norm.contains("{Sizable,")
        || norm.contains("{ Sizable,")
        || norm.contains(" Sizable }")
        || norm.contains(" Sizable;");
    assert!(
        reexports_sizable,
        "phase6.6 A3 (INDEX lines 100-101): crates/openapp-widget/src/lib.rs must \
         re-export `Sizable` (e.g. `pub use sizable::Sizable;` or include it in a \
         `pub use sizable::{{Sizable, ...}};`) so the trait is reachable through \
         the widget crate root (then the widgets prelude + umbrella). The \
         re-export is absent today (a bare `mod sizable;` decl does not count — \
         the trait must be publicly re-exported). Green ONLY by adding it; a \
         comment mention does not count (comments stripped before matching)."
    );

    // `Dimension` must ALSO be re-exported (NOT present today — confirmed by a
    // grep miss in src/lib.rs). It is the type the 6 builders take via
    // `impl Into<Dimension>`, so app code reaching the widget root needs it in
    // scope (e.g. for `Dimension::Percent`). `LayoutStyle` is already re-exported
    // at lib.rs:166-168 — `Dimension` joins that surface.
    let reexports_dimension = norm.contains(" Dimension,")
        || norm.contains("{Dimension,")
        || norm.contains("{ Dimension,")
        || norm.contains(" Dimension }")
        || norm.contains(" Dimension;")
        || norm.contains("pub use openapp_style::Dimension")
        || norm.contains("pub use openapp_style :: Dimension");
    assert!(
        reexports_dimension,
        "phase6.6 A3 (INDEX lines 100-101): crates/openapp-widget/src/lib.rs must \
         ALSO re-export `Dimension` (it is NOT today — `Dimension` does not appear \
         in src/lib.rs). The 6 `Sizable` builders take `impl Into<Dimension>`, so \
         app code reaching the widget root needs `Dimension` in scope (e.g. for \
         `Dimension::Percent`). Green ONLY by adding the real re-export \
         (e.g. `pub use openapp_style::Dimension;`); deleting or #[ignore]-ing \
         this witness is a band-aid (AP#18), not a fix."
    );
}
