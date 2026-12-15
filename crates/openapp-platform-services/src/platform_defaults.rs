//! The cross-platform service bundle.
//!
//! [`install_platform_defaults`] constructs every `Platform*` alias for the
//! host in ONE place, so the umbrella `WidgetApp` (which calls it at
//! construction) and any app that wants the services directly have a
//! single, `cfg`-free entry point. The per-platform decision lives here:
//!
//! | host | bundle |
//! |---|---|
//! | macOS | the `Macos*` backends behind the `Platform*` newtypes |
//! | Windows | the `Windows*` backends; print and volume-info are the `Noop*` fallbacks (`is_available() == false`) |
//! | Linux | the `Linux*` backends |
//! | other | the `Noop*` backends |
//!
//! # Two tiers
//!
//! Three services construct fallibly (`power`, `locale`, `notification`:
//! `Platform*::new() -> Option<Self>` on every host). On macOS they register
//! observers on AppKit / Foundation singletons and need the **main thread**;
//! off it — which is where every headless test builds its `WidgetApp` — they
//! are `None`. Linux power is `None` without logind. The other seven,
//! `single_instance` among them (its socket or pipe transport has no thread
//! affinity), are constructible anywhere and are plain fields.
//! [`PlatformServices::is_complete`] reports the distinction.

use crate::{
    PlatformFileSystemService, PlatformLocaleSource, PlatformMimeService,
    PlatformNotificationService, PlatformPowerService, PlatformPrintService,
    PlatformSingleInstanceService, PlatformTrayService, PlatformUrlService,
    PlatformVolumeInfoService,
};

/// Every platform service for the host, constructed by
/// [`install_platform_defaults`].
#[non_exhaustive]
pub struct PlatformServices {
    /// Inbound deep links + `open_url` / scheme registration.
    pub url: PlatformUrlService,
    /// Files, directories, trash, reveal, watches.
    pub filesystem: PlatformFileSystemService,
    /// MIME type lookup + default-app query.
    pub mime: PlatformMimeService,
    /// Status-bar / tray icon.
    pub tray: PlatformTrayService,
    /// Print dialog / print-to-file.
    pub print: PlatformPrintService,
    /// Mounted volumes.
    pub volume_info: PlatformVolumeInfoService,
    /// Sleep/wake — `None` off the macOS main thread.
    pub power: Option<PlatformPowerService>,
    /// User locale preferences — `None` off the macOS main thread.
    pub locale: Option<PlatformLocaleSource>,
    /// User notifications — `None` off the macOS main thread.
    pub notification: Option<PlatformNotificationService>,
    /// Single-instance lock + secondary-launch forwarding.
    pub single_instance: PlatformSingleInstanceService,
    /// The inbound deep-link stream this bundle owns, minted on
    /// first use so construction stays signal-free.
    deep_links: std::cell::RefCell<Option<openapp_signals::Event<crate::Url>>>,
}

impl PlatformServices {
    /// The bundle's inbound deep-link stream: `launch_routes` binds it, and the
    /// umbrella hands it out as `WidgetApp::deep_links` — the ONE inbound door.
    /// Every call returns the same `Event`.
    pub fn deep_links(&self) -> openapp_signals::Event<crate::Url> {
        self.deep_links
            .borrow_mut()
            .get_or_insert_with(openapp_signals::Event::new)
            .clone()
    }

    /// `true` when every main-thread-affine service was constructed (always
    /// off macOS; on macOS only when built on the main thread).
    pub fn is_complete(&self) -> bool {
        self.power.is_some() && self.locale.is_some() && self.notification.is_some()
    }
}

/// Construct the host's service bundle. Infallible; see the module docs for
/// which fields can be `None` and why.
///
/// On macOS it also checks the running system against the framework's floor,
/// macOS 14: below it, one line on stderr names the floor and the running
/// version (once per process; the app keeps running).
pub fn install_platform_defaults() -> PlatformServices {
    #[cfg(any(test, feature = "__test-support"))]
    INSTALLS.with(|n| n.set(n.get() + 1));
    os_floor::check_running_host();
    PlatformServices {
        url: PlatformUrlService::new(),
        filesystem: PlatformFileSystemService::new(),
        mime: PlatformMimeService::new(),
        tray: PlatformTrayService::new(),
        print: PlatformPrintService::new(),
        volume_info: PlatformVolumeInfoService::new(),
        power: PlatformPowerService::new(),
        locale: PlatformLocaleSource::new(),
        notification: PlatformNotificationService::new(),
        single_instance: PlatformSingleInstanceService::new(),
        deep_links: std::cell::RefCell::new(None),
    }
}

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static INSTALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Test-support: how many times [`install_platform_defaults`] has run on this
/// thread (api-deref-removal step 7 — one install per app).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn platform_defaults_install_count_for_test() -> u64 {
    INSTALLS.with(std::cell::Cell::get)
}

/// The oldest macOS the framework supports, checked once at startup.
///
/// The floor is macOS 14 (Sonoma): the AppKit / HIToolbox paths are built and
/// exercised there. An app sets the same floor for its own build with
/// `MACOSX_DEPLOYMENT_TARGET=14.0` (the umbrella crate doc says how); the
/// runtime check covers a binary built with a lower target that is then run on
/// an older system.
pub(crate) mod os_floor {
    /// The macOS floor as `(major, minor)`.
    #[cfg(any(target_os = "macos", test, feature = "__test-support"))]
    pub(crate) const MACOS_FLOOR: (u64, u64) = (14, 0);

    /// The startup notice for a running macOS `major.minor.patch`, or `None`
    /// at or above [`MACOS_FLOOR`].
    #[cfg(any(target_os = "macos", test, feature = "__test-support"))]
    pub(crate) fn below_floor_notice(major: u64, minor: u64, patch: u64) -> Option<String> {
        ((major, minor) < MACOS_FLOOR).then(|| {
            format!(
                "this app needs macOS {}.{} or later; this Mac runs macOS {major}.{minor}.{patch}. \
                 Windows, menus and input may not work.",
                MACOS_FLOOR.0, MACOS_FLOOR.1
            )
        })
    }

    /// Check the running host against the floor: on macOS below
    /// [`MACOS_FLOOR`], write [`below_floor_notice`] to stderr once per process.
    /// A no-op on every other host.
    pub(crate) fn check_running_host() {
        #[cfg(target_os = "macos")]
        {
            static CHECKED: std::sync::Once = std::sync::Once::new();
            CHECKED.call_once(|| {
                let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
                let part = |n: objc2_foundation::NSInteger| u64::try_from(n).unwrap_or(0);
                if let Some(notice) = below_floor_notice(
                    part(v.majorVersion),
                    part(v.minorVersion),
                    part(v.patchVersion),
                ) {
                    eprintln!("[openapp] platform: {notice}");
                }
            });
        }
    }
}

/// Test-support: the startup notice [`install_platform_defaults`] prints for a
/// running macOS `major.minor.patch` (`None` at or above the floor).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn macos_floor_notice_for_test(major: u64, minor: u64, patch: u64) -> Option<String> {
    os_floor::below_floor_notice(major, minor, patch)
}
