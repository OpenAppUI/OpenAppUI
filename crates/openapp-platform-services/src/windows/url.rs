//! Windows [`crate::UrlService`]: `ShellExecuteW
//! ("open")` for [`crate::UrlService::open`], `HKCU\\Software\\Classes\\<scheme>`
//! registration for [`crate::UrlService::register_scheme`] (the entries come from
//! the pure `crate::url::scheme_registry_entries`). The inbound deep-link
//! signal is fed by argv at boot + the single-instance pipe.
//!
//! # SAFETY
//!
//! Every Win32 call sits in an `unsafe {}` block with a `// SAFETY:` comment;
//! wide strings are locals that outlive the call; every opened key is
//! closed.

use openapp_platform::PlatformError;
use url::Url;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::url::UrlService;

/// The Windows URL backend. It opens URLs through ShellExecuteW and registers
/// schemes under the current user’s Classes registry. Inbound links arrive
/// through `openapp_platform::launch_routes` (startup and single-instance
/// delivery) and reach `WidgetApp::deep_links`.
#[derive(Default)]
pub struct WindowsUrlService {
    _private: (),
}

impl WindowsUrlService {
    /// Construct the backend.
    pub fn new() -> Self {
        Self::default()
    }
}

impl crate::service_sealed::Sealed for WindowsUrlService {}
impl UrlService for WindowsUrlService {
    fn open(&self, url: &Url) -> Result<(), PlatformError> {
        let target = openapp_platform::__private::wide_null(url.as_str())?;
        // SAFETY: the operation and target are NUL-terminated wide strings
        // outliving the call; no parameters, no directory, no owner window.
        let h = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns an HINSTANCE-typed error code: > 32 = success.
        let code = h.0 as isize;
        if code > 32 {
            Ok(())
        } else {
            log::warn!("WindowsUrlService::open({url}): ShellExecuteW returned {code}");
            Err(PlatformError::Unsupported {
                capability: "url_open",
                backend: "shellexecute",
            })
        }
    }

    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError> {
        let exe = std::env::current_exe().map_err(|e| PlatformError::FileSystem {
            operation: "url_register_scheme",
            message: format!("current_exe: {e}"),
        })?;
        for entry in crate::url::scheme_registry_entries(scheme, &exe)? {
            let key_path = openapp_platform::__private::wide_null(&entry.key_path)?;
            let mut hkey = HKEY::default();
            // SAFETY: all strings are NUL-terminated wide locals; `hkey` is a
            // valid out-param; the key is closed below.
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key_path.as_ptr()),
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut hkey,
                    None,
                )
            }
            .ok()
            .map_err(|e| PlatformError::FileSystem {
                operation: "url_register_scheme",
                message: format!("RegCreateKeyExW({}) failed: {e}", entry.key_path),
            })?;
            let name = openapp_platform::__private::wide_null(&entry.value_name)?;
            let data = openapp_platform::__private::wide_null(&entry.data)?;
            let bytes: &[u8] = bytemuck_free_cast(&data);
            // SAFETY: `hkey` is open; the name (empty = default value) and
            // data are wide locals; REG_SZ data includes its NUL.
            let set = unsafe {
                RegSetValueExW(
                    hkey,
                    if entry.value_name.is_empty() {
                        PCWSTR::null()
                    } else {
                        PCWSTR(name.as_ptr())
                    },
                    None,
                    REG_SZ,
                    Some(bytes),
                )
            }
            .ok();
            // SAFETY: closes the key opened above.
            let _ = unsafe { RegCloseKey(hkey) };
            set.map_err(|e| PlatformError::FileSystem {
                operation: "url_register_scheme",
                message: format!(
                    "RegSetValueExW({}\\{}) failed: {e}",
                    entry.key_path, entry.value_name
                ),
            })?;
        }
        Ok(())
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::WindowsUrl
    }
}

/// View a `u16` buffer as bytes (little-endian, as the registry stores
/// `REG_SZ`).
fn bytemuck_free_cast(units: &[u16]) -> &[u8] {
    // SAFETY: `u16` has no padding and any bit pattern is a valid `u8`; the
    // slice covers exactly `len * 2` bytes of the same allocation.
    unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * 2) }
}
