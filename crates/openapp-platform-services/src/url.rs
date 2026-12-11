//! URL service: outbound open and scheme registration.
//!
//! Inbound deep links are NOT a service method: they have one
//! door, `WidgetApp::deep_links`, fed by the platform's launch routes and
//! held by the app's installed service bundle.

use openapp_platform::PlatformError;
use url::Url;

/// Open URLs and register custom schemes. Unsupported operations return
/// [`PlatformError`] explicitly. Inbound links are not here: the app's one
/// inbound door is `WidgetApp::deep_links`.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait UrlService: crate::service_sealed::Sealed + 'static {
    /// Open a URL in its default handler (a browser for `http(s)`, the
    /// registered app for a custom scheme). Takes the `url::Url` type and
    /// returns an explicit `Result` — a backend that cannot honor `open`
    /// returns `Err(PlatformError::Unsupported { .. })` rather than silently
    /// pretending it opened.
    fn open(&self, url: &Url) -> Result<(), PlatformError>;

    /// Register this app as the handler for a custom URL scheme (e.g.
    /// `"myapp"`). Returns an explicit `Result`; an unsupported
    /// backend returns `Err(PlatformError::Unsupported { .. })`.
    ///
    /// Registration tells the OS to start the app for the scheme. Inbound
    /// delivery does not depend on it: a launch URL reaches `WidgetApp::deep_links`
    /// whether the scheme was registered in this run, at install time, or not at all.
    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError>;

    /// The backend-identity discriminant: which backend this service is (e.g.
    /// `ServiceBackendKind::MacosUrl`).
    fn backend_kind(&self) -> crate::ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// MockUrlService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven URL service: `open` and `register_scheme` record their
/// arguments.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockUrlService {
    /// Spy capture of every `open(&Url)` call, in call order — the in-test
    /// observable for the outbound-open path.
    opened: std::cell::RefCell<Vec<Url>>,
    /// Spy capture of every `register_scheme(&str)` call, in call order.
    schemes: std::cell::RefCell<Vec<String>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockUrlService {
    /// Constructs a new mock with empty `open` / `register_scheme` spy logs.
    pub fn new() -> Self {
        Self {
            opened: std::cell::RefCell::new(Vec::new()),
            schemes: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// The captured `open(&Url)` calls, in call order — test-only inspection of
    /// the outbound-open spy.
    pub fn opened(&self) -> Vec<Url> {
        self.opened.borrow().clone()
    }

    /// The captured `register_scheme(&str)` calls, in call order — test-only
    /// inspection of the scheme-registration spy.
    pub fn registered_schemes(&self) -> Vec<String> {
        self.schemes.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockUrlService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockUrlService {}
#[cfg(any(test, feature = "__test-support"))]
impl UrlService for MockUrlService {
    fn open(&self, url: &Url) -> Result<(), PlatformError> {
        self.opened.borrow_mut().push(url.clone());
        Ok(())
    }

    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError> {
        self.schemes.borrow_mut().push(scheme.to_owned());
        Ok(())
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopUrlService (non-macOS v0.1 fallback)
// ─────────────────────────────────────────────────────────────────────

/// One registry value the Windows scheme registration writes:
/// `HKCU\\<key_path>` → `value_name` (empty = the key's default value) =
/// `data` (`REG_SZ`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryEntry {
    /// Key path under `HKEY_CURRENT_USER`, backslash separated.
    pub key_path: String,
    /// Value name; empty for the key's default value.
    pub value_name: String,
    /// String data.
    pub data: String,
}

/// The exact `HKCU\\Software\\Classes` entries that register `scheme` for
/// `exe` — the pure half of
/// `WindowsUrlService::register_scheme`, witnessed on every host:
///
/// * `Software\\Classes\\<scheme>` default = `URL:<scheme>`, `URL Protocol` = ``
/// * `Software\\Classes\\<scheme>\\shell\\open\\command` default = `"<exe>" "%1"`
///
/// `scheme` must be a URL scheme per RFC 3986 (`[a-z][a-z0-9+.-]*`, no
/// colon); anything else is `PlatformError::InvalidUrl`.
pub fn scheme_registry_entries(
    scheme: &str,
    exe: &std::path::Path,
) -> Result<Vec<RegistryEntry>, PlatformError> {
    validate_scheme(scheme)?;
    let key = format!("Software\\Classes\\{scheme}");
    let exe = exe.to_string_lossy();
    Ok(vec![
        RegistryEntry {
            key_path: key.clone(),
            value_name: String::new(),
            data: format!("URL:{scheme}"),
        },
        RegistryEntry {
            key_path: key.clone(),
            value_name: "URL Protocol".to_string(),
            data: String::new(),
        },
        RegistryEntry {
            key_path: format!("{key}\\shell\\open\\command"),
            value_name: String::new(),
            data: format!("\"{exe}\" \"%1\""),
        },
    ])
}

/// No-op [`UrlService`]: the fallback for a target without a native URL
/// backend.
///
/// `open` and `register_scheme` return
/// `Err(PlatformError::Unsupported { .. })` — **NOT `Ok`**: an app that believes
/// it opened a browser when it did not would fail silently.
///
/// macOS (`NSWorkspace`), Windows (`ShellExecuteW`, scheme registration under
/// the user's Classes key) and Linux (the desktop portal or `xdg-open`, a
/// `.desktop` handler for schemes) each have a native service behind
/// `crate::PlatformUrlService`; this type backs it only on a target without
/// one.
pub struct NoopUrlService {
    _private: (),
}

impl NoopUrlService {
    /// Construct a new no-op service (signal-free, any thread).
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for NoopUrlService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopUrlService {}
impl UrlService for NoopUrlService {
    fn open(&self, _url: &Url) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "url_open",
            backend: "noop",
        })
    }

    fn register_scheme(&self, _scheme: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "url_register_scheme",
            backend: "noop",
        })
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

/// Validate the shared lower-case URL scheme grammar before native dispatch.
pub(crate) fn validate_scheme(scheme: &str) -> Result<(), PlatformError> {
    let valid = scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase())
        && scheme
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '.' | '-'));
    if !valid {
        return Err(PlatformError::InvalidUrl {
            input: scheme.to_string(),
            message: "a URL scheme is [a-z][a-z0-9+.-]* with no colon".to_string(),
        });
    }
    Ok(())
}
