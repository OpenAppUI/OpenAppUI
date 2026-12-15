//! UI-chrome glyph sources (dismiss/confirm, add/remove, ellipses, grips,
//! grid/rows/columns, sidebars/panels/splits, window controls, pin, filter,
//! sorting, hamburger).
//!
//! AUTHORING: fill ONLY the string literals in this file. Every glyph obeys
//! the grammar in `crates/openapp-icons/DESIGN.md` — 24x24 viewBox, ink
//! inside 1..23, 2px `stroke="currentColor"` with round caps/joins, no fills
//! except deliberate solid variants (the ellipsis/grip dots here are solid
//! `fill="currentColor"` circles), rect corner radius 2, standard metaphors,
//! legible at 16px. Verify your work with the contact sheet:
//! `OPENAPP_ICONS_SHEET_DIR=<dir> cargo test -p openapp-icons --test contact_sheet`.

use crate::OpenIcon;

/// Raw SVG source per ui_chrome glyph (`""` = unauthored placeholder).
pub(crate) fn svg(which: OpenIcon) -> &'static str {
    match which {
        // GLYPH: close-x — two diagonal strokes crossing at center (dismiss)
        OpenIcon::CloseX => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l12 12"/><path d="M18 6L6 18"/></svg>"#
        }
        // GLYPH: check — single checkmark tick: short down-stroke into a long up-stroke
        OpenIcon::Check => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12.5l5 5L20 6"/></svg>"#
        }
        // GLYPH: check-double — two checkmark ticks offset horizontally (all done / read)
        OpenIcon::CheckDouble => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12l5 5L17 7"/><path d="M8 16l3 3L22 8"/></svg>"#
        }
        // GLYPH: plus — vertical and horizontal strokes crossing at center (add)
        OpenIcon::Plus => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="M5 12h14"/></svg>"#
        }
        // GLYPH: minus — single horizontal stroke at center (remove)
        OpenIcon::Minus => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"#
        }
        // GLYPH: ellipsis-horizontal — three solid dots in a centered row (more actions)
        OpenIcon::EllipsisHorizontal => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="currentColor"><circle cx="5" cy="12" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="19" cy="12" r="2"/></svg>"#
        }
        // GLYPH: ellipsis-vertical — three solid dots in a centered column (more actions)
        OpenIcon::EllipsisVertical => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="currentColor"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></svg>"#
        }
        // GLYPH: drag-handle — two side-by-side columns of three solid grip dots
        OpenIcon::DragHandle => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="currentColor"><circle cx="9" cy="6" r="1.5"/><circle cx="9" cy="12" r="1.5"/><circle cx="9" cy="18" r="1.5"/><circle cx="15" cy="6" r="1.5"/><circle cx="15" cy="12" r="1.5"/><circle cx="15" cy="18" r="1.5"/></svg>"#
        }
        // GLYPH: grid — four rounded squares in a 2x2 arrangement with a center gutter
        OpenIcon::Grid => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/></svg>"#
        }
        // GLYPH: rows — two stacked full-width rounded bars with a gutter between
        OpenIcon::Rows => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="6" rx="2"/><rect x="3" y="14" width="18" height="6" rx="2"/></svg>"#
        }
        // GLYPH: columns — two side-by-side full-height rounded bars with a gutter between
        OpenIcon::Columns => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="3" width="6" height="18" rx="2"/><rect x="14" y="3" width="6" height="18" rx="2"/></svg>"#
        }
        // GLYPH: sidebar-left — window frame with a vertical divider marking off a left pane
        OpenIcon::SidebarLeft => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M9 3v18"/></svg>"#
        }
        // GLYPH: sidebar-right — window frame with a vertical divider marking off a right pane
        OpenIcon::SidebarRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M15 3v18"/></svg>"#
        }
        // GLYPH: panel-bottom — window frame with a horizontal divider marking off a bottom pane
        OpenIcon::PanelBottom => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 15h18"/></svg>"#
        }
        // GLYPH: split-horizontal — frame split into side-by-side panes by a center vertical divider
        OpenIcon::SplitHorizontal => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M12 3v18"/></svg>"#
        }
        // GLYPH: split-vertical — frame split into stacked panes by a center horizontal divider
        OpenIcon::SplitVertical => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 12h18"/></svg>"#
        }
        // GLYPH: maximize — four outward window-frame corner brackets
        OpenIcon::Maximize => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M16 3h3a2 2 0 0 1 2 2v3"/><path d="M21 16v3a2 2 0 0 1-2 2h-3"/><path d="M3 16v3a2 2 0 0 0 2 2h3"/></svg>"#
        }
        // GLYPH: minimize — four inward window-frame corner brackets
        OpenIcon::Minimize => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3v3a2 2 0 0 1-2 2H3"/><path d="M21 8h-3a2 2 0 0 1-2-2V3"/><path d="M3 16h3a2 2 0 0 1 2 2v3"/><path d="M16 21v-3a2 2 0 0 1 2-2h3"/></svg>"#
        }
        // GLYPH: pin — upright pushpin: capped head, waisted body flaring to a base plate, drop stem
        OpenIcon::Pin => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1z"/></svg>"#
        }
        // GLYPH: filter — funnel: wide top rim narrowing to a short spout
        OpenIcon::Filter => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 4h18l-7 8v8l-4-3v-5L3 4z"/></svg>"#
        }
        // GLYPH: sort-ascending — three left bars growing short-to-long downward, up arrow at right
        OpenIcon::SortAscending => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h5"/><path d="M3 12h8"/><path d="M3 18h11"/><path d="M18 20V4"/><path d="M14 8l4-4 4 4"/></svg>"#
        }
        // GLYPH: sort-descending — three left bars shrinking long-to-short downward, down arrow at right
        OpenIcon::SortDescending => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h11"/><path d="M3 12h8"/><path d="M3 18h5"/><path d="M18 4v16"/><path d="M14 16l4 4 4-4"/></svg>"#
        }
        // GLYPH: menu-hamburger — three full-width horizontal bars evenly spaced
        OpenIcon::MenuHamburger => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h16"/></svg>"#
        }
        other => unreachable!("{other:?} is not a ui_chrome glyph"),
    }
}
