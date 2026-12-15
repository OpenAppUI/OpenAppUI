#[cfg(feature = "hot-reload")]
#[test]
fn lower_cd_theme_rejects_signed_hex() {
    openapp_test_worker::on_main(|| {
        let dir = tempfile::tempdir().unwrap();
        for (index, color) in ["#+f+f+f", "#abc", "#ffffff00x", "#éabcd"]
            .into_iter()
            .enumerate()
        {
            let path = dir.path().join(format!("invalid-{index}.toml"));
            std::fs::write(&path, format!("[colors]\nprimary = \"{color}\"\n")).unwrap();
            assert!(
                matches!(
                    openapp_style::theme_from_path(&path),
                    Err(openapp_style::ThemeError::Parse(..))
                ),
                "{color}"
            );
        }
        for color in ["#aAbBcC", "#aabbcc80"] {
            let path = dir.path().join(format!("valid-{color}.toml"));
            std::fs::write(&path, format!("[colors]\nprimary = \"{color}\"\n")).unwrap();
            assert!(openapp_style::theme_from_path(&path).is_ok(), "{color}");
        }
    });
}
