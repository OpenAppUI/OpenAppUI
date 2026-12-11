//! Windows spelling via audited COM bindings. Native interfaces stay on one
//! lazily started MTA worker, and only owned Rust values cross its bounded queue.
#![allow(unsafe_code)]
use super::{SpellCheckProvider, WordVerdict};
use openapp_geo::Locale;
use std::collections::HashMap;
use std::sync::{
    mpsc::{self, Receiver, SyncSender},
    Arc, OnceLock,
};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Globalization::{
    ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory, CORRECTIVE_ACTION_NONE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};

enum Request {
    Check(String, String, SyncSender<WordVerdict>),
    Suggest(String, String, usize, SyncSender<Vec<String>>),
    Supports(String, SyncSender<bool>),
    Write(String, String, bool, SyncSender<Result<(), String>>),
}
/// Native Windows system spell checker, created without touching caller COM.
/// `shared` providers share native checker instances and session Ignore state.
#[derive(Clone, Default)]
pub struct WindowsSpellCheckerProvider {
    worker: Arc<OnceLock<Option<SyncSender<Request>>>>,
}
impl WindowsSpellCheckerProvider {
    /// Construct an independent checker scope. The native worker starts on first use.
    pub fn new() -> Self {
        Self::default()
    }
    /// Process-shared checker scope used by default widgets and OS delegates.
    pub fn shared() -> Self {
        static SHARED: OnceLock<WindowsSpellCheckerProvider> = OnceLock::new();
        SHARED.get_or_init(Self::new).clone()
    }
    fn request<R>(&self, build: impl FnOnce(SyncSender<R>) -> Request) -> Option<R> {
        let sender = self
            .worker
            .get_or_init(|| {
                let (sender, receiver) = mpsc::sync_channel(64);
                std::thread::Builder::new()
                    .name("OpenApp native spelling".into())
                    .spawn(move || serve(receiver))
                    .ok()?;
                Some(sender)
            })
            .as_ref()?;
        let (reply, result) = mpsc::sync_channel(1);
        // Bounded backpressure/error paths never indefinitely park the caller.
        sender.try_send(build(reply)).ok()?;
        result.recv_timeout(Duration::from_secs(8)).ok()
    }
    /// Learn a word in the OS dictionary for this locale. This persists user data.
    /// Returns an error for unsupported locales, malformed input or native failure.
    pub fn learn_word(&self, word: &str, locale: &Locale) -> Result<(), String> {
        self.write(word, locale, true)
    }
    /// Ignore a word for this native checker scope without writing a dictionary file.
    pub fn ignore_word(&self, word: &str, locale: &Locale) -> Result<(), String> {
        self.write(word, locale, false)
    }
    fn write(&self, word: &str, locale: &Locale, learn: bool) -> Result<(), String> {
        if !usable(word) {
            return Err("invalid native spelling word".into());
        }
        self.request(|reply| Request::Write(word.into(), locale.as_bcp47().into(), learn, reply))
            .unwrap_or_else(|| Err("native spelling worker unavailable".into()))
    }
}
fn usable(word: &str) -> bool {
    !word.is_empty() && !word.contains('\0') && word.len() <= 16384
}
impl SpellCheckProvider for WindowsSpellCheckerProvider {
    fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict {
        if !usable(word) {
            return WordVerdict::Skip;
        }
        self.request(|reply| Request::Check(word.into(), locale.as_bcp47().into(), reply))
            .unwrap_or(WordVerdict::Correct)
    }
    fn suggestions(&self, word: &str, locale: &Locale, max: usize) -> Vec<String> {
        if max == 0 || !usable(word) {
            return Vec::new();
        }
        self.request(|reply| {
            Request::Suggest(word.into(), locale.as_bcp47().into(), max.min(64), reply)
        })
        .unwrap_or_default()
    }
    fn supports_locale(&self, locale: &Locale) -> bool {
        self.request(|reply| Request::Supports(locale.as_bcp47().into(), reply))
            .unwrap_or(false)
    }
}
struct Apartment;
impl Apartment {
    fn mta() -> windows::core::Result<Self> {
        // SAFETY: this dedicated worker is new; initialize only its own apartment.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard balances its successful initialization on the same worker.
        unsafe {
            CoUninitialize();
        }
    }
}
struct Worker {
    checkers: HashMap<String, ISpellChecker>,
    factory: Option<ISpellCheckerFactory>,
}
impl Worker {
    fn supports(&self, tag: &str) -> bool {
        let Some(factory) = &self.factory else {
            return false;
        };
        let Ok(tag) = openapp_platform::__private::wide_null(tag) else {
            return false;
        };
        // SAFETY: owned NUL-terminated BCP-47 tag lives through the call.
        unsafe { factory.IsSupported(PCWSTR(tag.as_ptr())) }
            .map(|v| v.as_bool())
            .unwrap_or(false)
    }
    fn checker(&mut self, tag: &str) -> Option<ISpellChecker> {
        if let Some(checker) = self.checkers.get(tag) {
            return Some(checker.clone());
        }
        if !self.supports(tag) {
            return None;
        }
        let name = openapp_platform::__private::wide_null(tag).ok()?;
        // SAFETY: the factory and all returned interfaces stay in this worker apartment.
        let checker = unsafe {
            self.factory
                .as_ref()?
                .CreateSpellChecker(PCWSTR(name.as_ptr()))
        }
        .ok()?;
        self.checkers.insert(tag.to_owned(), checker.clone());
        Some(checker)
    }
    fn check(&mut self, word: &str, tag: &str) -> WordVerdict {
        let Some(checker) = self.checker(tag) else {
            return WordVerdict::Correct;
        };
        let Ok(word) = openapp_platform::__private::wide_null(word) else {
            return WordVerdict::Correct;
        };
        // SAFETY: valid interface on its owner apartment and owned terminated text.
        let Ok(errors) = (unsafe { checker.Check(PCWSTR(word.as_ptr())) }) else {
            return WordVerdict::Correct;
        };
        let mut error = None;
        // SAFETY: writable optional-interface out-parameter; COM owns reference counting.
        let result = unsafe { errors.Next(&mut error) };
        if result.is_err() {
            return WordVerdict::Correct;
        }
        if let Some(error) = error {
            // SAFETY: the enumerator returned a valid native error interface.
            if unsafe { error.CorrectiveAction() }
                .is_ok_and(|action| action != CORRECTIVE_ACTION_NONE)
            {
                return WordVerdict::MisSpelled;
            }
        }
        WordVerdict::Correct
    }
    fn suggestions(&mut self, word: &str, tag: &str, max: usize) -> Vec<String> {
        let Some(checker) = self.checker(tag) else {
            return Vec::new();
        };
        let Ok(word) = openapp_platform::__private::wide_null(word) else {
            return Vec::new();
        };
        // SAFETY: valid interface and owned terminated text on the worker.
        let Ok(list) = (unsafe { checker.Suggest(PCWSTR(word.as_ptr())) }) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for _ in 0..max {
            let mut pointers = [PWSTR::null()];
            let mut fetched = 0;
            // SAFETY: one-entry output slice and count; every returned allocation
            // is released through CoTaskMemFree even if UTF-16 decoding fails.
            let hr = unsafe { list.Next(&mut pointers, Some(&mut fetched)) };
            let pointer = pointers[0];
            if !pointer.is_null() {
                // SAFETY: `pointer` is non-null (checked) and, per `IEnumString::Next`, a
                // NUL-terminated UTF-16 string the enumerator allocated for us; it stays valid
                // until the `CoTaskMemFree` below.
                let value = unsafe { pointer.to_string() };
                // SAFETY: `pointer` came from `IEnumString::Next` (CoTaskMemAlloc'd and ours to
                // free); it is freed exactly once and never read after this.
                unsafe {
                    CoTaskMemFree(Some(pointer.0.cast()));
                }
                if let Ok(value) = value {
                    result.push(value);
                }
            }
            if hr.is_err() || fetched == 0 {
                break;
            }
        }
        result
    }
    fn write(&mut self, word: &str, tag: &str, learn: bool) -> Result<(), String> {
        let checker = self
            .checker(tag)
            .ok_or_else(|| "native spelling locale unavailable".to_owned())?;
        let word = openapp_platform::__private::wide_null(word).map_err(|e| e.to_string())?;
        // SAFETY: valid interface, owned terminated text, only this worker apartment.
        unsafe {
            if learn {
                checker.Add(PCWSTR(word.as_ptr()))
            } else {
                checker.Ignore(PCWSTR(word.as_ptr()))
            }
        }
        .map_err(|e| e.to_string())
    }
}
fn serve(receiver: Receiver<Request>) {
    // Declaration order releases every native interface before COM teardown.
    let apartment = Apartment::mta();
    let factory = if apartment.is_ok() {
        // SAFETY: initialize the native factory only on the dedicated MTA worker.
        unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok()
    } else {
        None
    };
    if factory.is_none() {
        log::warn!("Windows native spelling factory unavailable; provider checks remain inert");
    }
    let mut worker = Worker {
        checkers: HashMap::new(),
        factory,
    };
    for request in receiver {
        match request {
            Request::Check(word, tag, reply) => {
                let _ = reply.send(worker.check(&word, &tag));
            }
            Request::Suggest(word, tag, max, reply) => {
                let _ = reply.send(worker.suggestions(&word, &tag, max));
            }
            Request::Supports(tag, reply) => {
                let _ = reply.send(worker.supports(&tag));
            }
            Request::Write(word, tag, learn, reply) => {
                let _ = reply.send(worker.write(&word, &tag, learn));
            }
        }
    }
}
