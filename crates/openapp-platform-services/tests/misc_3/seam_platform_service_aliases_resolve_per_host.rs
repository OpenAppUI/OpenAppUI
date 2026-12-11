//! The `Platform*Service` newtypes wrap the host's backends: the `Noop*`
//! services on a host without native services, the Linux backends on Linux.
//! The wrapped backend is read through `backend_kind()` and the typed
//! `is_available()` capability query — the newtype is the same type with the
//! same constructor on every host (card api-host-neutral).

// LNX-SERVICES (lsvc-01): hosts without a native module wrap the Noop* backends.
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
#[test]
fn other_host_platform_newtypes_wrap_the_noop_services() {
    use openapp_platform_services::{
        FileSystemService, NotificationService, PlatformFileSystemService, PlatformMimeService,
        PlatformNotificationService, PlatformSingleInstanceService, PlatformTrayService,
        PlatformUrlService, ServiceBackendKind, SingleInstanceService, TrayService, UrlService,
    };

    let notification = PlatformNotificationService::new_for_test_support()
        .expect("the no-op notification backend always constructs");
    assert_eq!(notification.backend_kind(), ServiceBackendKind::Noop);
    assert!(!notification.is_available());
    let filesystem = PlatformFileSystemService::new();
    assert_eq!(filesystem.backend_kind(), ServiceBackendKind::Noop);
    assert!(!filesystem.is_available());
    let url = PlatformUrlService::new();
    assert_eq!(url.backend_kind(), ServiceBackendKind::Noop);
    assert!(!url.is_available());
    let mime = PlatformMimeService::new();
    assert!(!mime.is_available());
    let single_instance = PlatformSingleInstanceService::new();
    assert!(!single_instance.is_available());
    let tray = PlatformTrayService::new();
    assert_eq!(tray.backend_kind(), ServiceBackendKind::Noop);
    assert!(!tray.is_available());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_platform_newtypes_wrap_the_native_wave_three_backends() {
    use openapp_platform_services::*;
    assert_eq!(
        PlatformFileSystemService::new().backend_kind(),
        ServiceBackendKind::LinuxFileSystem
    );
    assert!(PlatformFileSystemService::new().is_available());
    assert_eq!(
        PlatformUrlService::new().backend_kind(),
        ServiceBackendKind::LinuxUrl
    );
    assert!(PlatformMimeService::new().is_available());
    assert!(PlatformSingleInstanceService::new().is_available());
    assert_eq!(
        PlatformTrayService::new().backend_kind(),
        ServiceBackendKind::LinuxTray
    );
    assert_eq!(
        PlatformNotificationService::new_for_test_support()
            .expect("the Linux notification backend constructs on any thread")
            .backend_kind(),
        ServiceBackendKind::LinuxNotification
    );
    assert_eq!(
        PlatformPrintService::new().backend_kind(),
        ServiceBackendKind::LinuxPrint
    );
    assert_eq!(
        PlatformVolumeInfoService::new().backend_kind(),
        ServiceBackendKind::LinuxVolumeInfo
    );
    assert!(PlatformLocaleSource::new()
        .expect("the Linux locale source constructs on any thread")
        .is_available());
}
