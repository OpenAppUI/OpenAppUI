//! Native alias and effective-route permission regression; no notification is posted here.
use openapp_platform_services::{
    NotificationService, PermissionState, PlatformNotificationService, ServiceBackendKind,
};
#[test]
fn native_notification_alias_and_permission_select_windows_floor() {
    // This bare owner has neither a dispatcher nor an installed tray floor.
    // Do not query live OS notification settings or claim permission to post.
    assert!(!openapp_async::spawner_installed());
    assert!(openapp_platform::windows::message_window::message_window().is_none());
    let service = PlatformNotificationService::new_for_test_support()
        .expect("the Windows notification backend constructs on any thread");
    assert_eq!(
        PlatformNotificationService::new_for_test_support()
            .expect("the Windows notification backend constructs on any thread")
            .backend_kind(),
        ServiceBackendKind::WindowsNotification
    );
    assert_eq!(
        service.backend_kind(),
        ServiceBackendKind::WindowsNotification
    );
    let mut permission = std::pin::pin!(service.request_permission());
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    assert_eq!(
        std::future::Future::poll(permission.as_mut(), &mut context),
        std::task::Poll::Ready(PermissionState::Unavailable {
            reason: "owner-thread notification dispatcher unavailable"
        })
    );
    assert!(service.action_signal().get().is_none());
    assert!(!openapp_async::spawner_installed());
    assert!(openapp_platform::windows::message_window::message_window().is_none());
}

#[test]
fn native_notification_without_tray_reports_failure() {
    let service = PlatformNotificationService::new_for_test_support()
        .expect("the Windows notification backend constructs on any thread");
    assert!(service
        .post(openapp_platform_services::Notification::new(
            "No owned tray"
        ))
        .is_err());
    assert!(openapp_platform::windows::message_window::message_window().is_none());
}
#[test]
#[cfg(feature = "skia")]
#[ignore = "real owned Windows tray and silent notification; native desktop only"]
fn native_notification_post_cancel_is_shared_and_stale_id_safe() {
    use openapp_platform_services::windows::notification::latest_balloon_for_test;
    use openapp_platform_services::{
        Notification, NotificationId, NotificationSound, PlatformTrayService, TrayConfig, TrayIcon,
        TrayService,
    };
    let tray = PlatformTrayService::new();
    let handle = tray
        .install(
            TrayConfig::new()
                .with_icon(TrayIcon::from_bytes(
                    include_bytes!("tray_icon_test.png").as_slice(),
                ))
                .with_tooltip("Owned notification control"),
        )
        .unwrap();
    let first = PlatformNotificationService::new_for_test_support()
        .expect("the Windows notification backend constructs on any thread");
    let second = PlatformNotificationService::new_for_test_support()
        .expect("the Windows notification backend constructs on any thread");
    let request = || {
        Notification::new("Owned notification 空 🦀")
            .with_body("Native silent body 😀")
            .with_sound(NotificationSound::None)
    };
    let accepted = first.post(request());
    assert!(
        accepted.is_ok(),
        "actual Shell notification modification must succeed"
    );
    let old = accepted.unwrap();
    assert_eq!(latest_balloon_for_test(&handle), Some(old.clone()));
    let newer = second.post(request()).unwrap();
    assert_ne!(old, newer);
    first.cancel(old);
    assert_eq!(
        latest_balloon_for_test(&handle),
        Some(newer.clone()),
        "stale cancellation across instances must preserve the newest notification"
    );
    first.cancel(NotificationId::new("unknown"));
    assert_eq!(latest_balloon_for_test(&handle), Some(newer.clone()));
    first.cancel(newer.clone());
    assert_eq!(latest_balloon_for_test(&handle), None);
    second.cancel(newer);
    assert!(
        first.action_signal().get().is_none(),
        "balloon callbacks do not identify a notification"
    );
    let pending = second.post(request()).unwrap();
    let (uid, hwnd, _, _) =
        openapp_platform_services::windows::tray::native_tray_identity_for_test(&handle).unwrap();
    let native_entry = windows::Win32::UI::Shell::NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<windows::Win32::UI::Shell::NOTIFYICONDATAW>() as u32,
        hWnd: windows::Win32::Foundation::HWND(hwnd as *mut _),
        uID: uid,
        ..Default::default()
    };
    // SAFETY: delete only this test's exact owned Shell entry, without touching Explorer or other icons.
    assert!(unsafe {
        windows::Win32::UI::Shell::Shell_NotifyIconW(
            windows::Win32::UI::Shell::NIM_DELETE,
            &native_entry,
        )
    }
    .as_bool());
    assert!(
        second.post(request()).is_err(),
        "Shell rejection must not publish a new notification ID"
    );
    assert_eq!(latest_balloon_for_test(&handle), Some(pending.clone()));
    tray.remove(handle);
    second.cancel(pending);
    assert!(
        second.post(request()).is_err(),
        "removed entry cannot receive a notification"
    );
}
