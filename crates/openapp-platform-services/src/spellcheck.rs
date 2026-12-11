//! Spell-check provider surface — the user-facing
//! [`SpellCheckProvider`](crate::spellcheck::SpellCheckProvider) seam, the [`WordVerdict`](crate::spellcheck::WordVerdict) enum, the OPTIONAL
//! `SpellCheckStore` app-override trait, the cross-platform
//! [`NoOpSpellChecker`](crate::spellcheck::NoOpSpellChecker) default, and the host system checker behind ONE door on every host,
//! [`SystemSpellCheckerProvider`](crate::spellcheck::SystemSpellCheckerProvider): `NSSpellChecker` on macOS,
//! Hunspell on Linux, `ISpellChecker` on Windows. The host backends are crate-private.
//!
//! # Home + feature gating
//!
//! There is no separate spell-check crate: native providers live here behind
//! the `spellcheck` feature; text owns scanning.
//! The split is deliberate:
//!
//! - **Feature-FREE surface** ([`SpellCheckProvider`](crate::spellcheck::SpellCheckProvider) / [`WordVerdict`](crate::spellcheck::WordVerdict) /
//!   `SpellCheckStore` / [`NoOpSpellChecker`](crate::spellcheck::NoOpSpellChecker)) compiles **unconditionally** —
//!   on every platform, with the `spellcheck` feature OFF. None of these names an
//!   `objc2` symbol, so the public API never forks between platforms and the
//!   downstream widget wiring carries no `#[cfg]` clutter.
//! - **Real backends** are feature/host gated: macOS NSSpellChecker, Windows
//!   ISpellChecker on an apartment-owned worker, and Linux Hunspell.
//!   `SystemSpellCheckerProvider` selects the current native implementation.
//!   Feature-off and unsupported hosts retain the inert fallback.
//!
//! The `spellcheck` feature turns on the optional `objc2` / `objc2-foundation` /
//! `objc2-app-kit` (macOS-target) edges + the `openapp-async` edge. The async
//! edge is the worker substrate the widget-side spell-check pass drives
//! (`spawn_blocking` → `main_thread_post`); this module provides only the
//! provider surface that pass round-trips through.
//!
//! # Determinism contract
//!
//! `check_word` is deterministic: the same `(word, locale)` yields the same
//! verdict for any given dictionary state. The macOS backend reflects the live OS
//! dictionary (system-learned + ignored words); the no-op backend is constant.

use openapp_geo::Locale;

/// User-facing spell-check seam. Apps program against the trait and swap
/// providers ([`NoOpSpellChecker`], [`SystemSpellCheckerProvider`] — the host
/// system checker — or a custom backend) without code changes.
///
/// Deterministic: the same `(word, locale)` yields the same [`WordVerdict`] for
/// any given dictionary state. `'static` so a provider can be boxed
/// (`Box<dyn SpellCheckProvider>`) and held by the spell-check worker.
///
/// User-implementable: required `check_word`, `suggestions`, `supports_locale`; every other item has a default.
pub trait SpellCheckProvider: 'static {
    /// Classify a single `word` at the given `locale`.
    ///
    /// Returns [`WordVerdict::MisSpelled`] when the backend's dictionary flags the
    /// word, [`WordVerdict::Correct`] when it is recognized, and
    /// [`WordVerdict::Skip`] for tokens a provider declines to judge (URLs,
    /// numbers, code identifiers) — the squiggle pass treats `Skip` as "do not
    /// underline", identical in effect to `Correct` but semantically distinct.
    fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict;

    /// Up to `max_suggestions` correction candidates for `word` at `locale`,
    /// best-first. Feeds the right-click correction menu. An empty `Vec`
    /// means "no suggestions" (the no-op backend always returns empty).
    fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> Vec<String>;

    /// Whether this provider can check `locale` (the per-widget locale-override
    /// gate — a French `TextField` in an English app). The no-op backend returns
    /// `false` for every locale (it checks nothing).
    fn supports_locale(&self, locale: &Locale) -> bool;
}

/// Verdict for a single word at a given locale, returned by
/// [`SpellCheckProvider::check_word`].
///
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordVerdict {
    /// The word is not in the backend's dictionary — the squiggle pass underlines
    /// it.
    MisSpelled,
    /// The word is recognized (or learned/ignored) — not underlined.
    Correct,
    /// The token is deliberately not judged (URL / number / code identifier) — not
    /// underlined. Distinct from `Correct` so callers can treat skipped tokens
    /// specially (e.g. never offer "Add to Dictionary").
    Skip,
}

/// Cross-platform fallback provider.
///
/// Present on ALL platforms (NOT compile-gated-out) so the widget subscription
/// wiring carries no `#[cfg]` clutter and the public API never forks. It
/// reports **every** word [`WordVerdict::Correct`], returns **no** suggestions,
/// and supports **no** locale — text is simply never flagged. Because it names no
/// `objc2` symbol it compiles even with the `spellcheck` feature OFF.
///
/// `Default` so an app gets a working-but-inert provider with zero config. The
/// one-time install diagnostic that makes the inertness *discoverable* (rather
/// than silent) is the spell-check worker's install-site observable.
#[derive(Clone, Copy, Default, Debug)]
pub struct NoOpSpellChecker;

impl SpellCheckProvider for NoOpSpellChecker {
    fn check_word(&self, _word: &str, _locale: &Locale) -> WordVerdict {
        // D5: the safe inert verdict — every word is reported correct, so no text
        // is ever underlined. NEVER `MisSpelled` (the AP#18 revert-replay arm of
        // this card's behavioral seam mutates this to `MisSpelled` and re-REDs).
        WordVerdict::Correct
    }

    fn suggestions(&self, _word: &str, _locale: &Locale, _max_suggestions: usize) -> Vec<String> {
        // D5: no backend dictionary → no candidates.
        Vec::new()
    }

    fn supports_locale(&self, _locale: &Locale) -> bool {
        // D5: the no-op backend checks nothing, so it supports no locale.
        false
    }
}

/// Device-native macOS spell-check provider.
///
/// Wraps the process-shared `NSSpellChecker` (`+sharedSpellChecker`) plus a
/// per-provider spell-document tag (`+uniqueSpellDocumentTag`). `NSSpellChecker`
/// is `InteriorMutable` (NOT `MainThreadOnly`), so a `&self` worker thread can
/// call it — the precondition the `spawn_blocking` spell-check worker relies on.
///
/// - [`SpellCheckProvider::check_word`] → `checkSpellingOfString:startingAt:` over
///   the word, mapping a found-misspelling range to [`WordVerdict::MisSpelled`].
/// - [`SpellCheckProvider::suggestions`] →
///   `guessesForWordRange:inString:language:inSpellDocumentWithTag:`.
/// - [`SpellCheckProvider::supports_locale`] → membership of the locale's BCP-47
///   tag in `availableLanguages`.
///
/// Gated `#[cfg(all(target_os = "macos", feature = "spellcheck"))]`: the `objc2`
/// edges are only available under the `spellcheck` feature, and `NSSpellChecker`
/// only exists on macOS. Everywhere else the inert [`NoOpSpellChecker`] is the
/// fallback.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
pub(crate) struct NSSpellCheckerProvider {
    /// The process-shared `NSSpellChecker` handle (`+sharedSpellChecker`).
    /// `InteriorMutable`, so `&self` calls are sound from any thread.
    checker: objc2::rc::Retained<objc2_app_kit::NSSpellChecker>,
    /// A per-provider spell-document tag (`+uniqueSpellDocumentTag`) isolating
    /// this provider's ignored-word scope from other documents' ("Ignore").
    doc_tag: objc2_foundation::NSInteger,
}

/// The process-shared default spell-document tag.
///
/// Minted exactly once (lazily) from `+uniqueSpellDocumentTag`, then reused by
/// EVERY default provider ([`NSSpellCheckerProvider::shared`]) and the default
/// Ignore delegate ([`os_ignore_word`]) so the two share the SAME document scope.
/// This is load-bearing for the "Ignore" contract: `ignoreWord:` is
/// scoped to a `inSpellDocumentWithTag:` tag, so an ignore is only visible to a
/// `checkSpellingOfString:` call made with the SAME tag. A FRESH tag per
/// `shared()` call (each provider checking under its own tag), or an ignore under
/// a hard-coded tag `0` the provider never queries, would leave Ignore silently
/// ineffective. A single shared tag makes "Ignore" mark the word correct for the
/// running session.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
fn shared_doc_tag() -> objc2_foundation::NSInteger {
    use std::sync::OnceLock;
    static SHARED_DOC_TAG: OnceLock<objc2_foundation::NSInteger> = OnceLock::new();
    // TESTED-BY: openapp-platform-services::misc_4::seam_spellcheck_provider::native_spellcheck_provider_and_dictionary_capability_are_available
    // SAFETY: `+uniqueSpellDocumentTag` returns a fresh, valid spell-document tag;
    // callable from any thread (the class is not `MainThreadOnly`). `OnceLock`
    // guarantees the mint runs at most once even under concurrent first-touch from
    // worker threads, so all default providers + the Ignore delegate observe the
    // SAME tag value.
    *SHARED_DOC_TAG
        .get_or_init(|| unsafe { objc2_app_kit::NSSpellChecker::uniqueSpellDocumentTag() })
}

// SAFETY: `NSSpellCheckerProvider` is `Send` (and `Sync`) so it can cross to the
// `spawn_blocking` worker thread (the D3 precondition `spawn_spellcheck_pass`'s
// `P: SpellCheckProvider + Send + 'static` bound relies on). Justification:
//
// - `checker: Retained<NSSpellChecker>` wraps the process-shared
//   `+sharedSpellChecker`. `NSSpellChecker`'s `ClassType::Mutability` is
//   `InteriorMutable` (NOT `MainThreadOnly` — verified in objc2-app-kit's
//   generated binding), i.e. Apple documents the shared checker and its
//   `checkSpellingOfString:` / `guessesForWordRange:` / `availableLanguages` /
//   `learnWord:` / `ignoreWord:` methods as callable from any thread. objc2 does
//   not *auto*-derive `Send`/`Sync` for `Retained<InteriorMutable-class>` (it
//   only does so when the inner class type is itself `Send + Sync`, which the
//   generated `NSSpellChecker` is not), so the marker must be asserted here. The
//   underlying object is a process-shared singleton that outlives every provider,
//   and `&self` method calls perform only interior-mutable, thread-safe Objective-C
//   message sends — no Rust-level interior mutability is exposed and no `&mut self`
//   path exists.
// - `doc_tag: NSInteger` is a plain `Copy` integer (trivially `Send + Sync`).
//
// Without this impl, `Retained<NSSpellChecker>`'s non-`Send`-ness would make
// `NSSpellCheckerProvider` non-`Send`, and `spawn_spellcheck_pass` could never be
// instantiated with the real backend — the worker would compile only with the
// test `FakeProvider`, silently leaving the documented D3 off-main path
// uninstantiable. The hardening suite pins this with `assert_send` +
// a live cross-thread `check_word`.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
unsafe impl Send for NSSpellCheckerProvider {}

// SAFETY: as the `Send` impl above — the shared `NSSpellChecker` is an
// `InteriorMutable` thread-safe singleton, so concurrent `&self` access from
// multiple threads is sound, and `doc_tag` is an immutable `Copy` integer.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
unsafe impl Sync for NSSpellCheckerProvider {}

/// An independent provider (see [`NSSpellCheckerProvider::new`]).
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
impl Default for NSSpellCheckerProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(target_os = "macos", feature = "spellcheck"))]
impl NSSpellCheckerProvider {
    /// Construct an independent provider over the process-shared
    /// `NSSpellChecker` under a FRESH `+uniqueSpellDocumentTag`, so its
    /// ignores are scoped to this document (the per-document provider
    /// `SystemSpellCheckerProvider::new` wraps).
    #[must_use]
    pub fn new() -> Self {
        // TESTED-BY: openapp-text::misc_3::seam_spellcheck_system_provider_alias_present::system_provider_is_send_sync_and_constructs_lazily_when_available
        // SAFETY: as `shared()` for the checker; `+uniqueSpellDocumentTag`
        // returns a fresh, valid spell-document tag (the `shared_doc_tag` call).
        let checker = unsafe { objc2_app_kit::NSSpellChecker::sharedSpellChecker() };
        // TESTED-BY: openapp-text::misc_3::seam_spellcheck_system_provider_alias_present::system_provider_is_send_sync_and_constructs_lazily_when_available
        // SAFETY: `uniqueSpellDocumentTag` is a no-argument class method that returns a fresh tag;
        // it reads no caller-provided state.
        let doc_tag = unsafe { objc2_app_kit::NSSpellChecker::uniqueSpellDocumentTag() };
        Self { checker, doc_tag }
    }

    /// Construct a provider over the process-shared `NSSpellChecker` using the
    /// process-shared default spell-document tag.
    ///
    /// The shared checker is the same object the OS text system uses, so verdicts
    /// honor the user's system-learned + system-ignored words automatically. The
    /// provider checks under [`shared_doc_tag`] — the SAME tag the default
    /// [`os_ignore_word`] delegate ignores under — so an "Ignore" actually
    /// suppresses the word on this provider's subsequent passes.
    #[must_use]
    pub fn shared() -> Self {
        // TESTED-BY: openapp-platform-services::misc_4::seam_spellcheck_provider::native_spellcheck_provider_and_dictionary_capability_are_available
        // SAFETY: `+sharedSpellChecker` is an Apple-documented class accessor that
        // returns the non-null process-shared, `InteriorMutable` checker; callable
        // from any thread (the class is not `MainThreadOnly`).
        let checker = unsafe { objc2_app_kit::NSSpellChecker::sharedSpellChecker() };
        let doc_tag = shared_doc_tag();
        Self { checker, doc_tag }
    }

    /// The spell-document tag this provider checks (and guesses) under. Apps
    /// routing "Ignore" for THIS provider must ignore under this tag (via
    /// [`os_ignore_word_with_tag`]) so the ignore is visible to the provider's
    /// next pass. The default [`shared`](Self::shared) provider uses the
    /// process-shared tag, which the default [`os_ignore_word`] already matches.
    #[must_use]
    pub fn doc_tag(&self) -> SpellDocTag {
        SpellDocTag::from_ns(self.doc_tag)
    }

    /// The BCP-47 tag of `locale` as an owned `NSString`, the `language:` argument
    /// the spell APIs take. `NSSpellChecker` accepts BCP-47 language tags
    /// (e.g. `"en-US"`, `"fr"`); an unknown tag makes the checker fall back to its
    /// automatic language guess, which is the documented behavior.
    fn locale_language(locale: &Locale) -> objc2::rc::Retained<objc2_foundation::NSString> {
        objc2_foundation::NSString::from_str(locale.as_bcp47())
    }
}

#[cfg(all(target_os = "macos", feature = "spellcheck"))]
impl SpellCheckProvider for NSSpellCheckerProvider {
    fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict {
        use objc2_foundation::NSString;

        // Wrap the per-word FFI in an explicit autorelease pool. This method runs
        // on a reused `spawn_blocking` worker thread (tokio/smol blocking pool)
        // which has NO run loop to drain the thread's autorelease pool, so the
        // autoreleased Foundation temporaries (`ns_word`, the `language`
        // `NSString`, any temporaries `checkSpellingOfString:` autoreleases)
        // would otherwise accumulate across every word of every pass — measured
        // live as ~tens of MB RSS growth over a large scan. Wrapping each call in
        // a pool drains them at the closure boundary (delta flat). The returned
        // `WordVerdict` is a `Copy` enum that escapes the pool safely (it holds no
        // `Retained`). See the worklist autoreleasepool bug.
        objc2::rc::autoreleasepool(|_pool| {
            let ns_word = NSString::from_str(word);
            let language = Self::locale_language(locale);
            let mut word_count: NSInteger = 0;
            // TESTED-BY: openapp-platform-services::misc_4::seam_spellcheck_provider::native_spellcheck_provider_and_dictionary_capability_are_available
            // SAFETY: `checkSpellingOfString:...` is the documented spell-check
            // entry; `&self.checker` is the live `InteriorMutable` shared checker,
            // `ns_word` / `language` are valid `NSString`s, `&mut word_count` is a
            // valid out-pointer. The call is thread-safe (class is not
            // `MainThreadOnly`).
            let range = unsafe {
                self.checker
                    .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                        &ns_word,
                        0,
                        Some(&language),
                        false,
                        self.doc_tag,
                        &mut word_count,
                    )
            };
            // `length == 0` means no misspelling was found in the checked string
            // (`location` is `NSNotFound`). Any non-empty returned range is a
            // flagged span → the word is misspelled.
            if range.length == 0 {
                WordVerdict::Correct
            } else {
                WordVerdict::MisSpelled
            }
        })
    }

    fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> Vec<String> {
        use objc2_foundation::{NSRange, NSString, NSUInteger};

        // Autorelease pool for the same worker-thread reason as `check_word`: the
        // `ns_word` / `language` `NSString`s AND the autoreleased
        // `NSArray<NSString>` of guesses (plus every `NSString` it yields) must be
        // drained per call, not left to accumulate on the run-loop-less blocking
        // thread. The returned `Vec<String>` is owned Rust data copied OUT of the
        // pool (each `g.to_string()` deep-copies the bytes), so it escapes safely.
        objc2::rc::autoreleasepool(|_pool| {
            let ns_word = NSString::from_str(word);
            let language = Self::locale_language(locale);
            // The whole word is the range to guess corrections for. `length` is
            // the UTF-16 unit count `NSString` measures in.
            let range = NSRange {
                location: 0,
                length: ns_word.length() as NSUInteger,
            };
            // TESTED-BY: openapp-platform-services::misc_4::seam_spellcheck_provider::native_spellcheck_provider_and_dictionary_capability_are_available
            // SAFETY: `guessesForWordRange:...` is the documented corrections
            // accessor; all args are valid (range spans the whole `ns_word`).
            // Returns an optional retained `NSArray<NSString>` of candidate
            // corrections, best-first.
            let guesses = unsafe {
                self.checker
                    .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                        range,
                        &ns_word,
                        Some(&language),
                        self.doc_tag,
                    )
            };
            let mut out: Vec<String> = Vec::new();
            if let Some(arr) = guesses {
                for g in arr.iter() {
                    if out.len() >= max_suggestions {
                        break;
                    }
                    out.push(g.to_string());
                }
            }
            out
        })
    }

    fn supports_locale(&self, locale: &Locale) -> bool {
        // Wrap the FFI in an autorelease pool for the same worker-thread reason as
        // `check_word` (the `availableLanguages` `NSArray` + its `NSString`s are
        // autoreleased). The returned `bool` escapes the pool safely.
        objc2::rc::autoreleasepool(|_pool| {
            let want_full = normalize_lang_tag(locale.as_bcp47());
            // The language subtag alone (e.g. `"en"` for `"en-US"`) — the BCP-47
            // truncation fallback. `Locale::language` is lowercase already, but
            // normalize for symmetry with the OS-side comparison.
            let want_lang = normalize_lang_tag(locale.language());
            // TESTED-BY: openapp-platform-services::misc_4::seam_spellcheck_provider::native_spellcheck_provider_and_dictionary_capability_are_available
            // SAFETY: `availableLanguages` is the documented accessor returning the
            // non-null retained `NSArray<NSString>` of installed dictionary
            // languages; callable from any thread.
            let langs = unsafe { self.checker.availableLanguages() };
            // BCP-47 case/separator-insensitive support test. The OS list is
            // canonical-cased with `_` separators in some entries (e.g. `"en"`,
            // `"fr"`, `"en_GB"`, `"pt_BR"`); each entry is normalized to `"en"`,
            // `"fr"`, `"en-gb"`, `"pt-br"`. A locale is supported when EITHER:
            //   (a) its full tag matches an OS entry exactly (e.g. `"en-gb"` ==
            //       `"en_GB"` normalized), OR
            //   (b) its language subtag matches an OS entry's language subtag —
            //       the BCP-47 longest-prefix fallback. This is how the framework
            //       default `Locale::EN_US` ("en-us") resolves: the OS ships an
            //       `"en"` dictionary (there is NO `"en_US"` entry), and the OS
            //       text system itself falls back to the bare-language dictionary
            //       for an unlisted region. Without this fallback, `supports_locale`
            //       would report the public framework-default locale UNSUPPORTED
            //       even though `check_word` works for it. See the worklist
            //       supports_locale bug.
            langs.iter().any(|l| {
                let have_full = normalize_lang_tag(&l.to_string());
                // The OS entry's own language subtag (everything before the first
                // `-`), so e.g. `"en_GB"` → `"en"` matches a wanted `"en"`.
                let have_lang = have_full.split('-').next().unwrap_or(&have_full);
                have_full == want_full || have_lang == want_lang
            })
        })
    }
}

/// **OS delegate — "Add to Dictionary".** Learn `word` system-wide on the
/// process-shared `NSSpellChecker` (`learnWord:`), so the word is recognized as
/// correct everywhere the OS spell-checker is used and persists across launches.
///
/// This is the macOS default Add path when the app has installed NO optional
/// `SpellCheckStore`. It is invoked from the correction-menu
/// "Add to Dictionary" entry's action; the call lives here so the
/// `objc2` edge stays in `openapp-text` (where the `spellcheck` feature's objc2
/// deps already are) and `openapp-widgets` carries no objc2 edge. The
/// [`SpellCheckProvider`] trait is deliberately NOT widened with this — Add/Ignore
/// are not per-word verdicts, so they are free functions over the shared checker
/// rather than trait methods.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
pub(crate) fn os_learn_word(word: &str) {
    use objc2_foundation::NSString;
    // Autorelease pool: this delegate can be invoked from the worker/main path and
    // the `ns_word` `NSString` is autoreleased; drain it per call.
    objc2::rc::autoreleasepool(|_pool| {
        let ns_word = NSString::from_str(word);
        // TESTED-BY: openapp-text::p6::p6_08_spellcheck_macos_ffi::os_learn_word_makes_a_nonce_correct_then_unlearn_restores
        // SAFETY: `+sharedSpellChecker` returns the non-null, `InteriorMutable`
        // process-shared checker (callable from any thread — not `MainThreadOnly`);
        // `learnWord:` is the Apple-documented system-wide learn entry and
        // `ns_word` is a valid `NSString`.
        unsafe {
            let checker = objc2_app_kit::NSSpellChecker::sharedSpellChecker();
            checker.learnWord(&ns_word);
        }
    });
}

/// **OS delegate — "Ignore".** Mark `word` correct for the current
/// spell-document session on the process-shared `NSSpellChecker`
/// (`ignoreWord:inSpellDocumentWithTag:`) under the **process-shared default
/// spell-document tag** ([`shared_doc_tag`]).
///
/// The macOS default Ignore path when the app has installed NO optional
/// `SpellCheckStore`. Crucially it ignores under the SAME tag
/// the default [`NSSpellCheckerProvider::shared`] provider CHECKS under, so the
/// ignored word stops squiggling on the very next pass. (An ignore under a
/// hard-coded tag `0`, a document the unique-tag provider never queries, would be
/// silently invisible.) Apps wanting per-document
/// ignore scoping for a custom-tag provider install a `SpellCheckStore` or call
/// [`os_ignore_word_with_tag`] with that provider's [`doc_tag`](NSSpellCheckerProvider::doc_tag).
/// Invoked from the correction-menu "Ignore" entry's action; see
/// [`os_learn_word`] for the edge-locality rationale.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
pub(crate) fn os_ignore_word(word: &str) {
    os_ignore_word_with_tag(word, SpellDocTag::from_ns(shared_doc_tag()));
}

/// **OS delegate — "Ignore" under a specific spell-document tag.** Mark `word`
/// correct for the spell-document session identified by `doc_tag` on the
/// process-shared `NSSpellChecker` (`ignoreWord:inSpellDocumentWithTag:`).
///
/// `ignoreWord:` is scoped to its `inSpellDocumentWithTag:` tag, so the ignore is
/// only visible to `checkSpellingOfString:` calls made with the SAME tag. Pass a
/// provider's [`doc_tag`](NSSpellCheckerProvider::doc_tag) to make the ignore
/// take effect on that provider's subsequent passes. [`os_ignore_word`] is the
/// convenience over this that uses the process-shared default tag.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
pub(crate) fn os_ignore_word_with_tag(word: &str, doc_tag: SpellDocTag) {
    let doc_tag = doc_tag.as_ns();
    use objc2_foundation::NSString;
    // Autorelease pool: as `os_learn_word`, drain the autoreleased `ns_word` per
    // call (this can run on a run-loop-less worker thread).
    objc2::rc::autoreleasepool(|_pool| {
        let ns_word = NSString::from_str(word);
        // TESTED-BY: openapp-text::p6::p6_08_spellcheck_macos_ffi::os_ignore_word_suppresses_on_same_provider_via_shared_tag
        // SAFETY: as `os_learn_word` — the shared checker is non-null +
        // thread-callable; `ignoreWord:inSpellDocumentWithTag:` is documented and
        // `ns_word` is valid.
        unsafe {
            let checker = objc2_app_kit::NSSpellChecker::sharedSpellChecker();
            checker.ignoreWord_inSpellDocumentWithTag(&ns_word, doc_tag);
        }
    });
}

/// Normalize a language tag for case/separator-insensitive comparison: lowercase
/// ASCII + map `_` to `-`. `NSSpellChecker.availableLanguages` returns entries
/// like `"en"`, `"en_GB"`, `"fr"`; BCP-47 callers pass `"en-US"`, `"fr"`.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
fn normalize_lang_tag(tag: &str) -> String {
    tag.chars()
        .map(|c| {
            if c == '_' {
                '-'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

#[cfg(all(target_os = "macos", feature = "spellcheck"))]
use objc2_foundation::NSInteger;

/// An OS spell-checker document tag: the scope an "Ignore" applies to.
///
/// Same type on every host; on macOS it wraps the `NSSpellChecker` document
/// tag a `NSSpellCheckerProvider` checks under, and
/// `os_ignore_word_with_tag` ignores under. Opaque: apps obtain one from
/// a provider and hand it back, they never read the integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpellDocTag(isize);

impl SpellDocTag {
    #[cfg(all(target_os = "macos", feature = "spellcheck"))]
    pub(crate) fn from_ns(tag: NSInteger) -> Self {
        Self(tag)
    }
    #[cfg(all(target_os = "macos", feature = "spellcheck"))]
    pub(crate) fn as_ns(self) -> NSInteger {
        self.0
    }
}

/// The editors' default provider: the process-shared
/// [`SystemSpellCheckerProvider`] — the same door an app names — or `None`
/// where the host has no system checker.
pub fn default_provider() -> Option<std::sync::Arc<dyn SpellCheckProvider + Send + Sync>> {
    SystemSpellCheckerProvider::shared().map(|door| {
        std::sync::Arc::new(door) as std::sync::Arc<dyn SpellCheckProvider + Send + Sync>
    })
}
/// Native dictionary writes supplied as one capability; absence adds no menu rows.
#[derive(Clone, Copy)]
pub struct SpellDictionaryActions {
    /// Persist a word in the host dictionary.
    pub add: fn(&str, &Locale),
    /// Ignore a word for this spell session.
    pub ignore: fn(&str, &Locale),
}
/// The correction menu's "Add to Dictionary" / "Ignore" capability, built ON
/// the one door: `Some` exactly where
/// [`SystemSpellCheckerProvider::shared`] is, and each action is that door's
/// `learn_word` / `ignore_word`, so a menu row and an app's
/// `SystemSpellCheckerProvider::shared()?.learn_word(..)` are one path. A
/// failed write is logged (the menu row has no error channel).
pub fn spell_dictionary_actions() -> Option<SpellDictionaryActions> {
    SystemSpellCheckerProvider::is_available().then_some(SpellDictionaryActions {
        add: |word, locale| {
            if let Some(door) = SystemSpellCheckerProvider::shared() {
                if let Err(error) = door.learn_word(word, locale) {
                    log::warn!("spell dictionary add: {error}");
                }
            }
        },
        ignore: |word, locale| {
            if let Some(door) = SystemSpellCheckerProvider::shared() {
                if let Err(error) = door.ignore_word(word, locale) {
                    log::warn!("spell dictionary ignore: {error}");
                }
            }
        },
    })
}
#[cfg(all(target_os = "linux", feature = "spellcheck"))]
#[path = "spellcheck_linux.rs"]
mod linux;

#[cfg(all(windows, feature = "spellcheck"))]
#[path = "spellcheck_windows.rs"]
mod native_windows;

/// The system spelling backend `SystemSpellCheckerProvider` wraps on this
/// host: a private, cfg-selected type.
#[cfg(all(target_os = "macos", feature = "spellcheck"))]
type NativeSpellChecker = NSSpellCheckerProvider;
#[cfg(all(target_os = "linux", feature = "spellcheck"))]
type NativeSpellChecker = linux::HunspellProvider;
#[cfg(all(windows, feature = "spellcheck"))]
type NativeSpellChecker = native_windows::WindowsSpellCheckerProvider;
/// No system checker here: the placeholder is never constructed
/// ([`SystemSpellCheckerProvider::shared`] is `None`).
#[cfg(not(all(
    any(target_os = "macos", target_os = "linux", windows),
    feature = "spellcheck"
)))]
type NativeSpellChecker = NoOpSpellChecker;

/// Whether this host (with the `spellcheck` feature) has a system checker.
const SYSTEM_SPELL_CHECKER_AVAILABLE: bool = cfg!(all(
    any(target_os = "macos", target_os = "linux", windows),
    feature = "spellcheck"
));

/// Why a dictionary write ([`SystemSpellCheckerProvider::learn_word`] /
/// [`ignore_word`](SystemSpellCheckerProvider::ignore_word)) did not land.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellDictionaryError {
    /// The backend has no personal dictionary to write (or the word is not
    /// one it will store).
    Unsupported {
        /// The backend that declined.
        backend: &'static str,
    },
    /// The backend tried and failed (an I/O or COM error, verbatim).
    Write {
        /// The backend's own message.
        message: String,
    },
}

impl std::fmt::Display for SpellDictionaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported { backend } => write!(f, "{backend}: no writable spell dictionary"),
            Self::Write { message } => write!(f, "spell dictionary write failed: {message}"),
        }
    }
}

impl std::error::Error for SpellDictionaryError {}

/// This host's native system spelling provider — the one door on every host:
/// `NSSpellChecker` on macOS, Hunspell on Linux, `ISpellChecker`
/// on an apartment-owned worker on Windows (construction does not initialize
/// the caller's COM). On a host without a system checker, or with the
/// `spellcheck` feature off, [`shared`](Self::shared) and [`new`](Self::new)
/// are `None` and [`is_available`](Self::is_available) is `false`: the door
/// reports unavailability as a value, never by absence.
///
/// The dictionary writes an app's "Add to Dictionary" / "Ignore" menu entries
/// need live here as methods ([`learn_word`](Self::learn_word),
/// [`ignore_word`](Self::ignore_word), [`ignore_word_with_tag`](Self::ignore_word_with_tag)).
///
/// Wrapping `NoOpSpellChecker` is deliberate on the unavailable arm: the type
/// exists so app code compiles on every host, but it is never constructed.
pub struct SystemSpellCheckerProvider {
    inner: NativeSpellChecker,
}

impl SystemSpellCheckerProvider {
    /// Whether this host has a system checker behind the door.
    #[must_use]
    pub const fn is_available() -> bool {
        SYSTEM_SPELL_CHECKER_AVAILABLE
    }

    /// The process-shared system checker (the one a `rich_doc_area` installs
    /// by default); `None` when [`is_available`](Self::is_available) is false.
    #[must_use]
    pub fn shared() -> Option<Self> {
        if !Self::is_available() {
            return None;
        }
        Some(Self {
            inner: Self::native_shared(),
        })
    }

    /// An independent checker instance: its own spell-document tag on macOS,
    /// its own worker on Windows (Hunspell is shared by nature); `None` when
    /// [`is_available`](Self::is_available) is false.
    #[must_use]
    pub fn new() -> Option<Self> {
        if !Self::is_available() {
            return None;
        }
        Some(Self {
            inner: Self::native_new(),
        })
    }

    /// The spell-document tag this checker checks under — the scope an
    /// [`ignore_word_with_tag`](Self::ignore_word_with_tag) applies to.
    /// `Some` on macOS; `None` where the backend has no per-document scope.
    #[must_use]
    pub fn doc_tag(&self) -> Option<SpellDocTag> {
        #[cfg(all(target_os = "macos", feature = "spellcheck"))]
        {
            Some(self.inner.doc_tag())
        }
        #[cfg(not(all(target_os = "macos", feature = "spellcheck")))]
        {
            None
        }
    }

    /// Persist `word` in the host dictionary ("Add to Dictionary").
    pub fn learn_word(&self, word: &str, locale: &Locale) -> Result<(), SpellDictionaryError> {
        #[cfg(all(target_os = "macos", feature = "spellcheck"))]
        {
            let _ = (&self.inner, locale);
            os_learn_word(word);
            Ok(())
        }
        #[cfg(all(target_os = "linux", feature = "spellcheck"))]
        {
            self.inner
                .learn_word(word, locale)
                .map_err(|e| SpellDictionaryError::Write {
                    message: e.to_string(),
                })
        }
        #[cfg(all(windows, feature = "spellcheck"))]
        {
            self.inner
                .learn_word(word, locale)
                .map_err(|message| SpellDictionaryError::Write { message })
        }
        #[cfg(not(all(
            any(target_os = "macos", target_os = "linux", windows),
            feature = "spellcheck"
        )))]
        {
            let _ = (&self.inner, word, locale);
            Err(SpellDictionaryError::Unsupported { backend: "none" })
        }
    }

    /// Mark `word` correct for this session ("Ignore"). On macOS this ignores
    /// under the process-shared document tag (the one [`shared`](Self::shared)
    /// checks under); use [`ignore_word_with_tag`](Self::ignore_word_with_tag)
    /// for a per-document checker.
    pub fn ignore_word(&self, word: &str, locale: &Locale) -> Result<(), SpellDictionaryError> {
        #[cfg(all(target_os = "macos", feature = "spellcheck"))]
        {
            let _ = (&self.inner, locale);
            os_ignore_word(word);
            Ok(())
        }
        #[cfg(all(target_os = "linux", feature = "spellcheck"))]
        {
            self.inner.ignore_word(word, locale);
            Ok(())
        }
        #[cfg(all(windows, feature = "spellcheck"))]
        {
            self.inner
                .ignore_word(word, locale)
                .map_err(|message| SpellDictionaryError::Write { message })
        }
        #[cfg(not(all(
            any(target_os = "macos", target_os = "linux", windows),
            feature = "spellcheck"
        )))]
        {
            let _ = (&self.inner, word, locale);
            Err(SpellDictionaryError::Unsupported { backend: "none" })
        }
    }

    /// Mark `word` correct for the spell-document session `doc_tag` names
    /// (obtain it from [`doc_tag`](Self::doc_tag)). Backends without a
    /// per-document scope ignore the tag and behave as [`ignore_word`](Self::ignore_word).
    pub fn ignore_word_with_tag(
        &self,
        word: &str,
        locale: &Locale,
        doc_tag: SpellDocTag,
    ) -> Result<(), SpellDictionaryError> {
        #[cfg(all(target_os = "macos", feature = "spellcheck"))]
        {
            let _ = (&self.inner, locale);
            os_ignore_word_with_tag(word, doc_tag);
            Ok(())
        }
        #[cfg(not(all(target_os = "macos", feature = "spellcheck")))]
        {
            let _ = doc_tag;
            self.ignore_word(word, locale)
        }
    }

    #[cfg(all(target_os = "macos", feature = "spellcheck"))]
    fn native_shared() -> NativeSpellChecker {
        NSSpellCheckerProvider::shared()
    }
    #[cfg(all(target_os = "macos", feature = "spellcheck"))]
    fn native_new() -> NativeSpellChecker {
        NSSpellCheckerProvider::new()
    }
    #[cfg(all(target_os = "linux", feature = "spellcheck"))]
    fn native_shared() -> NativeSpellChecker {
        linux::HunspellProvider::shared()
    }
    #[cfg(all(target_os = "linux", feature = "spellcheck"))]
    fn native_new() -> NativeSpellChecker {
        linux::HunspellProvider::shared()
    }
    #[cfg(all(windows, feature = "spellcheck"))]
    fn native_shared() -> NativeSpellChecker {
        native_windows::WindowsSpellCheckerProvider::shared()
    }
    #[cfg(all(windows, feature = "spellcheck"))]
    fn native_new() -> NativeSpellChecker {
        native_windows::WindowsSpellCheckerProvider::new()
    }
    #[cfg(not(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    )))]
    fn native_shared() -> NativeSpellChecker {
        NoOpSpellChecker
    }
    #[cfg(not(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    )))]
    fn native_new() -> NativeSpellChecker {
        NoOpSpellChecker
    }
}

impl SpellCheckProvider for SystemSpellCheckerProvider {
    fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict {
        self.inner.check_word(word, locale)
    }

    fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> Vec<String> {
        self.inner.suggestions(word, locale, max_suggestions)
    }

    fn supports_locale(&self, locale: &Locale) -> bool {
        self.inner.supports_locale(locale)
    }
}
