//! ===========================================================================
//! **Card Z2 / A3-09** — the single-bound-payload `value(..)` builder ROSTER.
//! ===========================================================================
//!
//! OWNER RULING #6 (audit 2026-09, §3 matrix "Boolean two-way binding name")
//! draws one line through the single-payload binding surface: **every widget
//! whose bound state is ONE payload binds it through a builder named
//! `value`** — typed per widget (two-way `Signal<T>` where the widget writes
//! back, `impl Into<MaybeSignal<T>>` where the input is read-only). The
//! sibling spellings the audit found drifted apart —
//!
//!   * `Checkbox::checked(Signal<bool>)`      (two-way)
//!   * `ToggleButton::state(Signal<bool>)`    (two-way — the boolean mirror of
//!                                             Checkbox; a builder binder:
//!                                             `new(label)` provisions the
//!                                             internal signal, `.state(sig)`
//!                                             binds a caller signal)
//!   * `Switch::value(Signal<bool>)`          (two-way — already canonical)
//!   * `Chip::selected(MaybeSignal<bool>)`    (read-only display hint)
//!
//! are unified to `value`; `checked` and the boolean `selected` are retired
//! (no deprecation shim — the framework is unreleased).
//!
//! ## Scope — the boolean/single-payload BUILDER binders only
//!
//! This roster governs every widget whose bound payload is set through a
//! BUILDER method (Checkbox, ToggleButton, Switch, Chip). It deliberately
//! does NOT touch:
//!
//!   * the COLLECTION selection binders `selected`/`selection` on
//!     `Tree`/`TableView`/`SelectableRow` (owner ruling — collections keep
//!     `selection`, Card Z3), which legitimately still define `pub fn
//!     selected(`;
//!   * the constructor-arg single-payload widgets (`Slider::new(Signal<f32>)`,
//!     `Dial`, `RangeSlider`, `NumberField`, `RadioGroup`, the pickers,
//!     `ColorPicker`), whose payload is a positional `new(..)` argument, not a
//!     competing builder NAME — there is no builder-name divergence to unify
//!     there, and the `c47`-family verbatim `new(value: Signal<f32>)` API
//!     guards pin those constructors;
//!   * `MenuItem::checked` (openapp-platform-services — a menu-row checkmark,
//!     not a form-control value), which is in a different crate and is not
//!     walked here.
//!
//! ## Idiom — source-presence, comment-blind (AP#15)
//!
//! Each entry reads the widget's committed `.rs` and asserts, on a
//! `trim_start`ed line START (so a tombstone comment, a doc-comment, or a call
//! site never counts as a definition):
//!
//!   * the canonical `pub fn value(` builder IS defined, and
//!   * the retired spelling `pub fn <retired>(` is NOT defined.
//!
//! ## Why RED before Z2
//!
//! Pre-fix, `checkbox.rs` defines `pub fn checked(` (not `value`),
//! `button.rs` (ToggleButton) defines `pub fn state(` (not `value`), and
//! `chip/chip_widget.rs` defines `pub fn selected(` (not `value`) — three
//! failing entries. `switch.rs` is already GREEN.
//!
//! ## AP#18 revert-replay
//!
//! Restoring either retired builder name (or dropping the `value` rename)
//! re-REDs its entry — the walk reads the live source.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

/// Where a roster widget's single payload is named `value`.
#[derive(Clone, Copy)]
enum Door {
    /// A `pub fn value(` builder (Chip: the two-way `Signal<bool>` binder).
    Builder,
    /// The free constructor's `value` parameter (`pub fn <ctor>(.., value: ..)`)
    /// and NO `value` builder beside it — heat 1 lane D, hunt U6-12: Switch,
    /// Checkbox and ToggleButton take the app's binding in the constructor; a
    /// second `value` binder would be the retired replacer of a self-minted cell.
    Constructor(&'static str),
}

/// The widget src file (relative to `openapp-widgets/src`), the retired
/// builder name it must no longer define, and where its `value` lives.
const ROSTER: &[(&str, &str, Door)] = &[
    ("checkbox.rs", "checked", Door::Constructor("checkbox")),
    // ToggleButton — the boolean two-way binder, mirror of Checkbox
    ("button.rs", "state", Door::Constructor("toggle_button")),
    // Switch's retired spelling is the `value` BUILDER itself (U6-12)
    ("switch.rs", "value", Door::Constructor("switch")),
    ("chip/chip_widget.rs", "selected", Door::Builder),
];

/// `true` iff a trimmed line DEFINES the public builder `pub fn <name>(`.
/// Matched on the line START so a mention inside a doc-comment, a tombstone
/// comment, or a call site never counts as a definition (comment-blind).
fn defines_builder(text: &str, name: &str) -> bool {
    let needle = format!("pub fn {name}(");
    text.lines().any(|l| l.trim_start().starts_with(&needle))
}

fn read_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Every roster widget must expose EXACTLY the canonical `value` builder for
/// its single bound payload. OWNER RULING #6 / A3-09 / §3 matrix.
#[test]
fn every_single_payload_builder_is_named_value() {
    let mut offenders: Vec<String> = Vec::new();

    for (rel, retired, door) in ROSTER {
        let text = read_src(rel);

        // POSITIVE: the canonical `value` door must be present.
        match door {
            Door::Builder => {
                if !defines_builder(&text, "value") {
                    offenders.push(format!(
                        "{rel}: missing the canonical `pub fn value(` builder — the single \
                         bound payload must bind through `value`"
                    ));
                }
            }
            Door::Constructor(ctor) => {
                let needle = format!("pub fn {ctor}(");
                let ctor_takes_value = text
                    .find(&needle)
                    .map(|start| text[start..].split('{').next().unwrap())
                    .is_some_and(|signature| signature.contains("value:"));
                if !ctor_takes_value {
                    offenders.push(format!(
                        "{rel}: `{needle}..)` must take the single bound payload as its \
                         `value` parameter (hunt U6-12)"
                    ));
                }
                if defines_builder(&text, "value") {
                    offenders.push(format!(
                        "{rel}: defines a `pub fn value(` builder beside the constructor \
                         binding — the payload has ONE door (hunt U6-12)"
                    ));
                }
            }
        }

        // NEGATIVE: the retired spelling must be gone (for a constructor-bound
        // control whose retired name IS `value`, the check above already ran).
        if *retired != "value" && defines_builder(&text, retired) {
            offenders.push(format!(
                "{rel}: still defines the retired `pub fn {retired}(` — rename it \
                 to `value` (no shim)"
            ));
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #6 (A3-09) + hunt U6-12: every single-bound-payload widget binds \
         through ONE door named `value` (Chip's builder; the constructor parameter of \
         Switch / Checkbox / ToggleButton); `checked`/`selected`-as-bool are retired. \
         Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

/// Guard the SCOPE line: this `value` roster must NOT sweep the boolean
/// row-highlight display hint `SelectableRow::selected(impl Into<ReadSignal<
/// bool>>)`, which is a per-row display flag, not a single-payload `value`.
///
/// NOTE (Card Z3 / A3-07): the COLLECTION selection binders on `Tree` and
/// `TableView` were `selected(..)` at Z2 authoring time but Card Z3 unified
/// them to `selection(..)` — so they are no longer asserted here (that would
/// now RED). `SelectableRow` keeps `selected` (boolean highlight, out of both
/// cards' scope); `conf_z3_selection_visible_roster` pins the collection
/// `selection`/`selection_signal` end-state.
#[test]
fn selectable_row_boolean_highlight_is_left_alone() {
    let rel = "selectable_row.rs";
    let text = read_src(rel);
    assert!(
        defines_builder(&text, "selected"),
        "{rel}: the boolean row-highlight display hint `pub fn selected(` must \
         survive — it is not a single-payload `value` (this card does not touch it)"
    );
}
