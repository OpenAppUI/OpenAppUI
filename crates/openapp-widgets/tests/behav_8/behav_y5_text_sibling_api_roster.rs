//! ===========================================================================
//! **Card Y5 / A4-21** — text-widget sibling builder-vocabulary ROSTER audit.
//! ===========================================================================
//!
//! The six text widgets must expose ONE name per find-concept where that
//! concept applies, and no find builder whose value nothing reads. Before Y5
//! the vocabulary had drifted:
//!
//!   * `find_options` existed only on `TextField` / `TextArea`;
//!   * `exclude_from_find` existed on `TextField` / `TextArea` / `RichTextArea`
//!     but NOT on `RichTextField` / `CodeArea`;
//!   * `CodeArea` named its accessible-name builder `accessibility_name` while
//!     ALL five siblings (`TextField` / `TextArea` / `RichTextField` /
//!     `RichTextArea` / `RichDocArea`) name it `accessibility_label`.
//!
//! This module is a SOURCE-PRESENCE audit (the AP#15 RED-witness idiom — it
//! reads each widget's committed `.rs` source and asserts the builder token is
//! DEFINED, so a missing builder is a runtime RED here rather than a whole-
//! target compile break that would take the family down). It pins the ROSTER
//! invariant — "the concept is spelled the same on every widget that has it" —
//! not any derived behaviour (the e2e sibling
//! `behav_y5_rich_text_field_findable_e2e` pins the RichTextField find
//! behaviour).
//!
//! ## Why RED before Y5
//!
//!   * `rich_text_field.rs` defines neither `exclude_from_find` nor
//!     `find_options`;
//!   * `rich_text_area.rs` defines `exclude_from_find` but not `find_options`;
//!   * `code_area.rs` defines neither find builder AND names the accessible-
//!     name builder `accessibility_name`, not `accessibility_label`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting any of the Y5 builder additions (or restoring `accessibility_name`
//! on `CodeArea`) re-REDs the matching assertion — the audit reads the live
//! source, so a removed builder disappears from the roster.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

/// The committed source of one widget file, embedded at compile time. Paths are
/// relative to THIS file (`tests/behav_8/`), so `../../src/<file>` reaches the
/// crate's own `src/`.
struct WidgetSource {
    widget: &'static str,
    src: &'static str,
}

const TEXT_FIELD: WidgetSource = WidgetSource {
    widget: "TextField",
    src: include_str!("../../src/text_field.rs"),
};
const TEXT_AREA: WidgetSource = WidgetSource {
    widget: "TextArea",
    src: include_str!("../../src/text_area.rs"),
};
const RICH_TEXT_FIELD: WidgetSource = WidgetSource {
    widget: "RichTextField",
    src: include_str!("../../src/rich_text_field.rs"),
};
const RICH_TEXT_AREA: WidgetSource = WidgetSource {
    widget: "RichTextArea",
    src: include_str!("../../src/rich_text_area.rs"),
};
const CODE_AREA: WidgetSource = WidgetSource {
    widget: "CodeArea",
    src: include_str!("../../src/code_area.rs"),
};

/// `true` iff the source DEFINES a public builder `pub fn <name>(` — matched on
/// a trimmed line START so a mention inside a doc-comment or a call site never
/// counts as a definition.
fn defines_pub_fn(src: &str, name: &str) -> bool {
    let needle = format!("pub fn {name}(");
    src.lines()
        .any(|line| line.trim_start().starts_with(&needle))
}

/// Every editable text widget on which the find concept applies must define the
/// `exclude_from_find` opt-out with the SAME name. (`TextField` / `TextArea` /
/// `RichTextArea` already had it; Y5 adds `RichTextField` + `CodeArea`.)
#[test]
fn exclude_from_find_is_present_on_every_editable_text_widget() {
    for ws in [
        TEXT_FIELD,
        TEXT_AREA,
        RICH_TEXT_FIELD,
        RICH_TEXT_AREA,
        CODE_AREA,
    ] {
        assert!(
            defines_pub_fn(ws.src, "exclude_from_find"),
            "{} must define `pub fn exclude_from_find` — the find opt-out is one \
             name across every editable text widget (A4-21)",
            ws.widget
        );
    }
}

/// No editable text widget defines a `find_options` builder. The find bar owns
/// the live `FindOptions` and hands them to
/// `Findable::find` on every query; a per-widget default stored on the builder
/// had no reader on any widget (the accessor was `#[allow(dead_code)]` and
/// only its own round-trip test called it), so the builder promised an effect
/// it did not have and was removed. Re-adding one needs a reader first.
#[test]
fn no_editable_text_widget_defines_an_unread_find_options_builder() {
    for ws in [
        TEXT_FIELD,
        TEXT_AREA,
        RICH_TEXT_FIELD,
        RICH_TEXT_AREA,
        CODE_AREA,
    ] {
        assert!(
            !defines_pub_fn(ws.src, "find_options"),
            "{} defines `pub fn find_options`, but no find path reads a \
             per-widget default; the find bar's options are the ones applied",
            ws.widget
        );
    }
}

/// The accessible NAME is declared through ONE door on every text widget.
/// The name is `openapp_widget::Accessible::accessibility_label` over the
/// widget's `AxDecl` — implemented on the widget, or on its builder where the
/// widget is built through one (`TextFieldBuilder` / `TextAreaBuilder` /
/// `RichTextFieldBuilder` / `RichTextAreaBuilder`) — and no text widget keeps a
/// per-widget name builder of its own.
#[test]
fn accessible_name_builder_is_accessibility_label_across_the_family() {
    for ws in [
        TEXT_FIELD,
        TEXT_AREA,
        RICH_TEXT_FIELD,
        RICH_TEXT_AREA,
        CODE_AREA,
    ] {
        assert!(
            ws.src.contains("openapp_widget::Accessible for"),
            "{} must implement `openapp_widget::Accessible` (on the widget or its \
             builder) — the accessible name is one door across the text family \
             (A4-21, w5-160)",
            ws.widget
        );
        assert!(
            !defines_pub_fn(ws.src, "accessibility_label"),
            "{} must NOT keep its own `pub fn accessibility_label` — the name is \
             declared through `Accessible` (w5-160)",
            ws.widget
        );
    }
    // The drift outlier must be GONE, not merely shadowed by an added alias
    // (dead public API is removed, not deprecated — house rule).
    assert!(
        !defines_pub_fn(CODE_AREA.src, "accessibility_name"),
        "CodeArea must NOT keep the `accessibility_name` builder — it is renamed \
         to `accessibility_label`, the family vocabulary (A4-21). A lingering \
         `accessibility_name` is a dead duplicate."
    );
}
