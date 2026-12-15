//! Windows clipboard transport, delegated to audited arboard.
#![allow(unsafe_code)]
use crate::clipboard::ClipboardBackend;
use crate::PlatformError;
use windows::core::w;
use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub(crate) struct WindowsClipboardBackend;

fn write(
    action: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), PlatformError> {
    let mut clipboard = arboard::Clipboard::new().map_err(error)?;
    action(&mut clipboard).map_err(error)
}
fn error(error: arboard::Error) -> PlatformError {
    PlatformError::ClipboardAccess {
        message: error.to_string(),
    }
}
impl ClipboardBackend for WindowsClipboardBackend {
    #[cfg(feature = "__test-support")]
    fn kind(&self) -> &'static str {
        "arboard"
    }
    fn set_text(&self, text: &str) -> Result<(), PlatformError> {
        write(|clipboard| clipboard.set_text(text))
    }
    fn set_html(&self, html: &str) -> Result<(), PlatformError> {
        write(|clipboard| clipboard.set_html(html, None))
    }
    fn get_text(&self) -> Option<String> {
        arboard::Clipboard::new().ok()?.get_text().ok()
    }
    fn get_html(&self) -> Option<String> {
        arboard::Clipboard::new().ok()?.get().html().ok()
    }
    fn write_transfer(&self, plain: &str, html: Option<&str>) -> Result<(), PlatformError> {
        match html {
            // arboard holds one OpenClipboard guard across the plain and HTML
            // writes. A second generation would clear one of these formats.
            Some(html) => write(|clipboard| clipboard.set_html(html, Some(plain))),
            None => self.set_text(plain),
        }
    }
    fn has_text(&self) -> bool {
        // SAFETY: format availability only; no clipboard handle or payload is
        // acquired and no delayed-rendering owner is asked to decode contents.
        unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() }
    }
    fn has_html(&self) -> bool {
        // SAFETY: the static NUL-terminated format name registers/looks up the
        // standard CF_HTML identifier. Availability never decodes the payload.
        unsafe {
            let format = RegisterClipboardFormatW(w!("HTML Format"));
            format != 0 && IsClipboardFormatAvailable(format).is_ok()
        }
    }
}
