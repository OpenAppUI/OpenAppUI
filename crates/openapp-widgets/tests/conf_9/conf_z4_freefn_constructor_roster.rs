//! ===========================================================================
//! **Card Z4 / A3-13** — the dual-form FREE-FN constructor ROSTER.
//! ===========================================================================
//!
//! OWNER RULING #7 (audit 2026-09, §3 matrix "Dual-element constructor
//! (`switch()` + `Switch`)") draws one line through the constructor surface:
//! **every shipped public widget ships a lowercase free fn next to
//! `Type::new`** — the house `widget()` shorthand that mirrors the builder
//! type. ~55 widgets already ship the dual form (`switch()`+`Switch`,
//! `checkbox()`+`Checkbox`, `dial()`+`Dial`, …). The audit found the roster
//! below shipping the TYPE only, with no free fn:
//!
//!   * `Slider`             → add `slider(value: Signal<f32>)`
//!   * `Breadcrumb<T>`      → add `breadcrumb(path, label)`
//!   * `Image`              → add `image(source)`
//!   * `ProgressBar`        → add `progress_bar(progress)`
//!   * `ProgressSpinner`    → add `progress_spinner()`
//!   * `Menu`               → add `menu(items)`
//!   * `DisclosureGroup`    → add `disclosure_group(label, expanded)`
//!   * `ChipGroup<T>`       → add `chip_group(items)`
//!   * `FormDialog<F>`      → add `form_dialog(visible, fields)`
//!   * `Badge`              → add `badge(count)`
//!
//! plus the ODD-ONE-OUT rename: the composite date-time picker shipped its free
//! fn as `datetime_picker`, diverging from its own type/module
//! `DateTimePicker` / `date_time_picker` — the canonical snake_case of the
//! type is `date_time_picker`, which every OTHER two-word widget follows
//! (`range_slider`, `color_well`, `menu_button`, `list_view`, …). Card Z4 added
//! the canonical `date_time_picker` free fn; card api-compat-residue retired
//! the odd-one-out spelling.
//!
//! ## Idiom — source-presence, comment-blind (AP#15)
//!
//! Each entry reads the widget's committed `.rs` and asserts, on a
//! `trim_start`ed line START (so a doc-comment, a tombstone comment, or a call
//! site never counts as a definition), that the canonical `pub fn <freefn>(`
//! IS defined in the module that owns the type.
//!
//! ## Why RED before Z4
//!
//! Pre-fix, NONE of `slider.rs` / `breadcrumb.rs` / `image.rs` / `progress.rs`
//! (×2) / `menu_widget.rs` / `disclosure_group.rs` / `chip/group.rs` /
//! `form_dialog.rs` / `badge.rs` defines its free fn, and `date_time_picker.rs`
//! defines only `datetime_picker` (not `date_time_picker`) — twelve failing
//! entries.
//!
//! ## AP#18 revert-replay
//!
//! Removing any added free fn re-REDs its entry — the walk reads the live
//! source.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

/// `(widget src file relative to `openapp-widgets/src`, canonical free-fn
/// name)`. The module that OWNS the type must define `pub fn <name>(`.
const ROSTER: &[(&str, &str)] = &[
    ("slider.rs", "slider"),
    ("breadcrumb.rs", "breadcrumb"),
    ("image.rs", "image"),
    ("progress.rs", "progress_bar"),
    ("progress.rs", "progress_spinner"),
    ("menu_widget.rs", "menu"),
    ("disclosure_group.rs", "disclosure_group"),
    ("chip/group.rs", "chip_group"),
    ("form_dialog.rs", "form_dialog"),
    ("badge.rs", "badge"),
    // The odd-one-out canonical snake_case free fn for `DateTimePicker`.
    ("date_time_picker.rs", "date_time_picker"),
];

/// `true` iff a trimmed line DEFINES the public free fn `pub fn <name>` — the
/// name followed immediately by `(` (non-generic) OR `<` (generic, e.g.
/// `breadcrumb<T: Clone + 'static>(`). Matched on the line START so a mention
/// inside a doc-comment, a tombstone comment, or a call site never counts as a
/// definition (comment-blind).
fn defines_free_fn(text: &str, name: &str) -> bool {
    let prefix = format!("pub fn {name}");
    text.lines().any(|l| {
        let t = l.trim_start();
        t.strip_prefix(&prefix)
            .is_some_and(|rest| rest.starts_with('(') || rest.starts_with('<'))
    })
}

fn read_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Every roster widget must ship its lowercase free-fn constructor next to the
/// builder type. OWNER RULING #7 / A3-13 / §3 matrix.
#[test]
fn every_roster_widget_ships_its_free_fn() {
    let mut offenders: Vec<String> = Vec::new();

    for (rel, freefn) in ROSTER {
        let text = read_src(rel);
        if !defines_free_fn(&text, freefn) {
            offenders.push(format!(
                "{rel}: missing the house free-fn constructor `pub fn {freefn}(` \
                 (the `{freefn}()` shorthand next to the builder type)"
            ));
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #7 (A3-13): every shipped public widget ships a lowercase \
         free fn next to `Type::new`. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}
