//! INTENTIONAL RED — C2 translator install + Fluent conformance (CRATES.md Crate-18 test #1).
//!
//! Card: Phase5.0-i18n C2 (`Translator` trait + `FluentTranslator` + `install_translator`/`tr`
//! free-fn slot). Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//! Gap: crates/openapp-i18n/src/lib.rs:1-8 — the crate is the 8-line Phase-0 placeholder
//! (empty `[dependencies]`, no `translator.rs`, no `fluent_translator.rs`, no `error.rs`, no
//! `tr`/`install_translator`/`Translator`/`FluentTranslator`/`TranslationArgs` public surface).
//!
//! ── EXPECTED TO FAIL until Phase5.0-i18n C2 ──────────────────────────────────────────────
//! This witness drives the FULL PRODUCTION lookup path that every later consumer (C3's `tr!`
//! macro expansion, C8's widget strings, C9's hot-reload) inherits:
//!
//!     install_translator(std::rc::Rc::new(FluentTranslator::from_bundles(&[en_us], <tempdir>)))
//!         → the thread_local owner-ThreadId-guarded REPLACEABLE slot
//!         → tr("welcome", args{name:"Ada"})            // the free fn — NEVER an internal method
//!         → FluentTranslator bundle resolution         // real on-disk i18n/en-US/app.ftl
//!         → resolved `Cow<'static, str>`               // the observable
//!
//! WHY RED (greenfield C2 — the production lookup path does not exist yet):
//!   C2 is the FIRST witness against the 8-line placeholder crate; at HEAD this file fails to
//!   COMPILE (E0432: `install_translator`/`tr`/`FluentTranslator`/`TranslationArgs` absent from
//!   `openapp_i18n`'s root, `Locale` absent from `openapp_geo`'s root). That compile-gap IS the
//!   debt this gate tracks: the entire install→slot→bundle→`tr` seam is unbuilt. It flips to a
//!   *behavioral* RED-then-GREEN only once C2a/C2b create the symbols; the assertions below are
//!   authored to be the genuine downstream observables the instant the seam links.
//!   To COMPILE-AND-RUN this witness, C2's execution card must add three DEV-deps to
//!   `crates/openapp-i18n/Cargo.toml [dev-dependencies]` (intentionally NOT added by this
//!   planning step, which only creates the witness file):
//!       openapp-geo = { workspace = true }   # the Q1 `Locale` (lands in C1)
//!       log         = { workspace = true }   # D3-permitted; assertion (3)'s capture sink
//!       tempfile    = { workspace = true }   # real on-disk .ftl tempdir
//!
//! WHAT THE ASSERTIONS OBSERVE (genuine downstream, band-aid-immune — AP#15):
//!   The observable is the EXACT resolved string CONTENT read out of the production free fn,
//!   not a return-value/trace/NextWake proxy:
//!     (1) interpolation — fluent wraps the `{ $name }` placeable in its DEFAULT bidi ISOLATING
//!         marks FSI (U+2068) … PDI (U+2069), so `welcome` resolves to the exact byte sequence
//!         "Welcome, \u{2068}Ada\u{2069}!". A stub that returns the key, a constant, or does a
//!         naive `{name}`→"Ada" substitution WITHOUT the isolates FAILS this exact-equality.
//!     (2) determinism (CRATES.md:3130 test #1) — two calls are BYTE-IDENTICAL. A non-deterministic
//!         resolver (HashMap iteration leaking into output, per-call re-isolation drift) FAILS.
//!     (3) drift-G terminal contract — a key absent from EVERY bundle returns the KEY LITERAL and
//!         emits a `log::error`. The error emission is observed via a real `log::Log` capture sink
//!         (not a return value). A stub that returns the key but stays SILENT, or one that panics /
//!         returns empty / returns the en-US default message, FAILS.
//!
//! All three assert against REAL on-disk catalogs written by this test into a real `tempfile`
//! tempdir, so the witness cannot be band-aided by an in-memory shim that skips the
//! `.ftl` parse / bundle-build / format_pattern path C2b must wire.
//!
//! GREENS ON: C2a's `translator.rs` slot + free-fn `tr()` routing PLUS C2b's `FluentTranslator`
//! `.ftl` parse/resolution — the full install→slot→bundle→format path. No production file
//! OUTSIDE crates/openapp-i18n changes (greenfield wiring); prereqs consumed = C0 (fluent "0.17"
//! pin) + C1 (`openapp_geo::Locale` + the `to_langid` bridge).
//!
//! AP#18 REVERT-REPLAY: once C2 greens this, reverting C2a's free-fn slot OR C2b's
//! format_pattern-with-isolates must re-RED it (the resolved string loses the FSI/PDI marks or the
//! `tr` symbol disappears). Greenability is structural: the planned `install_translator`→slot→
//! `FluentTranslator::translate` path terminates exactly in the `Cow<str>` this test reads.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions. It is an
//! intentional RED acceptance gate on `main` and STAYS RED until C2 lands the real wiring; its RED
//! status is NOT a CI failure to "fix" by editing the test (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main are the point").

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};

use std::io::Write as _;
use std::sync::{Mutex, OnceLock};

// The exact source-language catalog from docs/I18N.md § 3 ("Message Catalog Format — Fluent"):
//   welcome = Welcome, { $name }!
// `{ $name }` is a fluent *placeable*; fluent-bundle's default `use_isolating(true)` brackets a
// non-builtin placeable in FSI (U+2068) … PDI (U+2069). The literal here is byte-for-byte what
// the production resolver must emit for `name = "Ada"`.
const APP_FTL: &str = "save-button = Save\nwelcome = Welcome, { $name }!\n";

/// Expected resolved `welcome` with `name = "Ada"`, INCLUDING the FSI/PDI isolating marks fluent
/// wraps every placeable in by default. This exact sequence is the band-aid-immune observable.
const EXPECTED_WELCOME: &str = "Welcome, \u{2068}Ada\u{2069}!";

// ── A real `log::Log` capture sink for assertion (3)'s drift-G `log::error` observable. ──
// Records every captured (level, message). Installed once, process-global (log allows exactly one
// global logger). The witness asserts a record at `Level::Error` was emitted for the absent key.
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
    // `set_logger` is fallible if another logger is already installed; in this single-test binary
    // we are the sole installer, so a clean install is expected.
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

#[test]
fn install_then_tr_resolves_real_ftl_with_isolates_deterministically_and_missing_key_logs() {
    install_capture_logger();

    // Write a REAL on-disk i18n/en-US/app.ftl into a tempdir — the production
    // `FluentTranslator::from_bundles` walks `i18n/<locale>/*.ftl` (I18N.md:77), so the catalog
    // must exist on disk; an in-memory shim that skips the parse/bundle-build path cannot satisfy
    // this. tempfile auto-cleans on drop at end of test.
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let en_dir = root.path().join("i18n").join("en-US");
    std::fs::create_dir_all(&en_dir).expect("create i18n/en-US");
    let mut f = std::fs::File::create(en_dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(APP_FTL.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush app.ftl");

    // ── Drive the FULL production path: from_bundles → install_translator (slot) → free-fn tr. ──
    // `Locale::EN_US` is the const constructor the Q1 decision names
    // (docs/build/Phase5.0-i18n/DECISIONS.md § Q1); C1 lands it in `openapp-geo`.
    let en_us = Locale::EN_US;
    let translator = FluentTranslator::from_bundles(&[en_us], root.path().join("i18n"))
        .expect("FluentTranslator::from_bundles parses the real on-disk en-US/app.ftl");
    install_translator(std::rc::Rc::new(translator));

    // (1) INTERPOLATION incl. FSI/PDI isolates — read out of the FREE FN tr(), the exact path
    //     C3/C8 use. A stub returning the key, a constant, or a naive substitution WITHOUT the
    //     isolating marks fails this exact-equality.
    let mut args = TranslationArgs::new();
    args.set_str("name", "Ada");
    let resolved = tr("welcome", &args);
    assert_eq!(
        resolved.as_ref(),
        EXPECTED_WELCOME,
        "tr(\"welcome\", {{name: Ada}}) must resolve the on-disk .ftl to \
         \"Welcome, \\u{{2068}}Ada\\u{{2069}}!\" (fluent's default FSI/PDI placeable isolation); \
         got {:?}",
        resolved.as_ref()
    );

    // (2) DETERMINISM (CRATES.md:3130 test #1) — repeated calls are BYTE-IDENTICAL.
    let again = tr("welcome", &args);
    assert_eq!(
        resolved.as_ref(),
        again.as_ref(),
        "repeated tr() of the same key+args must be byte-identical (deterministic resolution)"
    );

    // (3) DRIFT-G terminal contract — a key absent from EVERY bundle returns the KEY LITERAL and
    //     emits a `log::error`. Snapshot the error count, call tr() with an absent key, assert the
    //     literal AND that a NEW error record was captured.
    let errors_before = captured_error_count();
    let missing = tr("this-key-exists-in-no-bundle", &TranslationArgs::new());
    assert_eq!(
        missing.as_ref(),
        "this-key-exists-in-no-bundle",
        "a key absent from every bundle must return the key literal (drift-G terminal contract)"
    );
    assert!(
        captured_error_count() > errors_before,
        "an absent key must emit a log::error (drift-G terminal contract); a stub that returns the \
         key but stays silent fails this"
    );
}
