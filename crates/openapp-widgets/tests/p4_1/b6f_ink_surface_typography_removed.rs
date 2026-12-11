//! **CARD B6F — the INK SURFACE kind carries EXACTLY what its consumers paint.**
//!
//! Council BLOCK on B6: [`openapp_widget::InkSurfaceStyle`] shipped NINE
//! typography setter+resolver pairs — `font_weight` / `font_style` /
//! `text_align` / `line_height` / `letter_spacing` / `word_spacing` /
//! `font_family` / `text_decoration` / `text_transform` — with ZERO production
//! callers (`audit-ap11` flagged all nine `resolve_*` UNWIRED). The only INK
//! SURFACE consumers are the menu row (`menu_chrome` / `MenuRow::paint`, which
//! lays a label out via `LaidOutParagraph::from_simple_string(label,
//! font_size, color)`) and the dropdown trigger (`dropdown.rs`, which lays its
//! label out via `TextStyle::plain(font_size, color)`). NEITHER reads any of
//! the nine — a `.font_weight()` / `.line_height()` / `.text_align()` on a
//! menu row or dropdown trigger compiled and was SILENTLY IGNORED: the exact
//! silent-no-op class B6's own doc claims the KINDS make "a compile error,
//! never a silent no-op". So the nine are DELETED — the property becomes a
//! compile error on the INK SURFACE kind.
//!
//! This is a **house AP#15 source-presence witness** (the canonical form for a
//! symbol that must be ABSENT — you cannot call a nonexistent symbol in
//! compiling code): it references NO crate symbols, reads
//! `openapp-widget/src/parts.rs` off disk, strips line-comments (so a doc
//! comment mentioning a name cannot false-green OR false-red the scan), and
//! asserts each deleted setter and resolver signature is GONE.
//!
//! **RED at HEAD `eb4831e89`** — the nine `pub fn <name>` setters and nine
//! `pub fn resolve_<name>` resolvers are present, so every `assert!(!…)` fails.
//! **GREENS when B6F lands** (the pairs deleted). Greens when the card lands —
//! keep un-`#[ignore]`'d.
//!
//! It also pins, positively, that the kept INK vocabulary — `color` +
//! `font_size`, the two the consumers DO paint — SURVIVES, so a future edit
//! that over-prunes the kind re-REDs this file.

#![forbid(unsafe_code)]

use std::fs;

/// The nine typography properties deleted from the INK SURFACE kind: neither a
/// menu row nor a dropdown trigger renders any of them.
const DELETED: &[&str] = &[
    "font_weight",
    "font_style",
    "text_align",
    "line_height",
    "letter_spacing",
    "word_spacing",
    "font_family",
    "text_decoration",
    "text_transform",
];

/// The two INK-only properties the consumers DO paint (on top of the SURFACE
/// box vocabulary): they must SURVIVE.
const KEPT_INK: &[&str] = &["color", "font_size"];

/// `parts.rs` lives in the sibling `openapp-widget` crate; read it relative to
/// THIS crate's manifest dir.
fn parts_source() -> String {
    let path = format!(
        "{}/../openapp-widget/src/parts.rs",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

/// Strip whole-line `//` comments (and doc comments) so a name that survives
/// only in prose never affects the scan — the AP#15 comment-match mitigation.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

#[test]
fn the_nine_typography_setters_are_gone_from_ink_surface() {
    let code = strip_line_comments(&parts_source());
    for name in DELETED {
        let sig = format!("pub fn {name}(");
        assert!(
            !code.contains(&sig),
            "InkSurfaceStyle still exposes the unwired setter `{sig}` — no INK \
             SURFACE consumer paints `{name}`, so handing a menu row / dropdown \
             trigger a `{name}` must be a COMPILE ERROR, not a silent no-op. \
             Delete the setter (B6F)."
        );
    }
}

#[test]
fn the_nine_typography_resolvers_are_gone_from_ink_surface() {
    let code = strip_line_comments(&parts_source());
    for name in DELETED {
        let sig = format!("pub fn resolve_{name}(");
        assert!(
            !code.contains(&sig),
            "InkSurfaceStyle still exposes the unwired resolver `{sig}` \
             (audit-ap11 flagged it UNWIRED). Delete the resolver (B6F)."
        );
    }
}

/// The kept INK vocabulary the consumers actually paint must remain reachable —
/// guards against over-pruning the kind below what menu-row / trigger paint.
#[test]
fn the_painted_ink_vocabulary_survives() {
    let code = strip_line_comments(&parts_source());
    for name in KEPT_INK {
        let setter = format!("pub fn {name}(");
        let resolver = format!("pub fn resolve_{name}(");
        assert!(
            code.contains(&setter),
            "the INK SURFACE `{name}` setter must survive — the menu row and \
             dropdown trigger paint it"
        );
        assert!(
            code.contains(&resolver),
            "the INK SURFACE `resolve_{name}` must survive — its consumers read it"
        );
    }
}
