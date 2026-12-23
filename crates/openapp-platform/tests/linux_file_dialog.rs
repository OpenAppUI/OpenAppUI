#![cfg(target_os = "linux")]
#[path = "common/linux_file_chooser.rs"]
mod portal;
use openapp_platform::FileDialog;
use std::time::{Duration, Instant};

#[test]
fn portal_filters_selection_cancel_and_bounded_absence() {
    if !openapp_env::env_flag("OPENAPP_FILE_DIALOG_CHILD", openapp_env::Default::Off) {
        assert!(std::process::Command::new("dbus-run-session")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "portal_filters_selection_cancel_and_bounded_absence",
                "--nocapture"
            ])
            .env("OPENAPP_FILE_DIALOG_CHILD", "1")
            .status()
            .unwrap()
            .success());
        return;
    }
    let started = Instant::now();
    assert!(FileDialog::new().open_file().is_none());
    assert!(started.elapsed() < Duration::from_secs(2));
    let (_portal, calls) = portal::start(Duration::from_millis(250));
    let dialog = FileDialog::new()
        .title("Choose a file")
        .add_filter("JSON", &["json"])
        .add_filter("Pictures", &["png", "jpg"])
        .default_name("new.json");
    let mut ticks = 0;
    let selected = smol::block_on(smol::future::or(dialog.clone().open_file_async(), async {
        loop {
            smol::Timer::after(Duration::from_millis(5)).await;
            ticks += 1;
        }
    }));
    assert!(ticks >= 20, "portal future blocked executor progress");
    assert_eq!(
        selected.unwrap(),
        std::path::Path::new("/tmp/OpenApp chosen.json")
    );
    assert!(smol::block_on(dialog.clone().save_file_async()).is_none());
    assert!(smol::block_on(dialog.save_file_async()).is_some());
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].1, "Choose a file");
    let filters: Vec<(String, Vec<(u32, String)>)> = calls[0]
        .2
        .get("filters")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    // The portal matches patterns case-sensitively, and SCAN.JPG is a picture.
    assert_eq!(
        filters,
        [
            ("JSON".into(), vec![(0, "*.[jJ][sS][oO][nN]".into())]),
            (
                "Pictures".into(),
                vec![(0, "*.[pP][nN][gG]".into()), (0, "*.[jJ][pP][gG]".into())]
            )
        ]
    );
    assert_eq!(
        <&str>::try_from(calls[2].2.get("current_name").unwrap()).unwrap(),
        "new.json"
    );
}
