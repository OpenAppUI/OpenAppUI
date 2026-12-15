//! Source-presence arms for the collection, palette, sheet and chart doors.
//!
//! Each arm reads production source (comments and inline `#[cfg(test)] mod`
//! bodies blanked through the shared lexer) and is GREEN only when the door
//! has the shape below:
//!
//! - a [`ColumnWidth::Auto`](openapp_model::ColumnWidth) table column is
//!   measured: no fixed fallback width constant is left in `table_view.rs`;
//! - an action palette needs no mounting order: its docs carry no
//!   "LAST root child" rule;
//! - a command palette over an item type without `Display` has a constructor:
//!   `CommandPalette::with_label` takes the label function and is not bound
//!   on `Display`;
//! - `i64` and `u64` rows are chart datums, as their `Option`s are values;
//! - `Chart`, `TypedChart` and `SheetView` implement the shared `Accessible`
//!   builders.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::ap15_h1_input_doors::{production_lines, read, report};

fn prod(rel: &str) -> String {
    production_lines(&read(rel)).join("\n")
}

/// An `ColumnWidth::Auto` column is sized to its content: the fixed
/// fallback width (and its constant) is gone from the table.
#[test]
fn h2b_table_auto_columns_have_no_fixed_fallback_width() {
    let src = prod("openapp-widgets/src/table_view.rs");
    let mut offenders = Vec::new();
    for (i, line) in src.lines().enumerate() {
        if line.contains("AUTO_FALLBACK_WIDTH") {
            offenders.push(format!(
                "crates/openapp-widgets/src/table_view.rs:{}: {}",
                i + 1,
                line.trim()
            ));
        }
    }
    report(
        "h2b-table-auto-width: an Auto column still resolves to a fixed fallback width",
        &offenders,
    );
}

/// The action palette is a popup: where it sits in the window's tree does
/// not decide its paint or hit order, so its docs state no ordering rule.
#[test]
fn h2b_action_palette_docs_carry_no_mount_order_rule() {
    let src = read("openapp-widgets/src/action_palette.rs");
    let lexed = xtask::walk::lex(&src).expect("action_palette.rs lexes");
    let mut offenders = Vec::new();
    for comment in lexed.comments() {
        if comment
            .text
            .to_ascii_lowercase()
            .contains("last root child")
        {
            offenders.push(format!(
                "crates/openapp-widgets/src/action_palette.rs:{}: {}",
                comment.line,
                comment.text.trim()
            ));
        }
    }
    report(
        "h2b-palette-mount: the action palette's docs still demand a mount order",
        &offenders,
    );
}

/// `CommandPalette::with_label(visible, label)` builds a palette over any
/// item type: its signature carries no `Display` bound.
#[test]
fn h2b_command_palette_has_a_constructor_without_display() {
    let src = prod("openapp-widgets/src/command_palette.rs");
    let lines: Vec<&str> = src.lines().collect();
    let Some(start) = lines.iter().position(|l| l.contains("pub fn with_label(")) else {
        report(
            "h2b-command-palette-display-bound",
            &[
                "crates/openapp-widgets/src/command_palette.rs: no `pub fn with_label(` \
               constructor (an item type without `Display` cannot build a palette)"
                    .to_owned(),
            ],
        );
        return;
    };
    // The signature runs to the body's opening brace.
    let signature: String = lines[start..]
        .iter()
        .take_while(|l| !l.trim_end().ends_with('{'))
        .chain(lines[start..].iter().find(|l| l.trim_end().ends_with('{')))
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    let mut offenders = Vec::new();
    if signature.contains("Display") {
        offenders.push(format!(
            "crates/openapp-widgets/src/command_palette.rs:{}: `with_label` is bound on \
             `Display`: {signature}",
            start + 1
        ));
    }
    report("h2b-command-palette-display-bound", &offenders);
}

/// The wide integers are chart datums, as they are chart values.
#[test]
fn h2b_wide_integers_are_chart_datums() {
    let src = prod("openapp-widgets/src/chart/data.rs");
    let mut offenders = Vec::new();
    for ty in ["i64", "u64"] {
        if !src.contains(&format!("impl ChartDatum for {ty} ")) {
            offenders.push(format!(
                "crates/openapp-widgets/src/chart/data.rs: no `impl ChartDatum for {ty}` \
                 (`Vec<{ty}>` is no bare series)"
            ));
        }
    }
    report("h2b-chart-datum-wide-ints", &offenders);
}

/// `Chart`, `TypedChart` and `SheetView` take the shared accessibility
/// builders (`accessibility_label`, `accessibility_role`,
/// `accessibility_hidden`).
#[test]
fn h2b_chart_and_sheet_implement_accessible() {
    let cases = [
        (
            "openapp-widgets/src/chart/widget.rs",
            "Accessible for Chart",
        ),
        (
            "openapp-widgets/src/chart/data.rs",
            "Accessible for TypedChart",
        ),
        (
            "openapp-widgets/src/sheet_view.rs",
            "Accessible for SheetView",
        ),
    ];
    let mut offenders = Vec::new();
    for (rel, needle) in cases {
        let src = prod(rel);
        if !src
            .lines()
            .any(|l| l.starts_with("impl") && l.contains(needle))
        {
            offenders.push(format!("crates/{rel}: no `impl … {needle}`"));
        }
    }
    report("h2b-chart-sheet-accessible", &offenders);
}
