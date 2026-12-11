//! **CARD B7 (GAPS G84) — the `MenuButton` app-facing side-open + part surface
//! (AP#15 source-presence diagnostic).**
//!
//! G67 exposed `Menu::cursor_signal` + `Menu::row_anchor_rect`, but a
//! `MenuButton` builds its `Menu` privately and never hands it back, so those
//! accessors were reachable only via `Runtime::arena()` + downcast — dead public
//! API for the trigger's consumers. B7 closes that with ONE reactive,
//! button-owned surface plus pass-through part builders:
//!
//!   - `MenuButton::highlighted_row_anchor_signal(&self) -> ReadSignal<Option<(usize, openapp_widget::PopupRegion)>>`
//!     — which dropdown row is hot + its window-local band, stable across the
//!     per-open menu rebuild; the app anchors its own peer `Popup<W>` off it.
//!   - `MenuButton::menu_panel_style` / `menu_row_style` /
//!     `menu_row_highlighted_style` / `menu_separator_style` — the B6 part
//!     builders (typed by KIND) threaded into the privately-built dropdown.
//!   - the geometry SSOT is shared: `Menu::row_anchor_rect` and the bridge both
//!     resolve through the `menu_row_anchor` free fn (no second geometry).
//!
//! AP#15 house idiom: a diagnostic that lands un-`#[ignore]`'d, FAILS on disk
//! before the fix (the symbols are absent), GREENS when the surface lands.
//! References no crate symbols, so it always COMPILES.

#![forbid(unsafe_code)]

use std::fs::read_to_string;

fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Drop full-line `//`-comments and collapse whitespace so a doc-comment
/// mentioning a signature cannot false-green a source-presence check.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn menu_button_exposes_highlighted_row_anchor_surface() {
    let norm = normalize_code(&read_src("src/menu_button.rs"));
    assert!(
        squash(&norm).contains(&squash("pub fn highlighted_row_anchor_signal(&self) -> ReadSignal<Option<(usize, openapp_widget::PopupRegion)>>")),
        "B7/G84: `MenuButton` must expose the reactive side-open surface \
         `pub fn highlighted_row_anchor_signal(&self) -> ReadSignal<Option<(usize, openapp_widget::PopupRegion)>>` \
         so an app anchors its own peer Popup<W> to a hovered dropdown row \
         without reaching the private Menu via arena+downcast. Not found."
    );
}

#[test]
fn menu_button_exposes_the_four_menu_part_builders() {
    let norm = normalize_code(&read_src("src/menu_button.rs"));
    for (sig, kind) in [
        (
            "pub fn menu_panel_style(mut self, style: SurfaceStyle) -> Self",
            "panel SURFACE",
        ),
        (
            "pub fn menu_row_style(mut self, style: InkSurfaceStyle) -> Self",
            "resting row INK SURFACE",
        ),
        (
            "pub fn menu_row_highlighted_style(mut self, style: openapp_widget::InkStateStyle) -> Self",
            "highlighted row INK STATE",
        ),
        (
            "pub fn menu_separator_style(mut self, style: HairlineStyle) -> Self",
            "separator HAIRLINE",
        ),
    ] {
        assert!(
            norm.contains(sig),
            "B7/G84: `MenuButton` must thread the B6 {kind} part builder \
             (`{sig}`) into its privately-built dropdown. Not found."
        );
    }
}

#[test]
fn row_anchor_geometry_is_a_shared_ssot_free_fn() {
    // The public `Menu::row_anchor_rect` and the MenuButton anchor bridge must
    // resolve a row's band through ONE geometry function — not two copies that
    // can drift. The free fn's presence + `row_anchor_rect` delegating to it is
    // the SSOT contract.
    let norm = normalize_code(&read_src("src/menu_widget.rs"));
    assert!(
        squash(&norm).contains(&squash("fn menu_row_anchor<S>( items: &[MenuItem], pb: SpaceRect<S>, row_pitch: f32, idx: usize, insets: openapp_geo::ContentInsets, ) -> Option<SpaceRect<S>>")),
        "B7/G84: the row-anchor geometry must be a shared free fn \
         `menu_row_anchor<S>(..., SpaceRect<S>, ...) -> Option<SpaceRect<S>>` (the SSOT both `Menu::row_anchor_rect` and the \
         MenuButton bridge resolve through). Not found."
    );
    assert!(
        squash(&norm).contains(&squash("menu_row_anchor(&self.items, self.layout_bounds.local()?, self.row_pitch.get(), idx, self.panel_insets())"))
            && squash(&norm).contains(&squash("menu_row_anchor(&items, bounds, row_pitch.get(), idx,"))
            && squash(&norm).contains(&squash("pub(crate) fn anchor_geometry_handles")),
        "B7/G84: `Menu` must expose `anchor_geometry_handles` (the live owner geometry \
         the bridge reads off a moved menu). Not found."
    );
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
