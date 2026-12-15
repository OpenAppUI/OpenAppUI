//! plat-11: the native system provider is usable without eagerly changing COM.
//! Re-pointed by card api-host-neutral: `SystemSpellCheckerProvider` is a
//! newtype on every host; `shared()` / `new()` are `Some` exactly when
//! `is_available()` (a system checker + the `spellcheck` feature), so the
//! witness runs feature-free and off the three supported hosts too.
#[cfg(windows)]
use openapp_geo::Locale;
use openapp_text::SystemSpellCheckerProvider;
#[cfg(windows)]
use openapp_text::{SpellCheckProvider, WordVerdict};
#[test]
fn system_provider_is_send_sync_and_constructs_lazily_when_available() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<SystemSpellCheckerProvider>();
    let expected = cfg!(feature = "spellcheck")
        && cfg!(any(windows, target_os = "macos", target_os = "linux"));
    assert_eq!(SystemSpellCheckerProvider::is_available(), expected);
    assert_eq!(SystemSpellCheckerProvider::shared().is_some(), expected);
    assert_eq!(SystemSpellCheckerProvider::new().is_some(), expected);
    assert_eq!(
        SystemSpellCheckerProvider::shared()
            .and_then(|p| p.doc_tag())
            .is_some(),
        expected && cfg!(target_os = "macos"),
        "the per-document tag is the macOS scope, typed as an Option elsewhere"
    );
}
#[cfg(windows)]
#[test]
fn native_spellchecker_detects_typo_and_preserves_caller_sta_admission() {
    use windows::Win32::System::Com::{
        CoGetApartmentType, CoInitializeEx, CoUninitialize, APTTYPE, APTTYPEQUALIFIER,
        APTTYPEQUALIFIER_IMPLICIT_MTA, APTTYPE_MTA, COINIT_APARTMENTTHREADED,
    };
    let apartment = || {
        let mut kind = APTTYPE(0);
        let mut qualifier = APTTYPEQUALIFIER(0);
        // SAFETY: writable local out-parameters; read-only query.
        unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }
            .ok()
            .map(|_| (kind, qualifier))
    };
    assert!(apartment().is_none());
    let _independent = SystemSpellCheckerProvider::new().expect("Windows has a system checker");
    let provider = SystemSpellCheckerProvider::shared().expect("Windows has a system checker");
    assert!(
        apartment().is_none(),
        "construction must not initialize the UI thread MTA"
    );
    assert!(
        provider.supports_locale(&Locale::EN_US),
        "native en-US language pack required"
    );
    assert_eq!(
        provider.check_word("hello", &Locale::EN_US),
        WordVerdict::Correct
    );
    assert_eq!(
        provider.check_word("helo", &Locale::EN_US),
        WordVerdict::MisSpelled
    );
    let suggestions = provider.suggestions("helo", &Locale::EN_US, 8);
    assert!(suggestions.iter().any(|s| s == "hello"));
    assert!(suggestions.len() <= 8);
    assert!(provider.suggestions("helo", &Locale::EN_US, 0).is_empty());
    let missing: Locale = "qaa-ZZ".parse().unwrap();
    assert!(!provider.supports_locale(&missing));
    assert_eq!(provider.check_word("helo", &missing), WordVerdict::Correct);
    assert!(provider.suggestions("helo", &missing, 4).is_empty());
    // COM reports the process's implicit MTA even on a thread that has never
    // initialized COM itself. Verify the qualifier and the actual STA admission
    // invariant: no RPC_E_CHANGED_MODE before winit's OleInitialize.
    assert_eq!(
        apartment(),
        Some((APTTYPE_MTA, APTTYPEQUALIFIER_IMPLICIT_MTA))
    );
    // SAFETY: initialize this caller only as STA and immediately balance the probe.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
    assert_eq!(
        hr,
        windows::Win32::Foundation::S_OK,
        "native spelling must leave caller STA admission intact"
    );
    // Ephemeral Ignore is scoped to our shared native checker, not a dictionary file.
    let word = "openappnativeephemeralzzword";
    assert_eq!(
        provider.check_word(word, &Locale::EN_US),
        WordVerdict::MisSpelled
    );
    assert!(provider.ignore_word(word, &Locale::EN_US).is_ok());
    assert_eq!(
        SystemSpellCheckerProvider::shared()
            .expect("Windows has a system checker")
            .check_word(word, &Locale::EN_US),
        WordVerdict::Correct
    );
    assert!(provider
        .learn_word("invalid\0word", &Locale::EN_US)
        .is_err());
}
