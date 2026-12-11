//! Navigation glyph sources (chevrons, arrows, expand/collapse, refresh,
//! undo/redo, history, home).
//!
//! AUTHORING: fill ONLY the string literals in this file. Every glyph obeys
//! the grammar in `crates/openapp-icons/DESIGN.md` — 24x24 viewBox, ink
//! inside 1..23, 2px `stroke="currentColor"` with round caps/joins, no fills
//! except deliberate solid variants, rect corner radius 2, standard
//! metaphors, legible at 16px. Verify your work with the contact sheet:
//! `OPENAPP_ICONS_SHEET_DIR=<dir> cargo test -p openapp-icons --test contact_sheet`.

use crate::OpenIcon;

/// Raw SVG source per navigation glyph (`""` = unauthored placeholder).
pub(crate) fn svg(which: OpenIcon) -> &'static str {
    match which {
        // GLYPH: chevron-up — single wide V pointing up
        OpenIcon::ChevronUp => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 15l6-6 6 6"/></svg>"#
        }
        // GLYPH: chevron-down — single wide V pointing down
        OpenIcon::ChevronDown => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></svg>"#
        }
        // GLYPH: chevron-left — single wide V pointing left
        OpenIcon::ChevronLeft => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 6l-6 6 6 6"/></svg>"#
        }
        // GLYPH: chevron-right — single wide V pointing right
        OpenIcon::ChevronRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>"#
        }
        // GLYPH: chevrons-up — two stacked chevrons pointing up (page-up / to top)
        OpenIcon::ChevronsUp => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 11l5-5 5 5"/><path d="M7 18l5-5 5 5"/></svg>"#
        }
        // GLYPH: chevrons-down — two stacked chevrons pointing down (page-down / to bottom)
        OpenIcon::ChevronsDown => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 6l5 5 5-5"/><path d="M7 13l5 5 5-5"/></svg>"#
        }
        // GLYPH: chevrons-left — two nested chevrons pointing left (to start)
        OpenIcon::ChevronsLeft => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 17l-5-5 5-5"/><path d="M18 17l-5-5 5-5"/></svg>"#
        }
        // GLYPH: chevrons-right — two nested chevrons pointing right (to end)
        OpenIcon::ChevronsRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 7l5 5-5 5"/><path d="M13 7l5 5-5 5"/></svg>"#
        }
        // GLYPH: slash — a single forward stroke, bottom-left to top-right (a
        // path separator; same 24-grid, stroke and caps as the chevrons)
        OpenIcon::Slash => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5L9 19"/></svg>"#
        }
        // GLYPH: arrow-up — vertical shaft with an arrowhead at the top
        OpenIcon::ArrowUp => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="M5 12l7-7 7 7"/></svg>"#
        }
        // GLYPH: arrow-down — vertical shaft with an arrowhead at the bottom
        OpenIcon::ArrowDown => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="M5 12l7 7 7-7"/></svg>"#
        }
        // GLYPH: arrow-left — horizontal shaft with an arrowhead at the left
        OpenIcon::ArrowLeft => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5"/><path d="M12 5l-7 7 7 7"/></svg>"#
        }
        // GLYPH: arrow-right — horizontal shaft with an arrowhead at the right
        OpenIcon::ArrowRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5l7 7-7 7"/></svg>"#
        }
        // GLYPH: arrow-up-right — diagonal shaft to the top-right corner (external link)
        OpenIcon::ArrowUpRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 18L18 6"/><path d="M9 6h9v9"/></svg>"#
        }
        // GLYPH: expand — two diagonal arrows pointing outward from center to opposite corners
        OpenIcon::Expand => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 4h6v6"/><path d="M20 4l-7 7"/><path d="M10 20H4v-6"/><path d="M4 20l7-7"/></svg>"#
        }
        // GLYPH: collapse — two diagonal arrows pointing inward from opposite corners to center
        OpenIcon::Collapse => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 10h-6V4"/><path d="M14 10l6-6"/><path d="M4 14h6v6"/><path d="M10 14l-6 6"/></svg>"#
        }
        // GLYPH: refresh — circular arrow sweeping clockwise with one arrowhead, small gap
        OpenIcon::Refresh => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"#
        }
        // GLYPH: undo — arc sweeping back to the left ending in a left-pointing arrowhead
        OpenIcon::Undo => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/></svg>"#
        }
        // GLYPH: redo — arc sweeping forward to the right ending in a right-pointing arrowhead
        OpenIcon::Redo => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 14l5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/></svg>"#
        }
        // GLYPH: history — clock face (circle + hands) with a counter-clockwise return arrow
        OpenIcon::History => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9c-2.52 0-4.93 1-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/></svg>"#
        }
        // GLYPH: home — house silhouette: pitched roof over walls with a door notch at bottom
        OpenIcon::Home => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 10l8-7 8 7v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z"/><path d="M10 21v-6h4v6"/></svg>"#
        }
        // GLYPH: swap-horizontal — top arrow pointing right over bottom arrow pointing left (exchange / replace)
        OpenIcon::SwapHorizontal => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8h15"/><path d="m16 5 3 3-3 3"/><path d="M20 16H5"/><path d="m8 13-3 3 3 3"/></svg>"#
        }
        other => unreachable!("{other:?} is not a navigation glyph"),
    }
}
