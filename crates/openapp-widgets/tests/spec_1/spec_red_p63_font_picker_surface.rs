//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3
//! Pickers & Visual Controls, entry **font-picker** (the `FontPicker` widget =
//! a self-managing popup picker that lets the user choose a font family/style
//! and writes the choice back, modeled on the `Combobox` overlay idiom).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-10 (font-picker-widget) lands
//! the picker surface in `crates/openapp-widgets/src/font_picker.rs` (the
//! `pub struct FontPicker` + `pub fn font_picker(...) -> FontPicker` free fn +
//! `pub fn new(...)` ctor + `pub fn on_change(...)` builder) plus BOTH
//! re-export sites: the widgets crate-root `src/lib.rs`
//! (`pub mod font_picker;` + `pub use font_picker::`) AND the `openapp`
//! umbrella `pub mod prelude { … }` block in `crates/openapp/src/lib.rs`
//! (which must carry `font_picker` / `FontPicker`).**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a font picker. Today there is no such surface:
//!   - there is NO `crates/openapp-widgets/src/font_picker.rs` module
//!     (`ls crates/openapp-widgets/src/font_picker.rs` → absent; no
//!     `font_picker` / `FontPicker` symbol anywhere in `openapp-widgets/src`
//!     nor `openapp/src` on this tree — `grep -rn` → empty);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `font_picker` module nor
//!     any `font_picker` / `FontPicker` re-export. The closest sibling picker
//!     re-exports live in the picker neighborhood at `src/lib.rs:530`
//!     (`pub use chip::{chip, Chip, ChipGroup, ChipVariant};`) and `:532`
//!     (`pub use segmented_control::{segmented_control, Segment,
//!     SegmentedControl};`) — the self-managing-container patterns this picker
//!     is modeled on;
//!   - `crates/openapp/src/lib.rs:879` `pub use openapp_widgets::{ chip,
//!     number_field, segmented_control, … }` (the P4.14 top-level block) does
//!     NOT carry `font_picker` / `FontPicker`;
//!   - `crates/openapp/src/lib.rs:1390` `pub mod prelude { … }` (the DISTINCT
//!     prelude block, body extracted here by BRACE-MATCHING from
//!     `pub mod prelude {`) has no `font_picker` / `FontPicker` entry either.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must NOT
//! false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface with
//! no symbol to link against yet. Direct precedent in THIS crate:
//! `tests/spec_red_p61_icon_widget_surface.rs` and
//! `tests/spec_red_p63_datetime_picker_surface.rs` (each reads a not-yet-existing
//! `src/<widget>.rs` as `""` so each assert fails at its genuine source-presence
//! claim). It uses only `std::fs`, so it compiles today with no new API named. A
//! missing target file reads as `""` (NOT `.expect()`-ed) so each failure lands
//! at its genuine source-presence claim.
//!
//! ## Band-aid-immune DUAL-SURFACE pin (the prelude-block extraction)
//!
//! Doctrine rule 9: a new widget's reachability is BOTH crates. A TOP-LEVEL-only
//! umbrella add (`pub use openapp_widgets::{…, font_picker, FontPicker}` at the
//! crate root) must NOT false-green the prelude leg. So the prelude assertion
//! does NOT scan the whole `openapp/src/lib.rs` file — it extracts ONLY the
//! `pub mod prelude { … }` block BODY via brace-matching (from the byte after
//! the `pub mod prelude {` open brace to its matching close brace) and asserts
//! `font_picker` / `FontPicker` appear INSIDE that body. A symbol added only to
//! the top-level `:879` block lives OUTSIDE the prelude braces, so it cannot
//! satisfy this assertion — the prelude half is pinned independently of the
//! crate-root half (mirrors the two-fn split in
//! `crates/openapp/tests/misc_5/seam_p63_datetime_picker_umbrella_surface.rs`, here
//! collapsed into one source-presence file via brace-matched extraction).
//!
//! This pins the SHAPE so the picker's public surface + dual reachability cannot
//! drift; it is NOT a behavior proxy. The BEHAVIORAL half (the picker reads/writes
//! its selection through a `Signal`, opens its family list via the live
//! `ctx.mount_popup` overlay path — the `Combobox` idiom — and fires
//! `on_change` when a family is chosen) is authored by the EXECUTION maker once
//! the symbol exists — see card p63-10 (font-picker-widget). The picker is SELF-MANAGING
//! (reads its state `Signal` in its own layout/paint, uses the live
//! `ctx.mount_popup` overlay path for its popup; `children()` stays empty — NO
//! `dynamic()`/`show` reactive node, because the reactive subtree-swap mechanism
//! is DEAD on the prod mount path per react-gap P0), modeled on `Combobox`
//! (`crates/openapp-widget`/`-widgets` combobox idiom) and the `ChipGroup` /
//! `SegmentedControl` self-managing containers.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **font-picker** card greens this by landing
//! `crates/openapp-widgets/src/font_picker.rs` with:
//!   - `pub struct FontPicker` — the self-managing picker widget;
//!   - `pub fn font_picker(...) -> FontPicker` — the free-fn constructor
//!     (mirroring `pub fn segmented_control(...)` / `pub fn chip(...)`);
//!   - `pub fn new(...)` — the inherent constructor (the `::new(...)` ctor the
//!     P4.24 self-managing widgets expose alongside the free fn);
//!   - `pub fn on_change(...)` — the builder registering the change callback
//!     fired when a family/style is chosen and written back;
//! plus `crates/openapp-widgets/src/lib.rs` `pub mod font_picker;` and the
//! crate-root `pub use font_picker::{font_picker, FontPicker};` near the `:530`
//! picker re-export neighborhood; AND the `openapp` umbrella forward —
//! crate-root `pub use openapp_widgets::{…, font_picker, FontPicker}` (`:879`
//! block) AND the prelude entry `pub use crate::{…, font_picker, FontPicker}`
//! INSIDE `pub mod prelude { … }`. Reverting the module, EITHER widgets
//! re-export, OR the prelude entry re-REDs the corresponding assertion below.
//!
//! AxRole note: the picker publishes its role (the `Combobox` precedent) from
//! the execution card; this witness pins SHAPE + reachability only.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-10 (font-picker-widget) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry font-picker). Sibling shape:
//! `tests/spec_red_p63_datetime_picker_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found. Needed because this single witness reads
/// source in TWO crates (`openapp-widgets` and the `openapp` umbrella).
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Read a workspace-relative source file, returning the empty string if it does
/// not exist yet (the greenfield case — a missing file IS the absence the gap
/// asserts; NOT `.expect()`-ed so each failure lands at its source-presence claim).
fn read_ws_src(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_default()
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

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract the BODY of the `pub mod prelude { … }` block from already
/// comment-stripped source, by BRACE-MATCHING from the `pub mod prelude {`
/// open brace to its matching close brace. Returns `""` if the block is absent.
///
/// This is the load-bearing band-aid-immunity step: a `font_picker` /
/// `FontPicker` symbol added ONLY to the top-level `pub use openapp_widgets::{…}`
/// crate-root block lives OUTSIDE these braces, so scanning the BODY (not the
/// whole file) cannot be false-greened by a top-level-only add.
fn extract_prelude_body(stripped: &str) -> String {
    let Some(decl) = stripped.find("pub mod prelude") else {
        return String::new();
    };
    // Find the opening brace that starts the module body.
    let Some(open_rel) = stripped[decl..].find('{') else {
        return String::new();
    };
    let open = decl + open_rel;
    let bytes = stripped.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // body is (open+1 .. i), exclusive of the braces themselves.
                    return stripped[open + 1..i].to_string();
                }
            }
            _ => {}
        }
        i += 1;
    }
    String::new()
}

/// Comment-stripped + normalized `crates/openapp-widgets/src/font_picker.rs`
/// (empty until it exists).
fn font_picker_src_code() -> String {
    normalize_ws(&strip_comments(&read_ws_src(
        "crates/openapp-widgets/src/font_picker.rs",
    )))
}

/// Comment-stripped + normalized widgets-crate `src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_ws_src(
        "crates/openapp-widgets/src/lib.rs",
    )))
}

/// Comment-stripped + normalized BODY of the `openapp` umbrella
/// `pub mod prelude { … }` block (brace-matched extraction). Empty if the block
/// is absent. A top-level-only umbrella add is OUTSIDE this body and cannot
/// false-green the prelude assertion.
fn umbrella_prelude_body_code() -> String {
    let stripped = strip_comments(&read_ws_src("crates/openapp/src/lib.rs"));
    normalize_ws(&extract_prelude_body(&stripped))
}

// SPEC-RED (a-1): the `font_picker(...)` free-fn constructor exists.
#[test]
fn font_picker_free_fn_is_declared_per_phase6_3() {
    let src = font_picker_src_code();
    assert!(
        src.contains("pub fn font_picker("),
        "phase6.3 p63-10 (font-picker-widget) requires a `font_picker(...) -> FontPicker` free-fn constructor in \
         `crates/openapp-widgets/src/font_picker.rs` (mirroring `pub fn segmented_control(...)` / \
         `pub fn chip(...)`). Absent today (checked comment-stripped). Land card p63-10 (font-picker-widget)."
    );
}

// SPEC-RED (a-2): the `FontPicker` widget struct exists.
#[test]
fn font_picker_struct_is_declared_per_phase6_3() {
    let src = font_picker_src_code();
    assert!(
        src.contains("pub struct FontPicker"),
        "phase6.3 p63-10 (font-picker-widget) requires a `pub struct FontPicker` self-managing picker widget in \
         `crates/openapp-widgets/src/font_picker.rs` (reads its selection `Signal` in its own \
         layout/paint, opens its family list via the live `ctx.mount_popup` overlay path — the \
         Combobox idiom). Absent today (checked comment-stripped). Land card p63-10 (font-picker-widget)."
    );
}

// SPEC-RED (a-3): the `new(...)` inherent constructor exists.
#[test]
fn font_picker_new_ctor_is_declared_per_phase6_3() {
    let src = font_picker_src_code();
    assert!(
        src.contains("pub fn new("),
        "phase6.3 p63-10 (font-picker-widget) requires a `FontPicker::new(...)` inherent constructor in \
         `src/font_picker.rs` (the `::new(...)` ctor the P4.24 self-managing widgets expose \
         alongside the free fn). No `pub fn new(` found today (checked comment-stripped). \
         Land card p63-10 (font-picker-widget)."
    );
}

// SPEC (a-4), INVERTED by owner ruling #1 (audit 2026-09, A6-15): NO
// `on_change(...)` builder — the chosen family is written back through the
// caller-owned selection `Signal<String>`, which IS the change channel.
#[test]
fn font_picker_has_no_on_change_builder_per_owner_ruling_1() {
    let src = font_picker_src_code();
    assert!(
        !src.contains("pub fn on_change("),
        "owner ruling #1: `FontPicker` must NOT expose an `on_change(...)` callback \
         builder — the chosen family is written to the caller-owned `Signal<String>` \
         (observe it with an `effect`). A resurrected builder re-REDs this."
    );
}

// SPEC-RED (b): widgets `src/lib.rs` declares the module + re-exports the surface.
#[test]
fn widgets_lib_reexports_font_picker_per_picker_neighborhood_precedent() {
    let src = widgets_lib_code();
    let has_mod = src.contains("pub mod font_picker");
    let reexports = src.contains("pub use font_picker::");
    assert!(
        has_mod && reexports,
        "phase6.3 p63-10 (font-picker-widget) requires `crates/openapp-widgets/src/lib.rs` to `pub mod \
         font_picker;` and `pub use font_picker::{{font_picker, FontPicker}};` near the picker \
         re-export neighborhood (`pub use chip::{{...}};` lib.rs:530 / \
         `pub use segmented_control::{{...}};` lib.rs:532). \
         Today: pub-mod-font_picker={has_mod}, reexports={reexports} (checked comment-stripped). \
         Land card p63-10 (font-picker-widget)."
    );
}

// SPEC-RED (c): the `openapp` umbrella `pub mod prelude { … }` BODY carries
// `font_picker` + `FontPicker` (brace-matched extraction — a top-level-only add
// cannot false-green this).
#[test]
fn umbrella_prelude_block_carries_font_picker_surface() {
    let body = umbrella_prelude_body_code();
    let has_free_fn = body.contains("font_picker");
    let has_type = body.contains("FontPicker");
    assert!(
        has_free_fn && has_type,
        "phase6.3 p63-10 (font-picker-widget) requires the `openapp` umbrella `pub mod prelude {{ … }}` block \
         (crates/openapp/src/lib.rs:1390 — body extracted here by BRACE-MATCHING) to carry both \
         `font_picker` and `FontPicker`, so `use openapp::prelude::*;` reaches the picker (Doctrine \
         rule 9: reachability is BOTH crates). A TOP-LEVEL-only umbrella add (the `:879` \
         `pub use openapp_widgets::{{…}}` block) is OUTSIDE the prelude braces and cannot satisfy \
         this. Today (inside the prelude body, comment-stripped): font_picker={has_free_fn}, \
         FontPicker={has_type}. Land card p63-10 (font-picker-widget)."
    );
}
