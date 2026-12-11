//! WIN-UNICODE: a relocated Windows executable shapes text without ICU sidecars.

use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{TextLayoutEngine, TextStyle};

#[test]
fn relocated_executable_shapes_unicode_without_a_data_sidecar() {
    const CHILD: &str = "OPENAPP_UNICODE_DEPLOYMENT_CHILD";
    if openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let mut paragraph = TextLayoutEngine::new().layout(
            "Hello, café!",
            &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
            300.0,
            LayoutDirection::Ltr,
        );
        assert_eq!(paragraph.text_byte_len(), "Hello, café!".len());
        assert_eq!(paragraph.line_count(), 1);
        assert_eq!(paragraph.notdef_glyph_count(), 0);
        return;
    }

    let directory = tempfile::tempdir().expect("isolated deployment directory");
    let executable = directory.path().join("unicode-deployment-witness.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    let child = std::process::Command::new(executable)
        .args([
            "--exact",
            "seam_win_unicode_data_embedded::relocated_executable_shapes_unicode_without_a_data_sidecar",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .current_dir(directory.path())
        .output()
        .expect("launch the freshly relocated executable");
    assert!(
        child.status.success(),
        "relocated executable failed without icudtl.dat: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
    assert!(
        !directory.path().join("icudtl.dat").exists(),
        "text initialization must not write beside the deployed executable",
    );
}
