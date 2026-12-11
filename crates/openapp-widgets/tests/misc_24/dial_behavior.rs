//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3 Pickers &
//! Visual Controls, entry **dial** (a self-managing rotary value control = a
//! `Slider` in polar coordinates: a knob whose indicator angle is a pure
//! function of a caller-owned `Signal<f32>` mapped over a documented arc
//! sweep, with an angular drag that writes the bound signal proportionally and
//! an `AxRole::Slider` a11y publish carrying the numeric value/min/max/step).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-12 (dial-rotary-control) lands the
//! rotary control in `crates/openapp-widgets/src/dial.rs` (the `pub struct
//! Dial` over a `Signal<f32>` + the `range`/`step`/`on_change` builders + the
//! `pub fn dial(...) -> Dial` free fn + the `Renderable::paint` /
//! `Widget::handle` / `Widget::accessibility` impls) PLUS the dual
//! re-export: `crates/openapp-widgets/src/lib.rs` `pub use dial::{dial, Dial};`
//! AND `crates/openapp/src/lib.rs` carrying `Dial` + `dial` BOTH in the
//! top-level `openapp_widgets` re-export AND inside the `pub mod prelude { … }`
//! block body.**
//!
//! # Two distinct `#[test]` fns, ONE file (witness-fan-out-clobber rule)
//!
//! Per the planning doctrine, multiple witness targets for the SAME file are
//! authored in a single pass (grouped by file) so two agents cannot clobber
//! each other into a half-file. This file therefore carries BOTH dial witness
//! targets as distinct `#[test]` fns:
//!   - `dial_accessibility_publishes_slider_role_value_and_numeric` — the
//!     **a11y publish** observable (this entry's primary deliverable);
//!   - `dial_angular_drag_writes_value_signal_and_paints_at_angle` — the
//!     companion **angular-drag + paint-at-angle** observable.
//! Both are SOURCE-PRESENCE guards (see "Why this is RED" below) because the
//! `Dial` symbol does not exist yet — naming `<Dial as Widget>::accessibility`
//! in test code would be a COMPILE error (E0433 unresolved import), NOT a
//! right-reason runtime RED. The EXECUTION maker, once the symbol exists,
//! upgrades these to live runtime/MockPainter/a11y-node assertions in the same
//! atomic commit as the widget (the slider_behavior.rs idiom). The
//! source-presence form pins the band-aid-immune MECHANISM TOKENS — the exact
//! `AxRole::Slider` + `AxNumeric { value, min, max, step }` population and the
//! `self.value.set_if_changed(` write — so the surface cannot land in a shape that would
//! fail the behavioral half.
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a rotary `Dial` beside the existing linear `Slider`. Today
//! there is no such surface:
//!   - there is NO `crates/openapp-widgets/src/dial.rs` module
//!     (`ls crates/openapp-widgets/src/dial.rs` → absent on this tree);
//!   - NO `pub struct Dial` / `pub fn dial` anywhere under
//!     `crates/openapp-widgets/src/` (verified: `grep -rn '\bDial\b'
//!     crates/openapp-widgets/src/` is empty — the only value-selection
//!     control present is the linear `Slider`,
//!     `crates/openapp-widgets/src/slider.rs`);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `dial` module nor any
//!     `dial` / `Dial` re-export (it declares `mod slider;` at lib.rs:161 and
//!     `pub use slider::Slider;` at lib.rs:428 — the dual-module/re-export
//!     precedent this control mirrors);
//!   - `crates/openapp/src/lib.rs` names `Dial` NOWHERE — neither in the
//!     top-level `pub use openapp_widgets::{ … Slider … };` block (lib.rs:711)
//!     NOR inside the `pub mod prelude { … }` block (opens at lib.rs:1390,
//!     prelude `Slider` at lib.rs:1422). The sibling single-value `Slider`
//!     re-export is the established dual-site precedent this control mirrors.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence of any
//! of these tokens must NOT false-green a source-presence guard).
//!
//! NO new `AxRole` variant and NO `openapp-a11y` edit: the Dial publishes the
//! EXISTING `openapp_a11y::AxRole::Slider` (`openapp-a11y/src/lib.rs:106`,
//! maps to `accesskit::Role::Slider`) carrying the navigable numeric range via
//! the EXISTING `AxNumeric` carrier on `AxState.numeric`
//! (`openapp-a11y/src/lib.rs:187`). Direct precedent: `Slider::accessibility`
//! at `crates/openapp-widgets/src/slider.rs:969-1013`.
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface
//! with no symbol to link against yet. Direct precedent in THIS crate:
//! `tests/spec_red_p63_range_slider_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs` (all read a not-yet-existing
//! module as `""` so each assert fails at its genuine source-presence claim).
//! This file references no crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and FAILS today. A
//! referenced `Dial::new()` / `<Dial as Widget>::accessibility(...)` in test
//! code would instead be a COMPILE error (E0433 unresolved import) — NOT a
//! right-reason runtime RED — which is exactly why the ABSENT-API idiom reads
//! source as TEXT. Every absent target file reads as `""` via
//! `unwrap_or_default` (NEVER `.expect()`/`panic!`), so each presence
//! `assert!` fires at its OWN genuine source-presence claim with a clear,
//! gap-naming message — never a generic file-read panic.
//!
//! This pins the SHAPE + the mechanism tokens so the control's public surface
//! and a11y publish cannot drift; it is NOT a behavior proxy. The fully-live
//! BEHAVIORAL form (drive `MouseDown`/`MouseMove` through
//! `Runtime::dispatch_event` and assert the bound `Signal<f32>` moved
//! proportionally to the pointer angle + the `on_change` spy + the
//! `MockPainter` `fill_rrect` indicator geometry differing between two values +
//! a Skia pixel sample at the indicator position; and read
//! `<Dial as Widget>::accessibility()` to assert `role == AxRole::Slider`,
//! `value` reflects `value.get()`, and `state.numeric == Some(AxNumeric { value:
//! Some(v), min, max, step })`, re-reading after `value.set(new)` to confirm it
//! tracks the bound signal) is authored by the EXECUTION maker once the symbol
//! exists — see card p63-12 (dial-rotary-control). The control is SELF-MANAGING (reads its
//! `Signal<f32>` in its own `paint`, maps the pointer angle in its own
//! `handle`, and writes `self.value.set_if_changed(...)`; `insert_dyn` / `set_root` /
//! `layout` / `paint` prod-mount leaf — NO arena child registration, NO
//! `dynamic()`/`show` reactive node, because the reactive subtree-swap
//! mechanism is DEAD on the prod mount path per react-gap P0), modeled on the
//! linear `Slider` (`crates/openapp-widgets/src/slider.rs`) in polar coords +
//! the `ProgressSpinner` blade-ring compose-from-primitives idiom
//! (`crates/openapp-widgets/src/progress.rs:138-172`, NO new paint primitive).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **dial** card greens these by landing
//! `crates/openapp-widgets/src/dial.rs` with:
//!   - `pub struct Dial` — the self-managing rotary leaf holding a caller-owned
//!     `Signal<f32>` source of truth (Slider's exact field shape minus
//!     orientation/ticks/show_value);
//!   - `pub fn new(...)` over that `Signal<f32>`;
//!   - `pub fn range(...)` / `pub fn step(...)` / `pub fn on_change(...)`
//!     builders (the f32 domain, the quantization step, the change callback);
//!   - `pub fn dial(...) -> Dial` — the free-fn constructor (house convention);
//!   - the `Widget::accessibility` impl publishing `AxRole::Slider` + a value
//!     string reflecting `value.get()` + `AxState.numeric = Some(AxNumeric {
//!     value: Some(v), min: Some(min), max: Some(max), step })` — mirroring
//!     `Slider::accessibility` (slider.rs:987-1012); and
//!   - the `Renderable::paint` (read `self.value.get()` → angle → `fill_rrect`
//!     indicator at the angular position) + `Widget::handle` (pointer →
//!     `atan2` angle → fraction → clamp+quantize → `self.value.set` +
//!     `on_change`) impls;
//! PLUS the DUAL re-export:
//!   - `crates/openapp-widgets/src/lib.rs` — `pub use dial::{dial, Dial};`
//!     beside the existing `Slider` re-export (lib.rs:428);
//!   - `crates/openapp/src/lib.rs` — `Dial` (+ `dial`) added to BOTH the
//!     top-level `pub use openapp_widgets::{ … };` block (so `openapp::Dial`
//!     resolves) AND the `pub mod prelude { … }` block body (so
//!     `use openapp::prelude::*;` reaches it), exactly as `Slider` is
//!     dual-sited.
//!
//! Reverting the `AxNumeric { value, min, max, step }` population (or the
//! `AxRole::Slider` line) in `Dial::accessibility` re-REDs the a11y assertion;
//! reverting `self.value.set_if_changed(` in `Dial`'s drag arm re-REDs the drag
//! assertion; dropping the module or EITHER re-export site re-REDs the
//! public-surface assertions. In particular, dropping `Dial` from the
//! prelude body while leaving the top-level add re-REDs the prelude-body slice
//! assertion ALONE (the slice is extracted from `pub mod prelude {` onward, so
//! a top-level-only add — which lives BEFORE the prelude block — cannot
//! false-green it).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN
//! ONLY when card p63-12 (dial-rotary-control) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry dial). Sibling shape: `tests/spec_red_p63_range_slider_surface.rs`
//! (dual-crate re-export pin + dual-half source-presence), `Slider`
//! accessibility precedent `crates/openapp-widgets/src/slider.rs:969-1013`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/dial.rs` — the NEW file the
/// card p63-12 (dial-rotary-control) creates. Absent at base ref.
fn dial_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("dial.rs")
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

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so
/// that rustdoc/comment MENTIONS of `Dial` / `AxNumeric` / `value.set` etc.
/// cannot false-green a presence assertion. Deliberately simple — sufficient
/// for token presence (the spec'd signatures/expressions carry no comment
/// tokens). Mirrors the stripper in `spec_red_p63_range_slider_surface.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for token matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND to rustfmt's multiline trailing commas. Applied to BOTH
/// the source haystack and every needle. rustfmt emits NO space around
/// `(`/`<`/`:`/`{`, so hand-spaced needles never match a correctly-built file —
/// hence whitespace-free matching. Mirrors `spec_red_p63_range_slider_surface.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// `true` iff `needle` occurs in `haystack` as a WHOLE identifier — i.e. the
/// character immediately before and after the match (if any) is NOT a Rust
/// identifier-continuation char (`[A-Za-z0-9_]`). Both args must already be
/// `canon`-ized (whitespace-free).
///
/// This is the FALSE-GREEN fix the `Dial` symbol requires: a bare
/// `haystack.contains("Dial")` matches `Dialog` / `FileDialog` / `ModalDialog` /
/// `DialogTheme` (all live in the umbrella `lib.rs`), so a plain substring
/// search would pass TODAY — before any `Dial` re-export lands — a textbook
/// false-green. Word-boundary matching requires the actual `Dial` identifier
/// (e.g. `,Dial,` / `,Dial}` / `{Dial,` / `dial::` in a canonicalized
/// re-export list), which `Dialog` & friends never satisfy.
fn contains_ident(haystack: &str, needle: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let nbytes = needle.len();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(needle) {
        let start = from + rel;
        let end = start + nbytes;
        let before_ok = start == 0 || !haystack[..start].chars().next_back().is_some_and(is_ident);
        let after_ok =
            end == haystack.len() || !haystack[end..].chars().next().is_some_and(is_ident);
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// Read `dial.rs` as comment-stripped, fully-canonicalized text. Reads
/// DEFENSIVELY: an absent file (the greenfield case at base ref — the module
/// does not exist yet) reads as `""` (NOT `.expect()`/`panic!`-ed), so each
/// individual presence `assert!` below lands at its OWN genuine source-presence
/// claim with a clear, gap-naming message — not a generic file-read panic.
fn dial_canon() -> String {
    let raw = std::fs::read_to_string(dial_src_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the widgets-crate `lib.rs` as comment-stripped, fully-canonicalized
/// text (defensive: an absent file reads as `""`, though `lib.rs` exists today).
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
/// `Dial` add (in the `pub use openapp_widgets::{ … }` block at lib.rs:711,
/// which precedes the prelude) does NOT appear in this slice, so the
/// prelude-body assertion stays RED until the symbol is ALSO added inside the
/// `pub mod prelude` block.
///
/// `pub mod prelude {` opens at lib.rs:1390 and its `}` is the last line of the
/// file, so the slice = everything from the `pubmodprelude{` marker to
/// end-of-source. Returns `""` if the marker is absent so the assertion fails
/// at its genuine presence claim, never a slice/panic.
fn umbrella_prelude_body_canon() -> String {
    let whole = umbrella_lib_canon();
    let marker = canon("pub mod prelude {");
    match whole.find(&marker) {
        Some(idx) => whole[idx + marker.len()..].to_string(),
        None => String::new(),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// PRIMARY (this entry) — A11y publish: `<Dial as Widget>::accessibility()`
//   publishes the EXISTING `AxRole::Slider` + a value string reflecting the
//   bound signal + `AxState.numeric = Some(AxNumeric { value, min, max, step })`
//   (tracks the bound signal). Source-presence form: pins the exact mechanism
//   TOKENS in `dial.rs` (the `accessibility` impl, `AxRole::Slider`, the
//   `AxNumeric` field population) so a landing that omits the numeric publish —
//   the band-aid the behavioral half forbids — cannot false-green this.
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED (a11y, source-presence): `dial.rs` carries a `Widget::accessibility`
/// impl that publishes `AxRole::Slider` with a value string and the navigable
/// `AxNumeric { value, min, max, step }` numeric carrier, mirroring
/// `Slider::accessibility` (slider.rs:969-1013). NO new `AxRole` variant.
#[test]
fn dial_accessibility_publishes_slider_role_value_and_numeric() {
    let code = dial_canon();

    // The accessibility hook must be implemented (the `fn accessibility(` token
    // — the Widget-trait method that returns the AccessibilityNode the AT layer
    // reads).
    assert!(
        code.contains(&canon("fn accessibility(")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): dial.rs must implement `fn accessibility(&self) -> \
         Option<AccessibilityNode>` (the Widget-trait a11y hook). No `fn accessibility(` \
         token found today (checked comment-stripped). Land card p63-12 (dial-rotary-control) — \
         mirror Slider::accessibility (slider.rs:969)."
    );

    // The published role is the EXISTING AxRole::Slider (NO new variant, NO
    // openapp-a11y edit). The fully-qualified token pins the variant.
    assert!(
        code.contains(&canon("AxRole::Slider"))
            || code.contains(&canon("openapp_a11y::AxRole::Slider")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): Dial::accessibility must publish the EXISTING \
         `AxRole::Slider` (openapp-a11y/src/lib.rs:106 → accesskit::Role::Slider) — NO new \
         AxRole variant, NO openapp-a11y edit (Slider precedent slider.rs:1008). No \
         `AxRole::Slider` token found today (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );

    // Card `w7-05`: the AxNumeric literal lives in the ONE helper the numeric
    // controls share (`numeric_domain::numeric_ax`); dial.rs must call it, and
    // the carrier's tokens below are read from the helper.
    let calls_helper = code.contains(&canon("numeric_domain::numeric_ax("));
    assert!(
        calls_helper,
        "w7-05: Dial::accessibility must build its AxNumeric through numeric_domain::numeric_ax (the one helper)"
    );
    let numeric_canon = {
        let p = dial_src_path().with_file_name("numeric_domain.rs");
        canon(&strip_comments(
            &std::fs::read_to_string(p).unwrap_or_default(),
        ))
    };
    // The navigable numeric range is published via the AxNumeric carrier — the
    // band-aid-immune token. A publish that sets only the `value` string but
    // omits AxNumeric (so VoiceOver announces opaque text, not a navigable
    // slider) is exactly the band-aid the behavioral half forbids; this token
    // forbids it at the source.
    assert!(
        numeric_canon.contains(&canon("AxNumeric")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): Dial::accessibility must populate the `AxNumeric` carrier on \
         `AxState.numeric` (openapp-a11y/src/lib.rs:187) so the AT layer gets the navigable \
         value/min/max/step triple — NOT just an opaque `value` string. No `AxNumeric` token \
         found today (checked comment-stripped). Land card p63-12 (dial-rotary-control) — mirror \
         Slider::accessibility (slider.rs:987-998)."
    );

    // The AxNumeric must carry the actual numeric `value` (the bound signal's
    // reading, as f64) — `value: Some(` inside the numeric construction. This
    // is what makes the node "reflect value.get()" / "track the bound signal".
    // The `min:`/`max:`/`step:` field names pin the full quad so a partial
    // publish (e.g. value-only, no bounds) cannot false-green.
    assert!(
        numeric_canon.contains(&canon(".with_value(Some(")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): the published `AxNumeric` must set `value: Some(...)` from the \
         bound signal's reading (so the node reflects value.get() and a re-read after \
         value.set(new) reflects the new value). No `value: Some(` token found today \
         (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
    assert!(
        numeric_canon.contains(&canon(".with_min(")) && numeric_canon.contains(&canon(".with_max(")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): the published `AxNumeric` must carry `min:`/`max:` bounds (so \
         the AT layer announces the slider's range, not just the bare value). One or both \
         field names absent today (checked comment-stripped). Land card p63-12 (dial-rotary-control) — mirror \
         Slider::accessibility (slider.rs:989-990)."
    );
    assert!(
        numeric_canon.contains(&canon(".with_step(")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): the published `AxNumeric` must carry the `step:` quantization \
         field (the navigable increment; `None` for a continuous dial, per the Slider \
         sentinel at slider.rs:991-995). No `step:` token found today (checked \
         comment-stripped). Land card p63-12 (dial-rotary-control)."
    );

    // The value string must reflect the bound signal's value (the human-readable
    // readout) — Dial reads `self.value` (peek/get) when building the node, so
    // the AccessibilityNode `value: Some(...)` string tracks value.get(). Pin
    // the read of the value signal inside the impl.
    assert!(
        code.contains(&canon("self.value.peek()")) || code.contains(&canon("self.value.get()")),
        "phase6.3 p63-12 (dial-rotary-control) (a11y): Dial::accessibility must READ the bound `self.value` signal \
         (peek/get) so the published value string + AxNumeric.value reflect value.get() and a \
         re-read after value.set(new) tracks the new value. No `self.value.peek()`/`.get()` \
         read found in dial.rs today (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// COMPANION (grouped per file, witness-fan-out-clobber rule) — Angular drag +
//   paint-at-angle: the rotary control struct + builders + free fn exist, the
//   self-managing drag writes the bound `Signal<f32>` (`self.value.set_if_changed(`), and
//   the indicator paints via `fill_rrect` so MockPainter records its moving
//   geometry (NO `fill_circle`-only indicator, NO new paint primitive).
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED (drag/paint, source-presence): the `Dial` control struct +
/// `new`/`range`/`step`/`on_change` builders + the `dial(...) -> Dial` free fn
/// exist; the drag arm writes `self.value.set_if_changed(`; the indicator paints via
/// `fill_rrect` (the moving-geometry primitive MockPainter records).
#[test]
fn dial_angular_drag_writes_value_signal_and_paints_at_angle() {
    let code = dial_canon();

    // Struct + constructor over the caller-owned Signal<f32> source of truth.
    assert!(
        code.contains(&canon("pub struct Dial")),
        "phase6.3 p63-12 (dial-rotary-control): dial.rs must declare `pub struct Dial` — the self-managing rotary \
         control (gap = no `pub struct Dial` anywhere under crates/openapp-widgets/src at \
         base ref b6253acc; checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
    assert!(
        code.contains(&canon("pub fn new(")) && code.contains(&canon("SignalBinding<f32>")),
        "phase6.3 p63-12 (dial-rotary-control): Dial must expose `pub fn new(...)` over a caller-owned `Signal<f32>` \
         source of truth (ARCH §3.2 — state lives in the signal, not a widget field). The \
         `Signal<f32>` token is load-bearing. Absent today (checked comment-stripped). \
         Land card p63-12 (dial-rotary-control)."
    );

    // The f32-domain / quantization / change-callback builders.
    assert!(
        code.contains(&canon("pub fn range(")),
        "phase6.3 p63-12 (dial-rotary-control): Dial must expose `pub fn range(...)` — the f32 value-domain \
         (min..=max) builder. Absent today (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
    assert!(
        code.contains(&canon("pub fn step(")),
        "phase6.3 p63-12 (dial-rotary-control): Dial must expose `pub fn step(...)` — the quantization-step builder \
         (reused from Slider's clamp_quantize geometry). Absent today (checked \
         comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
    // Owner ruling #1 (audit 2026-09, A6-15): NO `on_change(...)` callback
    // builder — the angular drag writes the post-clamp, post-quantize value to
    // the bound Signal, which IS the change channel.
    assert!(
        !code.contains(&canon("pub fn on_change(")),
        "owner ruling #1: Dial must NOT expose a `pub fn on_change(...)` callback builder — \
         observe the bound `Signal<f32>` with an `effect`. A resurrected builder re-REDs this."
    );

    // The free-fn constructor (house convention; returns Dial, not Self).
    assert!(
        code.contains(&canon("pub fn dial(")) && code.contains(&canon("-> Dial")),
        "phase6.3 p63-12 (dial-rotary-control): dial.rs must expose the free-fn `pub fn dial(...) -> Dial` (house \
         convention, mirrors the slider family `pub fn slider`). Absent today (checked \
         comment-stripped). Land card p63-12 (dial-rotary-control)."
    );

    // The self-managing drag writes the bound signal — the band-aid-immune
    // mechanism token. Reverting this `self.drag.write(&self.value, ..)` write re-REDs the live
    // behavioral form (the bound signal stays at its seed).
    assert!(
        code.contains(&canon("self.drag.write(&self.value,")),
        "phase6.3 p63-12 (dial-rotary-control): the angular-drag arm in Dial's `Widget::handle` must write the \
         bound signal via `self.drag.write(&self.value, ..)` (pointer angle → fraction → clamp+quantize → \
         set; the Slider write_value idiom in polar coords). No `self.drag.write(&self.value,` write found \
         today (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );

    // The indicator paints via `fill_rrect` so MockPainter records its MOVING
    // geometry between two values — NOT a `fill_circle`-only indicator (whose
    // center the MockPainter would record but whose rotation would be invisible
    // to the geometry-diff assertion). progress.rs:172 establishes this rationale.
    assert!(
        code.contains(&canon("fill_rrect")),
        "phase6.3 p63-12 (dial-rotary-control): the indicator must be drawn with `fill_rrect` (a rounded-rect at the \
         angular position) so MockPainter records its moving geometry between two values — \
         compose from existing primitives, NO new paint primitive (ProgressSpinner \
         blade-ring idiom, progress.rs:172). No `fill_rrect` token found today (checked \
         comment-stripped). Land card p63-12 (dial-rotary-control)."
    );

    // The paint reads the bound signal (subscribing) so the indicator angle is
    // a pure function of value.get() — reverting this read re-REDs the
    // paint-at-angle behavioral form.
    assert!(
        code.contains(&canon("self.value.get()")),
        "phase6.3 p63-12 (dial-rotary-control): `Renderable::paint` must READ `self.value.get()` (subscribing) so the \
         indicator angle is a pure function of the bound value (and the paint subscribes for \
         repaint on write). No `self.value.get()` read found in dial.rs today (checked \
         comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// PUBLIC-SURFACE — dual-site re-export pin (both crates). A new-widget
//   public-surface witness MUST pin BOTH the top-level openapp_widgets
//   re-export AND the `pub mod prelude` block body (extract the prelude body so
//   a top-level-only add can't false-green).
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED (re-export e): the widgets-crate `lib.rs` declares `mod dial;` and
/// re-exports the `Dial` surface (`pub use dial::{dial, Dial};`) beside the
/// existing `Slider` re-export.
#[test]
fn widgets_lib_reexports_dial() {
    let code = widgets_lib_canon();
    assert!(
        code.contains(&canon("mod dial;")),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/lib.rs must declare `mod dial;` (beside \
         `mod slider;` at lib.rs:161). Absent today (checked comment-stripped). Land \
         card p63-12 (dial-rotary-control)."
    );
    assert!(
        code.contains(&canon("pub use dial::")) && contains_ident(&code, "Dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/lib.rs must re-export the Dial surface, \
         e.g. `pub use dial::{{dial, Dial}};` beside the existing `Slider` re-export \
         (lib.rs:428). Absent today (checked comment-stripped; `Dial` matched as a whole \
         identifier so `Dialog`/`FileDialog` can't false-green). Land card p63-12 (dial-rotary-control)."
    );
}

/// SPEC-RED (re-export f): the umbrella crate `lib.rs` names `Dial` in the
/// TOP-LEVEL `openapp_widgets` re-export — so `openapp::Dial` resolves
/// (mirroring the dual-sited single-value `Slider`, top-level at lib.rs:711).
#[test]
fn umbrella_lib_top_level_reexports_dial() {
    let whole = umbrella_lib_canon();

    // `Dial` must appear in the umbrella file SOMEWHERE OUTSIDE the prelude body
    // — i.e. in the top-level `pub use openapp_widgets::{ … }` block (which
    // precedes the prelude). Assert: present in the whole file AND present in the
    // portion BEFORE the prelude block.
    let before_prelude = {
        let marker = canon("pub mod prelude {");
        match whole.find(&marker) {
            Some(idx) => whole[..idx].to_string(),
            None => whole.clone(),
        }
    };

    assert!(
        contains_ident(&whole, "Dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp/src/lib.rs must name `Dial` (the umbrella re-export) as \
         a WHOLE identifier — `Dialog`/`FileDialog`/`ModalDialog`/`DialogTheme` already live \
         here and contain the `Dial` substring, so this is a word-boundary match. Absent as a \
         whole identifier today (checked comment-stripped). Land card p63-12 (dial-rotary-control)."
    );
    assert!(
        contains_ident(&before_prelude, "Dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp/src/lib.rs must add `Dial` (whole identifier) to the \
         TOP-LEVEL `pub use openapp_widgets::{{ … }};` block (the one carrying `Slider`, \
         lib.rs:711) so `openapp::Dial` resolves. Not found as a whole identifier in the file \
         region BEFORE `pub mod prelude {{` today (checked comment-stripped; `Dialog` & \
         friends do NOT match; prelude-body matches do NOT count here). Land card p63-12 (dial-rotary-control)."
    );
}

/// SPEC-RED (re-export g): the umbrella crate `lib.rs` names `Dial` INSIDE the
/// `pub mod prelude { … }` block body — so `use openapp::prelude::*;` reaches it
/// (mirroring the dual-sited single-value `Slider`, prelude at lib.rs:1422).
///
/// This is the FALSE-GREEN guard: the prelude body is extracted as a slice from
/// the `pub mod prelude {` marker onward (the prelude is the final top-level
/// item in the file). A top-level-only `Dial` add — which lives in the
/// `pub use openapp_widgets::{ … }` block BEFORE the prelude — does NOT appear
/// in this slice, so this assertion stays RED until the symbol is ALSO added
/// inside the prelude block.
#[test]
fn umbrella_prelude_body_reexports_dial() {
    let prelude_body = umbrella_prelude_body_canon();
    assert!(
        contains_ident(&prelude_body, "Dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp/src/lib.rs must add `Dial` (whole identifier) INSIDE \
         the `pub mod prelude {{ … }}` block body (the one carrying `Slider`, lib.rs:1422) so \
         `use openapp::prelude::*;` reaches it. Not found as a whole identifier within the \
         prelude-body slice (extracted from the `pub mod prelude {{` marker onward) today \
         (checked comment-stripped; `Dialog`/`ModalDialog` in the prelude do NOT match). A \
         top-level-only add does NOT satisfy this — it must appear in the prelude block too. \
         Land card p63-12 (dial-rotary-control)."
    );
}
