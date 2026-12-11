//! Windows [`crate::MimeService`]: `HKCR\\.<ext>`
//! `Content Type` first, the shared static table second;
//! `AssocQueryStringW(ASSOCSTR_EXECUTABLE)` for the default app. Read-only
//! registry use (HKCR is the merged HKLM/HKCU classes view).
//!
//! # SAFETY
//!
//! Both Win32 calls write into local wide buffers of the declared length.

use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};
use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_EXECUTABLE};

use crate::mime::{static_extension_for_mime, static_mime_for_extension, MimeService, MimeType};

/// The Windows MIME backend.
#[derive(Default)]
pub struct WindowsMimeService;

impl WindowsMimeService {
    /// Construct the backend.
    pub fn new() -> Self {
        Self
    }
}

fn dotted(ext: &str) -> Option<Vec<u16>> {
    openapp_platform::__private::wide_null(&format!(".{}", crate::mime::normalize_extension(ext)))
        .ok()
}

/// `HKCR\\.<ext>\\Content Type`, if present.
fn registry_content_type(ext: &str) -> Option<MimeType> {
    let key = dotted(ext)?;
    let mut buf = [0u16; 256];
    let mut size: u32 = (buf.len() * 2) as u32;
    // SAFETY: `buf` / `size` are valid locals; `size` is in bytes.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            PCWSTR(key.as_ptr()),
            w!("Content Type"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if rc.is_err() {
        return None;
    }
    let units = &buf[..(size as usize / 2)];
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    let s = String::from_utf16_lossy(&units[..end]);
    (!s.is_empty()).then(|| MimeType::from(s))
}

impl crate::service_sealed::Sealed for WindowsMimeService {}
impl MimeService for WindowsMimeService {
    fn from_extension(&self, ext: &str) -> Option<MimeType> {
        registry_content_type(ext).or_else(|| static_mime_for_extension(ext))
    }

    fn from_path(&self, path: &Path) -> Option<MimeType> {
        let ext = path.extension()?.to_str()?;
        self.from_extension(ext)
    }

    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        let ext = static_extension_for_mime(mime)?;
        let assoc = dotted(ext)?;
        let mut buf = [0u16; 1024];
        let mut len: u32 = buf.len() as u32;
        // SAFETY: `assoc` is a NUL-terminated wide local; `buf` / `len` are
        // valid locals; `len` is in units.
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_EXECUTABLE,
                PCWSTR(assoc.as_ptr()),
                PCWSTR::null(),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        };
        if hr.is_err() || len == 0 {
            return None;
        }
        let units = &buf[..(len as usize).saturating_sub(1)];
        Some(PathBuf::from(String::from_utf16_lossy(units)))
    }
}
