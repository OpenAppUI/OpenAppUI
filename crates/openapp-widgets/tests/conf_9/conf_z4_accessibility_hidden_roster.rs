//! ===========================================================================
//! **Card Z4 / A3-20** — the UNIVERSAL a11y opt-out `.accessibility_hidden()`
//! ROSTER.
//! ===========================================================================
//!
//! OWNER RULING #8 (audit 2026-09, §3 matrix "A11y builder trio"): the
//! `Widget::accessibility_suppressed` hook's rustdoc
//! (`openapp-widget/src/widget.rs`) promises the opt-out is *"Surfaced as
//! `.accessibility_hidden()` on the shared widget-builder pattern"* — a
//! doctrine claim that was TRUE for only 14 of ~60 widgets. The audit's §12
//! doc-vs-code ledger row 21 pins that mismatch: the sentence is false on
//! every widget missing the builder.
//!
//! Card Z4 makes the sentence true across the roster the audit enumerated
//! (§3 matrix "A11y builder trio" — the widgets shipping WITHOUT the opt-out):
//!
//!   Checkbox, Switch, RadioGroup, Slider, Dial, RangeSlider, Avatar, Badge,
//!   ProgressBar, ProgressSpinner, LcdDisplay, MenuButton, Breadcrumb,
//!   Toolbar, Sidebar, the dialogs (Dialog/ModalDialog/FormDialog/
//!   AboutDialog/CommandPalette), and the pickers (DatePicker/DateTimePicker/
//!   TimePicker/ColorPicker/ColorWell/FontPicker).
//!
//! Each gains the established three-part idiom the 14 compliant widgets already
//! ship (verbatim `image.rs`/`button.rs`): a private `accessibility_suppressed:
//! bool` field, a consuming-self `pub fn accessibility_hidden(mut self) ->
//! Self` builder, and a `fn accessibility_suppressed(&self) -> bool` override
//! in the widget's `Widget` impl.
//!
//! ## Idiom — source-presence, comment-blind (AP#15)
//!
//! Each entry reads the widget's committed `.rs` and asserts, on a
//! `trim_start`ed line START (so a doc-comment / tombstone / call site never
//! counts), that `pub fn accessibility_hidden(` IS defined in the module.
//! (`CodeArea`'s a11y NAMING half of A3-20 — `accessibility_name` →
//! `accessibility_label` — already landed on this base and is out of Z4's
//! opt-out scope.)
//!
//! ## Why RED before Z4
//!
//! Pre-fix, none of the roster files below defines `pub fn
//! accessibility_hidden(` — every entry fails.
//!
//! ## AP#18 revert-replay
//!
//! Removing any added builder re-REDs its entry — the walk reads live source.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

/// Every widget src file (relative to `openapp-widgets/src`) that must surface
/// the universal opt-out builder. Files hosting two roster types
/// (`progress.rs`, `color_picker.rs`, `dialog.rs`) appear once — file-level
/// presence is the source-presence unit, and Z4 adds the builder to BOTH types
/// in each such file.
const ROSTER: &[&str] = &[
    "checkbox.rs",
    "switch.rs",
    "radio.rs",
    "slider.rs",
    "dial.rs",
    "range_slider.rs",
    "avatar.rs",
    "badge.rs",
    "progress.rs", // ProgressBar + ProgressSpinner
    "lcd_display.rs",
    "menu_button.rs",
    "breadcrumb.rs",
    "toolbar.rs",
    "sidebar.rs",
    // dialogs
    "dialog.rs", // Dialog + ModalDialog
    "form_dialog.rs",
    "about_dialog.rs",
    "command_palette.rs",
    // pickers
    "date_picker.rs",
    "date_time_picker.rs",
    "time_picker.rs",
    "color_picker.rs", // ColorPicker + ColorWell
    "font_picker.rs",
];

/// `true` iff a trimmed line DEFINES the public builder
/// `pub fn accessibility_hidden(`. Matched on the line START so a mention
/// inside a doc-comment, a tombstone comment, or a call site never counts as a
/// definition (comment-blind).
fn defines_opt_out(text: &str) -> bool {
    // Card `w5-08`: the opt-out is the ONE shared builder
    // (`openapp_widget::Accessible::accessibility_hidden`); a widget surfaces
    // it by implementing `Accessible` (and answering `Widget::ax_decl`). The
    // per-widget `pub fn accessibility_hidden(` copies are gone by design.
    text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("impl") && l.contains("openapp_widget::Accessible for")
    })
}

fn read_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Every roster widget must surface the universal accessibility opt-out so the
/// `Widget::accessibility_suppressed` rustdoc ("Surfaced as
/// `.accessibility_hidden()` on the shared widget-builder pattern") is TRUE.
/// OWNER RULING #8 / A3-20 / §12 ledger row 21.
#[test]
fn every_roster_widget_surfaces_accessibility_hidden() {
    let mut offenders: Vec<String> = Vec::new();

    for rel in ROSTER {
        let text = read_src(rel);
        if !defines_opt_out(&text) {
            offenders.push(format!(
                "{rel}: does not implement `openapp_widget::Accessible` — the shared \
                 `.accessibility_hidden()` builder the `Accessible` doc promises (w5-08)"
            ));
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #8 (A3-20): every node-publishing widget surfaces \
         `.accessibility_hidden()`. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

/// GUARD the doctrine sentence itself: the shared builder's rustdoc (card
/// `w5-08`: `openapp-widget/src/accessible.rs`, which replaced the
/// `Widget::accessibility_suppressed` hook) must keep promising the opt-out as
/// ONE builder every widget gets. If a future edit softens the promise, this
/// witness fails so the roster obligation is revisited deliberately.
#[test]
fn the_shared_builder_promise_is_still_made() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("openapp-widget")
        .join("src")
        .join("accessible.rs");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    assert!(
        text.contains("The builders are written once, here, as default methods"),
        "openapp-widget/src/accessible.rs must keep the doctrine sentence promising \
         `.accessibility_hidden()` (and the w5-160 name / role builders) as the ONE \
         shared door"
    );
}
