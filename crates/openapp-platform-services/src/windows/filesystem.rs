//! Windows [`crate::FileSystemService`]: `std::fs`
//! for read/write/list, `notify` (ReadDirectoryChangesW) for watches,
//! `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` for the Recycle Bin and
//! `SHOpenFolderAndSelectItems` for Explorer reveal.
//!
//! # SAFETY
//!
//! Every Win32 call sits in an `unsafe {}` block with a `// SAFETY:`
//! comment. Wide strings passed by pointer are locals that outlive the call;
//! the PIDL from `SHParseDisplayName` is freed with `ILFree` on every path.

use std::path::Path;

use openapp_platform::PlatformError;
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILFree, SHFileOperationW, SHOpenFolderAndSelectItems, SHParseDisplayName, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
};

use crate::filesystem::{FileSystemService, FsEntry, FsWatch};

/// The Windows file-system backend. Stateless; `Default` because the inline
/// file picker constructs it.
#[derive(Default)]
pub struct WindowsFileSystemService {
    _private: (),
}

impl WindowsFileSystemService {
    /// Construct the backend.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

/// `path` as a NUL-terminated wide string (with `extra_nul` for the
/// double-NUL list `SHFileOperationW` expects).
fn wide(path: &Path, extra_nul: bool) -> Result<Vec<u16>, PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    let mut w = openapp_platform::__private::wide_null_units(path.as_os_str().encode_wide())?;
    if extra_nul {
        w.push(0);
    }
    Ok(w)
}

impl crate::service_sealed::Sealed for WindowsFileSystemService {}
impl FileSystemService for WindowsFileSystemService {
    #[cfg(feature = "fs-watch")]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::filesystem::watch_notify(path, recursive)
    }

    #[cfg(not(feature = "fs-watch"))]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::NoopFileSystemService::new().watch(path, recursive)
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        crate::filesystem::read_dir_std(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        crate::filesystem::read_file_std(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        crate::filesystem::write_file_std(path, bytes)
    }

    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError> {
        // FOF_ALLOWUNDO is ignored for relative pFrom paths. Resolve before
        // encoding so a relative trash request cannot silently become deletion.
        let absolute = crate::filesystem::absolute_trash_path(path)?;
        let from = wide(&absolute, true)?;
        let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
        let mut op = SHFILEOPSTRUCTW {
            hwnd: Default::default(),
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            pTo: PCWSTR::null(),
            fFlags: flags.0 as u16,
            fAnyOperationsAborted: false.into(),
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: PCWSTR::null(),
        };
        // SAFETY: `op` is fully initialised; `from` is a double-NUL wide list
        // that outlives the call; no name mappings are requested.
        let rc = unsafe { SHFileOperationW(&mut op) };
        if rc != 0 || op.fAnyOperationsAborted.as_bool() {
            return Err(PlatformError::FileSystem {
                operation: "move_to_trash",
                message: format!(
                    "SHFileOperationW(FO_DELETE) returned {rc} (aborted={}) for {}",
                    op.fAnyOperationsAborted.as_bool(),
                    path.display()
                ),
            });
        }
        Ok(())
    }

    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError> {
        let name = reveal_name(path)?;
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `name` is a NUL-terminated wide path; `pidl` is a valid
        // out-param. A failure leaves `pidl` null.
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl, 0, None) }.map_err(
            |e| PlatformError::FileSystem {
                operation: "reveal",
                message: format!("SHParseDisplayName({}) failed: {e}", path.display()),
            },
        )?;
        // SAFETY: `pidl` is the live PIDL just parsed; the STA main thread
        // (svc-04) is the caller. It is freed below on both paths.
        let result = unsafe { SHOpenFolderAndSelectItems(pidl, None, 0) };
        // SAFETY: frees the PIDL SHParseDisplayName allocated.
        unsafe { ILFree(Some(pidl)) };
        result.map_err(|e| PlatformError::FileSystem {
            operation: "reveal",
            message: format!("SHOpenFolderAndSelectItems({}) failed: {e}", path.display()),
        })
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::WindowsFileSystem
    }
}

// Shell parsing does not accept the extended prefix emitted by canonicalize.
// Strip it only for ordinary drive/UNC spellings whose components do not rely
// on extended-path semantics. Keep all other spellings, and every UTF-16 unit.
fn reveal_name(path: &Path) -> Result<Vec<u16>, PlatformError> {
    let name = wide(path, false).map_err(|_| PlatformError::FileSystem {
        operation: "reveal",
        message: "reveal path contains an interior NUL".into(),
    })?;
    let raw = &name[..name.len() - 1];
    let prefix = [92, 92, 63, 92];
    if !raw.starts_with(&prefix) {
        return Ok(name);
    }
    if raw.len() >= 7
        && matches!(raw[4], 65..=90 | 97..=122)
        && raw[5..7] == [58, 92]
        && ordinary_shell_components(&raw[7..])
    {
        let mut result = raw[4..].to_vec();
        result.push(0);
        return Ok(result);
    }
    if raw.starts_with(&[92, 92, 63, 92, 85, 78, 67, 92]) {
        let tail = &raw[8..];
        let roots: Vec<_> = tail.split(|unit| *unit == 92).take(2).collect();
        if roots.len() == 2
            && roots.iter().all(|part| !part.is_empty())
            && ordinary_shell_components(tail)
        {
            let mut result = vec![92, 92];
            result.extend_from_slice(tail);
            result.push(0);
            return Ok(result);
        }
    }
    Ok(name)
}

fn ordinary_shell_components(tail: &[u16]) -> bool {
    let mut parts = tail.split(|unit| *unit == 92).peekable();
    while let Some(part) = parts.next() {
        // A final separator names the same directory; interior empty parts
        // would require normalization and are left in their extended spelling.
        if part.is_empty() && parts.peek().is_none() {
            return true;
        }
        if !ordinary_shell_component(part) {
            return false;
        }
    }
    true
}

fn ordinary_shell_component(part: &[u16]) -> bool {
    if part.is_empty()
        || part == [46]
        || part == [46, 46]
        || matches!(part.last(), Some(32 | 46))
        || part
            .iter()
            .any(|unit| matches!(*unit, 0..=31 | 34 | 42 | 47 | 58 | 60 | 62 | 63 | 124))
    {
        return false;
    }
    let mut stem = part.split(|unit| *unit == 46).next().unwrap();
    while stem.last() == Some(&32) {
        stem = &stem[..stem.len() - 1];
    }
    let upper: Vec<u16> = stem
        .iter()
        .map(|unit| match *unit {
            97..=122 => *unit - 32,
            other => other,
        })
        .collect();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"]
        .iter()
        .any(|name| upper.iter().copied().eq(name.encode_utf16()))
    {
        return false;
    }
    !(upper.len() == 4
        && (upper[..3] == [67, 79, 77] || upper[..3] == [76, 80, 84])
        && matches!(upper[3], 48..=57 | 0x00b9 | 0x00b2 | 0x00b3))
}

#[cfg(test)]
mod shell_reveal_names {
    use super::*;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};

    fn encoded(name: &str) -> Vec<u16> {
        name.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[test]
    fn canonical_drive_and_unc_names_reach_shell_form() {
        for (input, expected) in [
            (r"\\?\C:\owned\日本-😀.txt", r"C:\owned\日本-😀.txt"),
            (
                r"\\?\UNC\server\share\日本-😀.txt",
                r"\\server\share\日本-😀.txt",
            ),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\server\share\", r"\\server\share\"),
        ] {
            assert_eq!(
                reveal_name(Path::new(input)).unwrap(),
                encoded(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn interior_nul_is_rejected_before_shell_parsing() {
        let service = WindowsFileSystemService::new();
        for name in ["C:\\owned\\bad\0name", "\\\\?\\C:\\owned\\bad\0name"] {
            match service.reveal_in_file_manager(Path::new(name)) {
                Err(PlatformError::FileSystem { operation, message }) => {
                    assert_eq!(operation, "reveal");
                    assert_eq!(message, "reveal path contains an interior NUL");
                }
                other => panic!("NUL must be rejected before any Shell call: {other:?}"),
            }
        }
    }

    #[test]
    fn ordinary_shell_names_stay_byte_exact() {
        for input in [
            r"C:\owned\file name.txt",
            r"\\server\share\日本.txt",
            r"relative\file.txt",
        ] {
            assert_eq!(reveal_name(Path::new(input)).unwrap(), encoded(input));
        }
    }

    #[test]
    fn unpaired_utf16_surrogate_is_preserved() {
        let mut input: Vec<u16> = r"\\?\C:\owned\".encode_utf16().collect();
        input.extend([0xd800, b'.' as u16, b't' as u16]);
        let path = OsString::from_wide(&input);
        let mut expected: Vec<u16> = r"C:\owned\".encode_utf16().collect();
        expected.extend([0xd800, b'.' as u16, b't' as u16, 0]);
        assert_eq!(reveal_name(Path::new(&path)).unwrap(), expected);
    }

    #[test]
    fn normalization_hazards_keep_extended_spelling() {
        for input in [
            r"\\?\C:\owned\file.",
            r"\\?\C:\owned\file ",
            r"\\?\C:\owned\.\file",
            r"\\?\C:\owned\..\file",
            r"\\?\C:\owned/file",
            r"\\?\C:\owned\file:stream",
            r"\\?\C:\owned\CON",
            r"\\?\C:\owned\con.txt",
            r"\\?\C:\owned\CON .txt",
            r"\\?\C:\owned\CONIN$",
            r"\\?\C:\owned\NUL",
            r"\\?\C:\owned\prn.ext",
            r"\\?\C:\owned\AUX",
            r"\\?\C:\owned\COM1.txt",
            r"\\?\C:\owned\lpt9",
            r"\\?\C:\owned\COM¹",
            r"\\?\C:\owned\LPT².ext",
            r"\\?\C:\owned\COM³",
            r"\\?\C:\owned\bad*name",
            r"\\?\C:\owned\bad?name",
            r"\\?\C:\owned\bad<name",
            r"\\?\C:\owned\bad|name",
            "\\\\?\\C:\\owned\\bad\u{1f}name",
            r"\\?\C:\owned\\file",
            r"\\?\UNC\server",
            r"\\?\Volume{123}\owned",
            r"\\.\C:\owned",
        ] {
            assert_eq!(
                reveal_name(Path::new(input)).unwrap(),
                encoded(input),
                "{input:?}"
            );
        }
        assert_eq!(
            reveal_name(Path::new(r"\\?\C:\owned\COM10.txt")).unwrap(),
            encoded(r"C:\owned\COM10.txt")
        );
    }
}
