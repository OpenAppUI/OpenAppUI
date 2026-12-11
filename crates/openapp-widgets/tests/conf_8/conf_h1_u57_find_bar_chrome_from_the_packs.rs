//! **Heat 1 / U5-7 — the FindBar's button and field chrome comes from the
//! `openapp_style::defaults` packs, not from private ink mixes.**
//!
//! Source-presence arm (AP#15: production lines only, comments stripped,
//! every hit reported as `file:line`, green only at zero): `find_bar.rs` has
//! no `.mix(` (the Replace plate at ink 17 % over the backdrop, the field
//! well at 7 %, the Replace-all accent deepened 10 % toward navy), no
//! `ACCENT_DEEPEN_INK` and no `fill_quiet`; and the navy anchor is gone from
//! `openapp-style`'s palette.

#![forbid(unsafe_code)]

use crate::style_support::scan::{production_lines, widgets_src};

fn hits(path: &std::path::Path, label: &str, needles: &[&str]) -> Vec<String> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    production_lines(&text)
        .into_iter()
        .flat_map(|(n, code)| {
            needles
                .iter()
                .filter(|needle| code.contains(**needle))
                .map(|needle| format!("{label}:{n}: `{needle}` — {}", code.trim()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn find_bar_chrome_comes_from_the_packs() {
    let mut found = hits(
        &widgets_src().join("find_bar.rs"),
        "find_bar.rs",
        &[".mix(", "ACCENT_DEEPEN_INK", "fill_quiet"],
    );
    found.extend(hits(
        &widgets_src().join("../../openapp-style/src/palette.rs"),
        "openapp-style/src/palette.rs",
        &["ACCENT_DEEPEN_INK"],
    ));
    assert!(found.is_empty(),
        "[U5-7] {} private FindBar chrome derivation(s) beside the packs — the Replace / Replace all \
         fills are `button_slots(Secondary / Primary)`, the field wells a filled text-field pack:\n  {}",
        found.len(), found.join("\n  "));
}
