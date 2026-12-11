//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3
//! Pickers & Visual Controls, entry **color-picker** (the self-managing
//! `ColorPicker` widget over a caller-owned `Signal<Color>` source of truth,
//! whose SV-field drag maps cursor → HSV → `Color` and writes it back).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-07 (color-picker-widget)
//! lands (1) `crates/openapp-paint/src/color_convert.rs` (the pure HSV↔RGB
//! conversion: `pub const fn Color::from_hsv(h, s, v, a) -> Color` + the
//! `hue()` / `saturation()` / `value()` decomposition accessors, re-exported
//! from `openapp-paint/src/lib.rs`) and (2)
//! `crates/openapp-widgets/src/color_picker.rs` (the `pub struct ColorPicker`
//! over `color: Signal<Color>` whose `handle()` SV-drag arm maps the cursor
//! → HSV → recomposed `Color`, writes `self.color.set(..)`, and fires
//! `on_change`), plus the crate re-exports + the `openapp` umbrella top-level
//! pub-use AND the `pub mod prelude` block + the `AxRole::ColorWell` a11y
//! variant.**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a color picker. Today neither the conversion math nor the
//! widget exist:
//!   - **HSV↔RGB conversion is ABSENT.** `crates/openapp-paint/src/color.rs`
//!     (the packed-sRGB `Color` newtype, color.rs:9) carries ONLY
//!     `rgb`/`rgba`/`from_rgba_u32`/`with_alpha` constructors and `r/g/b/a`
//!     accessors (color.rs:13-53). There is NO `from_hsv` constructor and NO
//!     `hue`/`saturation`/`value` decomposition anywhere in `openapp-paint`
//!     (`grep -rn "from_hsv\|fn hue\|fn saturation" crates/openapp-paint/src`
//!     → empty), and NO `crates/openapp-paint/src/color_convert.rs` module
//!     (absent). Without it the SV→color recomposition cannot be expressed.
//!   - **The `ColorPicker` widget is ABSENT.** There is NO
//!     `crates/openapp-widgets/src/color_picker.rs` module (absent), and
//!     `crates/openapp-widgets/src/lib.rs` declares no `color_picker` module
//!     nor any `color_picker` / `ColorPicker` re-export. The closest sibling
//!     is the signal-backed drag control `Slider`
//!     (`crates/openapp-widgets/src/slider.rs`) — same caller-owned-`Signal`
//!     SSOT, same `cached_bounds: Cell<Rect>` + `drag_to` hit-mapping, same
//!     `write_value` → `self.value.set(..)` + `on_change` seam (slider.rs:432
//!     `write_value`, slider.rs:473 `drag_to`) — which `ColorPicker`'s
//!     SV/hue/alpha drag arms are modeled on (per-channel instead of 1-D).
//!   - **`AxRole::ColorWell` is ABSENT.** `crates/openapp-a11y/src/lib.rs`'s
//!     `AxRole` enum (lib.rs:92) has no `ColorWell` variant and
//!     `ax_role_to_accesskit` (lib.rs:302) has no
//!     `AxRole::ColorWell => accesskit::Role::ColorWell` arm.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must
//! NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error) — and the
//!   band-aid-immune observable it pins
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface
//! with no symbol to link against yet (the widget type `ColorPicker` and the
//! `Color::from_hsv` math cannot be NAMED on this tree, so a behavioral test
//! that constructs a `ColorPicker` and drives a drag would fail to *compile*
//! — a setup error, not a genuine downstream assertion). Direct precedent in
//! THIS crate: `tests/spec_red_p63_datetime_picker_surface.rs` and
//! `tests/spec_red_p61_icon_widget_surface.rs` (read a not-yet-existing
//! `src/*.rs` as `""` so each assert fails at its genuine source-presence
//! claim). It uses only `std::fs`, so it compiles today with no new API named.
//!
//! Crucially, this guard is **band-aid-immune**: it does NOT merely assert
//! that *a* `ColorPicker` type exists. It pins, in comment-stripped source,
//! the exact **band-aid-immune behavioral mechanism** the execution maker's
//! behavioral witness will assert at runtime — that the SV drag writes the
//! REAL bound signal + fires the handler, recomposed through real HSV math:
//!   - `Color::from_hsv(` — the SV→color recomposition exists (a stub that
//!     returns the seed color, or that hardcodes RGB ignoring HSV, can not
//!     satisfy a `from_hsv` constructor that the widget routes the dragged
//!     saturation/value through);
//!   - `ColorPicker::handle` writes `self.color.set(` — the genuine
//!     `Signal<Color>` write (NOT a return value, NOT a `Cell` cached locally),
//!     the SAME `Signal::set` seam Slider's `write_value` rides
//!     (slider.rs:440). A widget that mapped the drag but never wrote the
//!     bound signal would leave `color.peek()` frozen at its seed — exactly
//!     the AP#18 revert state below.
//!   - `(self.on_change)(` is invoked — the handler spy the behavioral
//!     witness reads observes the SAME final color (Slider precedent
//!     slider.rs:441).
//! Pinning these three IN SOURCE means a non-functional stub (a `ColorPicker`
//! that paints but whose `handle` ignores the SV field, or that omits the
//! `from_hsv` recomposition) does NOT green this file — the SHAPE of the real
//! write path is pinned, not just symbol presence.
//!
//! The widget is SELF-MANAGING (reads `color.get()` in its own paint, caches
//! `sv_rect`/`hue_rect`/`alpha_rect: Cell<Rect>` + `active_drag`, forwards
//! events directly; NO arena child registration, NO `dynamic()`/`show`
//! reactive node — the reactive subtree-swap mechanism is DEAD on the prod
//! mount path per the react-gap P0), modeled on `Slider`
//! (`crates/openapp-widgets/src/slider.rs`).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **color-picker** card greens this by landing:
//!   1. `crates/openapp-paint/src/color_convert.rs` (or extending `color.rs`):
//!      `Color::from_hsv(h, s, v, a) -> Color` + `hue()`/`saturation()`/
//!      `value()` accessors, re-exported from `openapp-paint/src/lib.rs`.
//!   2. `crates/openapp-widgets/src/color_picker.rs`: `pub struct ColorPicker`
//!      over `color: Signal<Color>`, `alpha: bool`, `on_change: Box<dyn
//!      Fn(Color)>`, drag state (`sv_rect`/`hue_rect`/`alpha_rect:
//!      Cell<Rect>`, `active_drag: Cell<Option<..>>`); a `pub fn color_picker(
//!      color: Signal<Color>) -> ColorPicker` free-fn + `pub fn on_change(..)`
//!      builder; `handle()` maps the SV cursor → HSV → recomposed `Color`,
//!      writes `self.color.set(..)` + fires `(self.on_change)(..)`;
//!      `accessibility()` publishes `AxRole::ColorWell`.
//!   3. `crates/openapp-widgets/src/lib.rs`: `mod color_picker;` +
//!      `pub use color_picker::{color_picker, ColorPicker};`.
//!   4. `crates/openapp/src/lib.rs`: `ColorPicker` + `color_picker` in BOTH
//!      the top-level pub-use block (~:711) AND the `pub mod prelude` block
//!      (~:1409) — the dual-pin public-surface contract (a top-level-only add
//!      can not false-green: this file checks the prelude block body in
//!      ISOLATION, mirroring the new-widget public-surface idiom).
//!   5. `crates/openapp-a11y/src/lib.rs`: `AxRole::ColorWell` variant + the
//!      `AxRole::ColorWell => accesskit::Role::ColorWell` arm.
//! Reverting `ColorPicker::handle`'s `self.color.set(` write (the AP#18 arm —
//! the SAME class of revert that re-REDs Slider's `slider_behavior.rs` drag
//! witness when `write_value`'s `self.value.set(value)` is deleted) re-REDs
//! the `handle_sv_drag_writes_bound_color_signal_and_fires_on_change` guard
//! below; reverting `Color::from_hsv` re-REDs the conversion guard; reverting
//! either umbrella re-export re-REDs the corresponding dual-pin guard.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN
//! ONLY when card p63-07 (color-picker-widget) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry color-picker). Sibling shapes:
//! `tests/spec_red_p63_datetime_picker_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`; behavioral model:
//! `tests/slider_behavior.rs` (the runtime-drag → bound-signal-write +
//! on_change-spy witness the execution maker mirrors for the SV field).

#![forbid(unsafe_code)]

use std::fs;

/// Read a workspace-relative source file (relative to the workspace root,
/// derived from this crate's `CARGO_MANIFEST_DIR` =
/// `<root>/crates/openapp-widgets`), returning the empty string if it does
/// not exist yet (the greenfield case — a missing file IS the absence the
/// gap asserts; NOT `.expect()`-ed, so each failure lands at its genuine
/// source-presence claim, never a panic in setup).
fn read_workspace_src(rel_from_root: &str) -> String {
    // CARGO_MANIFEST_DIR = <workspace-root>/crates/openapp-widgets.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest
        .parent()
        .and_then(std::path::Path::parent)
        .expect("crate is under workspace/crates");
    fs::read_to_string(root.join(rel_from_root)).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence can not
/// false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt
/// wrapping — a re-wrapped multi-line signature still matches the needle).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + normalized `openapp-widgets/src/color_picker.rs`
/// (empty until it exists).
fn color_picker_src() -> String {
    normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp-widgets/src/color_picker.rs",
    )))
}

/// Comment-stripped + normalized `openapp-paint/src/*.rs` joined — the HSV
/// math may land in a NEW `color_convert.rs` OR be folded into the existing
/// `color.rs`; either home greens the conversion guard.
fn paint_color_src() -> String {
    let convert = read_workspace_src("crates/openapp-paint/src/color_convert.rs");
    let color = read_workspace_src("crates/openapp-paint/src/color.rs");
    let lib = read_workspace_src("crates/openapp-paint/src/lib.rs");
    normalize_ws(&strip_comments(&format!("{convert}\n{color}\n{lib}")))
}

/// Comment-stripped + normalized `openapp-widgets/src/lib.rs`.
fn widgets_lib_src() -> String {
    normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp-widgets/src/lib.rs",
    )))
}

/// Comment-stripped + normalized `openapp-a11y/src/lib.rs`.
fn a11y_lib_src() -> String {
    normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp-a11y/src/lib.rs",
    )))
}

/// Comment-stripped + normalized FULL `openapp/src/lib.rs`.
fn umbrella_lib_src() -> String {
    normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp/src/lib.rs",
    )))
}

/// Extract ONLY the body of the umbrella `pub mod prelude { .. }` block, so a
/// top-level pub-use add can not false-green the prelude dual-pin guard.
/// Balanced-brace scan from the first `pub mod prelude {`. Returns `""` if
/// the block is absent (RED). Mirrors the dual-pin public-surface idiom: the
/// prelude re-export lives in a DISTINCT block from the top-level pub-use, so
/// pinning the prelude body in isolation forces BOTH sites to be wired.
fn umbrella_prelude_block() -> String {
    let raw = strip_comments(&read_workspace_src("crates/openapp/src/lib.rs"));
    let Some(start) = raw.find("pub mod prelude") else {
        return String::new();
    };
    let after = &raw[start..];
    let Some(open_rel) = after.find('{') else {
        return String::new();
    };
    let body = &after[open_rel + 1..];
    let mut depth = 1i32;
    let mut end = 0usize;
    for (idx, ch) in body.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    normalize_ws(&body[..end])
}

// ─────────────────────────────────────────────────────────────────────────
// (1) HSV↔RGB conversion — `Color::from_hsv(..)` + decomposition accessors.
//     The SV→color recomposition the drag routes through. A widget can not
//     map a dragged saturation/value back to a `Color` without it.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Color::from_hsv recomposition constructor present in openapp-paint (the SV-drag → HSV → Color seam); source-presence pin of the band-aid-immune math
#[test]
fn color_from_hsv_conversion_constructor_is_declared_per_phase6_3() {
    let src = paint_color_src();
    assert!(
        src.contains("fn from_hsv("),
        "phase6.3 p63-07 (color-picker-widget) requires an HSV→RGB constructor `Color::from_hsv(h, s, v, a) \
         -> Color` in `openapp-paint` (a NEW `src/color_convert.rs` OR folded into the existing \
         `src/color.rs`, re-exported from `src/lib.rs`) — the SV-field drag maps the cursor → \
         (saturation, value) and recomposes the bound `Color` THROUGH this constructor (preserving \
         the current hue/alpha). Absent today: `Color` (color.rs:9) carries only \
         rgb/rgba/from_rgba_u32/with_alpha + r/g/b/a (checked comment-stripped across \
         color_convert.rs + color.rs + lib.rs). Land the p63-06 (color-hsv-conversion) wiring."
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Color HSV decomposition accessors (hue/saturation/value) present — the paint() side decomposes color.get() to seed the SV field + thumbs
#[test]
fn color_hsv_decomposition_accessors_are_declared_per_phase6_3() {
    let src = paint_color_src();
    let has_hue = src.contains("fn hue(");
    let has_sat = src.contains("fn saturation(");
    let has_val = src.contains("fn value(");
    assert!(
        has_hue && has_sat && has_val,
        "phase6.3 p63-07 (color-picker-widget) requires HSV decomposition accessors `hue()` / `saturation()` / \
         `value()` on `Color` in `openapp-paint` — `ColorPicker::paint` decomposes `color.get()` \
         to seed the SV-field gradient + place the SV/hue thumbs, and `handle` PRESERVES the \
         non-dragged channels when recomposing. Today: hue={has_hue}, saturation={has_sat}, \
         value={has_val} (checked comment-stripped). Land the conversion accessors."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (2) The `ColorPicker` widget surface — the self-managing struct + free-fn
//     + on_change builder.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ColorPicker self-managing widget struct over Signal<Color> present (the Slider SSOT precedent, per-channel)
#[test]
fn color_picker_struct_is_declared_per_phase6_3() {
    let src = color_picker_src();
    assert!(
        src.contains("pub struct ColorPicker"),
        "phase6.3 p63-07 (color-picker-widget) requires a `pub struct ColorPicker` self-managing widget in \
         `crates/openapp-widgets/src/color_picker.rs` over a caller-owned `color: Signal<Color>` \
         SSOT (the `Slider` precedent, slider.rs:137 — per-channel SV/hue/alpha instead of 1-D). \
         Absent today (checked comment-stripped). Land card p63-07 (color-picker-widget)."
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=color_picker(color: Signal<Color>) free-fn constructor present (the PUBLIC-WIDGET consuming->Self builder idiom); owner ruling #1: NO on_change callback builder
#[test]
fn color_picker_free_fn_declared_and_no_on_change_builder_per_owner_ruling_1() {
    let src = color_picker_src();
    let has_free_fn = src.contains("pub fn color_picker(");
    let has_on_change = src.contains("pub fn on_change(");
    assert!(
        has_free_fn && !has_on_change,
        "phase6.3 p63-07 (color-picker-widget) requires a `color_picker(color: Signal<Color>) -> ColorPicker` \
         free-fn constructor, and owner ruling #1 (audit 2026-09, A6-15) forbids a \
         `ColorPicker::on_change(..)` callback builder (the bound `Signal<Color>` IS the change \
         channel — observe it with an `effect`). Today: free_fn={has_free_fn}, \
         on_change={has_on_change} (checked comment-stripped)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// THE BAND-AID-IMMUNE OBSERVABLE (pinned in source) — `ColorPicker::handle`
//   maps the SV drag → HSV → recomposed `Color`, WRITES the bound signal
//   (`self.color.set(`), and FIRES `(self.on_change)(`. This is the exact
//   runtime observable the execution maker's behavioral witness asserts
//   (`color.peek()` CHANGED + the on_change spy saw the same final color),
//   mirroring `slider_behavior.rs`'s drag→signal-write→on_change witness.
//   A stub `handle` that ignores the SV field, or maps but never writes the
//   bound signal, does NOT satisfy these needles → stays RED.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ColorPicker::handle SV-drag arm WRITES the bound Signal<Color> via self.color.set + fires (self.on_change) — the real downstream observable (NOT a return value); AP#18: revert color.set() → RED (mirrors slider write_value)
#[test]
fn handle_sv_drag_writes_bound_color_signal_without_callback() {
    let src = color_picker_src();
    // The genuine `Signal<Color>` write — the SAME `Signal::set` seam Slider's
    // `write_value` rides (slider.rs:440). A widget that mapped the SV cursor
    // but never wrote the bound signal leaves `color.peek()` frozen at its
    // seed (the AP#18 revert state) — band-aid-immune: a return value or a
    // local `Cell` does NOT satisfy `self.color.set(`.
    // The bound value is a `SignalBinding<Color>` (a signal or a projection of
    // one): its write is `set_if_changed`.
    let writes_bound_signal = src.contains("self.color.set(")
        || src.contains("self . color . set (")
        || src.contains("self.color.set_if_changed(");
    // Owner ruling #1: there is NO handler spy — the bound Signal write IS the
    // observable; a resurrected `(self.on_change)(` call re-REDs this.
    let fires_on_change =
        !(src.contains("(self.on_change)(") || src.contains("(self . on_change) ("));
    // The recomposition routes through the real HSV math (not a hardcoded RGB
    // stub) — the dragged saturation/value re-enter a `Color` via `from_hsv`.
    let recomposes_via_hsv = src.contains("from_hsv(") || src.contains("from_hsv (");
    assert!(
        writes_bound_signal && fires_on_change && recomposes_via_hsv,
        "phase6.3 p63-07 (color-picker-widget) requires `ColorPicker::handle`'s SV-drag arm to map the cursor → \
         HSV → recomposed `Color` (via `Color::from_hsv`, PRESERVING hue/alpha) and write it back \
         to the caller-owned SSOT via `self.color.set(..)` and NOT fire any `(self.on_change)(..)` \
         (owner ruling #1) — the band-aid-immune runtime observable (`color.peek()` CHANGED) the execution maker's behavioral witness asserts, mirroring \
         `slider_behavior.rs`'s drag→signal-write→on_change witness (Slider `write_value` \
         slider.rs:432-441). Today: writes_bound_signal={writes_bound_signal}, \
         fires_on_change={fires_on_change}, recomposes_via_hsv={recomposes_via_hsv} (checked \
         comment-stripped). AP#18: reverting `self.color.set(` re-REDs this. Land card p63-07 (color-picker-widget)."
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ColorPicker caches the SV-field hit rect (sv_rect: Cell<Rect>) populated at paint so handle maps a window cursor → saturation/value — the Slider cached_bounds precedent
#[test]
fn color_picker_caches_sv_rect_for_drag_hit_mapping() {
    let source = read_workspace_src("crates/openapp-widgets/src/color_picker.rs");
    assert!(live_picker_regions_reach_drag(&source),
        "ColorPicker must derive canonical local SV geometry and share it between paint, hit and drag readers");
}

// ─────────────────────────────────────────────────────────────────────────
// (3) Crate re-export — `openapp-widgets` crate root.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=openapp-widgets/src/lib.rs declares `mod color_picker` + re-exports color_picker + ColorPicker (the crate-root public surface)
#[test]
fn widgets_lib_reexports_color_picker_per_slider_precedent() {
    let src = widgets_lib_src();
    let has_mod = src.contains("mod color_picker");
    let reexports = src.contains("pub use color_picker::");
    assert!(
        has_mod && reexports,
        "phase6.3 p63-07 (color-picker-widget) requires `crates/openapp-widgets/src/lib.rs` to declare \
         `mod color_picker;` and `pub use color_picker::{{color_picker, ColorPicker}};` so \
         `openapp_widgets::ColorPicker` resolves (the `mod slider;` lib.rs:161 + \
         `pub use slider::` precedent). Today: mod={has_mod}, reexports={reexports} (checked \
         comment-stripped). Land card p63-07 (color-picker-widget)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (4) Dual-pin umbrella public surface — `ColorPicker` + `color_picker`
//     must reach BOTH the top-level `openapp` pub-use AND the `pub mod
//     prelude` block. The prelude body is checked in ISOLATION so a
//     top-level-only add can not false-green (new-widget public-surface
//     idiom; the Slider precedent reaches both sites — lib.rs:711 + :1422).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=openapp umbrella TOP-LEVEL pub-use re-exports ColorPicker + color_picker (~lib.rs:711, alongside Slider)
#[test]
fn umbrella_top_level_pub_use_reexports_color_picker() {
    let src = umbrella_lib_src();
    let has_type = src.contains("ColorPicker");
    let has_free_fn = src.contains("color_picker");
    assert!(
        has_type && has_free_fn,
        "phase6.3 p63-07 (color-picker-widget) requires the `openapp` umbrella TOP-LEVEL pub-use block \
         (~crates/openapp/src/lib.rs:711, the `pub use openapp_widgets::{{.. Slider ..}};` block) \
         to re-export `ColorPicker` + `color_picker` so `openapp::ColorPicker` resolves. \
         Today: ColorPicker={has_type}, color_picker={has_free_fn} (checked comment-stripped, \
         whole-file). Land the p63-07 (color-picker-widget) umbrella re-export."
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=openapp `pub mod prelude` block body (checked in ISOLATION) re-exports ColorPicker + color_picker — the dual-pin second site (~lib.rs:1409, alongside Slider) so a top-level-only add can not false-green
#[test]
fn umbrella_prelude_block_reexports_color_picker_dual_pin() {
    let prelude = umbrella_prelude_block();
    assert!(
        !prelude.is_empty(),
        "phase6.3 p63-07 (color-picker-widget) — the `pub mod prelude` block (~crates/openapp/src/lib.rs:1390) \
         was not found; the dual-pin public-surface guard can not isolate the prelude body. \
         Land the p63-07 (color-picker-widget) prelude re-export."
    );
    let has_type = prelude.contains("ColorPicker");
    let has_free_fn = prelude.contains("color_picker");
    assert!(
        has_type && has_free_fn,
        "phase6.3 p63-07 (color-picker-widget) requires the `openapp` `pub mod prelude` BLOCK BODY \
         (~crates/openapp/src/lib.rs:1409, where `Slider` is re-exported alongside the controls \
         surface) to ALSO re-export `ColorPicker` + `color_picker` — the dual-pin contract so an \
         app reaches them via `use openapp::prelude::*;` alone, and a top-level-only add can not \
         false-green (this check isolates the prelude block body). Today (prelude block only): \
         ColorPicker={has_type}, color_picker={has_free_fn}. Land the p63-07 (color-picker-widget) prelude \
         re-export."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (5) A11y — the NEW `AxRole::ColorWell` variant + the accesskit translation
//     arm. `ColorPicker::accessibility` publishes it (the color well's role).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=openapp-a11y AxRole gains the ColorWell variant + the AxRole::ColorWell => accesskit::Role::ColorWell translation arm (the role ColorPicker::accessibility publishes)
#[test]
fn a11y_axrole_colorwell_variant_and_translation_arm_are_declared() {
    let src = a11y_lib_src();
    // The NEW variant on the AxRole enum + its accesskit translation arm.
    let has_variant = src.contains("ColorWell");
    let has_arm = src.contains("AxRole::ColorWell => accesskit::Role::ColorWell")
        || src.contains("AxRole :: ColorWell => accesskit :: Role :: ColorWell");
    assert!(
        has_variant && has_arm,
        "phase6.3 p63-07 (color-picker-widget) requires `crates/openapp-a11y/src/lib.rs` to add an \
         `AxRole::ColorWell` variant (the `AxRole` enum lib.rs:92) AND the \
         `AxRole::ColorWell => accesskit::Role::ColorWell` arm in `ax_role_to_accesskit` \
         (lib.rs:302) — the role `ColorPicker::accessibility` publishes so AT clients announce \
         a color well. Today: variant={has_variant}, translation_arm={has_arm} (checked \
         comment-stripped). Land the p63-07 (color-picker-widget) a11y wiring."
    );
}

// Source reconciliation for the replacement mechanism, not the retired Cell.
fn live_picker_regions_reach_drag(source: &str) -> bool {
    use syn::visit::Visit;
    fn field(expr: &syn::Expr, owner: &str, name: &str) -> bool {
        matches!(expr,syn::Expr::Field(f) if matches!(f.base.as_ref(),syn::Expr::Path(p) if p.path.is_ident(owner))
            && matches!(&f.member,syn::Member::Named(id) if id==name))
    }
    #[derive(Default)]
    struct Calls {
        calls: std::collections::HashSet<String>,
    }
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            let receiver = if field(&call.receiver, "self", "regions") {
                Some("self.regions")
            } else if field(&call.receiver, "self", "geometry_bounds") {
                Some("self.geometry_bounds")
            } else {
                match call.receiver.as_ref() {
                    syn::Expr::Path(p) if p.path.is_ident("inputs") => Some("inputs"),
                    syn::Expr::Path(p) if p.path.is_ident("bounds") => Some("bounds"),
                    _ => None,
                }
            };
            if let Some(receiver) = receiver {
                self.calls.insert(format!("{receiver}.{}", call.method));
            }
            syn::visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = call.func.as_ref() {
                let name = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::");
                if name != "openapp_widget::GeometryMount::derived"
                    || matches!(call.args.first(),Some(syn::Expr::Reference(r)) if field(&r.expr,"self","regions"))
                {
                    self.calls.insert(name);
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    let structs: Vec<_> = file
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Struct(s) if s.ident == "ColorPicker" => Some(s),
            _ => None,
        })
        .collect();
    if structs.len() != 1 {
        return false;
    }
    fn only_type_argument<'a>(ty: &'a syn::Type, allowed: &[&str]) -> Option<&'a syn::Type> {
        let syn::Type::Path(path) = ty else {
            return None;
        };
        if path.qself.is_some() {
            return None;
        }
        let name = path
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
        if !allowed.contains(&name.as_str()) {
            return None;
        }
        let syn::PathArguments::AngleBracketed(args) = &path.path.segments.last()?.arguments else {
            return None;
        };
        if args.args.len() != 1 {
            return None;
        }
        match args.args.first()? {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        }
    }
    let prepared=structs[0].fields.iter().any(|f| {
        if f.ident.as_ref().is_none_or(|id|id!="regions") { return false; }
        let Some(shared)=only_type_argument(&f.ty,&["Rc","std::rc::Rc"]) else { return false; };
        let Some(value)=only_type_argument(shared,&["openapp_widget::PreparedGeometry"]) else { return false; };
        matches!(value,syn::Type::Path(path) if path.qself.is_none() && path.path.is_ident("ColorPickerRegions"))
    });
    if !prepared {
        return false;
    }
    let methods:Vec<_>=file.items.iter().filter_map(|i|match i {syn::Item::Impl(i)
        if matches!(i.self_ty.as_ref(),syn::Type::Path(p) if p.path.is_ident("ColorPicker"))=>Some(i),_=>None})
        .flat_map(|i|i.items.iter()).filter_map(|m|match m {syn::ImplItem::Fn(f)=>Some(f),_=>None}).collect();
    let has = |name: &str, required: &[&str]| {
        let found: Vec<_> = methods.iter().filter(|m| m.sig.ident == name).collect();
        if found.len() != 1 {
            return false;
        }
        let mut calls = Calls::default();
        calls.visit_block(&found[0].block);
        required.iter().all(|call| calls.calls.contains(*call))
    };
    has(
        "geometry",
        &[
            "openapp_widget::GeometryMount::bounds",
            "openapp_widget::GeometryMount::derived",
            "bounds.get",
            "inputs.style",
            "inputs.direction",
            "picker_regions",
        ],
    ) && has("hit_target", &["self.regions.get"])
        && has("drag_sv", &["self.regions.get", "sv_fraction"])
        && has("handle", &["self.geometry_bounds.to_local"])
        && has("paint", &["self.regions.get"])
}

#[test]
fn live_picker_region_source_control_rejects_disconnected_readers_and_literal_decoys() {
    let source = read_workspace_src("crates/openapp-widgets/src/color_picker.rs");
    assert!(live_picker_regions_reach_drag(&source));
    for (from, to) in [
        (
            "regions: Rc<openapp_widget::PreparedGeometry<ColorPickerRegions>>",
            "regions: Cell<Rect>",
        ),
        (
            "regions: Rc<openapp_widget::PreparedGeometry<ColorPickerRegions>>",
            "regions: Rc<Cell<ColorPickerRegions>>",
        ),
        (
            "regions: Rc<openapp_widget::PreparedGeometry<ColorPickerRegions>>",
            "regions: Rc<openapp_widget::PreparedGeometry<WrongRegions>>",
        ),
        (
            "GeometryMount::derived(&self.regions",
            "GeometryMount::derived(&self.other",
        ),
        ("inputs.style()", "inputs.stale_style()"),
        ("inputs.direction()", "inputs.stale_direction()"),
        (
            "self\n            .regions\n            .get()",
            "self\n            .old_regions\n            .get()",
        ),
        ("sv_fraction(r, pos)", "unrelated_fraction(r, pos)"),
        (
            "self.geometry_bounds.to_local",
            "self.stale_bounds.to_local",
        ),
    ] {
        let broken = source.replace(from, to);
        assert_ne!(
            broken, source,
            "control must mutate actual production: {from}"
        );
        assert!(
            !live_picker_regions_reach_drag(&broken),
            "disconnected geometry admitted: {from}"
        );
    }
    assert!(!live_picker_regions_reach_drag(&format!(
        "// {source:?}\nconst DECOY:&str={source:?};"
    )));
}
