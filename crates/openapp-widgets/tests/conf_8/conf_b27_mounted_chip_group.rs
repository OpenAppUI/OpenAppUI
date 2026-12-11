//! AppendixB#27's one mounted chip paint/state/AX path.
#![forbid(unsafe_code)]
#[test]
fn group_mints_rows_and_keeps_no_inline_chip_path() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let group = std::fs::read_to_string(root.join("src/chip/group.rs")).unwrap();
    let chip = std::fs::read_to_string(root.join("src/chip/chip_widget.rs")).unwrap();
    let code = |s: &str| {
        xtask::walk::lex(s)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .collect::<Vec<_>>()
            .join("\n")
    };
    let g = code(&group);
    let c = code(&chip);
    let mut findings = Vec::new();
    for retired in [
        "fn chip_dims(",
        "fn chip_at(",
        "fn set_pointer(",
        "hovered: Signal<",
        "pressed: Signal<",
        "chip.paint_at(",
        "chip.inline_state_opacity(",
    ] {
        if g.contains(retired) {
            findings.push(format!("group retains {retired}"));
        }
    }
    for retired in [
        "fn paint_at(",
        "fn inline_state_opacity(",
        "fn own_disabled(",
    ] {
        if c.contains(retired) {
            findings.push(format!("Chip retains inline door {retired}"));
        }
    }
    for shared in [
        "ItemRows<",
        "RowTemplate<",
        "ItemHost::new(",
        "ItemGeometry::rects(",
        "openapp_widget::ax_item(",
        "openapp_widget::ax_items(",
    ] {
        if !g.contains(shared) {
            findings.push(format!("group lacks {shared}"));
        }
    }
    assert!(findings.is_empty(), "[B#27] {}", findings.join("; "));
}
