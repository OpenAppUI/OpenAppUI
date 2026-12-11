//! HARDENING (airtight pass) — Phase 6 p6-08, the LIVE macOS `NSSpellChecker`
//! backend (`NSSpellCheckerProvider` + the D6 OS Add/Ignore delegates).
//!
//! These are the FIRST tests to actually EXERCISE the real FFI (every prior
//! spellcheck_worker test used Fake/FlagAll providers). They run only on
//! `#[cfg(all(target_os = "macos", feature = "spellcheck"))]` and drive the
//! process-shared `NSSpellChecker` directly. Each assertion is the literal OS
//! verdict / suggestion list — the band-aid-immune observable.
//!
//! ## Worklist bugs pinned here
//!
//! - **`supports_locale(EN_US)` must be true** — the framework-default locale
//!   resolves via the BCP-47 language-subtag fallback (`"en-us"` → matches the OS
//!   `"en"` dictionary). Pre-fix the strict full-tag membership returned false.
//! - **`os_ignore_word` must be effective** — ignore + check share ONE
//!   spell-document tag, so an ignored nonce stops being flagged on the SAME
//!   provider. Pre-fix ignore used tag 0 while the provider checked under a unique
//!   tag, so the ignore was silently invisible (D6 violation).
//! - **UTF-16↔UTF-8 range translation** on multibyte / accented words.
//! - **Autoreleasepool lifetime safety** — many repeated FFI calls stay sound
//!   (no UB / use-after-free; the per-call pool just bounds RSS).
//!
//! Note: `supports_locale`/`check_word` reflect the live OS dictionary state, so
//! assertions are restricted to facts that hold on any stock macOS (an `"en"`
//! dictionary is always present; `availableLanguages` always contains `"en"`).

use openapp_geo::Locale;
use openapp_text::{SpellCheckProvider, SystemSpellCheckerProvider, WordVerdict};

/// The process-shared system checker — the macOS `NSSpellChecker` backend.
fn shared() -> SystemSpellCheckerProvider {
    SystemSpellCheckerProvider::shared()
        .expect("macOS + spellcheck: the system checker is available")
}

// ── supports_locale subtag fallback (the framework-default bug) ──

#[test]
fn supports_locale_en_us_via_language_subtag_fallback() {
    let p = shared();
    // The framework default. The OS ships an "en" dictionary (no "en_US" entry),
    // so the language-subtag fallback must report EN_US supported. Pre-fix this
    // returned false (strict "en-us" full-tag membership found no match).
    assert!(
        p.supports_locale(&Locale::EN_US),
        "supports_locale(EN_US) must be true via the BCP-47 language-subtag \
         fallback — the OS has an 'en' dictionary even though there is no 'en_US' \
         entry. This is the public framework-default locale."
    );
    // The bare-language locale also resolves.
    assert!(
        p.supports_locale(&Locale::from_bcp47("en")),
        "supports_locale('en') must be true (exact OS-dictionary match)"
    );
}

#[test]
fn supports_locale_unknown_language_is_false_and_deterministic() {
    let p = shared();
    // A syntactically-valid but certainly-absent language ("zz" is unassigned).
    // Must be false (no en/zz dictionary) and must not panic — deterministic.
    let bogus = Locale::from_bcp47("zz");
    let a = p.supports_locale(&bogus);
    let b = p.supports_locale(&bogus);
    assert_eq!(a, b, "supports_locale must be deterministic");
    assert!(!a, "an unassigned language ('zz') must be unsupported");
}

#[test]
fn supports_locale_region_variant_resolves_via_subtag() {
    let p = shared();
    // A region the OS list very likely does NOT carry verbatim, but whose
    // language ("en") it does — must resolve via the subtag fallback. en-ZZ is a
    // private/unknown region over a known language.
    assert!(
        p.supports_locale(&Locale::from_bcp47("en-ZZ")),
        "an en-<unknown-region> locale resolves via the 'en' language subtag"
    );
}

// ── os_learn_word effectiveness (the D6 "Add to Dictionary" delegate) ──

/// RAII teardown that `unlearnWord:`s a learned nonce on drop — so this test
/// leaves NO residue in the user's SYSTEM-WIDE spell dictionary even if an
/// assertion panics mid-test. `learnWord:` (unlike the session-scoped
/// `ignoreWord:`) persists across launches, so undoing it is mandatory.
struct LearnGuard(&'static str);
impl Drop for LearnGuard {
    fn drop(&mut self) {
        use objc2_foundation::NSString;
        // SAFETY: `+sharedSpellChecker` returns the non-null, thread-callable
        // process-shared checker; `unlearnWord:` is the documented inverse of
        // `learnWord:` and `ns_word` is a valid `NSString`. Mirrors the SAFETY
        // contract of `os_learn_word` in spellcheck.rs.
        objc2::rc::autoreleasepool(|_pool| unsafe {
            let checker = objc2_app_kit::NSSpellChecker::sharedSpellChecker();
            let ns_word = NSString::from_str(self.0);
            checker.unlearnWord(&ns_word);
        });
    }
}

#[test]
fn os_learn_word_makes_a_nonce_correct_then_unlearn_restores() {
    // The D6 "Add to Dictionary" path: os_learn_word teaches the shared
    // NSSpellChecker a word system-wide (learnWord:), so the SAME shared provider
    // stops flagging it. Unlike Ignore, learnWord: is tag-independent and
    // persists — the LearnGuard unlearns it on drop to keep the system clean.
    //
    // This is the FIRST test to exercise os_learn_word at all (spellcheck.rs:411
    // was 0%-covered); the observable is the literal pre/post OS verdict, not a
    // return-value proxy (os_learn_word returns ()).
    //
    // A nonce no dictionary contains. Distinct from the ignore-test nonces so a
    // stray prior ignore can't mask the learn.
    let nonce = "qzvblarghkx";
    let p = shared();

    // Precondition: the nonce is flagged before it is learned.
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::MisSpelled,
        "the nonce must be flagged before it is learned (sanity precondition)"
    );

    // Learn it, arming the unlearn-on-drop guard FIRST so a panic in the
    // assertion below still restores the system dictionary.
    let _guard = LearnGuard(nonce);
    p.learn_word(nonce, &Locale::EN_US)
        .expect("the macOS learn is infallible");

    // The learned nonce must now be Correct on the shared provider (learnWord: is
    // system-wide, tag-independent — it takes effect on any checker).
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::Correct,
        "after os_learn_word the shared provider must NOT flag the learned nonce — \
         learnWord: is a system-wide dictionary add (D6 'Add to Dictionary')"
    );

    // Explicitly unlearn now (the guard would also do it on drop) and confirm the
    // delegate's effect is reversible — the nonce flags again. This proves the
    // post-learn Correct verdict was the LEARN's doing, not a pre-existing dict
    // entry, and leaves the system clean immediately.
    drop(_guard);
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::MisSpelled,
        "after unlearnWord: the nonce is flagged again — proving the Correct \
         verdict was caused by os_learn_word, and the system dictionary is clean"
    );
}

// ── os_ignore_word effectiveness (the D6 tag-mismatch bug) ──

#[test]
fn os_ignore_word_suppresses_on_same_provider_via_shared_tag() {
    // The default provider checks under the process-shared default tag; the
    // default os_ignore_word ignores under that SAME tag. So ignoring a misspelled
    // nonce must make the SAME provider stop flagging it. Pre-fix: ignore used tag
    // 0, the provider used a unique tag, so the nonce kept flagging.
    let p = shared();
    // A nonce no dictionary contains (and one the test does not learn system-wide).
    let nonce = "zxqwplughk";
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::MisSpelled,
        "the nonce must be flagged before it is ignored (sanity precondition)"
    );
    p.ignore_word(nonce, &Locale::EN_US)
        .expect("the macOS ignore is infallible");
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::Correct,
        "after os_ignore_word the SAME provider must NOT flag the nonce — ignore + \
         check share the process-shared spell-document tag (D6). Pre-fix this \
         returned MisSpelled (tag-0 ignore invisible to the unique-tag checker)."
    );
}

#[test]
fn os_ignore_word_with_tag_targets_a_specific_provider() {
    // A provider built via shared() exposes its doc_tag; ignoring under that exact
    // tag must suppress the nonce on that provider. Pins the explicit-tag escape
    // hatch (the per-provider scoping path).
    let p = shared();
    let nonce = "qwzzplxkvhb";
    assert_eq!(p.check_word(nonce, &Locale::EN_US), WordVerdict::MisSpelled);
    let tag = p
        .doc_tag()
        .expect("macOS checkers carry a spell-document tag");
    p.ignore_word_with_tag(nonce, &Locale::EN_US, tag)
        .expect("the macOS ignore is infallible");
    assert_eq!(
        p.check_word(nonce, &Locale::EN_US),
        WordVerdict::Correct,
        "ignoring under the provider's own doc_tag suppresses the word on that \
         provider"
    );
}

// ── check_word UTF-16↔UTF-8 range translation (multibyte / accented words) ──

#[test]
fn check_word_handles_accented_and_correct_multibyte_words() {
    let p = shared();
    // "café" / "naïve" are real English-accepted words (UTF-8 len != UTF-16 len);
    // the FFI must classify them Correct without panicking on the byte/unit gap.
    assert_eq!(
        p.check_word("café", &Locale::EN_US),
        WordVerdict::Correct,
        "an accented real word must be Correct (UTF-16↔UTF-8 length gap handled)"
    );
    assert_eq!(
        p.check_word("naïve", &Locale::EN_US),
        WordVerdict::Correct,
        "a diaeresis word must be Correct"
    );
    // An accented MISspelling ("tëh") must still flag.
    assert_eq!(
        p.check_word("tëh", &Locale::EN_US),
        WordVerdict::MisSpelled,
        "an accented misspelling must still flag MisSpelled"
    );
}

#[test]
fn check_word_does_not_panic_on_emoji_and_astral_tokens() {
    let p = shared();
    // Astral / emoji tokens have UTF-16 surrogate pairs. The FFI must not panic on
    // the range translation regardless of verdict. We only assert determinism +
    // no-panic (the verdict for stylized/astral text is OS-discretionary).
    for tok in ["𝓱𝓮𝓵𝓵𝓸", "🎉", "café🎉"] {
        let a = p.check_word(tok, &Locale::EN_US);
        let b = p.check_word(tok, &Locale::EN_US);
        assert_eq!(a, b, "check_word must be deterministic for {tok:?}");
    }
}

// ── suggestions boundary behavior ──

#[test]
fn suggestions_respects_max_and_returns_candidates_for_misspelling() {
    let p = shared();
    // "teh" is a classic misspelling → the OS offers guesses (typically "the").
    let some = p.suggestions("teh", &Locale::EN_US, 5);
    assert!(
        !some.is_empty(),
        "a known misspelling must yield at least one suggestion"
    );
    // max_suggestions caps the returned count.
    let capped = p.suggestions("teh", &Locale::EN_US, 2);
    assert!(
        capped.len() <= 2,
        "suggestions must honor max_suggestions (got {})",
        capped.len()
    );
    // max=0 yields none (the >= truncation boundary).
    assert!(
        p.suggestions("teh", &Locale::EN_US, 0).is_empty(),
        "max_suggestions=0 must yield an empty list"
    );
    // A huge cap returns all available without panic.
    let all = p.suggestions("teh", &Locale::EN_US, 10_000);
    assert!(
        !all.is_empty(),
        "a very large cap returns all candidates without panic"
    );
}

// ── autoreleasepool lifetime safety under repeated calls ──

#[test]
fn repeated_ffi_calls_stay_sound_under_autoreleasepool() {
    // Soundness/regression guard: hammer the per-call-autoreleasepool FFI paths
    // many times across check_word / suggestions / supports_locale. The point is
    // no UB / no use-after-free / no panic — the pool bounds RSS but the returned
    // values must stay correct. (Run under ASan/leak in the buildout for the RSS
    // claim; here we pin behavioral soundness over a tight loop.)
    let p = shared();
    for i in 0..2_000 {
        // Alternate a correct + a misspelled word so both verdict arms run.
        let (word, expect) = if i % 2 == 0 {
            ("hello", WordVerdict::Correct)
        } else {
            ("teh", WordVerdict::MisSpelled)
        };
        assert_eq!(
            p.check_word(word, &Locale::EN_US),
            expect,
            "verdict must stay correct across {i} repeated autoreleasepool calls"
        );
        if i % 250 == 0 {
            // Exercise the suggestions + supports_locale pools too.
            let _ = p.suggestions("teh", &Locale::EN_US, 3);
            assert!(p.supports_locale(&Locale::EN_US));
        }
    }
}
