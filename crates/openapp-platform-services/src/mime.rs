//! MIME query service: the [`MimeService`] trait, the [`MimeType`] newtype,
//! the test mock and the no-op service.
//!
//! Mime is a **pure synchronous query service** — `from_extension` /
//! `from_path` / `default_app_for` map a filename extension / path / MIME
//! type to a result, with no subscription and no `Signal<T>`.
//! [`crate::PlatformMimeService`] is native on every launch host:
//!
//! - **macOS** — UniformTypeIdentifiers (`UTType`) for the type, and
//!   `NSWorkspace` for the default application.
//! - **Windows** — the registry's `Content Type` for the extension (then the
//!   shared table below), and `AssocQueryStringW` for the default
//!   application.
//! - **Linux** — the shared-mime-info filename globs, and the XDG default
//!   applications.
//!
//! The mock holds a **backend lookup table + a query-spy** (not an inner
//! `Signal` + `trigger`).

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

// `HashMap` backs the `MockMimeService` lookup tables, which are __test-support
// gated — so the import is too (otherwise a default-feature lib build warns it
// unused).
#[cfg(any(test, feature = "__test-support"))]
use std::collections::HashMap;

/// Cross-platform MIME query service — a pure synchronous query, no
/// `Signal<T>` stream.
///
/// The host service is [`crate::PlatformMimeService`] (see the module docs
/// for each host); `MockMimeService` (test support) is a seeded lookup table
/// with a query-spy, and [`NoopMimeService`] answers `None` to everything.
///
/// The trait is `'static` (like the other service traits) so a `Box<dyn MimeService>` / `&dyn MimeService` is usable from the
/// platform-default services. Every method takes `&self`
/// (no generic / `Self: Sized` method) so the trait is **object-safe**.
///
/// Sealed: the framework provides the host, mock and no-op services.
// `from_extension` / `from_path` are the FROZEN CRATES.md Crate 19 `:3350-3354`
// surface names (DECISIONS.md D1) — they are QUERY methods on `&self`, not
// constructors, so `clippy::wrong_self_convention`'s "`from_*` usually take no
// `self`" heuristic is a false positive here (renaming would break the frozen
// surface the `spec_red_p5ps_mime_surface.rs` guard pins).
#[allow(clippy::wrong_self_convention)]
pub trait MimeService: crate::service_sealed::Sealed + 'static {
    /// MIME type for a bare filename extension (no leading dot), e.g.
    /// `from_extension("png") == Some(MimeType::from("image/png"))`. Returns
    /// `None` when the extension maps to no known MIME type.
    fn from_extension(&self, ext: &str) -> Option<MimeType>;

    /// MIME type for a path, **by name only**: the file is never opened and
    /// its content is not sniffed.
    ///
    /// macOS and Windows look at `path.extension()` alone (the answer of
    /// [`Self::from_extension`]) and return `None` for a path without one.
    /// Linux matches the whole file name against the shared-mime-info globs
    /// first, so a name that carries its type without an extension
    /// (`Makefile`, `README`) or in a compound suffix (`archive.tar.gz`) can
    /// resolve there, then falls back to the extension.
    fn from_path(&self, path: &Path) -> Option<MimeType>;

    /// The default application for a MIME type: the application bundle on
    /// macOS, the executable on Windows, the application's `.desktop` file on
    /// Linux. Returns `None` when no default application is registered for the
    /// type ([`NoopMimeService`] always returns `None`).
    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf>;
}

// ─────────────────────────────────────────────────────────────────────
// MimeType newtype (D3)
// ─────────────────────────────────────────────────────────────────────

/// Opaque newtype over an RFC-4288 MIME string (e.g. `"image/png"`).
///
/// A newtype rather than a bare `String`. The single **private** field keeps the internal
/// representation non-breaking — callers construct via [`From`] / [`FromStr`] and
/// read via [`Self::as_str`] / [`fmt::Display`], never the field directly.
///
/// The `Clone + Debug + PartialEq + Eq + Hash` derives serve equality
/// assertions and let a `MimeType` live in a `Signal<T>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MimeType(String);

impl MimeType {
    /// The RFC-4288 MIME string this type wraps (e.g. `"image/png"`).
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for MimeType {
    fn from(s: &str) -> Self {
        MimeType(s.to_string())
    }
}

impl From<String> for MimeType {
    fn from(s: String) -> Self {
        MimeType(s)
    }
}

impl fmt::Display for MimeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for MimeType {
    /// `MimeType` parsing is infallible — any string is accepted as-is (the type
    /// is an opaque carrier, not an RFC-4288 validator). The `Err` type is
    /// [`std::convert::Infallible`] so a witness may write
    /// `let m: MimeType = "image/png".parse().unwrap()` without a fallible
    /// branch.
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(MimeType(s.to_string()))
    }
}

// ─────────────────────────────────────────────────────────────────────
// MockMimeService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`MimeService`] trait.
///
/// Unlike [`crate::power::MockPowerService`] (an inner `Signal` + `trigger`),
/// the Mime mock is **non-reactive** (MIME lookups have no signal): it holds a seeded
/// `ext → MimeType` backend lookup table + a `mime → PathBuf` default-app table,
/// plus TWO **query-spies** recording every extension / MIME type the trait
/// dispatch is called with. The query-spies are the band-aid-immune observables
/// `seam_p5ps_mime_mock_backend_lookup.rs` (the ext spy) and
/// `spec_red_p5ps_mime_default_app_for_macos.rs` (the MIME spy)
/// assert on (a real recorded-call buffer the production
/// [`MimeService::from_extension`] / [`MimeService::default_app_for`] dispatch
/// mutates — never a return-value proxy).
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]`, like
/// [`crate::power::MockPowerService`] / [`crate::locale::MockLocaleSource`].
/// The mock is not part of the public surface.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockMimeService {
    /// Seeded `ext → MimeType` lookup table (the `from_extension` backend).
    /// Populated via [`Self::insert`]; the production `from_extension` dispatch
    /// looks up THIS table after recording the query in [`Self::queries`].
    backend: HashMap<String, MimeType>,
    /// Seeded `mime → PathBuf` default-app table (the `default_app_for` backend).
    /// Populated via [`Self::seed_default_app`]; the production
    /// `default_app_for` dispatch looks up THIS table AFTER recording the query
    /// in [`Self::queried_mime`].
    app_table: HashMap<MimeType, PathBuf>,
    /// Query-spy: every extension passed to [`MimeService::from_extension`] is
    /// pushed here (in call order) BEFORE the table lookup. The witness reads
    /// this production buffer to prove the dispatch ran — a hardcoded-return
    /// stub that skips the push fails the spy leg (band-aid immunity).
    ///
    /// `Rc<RefCell<Vec<String>>>` (not a bare `RefCell`) so a witness can hold a
    /// clone of the spy handle alongside the `&dyn MimeService` it queries.
    queries: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Query-spy for [`MimeService::default_app_for`]: every
    /// `MimeType` passed is pushed here (in call order) BEFORE the `app_table`
    /// lookup. The witness reads this production buffer to prove the dispatch
    /// ran — a hardcoded-return stub that skips the push fails the spy leg
    /// (band-aid immunity), mirroring the ext-spy [`Self::queries`].
    queried_mime: std::rc::Rc<std::cell::RefCell<Vec<MimeType>>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockMimeService {
    /// Constructs a new mock with an empty backend table, an empty default-app
    /// table, and an empty query-spy. Seed the `ext → MIME` table via
    /// [`Self::insert`] before querying.
    pub fn new() -> Self {
        Self {
            backend: HashMap::new(),
            app_table: HashMap::new(),
            queries: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            queried_mime: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
        }
    }

    /// Seeds the `ext → MimeType` backend lookup table (the test-driver, cf.
    /// [`crate::power::MockPowerService::trigger`] — but a table insert, not a
    /// `Signal::set`). `ext` is the bare extension (no leading dot).
    pub fn insert(&mut self, ext: &str, mime: MimeType) {
        self.backend.insert(ext.to_string(), mime);
    }

    /// Seeds the `mime → PathBuf` default-application table (the
    /// `default_app_for` backend). Mirrors the
    /// [`Self::insert`] seeding cadence — a table insert, not a `Signal::set`.
    pub fn seed_default_app(&mut self, mime: MimeType, app: PathBuf) {
        self.app_table.insert(mime, app);
    }

    /// A clone of the ext query-spy handle: the ordered list of every extension
    /// passed to [`MimeService::from_extension`] (including the ext
    /// [`MimeService::from_path`] derives + delegates). The witness reads this
    /// production buffer to prove the real dispatch ran.
    pub fn queries(&self) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
        std::rc::Rc::clone(&self.queries)
    }

    /// A clone of the MIME query-spy handle: the ordered list of every
    /// [`MimeType`] passed to [`MimeService::default_app_for`].
    /// The witness reads this production buffer to prove the real
    /// `default_app_for` dispatch ran — a hardcoded-return stub that skips the
    /// record fails the spy leg.
    pub fn queried_mimes(&self) -> std::rc::Rc<std::cell::RefCell<Vec<MimeType>>> {
        std::rc::Rc::clone(&self.queried_mime)
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockMimeService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockMimeService {}
#[cfg(any(test, feature = "__test-support"))]
impl MimeService for MockMimeService {
    fn from_extension(&self, ext: &str) -> Option<MimeType> {
        // Record the query in the spy BEFORE the table lookup — this is the
        // band-aid-immune observable the witness asserts on (a hardcoded-return
        // stub that skips this push fails the spy leg).
        self.queries.borrow_mut().push(ext.to_string());
        self.backend.get(ext).cloned()
    }

    fn from_path(&self, path: &Path) -> Option<MimeType> {
        // Derive the extension, then DELEGATE to `from_extension` — this pins
        // the path → ext → lookup ordering the witness checks (and routes the
        // derived ext through the same query-spy).
        let ext = path.extension()?.to_str()?;
        self.from_extension(ext)
    }

    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        // Record the query in the MIME spy BEFORE the table lookup — the
        // record-then-lookup order is the band-aid-immune observable
        // `spec_red_p5ps_mime_default_app_for_macos.rs` (mock leg) asserts on (a
        // hardcoded-return stub that skips this push fails the spy leg).
        self.queried_mime.borrow_mut().push(mime.clone());
        self.app_table.get(mime).cloned()
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopMimeService (fallback for a target without a native backend)
// ─────────────────────────────────────────────────────────────────────

/// A small static extension → MIME table: the Windows backend's
/// fallback when `HKCR\\.<ext>` carries no `Content Type` (many stock
/// extensions do not), and the reverse map `default_app_for` walks. Case-
/// insensitive; a leading dot is accepted. Not a replacement for the OS
/// registry — the common document / image / media / archive types only.
pub fn static_mime_for_extension(ext: &str) -> Option<MimeType> {
    let ext = normalize_extension(ext);
    let mime = STATIC_MIME_TABLE
        .iter()
        .find(|(e, _)| *e == ext)
        .map(|(_, m)| *m)?;
    Some(MimeType::from(mime))
}

/// The first extension of the static table mapped to `mime`, if any.
pub fn static_extension_for_mime(mime: &MimeType) -> Option<&'static str> {
    STATIC_MIME_TABLE
        .iter()
        .find(|(_, m)| *m == mime.as_str())
        .map(|(e, _)| *e)
}

const STATIC_MIME_TABLE: &[(&str, &str)] = &[
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("pdf", "application/pdf"),
    ("rtf", "application/rtf"),
    ("zip", "application/zip"),
    ("gz", "application/gzip"),
    ("7z", "application/x-7z-compressed"),
    ("tar", "application/x-tar"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/vnd.microsoft.icon"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("mp4", "video/mp4"),
    ("mov", "video/quicktime"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("woff2", "font/woff2"),
];

/// No-op [`MimeService`]: the fallback for a target without a native MIME
/// backend.
///
/// Every query returns `None`. Mime has NO "Unsupported error" surface
/// (unlike the other services) because the trait is `Option`-returning, not
/// `Result`-returning: a miss is `None`, not an error. macOS, Windows and Linux
/// each have a native service behind [`crate::PlatformMimeService`].
pub struct NoopMimeService;

impl NoopMimeService {
    /// Construct a new no-op service. Holds no state (every query is `None`).
    pub fn new() -> Self {
        NoopMimeService
    }
}

impl Default for NoopMimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopMimeService {}
impl MimeService for NoopMimeService {
    fn from_extension(&self, _ext: &str) -> Option<MimeType> {
        None
    }

    fn from_path(&self, _path: &Path) -> Option<MimeType> {
        None
    }

    fn default_app_for(&self, _mime: &MimeType) -> Option<PathBuf> {
        None
    }
}

/// Canonical extension used by native lookups and the static fallback.
pub(crate) fn normalize_extension(ext: &str) -> String {
    ext.trim_start_matches('.').to_ascii_lowercase()
}
