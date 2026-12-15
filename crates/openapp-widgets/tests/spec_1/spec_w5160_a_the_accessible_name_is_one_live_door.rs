//! **w5-160 — the accessible name is one live door in `AxDecl`.**
//!
//! The w5-159 census found 101 doors that take an accessible name as a
//! `String`: `accessibility_label(impl Into<String>)` copied into ~52 widgets,
//! each storing its own `accessibility_name: Option<String>`; the legacy
//! `accessibility(role, name: Option<&str>)` on 36 — the same name a second way,
//! with the role beside it; the Dock pair and `GroupBox::accessibility_group`.
//! A name stored as a `String` is frozen at build: after a live language switch
//! (w5-85) VoiceOver keeps announcing the old words — the SplitButton's caret
//! ("Show options", resolved once), the SplitButton's primary (the menu's label,
//! peeked once), the Wizard's synthesized "Step N of M" (an English literal).
//!
//! Ruled (coordinator, 2026-10-02): the name and the role live in `AxDecl`,
//! written once through `Accessible::accessibility_label(impl
//! Into<MaybeSignal<String>>)` and `Accessible::accessibility_role(AxRole)`,
//! taken by the arena at insert and folded into the published node by
//! `node_accessibility` — "explicit wins", once, read live in the node's
//! tracked scope. The per-widget builders, the legacy spelling, the Dock pair
//! and `accessibility_group` are absent.
//!
//! RED on the w5-159 merge: the three catalog / menu names stay frozen after a
//! live switch, and the source still carries the per-widget fields and doors.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::path::PathBuf;

use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetApp;

use crate::common::on_main;

/// `key`'s value in the bundled `tag` catalog file (the oracle is the file).
fn catalog_word(tag: &str, key: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join(tag)
        .join("widgets.ftl");
    let text =
        rda_source::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the {tag} catalog has no `{key}`"))
}

/// Every name the MAIN window publishes, in reading order.
fn names(h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
    h.ax_walk()
        .into_iter()
        .filter_map(|hit| hit.node.name)
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=finding; mechanism=a mounted SplitButton whose menu label is a live signal, under a live strings-locale change (en-US → ar) and a live label change: its caret half's published name turns to the ar catalog's `split-button-show-options` and its primary half's published name follows the menu label, with no rebuild; RED on the w5-159 merge — the caret's name was resolved once at build (`tr!(..).into_owned()`) and the primary's was the menu label `peek()`ed once — closed by w5-160
#[test]
fn a_split_buttons_names_follow_a_live_language_change() {
    on_main(|| {
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            let menu_label = Signal::new("List style".to_owned());
            let label = menu_label.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(openapp_widgets::split_button(
                    Signal::new(false),
                    MenuDef::new(label.clone(), vec![MenuItem::item("Bulleted", None, "u48.fixture.crates.openapp-widgets.tests.spec_1.spec_w5160_a_the_accessible_name_is_one_live_door.rs:67", openapp_signals::Event::new())]),
                ))
            });
            let mut h = { let __w606_mount_app = app; let __w606_mount_size = Size { width: 320.0, height: 120.0 }; openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app) };
            { let __w606_frame_count: u64 = 6; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let mut problems = Vec::new();
            let (en_caret, ar_caret) = (catalog_word("en-US", "split-button-show-options"), catalog_word("ar", "split-button-show-options"));
            let before = names(&h);
            for want in [en_caret.as_str(), "List style"] {
                if !before.iter().any(|n| n == want) {
                    problems.push(format!("precondition: under en-US no node is named {want:?} (names: {before:?})"));
                }
            }
            service.set_locale(Locale::AR);
            menu_label.set("نمط القائمة".to_owned());
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let after = names(&h);
            if !after.contains(&ar_caret) {
                problems.push(format!("after a live switch to ar the caret is not named {ar_caret:?} (names: {after:?})"));
            }
            if after.contains(&en_caret) {
                problems.push(format!("after a live switch to ar a node is still named {en_caret:?} — the caret's name was frozen at build"));
            }
            if !after.iter().any(|n| n == "نمط القائمة") {
                problems.push(format!("after the menu label changed the primary is not named \"نمط القائمة\" (names: {after:?})"));
            }
            if after.iter().any(|n| n == "List style") {
                problems.push("after the menu label changed a node is still named \"List style\" — the primary's name was the label peeked once".to_owned());
            }
            problems
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            problems.is_empty(),
            "[w5-160] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=finding; mechanism=a mounted two-page Wizard under a live strings-locale change (en-US → ar): its synthesized step-count name ("Step 1 of 2") is a catalog word with the two numbers as arguments, so the published name changes language with no rebuild; RED on the w5-159 merge — the name was `format!("Step {} of {}")`, an English literal — closed by w5-160
#[test]
fn a_wizards_step_name_follows_a_live_language_change() {
    on_main(|| {
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            let app = WidgetApp::new(|| {
                WidgetApp::root(
                    openapp_widgets::wizard(Signal::new(0usize))
                        .page(openapp_widgets::WizardPage::new("One", openapp_widgets::text("first")))
                        .page(openapp_widgets::WizardPage::new("Two", openapp_widgets::text("second"))),
                )
            });
            let mut h = { let __w606_mount_app = app; let __w606_mount_size = Size { width: 480.0, height: 360.0 }; openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app) };
            { let __w606_frame_count: u64 = 6; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let mut problems = Vec::new();
            let step = |names: &[String]| names.iter().find(|n| n.contains('1') && n.contains('2') || n.contains('١') && n.contains('٢')).cloned();
            let before = names(&h);
            let Some(en) = step(&before) else {
                return vec![format!("precondition: under en-US no node carries the step count 1 of 2 (names: {before:?})")];
            };
            service.set_locale(Locale::AR);
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let after = names(&h);
            if after.contains(&en) {
                problems.push(format!("after a live switch to ar the wizard is still named {en:?} — the step name is not a catalog word"));
            }
            if step(&after).is_none() {
                problems.push(format!("after a live switch to ar no node carries the step count 1 of 2 (names: {after:?})"));
            }
            problems
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            problems.is_empty(),
            "[w5-160] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// One declared name: its family, its en-US and ar words, the live word.
struct Named {
    family: &'static str,
    en: &'static str,
    ar: &'static str,
    word: Signal<String>,
}

impl Named {
    fn new(family: &'static str, en: &'static str, ar: &'static str) -> Self {
        Self {
            family,
            en,
            ar,
            word: Signal::new(en.to_owned()),
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=names DECLARED through the one door as live strings (a plain door widget, a GroupBox, a Segment item, the FontPicker wrapper — its name reaches the arena-resident Combobox —, a DockPanel, a Text whose declared role is Heading, and a Wizard whose own step name the declared one replaces — the engine row: the widget's accessibility() knows nothing of it) re-word in the SAME frame the app switches them en-US → ar: one tick later the window publishes every ar name and none of the en-US ones, and the declared Heading role holds; RED before w5-160 — the doors took a String (compile-time: these rows land with the fix)
#[test]
fn every_declared_name_follows_a_live_language_change_in_the_same_frame() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let rows = [
                Named::new("Button (the door)", "Next page", "الصفحة التالية"),
                Named::new("GroupBox", "Display", "العرض"),
                Named::new("Segment item", "List view", "عرض القائمة"),
                Named::new("FontPicker (wrapper → Combobox)", "Font family", "عائلة الخط"),
                Named::new("DockPanel", "Inspector", "المفتش"),
                Named::new("Text (declared Heading)", "Settings", "الإعدادات"),
                Named::new("Wizard (engine row)", "Setup assistant", "مساعد الإعداد"),
            ];
            let w: Vec<Signal<String>> = rows.iter().map(|r| r.word.clone()).collect();
            let app = WidgetApp::new(move || {
                use openapp_widgets::Accessible as _;
                WidgetApp::root(
                    openapp_widgets::column()
                        .child(openapp_widgets::button("›").accessibility_label(w[0].clone()))
                        .child(openapp_widgets::group_box("Box").accessibility_label(w[1].clone()).body(openapp_widgets::text("inside")))
                        .child(
                            openapp_widgets::segmented_control(Signal::new(0u8))
                                .segment_full(openapp_widgets::Segment::new(0u8, "L").accessibility_label(w[2].clone()))
                                .segment(1u8, "G"),
                        )
                        .child(openapp_widgets::font_picker(Signal::new("Menlo".to_owned())).accessibility_label(w[3].clone()))
                        .child(openapp_widgets::dock_panel(openapp_widgets::DockPanelId::named("1"), openapp_widgets::text("body")).accessibility_label(w[4].clone()))
                        .child(
                            openapp_widgets::text("Settings")
                                .accessibility_role(openapp_a11y::AxRole::Heading)
                                .accessibility_label(w[5].clone()),
                        )
                        .child(
                            openapp_widgets::wizard(Signal::new(0usize))
                                .page(openapp_widgets::WizardPage::new("One", openapp_widgets::text("first")))
                                .page(openapp_widgets::WizardPage::new("Two", openapp_widgets::text("second")))
                                .accessibility_label(w[6].clone()),
                        ),
                )
            });
            let mut h = { let __w606_mount_app = app; let __w606_mount_size = Size { width: 800.0, height: 900.0 }; openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app) };
            { let __w606_frame_count: u64 = 6; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let mut problems = Vec::new();
            let heading = |h: &HeadlessHarness<WidgetApp>, word: &str| {
                h.ax_walk().into_iter().any(|hit| hit.node.role == openapp_a11y::AxRole::Heading && hit.node.name.as_deref() == Some(word))
            };
            let before = names(&h);
            for r in &rows {
                if !before.iter().any(|n| n == r.en) {
                    problems.push(format!("precondition: {} publishes no {:?} under en-US (names: {before:?})", r.family, r.en));
                }
            }
            if !heading(&h, rows[5].en) {
                problems.push("precondition: the Text's declared Heading role is not published".to_owned());
            }
            for r in &rows {
                r.word.set(r.ar.to_owned());
            }
            { let __w606_frame_count: u64 = 1; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let after = names(&h);
            for r in &rows {
                if !after.iter().any(|n| n == r.ar) {
                    problems.push(format!("in the frame of the switch {} publishes no {:?} (names: {after:?})", r.family, r.ar));
                }
                if after.iter().any(|n| n == r.en) {
                    problems.push(format!("in the frame of the switch {} still publishes {:?}", r.family, r.en));
                }
            }
            if !heading(&h, rows[5].ar) {
                problems.push("after the switch the Text's declared Heading role / name are not published together".to_owned());
            }
            problems
        });
        assert!(
            problems.is_empty(),
            "[w5-160] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// The widget types that answer the one door (`impl … Accessible for <T>` in
/// openapp-widgets/src): the 20 that had a name builder but no `AxDecl` —
/// every other name-door widget already implements it (w5-08). A text
/// widget built through a builder answers on its builder (the
/// `TextFieldBuilder` precedent).
const NEW_ACCESSIBLE: &[(&str, &str)] = &[
    ("button.rs", "ToggleButton"),
    ("chip/chip_widget.rs", "Chip"),
    ("code_area.rs", "CodeArea"),
    ("disclosure_group.rs", "DisclosureGroup"),
    ("divider.rs", "Divider"),
    ("dock/mod.rs", "DockArea"),
    ("dock/mod.rs", "DockPanel"),
    ("find_bar.rs", "FindBar"),
    ("group_box.rs", "GroupBox"),
    ("inline_file_picker.rs", "InlineFilePicker"),
    ("menu_widget.rs", "Menu"),
    ("notification_banner.rs", "NotificationBanner"),
    ("number/mod.rs", "NumberField"),
    ("rich_doc_area.rs", "RichDocArea"),
    ("rich_text_area.rs", "RichTextAreaBuilder"),
    ("rich_text_field.rs", "RichTextFieldBuilder"),
    ("scroll.rs", "ScrollArea"),
    ("selectable_row.rs", "SelectableRow"),
    ("text_area.rs", "TextAreaBuilder"),
    ("wizard.rs", "Wizard"),
];

/// Code lines of `src` (no `//` comment lines), outside a `#[cfg(test)] mod`.
fn code_lines(src: &str) -> Vec<(usize, String)> {
    // The one lexer's comment-blanked view (`xtask::walk`); comment lines drop out.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let view = lexed.without_comments();
    let body = &view[..view.find("#[cfg(test)]\nmod ").unwrap_or(view.len())];
    body.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| (i + 1, l.to_owned()))
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=source-shape-arm; mechanism=the accessible name and role are ONE door in AxDecl: openapp-widget's `Accessible` declares `accessibility_label(impl Into<MaybeSignal<String>>)` and `accessibility_role(AxRole)`; no openapp-widgets source keeps its own name / role field (`accessibility_name` / `ax_name` / `accessibility_role` / `ax_role`), its own `accessibility_label` builder, the legacy `accessibility(role, name)` spelling, `accessibility_group` or `install_accessibility_for_test`; the 20 widgets that had a name builder without an AxDecl implement `Accessible`; RED on the w5-159 merge — 101 String doors, the per-widget fields, 20 widgets outside the door — closed by w5-160
#[test]
fn the_accessible_name_and_role_have_one_door() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut problems = Vec::new();

    let accessible = rda_source::read_to_string(crates.join("openapp-widget/src/accessible.rs"))
        .expect("accessible.rs");
    let flat = accessible.split_whitespace().collect::<Vec<_>>().join(" ");
    if !flat.contains(
        "fn accessibility_label(mut self, name: impl Into<crate::MaybeSignal<String>>) -> Self",
    ) && !flat
        .contains("fn accessibility_label(mut self, name: impl Into<MaybeSignal<String>>) -> Self")
    {
        problems.push("openapp-widget/src/accessible.rs: `Accessible` declares no `accessibility_label(mut self, name: impl Into<MaybeSignal<String>>)`".to_owned());
    }
    if !flat.contains("fn accessibility_role(mut self, role: openapp_a11y::AxRole) -> Self")
        && !flat.contains("fn accessibility_role(mut self, role: AxRole) -> Self")
    {
        problems.push("openapp-widget/src/accessible.rs: `Accessible` declares no `accessibility_role(mut self, role: AxRole)`".to_owned());
    }

    let src = crates.join("openapp-widgets/src");
    let mut files = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    let field = |l: &str, name: &str| {
        let t = l
            .trim_start()
            .trim_start_matches("pub(crate) ")
            .trim_start_matches("pub ");
        t.starts_with(&format!("{name}:")) && !t.contains("self.")
    };
    for path in &files {
        let rel = path
            .strip_prefix(&src)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        // Two named exceptions keep their own builder (ruled at the plan
        // gate): the SplitButton is a composite with no node of its own — it
        // names its two halves; a Segment is an ITEM published through its
        // control's `accessibility_items`, not a widget. Their names are live.
        let own_builder_ok = rel == "split_button.rs" || rel == "segmented_control/mod.rs";
        let text = rda_source::read_to_string(path).expect("read source");
        let lines = code_lines(&text);
        for (at, (line, l)) in lines.iter().enumerate() {
            let line = *line;
            let l = l.as_str();
            let t = l.trim_start();
            // A `pub fn`'s whole signature on one line, to its body or `;`
            // (rustfmt puts a long one's parameters on lines of their own).
            let sig = if t.starts_with("pub fn ") {
                let mut joined = String::new();
                for (_, next) in &lines[at..] {
                    joined.push(' ');
                    joined.push_str(next.trim());
                    if next.contains('{') || next.trim_end().ends_with(';') {
                        break;
                    }
                }
                joined
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace("( ", "(")
            } else {
                String::new()
            };
            let decl = l.contains("struct ")
                || l.trim_end().ends_with(',')
                || l.trim_end().ends_with(">,");
            for name in [
                "accessibility_name",
                "ax_name",
                "accessibility_role",
                "ax_role",
            ] {
                if decl
                    && field(l, name)
                    && (l.contains("Option<") || l.contains("RefCell<") || l.contains("Cell<"))
                {
                    problems.push(format!("{rel}:{line}  a per-widget `{name}` field — the name / role live in `AxDecl`"));
                }
            }
            if own_builder_ok
                && (sig.starts_with("pub fn accessibility_label(")
                    || sig.starts_with("pub fn menu_accessibility_label("))
            {
                if !sig.contains("MaybeSignal<String>") {
                    problems.push(format!("{rel}:{line}  `{}` — a named exception's name must be live (`impl Into<MaybeSignal<String>>`)", sig.trim_end_matches('{').trim()));
                }
                continue;
            }
            for door in [
                "pub fn accessibility_label(",
                "pub fn accessibility(mut self",
                "pub fn accessibility(self",
                "pub fn accessibility_group(",
                "pub fn install_accessibility_for_test(",
            ] {
                if sig.starts_with(door) {
                    problems.push(format!(
                        "{rel}:{line}  `{}` — a per-widget name door; the one door is `Accessible`",
                        sig.trim_end_matches('{').trim()
                    ));
                }
            }
        }
    }
    for (file, ty) in NEW_ACCESSIBLE {
        let text =
            rda_source::read_to_string(src.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let implements = flat.match_indices("Accessible for ").any(|(i, _)| {
            let rest = &flat[i + "Accessible for ".len()..];
            rest.starts_with(ty) && rest[ty.len()..].starts_with([' ', '<', '{'])
        });
        if !implements {
            problems.push(format!(
                "{file}: `{ty}` does not implement `Accessible` — it is outside the one name door"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "[w5-160] {} name / role door(s) outside AxDecl:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
