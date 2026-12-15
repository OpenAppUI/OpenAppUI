//! **The system locale reaches the bundled widget strings** (card `w5-85`, from
//! the owner's app work).
//!
//! The framework bundles one widget catalog per language in ONE table
//! (`BUNDLED_WIDGET_CATALOGS`, the source language first). For an app that
//! opted into that table, an OS whose preferred-languages list starts with one
//! of its languages must make that language the ACTIVE locale, and a bundled
//! widget string — the FormDialog's Cancel button — must render in it. Driven through the umbrella `WidgetApp`
//! and the headless system-locale seam (`HeadlessEnv::set_system_locales`, the
//! same `LocaleService::set_system_preferences` intake the OS bridge feeds).
//!
//! RED before the fix: the negotiation set was a hard-coded `[en, ar]`, so a
//! German / Japanese / French system negotiated to English and the compiled-in
//! catalog could never become active; and the umbrella built the tree BEFORE it
//! installed the locale service, so no locale-derived label followed the live
//! locale (`ar` went active, the button stayed English).
//!
//! The legs:
//! - the undeclared matrix — an app that declares NO catalogs negotiates its
//!   development language only (the owner's ruling on `undeclared_app_locales`):
//!   every system language of the bundled TABLE ends in that language, the
//!   bundled Cancel stays in it, and an English region is served (en-GB keeps
//!   British dates);
//! - the opt-in matrix — ONE line, `.translations(&[BUNDLED_WIDGET_CATALOGS])`,
//!   and every language of the TABLE activates with its own Cancel. Both legs
//!   read the table, so a new catalog row is covered without an edit here;
//! - the first app of a process — the construction order, for an app that
//!   declares `[en-US, ar]`;
//! - the app leg — an app declaring `[en-US, de]` negotiates its own set;
//! - the formatting leg — the active locale is the served preference, so
//!   en-GB dates, de-CH numbers and ar-EG digits keep the user's region;
//! - the source arm — no locale list outside a catalog table.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::{
    date_picker, form_dialog, CalendarDate, Catalogs, FormError, FormField, FormFields, Signal,
    WidgetApp, BUNDLED_WIDGET_CATALOGS,
};
use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

struct NoFields;

impl FormFields for NoFields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// The language subtag of a BCP-47 tag (`de-AT` → `de`).
fn language(tag: &str) -> String {
    tag.split('-').next().unwrap_or("").to_string()
}

/// The active locale's tag, if a locale slot exists.
fn active_tag() -> Option<String> {
    openapp_i18n::strings_locale_signal().map(|s| s.get().as_bcp47().to_string())
}

/// The value of the single-line message `key` in one catalog of the TABLE — the
/// expectation is read from the catalog the app ships, never written here.
fn catalog_value(ftl: &str, key: &str) -> String {
    ftl.lines()
        .find_map(|line| {
            let (id, value) = line.split_once('=')?;
            (id.trim() == key).then(|| value.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the catalog defines `{key}`"))
}

/// The development language of an app that declared no catalogs: the TABLE's
/// first catalog (the source language).
fn development_catalog() -> (&'static str, &'static str) {
    BUNDLED_WIDGET_CATALOGS[0]
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-matrix; mechanism=an app that declared no catalogs negotiates its development language only (the table's first catalog), whatever the system language
#[test]
fn an_undeclared_app_stays_in_its_development_language() {
    on_main(|| {
        let (dev_tag, dev_ftl) = development_catalog();
        let dev = language(dev_tag);
        let dev_cancel = catalog_value(dev_ftl, "form-dialog-cancel");
        let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        for (tag, _) in BUNDLED_WIDGET_CATALOGS {
            h.env().set_system_locales(vec![locale(tag)]);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let active = active_tag();
            if active.as_deref().map(language) != Some(dev.clone()) {
                failures.push(format!(
                    "OS [{tag}]: the active locale is {active:?}, want the development language `{dev}`"
                ));
            }
            let labels = cancel_labels(&h);
            if !labels.contains(&dev_cancel) {
                failures.push(format!(
                    "OS [{tag}]: the Cancel button is not the development language's {dev_cancel:?} — labels {labels:?}"
                ));
            }
        }
        // The region of the development language is served: en-GB keeps British dates.
        h.env().set_system_locales(vec![locale("en-GB")]);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let active = active_tag();
        if active.as_deref() != Some("en-GB") {
            failures.push(format!(
                "OS [en-GB]: the active locale is {active:?}, want the served \"en-GB\""
            ));
        }
        let dt = door::date::DateTime::new(
            door::date::CalendarDate::from_ymd(2026, 3, 4),
            door::date::Time::from_hms(0, 0, 0),
        );
        let short = door::date::format(
            &dt,
            &locale(active.as_deref().unwrap_or("en-US")),
            door::date::DateStyle::Short,
        );
        if short != "04/03/2026" {
            failures.push(format!(
                "OS [en-GB]: the short date is {short:?}, want the British \"04/03/2026\""
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-85 undeclared]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-matrix; mechanism=the one-line opt-in through the one door (WidgetApp::translations) makes the bundled table the app's negotiation set
#[test]
fn an_app_opting_into_the_bundled_catalogs_activates_every_one() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
            .translations(&[BUNDLED_WIDGET_CATALOGS]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let dev_cancel = catalog_value(development_catalog().1, "form-dialog-cancel");
        let mut failures = Vec::new();
        for (i, (tag, ftl)) in BUNDLED_WIDGET_CATALOGS.iter().enumerate() {
            let cancel = catalog_value(ftl, "form-dialog-cancel");
            // Not vacuous: every catalog after the source carries its own Cancel.
            if i > 0 && cancel == dev_cancel {
                failures.push(format!(
                    "the `{tag}` catalog's Cancel is the source's {dev_cancel:?}"
                ));
            }
            h.env().set_system_locales(vec![locale(tag)]);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let active = active_tag();
            if active.as_deref().map(language) != Some(language(tag)) {
                failures.push(format!(
                    "OS [{tag}]: the active locale is {active:?}, want `{}`",
                    language(tag)
                ));
            }
            let labels = cancel_labels(&h);
            if !labels.contains(&cancel) {
                failures.push(format!(
                    "OS [{tag}]: the FormDialog's Cancel button is not rendered as {cancel:?} — labels {labels:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-85 opt-in]\n{}",
            failures.join("\n")
        );
    });
}

/// Catalog roots as `WidgetApp::translations` takes them, highest priority first.
type Roots = &'static [&'static [(&'static str, &'static str)]];

/// An app's own catalogs beside the bundled table: its own Cancel, and a
/// language the framework does not bundle (Dutch).
const APP_EN_NL: &[(&str, &str)] = &[
    ("en-US", "app-title = Notes\nform-dialog-cancel = Abort\n"),
    (
        "nl",
        "app-title = Notities\nform-dialog-cancel = Annuleer\n",
    ),
];

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-app-leg; mechanism=an app passing the bundled table together with its own catalogs negotiates the union, and its order is the priority order
#[test]
fn the_table_beside_the_apps_own_catalogs_negotiates_the_union_in_either_order() {
    on_main(|| {
        let mut failures = Vec::new();
        // `(the roots, the Cancel an en-US system reads)`: highest priority first.
        let orders: [(Roots, &str); 2] = [
            (&[APP_EN_NL, BUNDLED_WIDGET_CATALOGS], "Abort"),
            (&[BUNDLED_WIDGET_CATALOGS, APP_EN_NL], "Cancel"),
        ];
        for (roots, en_cancel) in orders {
            let order = if roots[0] == APP_EN_NL {
                "app first"
            } else {
                "table first"
            };
            let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
                .translations(roots);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The app's own language, a bundled-only language, the shared source language.
            for (tag, want, cancel) in [
                ("nl", "nl", "Annuleer"),
                ("ja", "ja", "キャンセル"),
                ("en-US", "en", en_cancel),
            ] {
                h.env().set_system_locales(vec![locale(tag)]);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let active = active_tag();
                if active.as_deref().map(language) != Some(want.to_string()) {
                    failures.push(format!(
                        "{order}, OS [{tag}]: the active locale is {active:?}, want `{want}`"
                    ));
                }
                let labels = cancel_labels(&h);
                if !labels.iter().any(|l| l == cancel) {
                    failures.push(format!(
                        "{order}, OS [{tag}]: the Cancel is not {cancel:?} — labels {labels:?}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-85 union]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=translations adds the bundled layer only when the app's roots do not already hold the table (a duplicate layer resolves identically, so no behaviour can see it)
#[test]
fn translations_adds_the_bundled_layer_once() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/widget_app.rs"),
    )
    .expect("read widget_app.rs");
    let body = src
        .split("pub fn translations<'a>")
        .nth(1)
        .and_then(|rest| rest.split("Catalogs::Watched {").next())
        .expect("WidgetApp::translations and its static arm");
    assert!(
        body.contains("if !layered.contains(layer)"),
        "[w5-85] WidgetApp::translations appends BUNDLED_LAYER without checking the app's roots: \
         an app passing the table itself would layer it twice"
    );
}

/// The Cancel label of the one mounted FormDialog.
fn cancel_labels(h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
    h.ax_hits()
        .iter()
        .filter_map(|a| a.announced_label.clone())
        .collect()
}

/// An app's own catalog table for the declaring-app legs: English and Arabic.
const APP_EN_AR: &[(&str, &str)] = &[
    ("en-US", "app-title = Notes\n"),
    ("ar", "app-title = ملاحظات\n"),
];

/// An app's own catalog table for the card's app leg: English and German.
const APP_EN_DE: &[(&str, &str)] = &[
    ("en-US", "app-title = Notes\n"),
    ("de", "app-title = Notizen\n"),
];

fn app_title() -> String {
    openapp_i18n::translate("app-title", &openapp_i18n::TranslationArgs::new()).into_owned()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-first-app; mechanism=the locale service is installed before the build, so the FIRST app of a process binds its labels to the live locale slot
#[test]
fn the_first_app_of_a_process_follows_the_live_locale() {
    // nextest runs every test in its own process: this is the first (and only)
    // WidgetApp here, so no earlier app left a locale slot behind. The app
    // declares English and Arabic, so the leg does not depend on the default
    // set of an app that declares nothing.
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
            .translations(&[APP_EN_AR]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        for (primary, cancel) in [("ar-EG", "إلغاء"), ("en-US", "Cancel"), ("ar-SA", "إلغاء")]
        {
            h.env().set_system_locales(vec![locale(primary)]);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let labels = cancel_labels(&h);
            if !labels.iter().any(|l| l == cancel) {
                failures.push(format!(
                    "OS [{primary}]: the first app's Cancel button is not rendered as {cancel:?} — labels {labels:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-85 first app]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-app-leg; mechanism=the app's declared catalogs are its negotiation set; widget strings fall back per key to the bundled catalogs
#[test]
fn an_app_declaring_en_and_de_negotiates_its_own_set() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
            .translations(&[APP_EN_DE]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        // `(OS list, active language, bundled Cancel, the app's own key)`.
        for (primary, want, cancel, title) in [
            ("fr-FR", "en", "Cancel", "Notes"),
            ("de-AT", "de", "Abbrechen", "Notizen"),
            // The framework bundles Japanese, the app does not: the interface stays English.
            ("ja-JP", "en", "Cancel", "Notes"),
            ("de-DE", "de", "Abbrechen", "Notizen"),
        ] {
            h.env().set_system_locales(vec![locale(primary)]);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let active = openapp_i18n::strings_locale_signal().map(|s| s.get());
            let lang = active
                .as_ref()
                .map(|l| l.as_bcp47().split('-').next().unwrap_or("").to_string());
            if lang.as_deref() != Some(want) {
                failures.push(format!(
                    "OS [{primary}]: the active locale is {active:?}, want `{want}`"
                ));
            }
            let labels = cancel_labels(&h);
            if !labels.iter().any(|l| l == cancel) {
                failures.push(format!(
                    "OS [{primary}]: the bundled Cancel is not rendered as {cancel:?} — labels {labels:?}"
                ));
            }
            if app_title() != title {
                failures.push(format!(
                    "OS [{primary}]: the app's own key reads {:?}, want {title:?}",
                    app_title()
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-85 app leg]\n{}",
            failures.join("\n")
        );
    });
}

/// An app's own catalog table for the formatting legs: English, German, Arabic.
const APP_EN_DE_AR: &[(&str, &str)] = &[
    ("en-US", "app-title = Notes\n"),
    ("de", "app-title = Notizen\n"),
    ("ar", "app-title = ملاحظات\n"),
];

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-formatting; mechanism=the active locale is the served preference, so formatting keeps the user's region
#[test]
fn formatting_keeps_the_users_region() {
    // The measured values of card w5-85 (region-less active locale in brackets):
    // en-GB dates day-first (not 3/4/26), de-CH numbers with the apostrophe
    // grouping (not 1.234.567,891), ar-EG Arabic-Indic digits (not Latin).
    // The date is read through a mounted DatePicker (its AX value is the
    // trigger label, formatted from the active locale); the grouped number has
    // no widget reading it (NumberField's own formatter does not group — the
    // two-formatters card), so it is read through the formatter the active
    // locale feeds.
    on_main(|| {
        let picked = CalendarDate {
            year: 2026,
            month: 3,
            day: 4,
        };
        let app = WidgetApp::new(move || WidgetApp::root(date_picker(Signal::new(Some(picked)))))
            .translations(&[APP_EN_DE_AR]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let dt = door::date::DateTime::new(
            door::date::CalendarDate::from_ymd(2026, 3, 4),
            door::date::Time::from_hms(0, 0, 0),
        );
        let mut failures = Vec::new();
        // `(OS primary, served active, DatePicker label, short date, grouped number)`.
        for (primary, want_active, picker, short, number) in [
            ("en-GB", "en-GB", "4 Mar 2026", "04/03/2026", "1,234,567.891"),
            ("de-CH", "de-CH", "04.03.2026", "04.03.26", "1'234'567.891"),
            (
                "ar-EG",
                "ar-EG",
                "\u{660}\u{664}\u{200F}/\u{660}\u{663}\u{200F}/\u{662}\u{660}\u{662}\u{666}",
                "\u{664}\u{200F}/\u{663}\u{200F}/\u{662}\u{660}\u{662}\u{666}",
                "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66C}\u{665}\u{666}\u{667}\u{66B}\u{668}\u{669}\u{661}",
            ),
        ] {
            h.env().set_system_locales(vec![locale(primary)]);
            { let __w606_frame_count: u64 = 2; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let Some(active) = openapp_i18n::strings_locale_signal().map(|s| s.get()) else {
                failures.push(format!("OS [{primary}]: no active locale"));
                continue;
            };
            if active.as_bcp47() != want_active {
                failures.push(format!(
                    "OS [{primary}]: the active locale is {:?}, want the served {want_active:?}",
                    active.as_bcp47()
                ));
            }
            let values: Vec<String> = h.ax_hits().iter().filter_map(|a| a.node.value.clone()).collect();
            if !values.iter().any(|v| v == picker) {
                failures.push(format!("OS [{primary}]: the DatePicker does not read {picker:?} — values {values:?}"));
            }
            let got = door::date::format(&dt, &active, door::date::DateStyle::Short);
            if got != short {
                failures.push(format!("OS [{primary}]: the short date is {got:?}, want {short:?}"));
            }
            let got = door::number::format(
                1234567.891,
                &active,
                door::number::NumberOptions::default(),
            );
            if got != number {
                failures.push(format!("OS [{primary}]: the grouped number is {got:?}, want {number:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-85 formatting]\n{}",
            failures.join("\n")
        );
    });
}

// ── The source arm: no locale list outside a catalog table ────────────────

/// Whether `s` is a BCP-47-shaped tag literal (`en`, `de-CH`, `zh-Hant-TW`).
fn tag_like(s: &str) -> bool {
    let mut parts = s.split('-');
    let lang = parts.next().unwrap_or("");
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The locale literals of one bracketed list: `Locale::CONST`,
/// `Locale::from_bcp47("…")`, and `"tag".parse`. A list made only of tag strings
/// counts every one. A tag string opening a tuple (`("en-US", …)`) is a catalog
/// table row, not a locale list, and is not counted.
fn locale_literals(list: &str) -> usize {
    let consts = list
        .match_indices("Locale::")
        .filter(|(i, _)| {
            let rest = &list[i + "Locale::".len()..];
            rest.starts_with("from_bcp47(\"")
                || rest.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
        })
        .count();
    let mut strings = Vec::new();
    let bytes = list.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let end = list[i + 1..]
                .find('"')
                .map(|e| i + 1 + e)
                .unwrap_or(bytes.len());
            let before = list[..i].trim_end();
            strings.push((
                &list[i + 1..end.min(list.len())],
                before.ends_with('('),
                list[end.min(list.len())..]
                    .trim_start_matches('"')
                    .trim_start()
                    .starts_with(".parse"),
            ));
            i = end + 1;
        } else {
            i += 1;
        }
    }
    let parsed = strings
        .iter()
        .filter(|(s, _, parse)| *parse && tag_like(s))
        .count();
    let all_tags = !strings.is_empty()
        && strings
            .iter()
            .all(|(s, in_tuple, _)| tag_like(s) && !in_tuple)
        && list.split(',').filter(|e| !e.trim().is_empty()).count() == strings.len();
    consts
        + parsed
        + if all_tags && strings.len() >= 2 {
            strings.len()
        } else {
            0
        }
}

/// Every bracketed list (no nested brackets) of a production source, with its
/// line, comments stripped and any `#[cfg(test)]` tail cut.
fn bracket_lists(src: &str) -> Vec<(usize, String)> {
    let body = src.split("#[cfg(test)]").next().unwrap_or("");
    let lexed = xtask::walk::lex(body).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (i, ch) in code.char_indices() {
        match ch {
            '[' => open = Some(i),
            ']' => {
                if let Some(o) = open.take() {
                    out.push((
                        code[..o].matches('\n').count() + 1,
                        code[o + 1..i].to_string(),
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

fn rust_sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {dir:?}: {e}")) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=the shipped locales are read from the catalog table, never written as a second list
#[test]
fn no_locale_list_outside_a_catalog_table() {
    let workspace_root =
        xtask::walk::workspace_root(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
            .expect("source audit workspace");
    let workspace = xtask::roster::load(&workspace_root).expect("actual non-test Cargo targets");
    let test_only: std::collections::BTreeSet<_> =
        xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("compiler-declared source ownership")
            .into_iter()
            .collect();
    let production = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/page_content.rs")
        .canonicalize()
        .expect("production page view");
    let fixture = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/cowriter_gap_checks.rs")
        .canonicalize()
        .expect("test fixture module");
    assert!(
        !test_only.contains(&production),
        "the new production widget remains audited"
    );
    assert!(
        test_only.contains(&fixture),
        "only a provably test-only external module is excluded"
    );
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in ["openapp", "openapp-i18n", "openapp-widgets"] {
        rust_sources(&crates.join(krate).join("src"), &mut files);
    }
    assert!(
        files.len() > 100,
        "the scan found the three crates' sources ({} files)",
        files.len()
    );
    let mut findings = Vec::new();
    for file in &files {
        if test_only.contains(&file.canonicalize().expect("audited source")) {
            continue;
        }
        let src = std::fs::read_to_string(file).expect("read source");
        if src.contains("fn shipped_available_locales") {
            findings.push(format!(
                "{}: `shipped_available_locales` is back — the negotiation set is \
                 `negotiation_locales` of the installed catalogs",
                file.display()
            ));
        }
        for (line, list) in bracket_lists(&src) {
            let n = locale_literals(&list);
            if n >= 2 {
                findings.push(format!(
                    "{}:{line}: a list of {n} locale literals `[{}]` — derive it from a catalog \
                     table (`negotiation_locales` / `static_root_locales`)",
                    file.display(),
                    list.trim()
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-85 source arm]\n{}",
        findings.join("\n")
    );
}

/// The detector's own witness: it flags the removed list and the shapes a
/// second list would take, and passes a catalog table row.
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm-witness; mechanism=the source arm's detector is not vacuous
#[test]
fn the_source_arm_detects_a_second_list() {
    for (src, want) in [
        (
            r#"vec!["en".parse().unwrap_or(Locale::EN_US), Locale::AR]"#,
            true,
        ),
        (r#"vec![Locale::EN_US, Locale::FR]"#, true),
        (r#"&["en", "de", "fr"]"#, true),
        (
            r#"[Locale::from_bcp47("de"), Locale::from_bcp47("fr")]"#,
            true,
        ),
        (
            r#"&[("en-US", include_str!("a.ftl")), ("de", include_str!("b.ftl"))]"#,
            false,
        ),
        (r#"vec![initial]"#, false),
        (r#"["px", 3]"#, false),
    ] {
        let flagged = bracket_lists(src)
            .iter()
            .any(|(_, l)| locale_literals(l) >= 2);
        assert_eq!(flagged, want, "detector on {src}");
    }
}

// ── Catalogs on disk (the one door, a watched directory) ─────────────────

/// The app's disk catalogs: they translate the dialog's Cancel (an app override
/// of a widget key) and NOT its Apply — Apply must come from the bundled widget
/// catalogs layered under them.
const DISK_EN: &str = "form-dialog-cancel = Stop\napp-title = Notes\n";
const DISK_DE: &str = "form-dialog-cancel = Abbruch\napp-title = Notizen\n";

fn disk_catalogs(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("w585-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (tag, text) in [("en-US", DISK_EN), ("de", DISK_DE)] {
        std::fs::create_dir_all(dir.join(tag)).expect("mkdir");
        std::fs::write(dir.join(tag).join("app.ftl"), text).expect("write");
    }
    dir
}

fn watched_app(dir: &std::path::Path) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
        .translations(Catalogs::watched(dir, [locale("en-US"), locale("de")]));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn set_os(h: &mut HeadlessHarness<WidgetApp>, primary: &str) {
    h.env().set_system_locales(vec![locale(primary)]);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn expect_labels(
    h: &HeadlessHarness<WidgetApp>,
    what: &str,
    want: &[&str],
    failures: &mut Vec<String>,
) {
    let labels = cancel_labels(h);
    for w in want {
        if !labels.iter().any(|l| l == w) {
            failures.push(format!("{what}: {w:?} is not rendered — labels {labels:?}"));
        }
    }
}

/// Disk catalogs for English and German: the translator follows the active
/// locale — de-AT reads the German override and the bundled German Apply; a
/// live switch to en-GB and back follows.
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-disk; mechanism=an on-disk translator follows the active locale and keeps the bundled layer under the app's catalogs
#[test]
fn disk_catalogs_follow_the_active_locale() {
    on_main(|| {
        let dir = disk_catalogs("follow");
        let mut h = watched_app(&dir);
        let mut failures = Vec::new();
        for (primary, want) in [
            ("de-AT", ["Abbruch", "Anwenden"]),
            ("en-GB", ["Stop", "Apply"]),
            ("de-AT", ["Abbruch", "Anwenden"]),
        ] {
            set_os(&mut h, primary);
            expect_labels(&h, &format!("OS [{primary}]"), &want, &mut failures);
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failures.is_empty(), "[w5-85 disk]\n{}", failures.join("\n"));
    });
}

/// A `.ftl` edit reloaded with GERMAN active: the edited German string renders,
/// the bundled German Apply is still under it (the reload rebuilt the same
/// layering), the app still counts as declared, and its negotiation set is
/// unchanged (fr-FR and ja-JP fall back to English although the framework
/// bundles both, de-AT is served).
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-hot-reload; mechanism=a reload rebuilds the same layering and keeps the declared negotiation set
#[test]
fn a_reload_with_german_active_keeps_the_layers_and_the_set() {
    on_main(|| {
        let dir = disk_catalogs("reload");
        let mut h = watched_app(&dir);
        set_os(&mut h, "de-AT");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let edited = "form-dialog-cancel = Abbruch (neu)\napp-title = Notizen\n";
        std::fs::write(dir.join("de").join("app.ftl"), edited).expect("edit");
        let start = std::time::Instant::now();
        let mut last_write = start;
        while !cancel_labels(&h).iter().any(|l| l == "Abbruch (neu)")
            && start.elapsed() < std::time::Duration::from_secs(30)
        {
            let _ = h.tick();
            if last_write.elapsed() >= std::time::Duration::from_secs(2) {
                std::fs::write(dir.join("de").join("app.ftl"), edited).expect("edit");
                last_write = std::time::Instant::now();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut failures = Vec::new();
        expect_labels(
            &h,
            "after the reload (de-AT active)",
            &["Abbruch (neu)", "Anwenden"],
            &mut failures,
        );
        if openapp_i18n::installed_translator_is_default() {
            failures.push("after the reload the translator counts as the FRAMEWORK default — the declaration was lost".into());
        }
        for (primary, want_active, want) in [
            ("fr-FR", "en", ["Stop", "Apply"]),
            ("ja-JP", "en", ["Stop", "Apply"]),
            ("de-AT", "de-AT", ["Abbruch (neu)", "Anwenden"]),
        ] {
            set_os(&mut h, primary);
            let active =
                openapp_i18n::strings_locale_signal().map(|s| s.get().as_bcp47().to_string());
            let ok = match want_active {
                "en" => active
                    .as_deref()
                    .is_some_and(|a| a.split('-').next() == Some("en")),
                w => active.as_deref() == Some(w),
            };
            if !ok {
                failures.push(format!(
                    "after the reload, OS [{primary}] activates {active:?}, want {want_active:?}"
                ));
            }
            expect_labels(
                &h,
                &format!("after the reload, OS [{primary}]"),
                &want,
                &mut failures,
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            failures.is_empty(),
            "[w5-85 reload]\n{}",
            failures.join("\n")
        );
    });
}

/// The negotiation set from a directory equals the one from the same catalogs
/// as static tables: over a spread of OS lists, both apps activate the same
/// locale.
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-equivalence; mechanism=one door, one negotiation rule for static and disk catalogs
#[test]
fn a_directory_and_static_tables_negotiate_the_same_set() {
    const OS: &[&str] = &["fr-FR", "de-AT", "de-CH", "en-GB", "ja-JP", "ar-EG", "de"];
    fn actives(mut h: HeadlessHarness<WidgetApp>) -> Vec<String> {
        OS.iter()
            .map(|primary| {
                set_os(&mut h, primary);
                openapp_i18n::strings_locale_signal()
                    .map(|s| s.get().as_bcp47().to_string())
                    .unwrap_or_default()
            })
            .collect()
    }
    on_main(|| {
        let dir = disk_catalogs("same-set");
        let from_dir = actives(watched_app(&dir));
        let app = WidgetApp::new(|| WidgetApp::root(form_dialog(Signal::new(true), NoFields)))
            .translations(&[&[("en-US", DISK_EN), ("de", DISK_DE)][..]]);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let from_static = actives(h);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            from_dir, from_static,
            "[w5-85 same set] OS {OS:?}: a directory activates {from_dir:?}, the same catalogs as static tables {from_static:?}"
        );
    });
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
