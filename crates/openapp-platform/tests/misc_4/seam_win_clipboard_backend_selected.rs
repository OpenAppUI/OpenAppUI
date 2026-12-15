//! plat-03: the platform factory selects a real clipboard transport.
use openapp_platform::Clipboard;

#[test]
fn platform_factory_selects_the_native_clipboard_backend() {
    let expected = match openapp_geo::Platform::current() {
        openapp_geo::Platform::MacOs => "nspasteboard",
        openapp_geo::Platform::Windows | openapp_geo::Platform::Linux => "arboard",
    };
    assert_eq!(Clipboard::platform_backend_kind_for_test(), expected);
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod live {
    use super::Clipboard;
    use windows::core::w;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            // SAFETY: this guard balances the successful OpenClipboard below.
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }
    struct Restore {
        clipboard: arboard::Clipboard,
        text: Option<String>,
        html: Option<String>,
        owned_sequence: Option<u32>,
    }
    impl Restore {
        fn snapshot() -> Self {
            // SAFETY: metadata queries do not decode or change clipboard data.
            let (html_format, initial_sequence) = unsafe {
                (
                    RegisterClipboardFormatW(w!("HTML Format")),
                    GetClipboardSequenceNumber(),
                )
            };
            assert_ne!(html_format, 0);
            // SAFETY: open only to enumerate advertised formats; the guard closes
            // before arboard reads. An opaque format aborts before any test write.
            unsafe {
                OpenClipboard(None).expect("clipboard must be available");
            }
            let close = OpenGuard;
            let mut format = 0;
            loop {
                // SAFETY: enumeration requires the live OpenClipboard guard.
                format = unsafe { EnumClipboardFormats(format) };
                if format == 0 {
                    break;
                }
                assert!(
                    [1, 7, 13, 16, html_format].contains(&format),
                    "clipboard contains an opaque format ({format}); live test leaves it untouched"
                );
            }
            drop(close);
            let mut clipboard = arboard::Clipboard::new().unwrap();
            // SAFETY: only availability, then audited arboard decodes saved formats.
            let text =
                unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() }.then(|| {
                    clipboard
                        .get_text()
                        .expect("save original text without logging it")
                });
            let html = unsafe { IsClipboardFormatAvailable(html_format).is_ok() }.then(|| {
                clipboard
                    .get()
                    .html()
                    .expect("save original HTML without logging it")
            });
            // SAFETY: read-only sequence query; refuse an unstable snapshot.
            assert_eq!(
                unsafe { GetClipboardSequenceNumber() },
                initial_sequence,
                "clipboard changed while taking snapshot; no test write occurred"
            );
            Self {
                clipboard,
                text,
                html,
                owned_sequence: None,
            }
        }
        fn wrote(&mut self) {
            // SAFETY: remember our successful write, so restoration never
            // overwrites a subsequent copy made by the user or another app.
            self.owned_sequence = Some(unsafe { GetClipboardSequenceNumber() });
        }
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: query only. A subsequent external write owns the clipboard.
            if self.owned_sequence != Some(unsafe { GetClipboardSequenceNumber() }) {
                return;
            }
            let restored = match (self.text.as_deref(), self.html.as_deref()) {
                (text, Some(html)) => self.clipboard.set_html(html, text).is_ok(),
                (Some(text), None) => self.clipboard.set_text(text).is_ok(),
                (None, None) => {
                    // SAFETY: restore the originally empty clipboard. The guard
                    // balances our successful open even if clearing fails.
                    unsafe {
                        if OpenClipboard(None).is_err() {
                            false
                        } else {
                            let _close = OpenGuard;
                            EmptyClipboard().is_ok()
                        }
                    }
                }
            };
            assert!(
                restored,
                "restore the original supported clipboard contents"
            );
        }
    }

    #[test]
    #[ignore = "real Windows clipboard; preserves text/HTML or refuses opaque formats before writing"]
    fn native_clipboard_roundtrips_unicode_and_both_formats_in_one_write() {
        let mut restore = Restore::snapshot();
        Clipboard::write_transfer("plain café 😀", Some("<b>café 😀</b>"))
            .expect("native dual-format write");
        restore.wrote();
        assert!(Clipboard::has_text() && Clipboard::has_html());
        assert_eq!(Clipboard::get_text().as_deref(), Some("plain café 😀"));
        assert_eq!(Clipboard::get_html().as_deref(), Some("<b>café 😀</b>"));
        Clipboard::set_text("plain only").unwrap();
        restore.wrote();
        assert!(Clipboard::has_text() && !Clipboard::has_html());
        assert!(Clipboard::get_html().is_none());
        assert_eq!(Clipboard::get_text().as_deref(), Some("plain only"));
    }
}
