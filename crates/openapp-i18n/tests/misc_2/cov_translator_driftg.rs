//! COVERAGE — the NO-TRANSLATOR-INSTALLED drift-G path (the assigned 92% gap).
//!
//! GOVERNING SPEC: I18N.md §2 / I18N.md:69 (DD1/drift-G terminal contract: an
//! absent key → the KEY LITERAL + a LOUD `log::error` in ALL build profiles,
//! never a silent id, never a panic, never an empty string) + INDEX.md:267-273
//! (R5) + CRATES.md:3266 (Crate-18 test #1 driver).
//!
//! This file is the dedicated owner of `translate()`'s `None` arm
//! (translator.rs:253-258) + the whole `missing_key_fallback` fn
//! (translator.rs:275-281). The existing conformance witness
//! (`spec_i18n_c2_translator_install_and_conformance.rs`) ALWAYS installs a
//! `FluentTranslator` first, so it exercises the installed-but-all-bundles-miss
//! path INSIDE the impl, never the free-fn `None` branch — and it asserts only a
//! `>` error-count delta, never an EXACT `+1`. This file fills both gaps.
//!
//! INVARIANT — this test BINARY installs NO translator, EVER. Every assertion
//! reads `translate`/`tr` with an empty slot. cargo runs each `#[test]` on its own
//! fresh OS thread, and the install slot is a `thread_local!`, so even if some
//! other test in another binary installed something, THIS binary's threads start
//! with an empty slot. We additionally never call `install_translator` here, so
//! the `None` arm is guaranteed reachable.
//!
//! This module does NOT touch the openapp-signals runtime, so it does NOT use the
//! `on_main()` serializer.

use std::borrow::Cow;
use std::sync::{Mutex, OnceLock};

use openapp_i18n::{tr, translate, TranslationArgs};

// ── A real `log::Log` capture sink — the band-aid-immune observable for the
//    drift-G `log::error`. Records every (level, message). `log` permits exactly
//    one global logger per process, so this is installed once for the binary. The
//    drift-G contract is "emit a log::error", which we observe by COUNTING the
//    Error-level records this sink captured (NOT a return value / trace proxy). ──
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
    // Idempotent: `set_logger` fails if a logger is already installed; in this
    // single-test binary we are the sole installer. Calling it from each test is
    // safe because only the FIRST succeeds and the rest see Err(()) (ignored).
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Trace);
}

fn captured() -> std::sync::MutexGuard<'static, Vec<(log::Level, String)>> {
    CAPTURED
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap()
}

/// Count Error-level records whose message contains `needle`. Used by the exact
/// per-call-count assertion so it is immune to OTHER tests concurrently pushing
/// their own (differently-keyed) Error records into the shared global sink — we
/// count only the records produced by OUR unique key.
fn captured_error_count_for(needle: &str) -> usize {
    captured()
        .iter()
        .filter(|(lvl, msg)| *lvl == log::Level::Error && msg.contains(needle))
        .count()
}

// ─────────────────────────────────────────────────────────────────────────────

/// COVERAGE + BUG-HYP-1 — drift-G no-translator RETURN VALUE
/// (translator.rs:253-258 `None` arm + :275-281 `missing_key_fallback`): with NO
/// translator installed, `translate(key)` returns the VERBATIM key literal as a
/// `Cow::Owned`. A borrowed Cow, a constant, an empty string, or a mangled key
/// all fail. I18N.md:69.
#[test]
fn translate_no_translator_returns_verbatim_key_literal_owned() {
    let key = "this.key.exists.in.no.bundle";
    let resolved = translate(key, &TranslationArgs::new());
    assert_eq!(
        resolved.as_ref(),
        key,
        "with no translator installed, translate(key) must return the verbatim key literal \
         (drift-G terminal contract); got {:?}",
        resolved.as_ref()
    );
    assert!(
        matches!(resolved, Cow::Owned(_)),
        "the no-translator fallback returns Cow::Owned(key.to_owned()), not a borrowed Cow \
         (translator.rs:280)"
    );
    // It is byte-equal to the input key, including any dots/dashes — not trimmed,
    // lowercased, or otherwise transformed.
    assert_eq!(resolved.into_owned(), key.to_owned());
}

/// COVERAGE + BUG-HYP-2 — drift-G EXACTLY +1 error per missing call
/// (translator.rs:268-281: `missing_key_fallback` is authored ONCE so the delta
/// is exactly +1 per call). Fixes the conformance witness's `>` weakness with an
/// EXACT `== before + 1`, and proves two calls → exactly +2. CRATES.md:3266.
#[test]
fn translate_no_translator_emits_exactly_one_error_per_call() {
    install_capture_logger();

    // Use a UNIQUE key substring and count ONLY the Error records mentioning it, so
    // the exact +1/+2 delta is immune to other tests' concurrent (differently-keyed)
    // records on the shared global sink. (`missing_key_fallback` formats the key into
    // the message, so each call adds exactly one record naming this key.)
    let unique = "absent.key.exact-count.7b21ef";

    let before = captured_error_count_for(unique);
    assert_eq!(
        before, 0,
        "the unique key has not been logged before this test"
    );

    let _ = translate(unique, &TranslationArgs::new());
    let after_one = captured_error_count_for(unique);
    assert_eq!(
        after_one, 1,
        "ONE missing translate() must emit EXACTLY ONE log::error for this key (not zero, not two)"
    );

    // A second missing call of the SAME key adds exactly one more → exactly 2.
    let _ = translate(unique, &TranslationArgs::new());
    let after_two = captured_error_count_for(unique);
    assert_eq!(
        after_two, 2,
        "two missing translate() calls emit EXACTLY two log::error records for this key"
    );
}

/// COVERAGE + BUG-HYP-3 — drift-G emits at `Level::Error` (not Warn/Info) and the
/// message names the key. The contract is a LOUD error, not a quiet warn. We
/// snapshot the captured records, fire one missing call, and assert the NEW record
/// is at `Level::Error` and mentions the key. translator.rs:276-279.
#[test]
fn translate_no_translator_logs_at_error_level_naming_the_key() {
    install_capture_logger();

    // A UNIQUE key no other test uses, so we can scan the global sink for ITS
    // record without racing on other tests' records (non-gated tests also push
    // records, so we match on this exact unique key rather than a positional
    // window).
    let key = "loud.absent.key.unique.5f3a9c";
    let _ = translate(key, &TranslationArgs::new());

    let recs = captured();
    // The fallback emits exactly one record naming this key; it MUST be at Error
    // level (never Warn/Info/Debug) — the "loud in ALL profiles" contract. Any
    // record mentioning OUR unique key must be Error level.
    let matching: Vec<&(log::Level, String)> =
        recs.iter().filter(|(_, msg)| msg.contains(key)).collect();
    assert!(
        !matching.is_empty(),
        "a missing key must produce a captured log record naming {key:?}"
    );
    for (lvl, msg) in matching {
        assert_eq!(
            *lvl,
            log::Level::Error,
            "the drift-G fallback must log at Level::Error (loud in ALL profiles), got {lvl:?}"
        );
        assert!(
            msg.contains(key),
            "the error message must name the absent key {key:?}; got {msg:?}"
        );
    }
}

/// COVERAGE + BUG-HYP-3 — the no-translator path NEVER panics. A refactor that
/// `expect()`s the slot or otherwise aborts would break a `tr` issued before
/// install. We call `translate` with an empty slot inside `catch_unwind` and
/// assert it returns Ok (no panic) with the key literal. INDEX.md:267-273 (R5:
/// loudly degrade rather than abort).
#[test]
fn translate_no_translator_does_not_panic() {
    let key = "no.panic.absent.key";
    let outcome = std::panic::catch_unwind(|| translate(key, &TranslationArgs::new()).into_owned());
    assert!(
        outcome.is_ok(),
        "translate() with no translator installed must NOT panic (it loudly degrades)"
    );
    assert_eq!(
        outcome.unwrap(),
        key,
        "and the no-panic path returns the key literal"
    );
}

/// COVERAGE + BUG-HYP-9 — `tr` and `translate` are byte-identical on the
/// NO-TRANSLATOR path too (R6: `tr` is a pure alias of `translate`,
/// translator.rs:263-266). The conformance witness only proves this WITH a
/// translator installed; this proves it for the empty slot. INDEX.md:273.
#[test]
fn tr_and_translate_byte_identical_on_no_translator_path() {
    let key = "alias.parity.absent.key";
    let args = TranslationArgs::new();
    let via_translate = translate(key, &args).into_owned();
    let via_tr = tr(key, &args).into_owned();
    assert_eq!(
        via_tr, via_translate,
        "tr() and translate() must be byte-identical on the no-translator path (R6 alias)"
    );
    assert_eq!(via_tr, key, "and both return the key literal");
}

/// COVERAGE — the no-translator fallback ignores `args` entirely (the key literal
/// is returned regardless of how many args are populated): a key absent from every
/// bundle resolves to the key, never an arg value. Pins that the fallback does not
/// accidentally substitute an arg or change behavior based on args.
#[test]
fn translate_no_translator_ignores_args_returns_key() {
    let key = "args.ignored.absent.key";
    let mut args = TranslationArgs::new();
    args.set_str("name", "Ada").set_number("count", 99u64);
    let resolved = translate(key, &args);
    assert_eq!(
        resolved.as_ref(),
        key,
        "the no-translator fallback returns the key literal regardless of populated args"
    );
}

/// COVERAGE — an EMPTY key on the no-translator path returns the empty string
/// (the key literal IS the empty string), not a panic and not some placeholder.
/// Boundary input for `missing_key_fallback`. The drift-G contract says "return
/// the key literal"; the empty-key edge returns "" faithfully.
#[test]
fn translate_no_translator_empty_key_returns_empty_string() {
    let resolved = translate("", &TranslationArgs::new());
    assert_eq!(
        resolved.as_ref(),
        "",
        "an empty key returns the empty key literal verbatim (not a placeholder/panic)"
    );
    assert!(matches!(resolved, Cow::Owned(_)));
}
