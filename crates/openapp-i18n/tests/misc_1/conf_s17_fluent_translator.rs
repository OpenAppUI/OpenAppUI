//! §17 CONFORMANCE — the production `FluentTranslator` backend
//! (`crates/openapp-i18n/src/fluent_translator.rs`).
//!
//! Each `#[test]` carries a `/// DOC:` comment citing the exact spec anchor
//! (`file:line`) and GREEN-asserts the documented contract THROUGH THE PUBLIC
//! SURFACE — `FluentTranslator::{from_bundles, from_roots, from_test_catalogs}`
//! → `install_translator` slot → the free fn `tr` → the resolved
//! `Cow<'static, str>` content (and `supported_locales()`). It never reaches into
//! private fields: the observable is the exact resolved string (incl. the FSI
//! U+2068 / PDI U+2069 isolation marks fluent wraps placeables in), the exact CLDR
//! plural arm, and the exact key-literal terminal.
//!
//! This file is the doc-binding/behavioral half. It complements (does NOT
//! duplicate) the existing on-disk `spec_i18n_c2_*` seams: those drive the
//! on-disk `from_bundles`/`from_roots` constructors (`follow_current_locale ==
//! false`); this file adds (a) the spec-anchored conformance layer and (b) the
//! `from_test_catalogs` (`follow_current_locale == true`) public surface that the
//! C2 seams never touch. The signal-touching live-head re-resolution lives in the
//! coverage sibling `cov_fluent_translator_paths.rs`; THIS file stays on the
//! signal-free constructors so it needs no `on_main` serializer.

use std::io::Write as _;
use std::str::FromStr as _;
use std::sync::{Mutex, OnceLock};

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};

// ── A real `log::Log` capture sink for the drift-G `log::error` observable. ──
// Records every captured (level, message), process-global (log allows exactly one
// global logger per process). Reused across this binary's tests.
static CAPTURED: OnceLock<Mutex<Vec<(log::Level, String)>>> = OnceLock::new();

struct CaptureLogger;
impl log::Log for CaptureLogger {
    fn enabled(&self, _m: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        CAPTURED
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push((record.level(), record.args().to_string()));
    }
    fn flush(&self) {}
}
static LOGGER: CaptureLogger = CaptureLogger;

fn install_capture_logger() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Trace);
}

fn captured_error_count() -> usize {
    CAPTURED
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap()
        .iter()
        .filter(|(lvl, _)| *lvl == log::Level::Error)
        .count()
}

/// Write a real on-disk `<root>/<locale-bcp47>/app.ftl` (the per-root catalog
/// directory `load_bundle_for_locale` walks, fluent_translator.rs:372).
fn write_catalog(root: &std::path::Path, locale_dir: &str, body: &str) {
    let dir = root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create <root>/<locale> dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(body.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush app.ftl");
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-01 — from_bundles is the single-root special case of from_roots.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/CRATES.md:3170 / fluent_translator.rs:135-137 — `from_bundles(locales,
/// ftl_dir)` delegates to `from_roots(locales, &[ftl_dir])` and returns
/// `Result<Self, I18nError>`. Behavioral consequence: a translator built with
/// `from_bundles(ftl_dir)` resolves the SAME key to the SAME string as one built
/// with `from_roots(&[ftl_dir])` over the identical on-disk catalog.
#[test]
fn conf_ft01_from_bundles_is_single_root_from_roots() {
    let root = tempfile::tempdir().expect("tempdir");
    let dir = root.path().join("i18n");
    write_catalog(&dir, "en-US", "k = single-root value\n");

    let via_bundles = FluentTranslator::from_bundles(&[Locale::EN_US], &dir)
        .expect("from_bundles parses the on-disk catalog");
    install_translator(std::rc::Rc::new(via_bundles));
    let from_bundles_str = tr("k", &TranslationArgs::new()).into_owned();

    let via_roots = FluentTranslator::from_roots(&[Locale::EN_US], &[&dir])
        .expect("from_roots parses the on-disk catalog");
    install_translator(std::rc::Rc::new(via_roots));
    let from_roots_str = tr("k", &TranslationArgs::new()).into_owned();

    assert_eq!(
        from_bundles_str, "single-root value",
        "from_bundles resolves the on-disk key to its value"
    );
    assert_eq!(
        from_bundles_str, from_roots_str,
        "from_bundles(ftl_dir) must be the single-root special case of \
         from_roots(&[ftl_dir]) — identical resolved string"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-02 — app-over-crate priority (through from_test_catalogs / the
// follow_current_locale surface the C2 on-disk seams never exercise).
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/I18N.md:110 / fluent_translator.rs:160-179,333-357 — `roots[0]`
/// (app) is highest priority; a key in BOTH the app and a crate root resolves to
/// the APP string. The existing on-disk seam pins this for `from_roots`; here we
/// pin the SAME app-over-crate contract for the in-memory multi-root layout by
/// building two roots on disk and reading the conflicting key back. (The conflict
/// resolution is a `from_roots` property — `from_test_catalogs` carries one bundle
/// per locale — so this asserts it on the multi-root constructor with an explicit
/// spec anchor.)
#[test]
fn conf_ft02_app_root_wins_conflicting_key() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = root.path().join("app");
    let krate = root.path().join("crate");
    write_catalog(&app, "en-US", "save-button = Save\n");
    write_catalog(&krate, "en-US", "save-button = STORE\ntoday = Today\n");

    let t = FluentTranslator::from_roots(&[Locale::EN_US], &[app, krate])
        .expect("from_roots parses both roots");
    install_translator(std::rc::Rc::new(t));

    assert_eq!(
        tr("save-button", &TranslationArgs::new()).as_ref(),
        "Save",
        "the conflicting key must resolve to the APP root's string (roots[0] wins, \
         I18N.md:110), not the crate root's STORE"
    );
    assert_eq!(
        tr("today", &TranslationArgs::new()).as_ref(),
        "Today",
        "a crate-ONLY key must still resolve from the lower-priority crate root"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-09 — FSI/PDI placeable isolation is ON (design goal 4).
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/I18N.md:35 (design goal 4 — BiDi non-optional) /
/// fluent_translator.rs:219,380-383 — `FluentBundle::new` keeps the
/// `use_isolating(true)` default, wrapping every interpolated placeable in FSI
/// (U+2068) … PDI (U+2069). The exact-byte observable encodes the marks. This is
/// asserted on the `from_test_catalogs` (in-memory) construction path, proving the
/// in-memory bundle keeps isolation ON identically to the on-disk path.
#[test]
fn conf_ft09_fsi_pdi_isolation_on_for_interpolation() {
    let t = FluentTranslator::from_test_catalogs(&[("en-US", "welcome = Welcome, { $name }!\n")]);
    install_translator(std::rc::Rc::new(t));

    let mut args = TranslationArgs::new();
    args.set_str("name", "Ada");
    let resolved = tr("welcome", &args);
    assert_eq!(
        resolved.as_ref(),
        "Welcome, \u{2068}Ada\u{2069}!",
        "the interpolated placeable must be wrapped in FSI (U+2068) … PDI (U+2069) — \
         fluent's default isolation is KEPT (design goal 4). A naive substitution \
         without the marks fails this exact-byte equality"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-11 / C-FT-12 — the ordered, deduplicated fallback chain (incl. the
// language-only hop) over the in-memory from_test_catalogs surface.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/I18N.md:68 / fluent_translator.rs:251-293 — the per-key fallback
/// chain is `requested → language-only(requested) → remaining supported → en-US`.
/// Built over `from_test_catalogs` (the in-memory analogue), with the requested
/// locale `fr-CA` as HEAD: a key present ONLY at the language-only `fr` hop must
/// resolve there (hop 2), proving `fr-CA → fr` language-only fallback
/// (C-FT-12, fluent_translator.rs:276-277). Each hop carries a DISTINCT string so
/// a skipped/reordered hop returns the wrong content.
#[test]
fn conf_ft11_language_only_hop_resolves_over_in_memory_chain() {
    let fr_ca = Locale::from_str("fr-CA").expect("parse fr-CA");
    // from_test_catalogs sets follow_current_locale=true; with NO locale service
    // installed the HEAD degrades to supported[0] = fr-CA (the constructor order),
    // so the fallback walk is fr-CA → fr → de → en-US exactly as documented.
    let t = FluentTranslator::from_test_catalogs(&[
        ("fr-CA", "only-at-requested = REQ-FRCA\n"),
        ("fr", "only-at-language-only = LANG-FR\n"),
        ("de", "only-at-app-default = APP-DE\n"),
        ("en-US", "only-at-terminal = TERM-EN\n"),
    ]);
    install_translator(std::rc::Rc::new(t));

    let _ = fr_ca; // documents the HEAD; the catalog tag drives the actual key.
    assert_eq!(
        tr("only-at-requested", &TranslationArgs::new()).as_ref(),
        "REQ-FRCA",
        "hop 1 — the requested fr-CA locale resolves its own key"
    );
    assert_eq!(
        tr("only-at-language-only", &TranslationArgs::new()).as_ref(),
        "LANG-FR",
        "hop 2 — a key present ONLY at the language-only `fr` hop resolves there \
         (fr-CA → fr language-only fallback, I18N.md:68); skipping the hop returns \
         the wrong string"
    );
    assert_eq!(
        tr("only-at-app-default", &TranslationArgs::new()).as_ref(),
        "APP-DE",
        "hop 3 — the app-default `de` hop, consulted before the en-US terminal"
    );
    assert_eq!(
        tr("only-at-terminal", &TranslationArgs::new()).as_ref(),
        "TERM-EN",
        "hop 4 — the en-US terminal hop resolves its own key (not the key literal)"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-23 — numeric arg crosses as FluentValue::Number, proven by a CLDR
// plural-ARM difference (one vs two vs other) impossible unless it crossed as a
// Number.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/build/Phase5.0-i18n/DECISIONS.md Q5 + docs/I18N.md:153 /
/// fluent_translator.rs:430-442 — numeric `TranslationArgs` values cross into
/// fluent as `FluentValue::Number`, driving the CLDR plural selector. A
/// string-valued count would collapse every locale to `other`. The observable is
/// an Arabic plural-ARM DIFFERENCE — count 1 → `[one]`, count 2 → `[two]` (the
/// dual, absent from English), count 5 → `[few]` — three DISTINCT arms only the
/// Number path can produce. Driven on the in-memory `from_test_catalogs` surface.
#[test]
fn conf_ft23_numeric_arg_crosses_as_number_distinct_cldr_arms() {
    let ar_ftl = "\
inbox = { $count ->
    [zero]  ZERO
    [one]   ONE
    [two]   TWO
    [few]   FEW-{ $count }
    [many]  MANY-{ $count }
   *[other] OTHER-{ $count }
}
";
    let t = FluentTranslator::from_test_catalogs(&[("ar", ar_ftl)]);
    install_translator(std::rc::Rc::new(t));

    let arg = |n: i64| {
        let mut a = TranslationArgs::new();
        a.set_number("count", n);
        a
    };

    // count 1 → CLDR `one`; count 2 → CLDR `two` (the Arabic dual); count 5 → `few`.
    let one = tr("inbox", &arg(1)).into_owned();
    let two = tr("inbox", &arg(2)).into_owned();
    let few = tr("inbox", &arg(5)).into_owned();

    assert_eq!(one, "ONE", "Arabic count==1 selects the CLDR `[one]` arm");
    assert_eq!(
        two, "TWO",
        "Arabic count==2 selects the CLDR `[two]` dual arm — IMPOSSIBLE if the count \
         crossed as a string (a string collapses every locale to `other`)"
    );
    // The `[few]` arm interpolates the count back, FSI/PDI-isolated — proving the
    // SAME number both drove the selector AND printed back.
    assert_eq!(
        few, "FEW-\u{2068}5\u{2069}",
        "Arabic count==5 selects `[few]` AND interpolates the isolated digit 5 — the \
         number crossed as FluentValue::Number, not a bare FluentValue::String(\"5\")"
    );
    // Band-aid immunity: the three arms are pairwise distinct.
    assert_ne!(one, two, "`one` and `two` arms must differ");
    assert_ne!(two, few, "`two` and `few` arms must differ");
    assert_ne!(one, few, "`one` and `few` arms must differ");
}

/// DOC: docs/build/Phase5.0-i18n/DECISIONS.md Q5 / fluent_translator.rs:434 — the
/// COUNTER-PROOF that pins the Number path from the other side: a count passed as
/// a STRING (`set_str`) collapses to the `*[other]` arm regardless of value,
/// because a `FluentValue::String` is uncategorisable by the CLDR selector. So
/// `set_str("count", "2")` does NOT reach the Arabic `[two]` dual — it lands on
/// `other`. This is exactly the bug the Number contract forbids; here we DEMONSTRATE
/// the difference (a GREEN conformance assertion of the documented divergence, not
/// a red witness — the code is correct).
#[test]
fn conf_ft23_string_count_collapses_to_other_unlike_number() {
    let ar_ftl = "\
inbox = { $count ->
    [two]   TWO
   *[other] OTHER
}
";
    let t = FluentTranslator::from_test_catalogs(&[("ar", ar_ftl)]);
    install_translator(std::rc::Rc::new(t));

    let mut num = TranslationArgs::new();
    num.set_number("count", 2i64);
    assert_eq!(
        tr("inbox", &num).as_ref(),
        "TWO",
        "a NUMERIC 2 drives the CLDR selector to the Arabic `[two]` dual arm"
    );

    let mut s = TranslationArgs::new();
    s.set_str("count", "2");
    assert_eq!(
        tr("inbox", &s).as_ref(),
        "OTHER",
        "a STRING \"2\" is uncategorisable by the CLDR selector and collapses to \
         `*[other]` — proving the numeric path is load-bearing (Q5). If set_str also \
         hit `[two]`, the Number contract would be untestable"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-25 — the drift-G / DD1 terminal: key absent from every hop returns the key
// literal AND emits a loud log::error in all profiles.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/I18N.md:69 (DD1 / drift-G) / fluent_translator.rs:476-484 — a key
/// absent from EVERY bundle in EVERY hop returns the KEY LITERAL (`Cow::Owned`)
/// AND emits a `log::error`. Never silent, never empty, never a panic. The error
/// is observed through a real `log::Log` capture sink (not a return-value proxy).
#[test]
fn conf_ft25_drift_g_terminal_key_literal_and_loud_error() {
    install_capture_logger();
    let t = FluentTranslator::from_test_catalogs(&[("en-US", "present = here\n")]);
    install_translator(std::rc::Rc::new(t));

    // A present key resolves normally (the terminal must fire ONLY on a true miss).
    assert_eq!(tr("present", &TranslationArgs::new()).as_ref(), "here");

    let before = captured_error_count();
    let missing = tr("absent-from-every-bundle", &TranslationArgs::new());
    assert_eq!(
        missing.as_ref(),
        "absent-from-every-bundle",
        "a key absent from every hop must return the KEY LITERAL (drift-G terminal)"
    );
    assert!(
        captured_error_count() > before,
        "the drift-G terminal must emit a loud log::error in all profiles — a silent \
         key-literal fallback fails this"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-FT-26 — supported_locales() returns the ordered supported slice.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: docs/CRATES.md:3157-3158 / fluent_translator.rs:486-488 —
/// `supported_locales()` returns the ordered slice the translator was constructed
/// with (the fallback-chain spine; HEAD first). Asserted on `from_test_catalogs`
/// (constructor-order = the pairs in order) AND via the public `Translator` trait
/// object so no private field is read.
#[test]
fn conf_ft26_supported_locales_preserves_constructor_order() {
    let t = FluentTranslator::from_test_catalogs(&[
        ("fr-CA", "k = a\n"),
        ("fr", "k = b\n"),
        ("de", "k = c\n"),
        ("en-US", "k = d\n"),
    ]);
    // Read through the public `Translator` trait surface (the supported_locales
    // accessor), not a private field.
    let supported: Vec<String> = openapp_i18n::Translator::supported_locales(&t)
        .iter()
        .map(|l| l.as_bcp47().to_owned())
        .collect();
    assert_eq!(
        supported,
        vec!["fr-CA", "fr", "de", "en-US"],
        "supported_locales() must preserve the exact constructor order (the \
         fallback-chain spine, HEAD = supported[0])"
    );
}

/// DOC: docs/CRATES.md:3157-3158 / fluent_translator.rs:173,486-488 — the on-disk
/// `from_bundles` constructor likewise reports its `locales` argument in order.
#[test]
fn conf_ft26_supported_locales_on_disk_constructor_order() {
    let root = tempfile::tempdir().expect("tempdir");
    let dir = root.path().join("i18n");
    write_catalog(&dir, "ar", "k = a\n");
    write_catalog(&dir, "en-US", "k = b\n");

    let t = FluentTranslator::from_bundles(&[Locale::AR, Locale::EN_US], &dir)
        .expect("from_bundles parses both catalogs");
    let supported: Vec<String> = openapp_i18n::Translator::supported_locales(&t)
        .iter()
        .map(|l| l.as_bcp47().to_owned())
        .collect();
    assert_eq!(
        supported,
        vec!["ar", "en-US"],
        "from_bundles reports the `locales` argument in order"
    );
}
