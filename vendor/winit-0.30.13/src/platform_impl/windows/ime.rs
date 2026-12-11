use std::ffi::{c_void, OsString};
use std::os::windows::prelude::OsStringExt;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Globalization::HIMC;
use windows_sys::Win32::UI::Input::Ime::{
    ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext,
    ImmSetCandidateWindow, ImmSetCompositionWindow, ATTR_TARGET_CONVERTED,
    ATTR_TARGET_NOTCONVERTED, CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, GCS_COMPATTR,
    GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR, IACE_CHILDREN, IACE_DEFAULT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_IMMENABLED};

use crate::dpi::{Position, Size};
use crate::platform::windows::HWND;

pub struct ImeContext {
    hwnd: HWND,
    himc: HIMC,
}

impl ImeContext {
    pub unsafe fn current(hwnd: HWND) -> Self {
        let himc = unsafe { ImmGetContext(hwnd) };
        ImeContext { hwnd, himc }
    }

    pub unsafe fn get_composing_text_and_cursor(
        &self,
    ) -> Option<(String, Option<usize>, Option<usize>)> {
        let text = unsafe { self.get_composition_string(GCS_COMPSTR) }?;
        let attrs = unsafe { self.get_composition_data(GCS_COMPATTR) }.unwrap_or_default();

        let mut first = None;
        let mut last = None;
        let mut boundary_before_char = 0;
        let mut attr_idx = 0;

        for chr in text.chars() {
            let Some(attr) = attrs.get(attr_idx).copied() else {
                break;
            };

            let char_is_targeted =
                attr as u32 == ATTR_TARGET_CONVERTED || attr as u32 == ATTR_TARGET_NOTCONVERTED;

            if first.is_none() && char_is_targeted {
                first = Some(boundary_before_char);
            } else if first.is_some() && last.is_none() && !char_is_targeted {
                last = Some(boundary_before_char);
            }

            boundary_before_char += chr.len_utf8();
            attr_idx += chr.len_utf16();
        }

        if first.is_some() && last.is_none() {
            last = Some(text.len());
        } else if first.is_none() {
            // IME haven't split words and select any clause yet, so trying to retrieve normal
            // cursor.
            let cursor = unsafe { self.get_composition_cursor(&text) };
            first = cursor;
            last = cursor;
        }

        Some((text, first, last))
    }

    pub unsafe fn get_composed_text(&self) -> Option<String> {
        unsafe { self.get_composition_string(GCS_RESULTSTR) }
    }

    unsafe fn get_composition_cursor(&self, text: &str) -> Option<usize> {
        let cursor = unsafe { ImmGetCompositionStringW(self.himc, GCS_CURSORPOS, null_mut(), 0) };
        (cursor >= 0).then(|| byte_for_utf16_units(text, cursor as usize))
    }

    unsafe fn get_composition_string(&self, gcs_mode: u32) -> Option<String> {
        let data = unsafe { self.get_composition_data(gcs_mode) }?;
        let (prefix, shorts, suffix) = unsafe { data.align_to::<u16>() };
        if prefix.is_empty() && suffix.is_empty() {
            OsString::from_wide(shorts).into_string().ok()
        } else {
            None
        }
    }

    unsafe fn get_composition_data(&self, gcs_mode: u32) -> Option<Vec<u8>> {
        let size = match unsafe { ImmGetCompositionStringW(self.himc, gcs_mode, null_mut(), 0) } {
            0 => return Some(Vec::new()),
            size if size < 0 => return None,
            size => size,
        };

        let mut buf = Vec::<u8>::with_capacity(size as _);
        let size = unsafe {
            ImmGetCompositionStringW(
                self.himc,
                gcs_mode,
                buf.as_mut_ptr() as *mut c_void,
                size as _,
            )
        };

        if size < 0 {
            None
        } else {
            unsafe { buf.set_len(size as _) };
            Some(buf)
        }
    }

    pub unsafe fn set_ime_cursor_area(&self, spot: Position, size: Size, scale_factor: f64) {
        if !unsafe { ImeContext::system_has_ime() } {
            return;
        }

        let (x, y) = spot.to_physical::<i32>(scale_factor).into();
        let (width, height): (i32, i32) = size.to_physical::<i32>(scale_factor).into();
        let rc_area = RECT { left: x, top: y, right: x + width, bottom: y + height };
        let candidate_form = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_EXCLUDE,
            ptCurrentPos: POINT { x, y },
            rcArea: rc_area,
        };
        let composition_form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT { x, y: y + height },
            rcArea: rc_area,
        };

        unsafe {
            ImmSetCompositionWindow(self.himc, &composition_form);
            ImmSetCandidateWindow(self.himc, &candidate_form);
        }
    }

    pub unsafe fn set_ime_allowed(hwnd: HWND, allowed: bool) {
        if !unsafe { ImeContext::system_has_ime() } {
            return;
        }

        if allowed {
            unsafe { ImmAssociateContextEx(hwnd, 0, IACE_DEFAULT) };
        } else {
            unsafe { ImmAssociateContextEx(hwnd, 0, IACE_CHILDREN) };
        }
    }

    unsafe fn system_has_ime() -> bool {
        unsafe { GetSystemMetrics(SM_IMMENABLED) != 0 }
    }
}

/// Convert a UTF-16 code-unit offset into a UTF-8 byte boundary.
/// A mid-surrogate offset floors to its scalar's start; an oversized offset
/// clamps to the end. This only converts the plain GCS_CURSORPOS fallback.
fn byte_for_utf16_units(text: &str, units: usize) -> usize {
    let mut consumed = 0usize;
    for (byte, ch) in text.char_indices() {
        if consumed >= units || consumed + ch.len_utf16() > units {
            return byte;
        }
        consumed += ch.len_utf16();
    }
    text.len()
}

impl Drop for ImeContext {
    fn drop(&mut self) {
        unsafe { ImmReleaseContext(self.hwnd, self.himc) };
    }
}

#[cfg(test)]
mod cursor_offset_tests {
    use super::byte_for_utf16_units;

    #[test]
    fn plain_cursor_utf16_offsets_floor_and_clamp_to_utf8_boundaries() {
        // Independent literal offsets: zero/end, BMP, astral, mixed,
        // oversized and inside a surrogate pair.
        for (text, units, expected) in [
            ("", 0, 0),
            ("", 1, 0),
            ("", 2147483647, 0),
            ("ab", 0, 0),
            ("ab", 1, 1),
            ("ab", 2, 2),
            ("ab", 3, 2),
            ("あい", 0, 0),
            ("あい", 1, 3),
            ("あい", 2, 6),
            ("あい", 3, 6),
            ("éあ", 0, 0),
            ("éあ", 1, 2),
            ("éあ", 2, 5),
            ("éあ", 2147483647, 5),
            ("😀😀", 0, 0),
            ("😀😀", 2, 4),
            ("😀😀", 1, 0),
            ("😀😀", 3, 4),
            ("😀😀", 4, 8),
            ("😀😀", 5, 8),
            ("😀😀", 2147483647, 8),
            ("a😀b", 0, 0),
            ("a😀b", 1, 1),
            ("a😀b", 2, 1),
            ("a😀b", 3, 5),
            ("a😀b", 4, 6),
            ("a😀b", 5, 6),
            ("a😀b", 2147483647, 6),
        ] {
            let byte = byte_for_utf16_units(text, units);
            assert_eq!(byte, expected, "{text:?}, UTF-16 offset {units}");
            assert!(text.is_char_boundary(byte));
        }
    }

    #[test]
    fn plain_cursor_matches_independent_utf16_prefix_decode_oracle() {
        // Encode/truncate/decode is independent of the converter's scalar scan.
        for text in ["", "ab", "あい", "éあ", "😀😀", "a😀b", "👨‍👩‍👧🇯🇵", "e\u{301}", "مرحبا"] {
            let encoded: Vec<u16> = text.encode_utf16().collect();
            for units in 0..=encoded.len() + 3 {
                let mut prefix = encoded[..units.min(encoded.len())].to_vec();
                if matches!(prefix.last(), Some(0xD800..=0xDBFF)) {
                    prefix.pop();
                }
                let expected = String::from_utf16(&prefix).expect("complete scalar prefix").len();
                let byte = byte_for_utf16_units(text, units);
                assert_eq!(byte, expected, "{text:?}, UTF-16 offset {units}");
                assert!(text.is_char_boundary(byte));
            }
        }
        assert_eq!(byte_for_utf16_units("😀😀", usize::MAX), 8);
    }
}
