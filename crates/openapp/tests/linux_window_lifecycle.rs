//! Linux termination must flush geometry and final teardown on the UI thread.
#![cfg(target_os = "linux")]

use openapp_geo::Size;
use openapp_platform::{WindowConfig, WindowId};
use std::time::{Duration, Instant};

#[test]
#[ignore = "LNX-LIFECYCLE (lplat-26/30): requires Xvfb or headless Weston"]
fn linux_graceful_termination_persists_window_geometry() {
    const CHILD: &str = "OPENAPP_LIFECYCLE_CHILD";
    const APP_ID: &str = "com.openapp.LifecycleProbe";
    if openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        let sentinel = std::env::var_os("OPENAPP_LIFECYCLE_SENTINEL").unwrap();
        let app = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(openapp_widgets::text("Lifecycle probe"))
        })
        .with_app_id(APP_ID)
        .expect("a valid application id")
        .on_final_teardown(move || {
            std::fs::write(&sentinel, "flushed").unwrap();
        });
        openapp_platform::run_app(
            WindowConfig::default().app_id(APP_ID).size(Size {
                width: 320.0,
                height: 240.0,
            }),
            app,
        )
        .unwrap();
        return;
    }
    let root = std::env::temp_dir().join(format!("openapp-lifecycle-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    for signal in ["TERM", "INT", "HUP"] {
        let data = root.join(signal);
        std::fs::create_dir_all(&data).unwrap();
        let frame = data.join("frame.bin");
        let sentinel = data.join("teardown.txt");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux_graceful_termination_persists_window_geometry",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("XDG_CONFIG_HOME", &data)
            .env("XDG_DATA_HOME", &data)
            .env("OPENAPP_DUMP_PRESENT", &frame)
            .env("OPENAPP_LIFECYCLE_SENTINEL", &sentinel)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !frame.exists() && Instant::now() < deadline {
            assert!(
                child.try_wait().unwrap().is_none(),
                "child exited before its first frame"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        if !frame.exists() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("first frame timed out");
        }
        // The first frame proves about_to_wait installed the ordinary resolver.
        let started = Instant::now();
        assert!(std::process::Command::new("kill")
            .args([&format!("-{signal}"), &child.id().to_string()])
            .status()
            .unwrap()
            .success());
        let deadline = started + Duration::from_secs(2);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{signal} did not finish the graceful drain");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "{signal}: {status}");
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "flushed");
        // Read through the production preferences and restoration seams in a
        // separate process, keeping the parent environment unchanged.
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux_geometry_restore_child",
                "--ignored",
                "--nocapture",
            ])
            .env("OPENAPP_GEOMETRY_RESTORE_CHILD", "1")
            .env("XDG_CONFIG_HOME", &data)
            .env("XDG_DATA_HOME", &data)
            .status()
            .unwrap();
        assert!(status.success());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "helper subprocess for the native Linux lifecycle witness"]
fn linux_geometry_restore_child() {
    if !openapp_env::env_flag("OPENAPP_GEOMETRY_RESTORE_CHILD", openapp_env::Default::Off) {
        return;
    }
    let app_id = "com.openapp.LifecycleProbe";
    let bytes = openapp_platform_services::Preferences::load(app_id)
        .expect("a current-format preferences store")
        .get_bytes("window-geometry.main")
        .expect("termination persisted the frame");
    let wayland = openapp_env::configured("WAYLAND_DISPLAY");
    assert_eq!(bytes.len(), if wayland { 12 } else { 16 });
    let app = openapp_widget::WidgetApp::new(|| {
        openapp_widget::WidgetApp::root(openapp_widgets::text("restored"))
    })
    .with_app_id(app_id)
    .expect("a valid application id");
    let mut config = WindowConfig::default();
    openapp_platform::App::configure_window(&app, WindowId::MAIN, &mut config);
    assert_eq!(
        config.size,
        Size {
            width: 320.0,
            height: 240.0
        }
    );
    assert_eq!(config.position.is_none(), wayland);
}
