//! **G67 — narrow public seam so a peer `Popup<W>` can side-open from a
//! hovered menu row (AP#15 source-presence diagnostic).**
//!
//! `MenuItem`'s rustdoc REFUSES a custom-widget variant by design and names
//! this exact use case (the "Insert ▸ Table" cell-grid sizer), prescribing
//! `openapp_widget::Popup<W>` anchored as a PEER of the menus. The refusal
//! stands. What was missing is that the two primitives the peer popup needs
//! — the hovered/highlighted row and a row's anchor rect — already existed
//! INTERNALLY (`menu_widget.rs` `highlighted` signal + `row_top` geometry)
//! but were unreachable from outside the crate.
//!
//! Card F5 exposes them minimally + reactively:
//!   - `Menu::cursor_signal()` — the reactive hovered/highlighted-row
//!     read surface (Signal-based; NO on_hover callback). Card `w6-05b1`
//!     (F3): was `Menu::highlighted_signal()` — renamed for the cursor it
//!     reads.
//!   - `Menu::row_anchor_region(idx)` — a row's band in the WINDOW-LOCAL
//!     coordinate space `PopupAnchor::AtPoint` consumes, built on the
//!     accumulated (post-F3 non-uniform) `row_top` geometry.
//!   - the `MenuItem` :140-175 rustdoc gains the sanctioned side-open
//!     pattern (the custom-variant refusal is UNCHANGED).
//!
//! AP#15 house idiom: a diagnostic that lands un-`#[ignore]`'d, FAILS on
//! disk before the fix (the symbols/doc are absent), and GREENS when the
//! seam lands. References no crate symbols, so it always COMPILES.
//! Greens when card F5 lands.

#![forbid(unsafe_code)]

use std::fs::read_to_string;

/// Read a workspace source file relative to THIS crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Drop full-line `//`-comments (so a doc-comment mentioning a signature
/// cannot false-green a source-presence check) and collapse all runs of
/// whitespace to single spaces.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Card `w6-05b1` RE-POINT (F3 rename, not a weakening): the read surface is
// `cursor_signal` — the menu's one cursor, which the pointer and the keys both
// move.
#[test]
fn menu_exposes_cursor_signal_read_surface() {
    let norm = normalize_code(&read_src("src/menu_widget.rs"));
    assert!(
        norm.contains("pub fn cursor_signal(&self) -> ReadSignal<Option<usize>>"),
        "G67/F5: `Menu` must expose the reactive hovered/highlighted-row \
         read surface `pub fn cursor_signal(&self) -> \
         ReadSignal<Option<usize>>` (Signal-based, no on_hover callback) so a \
         peer Popup<W> can side-open when a named row is hovered. Not found."
    );
}

#[test]
fn menu_exposes_local_row_geometry_and_owner_region() {
    let norm = normalize_code(&read_src("src/menu_widget.rs"));
    assert!(
        norm.contains("pub fn row_anchor_rect(&self, idx: usize) -> Option<SpaceRect<Local>>")
            && norm.contains("pub fn row_anchor_region(&self, idx: usize) -> Option<openapp_widget::PopupRegion>"),
        "G67/F5: `Menu` must expose `pub fn row_anchor_rect(&self, idx: \
         usize) -> Option<SpaceRect<Local>>` returning genuine owner-local geometry. Not found."
    );
}

#[test]
fn menu_item_rustdoc_documents_the_sanctioned_side_open_seam() {
    // The refusal block still stands (custom-variant still declined) AND
    // now names the two accessors an app wires its own Popup<W> to.
    let src = read_src("../openapp-platform-services/src/menu.rs");
    assert!(
        super::source_documentation::documentation_contains(
            &src,
            "No custom-widget variant (by design)"
        ),
        "G67/F5: the by-design custom-variant refusal must REMAIN in the \
         MenuItem rustdoc (the seam does not add a widget variant)."
    );
    assert!(
        super::source_documentation::documentation_contains(&src, "Menu::cursor_signal")
            && super::source_documentation::documentation_contains(&src, "Menu::row_anchor_region"),
        "G67/F5: the MenuItem :140-175 rustdoc must name the sanctioned \
         side-open seam — `Menu::cursor_signal` (hovered-row read \
         surface) + `Menu::row_anchor_region` (the row anchor) — so a reader \
         steered to Popup<W> knows how to attach it to a hovered row."
    );
}
