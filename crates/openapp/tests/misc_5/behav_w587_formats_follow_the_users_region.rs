//! **Formats follow the user's region** (card `w5-87`, ruled option 3).
//!
//! The FORMAT locale is derived: the strings locale's language (and script and
//! extensions) with the USER's region. An English-only app on a Swiss system
//! shows English strings and Swiss numbers and dates (en-CH); an Arabic user of
//! an English app reads Latin digits (en-EG, English data); the layout direction
//! follows the strings. Numbers printed inside translated strings (Fluent)
//! follow the format locale too.
//!
//! RED before the card: formats followed the negotiated STRINGS locale as a
//! whole — an English-only app on a Swiss system negotiated en-US and formatted
//! en-US.
//!
//! The user's region is the OS region setting when the platform reports one,
//! else the first preferred language's region; the OS setting wins (ruling b).
//! With no region known the format locale IS the strings locale — the state
//! every other headless test runs in. Two source arms pin the two roles: one
//! place pairs a language with a region (`format_locale_for`), and every reader
//! of either locale is rostered by file.
//!
//! Driven through the umbrella `WidgetApp` and the headless system-locale and
//! system-region seams.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::Accessible as _;
use std::cell::RefCell;

use openapp::{
    column, date_picker, number_field, CalendarDate, WidgetApp, BUNDLED_WIDGET_CATALOGS,
};
use openapp_geo::{LayoutDirection, Locale, Size};
use openapp_platform::app::App;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point, WindowId};
use openapp_signals::Signal;

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 240.0,
};

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// Which catalogs the app declares.
#[derive(Clone, Copy)]
enum Catalogs {
    /// None: the app speaks its development language (English) only (w5-85).
    English,
    /// The framework's bundled catalogs.
    Bundled,
    /// German only.
    German,
}

const GERMAN_ONLY: &[(&str, &str)] = &[("de", "w587-probe = Probe\n")];

thread_local! {
    /// The text the NumberField's embedded text field binds and paints (the
    /// field of the app last built on this thread).
    static FIELD_TEXT: RefCell<Option<openapp::ReadSignal<String>>> = const { RefCell::new(None) };
}

/// An app with a NumberField (1 234 567.891, three decimals) and a DatePicker
/// (4 March 2026, shown in the medium date style), labelled "N" and "D".
fn app(catalogs: Catalogs) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        let field = number_field(Signal::new(Some(1_234_567.891_f64))).precision(3);
        FIELD_TEXT.with(|slot| *slot.borrow_mut() = Some(field.text_signal_for_test()));
        WidgetApp::root(
            column().child(field.accessibility_label("N")).child(
                date_picker(Signal::new(Some(CalendarDate {
                    year: 2026,
                    month: 3,
                    day: 4,
                })))
                .accessibility_label("D"),
            ),
        )
    });
    let app = match catalogs {
        Catalogs::English => app,
        Catalogs::Bundled => app.translations(&[BUNDLED_WIDGET_CATALOGS]),
        Catalogs::German => app.translations(&[GERMAN_ONLY]),
    };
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

fn shown(h: &HeadlessHarness<WidgetApp>, label: &str) -> String {
    h.find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .and_then(|n| n.node.value)
        .unwrap_or_else(|| panic!("`{label}` publishes a value"))
}

fn on_system(h: &mut HeadlessHarness<WidgetApp>, languages: &[&str]) {
    h.env()
        .set_system_locales(languages.iter().map(|t| locale(t)).collect());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// 4 March 2026 in the short date style, under the live format locale.
fn short_date() -> String {
    let locale = openapp_i18n::format_locale_signal()
        .expect("the umbrella installed a locale service")
        .peek();
    let date = door::date::DateTime::new(
        door::date::CalendarDate::from_ymd(2026, 3, 4),
        door::date::Time::from_hms(14, 5, 0),
    );
    door::date::format(&date, &locale, door::date::DateStyle::Short)
}

/// The text the NumberField's embedded text field paints.
fn painted() -> String {
    FIELD_TEXT.with(|slot| slot.borrow().as_ref().expect("an app was built").peek())
}

/// At rest, the field's painted text, its accessibility value and the picker's
/// value are the expected ones — the painted text and the AX value agree.
fn expect(
    failures: &mut Vec<String>,
    what: &str,
    h: &HeadlessHarness<WidgetApp>,
    number: &str,
    date: &str,
) {
    let (n, d, p) = (shown(h, "N"), shown(h, "D"), painted());
    if n != number || d != date {
        failures.push(format!(
            "{what}: the field shows {n:?} and the picker {d:?}, want {number:?} and {date:?}"
        ));
    }
    if p != n {
        failures.push(format!(
            "{what}: the field paints {p:?} while its accessibility value is {n:?}"
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=an English-only app on a Swiss system formats as en-CH: English strings, the user's region for numbers and dates
#[test]
fn an_english_app_formats_for_a_swiss_user() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["de-CH"]);
        let mut failures = Vec::new();
        expect(
            &mut failures,
            "languages [de-CH], an English app",
            &h,
            "1'234'567.891",
            "4 Mar 2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 Swiss]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=an Arabic user of an English app reads Latin digits and a left-to-right window: the format locale is English for the user's region — World English (en-001), as CLDR has no en-EG — the direction follows the strings
#[test]
fn an_arabic_user_of_an_english_app_reads_latin_digits() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["ar-EG"]);
        let mut failures = Vec::new();
        // A region without an English pair formats as World English.
        expect(
            &mut failures,
            "languages [ar-EG], an English app",
            &h,
            "1,234,567.891",
            "4 Mar 2026",
        );
        let short = short_date();
        if short != "04/03/2026" {
            failures.push(format!("languages [ar-EG], an English app: the short date is {short:?}, want \"04/03/2026\" (en-001)"));
        }
        let direction = h
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .expect("the main window")
            .direction();
        if direction != LayoutDirection::Ltr {
            failures.push(format!(
                "the window's direction is {direction:?}, want Ltr (the strings are English)"
            ));
        }
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 Arabic user]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a new user region (the languages' region, then the OS region setting) re-formats the fields live through the live redraw gate, the strings unchanged
#[test]
fn a_new_region_reformats_live() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["de-CH"]);
        for _ in 0..4 {
            let _ = h.advance_live(std::time::Duration::from_millis(16));
        }
        let mut failures = Vec::new();
        expect(&mut failures, "Swiss", &h, "1'234'567.891", "4 Mar 2026");
        // The gate's control: with nothing changed it schedules no frame, so a
        // painted frame below is the region change's own.
        if h.advance_live(std::time::Duration::from_millis(16)).painted {
            failures.push(
                "the live gate paints with nothing changed — the leg cannot see a missed frame"
                    .to_owned(),
            );
        }
        // The `App` seam, not `h.env()`: the env seam ticks (a forced paint)
        // before returning, which would hide the live gate's decision.
        App::set_headless_system_locales(h.app_mut(), vec![locale("de-DE")]);
        let frame = h.advance_live(std::time::Duration::from_millis(16));
        if !frame.painted {
            failures.push(
                "the live gate painted nothing after the languages' region changed".to_owned(),
            );
        }
        expect(
            &mut failures,
            "German region, same English strings",
            &h,
            "1.234.567,891",
            "4 Mar 2026",
        );
        // The OS region setting alone, the languages unchanged.
        App::set_headless_system_region(h.app_mut(), Some("CH".to_owned()));
        let frame = h.advance_live(std::time::Duration::from_millis(16));
        if !frame.painted {
            failures
                .push("the live gate painted nothing after the region setting changed".to_owned());
        }
        expect(
            &mut failures,
            "region setting CH, same English strings",
            &h,
            "1'234'567.891",
            "4 Mar 2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(failures.is_empty(), "[w5-87 live]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a German app on a Japanese-region system formats German (de-JP takes German data): the format locale is the strings language with the user's region, never the user's first preference as a whole
#[test]
fn a_german_app_on_a_japanese_system_formats_german() {
    on_main(|| {
        let mut h = app(Catalogs::German);
        on_system(&mut h, &["ja-JP", "de-DE"]);
        let mut failures = Vec::new();
        expect(
            &mut failures,
            "languages [ja-JP, de-DE], a German app",
            &h,
            "1.234.567,891",
            "04.03.2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 German app]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a number printed inside a translated string follows the format locale: an English app on a Swiss system says "1'234'567 items"
#[test]
fn a_number_inside_a_string_follows_the_users_region() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["de-CH"]);
        let mut args = openapp_i18n::TranslationArgs::new();
        args.set_number("count", 1_234_567_i64);
        let readout = openapp_i18n::translate("collection-readout-size", &args)
            .replace(['\u{2068}', '\u{2069}'], "");
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert_eq!(
            readout, "1'234'567 items",
            "[w5-87 Fluent] an English app on a Swiss system"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the format locale keeps the served preference's Unicode extensions: an Arabic user who chose Latin digits (ar-EG-u-nu-latn) reads Latin digits in an Arabic app
#[test]
fn a_chosen_numbering_system_is_kept() {
    on_main(|| {
        let mut h = app(Catalogs::Bundled);
        on_system(&mut h, &["ar-EG-u-nu-latn"]);
        let number = shown(&h, "N");
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            !number
                .chars()
                .any(|c| ('\u{0660}'..='\u{0669}').contains(&c))
                && number.contains("234"),
            "[w5-87 extensions] ar-EG-u-nu-latn shows {number:?}, want Latin digits"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=with no region known the format locale is the strings locale: a French user (languages [fr], no region) of an app with French strings formats French
#[test]
fn with_no_region_the_format_locale_is_the_strings_locale() {
    on_main(|| {
        let mut h = app(Catalogs::Bundled);
        on_system(&mut h, &["fr"]);
        let mut failures = Vec::new();
        expect(
            &mut failures,
            "languages [fr], no region",
            &h,
            "1\u{202F}234\u{202F}567,891",
            "4 mars 2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 no region]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the OS region setting wins over the languages' region for formats (ruling b), re-formats on its own, and falls back to the first language's region when withdrawn; a malformed region reads as none
#[test]
fn the_region_setting_wins_over_the_languages_region() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["en-GB"]);
        let mut failures = Vec::new();
        expect(
            &mut failures,
            "languages [en-GB], no region setting",
            &h,
            "1,234,567.891",
            "4 Mar 2026",
        );
        h.env().set_system_region(Some("CH"));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "languages [en-GB], region setting CH",
            &h,
            "1'234'567.891",
            "4 Mar 2026",
        );
        h.env().set_system_region(Some("DE"));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let n = shown(&h, "N");
        if n != "1.234.567,891" {
            failures.push(format!("languages [en-GB], region setting DE: the field shows {n:?}, want \"1.234.567,891\""));
        }
        h.env().set_system_region(Some("Swiss"));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "a malformed region setting reads as none",
            &h,
            "1,234,567.891",
            "4 Mar 2026",
        );
        h.env().set_system_region(None);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "the region setting withdrawn",
            &h,
            "1,234,567.891",
            "4 Mar 2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 region setting]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=invariant-arm; mechanism=format_locale_for keeps the strings locale's language, script and everything after the region (variants, -u- extensions), replaces only the region, and answers the strings locale itself for no region
#[test]
fn the_format_locale_keeps_language_script_and_extensions() {
    let mut failures = Vec::new();
    for (strings, region, want) in [
        ("en-US", Some("CH"), "en-CH"),
        ("en", Some("CH"), "en-CH"),
        ("en-US", None, "en-US"),
        ("fr", None, "fr"),
        ("ar-EG-u-nu-latn", Some("DE"), "ar-DE-u-nu-latn"),
        ("ar-u-nu-latn", Some("EG"), "ar-EG-u-nu-latn"),
        ("zh-Hant-TW", Some("HK"), "zh-Hant-HK"),
        ("sr-Latn", Some("RS"), "sr-Latn-RS"),
        ("es", Some("419"), "es-419"),
        ("ca-ES-valencia", Some("AD"), "ca-AD-valencia"),
    ] {
        let got = openapp::format_locale_for(&locale(strings), region);
        if got.as_bcp47() != want {
            failures.push(format!(
                "format_locale_for({strings}, {region:?}) = {}, want {want}",
                got.as_bcp47()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-87 format_locale_for]\n{}",
        failures.join("\n")
    );
}

/// Every production source file of the workspace (`crates/*/src/**/*.rs`), as
/// (workspace-relative path, code lines with comments blanked by the one lexer).
fn production_sources() -> Vec<(String, Vec<(usize, String)>)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    let mut stack: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("crates"))
        .expect("read crates/")
        .flatten()
        .map(|e| e.path().join("src"))
        .filter(|p| p.is_dir())
        .collect();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a src dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("read a source file");
                let code = xtask::walk::lex(&text)
                    .expect("source-presence input must lex")
                    .without_comments()
                    .lines()
                    .enumerate()
                    .map(|(n, l)| (n + 1, l.to_owned()))
                    .filter(|(_, l)| !l.trim().is_empty())
                    .collect();
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, code));
            }
        }
    }
    out.sort();
    out
}

/// The files allowed to pair a language with a region, with the reason.
const PAIRING_ROSTER: &[(&str, &str)] = &[(
    "crates/openapp-i18n/src/locale_service.rs",
    "format_locale_for pairs the strings language with the user's region; refresh_region reads the first preference's region as the region input",
)];

/// Region input extraction is distinct from composing a language/region tag.
/// Only the existing top-level native input helper may read a region outside
/// the canonical pairing file; opaque macro reads cannot acquire that exemption.
fn detect_locale_pairing(file: &str, source: &str) -> (bool, Vec<String>) {
    use syn::visit::{self, Visit};

    #[derive(Default)]
    struct Words {
        language: bool,
        region: bool,
    }
    impl<'ast> Visit<'ast> for Words {
        fn visit_ident(&mut self, ident: &'ast syn::Ident) {
            let word = ident.to_string().to_ascii_lowercase();
            self.language |= word.contains("lang");
            self.region |= word.contains("region") || word.contains("country");
        }
        fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
            let word = literal.value().to_ascii_lowercase();
            self.language |= word.contains("lang");
            self.region |= word.contains("region") || word.contains("country");
        }
    }
    fn opaque_region_reads(mut cursor: syn::buffer::Cursor<'_>) -> usize {
        let mut reads = 0;
        while !cursor.eof() {
            if let Some((punct, after_dot)) = cursor.punct()
                && punct.as_char() == '.'
                && let Some((ident, after_name)) = after_dot.ident()
                && ident == "region"
                && let Some((inside, _, _, _)) = after_name.any_group()
                && inside.eof()
            {
                reads += 1;
            }
            if let Some((inside, _, _, after)) = cursor.any_group() {
                reads += opaque_region_reads(inside);
                cursor = after;
            } else if let Some((_, after)) = cursor.token_tree() {
                cursor = after;
            } else {
                break;
            }
        }
        reads
    }
    struct Detector {
        rostered: bool,
        next_root_input: bool,
        input: bool,
        function: String,
        evidence: bool,
        findings: Vec<String>,
    }
    impl Detector {
        fn read(&mut self, extraction: bool) {
            self.evidence = true;
            if !self.rostered && !extraction {
                self.findings.push(format!(
                    "{}: .region() read outside the exact region-input function",
                    self.function
                ));
            }
        }
        fn compose(&mut self) {
            self.evidence = true;
            if !self.rostered {
                self.findings.push(format!(
                    "{}: language/region composition outside format_locale_for",
                    self.function
                ));
            }
        }
    }
    impl<'ast> Visit<'ast> for Detector {
        fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
            let input = std::mem::take(&mut self.next_root_input);
            let old_input = std::mem::replace(&mut self.input, input);
            let old_function =
                std::mem::replace(&mut self.function, function.sig.ident.to_string());
            visit::visit_item_fn(self, function);
            self.function = old_function;
            self.input = old_input;
        }
        fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
            let old_input = std::mem::replace(&mut self.input, false);
            let old_function =
                std::mem::replace(&mut self.function, function.sig.ident.to_string());
            visit::visit_impl_item_fn(self, function);
            self.function = old_function;
            self.input = old_input;
        }
        fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
            let old_input = std::mem::replace(&mut self.input, false);
            let old_function =
                std::mem::replace(&mut self.function, function.sig.ident.to_string());
            visit::visit_trait_item_fn(self, function);
            self.function = old_function;
            self.input = old_input;
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "region" && call.args.is_empty() {
                self.read(self.input);
            }
            if call.method == "push_str" {
                let mut words = Words::default();
                visit::visit_expr_method_call(&mut words, call);
                if words.language && words.region {
                    self.compose();
                }
            }
            visit::visit_expr_method_call(self, call);
        }
        fn visit_macro(&mut self, item: &'ast syn::Macro) {
            let name = item.path.segments.last().unwrap().ident.to_string();
            let tokens = item.tokens.to_string().to_ascii_lowercase();
            if matches!(name.as_str(), "format" | "write" | "concat")
                && tokens.contains("lang")
                && (tokens.contains("region") || tokens.contains("country"))
            {
                self.compose();
            }
            let buffer = syn::buffer::TokenBuffer::new2(item.tokens.clone());
            for _ in 0..opaque_region_reads(buffer.begin()) {
                self.read(false);
            }
        }
    }
    let parsed = syn::parse_file(source).expect("valid production source or detector fixture");
    let mut detector = Detector {
        rostered: PAIRING_ROSTER.iter().any(|(path, _)| *path == file),
        next_root_input: false,
        input: false,
        function: "<module>".to_owned(),
        evidence: false,
        findings: Vec::new(),
    };
    for item in &parsed.items {
        detector.next_root_input = file == "crates/openapp-platform-services/src/locale.rs"
            && matches!(item, syn::Item::Fn(function) if function.sig.ident == "formatting_region_from_tag");
        detector.visit_item(item);
    }
    (detector.evidence, detector.findings)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=invariant-arm; mechanism=only exact region-input extraction is accepted; composition and reads in similarly named, unrelated, nested or quoted-function contexts remain rejected
#[test]
fn region_input_detector_keeps_composition_and_other_reads_rejected() {
    let path = "crates/openapp-platform-services/src/locale.rs";
    let extraction =
        "pub fn formatting_region_from_tag(locale: Locale) { let region = locale.region(); }";
    assert!(detect_locale_pairing(path, extraction).1.is_empty());
    assert!(
        !detect_locale_pairing("crates/other/src/locale.rs", extraction)
            .1
            .is_empty()
    );
    for source in [
        "pub fn formatting_region_from_tag(locale: Locale, language: &str) { let region = locale.region(); format!(\"{language}-{region}\"); }",
        "pub fn formatting_region_from_tag(locale: Locale, language: &str) { let region = locale.region(); format!(\n\"{}-{}\",\nlanguage,\nregion\n); }",
        "pub fn formatting_region_from_tag_extra(locale: Locale) { locale.region(); }",
        "pub fn unrelated(locale: Locale) { locale.region(); }",
        "mod nested { pub fn formatting_region_from_tag(locale: Locale) { locale.region(); } }",
        "pub fn formatting_region_from_tag(locale: Locale) { fn nested(locale: Locale) { locale.region(); } }",
        "impl Other { fn formatting_region_from_tag(&self, locale: Locale) { locale.region(); } }",
        "fn unrelated(locale: Locale) { /* fn formatting_region_from_tag() { */ let text = r#\"}} fn formatting_region_from_tag() {\"#; locale.region(); }",
        "fn unrelated() { quote! { fn formatting_region_from_tag(locale: Locale) { locale.region(); } } }",
    ] {
        assert!(
            !detect_locale_pairing(path, source).1.is_empty(),
            "rejected fixture: {source}"
        );
    }
    let literals = "fn unrelated() { let text = r#\"fn formatting_region_from_tag() { locale.region(); }}\"#; /* locale.region() */ }";
    assert!(
        detect_locale_pairing(path, literals).1.is_empty(),
        "comments and literals are not executable reads"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=tag composition stays in the canonical pairing roster; the exact native input helper may extract a region but may not compose a tag
#[test]
fn only_format_locale_for_pairs_a_language_with_a_region() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut findings = Vec::new();
    let mut seen = Vec::new();
    for (file, _) in production_sources() {
        let source = std::fs::read_to_string(root.join(&file)).expect("production source");
        let (pairs, violations) = detect_locale_pairing(&file, &source);
        findings.extend(
            violations
                .into_iter()
                .map(|finding| format!("{file}: {finding}")),
        );
        if PAIRING_ROSTER.iter().any(|(path, _)| *path == file) {
            seen.push(file.clone());
            if !pairs {
                findings.push(format!(
                    "{file}: rostered as the pairing place but pairs nothing — stale roster entry"
                ));
            }
        }
    }
    for (file, _) in PAIRING_ROSTER {
        if !seen.iter().any(|source| source == file) {
            findings.push(format!("{file}: rostered but not found"));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-87 one pairing place]\n{}",
        findings.join("\n")
    );
}

/// The direct STRINGS-locale readers, with the reason each reads it.
const STRINGS_READERS: &[(&str, &str)] = &[
    ("crates/openapp-i18n/src/locale_service.rs", "the definition"),
    ("crates/openapp-i18n/src/lib.rs", "the re-export"),
    ("crates/openapp/src/lib.rs", "the umbrella re-export (explicit list since card api-globs-aliases; Was: the openapp_i18n::* glob, which named neither signal on a line)"),
    ("crates/openapp-i18n/src/fluent_translator.rs", "the catalog head: which catalog speaks follows the strings"),
    ("crates/openapp-widgets/src/correction_menu.rs", "the spell-check language is the strings language"),
    ("crates/openapp-i18n/src/hot_reload.rs", "reload pump re-fires the strings locale through its owning service"),
];

// The `tr!` lookup owns the locale dependency; keep both translated
// consumers and reject reintroduced hand-rolled reads.
const TRANSLATION_LOOKUP_READERS: &[&str] = &[
    "crates/openapp-widgets/src/find_bar.rs",
    "crates/openapp-widgets/src/form_dialog.rs",
];

/// Consumers that must delegate to the one tracked/untracked format resolver.
const FORMAT_DELEGATES: &[&str] = &[
    "crates/openapp-widgets/src/number/mod.rs",
    "crates/openapp-widgets/src/date_picker.rs",
    "crates/openapp-widgets/src/calendar_view.rs",
    "crates/openapp-widgets/src/time_picker.rs",
    "crates/openapp-widgets/src/date_time_picker.rs",
    "crates/openapp-widgets/src/numeric_domain.rs",
];

/// Direct FORMAT-locale readers and consumers of the shared resolver.
const FORMAT_READERS: &[(&str, &str)] = &[
    ("crates/openapp-i18n/src/locale_service.rs", "the definition"),
    ("crates/openapp-i18n/src/lib.rs", "the re-export"),
    ("crates/openapp/src/lib.rs", "the umbrella re-export (explicit list since card api-globs-aliases; Was: the openapp_i18n::* glob, which named neither signal on a line)"),
    ("crates/openapp-i18n/src/fluent_select.rs", "with_format_locale: the numbers inside translated strings"),
    (
        "crates/openapp-i18n/src/fluent_translator.rs",
        "the one sanctioned crossing: it picks the catalog by the strings and formats FTL numbers through fluent_select::with_format_locale",
    ),
    ("crates/openapp-widgets/src/format_locale.rs", "one explicit/tracked/untracked format-locale resolver"),
    ("crates/openapp-widgets/src/number/mod.rs", "NumberField display and parse"),
    ("crates/openapp-widgets/src/date_picker.rs", "DatePicker display"),
    ("crates/openapp-widgets/src/calendar_view.rs", "CalendarView month and weekday names"),
    ("crates/openapp-widgets/src/time_picker.rs", "TimePicker segments and spoken value (card w5-116)"),
    ("crates/openapp-widgets/src/date_time_picker.rs", "DateTimePicker group value (card w5-116)"),
    (
        "crates/openapp-widgets/src/numeric_domain.rs",
        "the one resolver a value-displaying widget reads (an explicit .locale, else the format locale): Slider / RangeSlider / Dial readouts, Badge counts, SheetView cells and row headers, RichDocArea page numerals (card w7-05)",
    ),
];

/// Files that read both on purpose.
const BOTH_ROLES: &[&str] = &[
    "crates/openapp-i18n/src/locale_service.rs",
    "crates/openapp-i18n/src/lib.rs",
    // The umbrella re-exports both signals by name (card api-globs-aliases).
    "crates/openapp/src/lib.rs",
    "crates/openapp-i18n/src/fluent_translator.rs",
];

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=no formatter reads the strings locale and no translator or direction reader reads the format locale: every reader of either locale is in its roster by file, the rosters are exact, and only the declared files read both
#[test]
fn formatters_read_the_format_locale_and_translators_the_strings_locale() {
    let mut findings = Vec::new();
    let mut seen_strings = Vec::new();
    let mut seen_lookups = Vec::new();
    let mut seen_format = Vec::new();
    for (file, code) in production_sources() {
        let mut reads_strings = None;
        let mut reads_format = None;
        let mut delegates_format = None;
        let mut formats = None;
        for (n, line) in &code {
            if (line.contains("strings_locale_signal") || line.contains(".strings_locale_signal()"))
                && reads_strings.is_none()
            {
                reads_strings = Some(*n);
            }
            if (line.contains("format_locale_signal")
                || line.contains(".format_locale()")
                || line.contains("with_format_locale"))
                && reads_format.is_none()
            {
                reads_format = Some(*n);
            }
            if line.contains("crate::format_locale::resolve(") && delegates_format.is_none() {
                delegates_format = Some(*n);
            }
            if [
                "format::number::format",
                "format::number::symbols",
                "format::date::format",
                "plural_category(",
            ]
            .iter()
            .any(|m| line.contains(m))
                && formats.is_none()
            {
                formats = Some(*n);
            }
        }
        if TRANSLATION_LOOKUP_READERS.contains(&file.as_str()) {
            seen_lookups.push(file.clone());
            if !code.iter().any(|(_, line)| line.contains("tr!(")) {
                findings.push(format!("{file}: translated consumer has no tr! lookup"));
            }
            if let Some(n) = reads_strings {
                findings.push(format!(
                    "{file}:{n}: redundant strings-locale read beside the tracked lookup"
                ));
            }
        }
        let delegate = FORMAT_DELEGATES.contains(&file.as_str());
        if delegate && delegates_format.is_none() {
            findings.push(format!(
                "{file}: format consumer no longer calls the shared resolver"
            ));
        }
        if delegate && reads_format.is_some() {
            findings.push(format!(
                "{file}: redundant direct format-locale read beside the shared resolver"
            ));
        }
        if delegates_format.is_some() && !delegate {
            findings.push(format!("{file}: unrostered shared format-locale consumer"));
        }
        let reads_format = reads_format.or(delegates_format);
        let in_strings = STRINGS_READERS.iter().any(|(f, _)| *f == file);
        let in_format = FORMAT_READERS.iter().any(|(f, _)| *f == file);
        let both = BOTH_ROLES.contains(&file.as_str());
        if let Some(n) = reads_strings {
            seen_strings.push(file.clone());
            if !in_strings {
                findings.push(format!(
                    "{file}:{n}: reads the strings locale but is not in the strings roster"
                ));
            }
            if let Some(f) = formats.filter(|_| !both) {
                findings.push(format!(
                    "{file}:{f}: a formatter in a file that reads the strings locale (line {n})"
                ));
            }
        }
        if let Some(n) = reads_format {
            seen_format.push(file.clone());
            if !in_format {
                findings.push(format!(
                    "{file}:{n}: reads the format locale but is not in the format roster"
                ));
            }
        }
        if let (Some(s), Some(f)) = (reads_strings, reads_format) {
            if !both {
                findings.push(format!(
                    "{file}: reads the strings locale (line {s}) and the format locale (line {f})"
                ));
            }
        }
    }
    for file in TRANSLATION_LOOKUP_READERS {
        if !seen_lookups.iter().any(|s| s == file) {
            findings.push(format!(
                "{file}: translated consumer rostered but not found"
            ));
        }
    }
    for (file, _) in STRINGS_READERS {
        if !seen_strings.iter().any(|s| s == file) {
            findings.push(format!(
                "{file}: in the strings roster but reads no strings locale — stale entry"
            ));
        }
    }
    for (file, _) in FORMAT_READERS {
        if !seen_format.iter().any(|s| s == file) {
            findings.push(format!(
                "{file}: in the format roster but reads no format locale — stale entry"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-87 two roles]\n{}",
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a region change during an edit leaves the edit untouched, and the committed number shows in the NEW format — ungrouped while the field keeps focus, grouped at rest, the painted text and the AX value agreeing
#[test]
fn an_edit_across_a_region_change_commits_in_the_new_format() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        on_system(&mut h, &["en-US"]);
        let mut failures = Vec::new();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "N";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let b = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .and_then(|n| n.bounds)
                .unwrap_or_else(|| panic!("`{label}` is laid out"));
            let pos = Point::new(
                b.origin.x + b.size.width / 3.0,
                b.origin.y + b.size.height / 2.0,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Character("a".to_owned());
            let __w606_input_2 = Modifiers::ACCELERATOR;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "2500".to_owned(),
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        App::set_headless_system_region(h.app_mut(), Some("DE".to_owned()));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if painted() != "2500" {
            failures.push(format!("the region change rewrote the edit in progress: the field paints {:?}, want \"2500\"", painted()));
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Enter;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if painted() != "2500,000" {
            failures.push(format!("committed, still focused: the field paints {:?}, want \"2500,000\" (en-DE, ungrouped while edited)", painted()));
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Tab;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        expect(
            &mut failures,
            "committed, then at rest",
            &h,
            "2.500,000",
            "4 Mar 2026",
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 edit across a region change]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=invariant-arm; mechanism=World English (owner's ruling): the strings language English with a known region that is not English's own and has no English pair in the data formats as en-001, extensions kept; a pair in the data, English's own region and no region keep their formats; other languages are untouched
#[test]
fn the_english_fallback_is_world_english() {
    let mut failures = Vec::new();
    for (strings, region, want) in [
        ("en", Some("EG"), "en-001"),
        ("en-US", Some("SA"), "en-001"),
        ("en-u-nu-arab", Some("EG"), "en-001-u-nu-arab"),
        ("en", Some("CH"), "en-CH"),
        ("en", Some("GB"), "en-GB"),
        ("en", Some("GU"), "en-GU"),
        ("en-GB", Some("US"), "en-US"),
        ("en", None, "en"),
        ("de", Some("JP"), "de-JP"),
        ("es", Some("EG"), "es-EG"),
    ] {
        let got = openapp::format_locale_for(&locale(strings), region);
        if got.as_bcp47() != want {
            failures.push(format!(
                "format_locale_for({strings}, {region:?}) = {}, want {want}",
                got.as_bcp47()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-87 World English]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=an English app formats by the user's region: [en-EG] reads World English (04/03/2026, 4 Mar 2026), [en-US] and [en] (no region) keep en's (3/4/26, Mar 4, 2026)
#[test]
fn an_english_user_formats_by_region() {
    on_main(|| {
        let mut h = app(Catalogs::English);
        let mut failures = Vec::new();
        for (languages, short, medium) in [
            (["en-EG"], "04/03/2026", "4 Mar 2026"),
            (["en-US"], "3/4/26", "Mar 4, 2026"),
            (["en"], "3/4/26", "Mar 4, 2026"),
        ] {
            on_system(&mut h, &languages);
            expect(
                &mut failures,
                &format!("languages {languages:?}"),
                &h,
                "1,234,567.891",
                medium,
            );
            let got = short_date();
            if got != short {
                failures.push(format!(
                    "languages {languages:?}: the short date is {got:?}, want {short:?}"
                ));
            }
        }
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-87 English by region]\n{}",
            failures.join("\n")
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

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=simulated locale inputs replace the native seed once, preserve explicit regions across language changes, and support either setter order
#[test]
fn simulated_locale_inputs_preserve_regions_in_both_setter_orders() {
    on_main(|| {
        let format_tag = || {
            openapp_i18n::format_locale_signal()
                .expect("live format locale")
                .get()
                .as_bcp47()
                .to_string()
        };
        for region_first in [false, true] {
            let mut h = app(Catalogs::English);
            if region_first {
                h.env().set_system_region(Some("CH"));
                h.env().set_system_locales(vec![locale("en-GB")]);
            } else {
                h.env().set_system_locales(vec![locale("en-GB")]);
                assert_eq!(
                    format_tag(),
                    "en-GB",
                    "first language simulation must clear the native region seed"
                );
                h.env().set_system_region(Some("CH"));
            }
            assert_eq!(
                format_tag(),
                "en-CH",
                "either first-setter order retains the explicit simulated region"
            );
            h.env().set_system_locales(vec![locale("en-US")]);
            assert_eq!(
                format_tag(),
                "en-CH",
                "later language simulation must preserve the explicit region"
            );
            h.env().set_system_region(None);
            assert_eq!(
                format_tag(),
                "en-US",
                "explicitly clearing region resumes language-region fallback"
            );
            h.env().set_system_locales(vec![locale("en-GB")]);
            assert_eq!(
                format_tag(),
                "en-GB",
                "later language fallback stays simulated"
            );
            drop(h);
            let mut registry = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut registry,
                openapp_i18n::__test_resets(),
            )
            .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after fixture teardown");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=native Windows locale refresh remains live while the simulated app has detached its native locale bridge
#[test]
#[cfg(windows)]
fn simulated_locale_inputs_ignore_later_native_locale_refreshes() {
    on_main(|| {
        use openapp_platform::windows::{
            message_window::setting_changes, msg_decode::SettingChange,
        };
        use openapp_platform_services::{windows::locale::WindowsLocaleSource, LocaleSource};
        use openapp_signals::{guarded_root_effect, SignalRuntime};
        use std::{cell::Cell, rc::Rc};

        let native = WindowsLocaleSource::new().expect("actual native locale provider");
        let native_region = native.region_signal();
        let native_locales = native.locales_signal();
        let initial_region = native_region.get();
        assert!(
            initial_region.is_some(),
            "this native Windows desktop must expose its actual formatting region"
        );
        let simulated = if initial_region.as_deref() == Some("CH") {
            "GB"
        } else {
            "CH"
        };
        let expected = format!("en-{simulated}");
        let refreshes = Rc::new(Cell::new(0));
        let count = refreshes.clone();
        let snapshot = native_region.clone();
        let observer = guarded_root_effect(move || {
            let _ = snapshot.get();
            count.set(count.get() + 1);
        });
        SignalRuntime::flush();
        assert_eq!(refreshes.get(), 1);

        let subscriptions = setting_changes().subscriber_count();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new(|| WidgetApp::root(column())));
        for _ in 0..3 {
            let _ = h.tick();
        }
        // Windows installs both locale and accessibility setting listeners.
        let mounted_subscriptions = setting_changes().subscriber_count();
        assert_eq!(mounted_subscriptions, subscriptions + 2);
        // An empty body keeps the count control independent of widget rebuilds.
        let effects = SignalRuntime::effect_count();
        let computations = SignalRuntime::computation_count();
        h.app_mut()
            .set_headless_system_region(Some(simulated.to_owned()));
        assert_eq!(
            SignalRuntime::effect_count(),
            effects - 1,
            "first simulation disposes the native bridge effect"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            computations - 1,
            "the bridge computation is removed"
        );
        assert_eq!(
            setting_changes().subscriber_count(),
            mounted_subscriptions,
            "native provider remains owned and live"
        );
        h.app_mut()
            .set_headless_system_locales(vec![locale("en-GB")]);
        assert_eq!(
            SignalRuntime::effect_count(),
            effects - 1,
            "later simulation does not dispose another effect"
        );
        assert_eq!(SignalRuntime::computation_count(), computations - 1);
        let format_tag = || {
            openapp_i18n::format_locale_signal()
                .unwrap()
                .get()
                .as_bcp47()
                .to_string()
        };
        assert_eq!(format_tag(), expected);
        // Safe native-channel notification drives the real provider's Win32 re-read.
        // Native owned-HWND message decoding is covered separately by svc-13 tests.
        setting_changes().fire(SettingChange {
            section: "intl".to_owned(),
        });
        SignalRuntime::flush();
        for _ in 0..3 {
            let _ = h.tick();
        }
        assert_eq!(refreshes.get(), 2, "native locale reads must remain active");
        assert_eq!(
            native_region.get(),
            initial_region,
            "actual OS region was not changed"
        );
        assert_eq!(
            native_locales.get(),
            openapp_platform_services::windows::locale::read_preferred_locales()
        );
        assert_eq!(
            format_tag(),
            expected,
            "native refresh must not overwrite the simulated app locale"
        );
        h.env().set_system_locales(vec![locale("en-US")]);
        assert_eq!(
            format_tag(),
            expected,
            "explicit simulated region survives later language changes"
        );
        drop((h, native, observer));
        // Strong native signal snapshots stay owned until after provider/observer cleanup.
        assert_eq!(native_region.get(), initial_region);
        let _ = native_locales.get();
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(&mut registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after fixture teardown");
    });
}
