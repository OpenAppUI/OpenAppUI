//! **Heat 1 / U5-5 + U6-10 — a two-state control's chrome comes from its
//! resolved slots, never from the inherited TEXT ink or a primary fallback.**
//!
//! Source-presence arms (AP#15: production lines only, comments stripped,
//! every hit reported as `file:line`, green only at zero):
//!
//! * U5-5 — no `control_outline_color` / `CONTROL_OUTLINE_ALPHA` anywhere in
//!   the crate (the resting frame / OFF knob as the text ink at 0x8C), and no
//!   `.pole())` fallback in the two-state paint files (the hollow / OFF track
//!   as the ink's luminance opposite). `.pole()` stays legitimate contrast
//!   math elsewhere, so that needle is scoped to the four control files.
//! * U6-10 — the lit reading is the resolved `selected` slot ALONE: no
//!   `app_theme().primary` / `app_theme().on_primary` read and no
//!   `solid_of(&lit…)` flattening in Checkbox, Switch and RadioGroup.

#![forbid(unsafe_code)]

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// The two-state controls' paint files (`.pole())` is scoped to them).
const CONTROL_FILES: [&str; 4] = ["checkbox.rs", "switch.rs", "radio.rs", "dial.rs"];
/// The three bodies whose lit reading U6-10 makes the `selected` slot's.
const LIT_FILES: [&str; 3] = ["checkbox.rs", "switch.rs", "radio.rs"];

fn hits(file: &str, needles: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(widgets_src().join(file))
        .unwrap_or_else(|e| panic!("read {file}: {e}"));
    production_lines(&text)
        .into_iter()
        .flat_map(|(n, code)| {
            needles
                .iter()
                .filter(|needle| code.contains(**needle))
                .map(|needle| format!("{file}:{n}: `{needle}` — {}", code.trim()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn resting_two_state_chrome_never_rides_the_text_ink() {
    let mut found: Vec<String> = all_source_files()
        .iter()
        .flat_map(|f| hits(f, &["control_outline_color", "CONTROL_OUTLINE_ALPHA"]))
        .collect();
    found.extend(CONTROL_FILES.iter().flat_map(|f| hits(f, &[".pole())"])));
    assert!(found.is_empty(),
        "[U5-5] {} resting-chrome read(s) of the inherited text ink — the frame/knob as the ink at \
         CONTROL_OUTLINE_ALPHA, the hollow/OFF track as the ink's pole. The resting two-state pack's \
         base (`surface` + `defaults::border`) and `defaults::handle` are the doors; a non-opaque \
         declared fill falls back to `surface_fallback::surface_floor`:\n  {}",
        found.len(), found.join("\n  "));
}

#[test]
fn the_lit_reading_is_the_selected_slot_alone() {
    let found: Vec<String> = LIT_FILES
        .iter()
        .flat_map(|f| {
            hits(
                f,
                &[
                    "app_theme().primary",
                    "app_theme().on_primary",
                    "solid_of(&lit",
                ],
            )
        })
        .collect();
    assert!(found.is_empty(),
        "[U6-10] {} lit-state read(s) beside the resolved `selected` slot — a theme-primary fallback \
         or a solid flattening that overrides a user's `.selected_style(..)` gradient, transparent \
         fill or zero-width border:\n  {}",
        found.len(), found.join("\n  "));
}
