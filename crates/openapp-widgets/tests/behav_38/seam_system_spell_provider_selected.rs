//! plat-11: production default selection must include Windows native spelling.
#[test]
fn native_hosts_select_the_real_default_spell_provider() {
    assert_eq!(
        openapp_widgets::test_support::default_spell_provider_is_real(),
        cfg!(any(windows, target_os = "macos", target_os = "linux"))
    );
}
