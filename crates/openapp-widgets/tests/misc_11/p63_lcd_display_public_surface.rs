//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3
//! Pickers & Visual Controls, entry **lcd-display** (the `LcdDisplay` widget =
//! a self-managing seven-segment / bar numeric readout that renders its value
//! as `fill_rrect` segment bars and reads the live value via a `MaybeSignal`).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-13 (lcd-display) lands
//! the display surface in `crates/openapp-widgets/src/lcd_display.rs` (the
//! `pub struct LcdDisplay` + `pub fn lcd_display(...) -> LcdDisplay` free fn +
//! `pub fn new(...)` ctor) plus BOTH re-export sites: the widgets crate-root
//! `src/lib.rs` (`pub mod lcd_display;` + `pub use lcd_display::`) AND the
//! `openapp` umbrella `pub mod prelude { … }` block in
//! `crates/openapp/src/lib.rs` (which must carry `lcd_display` / `LcdDisplay`),
//! AND the top-level umbrella `pub use openapp_widgets::{…}` block.**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships an LCD-style numeric display. Today there is no such surface:
//!   - there is NO `crates/openapp-widgets/src/lcd_display.rs` module
//!     (`ls crates/openapp-widgets/src/lcd_display.rs` → absent; no
//!     `lcd_display` / `LcdDisplay` symbol anywhere in `openapp-widgets/src`
//!     nor `openapp/src` on this tree — `grep -rni lcd` → empty);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `lcd_display` module nor
//!     any `lcd_display` / `LcdDisplay` re-export. The closest sibling
//!     self-managing-widget re-exports live in the catalog at `src/lib.rs:530`
//!     (`pub use chip::{chip, Chip, ChipGroup, ChipVariant};`) and `:532`
//!     (`pub use segmented_control::{segmented_control, Segment,
//!     SegmentedControl};`) — the free-fn-plus-type re-export pattern this
//!     display is modeled on;
//!   - `crates/openapp/src/lib.rs:879` `pub use openapp_widgets::{ … }` (the
//!     P4.14 top-level block) does NOT carry `lcd_display` / `LcdDisplay`;
//!   - `crates/openapp/src/lib.rs:1390` `pub mod prelude { … }` (the DISTINCT
//!     prelude block, body extracted here by BRACE-MATCHING from
//!     `pub mod prelude {`) has no `lcd_display` / `LcdDisplay` entry either.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must NOT
//! false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface with
//! no symbol to link against yet (the eventual `LcdDisplay` type cannot be named
//! in compiling code until it exists, so naming it here would be a compile error
//! that breaks the whole crate's test build). Direct precedent in THIS crate:
//! `tests/spec_red_p63_font_picker_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`, and
//! `tests/spec_red_p63_datetime_picker_surface.rs` (each reads a not-yet-existing
//! `src/<widget>.rs` as `""` so each assert fails at its genuine source-presence
//! claim). It uses only `std::fs`, so it compiles today with no new API named. A
//! missing target file reads as `""` (NOT `.expect()`-ed) so each failure lands
//! at its genuine source-presence claim.
//!
//! ## Band-aid-immune DUAL-SURFACE pin (the prelude-block extraction)
//!
//! Doctrine rule 9: a new widget's reachability is BOTH crates. A TOP-LEVEL-only
//! umbrella add (`pub use openapp_widgets::{…, lcd_display, LcdDisplay}` at the
//! crate root) must NOT false-green the prelude leg. So the prelude assertion
//! does NOT scan the whole `openapp/src/lib.rs` file — it extracts ONLY the
//! `pub mod prelude { … }` block BODY via brace-matching (from the byte after
//! the `pub mod prelude {` open brace to its matching close brace) and asserts
//! `lcd_display` / `LcdDisplay` appear INSIDE that body. A symbol added only to
//! the top-level `:879` block lives OUTSIDE the prelude braces, so it cannot
//! satisfy the prelude assertion — the prelude half is pinned independently of
//! the crate-root half. AP#18: removing the prelude-block addition re-REDs this
//! assertion even with the top-level add present.
//!
//! This pins the SHAPE so the display's public surface + dual reachability cannot
//! drift; it is NOT a behavior proxy. The BEHAVIORAL half (the display reads its
//! value via `MaybeSignal::get()` in `paint` and `peek()` in `accessibility()`,
//! rendering each lit segment as a `fill_rrect` bar) is authored by the EXECUTION
//! maker once the symbol exists — see card p63-13 (lcd-display). The display is
//! SELF-MANAGING (reads its value `Signal`/`MaybeSignal` in its own
//! layout/paint; `children()` stays empty — NO `dynamic()`/`show` reactive node,
//! because the reactive subtree-swap mechanism is DEAD on the prod mount path
//! per react-gap P0), modeled on the `ChipGroup` / `SegmentedControl`
//! self-managing-container re-export pattern.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **lcd-display** card greens this by landing
//! `crates/openapp-widgets/src/lcd_display.rs` with:
//!   - `pub struct LcdDisplay` — the self-managing display widget;
//!   - `pub fn lcd_display(...) -> LcdDisplay` — the free-fn constructor
//!     (mirroring `pub fn segmented_control(...)` / `pub fn chip(...)`);
//!   - `pub fn new(...)` — the inherent constructor (the `::new(...)` ctor the
//!     P4.24 self-managing widgets expose alongside the free fn);
//! plus `crates/openapp-widgets/src/lib.rs` `pub mod lcd_display;` and the
//! crate-root `pub use lcd_display::{lcd_display, LcdDisplay};` near the `:530`
//! catalog re-export neighborhood; AND the `openapp` umbrella forward —
//! crate-root `pub use openapp_widgets::{…, lcd_display, LcdDisplay}` (`:879`
//! block) AND the prelude entry `pub use crate::{…, lcd_display, LcdDisplay}`
//! INSIDE `pub mod prelude { … }`. Reverting the module, EITHER widgets
//! re-export, OR the prelude entry re-REDs the corresponding assertion below.
//!
//! AxRole note: the display publishes its role from the execution card (the
//! value read via `peek()` in `accessibility()`); this witness pins SHAPE +
//! reachability only.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-13 (lcd-display) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry lcd-display). Sibling shape:
//! `tests/spec_red_p63_font_picker_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`,
//! `tests/spec_red_p63_datetime_picker_surface.rs`.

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
/// This is the load-bearing band-aid-immunity step: a `lcd_display` /
/// `LcdDisplay` symbol added ONLY to the top-level `pub use openapp_widgets::{…}`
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

/// Comment-stripped + normalized `crates/openapp-widgets/src/lcd_display.rs`
/// (empty until it exists).
fn lcd_display_src_code() -> String {
    normalize_ws(&strip_comments(&read_ws_src(
        "crates/openapp-widgets/src/lcd_display.rs",
    )))
}

/// Comment-stripped + normalized widgets-crate `src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_ws_src(
        "crates/openapp-widgets/src/lib.rs",
    )))
}

/// Comment-stripped + normalized `openapp` umbrella `src/lib.rs` (whole file —
/// used to pin the TOP-LEVEL `pub use openapp_widgets::{…}` re-export leg).
fn umbrella_lib_code() -> String {
    normalize_ws(&strip_comments(&read_ws_src("crates/openapp/src/lib.rs")))
}

/// Comment-stripped + normalized BODY of the `openapp` umbrella
/// `pub mod prelude { … }` block (brace-matched extraction). Empty if the block
/// is absent. A top-level-only umbrella add is OUTSIDE this body and cannot
/// false-green the prelude assertion.
fn umbrella_prelude_body_code() -> String {
    let stripped = strip_comments(&read_ws_src("crates/openapp/src/lib.rs"));
    normalize_ws(&extract_prelude_body(&stripped))
}

// SPEC-RED (a-1): the `lcd_display(...)` free-fn constructor exists.
#[test]
fn lcd_display_free_fn_is_declared_per_phase6_3() {
    let src = lcd_display_src_code();
    assert!(
        src.contains("pub fn lcd_display("),
        "phase6.3 p63-13 (lcd-display) requires a `lcd_display(...) -> LcdDisplay` free-fn constructor in \
         `crates/openapp-widgets/src/lcd_display.rs` (mirroring `pub fn segmented_control(...)` / \
         `pub fn chip(...)`). Absent today (checked comment-stripped). Land card p63-13 (lcd-display)."
    );
}

// SPEC-RED (a-2): the `LcdDisplay` widget struct exists.
#[test]
fn lcd_display_struct_is_declared_per_phase6_3() {
    let src = lcd_display_src_code();
    assert!(
        src.contains("pub struct LcdDisplay"),
        "phase6.3 p63-13 (lcd-display) requires a `pub struct LcdDisplay` self-managing display widget in \
         `crates/openapp-widgets/src/lcd_display.rs` (reads its value `MaybeSignal` in its own \
         layout/paint; renders each lit segment as a `fill_rrect` bar; value read via \
         `MaybeSignal::get()` in paint and `peek()` in accessibility()). Absent today (checked \
         comment-stripped). Land card p63-13 (lcd-display)."
    );
}

// SPEC-RED (a-3): the `new(...)` inherent constructor exists.
#[test]
fn lcd_display_new_ctor_is_declared_per_phase6_3() {
    let src = lcd_display_src_code();
    assert!(
        src.contains("pub fn new("),
        "phase6.3 p63-13 (lcd-display) requires a `LcdDisplay::new(...)` inherent constructor in \
         `src/lcd_display.rs` (the `::new(...)` ctor the P4.24 self-managing widgets expose \
         alongside the free fn). No `pub fn new(` found today (checked comment-stripped). \
         Land card p63-13 (lcd-display)."
    );
}

// SPEC-RED (b): widgets `src/lib.rs` declares the module + re-exports the surface.
#[test]
fn widgets_lib_reexports_lcd_display_per_catalog_precedent() {
    let src = widgets_lib_code();
    let has_mod = src.contains("pub mod lcd_display");
    let reexports = src.contains("pub use lcd_display::");
    assert!(
        has_mod && reexports,
        "phase6.3 p63-13 (lcd-display) requires `crates/openapp-widgets/src/lib.rs` to `pub mod \
         lcd_display;` and `pub use lcd_display::{{lcd_display, LcdDisplay}};` near the catalog \
         re-export neighborhood (`pub use chip::{{...}};` lib.rs:530 / \
         `pub use segmented_control::{{...}};` lib.rs:532). \
         Today: pub-mod-lcd_display={has_mod}, reexports={reexports} (checked comment-stripped). \
         Land card p63-13 (lcd-display)."
    );
}

// SPEC-RED (c): the `openapp` umbrella TOP-LEVEL `pub use openapp_widgets::{…}`
// block carries `lcd_display` + `LcdDisplay` (whole-file scan — the crate-root
// reachability leg).
#[test]
fn umbrella_top_level_reexports_lcd_display_surface() {
    let src = umbrella_lib_code();
    // Pin the openapp_widgets forward presence AND both symbols at the crate
    // root. (The whole-file scan is the broad top-level leg; the prelude leg
    // below is the brace-matched, band-aid-immune half.)
    let has_forward = src.contains("pub use openapp_widgets::");
    let has_free_fn = src.contains("lcd_display");
    let has_type = src.contains("LcdDisplay");
    assert!(
        has_forward && has_free_fn && has_type,
        "phase6.3 p63-13 (lcd-display) requires the `openapp` umbrella crate root \
         (crates/openapp/src/lib.rs:879 `pub use openapp_widgets::{{…}}` block) to forward both \
         `lcd_display` and `LcdDisplay`. Today (comment-stripped, whole-file): \
         openapp_widgets-forward={has_forward}, lcd_display={has_free_fn}, LcdDisplay={has_type}. \
         Land card p63-13 (lcd-display)."
    );
}

// SPEC-RED (d): the `openapp` umbrella `pub mod prelude { … }` BODY carries
// `lcd_display` + `LcdDisplay` (brace-matched extraction — a top-level-only add
// cannot false-green this; AP#18: removing the prelude add re-REDs even with the
// top-level add present).
#[test]
fn umbrella_prelude_block_carries_lcd_display_surface() {
    let body = umbrella_prelude_body_code();
    let has_free_fn = body.contains("lcd_display");
    let has_type = body.contains("LcdDisplay");
    assert!(
        has_free_fn && has_type,
        "phase6.3 p63-13 (lcd-display) requires the `openapp` umbrella `pub mod prelude {{ … }}` block \
         (crates/openapp/src/lib.rs:1390 — body extracted here by BRACE-MATCHING) to carry both \
         `lcd_display` and `LcdDisplay`, so `use openapp::prelude::*;` reaches the display (Doctrine \
         rule 9: reachability is BOTH crates). A TOP-LEVEL-only umbrella add (the `:879` \
         `pub use openapp_widgets::{{…}}` block) is OUTSIDE the prelude braces and cannot satisfy \
         this. Today (inside the prelude body, comment-stripped): lcd_display={has_free_fn}, \
         LcdDisplay={has_type}. Land card p63-13 (lcd-display)."
    );
}
