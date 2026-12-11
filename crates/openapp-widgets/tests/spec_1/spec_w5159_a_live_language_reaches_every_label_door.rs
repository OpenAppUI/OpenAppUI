//! **w5-159 — a label door that takes a `String` freezes the language.**
//!
//! A builder that takes `impl Into<String>` stores what it was handed at build
//! time; a window that switches its strings locale live (w5-85's opt-in) keeps
//! the old words there. Three of w5-155's catalog words were frozen that way:
//! the CommandPalette's placeholder ("Type a command…") and the palette's
//! toggle action title ("Toggle Command Palette" — its registered title, the
//! menu row), and every app-supplied label at the same doors.
//!
//! The census (2026-10-02, ruled by the coordinator): every door in
//! openapp-widgets whose argument is a label the user SEES — 26 — plus
//! `ActionDef::new`'s display title, takes `impl Into<MaybeSignal<String>>`
//! (the `Button::label` shape) and is read live where it is painted or
//! published. Out, by ruling: the accessibility names (w5-160 moves them into
//! `AxDecl`), `ColorWell::glyph` (a swatch symbol, not language), and every
//! content / value / handle door.
//!
//! RED on 76526393f: under a live en-US → ar switch the palette's placeholder
//! and its toggle action's palette row keep the English words; and every door
//! of the census takes `impl Into<String>`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::live_context_menu;
use crate::rda_source;
use std::path::PathBuf;

use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetApp;
use openapp_widgets::{shortcut_palette, CommandPalette};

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

/// Every word the window publishes: each node's name, value and placeholder
/// (the palette names itself by its placeholder; its field carries it as the
/// placeholder hint).
fn placeholders(h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
    h.ax_walk()
        .into_iter()
        .flat_map(|hit| {
            [
                hit.node.name.clone(),
                hit.node.value.clone(),
                hit.node.state.placeholder.clone(),
            ]
        })
        .flatten()
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=finding; mechanism=a live strings-locale change (en-US → ar) under a mounted, open CommandPalette bound to a shortcut: its search field's published placeholder and its toggle action's registered title turn to the ar catalog's words, with no rebuild; RED on 76526393f — both were resolved once, at build / registration — closed by w5-159
#[test]
fn a_live_language_change_reaches_the_palettes_placeholder_and_its_action_title() {
    on_main(|| {
        // Heat 2 / U5-1 a1: the palette at the window root really opens its
        // popup now (its search field registers a text model).
        openapp_text::caret::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            let app = WidgetApp::new_once(|| {
                WidgetApp::root(shortcut_palette(
                    Shortcut::new(Modifiers::CMD, Key::Character("k".into())),
                    CommandPalette::<String>::new(Signal::new(true)).items(Signal::new(vec!["Open".to_owned()])),
                ))
            });
            let mut h = { let __w606_mount_app = app; let __w606_mount_size = Size { width: 640.0, height: 400.0 }; openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app) };
            { let __w606_frame_count: u64 = 6; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            // The toggle is no action-palette row (the framework's own chrome);
            // its registered title is what a menu row shows.
            let titles = || -> Vec<String> {
                openapp_platform_services::registered_actions().iter().filter(|a| a.id.as_str().starts_with("openapp.shortcut_palette.")).map(|a| a.title.get()).collect()
            };
            let mut problems = Vec::new();
            let (en_place, ar_place) = (catalog_word("en-US", "command-palette-placeholder"), catalog_word("ar", "command-palette-placeholder"));
            let (en_title, ar_title) = (catalog_word("en-US", "command-palette-toggle-title"), catalog_word("ar", "command-palette-toggle-title"));
            assert_ne!(en_place, ar_place, "non-vacuity: the ar placeholder differs");
            assert_ne!(en_title, ar_title, "non-vacuity: the ar title differs");
            if !placeholders(&h).contains(&en_place) {
                problems.push(format!("precondition: under en-US the palette publishes no word {en_place:?} (got {:?})", placeholders(&h)));
            }
            if !titles().contains(&en_title) {
                problems.push(format!("precondition: under en-US no toggle action titled {en_title:?} (got {:?})", titles()));
            }
            service.set_locale(Locale::AR);
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            if !placeholders(&h).contains(&ar_place) {
                problems.push(format!("after a live switch to ar the palette's placeholder reads {:?}, not {ar_place:?}", placeholders(&h)));
            }
            if !titles().contains(&ar_title) {
                problems.push(format!("after a live switch to ar the palette's toggle action reads {:?}, not {ar_title:?}", titles()));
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
            "[w5-159] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// The census's label doors: `(source file under crates/, fn, label argument,
/// what it labels)`. In every `pub fn <fn>` of that file that has the
/// argument, its type must carry `MaybeSignal<String>` (`impl
/// Into<MaybeSignal<String>>`, or a collection of them), never `impl
/// Into<String>` / `String`.
const DOORS: &[(&str, &str, &str, &str)] = &[
    (
        "openapp-widgets/src/text_field.rs",
        "placeholder",
        "placeholder",
        "TextField placeholder",
    ),
    (
        "openapp-widgets/src/text_area.rs",
        "placeholder",
        "placeholder",
        "TextArea placeholder",
    ),
    (
        "openapp-widgets/src/rich_text_field.rs",
        "placeholder",
        "placeholder",
        "RichTextField placeholder",
    ),
    (
        "openapp-widgets/src/rich_text_area.rs",
        "placeholder",
        "placeholder",
        "RichTextArea placeholder",
    ),
    (
        "openapp-widgets/src/number/mod.rs",
        "placeholder",
        "placeholder",
        "NumberField placeholder",
    ),
    (
        "openapp-widgets/src/combobox.rs",
        "placeholder",
        "text",
        "Combobox placeholder",
    ),
    (
        "openapp-widgets/src/command_palette.rs",
        "placeholder",
        "text",
        "CommandPalette placeholder",
    ),
    (
        "openapp-widgets/src/date_picker.rs",
        "placeholder",
        "text",
        "DatePicker placeholder",
    ),
    (
        "openapp-widgets/src/dropdown.rs",
        "placeholder",
        "text",
        "Dropdown placeholder",
    ),
    (
        "openapp-widgets/src/dropdown.rs",
        "option",
        "label",
        "Dropdown option label",
    ),
    (
        "openapp-widgets/src/dropdown.rs",
        "options",
        "options",
        "Dropdown option labels",
    ),
    (
        "openapp-widgets/src/context_menu.rs",
        "item",
        "label",
        "ContextMenu item label",
    ),
    (
        "openapp-widgets/src/context_menu.rs",
        "command",
        "label",
        "ContextMenuEntry label",
    ),
    (
        "openapp-widgets/src/context_menu.rs",
        "command_with_shortcut",
        "label",
        "ContextMenuEntry label",
    ),
    (
        "openapp-platform-services/src/menu.rs",
        "new",
        "label",
        "MenuDef label",
    ),
    (
        "openapp-platform-services/src/menu.rs",
        "item",
        "label",
        "MenuItem::item label",
    ),
    (
        "openapp-platform-services/src/menu.rs",
        "disabled",
        "label",
        "MenuItem::disabled label",
    ),
    (
        "openapp-platform-services/src/menu.rs",
        "submenu_dynamic",
        "title",
        "MenuItem::submenu_dynamic title",
    ),
    (
        "openapp-platform-services/src/standard_menus.rs",
        "menu",
        "label",
        "StandardMenus custom menu label",
    ),
    (
        "openapp-widgets/src/tab_panel.rs",
        "tab",
        "label",
        "TabPanel tab label",
    ),
    (
        "openapp-widgets/src/segmented_control/mod.rs",
        "new",
        "label",
        "Segment label",
    ),
    (
        "openapp-widgets/src/segmented_control/mod.rs",
        "segment",
        "label",
        "SegmentedControl segment label",
    ),
    (
        "openapp-widgets/src/segmented_control/mod.rs",
        "segment_with_icon",
        "label",
        "SegmentedControl segment label",
    ),
    (
        "openapp-widgets/src/notification_banner.rs",
        "action",
        "label",
        "NotificationBanner action label",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "action",
        "label",
        "Toast action label",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "message",
        "message",
        "Toast message",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "info",
        "message",
        "Toast message",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "success",
        "message",
        "Toast message",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "warning",
        "message",
        "Toast message",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "error",
        "message",
        "Toast message",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "toast",
        "message",
        "toast() message",
    ),
    (
        "openapp-widgets/src/dock/mod.rs",
        "title",
        "title",
        "DockPanel title",
    ),
    (
        "openapp-widgets/src/button.rs",
        "tooltip",
        "text",
        "Button tooltip",
    ),
    (
        "openapp-widgets/src/avatar.rs",
        "tooltip",
        "text",
        "Avatar tooltip",
    ),
    (
        "openapp-widgets/src/form_dialog.rs",
        "new",
        "label",
        "FormField label",
    ),
    (
        "openapp-widgets/src/form_dialog.rs",
        "help_text",
        "help",
        "FormField help text",
    ),
    (
        "openapp-widgets/src/form_dialog.rs",
        "section",
        "heading",
        "FormField section heading",
    ),
    (
        "openapp-widgets/src/wizard.rs",
        "new",
        "title",
        "WizardPage title",
    ),
    (
        "openapp-platform-services/src/commands.rs",
        "new",
        "title",
        "ActionDef display title",
    ),
];

/// The signature of every `pub fn <name>` in `src` (up to its body's brace),
/// outside a `#[cfg(test)] mod`, on a code line (not a doc comment).
fn signatures(src: &str, name: &str) -> Vec<String> {
    let body = &src[..src.find("#[cfg(test)]\nmod ").unwrap_or(src.len())];
    let needle = format!("pub fn {name}");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = body[from..].find(&needle) {
        let at = from + i;
        let rest = &body[at + needle.len()..];
        let line_start = body[..at].rfind('\n').map_or(0, |n| n + 1);
        let code_line = body[line_start..at].trim().is_empty();
        if code_line && rest.starts_with(['(', '<']) {
            let end = rest.find('{').map_or(rest.len(), |e| e);
            out.push(format!("{needle}{}", &rest[..end]));
        }
        from = at + needle.len();
    }
    out
}

/// The declared type of argument `arg` in a flattened signature, if it has one.
fn arg_type(sig: &str, arg: &str) -> Option<String> {
    let open = sig.find('(')?;
    let args = &sig[open + 1..sig.rfind(')')?];
    let mut depth = 0i32;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in args.char_indices() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&args[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&args[start..]);
    parts.iter().find_map(|p| {
        let (name, ty) = p.split_once(':')?;
        (name.trim() == arg).then(|| ty.trim().to_owned())
    })
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=source-shape-arm; mechanism=every label door of the w5-159 census (the openapp-widgets doors and constructors whose argument is a label the user sees — placeholders, menu / tab / segment / option items, banner / toast actions and messages, tooltips, dock / wizard-page titles, form help and section headings — and ActionDef::new's display title) takes its label as impl Into<MaybeSignal<String>> — never impl Into<String> / String — so an app's live-language label reaches it; RED on 76526393f — every one took impl Into<String> — closed by w5-159
#[test]
fn every_label_door_takes_a_live_string() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut problems = Vec::new();
    for (file, name, arg, what) in DOORS {
        let src =
            rda_source::read_to_string(crates.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let typed: Vec<(String, String)> = signatures(&src, name)
            .into_iter()
            .map(|sig| sig.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter_map(|sig| arg_type(&sig, arg).map(|ty| (sig, ty)))
            .collect();
        if typed.is_empty() {
            problems.push(format!(
                "{file}: no `pub fn {name}` with a `{arg}` argument ({what}) — the census is stale"
            ));
        }
        for (sig, ty) in typed {
            let generic_label = sig.contains("L: Into<")
                && sig.contains("MaybeSignal<String>>")
                && ty.contains("(L,");
            if !ty.contains("MaybeSignal<String>") && !generic_label {
                problems.push(format!("{file}: {what} — `{sig}`: `{arg}: {ty}` is not a live string (`impl Into<MaybeSignal<String>>`)"));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "[w5-159] {} label door(s) freeze the language:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// One label door's family, its en-US and ar words.
struct Door {
    family: &'static str,
    en: &'static str,
    ar: &'static str,
    word: Signal<String>,
}

impl Door {
    fn new(family: &'static str, en: &'static str, ar: &'static str) -> Self {
        Self {
            family,
            en,
            ar,
            word: Signal::new(en.to_owned()),
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=app labels handed to the label doors as reactive strings (one door per family — a field placeholder, a tab, a segment, a dropdown option, a dock panel title, a banner action) re-word in place when the app switches them en-US → ar, with no rebuild: the window publishes the ar words and none of the en-US ones; RED before w5-159 — the doors took a String (compile-time: the leg lands with the fix)
#[test]
fn app_labels_follow_a_live_language_change_at_every_door() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let doors = [
                Door::new("TextField placeholder", "Your name", "اسمك"),
                Door::new("TabPanel tab", "General", "عام"),
                Door::new("SegmentedControl segment", "Day", "يوم"),
                Door::new("Dropdown option", "Small", "صغير"),
                Door::new("DockPanel title", "Inspector", "المفتش"),
            ];
            let w: Vec<Signal<String>> = doors.iter().map(|d| d.word.clone()).collect();
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    openapp_widgets::column()
                        .child(
                            openapp_widgets::text_field(openapp_text::EditHistory::new(
                                openapp_text::GapBuffer::new(),
                            ))
                            .placeholder(w[0].clone())
                            .build(),
                        )
                        .child(openapp_widgets::tab_panel(Signal::new(0u8)).tab(
                            0u8,
                            w[1].clone(),
                            openapp_widgets::text("one"),
                        ))
                        .child(
                            openapp_widgets::segmented_control(Signal::new(0u8))
                                .segment(0u8, w[2].clone())
                                .segment(1u8, "Week"),
                        )
                        .child(
                            openapp_widgets::dropdown(Signal::new(0u8))
                                .options(vec![(0u8, w[3].clone().into())]),
                        )
                        .child(
                            openapp_widgets::dock_panel(
                                openapp_widgets::DockPanelId::named("1"),
                                openapp_widgets::text("body"),
                            )
                            .title(w[4].clone()),
                        ),
                )
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 640.0,
                    height: 480.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 6;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let mut problems = Vec::new();
            let before = placeholders(&h);
            for d in &doors {
                if !before.iter().any(|w| w.contains(d.en)) {
                    problems.push(format!(
                        "precondition: {} publishes no {:?} under en-US",
                        d.family, d.en
                    ));
                }
            }
            for d in &doors {
                d.word.set(d.ar.to_owned());
            }
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let after = placeholders(&h);
            for d in &doors {
                if !after.iter().any(|w| w.contains(d.ar)) {
                    problems.push(format!(
                        "after the live switch {} publishes no {:?}",
                        d.family, d.ar
                    ));
                }
                if after.iter().any(|w| w.contains(d.en)) {
                    problems.push(format!(
                        "after the live switch {} still publishes {:?}",
                        d.family, d.en
                    ));
                }
            }
            problems
        });
        assert!(
            problems.is_empty(),
            "[w5-159] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// A two-row form whose words are the app's live labels.
struct LiveForm {
    heading: Signal<String>,
    label: Signal<String>,
    help: Signal<String>,
    hint: Signal<String>,
    value: Signal<String>,
}

impl openapp_widgets::FormFields for LiveForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<openapp_widgets::FormField> {
        vec![
            openapp_widgets::FormField::section(self.heading.clone()),
            openapp_widgets::FormField::new(
                self.label.clone(),
                openapp_widgets::FormFieldKind::text(self.value.clone())
                    .with_placeholder(self.hint.clone()),
                true,
            )
            .help_text(self.help.clone()),
        ]
    }
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Err(openapp_widgets::FormError::field(1, "Required"))
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a FormDialog whose section heading, field label, help text and field placeholder are the app's live labels re-words them on a live en-US → ar switch, and a validation error raised under en-US (FormError::field(1, …), named by position) still shows on its field after the switch; RED before w5-159 — the error found its field by string-matching the display label, so a live label orphaned it (and the doors took a String)
#[test]
fn a_form_rewords_live_and_its_error_keeps_its_field() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let words = [("Account", "الحساب"), ("Email", "البريد"), ("We never share it.", "لا نشاركه أبدًا."), ("you@example.com", "أنت@مثال")];
            let sig: Vec<Signal<String>> = words.iter().map(|(en, _)| Signal::new((*en).to_owned())).collect();
            let form = LiveForm {
                heading: sig[0].clone(),
                label: sig[1].clone(),
                help: sig[2].clone(),
                hint: sig[3].clone(),
                value: Signal::new(String::new()),
            };
            let app = WidgetApp::new_once(move || WidgetApp::root(openapp_widgets::FormDialog::new(Signal::new(true), form)));
            let mut h = { let __w606_mount_app = app; let __w606_mount_size = Size { width: 640.0, height: 480.0 }; openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app) };
            { let __w606_frame_count: u64 = 6; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let mut problems = Vec::new();
            // Apply fails: the error shows on the field.
            if h.ax_press(&catalog_word("en-US", "form-dialog-apply")).is_err() {
                problems.push("precondition: the Apply press was not delivered".to_owned());
            }
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let before = placeholders(&h);
            for (en, _) in &words {
                if !before.iter().any(|w| w.contains(en)) {
                    problems.push(format!("precondition: under en-US the form publishes no {en:?}"));
                }
            }
            if !before.iter().any(|w| w == "Required") {
                problems.push(format!("precondition: after a failed Apply the field shows no error (got {before:?})"));
            }
            for (s, (_, ar)) in sig.iter().zip(&words) {
                s.set((*ar).to_owned());
            }
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let after = placeholders(&h);
            for (en, ar) in &words {
                if !after.iter().any(|w| w.contains(ar)) {
                    problems.push(format!("after the live switch the form publishes no {ar:?}"));
                }
                if after.iter().any(|w| w.contains(en)) {
                    problems.push(format!("after the live switch the form still publishes {en:?}"));
                }
            }
            if !after.iter().any(|w| w == "Required") {
                problems.push("after the live switch the error left its field (an error is named by position, not by its label)".to_owned());
            }
            problems
        });
        assert!(
            problems.is_empty(),
            "[w5-159 form] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the overlay and menu doors re-word on a live en-US → ar switch of the app's label: a shown toast's message (the queue's published words), a shown tooltip bubble (the TooltipOverlay's published node, from a Button::tooltip-shaped live target) and a ContextMenu item (its entries, lowered each time the menu opens); RED before w5-159 — the doors took a String (compile-time: the leg lands with the fix)
#[test]
fn overlay_and_menu_labels_follow_a_live_language_change() {
    on_main(|| {
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let mut problems = Vec::new();
            // A shown toast.
            let message = Signal::new("Saved".to_owned());
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(openapp_widgets::Toast::info(message.clone()));
            let toast_before = queue.message_at(0);
            message.set("تم الحفظ".to_owned());
            let toast_after = queue.message_at(0);
            if toast_before.as_deref() != Some("Saved") || toast_after.as_deref() != Some("تم الحفظ") {
                problems.push(format!("a shown toast reads {toast_before:?} → {toast_after:?}, not \"Saved\" → \"تم الحفظ\""));
            }
            // A shown tooltip. Reconciled onto w4-07: the bubble is the mounted
            // TooltipOverlay presenter (an ordinary arena widget, published like
            // any node); the Button's tooltip door hands the runtime the live
            // text.
            let tip = Signal::new("Delete".to_owned());
            let mut app = {
                let text = tip.clone();
                let detached_app = openapp_widget::WidgetApp::new_once(move || {
                    openapp_widget::WidgetApp::root(openapp_widgets::Button::new("x").tooltip(text))
                });
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(receiving_window, openapp_widget::OverlayOrigin::Window, || {
                    let mut tooltip = openapp_widgets::TooltipOverlay::new();
                    tooltip.set_delay(std::time::Duration::ZERO);
                    tooltip
                })
            };
            let view = openapp_geo::Size { width: 400.0, height: 300.0 };
            let runtime = app.runtime_mut(openapp_platform::WindowId::MAIN).expect("MAIN runtime");
            runtime.layout(view);
            runtime.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::Point::new(10.0, 10.0),
                modifiers: openapp_platform::Modifiers::NONE,
            }.build());
            runtime.flush_signals();
            runtime.layout(view);
            let bubble = |runtime: &openapp_widget::Runtime| {
                runtime
                    .ax_hits()
                    .into_iter()
                    .filter(|hit| hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite))
                    .filter_map(|hit| hit.node.name)
                    .collect::<Vec<_>>()
            };
            let tip_before = bubble(runtime);
            tip.set("حذف".to_owned());
            runtime.flush_signals();
            runtime.layout(view);
            let tip_after = bubble(runtime);
            if tip_before != ["Delete"] || tip_after != ["حذف"] {
                problems.push(format!("a shown tooltip reads {tip_before:?} → {tip_after:?}, not [\"Delete\"] → [\"حذف\"]"));
            }
            // A context-menu item, lowered as the menu opens.
            // Compose a row through live defaults.
            let item = Signal::new("Rename".to_owned());
            let row_label = item.clone();
            let mut fixture = live_context_menu::LiveDefaults::with_rows("alpha", false, move |_, defaults| {
                openapp_widgets::Menu::new(vec![defaults.item(row_label.clone(), "rename")])
            });
            let menu_before = live_context_menu::labels(&fixture.open().1);
            item.set("إعادة التسمية".to_owned());
            let menu_after = live_context_menu::labels(&fixture.open().1);
            if menu_before != ["Rename"] || menu_after != ["إعادة التسمية"] {
                problems.push(format!("a context-menu item reads {menu_before:?} → {menu_after:?} as the menu opens"));
            }
            problems
        });
        assert!(
            problems.is_empty(),
            "[w5-159 overlays] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// The words a `MockPainter` frame of `app`'s window painted.
fn painted_words(app: &mut WidgetApp) -> Vec<String> {
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    app.runtime_mut(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .tick(
            &[],
            Size {
                width: 640.0,
                height: 400.0,
            },
            &mut painter as &mut dyn openapp_paint::Painter,
        );
    painter
        .paragraph_records()
        .iter()
        .filter_map(|r| r.cache_key.as_ref())
        .map(|k| k.paragraph_inputs_for_test().0.to_owned())
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=part B — a menu bar whose top-level menu label and a row label are the app's live labels: on a live en-US → ar switch the in-canvas strip paints the ar menu label (and not the en-US one), and the menu's re-install effect re-fires (the native NSMenu is rebuilt with the new titles — `install_count_for_test`, the Tier-2 record); RED before w5-159 — MenuDef / MenuItem labels were Strings (compile-time: the leg lands with the fix)
#[test]
fn a_menu_bar_rewords_live_and_reinstalls_its_native_menu() {
    use openapp_platform_services::menu::registry;
    use openapp_platform_services::{MenuDef, MenuItem};
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        let menu = Signal::new("File".to_owned());
        let row = Signal::new("New".to_owned());
        let def = MenuDef::new(
            "App",
            vec![MenuItem::submenu(MenuDef::new(menu.clone(), vec![MenuItem::item(row.clone(), None, "u48.fixture.crates.openapp-widgets.tests.spec_1.spec_w5159_a_live_language_reaches_every_label_door.rs:490", openapp_signals::Event::new())]))],
        );
        let mut app = WidgetApp::new_once(|| WidgetApp::root(openapp_widgets::text("body")))
            .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(
                openapp_widget::MenuBarFactory::new(|_, _| {
                    Box::new(openapp_widgets::MenuBar::auto())
                }),
            ))
            .with_menu_bar(def);
        let before = painted_words(&mut app);
        let installs = registry::install_count_for_test();
        menu.set("ملف".to_owned());
        row.set("جديد".to_owned());
        let _ = app
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        let after = painted_words(&mut app);
        let mut problems = Vec::new();
        if !before.iter().any(|w| w == "File") {
            problems.push(format!(
                "precondition: the strip paints no \"File\" under en-US (painted {before:?})"
            ));
        }
        if !after.iter().any(|w| w == "ملف") || after.iter().any(|w| w == "File") {
            problems.push(format!("after the live switch the strip paints {after:?}, not \"ملف\" in place of \"File\""));
        }
        if registry::install_count_for_test() <= installs {
            problems.push("the live switch did not re-fire the menu install (the native menu keeps the old titles)".to_owned());
        }
        drop(app);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        assert!(
            problems.is_empty(),
            "[w5-159 part B] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}
