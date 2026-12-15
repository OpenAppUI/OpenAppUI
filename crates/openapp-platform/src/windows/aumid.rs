//! Installer-owned identity binding before any Windows UI bootstrap.
//! No shortcut, registry or profile creation/repair occurs here.
//!
//! # SAFETY
//! The process identity is serialized by PROCESS and frozen before any native
//! UI bootstrap. UTF-16 input is bounded, contains no embedded NUL, and its
//! owned terminating allocation outlives the synchronous Shell setter. No
//! pointer or Windows value crosses this module's boundary or a callback.
use crate::PlatformError;
#[cfg(windows)]
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct IdentityState {
    frozen: bool,
    id: Option<String>,
}

use crate::identity::validate_aumid as validate;

fn failure(message: impl Into<String>) -> PlatformError {
    PlatformError::WindowCreation {
        backend: "windows-aumid",
        message: message.into(),
    }
}

impl IdentityState {
    /// Preserve ordinal identity. A process cannot become a different installed
    /// application when a later window supplies a different app_id.
    pub(crate) fn prepare(
        &mut self,
        id: Option<&str>,
        set: impl FnOnce(&str) -> Result<(), PlatformError>,
    ) -> Result<(), PlatformError> {
        if let Some(id) = id {
            validate(id)?;
        }
        if self.frozen {
            return self.check_window(id);
        }
        if let Some(id) = id {
            set(id)?;
            self.id = Some(id.to_owned());
        }
        self.frozen = true;
        Ok(())
    }

    pub(crate) fn check_window(&self, id: Option<&str>) -> Result<(), PlatformError> {
        if let Some(id) = id {
            validate(id)?;
            if !self.frozen || self.id.as_deref() != Some(id) {
                return Err(failure(
                    "window AppUserModelID differs from frozen process identity",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
static PROCESS: Mutex<IdentityState> = Mutex::new(IdentityState {
    frozen: false,
    id: None,
});

#[cfg(windows)]
pub(crate) fn prepare(id: Option<&str>) -> Result<(), PlatformError> {
    PROCESS
        .lock()
        .map_err(|_| failure("identity lock poisoned"))?
        .prepare(id, |id| {
            use windows::core::PCWSTR;
            use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
            let wide = crate::identity::wide_null(id)?;
            // SAFETY: owned NUL-terminated UTF-16 input lives through the synchronous
            // Shell call; validation excludes embedded NUL and bounds ID length.
            unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(wide.as_ptr())) }
                .map_err(|error| failure(format!("identity assignment failed: {error}")))
        })
}

#[cfg(windows)]
pub(crate) fn check_window(id: Option<&str>) -> Result<(), PlatformError> {
    PROCESS
        .lock()
        .map_err(|_| failure("identity lock poisoned"))?
        .check_window(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn exact_installer_identity_set_once_conflicts_and_late_assignment_refused() {
        let calls = Cell::new(0);
        let set = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(())
        };
        let mut state = IdentityState::default();
        state.prepare(Some("com.openapp.todo"), set).unwrap();
        state.prepare(Some("com.openapp.todo"), set).unwrap();
        assert_eq!(calls.get(), 1);
        assert!(state.check_window(Some("COM.openapp.todo")).is_err());
        assert!(state.check_window(Some("OpenApp.Examples.todo")).is_err());
        let mut anonymous = IdentityState::default();
        anonymous
            .prepare(None, |_| panic!("anonymous must not call Shell"))
            .unwrap();
        assert!(anonymous.prepare(Some("com.openapp.todo"), set).is_err());
    }
    #[test]
    fn failed_assignment_does_not_freeze_or_claim_identity() {
        let mut state = IdentityState::default();
        assert!(state
            .prepare(Some("com.openapp.todo"), |_| Err(failure("injected")))
            .is_err());
        assert!(!state.frozen);
        state.prepare(Some("com.openapp.todo"), |_| Ok(())).unwrap();
    }
    #[test]
    fn invalid_identity_is_rejected_before_setter() {
        for value in ["", "a b", "a\0b", &"x".repeat(129), &"\u{1f680}".repeat(65)] {
            assert!(IdentityState::default()
                .prepare(Some(value), |_| panic!("setter must not run"))
                .is_err());
        }
        validate(&"x".repeat(128)).unwrap();
    }
}
