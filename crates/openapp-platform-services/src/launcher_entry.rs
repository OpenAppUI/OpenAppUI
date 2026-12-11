//! The dock / launcher badge and progress publisher, the same type on every
//! host.
//!
//! This newtype wraps the Linux `com.canonical.Unity.LauncherEntry`
//! publisher behind a private cfg-selected field; on a host without a
//! launcher-entry protocol [`LauncherEntry::new`] reports a typed
//! `PlatformError::Unsupported` (the same error the Linux backend returns
//! without a session bus), and [`LauncherEntry::is_available`] says up front
//! whether the protocol is built in. macOS (the dock badge) and Windows (the
//! taskbar overlay) have no backend behind this type: [`LauncherEntry::new`]
//! reports `Unsupported` there.

use openapp_platform::PlatformError;

#[cfg(target_os = "linux")]
type Backend = crate::linux::launcher_entry::LauncherEntry;
/// No launcher-entry protocol on this host: never constructed.
#[cfg(not(target_os = "linux"))]
type Backend = ();

/// A live dock / launcher badge registration for one app id.
///
/// Drop clears the badge and releases the registration.
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct LauncherEntry {
    inner: Backend,
}

impl LauncherEntry {
    /// Whether this build carries a launcher-entry publisher (`true` on
    /// Linux). It cannot tell whether a dock or panel listens: a publisher
    /// whose badge nobody shows is not detectable, and `update` still
    /// succeeds there.
    #[must_use]
    pub const fn is_available() -> bool {
        cfg!(target_os = "linux")
    }

    /// Register the badge publisher for `app_id` (the desktop-entry id, e.g.
    /// `com.example.Notes`). `Err(PlatformError::Unsupported { capability:
    /// "launcher-entry", .. })` on a host without the protocol or without a
    /// session bus; an invalid id is an error on every host.
    pub fn new(app_id: &str) -> Result<Self, PlatformError> {
        #[cfg(target_os = "linux")]
        {
            Backend::new(app_id).map(|inner| Self { inner })
        }
        #[cfg(not(target_os = "linux"))]
        {
            crate::app_dir::validate_app_id(app_id, "launcher_entry")?;
            Err(PlatformError::Unsupported {
                capability: "launcher-entry",
                backend: "none",
            })
        }
    }

    /// Publish the badge: `count` (`None` hides it), `progress` in `0.0..=1.0`
    /// (`None` hides the bar) and the `urgent` flag.
    pub fn update(
        &self,
        count: Option<i64>,
        progress: Option<f64>,
        urgent: bool,
    ) -> Result<(), PlatformError> {
        #[cfg(target_os = "linux")]
        {
            self.inner.update(count, progress, urgent)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (self.inner, count, progress, urgent);
            Err(PlatformError::Unsupported {
                capability: "launcher-entry",
                backend: "none",
            })
        }
    }
}

/// Dropping the entry clears the badge and releases the registration (the
/// `#[must_use]` promise), in this one place for every host.
impl Drop for LauncherEntry {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            let _ = self.inner.update(None, None, false);
        }
    }
}
