//! **Phase 6.3 (phase6.3-PickersVisualControls) — `ColorPicker` DUAL umbrella
//! public-surface pin (compile-use through the PRELUDE + prelude-block
//! source-presence, Doctrine rule 9 — PUBLIC-WIDGET idiom: re-export from BOTH
//! the top-level `pub use openapp_widgets::{…}` block AND the umbrella
//! `pub mod prelude` block).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-07 (color-picker-widget).
//!
//! # Why RED today (gap re-derived on HEAD b6253acc)
//! `docs/WIDGETS.md` specs `ColorPicker` among the v0.1 pickers. But at base
//! ref `b6253acc` the widget is ABSENT from every site this witness pins:
//!   - `crates/openapp-widgets/src/lib.rs` has NO `pub use color_picker::{…}`
//!     line beside the other widget re-exports, and
//!     `crates/openapp-widgets/src/color_picker.rs` does not exist
//!     (`grep -rnE "ColorPicker|color_picker" crates/openapp-widgets/src/lib.rs`
//!     → empty; the module file is absent).
//!   - `crates/openapp/src/lib.rs` has NO top-level
//!     `pub use openapp_widgets::{… ColorPicker …}` re-export — the P6 widget
//!     block (`:701`) carries `…, ScrollArea, Slider, …` but no picker
//!     (`grep -nE "ColorPicker|color_picker" crates/openapp/src/lib.rs` → empty).
//!   - the DISTINCT `pub mod prelude { … }` block of `crates/openapp/src/lib.rs`
//!     (`:1390`, the `pub use crate::{…}` re-forwards — NOT the top-level
//!     `pub use openapp_widgets::{…}` blocks) has no `color_picker` /
//!     `ColorPicker` entry either (the `pub use crate::{…}` at `:1409` carries
//!     `…, Slider, Spacer, …` but no picker).
//!
//! # The DUAL pin (band-aid-immune at TWO layers)
//!
//! This file pins the surface BOTH ways the prompt mandates, so neither a
//! top-level-only add NOR a comment/mention can false-green it:
//!
//! ## (a) COMPILE-USE THROUGH THE PRELUDE — the strongest pin
//! `color_picker_surface_resolves_through_prelude` opens a `use openapp::prelude::*;`
//! glob scope and (1) names `ColorPicker` as a type and (2) genuinely TYPECHECKS
//! the planned free-fn signature `color_picker(Signal<Color>)` by binding it in a
//! NEVER-CALLED inner fn `fn _call(c: Signal<Color>) { let _ = color_picker(c); }`.
//! `Signal` (prelude `:1422`) and `Color` (prelude `:1391`, via
//! `crate::paint::{Color, …}`) are ALREADY prelude-reachable, so the call site
//! resolves its argument type THROUGH the prelude — meaning this fn greens ONLY
//! when `color_picker` / `ColorPicker` reach the surface VIA THE PRELUDE BLOCK,
//! not merely the top-level re-export. The inner fn is never invoked, so no
//! `Runtime` / `SignalScope` is constructed — the assertion is "this function
//! COMPILES", a pure type-level pin (no thread-affinity worker needed). The ONLY
//! color-picker import here is the prelude glob — there is NO
//! `use openapp_widgets::…` / `use openapp_widget::…` anywhere — so a band-aid
//! re-export local to the test is forbidden by the file's import discipline; the
//! only green is the genuine prelude forward.
//!
//! ## (b) PRELUDE-BLOCK SOURCE-PRESENCE — defends against a top-level-only add
//! Because (a) is a COMPILE-use, the whole file fails to COMPILE today (the
//! names are absent at every site), so the `#[test]` bodies in (b) cannot run
//! YET. (b) exists so that AFTER the type lands, the dual-site discipline is
//! pinned in EXECUTABLE form: `color_picker_present_in_top_level_reexport` reads
//! `crates/openapp/src/lib.rs` as comment-stripped TEXT and asserts BOTH
//! `color_picker` AND `ColorPicker` appear in a `pub use openapp_widgets::{…}`
//! top-level block; `color_picker_present_in_umbrella_prelude_block` SLICES OUT
//! only the `pub mod prelude { … }` BLOCK BODY (brace-depth tracked) and asserts
//! BOTH tokens live INSIDE that slice — so a top-level-only add (which lives
//! OUTSIDE the prelude block) CANNOT false-green the prelude assertion. Comments
//! are stripped first so a rustdoc MENTION of `color_picker` cannot false-green a
//! re-export claim (the umbrella lib.rs already contains "color" in comments,
//! e.g. `:457`). Both reads are DEFENSIVE (`unwrap_or_default` → `""`), so each
//! `assert!` fires at its OWN genuine source-presence claim — never a
//! compile/setup/missing-file panic.
//!
//! Precedents combined here:
//!   - compile-use dual-fn shape: `seam_p63_datetime_picker_umbrella_surface.rs`
//!     (`:98` crate-root fn / `:116` prelude-glob fn) and
//!     `seam_umbrella_reachability.rs:35`/`:131`.
//!   - prelude-block slice + comment-strip source-presence:
//!     `seam_p63_time_picker_dual_reexport.rs:201` (`umbrella_prelude_block_canon`)
//!     and `spec_red_p61_stack_api.rs:121`/`:155`/`:176`.
//!
//! # Greens on
//! Card p63-07 (color-picker-widget) adding BOTH umbrella sites of
//! `crates/openapp/src/lib.rs` — the top-level `pub use openapp_widgets::{…,
//! color_picker, ColorPicker};` (P6 widget block, `~:711`) AND the
//! `pub mod prelude` block `pub use crate::{…, color_picker, ColorPicker};`
//! (`~:1422`) — which DEPENDS on the widgets-crate re-export landing first
//! (`crates/openapp-widgets/src/lib.rs` gaining `mod color_picker;` +
//! `pub use color_picker::{color_picker, ColorPicker};`, fed by the new
//! `crates/openapp-widgets/src/color_picker.rs` self-managing widget that reads
//! its `color: Signal<Color>` in its own layout/paint — the Combobox/mount_popup
//! idiom, NEVER a prod-dead `dynamic()`/`show` reactive node).
//!
//! # AP#18 revert-replay
//!   - Drop `color_picker` / `ColorPicker` from the top-level
//!     `pub use openapp_widgets::{…}` block → `..._present_in_top_level_reexport`
//!     re-REDs (defensive read of the absent tokens), and `..._through_prelude`
//!     ALSO re-REDs (the prelude forwards from the crate root via `pub use crate::`,
//!     which resolves the widget re-export).
//!   - Drop ONLY the prelude-block `pub use crate::{…, color_picker, ColorPicker}`
//!     (keeping the top-level re-export) → BOTH `..._through_prelude` (compile)
//!     AND `..._present_in_umbrella_prelude_block` (sliced text) re-RED, while
//!     `..._present_in_top_level_reexport` STAYS GREEN — proving the prelude half
//!     is pinned INDEPENDENTLY, so a top-level-only add cannot false-green.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert the
//! assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md`.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::path::PathBuf;

// ── (a) COMPILE-USE THROUGH THE PRELUDE ────────────────────────────────────
//
// The ONLY color-picker import path for this function is the prelude glob
// `use openapp::prelude::*;` (precedent: seam_p63_datetime_picker_umbrella_surface.rs:117).
// NO `use openapp_widgets::…` / `use openapp_widget::…` anywhere — the umbrella
// prelude alone must carry the whole surface (the v0.1 stable boundary).

/// Compile-only: the `ColorPicker` surface resolves THROUGH the prelude glob,
/// AND the planned free-fn signature `color_picker(Signal<Color>)` typechecks.
/// The inner fn is NEVER invoked, so no `Runtime`/`SignalScope` is constructed —
/// the assertion is "this function COMPILES". This pins the PRELUDE BLOCK
/// specifically (a top-level-only add does not satisfy the prelude glob), and it
/// pins the real SIGNATURE (not just symbol presence): `color_picker` must accept
/// a `Signal<Color>` — both `Signal` and `Color` are already prelude-reachable.
#[test]
fn color_picker_surface_resolves_through_prelude() {
    use openapp::prelude::*;

    // (1) The builder TYPE resolves unqualified through the prelude glob.
    #[allow(unused_assignments, unused_variables)]
    fn _names_type_via_prelude(picker: ColorPicker) {
        let _: ColorPicker = picker;
    }

    // (2) The free-fn constructor genuinely TYPECHECKS against `Signal<Color>`
    //     — both arg-type names resolve THROUGH the prelude glob (`Signal` at
    //     prelude :1422, `Color` at prelude :1391). NEVER called → no runtime.
    #[allow(unused_variables)]
    fn _call(c: Signal<Color>) {
        let _picker = color_picker(c);
    }

    // Name the free fn as a value too, so the symbol is pinned even if the
    // optimizer were to elide the never-called inner fn's reference.
    let _: fn(Signal<Color>) -> openapp::ColorPicker = color_picker;
}

// ── (b) PRELUDE-BLOCK + TOP-LEVEL SOURCE-PRESENCE ──────────────────────────
//
// These run only once (a) compiles (i.e. after the type lands). They keep the
// DUAL-SITE discipline pinned in executable form so a top-level-only add cannot
// false-green the prelude half, and a prelude-only add cannot false-green the
// top-level half.

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp/src/lib.rs` — the umbrella crate that holds
/// BOTH the top-level `pub use openapp_widgets::{…}` re-exports AND the DISTINCT
/// `pub mod prelude { … }` block.
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so a
/// rustdoc/comment MENTION of `color_picker` / `ColorPicker` cannot false-green a
/// re-export-presence assertion (the umbrella lib.rs already contains "color" in
/// comments, e.g. `:457`). Mirrors the stripper in
/// `seam_p63_time_picker_dual_reexport.rs:138` / `spec_red_p61_stack_api.rs:121`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for re-export matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND multiline trailing commas. Mirrors
/// `seam_p63_time_picker_dual_reexport.rs:172`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read the WHOLE `openapp/src/lib.rs` as comment-stripped, fully-canonicalized
/// text (the top-level re-export haystack). Defensive: an absent file reads as
/// `""` so the assertion fails at its genuine presence claim, not a read panic.
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// The band-aid-immune slice: read ONLY the `pub mod prelude { … }` BLOCK BODY of
/// `openapp/src/lib.rs`, comment-stripped + canonicalized. Slices between
/// `pub mod prelude {` and its MATCHING close brace (brace-depth tracked over the
/// comment-stripped source so an inner `{…}` does not end the block early), so a
/// top-level-only `pub use openapp_widgets::{…}` add — which lives OUTSIDE this
/// block — CANNOT false-green the prelude assertion. Defensive: if the marker is
/// absent the slice is `""` so the prelude assertions fail at their genuine
/// presence claim, not a panic. Mirrors
/// `seam_p63_time_picker_dual_reexport.rs:201`.
fn umbrella_prelude_block_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    let stripped = strip_comments(&raw);
    let marker = "pub mod prelude {";
    let Some(open_idx) = stripped.find(marker) else {
        return String::new();
    };
    let after_open = open_idx + marker.len();
    let mut depth: i32 = 1;
    let body_bytes = stripped.as_bytes();
    let mut j = after_open;
    let body_start = after_open;
    let mut body_end = stripped.len();
    while j < body_bytes.len() {
        match body_bytes[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    body_end = j; // exclusive of the matching close brace
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    canon(&stripped[body_start..body_end])
}

/// TOP-LEVEL SITE — `crates/openapp/src/lib.rs` carries `color_picker` AND
/// `ColorPicker` somewhere in its top-level `pub use openapp_widgets::{…}`
/// re-export surface (the `…, ScrollArea, Slider, …` P6 widget block, `~:711`).
/// WHOLE-file haystack: it would ALSO be satisfied by the prelude block, but the
/// prelude assertion below is SLICED so the converse cannot hold — a
/// prelude-only add greens THAT but not THIS only if the top-level tokens are
/// genuinely absent; together the two assertions pin BOTH sites.
#[test]
fn color_picker_present_in_top_level_reexport() {
    let code = umbrella_lib_canon();

    // Sanity: the umbrella widget re-export blocks exist at all.
    assert!(
        code.contains(&canon("pub use openapp_widgets::")),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget): \
         crates/openapp/src/lib.rs must re-export from openapp_widgets (sanity: \
         the umbrella widget re-export blocks exist)"
    );

    assert!(
        code.contains("color_picker"),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget): \
         crates/openapp/src/lib.rs must re-export the `color_picker` free fn at \
         the crate root via a top-level `pub use openapp_widgets::{{…, \
         color_picker, ColorPicker}};` (gap = no `color_picker` token anywhere in \
         the umbrella lib.rs at base ref b6253acc; verified absent via grep)"
    );
    assert!(
        code.contains("ColorPicker"),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget): \
         crates/openapp/src/lib.rs must re-export the `ColorPicker` builder type \
         at the crate root via the top-level `pub use openapp_widgets::{{…}}` \
         block (gap = no `ColorPicker` token anywhere at base ref b6253acc)"
    );
}

/// PRELUDE SITE — the BAND-AID-IMMUNE core: the DISTINCT `pub mod prelude { … }`
/// BLOCK BODY of `crates/openapp/src/lib.rs` (`:1390`, the `pub use crate::{…}`
/// re-forwards) contains BOTH `color_picker` AND `ColorPicker`, so
/// `use openapp::prelude::*;` alone reaches the whole surface. The slice EXCLUDES
/// the top-level `pub use openapp_widgets::{…}` blocks, so a crate-root-only
/// re-export CANNOT false-green this assertion.
#[test]
fn color_picker_present_in_umbrella_prelude_block() {
    let block = umbrella_prelude_block_canon();

    // Slicer sanity: the captured block contains known existing prelude entries.
    // If this fails, the slicer is broken — fail loudly rather than silently
    // passing an empty slice.
    assert!(
        block.contains("Container") && block.contains("Slider"),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget) (slicer sanity): the sliced \
         `pub mod prelude` block body must contain known existing prelude entries \
         (`Container`, `Slider`) — if this fails the prelude-block slicer is \
         broken, not a real ColorPicker gap"
    );

    // The crux: BOTH ColorPicker tokens must live INSIDE the prelude block — a
    // top-level-only re-export does NOT satisfy this (the slice excludes it).
    assert!(
        block.contains("color_picker"),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget): the umbrella `pub mod \
         prelude` block (crates/openapp/src/lib.rs:1390) must re-forward the \
         `color_picker` free fn via `pub use crate::{{…, color_picker, \
         ColorPicker}};` so `use openapp::prelude::*;` reaches it (gap = absent at \
         base ref b6253acc; a top-level-only re-export CANNOT false-green this \
         sliced assertion)"
    );
    assert!(
        block.contains("ColorPicker"),
        "phase6.3-PickersVisualControls p63-07 (color-picker-widget): the umbrella `pub mod \
         prelude` block must re-forward the `ColorPicker` builder type (sliced — \
         a crate-root re-export does not count)"
    );
}
