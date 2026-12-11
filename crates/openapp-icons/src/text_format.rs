//! Text-formatting glyph sources (alignment, emphasis, lists, indent,
//! headings, quotes, code, links).
//!
//! AUTHORING: fill ONLY the string literals in this file. Every glyph obeys
//! the grammar in `crates/openapp-icons/DESIGN.md` — 24x24 viewBox, ink
//! inside 1..23, 2px `stroke="currentColor"` with round caps/joins, no fills
//! except deliberate solid variants, rect corner radius 2, standard
//! metaphors, legible at 16px. Verify your work with the contact sheet:
//! `OPENAPP_ICONS_SHEET_DIR=<dir> cargo test -p openapp-icons --test contact_sheet`.

use crate::OpenIcon;

/// Raw SVG source per text_format glyph (`""` = unauthored placeholder).
pub(crate) fn svg(which: OpenIcon) -> &'static str {
    match which {
        // GLYPH: align-left — four horizontal text bars flush to the left edge, ragged right
        OpenIcon::AlignLeft => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 10h12"/><path d="M3 14h18"/><path d="M3 18h12"/></svg>"#
        }
        // GLYPH: align-center — four horizontal text bars centered, ragged on both sides
        OpenIcon::AlignCenter => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M6 10h12"/><path d="M3 14h18"/><path d="M6 18h12"/></svg>"#
        }
        // GLYPH: align-right — four horizontal text bars flush to the right edge, ragged left
        OpenIcon::AlignRight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M9 10h12"/><path d="M3 14h18"/><path d="M9 18h12"/></svg>"#
        }
        // GLYPH: align-justify — four full-width horizontal text bars (justified block)
        OpenIcon::AlignJustify => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 10h18"/><path d="M3 14h18"/><path d="M3 18h18"/></svg>"#
        }
        // GLYPH: bold — heavy capital B: doubled stem with two bowl strokes
        OpenIcon::Bold => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 4v16" stroke-linecap="square"/><path d="M7 4h6a4 4 0 0 1 0 8H7"/><path d="M7 12h7a4 4 0 0 1 0 8H7"/></svg>"#
        }
        // GLYPH: italic — slanted capital I: top and bottom serifs joined by a slanted stem
        OpenIcon::Italic => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 4h9"/><path d="M5 20h9"/><path d="M15 4 9 20"/></svg>"#
        }
        // GLYPH: underline — U-shaped arch above a separate baseline rule
        OpenIcon::Underline => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4v6a6 6 0 0 0 12 0V4"/><path d="M4 20h16"/></svg>"#
        }
        // GLYPH: strikethrough — S-like letterform crossed by a full-width horizontal mid-line
        OpenIcon::Strikethrough => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 5H9.5a3.5 3.5 0 0 0 0 7h5a3.5 3.5 0 0 1 0 7H6"/><path d="M4 12h16"/></svg>"#
        }
        // GLYPH: list-bullet — three dots stacked at the left, short text bars to their right
        OpenIcon::ListBullet => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="4.5" cy="6" r="1.5" fill="currentColor" stroke="none"/><circle cx="4.5" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="4.5" cy="18" r="1.5" fill="currentColor" stroke="none"/><path d="M10 6h11"/><path d="M10 12h11"/><path d="M10 18h11"/></svg>"#
        }
        // GLYPH: list-numbered — numbered tick marks (1/2/3 hints) at the left, text bars right
        OpenIcon::ListNumbered => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 5.5 6 4v6"/><path d="M3.5 15a2 2 0 0 1 4-.5c0 1.7-4 2-4 4.5h4.5"/><path d="M11 6h10"/><path d="M11 12h10"/><path d="M11 18h10"/></svg>"#
        }
        // GLYPH: list-checklist — two bare checkmarks at the left, text bars to their right
        OpenIcon::ListChecklist => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6.5l2.5 2.5L10 4.5"/><path d="M3 17.5l2.5 2.5L10 15.5"/><path d="M13 6.5h8"/><path d="M13 17.5h8"/></svg>"#
        }
        // GLYPH: indent-increase — text bars with a right-pointing arrow in the left margin
        OpenIcon::IndentIncrease => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8l4 4-4 4"/><path d="M11 6h10"/><path d="M11 12h10"/><path d="M11 18h10"/></svg>"#
        }
        // GLYPH: indent-decrease — text bars with a left-pointing arrow in the left margin
        OpenIcon::IndentDecrease => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 8l-4 4 4 4"/><path d="M11 6h10"/><path d="M11 12h10"/><path d="M11 18h10"/></svg>"#
        }
        // GLYPH: text-size — large capital A beside a small capital A on a shared baseline
        OpenIcon::TextSize => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 18 9 5l6 13"/><path d="M5.5 13h7"/><path d="M15 18l3.5-8 3.5 8"/><path d="M16.5 15h4"/></svg>"#
        }
        // GLYPH: heading — capital H: two vertical stems joined by a crossbar
        OpenIcon::Heading => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4v16"/><path d="M18 4v16"/><path d="M6 12h12"/></svg>"#
        }
        // GLYPH: quote — double quotation mark: two side-by-side comma-like tails
        OpenIcon::Quote => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 11H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2.7-1.3 4.3-4 5"/><path d="M19 11h-4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2.7-1.3 4.3-4 5"/></svg>"#
        }
        // GLYPH: code — opening and closing angle brackets facing each other
        OpenIcon::Code => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 6l-5 6 5 6"/><path d="M16 6l5 6-5 6"/></svg>"#
        }
        // GLYPH: link — two interlocking chain-link capsules at 45 degrees
        OpenIcon::Link => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>"#
        }
        // GLYPH: unlink — link's two chain capsules pulled apart along the diagonal, break stubs at the gap
        OpenIcon::Unlink => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18.84 12.25l1.72-1.71h-.02a5.004 5.004 0 0 0-.12-7.07 5.006 5.006 0 0 0-6.95 0l-1.72 1.71"/><path d="M5.17 11.75l-1.71 1.71a5.004 5.004 0 0 0 .12 7.07 5.006 5.006 0 0 0 6.95 0l1.71-1.71"/><path d="M8 2v3"/><path d="M2 8h3"/><path d="M16 19v3"/><path d="M19 16h3"/></svg>"#
        }
        // GLYPH: highlight — highlighter pen at 45 degrees, chisel tip swiping a stroke
        OpenIcon::Highlight => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 11-6 6v3h9l3-3"/><path d="m22 12-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4z"/></svg>"#
        }
        // GLYPH: text-search — three shrinking text bars with a magnifier over the lower-right
        OpenIcon::TextSearch => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 6H3"/><path d="M10 12H3"/><path d="M10 18H3"/><circle cx="17" cy="15" r="3"/><path d="m21 19-1.9-1.9"/></svg>"#
        }
        // GLYPH: replace — solid target box below-left, dashed source box upper-right, routing arrow between (find & replace)
        OpenIcon::Replace => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 4a2 2 0 0 1 2-2"/><path d="M20 2a2 2 0 0 1 2 2"/><path d="M22 8a2 2 0 0 1-2 2"/><path d="M16 10a2 2 0 0 1-2-2"/><path d="m3 7 3 3 3-3"/><path d="M6 10V7c0-2.8 2.2-5 5-5"/><rect x="2" y="14" width="8" height="8" rx="2"/></svg>"#
        }
        other => unreachable!("{other:?} is not a text_format glyph"),
    }
}
