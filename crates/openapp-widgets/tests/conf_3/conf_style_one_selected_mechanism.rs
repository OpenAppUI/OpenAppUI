//! **The persistent ON state is ONE mechanism: the `selected` slot** (card
//! `styleable-adoption`, family 1).
//!
//! "Checked", "on", "latched", "selected", "the current tab" are one notion —
//! a widget's persistent ON state, as opposed to the transient input states
//! the pointer and the keyboard drive. The framework spelled it three ways:
//! `ToggleButton::latched_style` (a private `Option<StyleProps>` fed to the
//! resolver's `engaged` parameter), `Chip::selected_style` (the same, spelled
//! differently) and `SegmentedControl::indicator_style` (a kind-typed PART).
//! Three spellings, one rung of the ladder, and a widget's own checked look
//! (Checkbox, Switch, Radio) hard-wired in paint beside all three.
//!
//! This card makes it a real SLOT — `StyleSlots::selected`, `.selected_style(..)`
//! on [`Styleable`], `StyleTarget::Selected`, `PseudoStates::selected` set by
//! the widget from its own model — resolved at a fixed rung of the one ladder:
//!
//! ```text
//! base < hover < focus < active < selected < disabled
//! ```
//!
//! The arms below are SOURCE arms on purpose (AP#15): they fail while the API
//! does not exist, and they keep failing if a widget grows a fourth private
//! spelling beside the slot.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

fn style_crate(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-style/src")
        .join(file);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The body of `pub struct <name> {` in `src`, field lines only.
fn struct_fields(src: &str, name: &str) -> Vec<String> {
    let head = format!("pub struct {name}");
    let (_, rest) = src
        .split_once(&head)
        .unwrap_or_else(|| panic!("`pub struct {name}` is declared"));
    let (_, body) = rest.split_once('{').expect("the struct has a body");
    let mut out = Vec::new();
    for line in xtask::walk::lex(body)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        let t = line.trim();
        if t == "}" {
            break;
        }
        if let Some((field, _)) = t.split_once(':') {
            // api-leftovers-5: `PseudoStates` fields are `pub(crate)` (built
            // through its door outside openapp-style); read any visibility.
            let field = field
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub ")
                .trim();
            if !field.is_empty() && field.chars().all(|c| c.is_alphanumeric() || c == '_') {
                out.push(field.to_string());
            }
        }
    }
    out
}

#[test]
fn the_slots_carry_a_selected_slot() {
    let slots = style_crate("style_slots.rs");
    let fields = struct_fields(&slots, "StyleSlots");
    assert!(
        fields.iter().any(|f| f == "selected"),
        "`StyleSlots` has no `selected` slot — the persistent ON state (checked / on / \
         latched / selected / current tab) is a rung of the ONE ladder, not a private \
         field per widget. Declared slots: {fields:?}"
    );
    assert!(
        slots.contains("Selected"),
        "`StyleTarget` has no `Selected` variant — a widget with no persistent ON state \
         must be able to REJECT `.selected_style(..)` at the builder, like every other \
         target"
    );
    assert!(
        slots.contains("fn selected_style("),
        "`Styleable` has no `.selected_style(..)` builder — the slot needs the same \
         vocabulary as the other five"
    );
}

#[test]
fn the_pseudo_states_carry_the_selected_bit() {
    let cascade = style_crate("cascade.rs");
    let fields = struct_fields(&cascade, "PseudoStates");
    assert!(
        fields.iter().any(|f| f == "selected"),
        "`PseudoStates` has no `selected` bit — the resolver cannot know a widget is ON, \
         so every widget would go on hard-wiring its checked look in paint. Declared: \
         {fields:?}"
    );
}

#[test]
fn the_engaged_parameter_and_its_fallback_helper_are_gone() {
    let slots = style_crate("style_slots.rs");
    assert!(
        !slots.contains("fn engaged_overlay("),
        "`engaged_overlay(slot, fallback)` still exists — it is the bespoke fallback \
         rule that was needed ONLY because the engaged look was not a slot. With a real \
         slot the ordinary per-field overlay (the widget's slot over the pack's) applies, \
         so the helper has to go, not sit beside it."
    );
    assert!(
        !slots.contains("engaged: Option<&Style>"),
        "the resolver still takes an `engaged: Option<&Style>` parameter beside the \
         slots — two ways to say ON is exactly what this card removes"
    );
}

#[test]
fn no_widget_keeps_a_private_spelling_of_the_selected_look() {
    // A FIELD (not a builder) carrying a per-widget engaged/selected style.
    const PRIVATE_SPELLINGS: [&str; 4] = [
        "latched_style",
        "selected_style",
        "indicator_style",
        "inactive_label_style",
    ];
    let mut offenders = Vec::new();
    for file in all_source_files() {
        let text = fs::read_to_string(widgets_src().join(&file)).expect("read source");
        for (n, code) in production_lines(&text) {
            let t = code.trim();
            for spelling in PRIVATE_SPELLINGS {
                // `name: Type,` — a struct field, not `fn name(` and not a call.
                let field = format!("{spelling}:");
                if t.starts_with(&field) || t.starts_with(&format!("pub {field}")) {
                    offenders.push(format!("{file}:{n}: `{t}`"));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} private spelling(s) of the persistent ON state survive beside \
         `StyleSlots::selected` — one notion, one slot, one builder \
         (`.selected_style(..)`), one rung:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
