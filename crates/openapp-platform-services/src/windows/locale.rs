//! Windows [`crate::LocaleSource`]: the user's
//! ordered UI-language list from `GetUserPreferredUILanguages`
//! (`MUI_LANGUAGE_NAME`, the same semantics as macOS `AppleLanguages`),
//! `GetUserDefaultLocaleName` as the fallback, re-read on the message
//! window's `WM_SETTINGCHANGE("intl")`. The independent formatting-region
//! signal reads the explicit region in `GetUserDefaultLocaleName`.
//!
//! # SAFETY
//!
//! Both Win32 calls write into local wide buffers of the declared length.

use openapp_geo::Locale;
use openapp_platform::windows::message_window::setting_changes;
use openapp_signals::{EventSubscription, Signal, SignalScope};
use windows::core::PWSTR;
use windows::Win32::Globalization::{
    GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
};

use crate::locale::{formatting_region_from_tag, parse_preferred_tags, LocaleSource};

/// The Windows locale backend.
pub struct WindowsLocaleSource {
    locales: Signal<Vec<Locale>>,
    /// User-selected formatting region, independent of the UI-language list.
    region: Signal<Option<String>>,
    // The native listener belongs to this source, independently of its construction caller.
    _intl_scope: SignalScope,
    _intl: Option<EventSubscription>,
}

fn read_default_locale_name() -> Option<String> {
    let mut name = [0u16; 85];
    // SAFETY: local output has LOCALE_NAME_MAX_LENGTH units; the returned
    // count includes the terminator, and is checked before slicing.
    let count = unsafe { GetUserDefaultLocaleName(&mut name) };
    if count > 1 && count as usize <= name.len() {
        String::from_utf16(&name[..count as usize - 1]).ok()
    } else {
        None
    }
}
fn read_region() -> Option<String> {
    read_default_locale_name()
        .as_deref()
        .and_then(formatting_region_from_tag)
}

/// Read the ordered UI-language tags (double-NUL list), falling back to the
/// default user locale name; parsed through the shared loop.
pub fn read_preferred_locales() -> Vec<Locale> {
    let mut count: u32 = 0;
    let mut buf = [0u16; 1024];
    let mut len: u32 = buf.len() as u32;
    // SAFETY: `buf` / `len` / `count` are valid locals; the API writes at
    // most `len` units.
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    }
    .is_ok();
    let mut tags: Vec<String> = Vec::new();
    if ok {
        for chunk in buf[..len as usize].split(|&u| u == 0) {
            if chunk.is_empty() {
                continue;
            }
            tags.push(String::from_utf16_lossy(chunk));
        }
    }
    if tags.is_empty() {
        if let Some(name) = read_default_locale_name() {
            tags.push(name);
        }
    }
    parse_preferred_tags(tags.iter().map(String::as_str))
}

impl WindowsLocaleSource {
    /// Construct: a static read now, plus a live re-read on
    /// `WM_SETTINGCHANGE("intl")`, including when constructed before run_app.
    pub fn new() -> Option<Self> {
        let locales = Signal::new(read_preferred_locales());
        let region = Signal::new(read_region());
        let intl_scope = SignalScope::new();
        let intl = Some(intl_scope.run(|| {
            let sink = locales.clone();
            let region_sink = region.clone();
            setting_changes().subscribe(move |change| {
                if change.section.eq_ignore_ascii_case("intl") {
                    sink.set(read_preferred_locales());
                    region_sink.set(read_region());
                }
            })
        }));
        Some(Self {
            locales,
            region,
            _intl_scope: intl_scope,
            _intl: intl,
        })
    }
}

impl LocaleSource for WindowsLocaleSource {
    fn region_signal(&self) -> Signal<Option<String>> {
        self.region.clone()
    }

    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.locales.clone()
    }
}
