//! ===========================================================================
//! **The editors' palettes and the modal scrim are ROLES (card `w3-04`).**
//! ===========================================================================
//!
//! `CodeAreaTheme` / `RichDocAreaTheme` are the two editors' RESOLVED paint
//! palettes — pure return types of `defaults::code_area` /
//! `defaults::rich_doc_area` since card B1. No app sets one, and they carry no
//! syntax colours (syntax colour is per span, from the app's highlighter). So
//! nothing in them is app data: every field is a role, or a `defaults` helper
//! over the roles, and a brand, a `with_theme` scope and increase-contrast
//! reach both editors exactly the way they reach TextField / TextArea /
//! RichTextArea, which read `surface` + `on_background` already.
//!
//! Pinned field by field under two brands whose every role differs, in both
//! modes: a `_LIGHT` / `_DARK` constant is identical under both brands and
//! fails here, whatever its value. The expectation is always COMPUTED from the
//! role or the helper — never a literal — so a retune moves it too.
//!
//! Not pinned here: `selection` (w3-03's `selection` role) and RichDocArea's
//! `block_outline` (the accent, pinned by the `g88_*` witnesses).
//!
//! The second arm holds the modal SCRIM to one token: a `ModalDialog` and the
//! `CommandPalette` dimmed the window with two different palette constants.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use openapp_paint::Color;
use openapp_style::{defaults, CodeAreaTheme, RichDocAreaTheme, Theme};

use crate::style_support::roster::{brand_a, brand_b, with_mode_flipped};
use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

fn code(t: &Theme) -> CodeAreaTheme {
    defaults::code_area(t)
}

fn doc(t: &Theme) -> RichDocAreaTheme {
    defaults::rich_doc_area(t)
}

/// Two brands (every role pairwise distinct), each in both modes.
fn themes() -> Vec<(&'static str, Theme)> {
    let (a, b) = (brand_a(), brand_b());
    vec![
        ("brand A", a.clone()),
        ("brand B", b.clone()),
        ("brand A, mode flipped", with_mode_flipped(&a)),
        ("brand B, mode flipped", with_mode_flipped(&b)),
    ]
}

fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", c.r(), c.g(), c.b(), c.a())
}

fn check(out: &mut Vec<String>, theme: &str, field: &str, got: Color, want: Color, what: &str) {
    if got != want {
        out.push(format!(
            "{field} under {theme}: {} — expected {what} = {}",
            hex(got),
            hex(want)
        ));
    }
}

#[test]
fn every_editor_palette_field_is_a_role() {
    let mut out = Vec::new();
    let mut bands = Vec::new();
    for (name, t) in themes() {
        let c = code(&t);
        check(
            &mut out,
            name,
            "CodeArea.background",
            c.background,
            t.surface,
            "`surface`",
        );
        check(
            &mut out,
            name,
            "CodeArea.foreground",
            c.foreground,
            t.on_background,
            "`on_background`",
        );
        check(
            &mut out,
            name,
            "CodeArea.caret",
            c.caret,
            c.foreground,
            "the text ink",
        );
        check(
            &mut out,
            name,
            "CodeArea.gutter_background",
            c.gutter_background,
            t.background,
            "`background`",
        );
        check(
            &mut out,
            name,
            "CodeArea.gutter_foreground",
            c.gutter_foreground,
            t.on_background_muted,
            "`on_background_muted`",
        );
        // w5-14c: `CodeArea.scrollbar_track` / `scrollbar_thumb` retired — the
        // bar's ink is the runtime's stock box, whose role reads are pinned by
        // openapp-widget `scrollbar.rs` `the_stock_boxes_read_the_scroll_roles`.
        check(
            &mut out,
            name,
            "CodeArea.find_highlight",
            c.find_highlight,
            t.warning.with_alpha(c.find_highlight.a()),
            "`warning` (at the band's alpha)",
        );

        let d = doc(&t);
        check(
            &mut out,
            name,
            "RichDocArea.background",
            d.background,
            t.surface,
            "`surface`",
        );
        check(
            &mut out,
            name,
            "RichDocArea.foreground",
            d.foreground,
            t.on_background,
            "`on_background`",
        );
        check(
            &mut out,
            name,
            "RichDocArea.caret",
            d.caret,
            d.foreground,
            "the text ink",
        );
        check(
            &mut out,
            name,
            "RichDocArea.rule",
            d.rule,
            defaults::rule(&t),
            "`defaults::rule`",
        );
        check(
            &mut out,
            name,
            "RichDocArea.table_rule",
            d.table_rule,
            defaults::rule(&t),
            "`defaults::rule`",
        );
        check(
            &mut out,
            name,
            "RichDocArea.embed_placeholder",
            d.embed_placeholder,
            defaults::neutral_fill(&t),
            "`defaults::neutral_fill`",
        );
        // w5-14c: `RichDocArea.scrollbar_track` / `scrollbar_thumb` retired — the
        // bar's ink is the runtime's stock box, whose role reads are pinned by
        // openapp-widget `scrollbar.rs` `the_stock_boxes_read_the_scroll_roles`.
        check(
            &mut out,
            name,
            "RichDocArea.find_highlight",
            d.find_highlight,
            c.find_highlight,
            "CodeArea's find band (one band for both editors)",
        );
        bands.push(c.find_highlight.a());
    }
    // ONE alpha for the find band: a per-mode alpha is a mode switch again.
    bands.dedup();
    if bands.len() != 1 {
        out.push(format!(
            "the find band's alpha differs between themes ({bands:02X?}) — one alpha, the hue is the role"
        ));
    }
    assert!(
        out.is_empty(),
        "{} editor palette field(s) are not their role — CodeArea / RichDocArea paint a \
         colour no brand, scope or accessibility adaptation reaches:\n  {}",
        out.len(),
        out.join("\n  ")
    );
}

/// A production line that reads a SCRIM constant out of the palette.
fn reads_a_palette_scrim(code: &str) -> bool {
    code.match_indices("palette::").any(|(i, m)| {
        let ident: String = code[i + m.len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        ident.contains("SCRIM")
    })
}

/// A production line that BINDS a scrim colour (`let scrim = …`,
/// `const …SCRIM…: Color = …`) — a scrim painter.
fn binds_a_scrim(code: &str) -> bool {
    let t = code.trim_start();
    // `scrim` as a whole `_`-separated word of the bound identifier.
    let names_scrim = |ident: &str| ident.split('_').any(|w| w.eq_ignore_ascii_case("scrim"));
    if let Some(rest) = t.strip_prefix("let ") {
        let rest = rest.trim_start();
        let rest = rest.strip_prefix("mut ").unwrap_or(rest);
        let ident: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        return names_scrim(&ident) && t.contains('=');
    }
    if let Some(at) = t.find("const ") {
        let ident: String = t[at + 6..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        return names_scrim(&ident) && t.contains(": Color");
    }
    false
}

#[test]
fn every_modal_scrim_is_the_one_scrim() {
    let mut out = Vec::new();
    for rel in all_source_files() {
        let text = fs::read_to_string(widgets_src().join(&rel)).unwrap();
        let lines = production_lines(&text);
        let reads_token = lines.iter().any(|(_, l)| l.contains("defaults::scrim("));
        for (n, l) in &lines {
            if reads_a_palette_scrim(l) {
                out.push(format!("{rel}:{n}: reads a palette scrim — `{}`", l.trim()));
            } else if binds_a_scrim(l) && !reads_token {
                out.push(format!(
                    "{rel}:{n}: binds its own scrim and never reads `defaults::scrim(theme)` — `{}`",
                    l.trim()
                ));
            }
        }
    }
    assert!(
        out.is_empty(),
        "{} scrim site(s) are not the one scrim token (`defaults::scrim(theme)`):\n  {}",
        out.len(),
        out.join("\n  ")
    );
}

/// The two detectors against synthetic lines, so a weakened parser cannot
/// pass the arm vacuously.
#[test]
fn the_scrim_detectors_name_what_they_exist_to_name() {
    assert!(reads_a_palette_scrim(
        "let s = palette::COMMAND_PALETTE_SCRIM;"
    ));
    assert!(reads_a_palette_scrim(
        "const X: Color = openapp_style::palette::DIALOG_SCRIM_DEFAULT;"
    ));
    assert!(!reads_a_palette_scrim(
        "let s = palette::DIALOG_SHADOW_DEFAULT;"
    ));
    assert!(binds_a_scrim("        let scrim = something;"));
    assert!(binds_a_scrim(
        "const DEFAULT_SCRIM_COLOR: Color = palette::X;"
    ));
    assert!(!binds_a_scrim("        let scrimmage_count: usize = 0"));
    assert!(!binds_a_scrim("        fill(scrim);"));
}
