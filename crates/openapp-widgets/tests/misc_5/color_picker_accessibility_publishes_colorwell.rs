//! INTENTIONAL RED — source-presence witness for the Phase 6.3 `ColorPicker`
//! widget surface + its accessibility publish (`AxRole::ColorWell` + the live
//! color string), and the NEW `AxRole::ColorWell` variant + its
//! `ax_role_to_accesskit` translation arm in `openapp-a11y`.
//!
//! EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-07 (color-picker-widget) lands.
//!
//! ## The gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! `ColorPicker` is a v0.1-intended picker that is ABSENT today.
//! `docs/WIDGETS.md` A.1.4 ("Pickers — Color, Font, Calendar, Date, Time")
//! lists it in the **v0.1 ship** set (`docs/WIDGETS.md:2445` — "`ColorPicker`,
//! `FontPicker`, `CalendarView`, `DatePicker`, `TimePicker`, `DateTimePicker`")
//! and again in the Qt-parity v0.1 additions (`docs/WIDGETS.md:2530`). But at
//! base ref `b6253acc`:
//!   - `crates/openapp-widgets/src/color_picker.rs` DOES NOT EXIST (verified:
//!     `ls crates/openapp-widgets/src/` has no `color_picker.rs`; no
//!     `color|picker` widget modules exist in `openapp-widgets/src/` at all).
//!   - no `pub struct ColorPicker` / `pub fn color_picker` anywhere under
//!     `crates/openapp-widgets/src/` (verified comment-stripped).
//!   - no `pub use color_picker::` re-export in
//!     `crates/openapp-widgets/src/lib.rs`, and `ColorPicker` does NOT reach the
//!     top-level `openapp` umbrella nor its `pub mod prelude` block.
//!   - `openapp-a11y` has NO `ColorWell` role: the `AxRole` enum
//!     (`crates/openapp-a11y/src/lib.rs:92-166`) has no `ColorWell` variant, and
//!     `ax_role_to_accesskit` (`crates/openapp-a11y/src/lib.rs:302-340`) has no
//!     `AxRole::ColorWell => accesskit::Role::ColorWell` arm. (`accesskit::Role::
//!     ColorWell` itself ALREADY EXISTS upstream —
//!     `accesskit-0.24.1/src/lib.rs:129` — so the translation arm is the only
//!     a11y-side wiring the card adds; greenability of the mapping half is
//!     confirmed against the pinned crate version.)
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must NOT
//! false-green a source-presence guard).
//!
//! ## Why a SOURCE-PRESENCE guard, not a compiling BEHAVIORAL RED
//!
//! The intended band-aid-immune BEHAVIORAL acceptance gate is the published
//! `AccessibilityNode` read through the genuine production producer + the
//! genuine `openapp-a11y` translator seam (mirroring the sibling
//! `ax_progress_round_through_translation.rs` / `slider_behavior.rs`
//! `accessibility_publishes_slider_role_and_value`):
//!
//!   - build a `ColorPicker` over a `Signal<Color>` source of truth;
//!   - query the PRODUCTION `<ColorPicker as Widget>::accessibility(&picker)`
//!     and assert `node.role == AxRole::ColorWell` AND `node.value` carries the
//!     current color string (contains `#`-hex or `rgb`);
//!   - `color.set(new)`, re-query, and assert `node.value` tracks the bound
//!     signal (a REAL `color.get()` read inside `accessibility()`, NOT a frozen
//!     literal / return-value / trace / `NextWake` proxy);
//!   - and SEPARATELY translate `AxRole::ColorWell` through the PRODUCTION
//!     `openapp_a11y::ax_role_to_accesskit` and assert it maps to
//!     `accesskit::Role::ColorWell`.
//!
//! That behavioral witness, however, CANNOT COMPILE today: it names
//! `openapp_widgets::{color_picker, ColorPicker}` and `openapp_a11y::AxRole::
//! ColorWell`, NONE of which exist — so it would fail at compile/link
//! (E0432/E0433 unresolved import; E0599 no variant `ColorWell`), NOT at the
//! genuine downstream `node.role` / `node.value` / translated-`Role` assertion.
//! A compile error is NOT a right-reason runtime RED. Per the ABSENT-API
//! spec_red idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on `main` are the
//! point"; precedents `tests/spec_red_p63_datetime_picker_surface.rs`,
//! `tests/behav_p63_time_picker_hour_increment.rs`,
//! `tests/spec_red_p61_stack_api.rs`), this guard reads the live SOURCE at
//! runtime (`std::fs`), STRIPS comments (so a rustdoc MENTION of `ColorPicker` /
//! `AxRole::ColorWell` / `color.get` cannot false-green), normalizes whitespace
//! (robust to rustfmt line-wrapping), and pins the EXACT production wiring that
//! greens the behavioral gate. It references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and FAILS today at
//! its genuine source-presence claims — never an `unwrap`/missing-file panic
//! dressed up as the assertion (an absent file reads as `""`, so each `assert!`
//! lands at its OWN gap-naming message). Classification: SOURCE-PRESENCE
//! (is_red = true).
//!
//! ## Band-aid immunity (of the SOURCE-PRESENCE pins)
//!
//! The pins are not a loose "contains ColorPicker":
//!   - Guard 1 requires the `color_picker.rs` source to contain an
//!     `accessibility` override that BOTH names `AxRole::ColorWell` (the role
//!     publish) AND performs a `color.get()` read (the live value tracking) — so
//!     a stub `ColorPicker` whose `accessibility()` returns a frozen
//!     `AxRole::Generic` node, or one that hard-codes a literal hex string
//!     without reading the bound signal, does NOT satisfy it. This mirrors the
//!     band-aid-immune behavioral observable: "the value tracks the bound
//!     `Signal<Color>` because `accessibility()` reads `color.get()`".
//!   - Guard 2 pins the a11y-side wiring in `crates/openapp-a11y/src/lib.rs`:
//!     BOTH the `ColorWell` `AxRole` variant AND the
//!     `AxRole::ColorWell => accesskit::Role::ColorWell` translation arm — so the
//!     published role survives the production translator (the SEPARATE
//!     behavioral assertion above).
//! Comments (`//`-line, `//!`/`///`-doc, `/* */`-block) are STRIPPED before
//! matching on every guard.
//!
//! ## Public-surface DUAL-PIN (top-level re-export AND the `pub mod prelude`)
//!
//! This is a NEW-WIDGET public-surface witness, so per the binding doctrine it
//! pins BOTH umbrella surfaces of `crates/openapp/src/lib.rs`:
//!   - Guard 3 — the openapp-widgets crate umbrella
//!     (`crates/openapp-widgets/src/lib.rs`): `color_picker` / `ColorPicker`
//!     re-exported via a `pub use color_picker::{ ... };` block.
//!   - Guard 4 — the TOP-LEVEL `pub use openapp_widgets::{ ... }` block (the
//!     surface that lifts widget symbols into `openapp`'s crate scope, the same
//!     surface `Slider` / `Combobox` reach through, `crates/openapp/src/lib.rs`).
//!   - Guard 5 — the literal `pub mod prelude { ... }` block
//!     (`crates/openapp/src/lib.rs:1390`): the prelude body is EXTRACTED (the
//!     slice between `pub mod prelude {` and its matching close brace) and the
//!     symbol must appear in a `pub use crate::{ ... }` block WITHIN that slice
//!     — exactly how `Slider` reaches the prelude. Extracting the body is
//!     load-bearing: a top-level-only add (Guard 4) would false-green a naive
//!     "anywhere in lib.rs" check, because the prelude re-exports through
//!     `crate::`, NOT `openapp_widgets::`. Mirrors the dual-pin discipline of
//!     `tests/behav_p63_time_picker_hour_increment.rs` (Guards 3+4).
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because every pinned symbol is GENUINELY ABSENT. GREEN on the same
//! commit card p63-07 (color-picker-widget) lands `color_picker.rs` with
//! `ColorPicker::accessibility()` publishing `role: AxRole::ColorWell` +
//! `value: Some(color.get().to_hex_or_rgb_string())`, the `openapp-a11y`
//! `AxRole::ColorWell` variant + its `ax_role_to_accesskit` arm, plus `lib.rs`
//! `pub mod color_picker` + the crate-root re-export + the two umbrella
//! re-exports above (the dual-pin). At THAT point the companion BEHAVIORAL
//! witness the execution card authors (the `node.role == AxRole::ColorWell` +
//! value-tracks-`color.get()` + translated-`Role::ColorWell` gate described
//! above, now compilable) is the load-bearing acceptance gate; this guard pins
//! the PUBLIC SURFACE + the production publish-site + the a11y mapping so a
//! band-aid behavioral pass cannot ship without them.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `accessibility()` body (or the `color.get()` read inside it) in
//! `color_picker.rs` re-REDs Guard 1; reverting EITHER the `AxRole::ColorWell`
//! variant OR its `ax_role_to_accesskit` arm in `crates/openapp-a11y/src/lib.rs`
//! re-REDs Guard 2; dropping the crate-root re-export, the top-level
//! `pub use openapp_widgets::{...}` entry, or the prelude `pub use crate::{...}`
//! entry re-REDs Guards 3/4/5 respectively. Per the EXECUTION behavioral
//! observable: reverting the `accessibility()` body makes the producer fall back
//! to the framework default `None` (no `ColorWell` node published); reverting the
//! `color.get()` read makes `node.value` stop tracking the bound signal after
//! `color.set(new)`; reverting the translator arm makes the published role fail
//! to translate to `accesskit::Role::ColorWell` — each re-REDding the behavioral
//! witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It is a tracked intentional RED and STAYS
//! RED until the execution card wires the production surface (per
//! WORKFLOW_PLANNING_GUIDE.md: a RED witness on `main` is the executable
//! acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! docs/build/phase6.3-PickersVisualControls/INDEX.md (RED-test registry; entry
//! color-picker). Sibling shape:
//! `tests/behav_p63_time_picker_hour_increment.rs`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

// ── Source-reading helpers (the established spec_red idiom; reference NO crate
//    symbols so this file compiles at base ref). ──────────────────────────────

/// Read a path relative to this crate's manifest dir; `None` if absent (the
/// greenfield case at base ref — never `.expect()`/`panic!`-ed for the
/// widget-side source, so each presence `assert!` lands at its OWN gap-naming
/// claim).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust comments (`//`-line incl. `///`/`//!`, and `/* … */` block) so a
/// rustdoc/comment MENTION of `ColorPicker` / `AxRole::ColorWell` / `color.get`
/// cannot false-green a source-presence assertion. Mirrors the stripper in
/// `behav_p63_time_picker_hour_increment.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all runs of ASCII whitespace to single spaces (robust to rustfmt
/// line-wrapping; applied to BOTH haystack and needles).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the
/// widget in `color_picker.rs` or fold it into a `color_picker/` module;
/// concatenating the whole `src/` tree pins the production wiring without
/// false-REDing on a filename choice. (The umbrella RE-EXPORT guards below DO
/// pin exact files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

/// True iff `item` appears as a WHOLE re-exported item inside SOME
/// `pub use <prefix> ... { ... };` block of `norm` (word-boundary safe — a
/// constructor token does not satisfy its type's check, and `color_picker` does
/// not satisfy `ColorPicker`). `prefix` is the module path that opens the block
/// (`"pub use color_picker::"`, `"pub use openapp_widgets::{"`,
/// `"pub use crate::{"`).
fn reexported_in(norm: &str, prefix: &str, item: &str) -> bool {
    norm.split(prefix).skip(1).any(|seg| {
        let block = seg.split("};").next().unwrap_or(seg);
        match block.find('{') {
            Some(open) => block[open + 1..]
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
            // `pub use openapp_widgets::{` / `pub use crate::{` already include
            // the brace in the prefix, so the split slice begins INSIDE the
            // group — scan it directly.
            None => block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
        }
    })
}

/// Extract the body of the `pub mod prelude { ... }` block by brace-matching
/// from the opener. Returns the text strictly BETWEEN the opening `{` and its
/// matching `}` (so a `pub use crate::{...}` OUTSIDE the prelude cannot
/// false-green Guard 5). `None` if no `pub mod prelude {` opener is found.
fn extract_prelude_body(src: &str) -> Option<String> {
    let anchor = src.find("pub mod prelude")?;
    let rel_open = src[anchor..].find('{')?;
    let open = anchor + rel_open;
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // body is (open+1 .. i)
                    return Some(src[open + 1..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `ColorPicker` widget type + the accessibility publish-site
//           land in crates/openapp-widgets/src/.
//
//           This is the source-presence stand-in for the band-aid-immune
//           behavioral observable: a real `accessibility()` override that
//           publishes `AxRole::ColorWell` AND reads `color.get()` for the
//           tracked value string. A stub returning a frozen `AxRole::Generic`
//           node, or a literal hex without reading the bound signal, does NOT
//           satisfy it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_type_and_accessibility_publish_site_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The picker widget type.
    assert!(
        norm.contains("pub struct ColorPicker"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-widgets/src/ must declare \
         `pub struct ColorPicker` (WIDGETS.md A.1.4 v0.1 ship, docs/WIDGETS.md:2445), but it \
         is absent in live (comment-stripped) code. (gap: no `pub struct ColorPicker` anywhere \
         under crates/*/src at base ref b6253acc)"
    );

    // The free-fn constructor (the documented §8 builder entry point).
    assert!(
        norm.contains("pub fn color_picker("),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-widgets/src/ must expose a \
         `color_picker(color: Signal<Color>) -> ColorPicker` free-fn constructor (mirroring \
         `pub fn slider(...)` / `pub fn segmented_control(...)`), but it is absent in live \
         (comment-stripped) code."
    );

    // The accessibility override — the production producer that publishes the
    // ColorWell node. A `ColorPicker` with no `accessibility()` returns the
    // framework default `None` (no node published).
    assert!(
        norm.contains("fn accessibility"),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker must override `fn accessibility(&self) -> \
         Option<AccessibilityNode>` (the production producer; without it the widget publishes \
         the framework default `None` and an AT client sees no color-well control). It is \
         absent in live code."
    );

    // The ColorWell role publish — the band-aid-immune role observable.
    assert!(
        norm.contains("AxRole::ColorWell"),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker::accessibility() must publish \
         `role: AxRole::ColorWell` (the NEW v0.1 role this card adds; the behavioral observable \
         is `node.role == AxRole::ColorWell`). A node published with `AxRole::Generic` (or any \
         other role) does NOT satisfy this. It is absent in live code. (AP#18: reverting the \
         ColorWell publish re-REDs this.)"
    );

    // The REAL `color.get()` read — the band-aid-immune VALUE-TRACKING
    // observable's source-presence stand-in. A frozen literal hex string in the
    // node value does NOT satisfy this; the value must track the bound
    // `Signal<Color>` so that after `color.set(new)` a re-query reflects it.
    assert!(
        norm.contains("color.get("),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker::accessibility() (and paint()) must READ the bound \
         signal via `color.get()` so `node.value` tracks the live color (the genuine downstream \
         observable — after `color.set(new)` a re-queried `accessibility()` reflects the new \
         color string). A hard-coded literal hex in the node value does NOT satisfy this. \
         No `color.get(` appears in live code. (AP#18: reverting the `color.get()` read makes \
         `node.value` stop tracking the bound signal → re-REDs the behavioral witness.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the NEW `AxRole::ColorWell` variant AND its `ax_role_to_accesskit`
//           translation arm land in crates/openapp-a11y/src/lib.rs.
//
//           This pins the SEPARATE behavioral assertion: the published role
//           survives the PRODUCTION translator to `accesskit::Role::ColorWell`
//           (which already exists upstream — accesskit-0.24.1/src/lib.rs:129 —
//           so the arm is the only a11y wiring the card adds).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn ax_role_colorwell_variant_and_translation_arm_present() {
    let src = match try_read_relative("../openapp-a11y/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-a11y/src/lib.rs (sibling crate that owns the \
             AxRole vocabulary + the ax_role_to_accesskit translator) — re-anchor this witness \
             if the layout moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The new closed-set role variant. The enum lists each variant bare
    // (`ColorWell,`); after ws-normalization a bare variant reads as
    // "ColorWell ," — but the translation arm below also contains the token, so
    // anchor the VARIANT on the enum-style `ColorWell,` AND require the
    // translation arm separately (next assert) so a comment can't satisfy both.
    assert!(
        norm.contains("ColorWell,"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-a11y/src/lib.rs must add a `ColorWell` variant to \
         the `AxRole` enum (the closed v0.1 role set; `#[non_exhaustive]` already permits the \
         additive variant). It is absent in live (comment-stripped) code. (AP#18: reverting the \
         variant re-REDs this + the behavioral `node.role == AxRole::ColorWell` gate.)"
    );

    // The translation arm — published role → accesskit::Role::ColorWell.
    assert!(
        norm.contains("AxRole::ColorWell => accesskit::Role::ColorWell"),
        "phase6.3 p63-07 (color-picker-widget): `ax_role_to_accesskit` (crates/openapp-a11y/src/lib.rs:302-340) \
         must add the arm `AxRole::ColorWell => accesskit::Role::ColorWell` so the published role \
         survives the PRODUCTION translator (the SEPARATE behavioral assertion: \
         `ax_role_to_accesskit(AxRole::ColorWell) == accesskit::Role::ColorWell`). \
         `accesskit::Role::ColorWell` already exists (accesskit-0.24.1/src/lib.rs:129); only this \
         arm is missing. It is absent in live (comment-stripped) code. (AP#18: reverting the arm \
         re-REDs this — the role fails to translate.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `color_picker` / `ColorPicker` re-exported from the openapp-widgets
//           crate umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    for item in ["color_picker", "ColorPicker"] {
        assert!(
            reexported_in(&norm, "pub use color_picker::", item),
            "phase6.3 p63-07 (color-picker-widget): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via \
             `pub use color_picker::{{ ... {item} ... }};` (beside the existing controls \
             re-exports such as `pub use slider::{{ slider, Slider }};`), but it is absent in \
             live (comment-stripped) code. (AP#18: deleting this re-export re-REDs this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — `ColorPicker` reaches the TOP-LEVEL `openapp` umbrella via a
//           `pub use openapp_widgets::{ ... }` block (the surface that lifts
//           widget symbols into `openapp`'s crate scope — the same surface
//           `Slider` / `Combobox` reach through, crates/openapp/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_reexported_from_top_level_widgets_umbrella() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, sibling \
             of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        reexported_in(&norm, "pub use openapp_widgets::{", "ColorPicker"),
        "phase6.3 p63-07 (color-picker-widget): the top-level `openapp` umbrella (crates/openapp/src/lib.rs) \
         must lift `ColorPicker` into crate scope via a `pub use openapp_widgets::{{ ... \
         ColorPicker ... }};` block (the surface `Slider` reaches through, ~lib.rs:701), but it \
         is absent in live (comment-stripped) code. (AP#18: deleting this re-export re-REDs \
         this guard.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — `ColorPicker` reaches the literal `pub mod prelude { ... }` block
//           (crates/openapp/src/lib.rs:1390). The prelude BODY is EXTRACTED
//           (slice between `pub mod prelude {` and its matching close brace) and
//           the symbol must appear in a `pub use crate::{ ... }` block WITHIN
//           that slice — exactly how `Slider` reaches the prelude. Extracting
//           the body is load-bearing: a top-level-only add (Guard 4) re-exports
//           through `openapp_widgets::`, NOT `crate::`, so it would NOT light up
//           the prelude — a naive "anywhere in lib.rs" check would false-green
//           it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_reexported_from_top_level_prelude_block() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella prelude, \
             sibling of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    // Strip comments FIRST (so a `pub mod prelude` mention in a comment cannot
    // anchor the slice), then extract the prelude body by brace-matching from
    // the `pub mod prelude {` opener.
    let stripped = strip_comments(&src);
    let prelude_body = extract_prelude_body(&stripped).unwrap_or_default();
    assert!(
        !prelude_body.is_empty(),
        "RED (setup): could not locate the `pub mod prelude {{ ... }}` block in \
         crates/openapp/src/lib.rs (expected ~lib.rs:1390) — re-anchor this witness if the \
         prelude moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );
    let norm = normalize_ws(&prelude_body);

    assert!(
        reexported_in(&norm, "pub use crate::{", "ColorPicker"),
        "phase6.3 p63-07 (color-picker-widget): the literal `pub mod prelude {{ ... }}` block \
         (crates/openapp/src/lib.rs:1390) must re-export `ColorPicker` via a \
         `pub use crate::{{ ... ColorPicker ... }};` block WITHIN the prelude body (exactly how \
         `Slider` reaches the prelude), so `use openapp::prelude::*;` alone names it. A \
         top-level-only add (Guard 4) re-exports through `openapp_widgets::`, not `crate::`, so \
         it does NOT reach the prelude. The symbol is absent from the extracted prelude body. \
         (AP#18: deleting the prelude re-export re-REDs this guard.)"
    );
}
