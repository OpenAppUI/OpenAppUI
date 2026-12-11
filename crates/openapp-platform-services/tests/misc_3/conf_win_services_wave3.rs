//! Windows-port Wave 3 (svc-08 file system, svc-09 URL, svc-12 power, svc-13
//! locale, svc-14 MIME): the pure halves the Windows backends are built on,
//! pinned on every host — scheme registry entries, the shared preferred-tag
//! parser, the static MIME table — plus the `cfg(windows)` alias witnesses
//! and live arms that run on the windows-latest job.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 3).

use openapp_geo::Locale;
use openapp_platform::PlatformError;
use openapp_platform_services::{
    parse_preferred_tags, scheme_registry_entries, static_extension_for_mime,
    static_mime_for_extension, MimeType, RegistryEntry,
};
use std::path::Path;
use std::str::FromStr;

#[test]
fn scheme_registry_entries_quote_the_exe_and_declare_the_protocol() {
    let entries = scheme_registry_entries("myapp", Path::new(r"C:\x y\a.exe")).unwrap();
    assert_eq!(
        entries,
        vec![
            RegistryEntry {
                key_path: r"Software\Classes\myapp".into(),
                value_name: String::new(),
                data: "URL:myapp".into(),
            },
            RegistryEntry {
                key_path: r"Software\Classes\myapp".into(),
                value_name: "URL Protocol".into(),
                data: String::new(),
            },
            RegistryEntry {
                key_path: r"Software\Classes\myapp\shell\open\command".into(),
                value_name: String::new(),
                data: r#""C:\x y\a.exe" "%1""#.into(),
            },
        ]
    );
}

#[test]
fn scheme_registry_entries_reject_invalid_schemes() {
    for bad in ["myapp:", "MyApp", "1app", "", "my app", "my/app"] {
        let err = scheme_registry_entries(bad, Path::new("a.exe"))
            .expect_err(&format!("{bad:?} is not a scheme"));
        assert!(
            matches!(err, PlatformError::InvalidUrl { .. }),
            "{bad:?}: {err:?}"
        );
    }
    assert!(scheme_registry_entries("my-app.v2+x", Path::new("a.exe")).is_ok());
}

#[test]
fn preferred_tags_parse_in_order_skip_garbage_and_fall_back_to_en_us() {
    assert_eq!(
        parse_preferred_tags(["de-DE", "en-US", "zz-INVALID-!!"]),
        vec![Locale::from_str("de-DE").unwrap(), Locale::EN_US]
    );
    assert_eq!(parse_preferred_tags([]), vec![Locale::EN_US]);
    assert_eq!(parse_preferred_tags(["???"]), vec![Locale::EN_US]);
}

#[test]
fn static_mime_table_is_case_and_dot_insensitive_and_reversible() {
    assert_eq!(
        static_mime_for_extension("PNG"),
        Some(MimeType::from("image/png"))
    );
    assert_eq!(
        static_mime_for_extension(".Jpeg"),
        Some(MimeType::from("image/jpeg"))
    );
    assert_eq!(
        static_mime_for_extension("txt"),
        Some(MimeType::from("text/plain"))
    );
    assert_eq!(static_mime_for_extension("unknownext"), None);
    assert_eq!(
        static_extension_for_mime(&MimeType::from("image/jpeg")),
        Some("jpg")
    );
    assert_eq!(static_extension_for_mime(&MimeType::from("x/y")), None);
}

#[cfg(windows)]
mod windows_arms {
    use openapp_platform_services::windows::{
        filesystem::WindowsFileSystemService, locale::WindowsLocaleSource,
        mime::WindowsMimeService, power::WindowsPowerService, url::WindowsUrlService,
    };
    use openapp_platform_services::{
        FileSystemService, LocaleSource, MimeService, MimeType, PlatformFileSystemService,
        PlatformLocaleSource, PlatformMimeService, PlatformPowerService, PlatformUrlService,
        PowerService, PowerState, ServiceBackendKind, Url, UrlService,
    };
    use openapp_signals::{SignalRuntime, SignalScope};

    // The `Platform*` names are newtypes; the backend they wrap is read
    // through `backend_kind()` / `is_available()`.
    #[test]
    fn platform_newtypes_wrap_the_windows_backends() {
        assert_eq!(
            PlatformFileSystemService::new().backend_kind(),
            ServiceBackendKind::WindowsFileSystem
        );
        assert_eq!(
            PlatformUrlService::new().backend_kind(),
            ServiceBackendKind::WindowsUrl
        );
        assert!(
            PlatformMimeService::new().is_available(),
            "Windows has a native MIME backend"
        );
        assert!(PlatformPowerService::new()
            .expect("the Windows power backend constructs on any thread")
            .is_available());
        assert!(PlatformLocaleSource::new()
            .expect("the Windows locale backend constructs on any thread")
            .is_available());
        assert_eq!(
            WindowsFileSystemService::new().backend_kind(),
            ServiceBackendKind::WindowsFileSystem
        );
        assert_eq!(
            WindowsUrlService::new().backend_kind(),
            ServiceBackendKind::WindowsUrl
        );
    }

    #[test]
    fn filesystem_trash_and_reveal_live() {
        let dir = std::env::temp_dir().join(format!("openapp-svc08-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("doomed.txt");
        let fs = WindowsFileSystemService::new();
        fs.write_file(&file, b"bye").unwrap();
        assert_eq!(fs.read_file(&file).unwrap(), b"bye");
        fs.move_to_trash(&file)
            .expect("Recycle Bin accepts the file");
        assert!(!file.exists(), "the file left its directory");
        assert!(matches!(
            fs.move_to_trash(&dir.join("missing.txt")),
            Err(openapp_platform::PlatformError::FileSystem {
                operation: "move_to_trash",
                ..
            })
        ));
        assert!(matches!(
            fs.reveal_in_file_manager(&dir.join("missing.txt")),
            Err(openapp_platform::PlatformError::FileSystem {
                operation: "reveal",
                ..
            })
        ));
        // A file held open for reading (share read) still accepts the atomic replace.
        let shared = dir.join("shared.txt");
        fs.write_file(&shared, b"one").unwrap();
        let _reader = std::fs::File::open(&shared).unwrap();
        fs.write_file(&shared, b"two")
            .expect("replace over a share-read handle");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_open_succeeds_for_an_unreachable_host_and_mime_reads_stock_types() {
        let url = Url::parse("https://example.invalid/").unwrap();
        WindowsUrlService::new()
            .open(&url)
            .expect("ShellExecute hands the URL to the default browser");
        let mime = WindowsMimeService::new();
        assert_eq!(
            mime.from_extension("txt"),
            Some(MimeType::from("text/plain"))
        );
        assert_eq!(
            mime.from_path(std::path::Path::new("x.PNG")),
            Some(MimeType::from("image/png"))
        );
    }

    #[test]
    fn locale_reads_a_non_empty_ordered_list_and_power_mirrors_the_message_window() {
        let scope = SignalScope::new();
        scope.run(|| {
            let src = WindowsLocaleSource::new().expect("static read always constructs");
            assert!(!src.locales_signal().get().is_empty());

            openapp_platform::windows::message_window::install().expect("message window");
            let power = WindowsPowerService::new().expect("message window is installed");
            SignalRuntime::flush();
            assert_eq!(power.state_signal().get(), PowerState::Active);
            let mw = openapp_platform::windows::message_window::message_window().unwrap();
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, PeekMessageW, PostMessageW, MSG, PM_REMOVE,
            };
            // SAFETY: the window is live on this thread; a plain message post + pump.
            unsafe {
                PostMessageW(
                    Some(HWND(mw.hwnd() as *mut core::ffi::c_void)),
                    openapp_platform::windows::msg_decode::WM_POWERBROADCAST,
                    WPARAM(openapp_platform::windows::msg_decode::PBT_APMSUSPEND),
                    LPARAM(0),
                )
                .unwrap();
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            SignalRuntime::flush();
            assert_eq!(power.state_signal().get(), PowerState::WillSleep);
        });
    }
}
