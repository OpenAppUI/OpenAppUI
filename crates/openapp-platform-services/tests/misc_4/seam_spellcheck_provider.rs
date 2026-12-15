//! W5-195: the moved native spelling feature has a positive owner-level witness.
#[cfg(all(feature = "spellcheck", any(target_os = "macos", target_os = "linux")))]
#[test]
fn native_spellcheck_provider_and_dictionary_capability_are_available() {
    openapp_test_worker::on_main(|| {
        use openapp_geo::Locale;
        use openapp_platform_services::spellcheck::{
            default_provider, spell_dictionary_actions, WordVerdict,
        };
        let provider = default_provider();
        assert!(
            provider.is_some(),
            "the enabled native spelling backend is available"
        );
        let provider = provider.unwrap();
        assert!(
            provider.supports_locale(&Locale::EN_US),
            "the native English dictionary is supported"
        );
        assert_eq!(
            provider.check_word("hello", &Locale::EN_US),
            WordVerdict::Correct
        );
        assert_eq!(
            provider.check_word("zyxqwvopenappqwerty", &Locale::EN_US),
            WordVerdict::MisSpelled
        );
        assert!(
            !provider.suggestions("helo", &Locale::EN_US, 5).is_empty(),
            "native correction candidates reach the provider seam"
        );
        assert!(
            spell_dictionary_actions().is_some(),
            "native dictionary actions come from the same capability owner"
        );
    });
}
