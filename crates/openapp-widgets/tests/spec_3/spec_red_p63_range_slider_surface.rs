//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3
//! Pickers & Visual Controls, entry **range-slider** (the dual-thumb
//! `RangeSlider` control = one slider track carrying TWO thumbs over a single
//! combined `Signal<(f32, f32)>` low/high source of truth, with a between-fill,
//! per-thumb hit-test, and a `min_distance` clamp).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-08 (range-slider-two-thumb)
//! lands the dual-thumb control in `crates/openapp-widgets/src/range_slider.rs`
//! (the `pub struct RangeSlider` over a `Signal<(f32, f32)>` + the
//! `range`/`step`/`min_distance`/`on_change` builders + the
//! `pub fn range_slider(...) -> RangeSlider` free fn) PLUS the dual re-export:
//! `crates/openapp-widgets/src/lib.rs` `pub use range_slider::` + `RangeSlider`,
//! AND `crates/openapp/src/lib.rs` carrying `RangeSlider` BOTH in the top-level
//! `openapp_widgets` re-export AND inside the `pub mod prelude { ... }` block
//! body.**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a two-handle range slider beside the existing single-value
//! `Slider`. Today there is no such surface:
//!   - there is NO `crates/openapp-widgets/src/range_slider.rs` module
//!     (`ls crates/openapp-widgets/src/range_slider.rs` → absent on this tree);
//!   - NO `pub struct RangeSlider` / `pub fn range_slider` anywhere under
//!     `crates/openapp-widgets/src/` (verified: `grep -rn 'RangeSlider'
//!     crates/openapp-widgets/src/` is empty — the only slider symbol present is
//!     the single-value `Slider`, `crates/openapp-widgets/src/slider.rs`);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `range_slider` module nor
//!     any `range_slider` / `RangeSlider` re-export;
//!   - `crates/openapp/src/lib.rs` names `RangeSlider` NOWHERE — neither in the
//!     top-level `pub use openapp_widgets::{ … Slider … };` block (lib.rs:701)
//!     NOR inside the `pub mod prelude { … Slider … }` block (lib.rs:1390, the
//!     prelude's `pub use crate::{ … }` at lib.rs:1409). The sibling
//!     single-value `Slider` re-export is the established dual-site precedent
//!     this control mirrors (top-level lib.rs:711, prelude lib.rs:1422).
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence of any
//! of these tokens must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface with
//! no symbol to link against yet. Direct precedent in THIS crate:
//! `tests/spec_red_p61_stack_api.rs` and `tests/spec_red_p61_icon_widget_surface.rs`
//! (both read a not-yet-existing module as `""` so each assert fails at its
//! genuine source-presence claim). This file references no crate symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and FAILS
//! today. A referenced `RangeSlider::new()` in test code would instead be a
//! COMPILE error (E0433 unresolved import) — NOT a right-reason runtime RED —
//! which is exactly why the ABSENT-API idiom reads source as TEXT. Every absent
//! target file reads as `""` via `unwrap_or_default` (NEVER `.expect()`/`panic!`),
//! so each presence `assert!` fires at its OWN genuine source-presence claim
//! with a clear, gap-naming message — never a generic file-read panic.
//!
//! This pins the SHAPE so the control's public surface cannot drift; it is NOT a
//! behavior proxy. The BEHAVIORAL half (a drag on a thumb writes back the
//! corresponding half of the `(f32, f32)` tuple via `self.value.set_if_changed(...)`, the
//! two thumbs cannot cross within `min_distance`, and `on_change` fires the
//! recomposed tuple) is authored by the EXECUTION maker once the symbol exists —
//! see card p63-08 (range-slider-two-thumb). The control is SELF-MANAGING (reuses `Slider`'s
//! track/thumb/`clamp_quantize` geometry, extended to two thumbs with a
//! between-fill + per-thumb hit-test + `min_distance` clamp; `insert_dyn` /
//! `set_root` / `layout` / `paint` prod-mount leaf — NO arena child
//! registration, NO `dynamic()`/`show` reactive node, because the reactive
//! subtree-swap mechanism is DEAD on the prod mount path per react-gap P0),
//! modeled on the single-value `Slider` (`crates/openapp-widgets/src/slider.rs`).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **range-slider** card greens this by landing
//! `crates/openapp-widgets/src/range_slider.rs` with:
//!   - `pub struct RangeSlider` — the self-managing dual-thumb leaf holding a
//!     combined `Signal<(f32, f32)>` low/high source of truth;
//!   - `pub fn new(...)` over that `Signal<(f32, f32)>`;
//!   - `pub fn range(...)` — the `f32` value-domain (min..=max) builder;
//!   - `pub fn step(...)` — the quantization-step builder;
//!   - `pub fn min_distance(...)` — the `f32` minimum low↔high separation clamp;
//!   - `pub fn on_change(...)` — the change-callback builder fired with the
//!     recomposed `(f32, f32)` tuple;
//!   - `pub fn range_slider(...) -> RangeSlider` — the free-fn constructor
//!     (mirroring the house `slider`-family convention);
//! PLUS the DUAL re-export:
//!   - `crates/openapp-widgets/src/lib.rs` — `pub use range_slider::{range_slider,
//!     RangeSlider};` beside the existing `Slider` re-export;
//!   - `crates/openapp/src/lib.rs` — `RangeSlider` added to BOTH the top-level
//!     `pub use openapp_widgets::{ … };` block (so `openapp::RangeSlider`
//!     resolves) AND the `pub mod prelude { … pub use crate::{ … }; }` block body
//!     (so `use openapp::prelude::*;` reaches it), exactly as `Slider` is dual-sited.
//! Reverting the module or EITHER re-export site re-REDs the matching assertion
//! below; in particular, dropping `RangeSlider` from the prelude body while
//! leaving the top-level add re-REDs the prelude-body slice assertion ALONE
//! (the slice is extracted from `pub mod prelude {` onward, so a top-level-only
//! add — which lives BEFORE the prelude block — cannot false-green it).
//!
//! AxRole note: the control publishes a single `AxRole::Slider`
//! `AccessibilityNode` carrying both halves (no new a11y surface) — asserted by
//! the EXECUTION behavioral witness, not here.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-08 (range-slider-two-thumb) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry range-slider). Sibling shape: `tests/spec_red_p61_stack_api.rs`
//! (dual-crate re-export pin), `tests/spec_red_p63_datetime_picker_surface.rs`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/range_slider.rs` — the NEW file
/// card p63-08 (range-slider-two-thumb) creates. Absent at base ref.
fn range_slider_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("range_slider.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the widgets-crate
/// re-export site).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella crate — carries
/// BOTH the top-level `openapp_widgets` re-export AND the `pub mod prelude`).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so that
/// rustdoc/comment MENTIONS of `range_slider` / `RangeSlider` / `min_distance`
/// etc. cannot false-green a signature-presence assertion. Deliberately simple —
/// sufficient for signature presence (the spec'd signatures carry no comment
/// tokens). Mirrors the stripper in `spec_red_p61_stack_api.rs`.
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
/// source haystack and every needle. rustfmt emits NO space around `(`/`<`/`:`,
/// so hand-spaced needles never match a correctly-built file — hence
/// whitespace-free matching. Mirrors `spec_red_p61_stack_api.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read `range_slider.rs` as comment-stripped, fully-canonicalized text. Reads
/// DEFENSIVELY: an absent file (the greenfield case at base ref — the module
/// does not exist yet) reads as `""` (NOT `.expect()`/`panic!`-ed), so each
/// individual presence `assert!` below lands at its OWN genuine source-presence
/// claim with a clear, gap-naming message — not a generic file-read panic.
fn range_slider_canon() -> String {
    let raw = std::fs::read_to_string(range_slider_src_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the widgets-crate `lib.rs` as comment-stripped, fully-canonicalized text
/// (defensive: an absent file reads as `""`, though `lib.rs` exists today).
fn widgets_lib_canon() -> String {
    let raw = std::fs::read_to_string(widgets_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the umbrella-crate `lib.rs` as comment-stripped, fully-canonicalized
/// text — the WHOLE file (top-level re-exports + prelude). Defensive `""`.
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Extract ONLY the body of the `pub mod prelude { … }` block from the umbrella
/// `lib.rs` (comment-stripped + canonicalized), as a distinct slice from the
/// top-level `pub use openapp_widgets::{ … }` re-export blocks that live BEFORE
/// it. This is the false-green guard the prompt requires: a top-level-only
/// `RangeSlider` add (in the `pub use openapp_widgets::{ … }` block at lib.rs:701,
/// which precedes the prelude) does NOT appear in this slice, so the prelude-body
/// assertion stays RED until the symbol is ALSO added inside `pub mod prelude`.
///
/// `pub mod prelude {` is the FINAL top-level item in `crates/openapp/src/lib.rs`
/// (it opens at lib.rs:1390 and its `}` is the last line of the file, lib.rs:1599),
/// so the slice = everything from the `pubmodprelude{` marker to end-of-source.
/// Returns `""` if the marker is absent so the assertion fails at its genuine
/// presence claim, never a slice/panic.
fn umbrella_prelude_body_canon() -> String {
    let whole = umbrella_lib_canon();
    let marker = canon("pub mod prelude {");
    match whole.find(&marker) {
        Some(idx) => whole[idx + marker.len()..].to_string(),
        None => String::new(),
    }
}

/// SPEC-RED (a): the dual-thumb `RangeSlider` control struct exists over a
/// combined `Signal<(f32, f32)>` low/high source of truth, with the constructor.
#[test]
fn range_slider_struct_and_new_present() {
    let code = range_slider_canon();

    assert!(
        code.contains(&canon("pub struct RangeSlider")),
        "phase6.3 p63-08 (range-slider-two-thumb): range_slider.rs must declare `pub struct RangeSlider` — the \
         self-managing dual-thumb control (gap = no `pub struct RangeSlider` anywhere under \
         crates/openapp-widgets/src at base ref b6253acc; checked comment-stripped). \
         Land card p63-08 (range-slider-two-thumb)."
    );

    // Constructor over the combined low/high tuple Signal — the `Signal<(f32, f32)>`
    // token is load-bearing (pins the dual-value source of truth, not a single value).
    assert!(
        code.contains(&canon("pub fn new(")) && code.contains(&canon("SignalBinding<(f32,f32)>")),
        "phase6.3 p63-08 (range-slider-two-thumb): RangeSlider must expose `pub fn new(...)` over a \
         `Signal<(f32, f32)>` low/high source of truth (the dual-value tuple is the \
         load-bearing token — a single-value `Signal<f32>` must NOT false-green). \
         Absent today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );
}

/// SPEC-RED (b): the `range` / `step` / `min_distance` builders exist, with
/// `min_distance` pinned to `f32` (the minimum low↔high separation clamp).
#[test]
fn range_slider_range_step_min_distance_builders_present() {
    let code = range_slider_canon();

    assert!(
        code.contains(&canon("pub fn range(")),
        "phase6.3 p63-08 (range-slider-two-thumb): RangeSlider must expose `pub fn range(...)` — the f32 \
         value-domain (min..=max) builder. Absent today (checked comment-stripped). \
         Land card p63-08 (range-slider-two-thumb)."
    );

    assert!(
        code.contains(&canon("pub fn step(")),
        "phase6.3 p63-08 (range-slider-two-thumb): RangeSlider must expose `pub fn step(...)` — the \
         quantization-step builder (reused from Slider's clamp_quantize geometry). \
         Absent today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );

    // `min_distance` pins the `f32` token: the minimum low↔high separation clamp
    // is the distinguishing dual-thumb invariant.
    assert!(
        code.contains(&canon("pub fn min_distance(")) && code.contains(&canon("f32")),
        "phase6.3 p63-08 (range-slider-two-thumb): RangeSlider must expose `pub fn min_distance(...)` taking an \
         `f32` — the minimum low↔high separation clamp (the two thumbs cannot cross within it). \
         Absent today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );
}

/// SPEC (c), INVERTED by owner ruling #1 (audit 2026-09, A6-15): NO
/// `on_change(...)` builder — the recomposed `(f32, f32)` tuple is written to
/// the bound Signal via `self.drag.write(&self.value, ..)`, which IS the change channel.
#[test]
fn range_slider_has_no_on_change_builder_per_owner_ruling_1() {
    let code = range_slider_canon();
    assert!(
        !code.contains(&canon("pub fn on_change(")),
        "owner ruling #1: `RangeSlider` must NOT expose an `on_change(...)` callback builder — \
         the per-thumb drag writes the recomposed tuple into the bound Signal (observe it with \
         an `effect`). A resurrected builder re-REDs this."
    );
    assert!(
        code.contains(&canon("self.drag.write(&self.value,")),
        "owner ruling #1: the thumb drag must still write the bound Signal via `self.drag.write(&self.value, ..)`."
    );
}

/// SPEC-RED (d): the `range_slider(...) -> RangeSlider` free-fn constructor exists.
#[test]
fn range_slider_free_fn_present() {
    let code = range_slider_canon();
    // The free-fn returns RangeSlider (NOT Self — it is a free function, so the
    // return-type token pins it distinctly from `new`).
    assert!(
        code.contains(&canon("pub fn range_slider(")) && code.contains(&canon("-> RangeSlider")),
        "phase6.3 p63-08 (range-slider-two-thumb): range_slider.rs must expose the free-fn \
         `pub fn range_slider(...) -> RangeSlider` (house convention, mirrors the slider \
         family). Absent today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );
}

/// SPEC-RED (e): the widgets-crate `lib.rs` re-exports the `RangeSlider` surface
/// (`pub use range_slider::{range_slider, RangeSlider};`) beside the existing
/// `Slider` re-export.
#[test]
fn widgets_lib_reexports_range_slider() {
    let code = widgets_lib_canon();
    assert!(
        code.contains(&canon("pub use range_slider::")) && code.contains("RangeSlider"),
        "phase6.3 p63-08 (range-slider-two-thumb): crates/openapp-widgets/src/lib.rs must re-export the RangeSlider \
         surface, e.g. `pub use range_slider::{{range_slider, RangeSlider}};` beside the existing \
         `Slider` re-export. Absent today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );
}

/// SPEC-RED (f): the umbrella crate `lib.rs` names `RangeSlider` in the TOP-LEVEL
/// `openapp_widgets` re-export — so `openapp::RangeSlider` resolves (mirroring the
/// dual-sited single-value `Slider`, top-level at lib.rs:711).
#[test]
fn umbrella_lib_top_level_reexports_range_slider() {
    let whole = umbrella_lib_canon();
    let prelude_body = umbrella_prelude_body_canon();

    // `RangeSlider` must appear in the umbrella file SOMEWHERE OUTSIDE the prelude
    // body — i.e. in the top-level `pub use openapp_widgets::{ … }` block (which
    // precedes the prelude). We assert top-level presence as: present in the whole
    // file AND present in the portion BEFORE the prelude block.
    let before_prelude = {
        let marker = canon("pub mod prelude {");
        match whole.find(&marker) {
            Some(idx) => whole[..idx].to_string(),
            None => whole.clone(),
        }
    };

    assert!(
        whole.contains("RangeSlider"),
        "phase6.3 p63-08 (range-slider-two-thumb): crates/openapp/src/lib.rs must name `RangeSlider` (the umbrella \
         re-export). Absent entirely today (checked comment-stripped). Land card p63-08 (range-slider-two-thumb)."
    );
    assert!(
        before_prelude.contains("RangeSlider"),
        "phase6.3 p63-08 (range-slider-two-thumb): crates/openapp/src/lib.rs must add `RangeSlider` to the TOP-LEVEL \
         `pub use openapp_widgets::{{ … }};` block (the one carrying `Slider`, lib.rs:701) so \
         `openapp::RangeSlider` resolves. Not found in the file region BEFORE \
         `pub mod prelude {{` today (checked comment-stripped; prelude-body matches do NOT count \
         here). Land card p63-08 (range-slider-two-thumb)."
    );

    // Sanity: the prelude-body assertion is a DISTINCT site — proven by the
    // separate test below. (Referenced here only to document intent.)
    let _ = prelude_body;
}

/// SPEC-RED (g): the umbrella crate `lib.rs` names `RangeSlider` INSIDE the
/// `pub mod prelude { … }` block body — so `use openapp::prelude::*;` reaches it
/// (mirroring the dual-sited single-value `Slider`, prelude at lib.rs:1422).
///
/// This is the FALSE-GREEN guard: the prelude body is extracted as a slice from
/// the `pub mod prelude {` marker onward (the prelude is the final top-level item
/// in the file). A top-level-only `RangeSlider` add — which lives in the
/// `pub use openapp_widgets::{ … }` block BEFORE the prelude — does NOT appear in
/// this slice, so this assertion stays RED until the symbol is ALSO added inside
/// the prelude block.
#[test]
fn umbrella_prelude_body_reexports_range_slider() {
    let prelude_body = umbrella_prelude_body_canon();
    assert!(
        prelude_body.contains("RangeSlider"),
        "phase6.3 p63-08 (range-slider-two-thumb): crates/openapp/src/lib.rs must add `RangeSlider` INSIDE the \
         `pub mod prelude {{ … }}` block body (the one carrying `Slider`, lib.rs:1422) so \
         `use openapp::prelude::*;` reaches it. Not found within the prelude-body slice (extracted \
         from the `pub mod prelude {{` marker onward) today (checked comment-stripped). A \
         top-level-only add does NOT satisfy this — it must appear in the prelude block too. \
         Land card p63-08 (range-slider-two-thumb)."
    );
}
