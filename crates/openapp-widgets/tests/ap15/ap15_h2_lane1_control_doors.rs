//! Source-presence arms for the controls' public doors: each door a control
//! offers is the one shared spelling, and an unreachable or footgun door is
//! gone. Same idiom and lexer as `ap15_h1_input_doors` (comments blanked by
//! `xtask::walk::lex`, offenders as `file:line`, no allow list).
//!
//! - SplitButton names its parts through the shared `Accessible` builders: no
//!   inherent `fn accessibility_label`, an `impl … Accessible for SplitButton`.
//! - Icon and CustomPaint implement `Accessible`.
//! - SearchField has a `disabled` builder; Container has a `drag_source` door.
//! - TextRun's colour builders take a theme colour, never a raw `Color`.
//! - `breadcrumb(path, label)` takes its label at construction (no blank
//!   default, no `label` builder).
//! - `NumberField::commit` is not public.
//! - One size vocabulary: `ControlSize` for Button, Chip and SegmentedControl;
//!   no `ButtonSize` anywhere.
//! - The breadcrumb's popup body type is not public.

use crate::ap15_h1_input_doors::{production_lines, read, report};

/// `(1-based line, normalized line)` for every production line of `rel`
/// (a path under `crates/`), whitespace collapsed to single spaces.
fn norm_lines(rel: &str) -> Vec<(usize, String)> {
    production_lines(&read(rel))
        .into_iter()
        .enumerate()
        .map(|(n, l)| (n + 1, l.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect()
}

fn lines_containing(rel: &str, needle: &str) -> Vec<String> {
    norm_lines(rel)
        .into_iter()
        .filter(|(_, l)| l.contains(needle))
        .map(|(n, l)| format!("crates/{rel}:{n} `{l}`"))
        .collect()
}

fn whole(rel: &str) -> String {
    norm_lines(rel)
        .into_iter()
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn split_button_names_its_parts_through_the_shared_builders() {
    let rel = "openapp-widgets/src/split_button.rs";
    let mut offenders = lines_containing(rel, "fn accessibility_label(");
    let src = whole(rel);
    if !src.contains("Accessible for SplitButton {") {
        offenders.push(format!(
            "crates/{rel}: no `impl openapp_widget::Accessible for SplitButton`"
        ));
    }
    report(
        "SplitButton declares hidden / name / role through the shared Accessible builders (the primary takes the declaration), not a bespoke inherent accessibility_label",
        &offenders,
    );
}

#[test]
fn icon_and_custom_paint_are_accessible() {
    let mut offenders = Vec::new();
    for (rel, ty) in [
        ("openapp-widgets/src/icon.rs", "Icon"),
        ("openapp-widgets/src/custom_paint.rs", "CustomPaint"),
    ] {
        if !whole(rel).contains(&format!("Accessible for {ty} {{")) {
            offenders.push(format!("crates/{rel}: no `impl … Accessible for {ty}`"));
        }
    }
    report(
        "a meaningful icon or custom-painted figure can be named and given a role (impl Accessible)",
        &offenders,
    );
}

#[test]
fn search_field_can_be_disabled() {
    let rel = "openapp-widgets/src/search_field.rs";
    let mut offenders = Vec::new();
    if !whole(rel)
        .contains("pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self")
    {
        offenders.push(format!(
            "crates/{rel}: no `pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self`"
        ));
    }
    report(
        "SearchField has the text controls' disabled builder",
        &offenders,
    );
}

#[test]
fn container_has_a_drag_source_door() {
    let rel = "openapp-widgets/src/container.rs";
    let mut offenders = Vec::new();
    if !whole(rel).contains("pub fn drag_source<T: 'static>(") {
        offenders.push(format!(
            "crates/{rel}: no `pub fn drag_source<T: 'static>(…)` twin of `drop_target`"
        ));
    }
    report(
        "Container::drag_source declares the sending side beside Container::drop_target",
        &offenders,
    );
}

#[test]
fn text_run_colours_are_theme_colours() {
    let rel = "openapp-widgets/src/text.rs";
    let mut offenders = lines_containing(rel, "fn color(mut self, color: Color)");
    offenders.extend(lines_containing(
        rel,
        "fn background(mut self, color: Color)",
    ));
    report(
        "TextRun::color / TextRun::background take `impl IntoThemeColor` (a role follows a theme switch), never a raw Color",
        &offenders,
    );
}

#[test]
fn breadcrumb_takes_its_label_at_construction() {
    let rel = "openapp-widgets/src/breadcrumb.rs";
    let src = whole(rel);
    let mut offenders = Vec::new();
    let ctor = src
        .find("pub fn breadcrumb<")
        .map(|at| &src[at..at + src[at..].find('{').unwrap_or(0)]);
    match ctor {
        Some(sig) if sig.contains("label:") => {}
        Some(sig) => offenders.push(format!(
            "crates/{rel}: the constructor takes no label: `{sig}`"
        )),
        None => offenders.push(format!("crates/{rel}: no `pub fn breadcrumb<` (fixture)")),
    }
    offenders.extend(lines_containing(rel, "pub fn label("));
    offenders.extend(lines_containing(rel, "Rc::new(|_| String::new())"));
    report(
        "a breadcrumb's segment label is required at construction: no blank default, no label builder",
        &offenders,
    );
}

#[test]
fn number_field_commit_is_not_public() {
    let offenders = lines_containing("openapp-widgets/src/number/mod.rs", "pub fn commit(&self)");
    report(
        "NumberField::commit is the Enter path's internal step, not a public door",
        &offenders,
    );
}

#[test]
fn one_size_vocabulary_for_sized_controls() {
    let mut offenders = Vec::new();
    for rel in [
        "openapp-style/src/defaults.rs",
        "openapp-style/src/lib.rs",
        "openapp-widgets/src/lib.rs",
        "openapp-widgets/src/button.rs",
        "openapp-widgets/src/chip/chip_widget.rs",
    ] {
        offenders.extend(lines_containing(rel, "ButtonSize"));
    }
    for rel in [
        "openapp-widgets/src/button.rs",
        "openapp-widgets/src/chip/chip_widget.rs",
        "openapp-widgets/src/segmented_control/mod.rs",
    ] {
        if !whole(rel).contains("pub fn size(mut self, size: ControlSize) -> Self") {
            offenders.push(format!(
                "crates/{rel}: no `pub fn size(mut self, size: ControlSize) -> Self`"
            ));
        }
    }
    report(
        "one ControlSize for every sized control (Button, Chip, SegmentedControl); ButtonSize is gone",
        &offenders,
    );
}

#[test]
fn breadcrumb_popup_body_is_not_public() {
    let offenders = lines_containing(
        "openapp-widgets/src/breadcrumb.rs",
        "pub struct EllipsisSegmentList",
    );
    report(
        "the breadcrumb's ellipsis popup body is an internal type no app can name",
        &offenders,
    );
}
