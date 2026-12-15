//! Focused lower-crate policy witnesses; native adapters also have source wiring checks.
#[test]
fn ab_notification_rejects_ambiguous_actions_before_dispatch() {
    openapp_test_worker::on_main(|| {
        use crate::{
            MockNotificationService, Notification, NotificationAction, NotificationService,
        };
        let service = MockNotificationService::new();
        let mut n = Notification::new("title");
        n.actions = vec![
            NotificationAction::new("same", "First"),
            NotificationAction::new("same", "Second"),
        ];
        assert!(
            service.post(n).is_err(),
            "duplicate action ids must fail before dispatch"
        );
    });
}
#[test]
fn ab_native_menu_uses_explicit_markup() {
    openapp_test_worker::on_main(|| {
        use crate::{MenuDef, MenuItem};
        let def = MenuDef::new("Menu", vec![MenuItem::disabled("&File")]);
        let rows =
            crate::hmenu_plan::windows_menu_rows_for_test(&def, openapp_geo::Platform::Windows)
                .unwrap();
        assert_eq!(rows[0].label, "&File");
    });
}
#[test]
fn ab_macos_argv_accepts_five_kib_codec_frame() {
    openapp_test_worker::on_main(|| {
        let frame = crate::single_instance_codec::LaunchFrame {
            argv: vec!["x".repeat(5120)],
            activation_token: None,
        };
        assert!(crate::single_instance_codec::encode(&frame).is_ok());
        let source = include_str!("../../src/macos/single_instance.rs");
        assert!(
            !source.contains("const MAX_TOTAL_BYTES: usize = 4096;"),
            "macOS rejects a codec-valid 5 KiB launch"
        );
        assert!(
            source.contains("unix_socket::forward"),
            "macOS must frame its launch through the shared codec transport"
        );
    });
}
#[test]
fn ab_macos_tray_decode_failure_is_fallible() {
    openapp_test_worker::on_main(|| {
        let source = include_str!("../../src/macos/tray.rs");
        assert!(
            source.contains("Result<Retained<NSImage>, PlatformError>"),
            "invalid icon must fail installation, not install a blank image"
        );
        assert!(
            source.contains("crate::icon_image::"),
            "macOS must use the portable decoder"
        );
    });
}

#[test]
fn ab_menu_encoders_and_shared_bounds() {
    openapp_test_worker::on_main(|| {
        use crate::{MenuDef, MenuItem};
        for (label, win, dbus, plain) in [
            ("&File", "&File", "_File", "File"),
            ("R&D Report", "R&D Report", "R_D Report", "RD Report"),
            (
                "Save && Close",
                "Save && Close",
                "Save & Close",
                "Save & Close",
            ),
        ] {
            assert_eq!(crate::menu_spec::native_label(label, Some('&')), win);
            assert_eq!(crate::menu_spec::native_label(label, Some('_')), dbus);
            assert_eq!(crate::menu_spec::native_label(label, None), plain);
            assert_eq!(
                MenuItem::disabled(label).display_label().as_deref(),
                Some(plain)
            );
            #[cfg(target_os = "linux")]
            assert_eq!(
                crate::linux::dbusmenu::labels_for_test(&MenuDef::new(
                    "root",
                    vec![MenuItem::disabled(label)]
                ))
                .unwrap(),
                vec![dbus.to_owned()]
            );
        }
        let unresolved = MenuItem::command("lower-ab.unregistered");
        assert_eq!(
            crate::menu_spec::native_item_spec(&unresolved).title,
            "⟨lower-ab.unregistered⟩"
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            crate::linux::dbusmenu::labels_for_test(&MenuDef::new("root", vec![unresolved]))
                .unwrap(),
            vec!["⟨lower-ab.unregistered⟩"]
        );
        let at_limit = vec![MenuItem::disabled("row"); 512];
        assert!(crate::menu_spec::validate_menu(&at_limit).is_ok());
        let too_many = vec![MenuItem::disabled("row"); 513];
        assert!(crate::menu_spec::validate_menu(&too_many).is_err());
        assert!(crate::menu_spec::validate_menu(&[MenuItem::disabled("a\0b")]).is_err());
        let mut tree = MenuItem::disabled("leaf");
        for _ in 0..32 {
            tree = MenuItem::Submenu(MenuDef::new("nested", vec![tree]));
        }
        assert!(crate::menu_spec::validate_menu(&[tree.clone()]).is_ok());
        tree = MenuItem::Submenu(MenuDef::new("too deep", vec![tree]));
        assert!(crate::menu_spec::validate_menu(&[tree]).is_err());
        #[cfg(target_os = "linux")]
        {
            assert!(
                crate::linux::dbusmenu::plan(Some(&MenuDef::new("root", too_many)), &mut 1)
                    .is_err()
            );
        }
    });
}
#[test]
fn ab_notification_ids_titles_capacities_and_unsupported_actions() {
    openapp_test_worker::on_main(|| {
        use crate::{Notification, NotificationAction};
        for actions in [
            vec![NotificationAction::new("", "Title")],
            vec![NotificationAction::new("id", "")],
            vec![
                NotificationAction::new("id", "A"),
                NotificationAction::new("id", "B"),
            ],
        ] {
            let mut n = Notification::new("title");
            n.actions = actions;
            assert!(crate::notification::validate_actions(&n, usize::MAX, "test").is_err());
        }
        let mut n = Notification::new("title");
        for index in 0..6 {
            n.actions
                .push(NotificationAction::new(index.to_string(), "Title"));
            assert_eq!(
                crate::notification::validate_actions(
                    &n,
                    crate::notification::MACOS_ACTION_LIMIT,
                    "macos"
                )
                .is_ok(),
                index < 3
            );
            assert_eq!(
                crate::notification::validate_actions(
                    &n,
                    crate::notification::WINDOWS_ACTION_LIMIT,
                    "windows"
                )
                .is_ok(),
                index < 5
            );
            assert!(crate::notification::validate_actions(
                &n,
                crate::notification::NO_ACTIONS,
                "unsupported"
            )
            .is_err());
        }
    });
}
#[test]
fn ab_socket_transport_deadlines_are_bounded() {
    openapp_test_worker::on_main(|| {
        use crate::single_instance_codec as codec;
        assert_eq!(codec::FRAME_DEADLINE.as_millis(), 500);
        assert_eq!(codec::CLIENT_DEADLINE.as_millis(), 750);
    });
}
#[test]
fn ab_icon_admission_and_invalid_decode_are_portable() {
    openapp_test_worker::on_main(|| {
        use crate::icon_image as icon;
        assert!(icon::admit_dimensions(4096, 4096).is_ok());
        for (w, h) in [(0, 32), (32, -1), (4097, 4096)] {
            assert!(icon::admit_dimensions(w, h).is_err());
        }
        assert!(icon::rgba(b"not an encoded image", 32).is_err());
        assert!(icon::rgba(b"", 0).is_err());
        assert!(icon::rgba(b"", 513).is_err());
        let too_many = vec![0; icon::MAX_ENCODED_BYTES + 1];
        assert!(icon::admit_bytes(&too_many).is_err());
    });
}
#[test]
fn ab_locale_pdf_and_identity_parity() {
    openapp_test_worker::on_main(|| {
        assert_eq!(
            crate::locale::parse_preferred_tags(["de-DE", "de-DE", "fr-FR"]),
            crate::locale::parse_preferred_tags(["de-DE", "fr-FR"])
        );
        #[cfg(target_os = "linux")]
        {
            assert_eq!(
                crate::linux::locale::formatting_region(|key| match key {
                    "LC_NUMERIC" => Some("de_DE.UTF-8".into()),
                    "LANG" => Some("en_US.UTF-8".into()),
                    _ => None,
                })
                .as_deref(),
                Some("DE")
            );
            assert_eq!(
                crate::linux::locale::formatting_region(|key| (key == "LC_ALL").then(|| "C".into())),
                None
            );
        }
        assert!(crate::print::admit_pdf(b"%PDF-1.7\n").is_ok());
        assert!(crate::print::admit_pdf(b"not a PDF").is_err());
        let mut oversized_pdf = vec![b' '; 64 * 1024 * 1024 + 1];
        oversized_pdf[..5].copy_from_slice(b"%PDF-");
        assert!(crate::print::admit_pdf(&oversized_pdf).is_err());
        assert_eq!(crate::mime::normalize_extension(".PNG"), "png");
        assert_eq!(
            crate::mime::static_mime_for_extension(".PNG"),
            crate::mime::static_mime_for_extension("png")
        );
        for scheme in ["my app", "MyApp", "", "app:"] {
            assert!(crate::url::validate_scheme(scheme).is_err());
        }
        assert!(crate::url::validate_scheme("my-app+v1").is_ok());
        use openapp_platform::__private::{wide_null, wide_null_units};
        use openapp_platform::identity::*;
        for id in ["My App", "a/b", "a\\b", ".", "..", "a\0b", "a:"] {
            assert!(validate_app_id(id).is_err(), "{id:?}");
        }
        assert!(validate_app_id("com.openapp.Test").is_ok());
        assert!(validate_aumid(&"x".repeat(128)).is_ok());
        assert!(validate_aumid(&"x".repeat(129)).is_err());
        assert_eq!(wide_null("a🦀").unwrap(), vec![97, 0xd83e, 0xdd80, 0]);
        assert!(wide_null("a\0b").is_err());
        assert_eq!(wide_null_units([0xd800]).unwrap(), vec![0xd800, 0]);
        assert!(wide_null_units([1, 0, 2]).is_err());
        let prior =
            crate::app_identity::replace(Some(std::sync::Arc::from("com.openapp.Test"))).unwrap();
        assert_eq!(
            crate::app_identity::current().as_deref(),
            Some("com.openapp.Test")
        );
        assert_eq!(
            std::thread::spawn(|| crate::app_identity::current().map(|id| id.to_string()))
                .join()
                .unwrap()
                .as_deref(),
            Some("com.openapp.Test")
        );
        crate::app_identity::replace(prior).unwrap();
    });
}
#[test]
fn ab_accelerator_uses_the_supplied_platform() {
    openapp_test_worker::on_main(|| {
        use openapp_geo::Platform;
        use openapp_platform::Modifiers;
        assert_eq!(
            Modifiers::accelerator_concrete(Platform::MacOs),
            Modifiers::CMD
        );
        assert_eq!(
            Modifiers::accelerator_concrete(Platform::Windows),
            Modifiers::CTRL
        );
        assert_eq!(
            Modifiers::accelerator_concrete(Platform::Linux),
            Modifiers::CTRL
        );
    });
}
#[test]
fn ab_launch_pump_preserves_fifo_tokens_and_reentry_for_both_adapters() {
    openapp_test_worker::on_main(|| {
        use crate::single_instance_codec::LaunchFrame;
        use std::{
            cell::RefCell,
            rc::Rc,
            sync::{atomic::AtomicBool, mpsc, Arc},
        };
        for activate in [None, Some((|_: &str| {}) as fn(&str))] {
            let pump = crate::launch_pump::Pump::new(activate);
            let (sender, receiver) = mpsc::sync_channel(crate::launch_pump::QUEUE_CAPACITY);
            *pump.receiver.borrow_mut() = Some(receiver);
            *pump.active.borrow_mut() = Some(Arc::new(AtomicBool::new(false)));
            let seen = Rc::new(RefCell::new(Vec::new()));
            let output = seen.clone();
            let token = pump.token.clone();
            let _subscription = pump.argv.subscribe(move |argv| {
                crate::pump_secondary_launches();
                output.borrow_mut().push((argv.clone(), token.get()));
            });
            for index in 0..2 {
                sender
                    .send(LaunchFrame {
                        argv: vec![index.to_string()],
                        activation_token: Some(format!("token-{index}")),
                    })
                    .unwrap();
            }
            openapp_signals::SignalRuntime::flush();
            assert_eq!(crate::pump_secondary_launches(), 1);
            assert_eq!(crate::pump_secondary_launches(), 0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                seen.borrow().as_slice(),
                &[(vec!["0".into()], Some("token-0".into()))]
            );
            assert_eq!(crate::pump_secondary_launches(), 1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                seen.borrow().as_slice(),
                &[
                    (vec!["0".into()], Some("token-0".into())),
                    (vec!["1".into()], Some("token-1".into()))
                ]
            );
        }
    });
}
#[cfg(feature = "skia")]
#[test]
fn ab_valid_encoded_icon_decodes_and_rescales() {
    openapp_test_worker::on_main(|| {
        let bytes = include_bytes!("../misc_4/tray_icon_test.png");
        crate::icon_image::validate(bytes).unwrap();
        let rgba = crate::icon_image::rgba(bytes, 32).unwrap();
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    });
}
#[test]
fn ab_file_filter_and_accessibility_share_portable_shapes() {
    openapp_test_worker::on_main(|| {
        let dialog = openapp_platform::dialog::FileDialog::new()
            .add_filter("All", &[])
            .add_filter("Images", &["png", "jpg"]);
        assert_eq!(
            openapp_platform::dialog::rfd_filter_specs(&dialog),
            vec![("Images".into(), vec!["png".into(), "jpg".into()])]
        );
        let linux_dialog = include_str!("../../../openapp-platform/src/linux/dialog.rs");
        assert!(linux_dialog.contains("crate::dialog::rfd_filter_specs(&dialog)"));
        let mac = include_str!("../../../openapp-platform/src/macos/accessibility.rs");
        assert!(!mac.contains("pub struct AccessibilityPreferencesSnapshot"));
        assert!(mac.contains("use crate::accessibility::AccessibilityPreferencesSnapshot;"));
        let snapshot = openapp_platform::accessibility::AccessibilityPreferencesSnapshot::default();
        assert_eq!(snapshot.chosen_system_colors, None);
    });
}

#[test]
fn trash_path_preparation_is_absolute_without_resolving_the_target() {
    use std::path::Path;
    let relative = Path::new("openapp-trash-path-test").join("report.txt");
    let absolute = crate::filesystem::absolute_trash_path(&relative).unwrap();
    assert!(absolute.is_absolute());
    assert_eq!(absolute, std::env::current_dir().unwrap().join(&relative));
    assert_eq!(
        crate::filesystem::absolute_trash_path(&absolute).unwrap(),
        absolute
    );
    assert!(matches!(
        crate::filesystem::absolute_trash_path(Path::new("")),
        Err(openapp_platform::PlatformError::FileSystem {
            operation: "move_to_trash",
            ..
        })
    ));
}

#[test]
fn windows_trash_dispatch_uses_the_prepared_path() {
    let source = include_str!("../../src/windows/filesystem.rs");
    let trash = source
        .split("fn move_to_trash(")
        .nth(1)
        .unwrap()
        .split("fn reveal_in_file_manager(")
        .next()
        .unwrap();
    assert!(trash.contains("crate::filesystem::absolute_trash_path(path)?"));
    assert!(trash.contains("wide(&absolute, true)?"));
}
