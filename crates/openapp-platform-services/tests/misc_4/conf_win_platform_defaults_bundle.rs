//! Windows-port Wave 2 (svc-05): the cross-platform service bundle.
//! `install_platform_defaults()` is the ONE `cfg`-free entry point the
//! umbrella `WidgetApp` calls at construction (owner ruling R9); this file
//! pins what it hands back on the host: every always-constructible service
//! reports the host's backend kind, and the three main-thread-affine services
//! are `None` off the macOS main thread (where every test body runs) and
//! present everywhere else.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-05).

use openapp_platform_services::{
    install_platform_defaults, FileSystemService, PlatformServices, PrintService,
    ServiceBackendKind, TrayService, UrlService, VolumeInfoService,
};
use openapp_signals::SignalScope;

#[cfg(target_os = "macos")]
const HOST: [ServiceBackendKind; 5] = [
    ServiceBackendKind::MacosUrl,
    ServiceBackendKind::MacosFileSystem,
    ServiceBackendKind::MacosTray,
    ServiceBackendKind::MacosPrint,
    ServiceBackendKind::MacosVolumeInfo,
];
// LNX-SERVICES (lsvc-08/09/14/15/20a/20b): each Noop kind flips as its Linux backend lands
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
const HOST: [ServiceBackendKind; 5] = [
    ServiceBackendKind::Noop,
    ServiceBackendKind::Noop,
    ServiceBackendKind::Noop,
    ServiceBackendKind::Noop,
    ServiceBackendKind::Noop,
];

#[cfg(target_os = "linux")]
const HOST: [ServiceBackendKind; 5] = [
    ServiceBackendKind::LinuxUrl,
    ServiceBackendKind::LinuxFileSystem,
    ServiceBackendKind::LinuxTray,
    ServiceBackendKind::LinuxPrint,
    ServiceBackendKind::LinuxVolumeInfo,
];
#[cfg(windows)]
const HOST: [ServiceBackendKind; 5] = [
    ServiceBackendKind::WindowsUrl,
    ServiceBackendKind::WindowsFileSystem,
    ServiceBackendKind::WindowsTray,
    ServiceBackendKind::WindowsPrint,
    ServiceBackendKind::Noop,
];

/// The always-present services carry the host's backend kind — the
/// band-aid-immune observable each service exposes.
#[test]
fn bundle_reports_the_host_backend_for_every_always_present_service() {
    let scope = SignalScope::new();
    scope.run(|| {
        let s: PlatformServices = install_platform_defaults();
        let kinds = [
            s.url.backend_kind(),
            s.filesystem.backend_kind(),
            s.tray.backend_kind(),
            s.print.backend_kind(),
            s.volume_info.backend_kind(),
        ];
        assert_eq!(kinds, HOST);
    });
}

/// The fallible three: power, locale and notification are absent off the
/// macOS main thread (a test body) and present on every other host.
/// `is_complete` reports exactly that.
#[test]
fn main_thread_affine_services_follow_the_host_rule() {
    let scope = SignalScope::new();
    scope.run(|| {
        let s = install_platform_defaults();
        let present = [
            s.power.is_some(),
            s.locale.is_some(),
            s.notification.is_some(),
        ];
        if cfg!(target_os = "macos") {
            assert_eq!(
                present,
                [false, false, false],
                "off the macOS main thread: the three AppKit observers are None"
            );
            assert!(!s.is_complete());
        } else if cfg!(any(target_os = "linux", windows)) {
            assert_eq!(&present[1..], &[true; 2]);
            assert_eq!(s.is_complete(), present[0]);
        } else {
            assert_eq!(
                present, [true; 3],
                "off macOS every service is constructible"
            );
            assert!(s.is_complete());
        }
    });
}

/// Two bundles are independent values (no hidden global): each call
/// constructs fresh services.
#[test]
fn each_call_constructs_a_fresh_bundle() {
    let scope = SignalScope::new();
    scope.run(|| {
        let a = install_platform_defaults();
        let b = install_platform_defaults();
        assert_ne!(
            a.deep_links().id(),
            b.deep_links().id(),
            "two bundles own two deep-link signals"
        );
    });
}
