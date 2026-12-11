//! macOS `UTType` (UniformTypeIdentifiers) MIME query — production
//! [`MimeService`] real implementation.
//!
//! # SAFETY
//!
//! This module bridges Rust → UniformTypeIdentifiers via `objc2 0.5` +
//! `objc2-uniform-type-identifiers 0.2` + `objc2-foundation 0.2`. Every
//! `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming the
//! contract that makes it sound (Apple-documented behavior, lifetime rules,
//! thread safety) per the discipline established in
//! `crates/openapp-platform-services/src/macos/power.rs:5-56`.
//!
//! # Contrast with the power/locale observers (design_decisions #6)
//!
//! Unlike [`crate::macos::power::MacosPowerService`] (a `declare_class!`
//! `NSWorkspace` notification observer with `Drop`-time deregistration) and
//! [`crate::macos::locale::MacosLocaleSource`] (an `NSLocale` observer), the Mime
//! service has **NO observer, NO `declare_class!`, NO `Drop` machinery, NO
//! `Signal<T>`**. `from_extension` / `from_path` are a single synchronous
//! `UTType` CLASS-METHOD call — `UTType::typeWithFilenameExtension(ext)` →
//! `.preferredMIMEType()`. `default_app_for` is
//! a slightly longer but still synchronous, observer-free chain — it materializes
//! a representative file carrying the UTType's `preferredFilenameExtension` in the
//! OS temp dir, asks `NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL:`
//! which app opens it, then removes the probe file (the objc2-0.2 family lacks the
//! clean `UTType`-keyed `URLForApplicationToOpenContentType:`, which exists only in
//! the 0.6 family; the probe file must EXIST on disk — see
//! `MacosMimeService::default_app_via_synth_url`).
//! This is why Mime is the lowest-objc2-risk of the macOS services.
//!
//! # Main-thread affinity
//!
//! `UTType` is `InteriorMutable` + `Send + Sync` (per
//! `objc2-uniform-type-identifiers-0.2.2/src/generated/UTType.rs:12-20`) and the
//! `typeWithFilenameExtension:` / `preferredMIMEType` selectors are pure
//! synchronous queries with no main-thread requirement — so
//! [`MacosMimeService::new`] is **infallible** and needs no `MainThreadMarker`
//! (unlike [`crate::macos::power::MacosPowerService::new`], which returns `None`
//! off-main because it registers an AppKit observer).

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::path::{Path, PathBuf};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

use crate::mime::{MimeService, MimeType};

/// macOS production [`MimeService`] real implementation.
///
/// Resolves `from_extension` / `from_path` via the UniformTypeIdentifiers
/// `UTType::typeWithFilenameExtension` + `preferredMIMEType` class methods. Holds
/// no state — every query is a fresh synchronous `UTType` lookup; the type is a
/// zero-sized handle constructed via the infallible [`Self::new`].
///
/// # Construction
///
/// `MacosMimeService::new()` is infallible (no `MainThreadMarker` — `UTType`
/// queries are thread-safe per the framework + `objc2`'s `Send + Sync` impls);
/// contrast [`crate::macos::power::MacosPowerService::new`], which is `Option`
/// because it must register an AppKit main-thread observer.
pub struct MacosMimeService;

impl MacosMimeService {
    /// Construct a new `MacosMimeService`. Infallible — holds no state and
    /// registers no observer.
    pub fn new() -> Self {
        MacosMimeService
    }

    /// Resolves the default application bundle path for a MIME type by a
    /// **representative file**: materialize a file carrying the type's
    /// extension and ask `NSWorkspace` which app opens it.
    ///
    /// The clean modern `NSWorkspace::URLForApplicationToOpenContentType:`
    /// (`UTType` → app URL, macOS 12+) exists ONLY in `objc2-app-kit` 0.3.2 (the
    /// objc2-0.6 family); the pinned 0.2.2 (0.5 family, matched to
    /// `objc2-uniform-type-identifiers` 0.2.2) exposes only
    /// `URLForApplicationToOpenURL:` (a FILE-`NSURL` → app URL). The
    /// representative file bridges the gap with NO new FFI and NO new dependency:
    ///
    /// 1. `UTType::typeWithMIMEType:` maps the `&MimeType` to a `UTType`
    ///    (`None` for an unknown MIME → `?` short-circuits to `None`);
    /// 2. its `preferredFilenameExtension` gives a representative extension
    ///    (`None` for a type with no extension → `None`);
    /// 3. a representative file `"<unique>.<ext>"` is WRITTEN into the OS temp
    ///    directory as an `NSURL` via `fileURLWithPath:`, then deleted after the
    ///    query;
    /// 4. `NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL:` returns
    ///    the default handler's app `NSURL` (`None` when no handler is
    ///    registered → `None`);
    /// 5. the app `NSURL`'s `path` → [`PathBuf`].
    ///
    /// ## Why the representative file must EXIST on disk
    ///
    /// A synthetic, non-existent file name (`"a.<ext>"`) does not work: on a
    /// real macOS box `URLForApplicationToOpenURL:` returns `None` for a
    /// non-existent path but `Some(app)` once the file actually exists (verified: a
    /// non-existent `a.txt` → `None`; a written temp `*.txt` →
    /// `/System/Applications/TextEdit.app`). The path stays "synth a representative
    /// file URL + `URLForApplicationToOpenURL:`" — NO LaunchServices FFI, NOT a
    /// `None` stub — using only the present 0.2.2 API + `std::fs`/`std::env::temp_dir`. The
    /// temp file is created and removed within this call; its content is empty
    /// (LaunchServices resolves the handler by the path extension, not content).
    ///
    /// Every edge (no UTType, no preferred extension, an I/O failure
    /// materializing the temp file, no registered handler, a file URL with no
    /// `path`) maps to `None` — the documented `Option`-clean contract. Each
    /// `unsafe` block carries a per-block `// SAFETY:` comment per the
    /// `src/macos/power.rs:5-56` discipline.
    fn default_app_via_synth_url(&self, mime: &MimeType) -> Option<PathBuf> {
        // Bridge the Rust MIME string into an `NSString` for `typeWithMIMEType:`.
        let ns_mime = NSString::from_str(mime.as_str());

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `UTType::typeWithMIMEType:` is an Apple-documented class method
        //   (UniformTypeIdentifiers) mapping a MIME string to an
        //   `Option<Retained<UTType>>` — `None` for an unknown MIME. It takes a
        //   non-null `&NSString` (`ns_mime`, alive across the call) and is a pure
        //   synchronous query with no main-thread requirement (`UTType` is
        //   `Send + Sync`, `InteriorMutable`, per the generated bindings).
        let ut = unsafe { UTType::typeWithMIMEType(&ns_mime) }?;

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `UTType::preferredFilenameExtension` is an Apple-documented instance
        //   method returning the preferred extension `Option<Retained<NSString>>`
        //   (`None` when the type has no extension mapping). `ut` is a live
        //   `Retained<UTType>` kept alive across the call; no main-thread
        //   requirement.
        let ns_ext = unsafe { ut.preferredFilenameExtension() }?;
        let ext = ns_ext.to_string();

        // Materialize a representative file carrying the extension in the OS temp
        // dir. `URLForApplicationToOpenURL:` resolves by the path extension but
        // requires the file to EXIST (maker-time spike above). A
        // process-id + counter name avoids collisions across calls/processes; an
        // I/O failure (e.g. an unwritable temp dir) maps to `None` (Option-clean).
        let probe_path = representative_temp_file(&ext)?;
        let probe = ScopedTempFile::create(probe_path)?;

        let ns_path = NSString::from_str(probe.path().to_str()?);

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `NSURL::fileURLWithPath:` is an Apple-documented class method that
        //   builds a `file://` `Retained<NSURL>` from a path `&NSString`
        //   (non-null; `ns_path` is alive across the call). It returns a non-null
        //   `Retained<NSURL>` (NOT optional) — no disk access, no main-thread
        //   requirement.
        let file_url = unsafe { NSURL::fileURLWithPath(&ns_path) };

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `NSWorkspace::sharedWorkspace` is the Apple-documented process-
        //   lifetime singleton returning a non-null `Retained<NSWorkspace>`.
        //   Reading the shared workspace is thread-safe.
        let ws = unsafe { NSWorkspace::sharedWorkspace() };

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `NSWorkspace::URLForApplicationToOpenURL:` is Apple-documented to
        //   return the default-handler app `Option<Retained<NSURL>>` for the
        //   given file URL (`None` when no handler is registered). `file_url` is a
        //   live `Retained<NSURL>` kept alive across the call; `ws` is the live
        //   shared workspace. Queries LaunchServices synchronously.
        let app_url = unsafe { ws.URLForApplicationToOpenURL(&file_url) };

        // The `ScopedTempFile` `Drop` removes the probe file here regardless of
        // the query result (RAII cleanup before we map the app URL).
        drop(probe);

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_default_app_for_plain_text_is_an_installed_app_bundle
        // SAFETY:
        // - `NSURL::path` is the Apple-documented file-system path accessor
        //   returning `Option<Retained<NSString>>` (`None` for a non-file URL;
        //   the app URL `URLForApplicationToOpenURL:` returns is always a file
        //   URL when `Some`). `app_url` is a live `Retained<NSURL>`.
        let ns_app_path = unsafe { app_url?.path() }?;

        Some(PathBuf::from(ns_app_path.to_string()))
    }
}

/// Builds a unique representative-file path in the OS temp directory for the
/// given extension. Unique by process id + a per-process atomic counter so
/// concurrent / repeated `default_app_for` calls never collide on the same path.
fn representative_temp_file(ext: &str) -> Option<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "openapp_mime_default_app_probe_{}_{}.{}",
        std::process::id(),
        n,
        ext
    );
    Some(std::env::temp_dir().join(name))
}

/// RAII guard for the representative temp file: `create` writes an empty file at
/// the path (returning `None` on I/O failure — Option-clean), and `Drop` removes
/// it (best-effort; a leftover empty probe file in the temp dir is harmless).
struct ScopedTempFile {
    path: PathBuf,
}

impl ScopedTempFile {
    fn create(path: PathBuf) -> Option<Self> {
        // An empty file is enough — LaunchServices resolves the handler by the
        // path extension, not the content.
        std::fs::write(&path, b"").ok()?;
        Some(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScopedTempFile {
    fn drop(&mut self) {
        // Best-effort cleanup; ignore the result (the probe file is empty and in
        // the OS temp dir, so a leftover is harmless if removal races).
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Default for MacosMimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosMimeService {}
impl MimeService for MacosMimeService {
    fn from_extension(&self, ext: &str) -> Option<MimeType> {
        let ext = crate::mime::normalize_extension(ext);
        self.native_from_extension(&ext)
            .or_else(|| crate::mime::static_mime_for_extension(&ext))
    }

    fn from_path(&self, path: &Path) -> Option<MimeType> {
        // EXTENSION-ONLY in v0.1 (content-sniff deferred — design_decisions[2],
        // deferral #5; `UTType` has no sniff API). Derive the ext then delegate
        // to `from_extension` (pins the path → ext → lookup ordering).
        let ext = path.extension()?.to_str()?;
        self.from_extension(ext)
    }

    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        // OQ7 resolution (A): materialize a representative file carrying the
        // UTType's preferred extension + `NSWorkspace::URLForApplicationToOpenURL:`
        // (card p5ps-02). See `default_app_via_synth_url` for the maker-time spike
        // that found the probe file must EXIST on disk.
        self.default_app_via_synth_url(mime)
    }
}

impl MacosMimeService {
    fn native_from_extension(&self, ext: &str) -> Option<MimeType> {
        // Bridge the Rust `&str` extension into an `NSString` for the
        // `typeWithFilenameExtension:` class-method argument.
        let ns_ext = NSString::from_str(ext);

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_from_extension_maps_through_uttype
        // SAFETY:
        // - `UTType::typeWithFilenameExtension:` is an Apple-documented class
        //   method (UniformTypeIdentifiers) that maps a filename extension to an
        //   `Option<Retained<UTType>>` — `None` when the extension is unknown.
        //   It takes a non-null `&NSString` (just constructed above; the
        //   `NSString` lives across the call) and is a pure synchronous query
        //   with no main-thread requirement (`UTType` is `Send + Sync`,
        //   `InteriorMutable`, per the generated bindings).
        // - The returned `Retained<UTType>` (if `Some`) owns a +1 retain; it is
        //   released when the binding drops at the end of this scope.
        let ut_type = unsafe { UTType::typeWithFilenameExtension(&ns_ext) }?;

        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::mime_from_extension_maps_through_uttype
        // SAFETY:
        // - `UTType::preferredMIMEType` is an Apple-documented instance method
        //   returning the preferred RFC-4288 MIME `Option<Retained<NSString>>`
        //   (`None` when the type has no MIME mapping). `ut_type` is a live
        //   `Retained<UTType>` (kept alive across the call); the call has no
        //   main-thread requirement.
        let ns_mime = unsafe { ut_type.preferredMIMEType() }?;

        // `NSString` → Rust `String` (lossy is not possible here — MIME strings
        // are ASCII; `to_string` does the UTF-8 bridge) → the opaque `MimeType`.
        Some(MimeType::from(ns_mime.to_string()))
    }
}
