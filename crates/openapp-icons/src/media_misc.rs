//! Media-transport + status/miscellaneous glyph sources (play/pause/stop,
//! record, skip, volume, music note, sun/moon, status circles, transfer,
//! clipboard, editing tools).
//!
//! AUTHORING: fill ONLY the string literals in this file. Every glyph obeys
//! the grammar in `crates/openapp-icons/DESIGN.md` — 24x24 viewBox, ink
//! inside 1..23, 2px `stroke="currentColor"` with round caps/joins, no fills
//! except deliberate solid variants (record here is a solid
//! `fill="currentColor"` dot), rect corner radius 2, standard metaphors,
//! legible at 16px. Optical corrections beat geometric centering — the play
//! triangle sits about 1px right of true center. Verify your work with the
//! contact sheet:
//! `OPENAPP_ICONS_SHEET_DIR=<dir> cargo test -p openapp-icons --test contact_sheet`.

use crate::OpenIcon;

/// Raw SVG source per media_misc glyph (`""` = unauthored placeholder).
pub(crate) fn svg(which: OpenIcon) -> &'static str {
    match which {
        // GLYPH: play — right-pointing triangle, optically shifted ~1px right of center
        OpenIcon::Play => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 5l10 7-10 7z"/></svg>"#
        }
        // GLYPH: pause — two parallel vertical bars centered with a gutter between
        OpenIcon::Pause => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5v14"/><path d="M15 5v14"/></svg>"#
        }
        // GLYPH: stop — single square with radius-2 corners, centered
        OpenIcon::Stop => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>"#
        }
        // GLYPH: record — solid centered circle, fill="currentColor" with no stroke
        OpenIcon::Record => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="currentColor"><circle cx="12" cy="12" r="6.5"/></svg>"#
        }
        // GLYPH: skip-forward — right-pointing triangle against a vertical end-bar at the right
        OpenIcon::SkipForward => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l9 6-9 6z"/><path d="M18 5v14"/></svg>"#
        }
        // GLYPH: skip-back — vertical end-bar at the left against a left-pointing triangle
        OpenIcon::SkipBack => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 5v14"/><path d="M18 6l-9 6 9 6z"/></svg>"#
        }
        // GLYPH: volume — speaker wedge (rect + cone) with one or two sound arcs to the right
        OpenIcon::Volume => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5l-4 4H3v6h4l4 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 5.5a9.5 9.5 0 0 1 0 13"/></svg>"#
        }
        // GLYPH: volume-mute — speaker wedge with a small x replacing the sound arcs
        OpenIcon::VolumeMute => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5l-4 4H3v6h4l4 4z"/><path d="M16 9.5l5 5"/><path d="M21 9.5l-5 5"/></svg>"#
        }
        // GLYPH: sun — center circle with eight short rays at compass points
        OpenIcon::Sun => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 3v2"/><path d="M12 19v2"/><path d="M3 12h2"/><path d="M19 12h2"/><path d="M5.64 5.64l1.41 1.41"/><path d="M16.95 16.95l1.41 1.41"/><path d="M18.36 5.64l-1.41 1.41"/><path d="M7.05 16.95l-1.41 1.41"/></svg>"#
        }
        // GLYPH: moon — crescent: circle with a bite taken from the upper-right
        OpenIcon::Moon => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6.5 6.5 0 0 0 9 9 9 9 0 1 1-9-9z"/></svg>"#
        }
        // GLYPH: info-circle — circle enclosing an i (dot above a short stem)
        OpenIcon::InfoCircle => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 11.5v5"/><circle cx="12" cy="7.5" r="1.25" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: alert-triangle — rounded triangle enclosing an exclamation (stem + dot)
        OpenIcon::AlertTriangle => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.73 18l-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 20h16a2 2 0 0 0 1.73-2z"/><path d="M12 9v4"/><circle cx="12" cy="16.5" r="1.25" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: alert-circle — circle enclosing an exclamation (stem + dot)
        OpenIcon::AlertCircle => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 7.5v5"/><circle cx="12" cy="16.5" r="1.25" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: help-circle — circle enclosing a question mark hook with a dot below
        OpenIcon::HelpCircle => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M9.1 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><circle cx="12" cy="16.5" r="1.25" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: download — down arrow descending into an open tray at the bottom
        OpenIcon::Download => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M12 3v12"/><path d="M7 10l5 5 5-5"/></svg>"#
        }
        // GLYPH: upload — up arrow rising out of an open tray at the bottom
        OpenIcon::Upload => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M12 15V3"/><path d="M7 8l5-5 5 5"/></svg>"#
        }
        // GLYPH: share — up arrow escaping through the open top of a box (macOS share sheet)
        OpenIcon::Share => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 11v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8"/><path d="M12 15V3"/><path d="M8 7l4-4 4 4"/></svg>"#
        }
        // GLYPH: copy — two overlapping rounded rectangles offset diagonally
        OpenIcon::Copy => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2"/><path d="M6 16H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#
        }
        // GLYPH: clipboard — rounded board with a small clip tab centered on the top edge
        OpenIcon::Clipboard => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5h2a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h2"/><rect x="9" y="3" width="6" height="4" rx="1"/></svg>"#
        }
        // GLYPH: scissors — two blades crossing at a pivot with two ring handles below
        OpenIcon::Scissors => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="18" r="3"/><circle cx="18" cy="18" r="3"/><path d="M4 4l11.88 11.88"/><path d="M20 4l-5.52 5.53"/><path d="M12 12l-3.88 3.88"/></svg>"#
        }
        // GLYPH: pencil-edit — diagonal pencil (body + tip) with its point touching a baseline
        OpenIcon::PencilEdit => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 20h12"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z"/></svg>"#
        }
        // GLYPH: palette — painter's palette blob with a thumb hole and three paint dots
        OpenIcon::Palette => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3C7.05 3 3 7.05 3 12s4.05 9 9 9c.83 0 1.48-.67 1.48-1.52 0-.39-.16-.75-.39-1.01-.26-.26-.4-.59-.4-1.01a1.48 1.48 0 0 1 1.5-1.5h1.8c2.75 0 5-2.25 5-5C20.99 6.6 16.95 3 12 3z"/><circle cx="6.2" cy="12" r="1.2" fill="currentColor" stroke="none"/><circle cx="7.8" cy="7.8" r="1.2" fill="currentColor" stroke="none"/><circle cx="13.5" cy="6.3" r="1.2" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: music-note — beamed pair of eighth notes: one polyline draws the
        // left stem up, the rising beam, and the right stem down; the two solid
        // noteheads (the Palette paint-dot precedent — noteheads ARE filled in
        // the metaphor) sit tangent to their stems (7.3+2.2 = 9.5, 17.3+2.2 =
        // 19.5), so the butt-capped stem bottoms terminate hidden inside them.
        OpenIcon::MusicNote => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 17.5V6.5l10-2v11"/><circle cx="7.3" cy="17.5" r="2.2" fill="currentColor" stroke="none"/><circle cx="17.3" cy="15.5" r="2.2" fill="currentColor" stroke="none"/></svg>"#
        }
        // GLYPH: disc — record/CD: outer circle with a small center-hole circle
        OpenIcon::Disc => {
            r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/></svg>"#
        }
        other => unreachable!("{other:?} is not a media_misc glyph"),
    }
}
