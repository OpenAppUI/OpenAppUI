//! Style + asset hot-reload pipeline.
//!
//! This module exposes four public producers — [`theme_from_path`],
//! [`watched_font`], [`watched_image`] and the generic [`watched_file`] —
//! that return reactive signals whose values update whenever the
//! underlying file on disk changes.
//! The pipeline shape is:
//!
//! ```text
//! filesystem event (notify v8)
//!   → debouncer (notify-debouncer-full 0.7; 100ms window + file-id tracking)
//!     → re-read file + parse (TOML for Theme; format-specific for assets)
//!       → Signal::set on the main thread
//!         → subscriber notifications (widget-side index)
//! ```
//!
//! # Why `notify-debouncer-full` 0.7, not bare `notify`
//!
//! Editors don't write atomically. VS Code uses write-then-rename, vim
//! uses write-to-`.swp`-then-move (or truncate-then-write depending on
//! `:set nobackup`), BBEdit uses atomic-via-`.swp`. Each pattern emits
//! 2-5 raw filesystem events per logical "save" — and within a single
//! 10ms FSEvents coalescing window on macOS. Bare `notify` exposes
//! that raw stream. A naive subscriber re-reads the file on every
//! event and either (a) reads it three times — firing the signal three
//! times — or (b) reads it during the brief window where the rename
//! has happened but the new content isn't fully flushed, getting an
//! empty or partial file and corrupting the theme state.
//!
//! `notify-debouncer-full` 0.7 handles both. Its inode-tracked
//! `file-id` machinery recognizes "the file at path P now has inode
//! I' which was previously known at sibling tempfile path P-tmp" as a
//! LOGICAL edit to P, not as a delete-and-create. The configurable
//! debounce window (we use **100ms** — see "Latency budget" below)
//! coalesces the 2-5 raw events per save into ONE post-debounce
//! event. That is the contract; the debouncer's
//! combination of file-id tracking + debounce window is what
//! delivers it.
//!
//! # Latency budget (200ms editor-save→app-update target)
//!
//! ```text
//!   ~50ms  FSEvents kernel delivery (macOS coalescing window)
//!  +100ms  debouncer window (the LARGEST single line item)
//!  + ~30ms parser (~150 LOC hand-written TOML; light cost)
//!  + ~10ms  Signal::set + subscriber flush
//!  + ~10ms  slack
//!  = ~200ms total
//! ```
//!
//! The 100ms debounce window is intentionally on the larger side of
//! the budget — smaller windows risk firing during the brief
//! truncate-then-write empty-file mid-state; larger windows blow the
//! 200ms target. The round-trip is pinned <200ms wall-clock, and "exactly
//! one notification per logical edit" across four editor save patterns.
//!
//! # Cross-thread signal write — the channel-poll pattern
//!
//! `Signal<T>` is `!Send` (PhantomData<*const T>) and the runtime is
//! main-thread-pinned. The debouncer's callback fires
//! on a background thread (the notify-debouncer-full worker), which
//! means it CANNOT call `Signal::set` directly. The pattern this
//! module follows is the canonical channel-poll:
//!
//! 1. **Main thread** (call site of `theme_from_path`): create the
//!    `Signal<Theme>`, allocate a `mpsc::channel<Theme>()`, install a
//!    poll-effect that drains the channel on every flush and writes
//!    each drained Theme into the signal via `Signal::set`.
//! 2. **Background thread** (debouncer callback): re-read + parse the
//!    file. Send the resulting `Theme` (owned) through the channel's
//!    `Sender`. The send is `Send` and never blocks (channel is
//!    unbounded `std::sync::mpsc`).
//! 3. **Main-thread runtime**: every event-loop iteration pumps the
//!    poll-effect via the standard wake mechanism, draining any
//!    pending Themes and re-firing the signal.
//!
//! The poll-effect is registered via [`openapp_signals::effect`] with
//! its body owning the channel `Receiver`. The receiver is `!Send`
//! once installed, which is exactly the discipline we want — the
//! poll body executes on the main thread.
//!
//! # Main-thread drain — `Runtime::about_to_wait`
//!
//! The main-thread [`openapp_async::pump_pending_reloads`] drains every registered
//! channel and applies each pending update via `Signal::set`. It is
//! called once per `openapp_widget::Runtime::about_to_wait` (gated on
//! the widget crate's `hot-reload` feature), so a running `WidgetApp`
//! applies reloads live with no manual pump. Tests — and callers
//! driving their own event loop, or using a producer's signal outside a
//! `WidgetApp` — call [`openapp_async::pump_pending_reloads`] directly.
//!
//! # Pitfall 1 (initial-parse failure ≠ watcher leak)
//!
//! `theme_from_path` reads the file + parses BEFORE spawning the
//! debouncer. If the initial parse fails, the watcher is never
//! created — no resource leak. Order matters: read → parse → if Ok,
//! spawn watcher; if Err, return early.
//!
//! # Watch lifetime = signal lifetime
//!
//! A watch lives exactly as long as the signal it feeds. The pump entry
//! OWNS the debouncer and holds only a WEAK handle to the signal; the
//! returned `ReadSignal` (and its clones) are the owners. Once the last
//! owning handle drops, the next [`openapp_async::pump_pending_reloads`] finds the weak
//! handle dead, removes the entry and drops the debouncer — which stops
//! the OS watch. A later call for the same file starts a fresh watch.
//!
//! # Per-path dedup memo (signal-lifetime refactor C-5)
//!
//! Each producer consults a thread-local per-path memo (`THEME_MEMO` for
//! [`theme_from_path`]; `ASSET_MEMO`, keyed by `(TypeId, PathBuf)`, for
//! [`watched_font`] / [`watched_image`]) and RETURNS THE EXISTING signal on
//! a repeat call for a file that is still watched — no second signal,
//! debouncer, or pump entry. The memo holds weak handles too, so it never
//! keeps a watch alive, and it keys on the CANONICAL path: `dir/sub/../x`
//! and `dir/x` (or a symlinked spelling) are one file and share one watch.
//! The producers keep the path as given for reading and for
//! [`FontHandle::path`] / [`ImageHandle::path`].
//!
//! # Coalesced drains
//!
//! Reloads queued between two drains coalesce: each pump entry applies
//! only its NEWEST queued update — the one that matches the file on disk
//! now — so a burst of saves is one `Signal::set` (and, for assets, one
//! main-thread decode). A newest asset payload that fails to decode keeps
//! the prior handle; an older queued payload is never applied in its place.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use openapp_async::hot_reload::{drain_newest, register_reload, watch_file, FileWatch};
use openapp_signals::{ReadSignal, Signal, WeakSignal};

use crate::error::{AssetError, ThemeError};
use crate::theme::Theme;

mod style_sheet;
mod toml_parser;

pub use style_sheet::{watched_style, WatchedStyle};

#[cfg(test)]
mod tests;

pub use toml_parser::parse_theme_toml;

// ─────────────────────────────────────────────────────────────────────────
// SD-4 — `theme_from_path`
// ─────────────────────────────────────────────────────────────────────────

/// Returns a [`ReadSignal<Theme>`] populated from the TOML file at `path`.
/// The signal updates whenever the file changes on disk.
///
/// # Round-trip contract
///
/// Latency target: **200ms** from `editor save` to subscriber
/// notification on macOS. The debouncer window is 100ms; the
/// remaining budget covers FSEvents kernel delivery (~50ms), the
/// hand-written TOML parser (~30ms), and the signal write +
/// subscriber flush (~20ms slack).
///
/// # Editor save patterns
///
/// All four editor save patterns produce **exactly one** signal
/// notification per logical edit:
/// - VS Code: write-then-rename (sibling tempfile renamed over target)
/// - vim with `:set backup`: write to `theme.toml~`, rename original,
///   rename new file over original
/// - vim with `:set nobackup nowritebackup`: truncate-then-write
/// - BBEdit: write to `.swp`, rename original to `~`, rename `.swp`
///   over original, unlink `~`
///
/// The inode-tracked `file-id` machinery in `notify-debouncer-full`
/// 0.7 recognizes each of these as a logical edit to the watched
/// path; the 100ms debounce window coalesces the 2-5 raw events per
/// save into one post-debounce event (Decision 4 BINDING).
///
/// # Watch lifetime
///
/// The watch stops when the last handle to the returned signal drops (see
/// the module's "Watch lifetime" note). A repeat call for the same file —
/// under any spelling of its path — returns the live signal.
///
/// # Signal scope preservation
///
/// The returned `Signal<Theme>` keeps the SAME [`openapp_signals::SignalId`]
/// across every reload — reloads call `.set()` on the same signal,
/// they do NOT allocate a fresh `Signal::new`. Subscribers attached
/// pre-reload continue firing after every reload. The
/// `seam_hot_reload_signal_scope_preserved.rs` test pins this via a
/// pre-and-post-reload `signal.id()` comparison.
///
/// # Errors
///
/// - [`ThemeError::NotFound`] if `path` does not exist at call time.
/// - [`ThemeError::Io`] if the file exists but the initial read fails
///   for any other `io::ErrorKind` (permission denied, not-a-regular-
///   file, etc.).
/// - [`ThemeError::Parse`] if the initial file content fails to parse
///   as a valid Theme TOML. Carries `(line, col, msg)` for
///   diagnostic quality.
/// - [`ThemeError::WatcherInit`] if the underlying notify watcher
///   fails to initialize (platform-specific — e.g. FSEvents permission
///   issues on macOS, inotify exhaustion on Linux).
///
/// # Post-init parse failures
///
/// The watched file becoming invalid mid-edit does **NOT** propagate
/// as an error. Instead the prior valid `Theme` stays in the signal
/// and an `openapp_trace::event!("hot_reload::parse_error", ...)` +
/// `log::error!` fires from the background thread. This is the
/// best-effort-recovery contract — under live editing the file is
/// frequently mid-edit and parser-invalid; replacing the working
/// theme with a parse-error placeholder would flash the user's
/// running app with broken styling for every keystroke. The
/// observability event surfaces the diagnostic without disrupting
/// rendering.
///
/// # Examples
///
/// ```ignore
/// // Bind a hot-reloaded theme at the app root:
/// let theme = openapp::theme_from_path("theme.toml")?;
/// run_app(WindowConfig::default(), WidgetApp::new(build_ui).theme(theme))?;
/// ```
///
/// To keep the app's appearance binding (Light / Dark / Auto) and apply the
/// file as a brand template on top of it, compose it in a `brand` closure
/// with [`Theme::with_overrides_from`]:
///
/// ```ignore
/// let template = openapp::theme_from_path("theme.toml")?;
/// let app = WidgetApp::new(build_ui).brand(move |theme| {
///     *theme = theme.clone().with_overrides_from(&template.get());
/// });
/// ```
///
/// # Pitfall — initial-parse failure does not spawn the watcher
///
/// If `parse_theme_toml(&initial_text)` returns `Err`,
/// `theme_from_path` returns that error WITHOUT spawning the
/// watcher. No resource leak.
pub fn theme_from_path<P: AsRef<Path>>(path: P) -> Result<ReadSignal<Theme>, ThemeError> {
    watched_theme_signal(path.as_ref().to_path_buf()).map(|signal| signal.read_only())
}

/// The writable theme cell behind [`theme_from_path`] — crate-internal: the
/// memo and the pump hold the writer.
#[cfg_attr(debug_assertions, inline(never))]
fn watched_theme_signal(path: PathBuf) -> Result<Signal<Theme>, ThemeError> {
    // Step 0 — per-path dedup memo (C-5). A repeat call for a file that
    // is still watched returns the EXISTING signal instead of a second
    // signal + debouncer + pump entry (see the module "Per-path dedup
    // memo" note). The memo is only populated on SUCCESS (below, after
    // the watcher is live), so an initial-parse failure never caches — a
    // later fixed-file call re-attempts the full spawn.
    let memo_key = memo_path(&path);
    if let Some(existing) =
        THEME_MEMO.with(|memo| memo.borrow().get(&memo_key).and_then(WeakSignal::upgrade))
    {
        return Ok(existing);
    }

    // Step 1 — initial read + parse. Fail fast before any watcher
    // spawn. This satisfies SD-4 Pitfall 1.
    let initial_text = read_to_string_themed(&path)?;
    let initial_theme = parse_theme_toml(&initial_text)?;

    // Step 2 — allocate the main-thread signal seeded with the initial
    // parse. P3.10 SD-10 binds that this signal's identity is
    // preserved across every subsequent reload (the watcher writes
    // via `signal.set`, never `*signal = Signal::new(...)`).
    //
    // Under the v2 token model the cell lives as long as any owning
    // handle does. The memo and the pump hold WEAK handles, so the
    // caller's handles are the owners and the watch ends with them
    // (module "Watch lifetime" note).
    let signal = Signal::new(initial_theme);

    // Step 3 — the watch (the one engine, `openapp_async::hot_reload`): on a
    // content change its thread re-reads + parses the file (`read_theme`)
    // and queues the `Send` Theme for the main-thread drain.
    let watch_path = path.clone();
    let previous = std::sync::Mutex::new(initial_text);
    let (watch, rx) = watch_file(&path, move || {
        read_theme(
            &watch_path,
            &mut previous.lock().expect("theme watch snapshot"),
        )
    })
    .map_err(|e| ThemeError::WatcherInit(e.to_string()))?;

    // Step 6 — wire the main-thread drain: the pump entry owns the
    // receiver AND the watch, and holds the signal weakly. The one reload
    // call (`openapp_async::pump_pending_reloads`, once per
    // `Runtime::about_to_wait`) drains it.
    register_pump(rx, signal.downgrade(), memo_key.clone(), Some(watch));

    // Step 7 — record the live signal in the per-path memo so a repeat
    // call short-circuits at Step 0 (C-5). Insert AFTER the watcher is
    // fully wired: a caller observing a memo hit is guaranteed a signal
    // whose debouncer + pump are already running.
    THEME_MEMO.with(|memo| {
        memo.borrow_mut().insert(memo_key, signal.downgrade());
    });

    Ok(signal)
}

thread_local! {
    /// Per-path dedup memo for [`theme_from_path`] (C-5). Maps a watched
    /// file's canonical path to a weak handle on its signal; a repeat call
    /// returns the live signal rather than a second cell + debouncer.
    /// Thread-local because `Signal<Theme>` is `!Send` and the producers
    /// are main-thread only.
    static THEME_MEMO: RefCell<HashMap<PathBuf, WeakSignal<Theme>>> =
        RefCell::new(HashMap::new());
}

/// The memo key for a watched file: its canonical path, so every spelling
/// of one file (`dir/sub/../x`, a symlink, a relative path) shares one
/// watch. Falls back to the path as given when it cannot be resolved; the
/// producer's own read then reports the error.
fn memo_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

// ─────────────────────────────────────────────────────────────────────────
// SD-5 — `watched_font` / `watched_image`
// ─────────────────────────────────────────────────────────────────────────
//
// SD-5 contract: the implementations share a watcher-spawn helper
// ([`watch_asset`]) with the same debouncer + editor-save-pattern
// handling as `theme_from_path`, but each has its own decode step.
//
// **Threading (why the channel carries bytes, not the decoded handle).**
// The decoded payloads — [`FontHandle`] (wrapping `openapp_paint::Font`)
// and [`ImageHandle`] (wrapping `openapp_paint::Image`) — are backed by
// `skia_safe` handles, which are `!Send`. The debouncer callback fires
// on a background worker thread, so it CANNOT construct or move a decoded
// handle. Instead the worker re-reads the raw file BYTES (`Vec<u8>`,
// `Send`) and pushes them through the channel; the main-thread pump
// ([`openapp_async::pump_pending_reloads`]) runs the Skia decode and `Signal::set` on
// the main thread, where the `!Send` handle is legal. This differs from
// the theme path (which parses the `Send` `Theme` on the worker thread),
// but shares the same channel-poll + pump registry.
//
// **`openapp_paint`, not `openapp_text`.** ARCH §8.5's prose targets
// `openapp_text::FontHandle`, but `openapp-text` DEPENDS ON
// `openapp-style` (the typography-enum split exists precisely to break
// the `openapp-style ↔ openapp-text` cycle), so a font handle hosted in
// `openapp-text` is a dependency cycle. `openapp-paint` is the only
// Skia-capable crate below `openapp-style`, so the real handles wrap
// `openapp_paint::{Font, Image}`. (ARCH §8.5 prose is corrected under
// separate cover.)

/// A hot-reloadable font face loaded from a file on disk, the payload
/// of the [`ReadSignal<FontHandle>`] [`watched_font`] returns.
///
/// Wraps the validated [`openapp_paint::Font`] (a foreign-type-clean
/// `skia_safe::Typeface` handle) plus the source path. Every reload
/// swaps the wrapped `Font` in place via `Signal::set` (the signal
/// identity is preserved). `Clone` is cheap: the
/// underlying typeface is reference-counted.
#[derive(Clone, Debug)]
pub struct FontHandle {
    path: PathBuf,
    font: openapp_paint::Font,
}

impl FontHandle {
    /// Construct a handle from a source path + decoded face.
    pub(crate) fn new(path: PathBuf, font: openapp_paint::Font) -> Self {
        Self { path, font }
    }

    /// The path the font was loaded from (stable across reloads).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The decoded font face. Re-read on every disk change; consumers
    /// re-derive from this on each `Signal` fire (e.g. re-register the
    /// family into an `openapp_text::FontCollection`).
    pub fn font(&self) -> &openapp_paint::Font {
        &self.font
    }
}

/// A hot-reloadable image loaded from a file on disk, the payload of the
/// [`ReadSignal<ImageHandle>`] [`watched_image`] returns.
///
/// Wraps the decoded [`openapp_paint::Image`] plus the source path. See
/// [`FontHandle`] for the reload + identity contract.
#[derive(Clone, Debug)]
pub struct ImageHandle {
    path: PathBuf,
    image: openapp_paint::Image,
}

impl ImageHandle {
    /// Construct a handle from a source path + decoded image.
    pub(crate) fn new(path: PathBuf, image: openapp_paint::Image) -> Self {
        Self { path, image }
    }

    /// The path the image was loaded from (stable across reloads).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The decoded image. Re-decoded on every disk change.
    pub fn image(&self) -> &openapp_paint::Image {
        &self.image
    }
}

/// Returns a [`ReadSignal<FontHandle>`] populated from the font file at
/// `path`. The signal updates when the file changes on disk.
///
/// The font bytes are decoded + validated via
/// [`openapp_paint::Font::from_bytes`] (Skia's `FontMgr`) at call time
/// and on every subsequent reload. Same debouncer + editor-save-pattern
/// handling as [`theme_from_path`] (Decision 4 BINDING); the re-decode
/// runs on the main thread inside [`openapp_async::pump_pending_reloads`] because the
/// decoded handle is `!Send` (see the SD-5 module comment above).
///
/// # Live reloads
///
/// The returned signal is fed by the main-thread pump wired into
/// `openapp_widget::Runtime::about_to_wait` (under the widget crate's
/// `hot-reload` feature). Callers that drive their own event loop, or
/// use the signal outside a running `WidgetApp`, pump manually via
/// [`openapp_async::pump_pending_reloads`].
///
/// # Errors
///
/// - [`AssetError::NotFound`] if `path` does not exist at call time.
/// - [`AssetError::Io`] if the initial read fails for any other
///   `io::ErrorKind`.
/// - [`AssetError::Parse`] if the initial bytes fail to decode as a
///   valid font (also the no-`skia`-build case). Fail-fast: no watcher
///   is spawned on an initial decode failure (SD-4 Pitfall 1).
/// - [`AssetError::WatcherInit`] if the notify watcher fails to
///   initialize.
///
/// # Post-init decode failures
///
/// A reload whose bytes fail to decode does **not** propagate — the
/// prior valid `FontHandle` stays in the signal and a
/// `hot_reload::asset_decode_error` trace + `log::error!` fires (the
/// same best-effort-recovery contract as `theme_from_path`).
pub fn watched_font<P: AsRef<Path>>(path: P) -> Result<ReadSignal<FontHandle>, AssetError> {
    let path = path.as_ref().to_path_buf();
    let handle_path = path.clone();
    watch_asset(path, AssetKind::Font, Dedup::PerFile, move |bytes| {
        let font =
            openapp_paint::Font::from_bytes(bytes).map_err(|e| AssetError::Parse(e.to_string()))?;
        Ok(FontHandle::new(handle_path.clone(), font))
    })
    .map(|signal| signal.read_only())
}

/// Returns a [`ReadSignal<ImageHandle>`] populated from the image file at
/// `path`. The signal updates whenever the file changes on disk.
///
/// The image bytes are decoded via
/// [`openapp_paint::Image::from_encoded_bytes`] (Skia — PNG / JPEG /
/// WebP) at call time and on every reload. See [`watched_font`] for the
/// full reload + threading + error contract (identical, with image
/// decode substituted for font decode).
pub fn watched_image<P: AsRef<Path>>(path: P) -> Result<ReadSignal<ImageHandle>, AssetError> {
    let path = path.as_ref().to_path_buf();
    let handle_path = path.clone();
    watch_asset(path, AssetKind::Image, Dedup::PerFile, move |bytes| {
        let image = openapp_paint::Image::from_encoded_bytes(bytes)
            .map_err(|e| AssetError::Parse(e.to_string()))?;
        Ok(ImageHandle::new(handle_path.clone(), image))
    })
    .map(|signal| signal.read_only())
}

/// Returns a [`ReadSignal<T>`] holding `parse` applied to the bytes of the
/// file at `path`; the signal updates whenever the file changes on disk.
///
/// The generic producer for an app's own files (configuration, JSON, a
/// palette): the same watch pipeline as [`watched_font`] /
/// [`watched_image`], with the caller's parser in place of a fixed
/// decoder. `parse` runs on the main thread — once at call time and once
/// per reload — so `T` need not be `Send`.
///
/// # Watch lifetime
///
/// The watch stops when the last handle to the returned signal drops
/// (module "Watch lifetime" note). Unlike the font / image producers, every
/// call starts its OWN watch: two callers may parse one file differently,
/// so a call never hands back another caller's signal.
///
/// # Errors
///
/// - [`AssetError::NotFound`] if `path` does not exist at call time.
/// - [`AssetError::Io`] if the initial read fails for any other
///   `io::ErrorKind`.
/// - [`AssetError::Parse`] carrying `parse`'s error text if the initial
///   bytes do not parse. Fail-fast: no watcher is spawned.
/// - [`AssetError::WatcherInit`] if the notify watcher fails to
///   initialize.
///
/// # Post-init parse failures
///
/// A reload that `parse` rejects does **not** propagate — the prior value
/// stays in the signal and a `hot_reload::asset_decode_error` trace +
/// `log::error!` fires (the same best-effort-recovery contract as
/// [`theme_from_path`]).
///
/// # Examples
///
/// ```ignore
/// let greeting = openapp_style::watched_file("greeting.txt", |bytes| {
///     std::str::from_utf8(bytes).map(str::to_owned)
/// })?;
/// ```
pub fn watched_file<T, E, P, F>(path: P, parse: F) -> Result<ReadSignal<T>, AssetError>
where
    T: 'static + core::fmt::Debug,
    E: core::fmt::Display,
    P: AsRef<Path>,
    F: Fn(&[u8]) -> Result<T, E> + 'static,
{
    let path = path.as_ref().to_path_buf();
    watch_asset(path, AssetKind::File, Dedup::PerCall, move |bytes| {
        parse(bytes).map_err(|e| AssetError::Parse(e.to_string()))
    })
    .map(|signal| signal.read_only())
}

/// Discriminates the asset flavor for a pump entry — only used to pick
/// the literal `openapp_trace::event!` name on a successful reload
/// (`hot_reload::font_set` / `hot_reload::image_set` /
/// `hot_reload::file_set`).
#[derive(Clone, Copy)]
enum AssetKind {
    Font,
    Image,
    File,
    Style,
}

/// Whether repeat calls for one file share a watch (the per-path memo).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dedup {
    /// A fixed decoder: every caller gets the same value, so they share one
    /// signal and one watch ([`watched_font`] / [`watched_image`]).
    PerFile,
    /// The caller's own parser: each call gets its own watch
    /// ([`watched_file`]).
    PerCall,
}

/// A main-thread decode closure: raw file bytes → decoded asset handle
/// (or an [`AssetError`] on malformed bytes). Runs on the main thread
/// inside the pump because the decoded `!Send` handle cannot cross the
/// worker boundary.
type AssetDecode<T> = Box<dyn Fn(&[u8]) -> Result<T, AssetError>>;

/// Shared watcher-spawn helper for [`watched_font`] / [`watched_image`] /
/// [`watched_file`].
///
/// Mirrors the `theme_from_path` pipeline: initial load (fail-fast, no
/// watcher on failure), main-thread signal seeded via
/// an owning memo-cached `Signal`, a debouncer whose background callback
/// re-reads the file BYTES and pushes them through an `mpsc` channel,
/// and a main-thread pump entry that decodes + `Signal::set`s. `decode`
/// runs both for the initial seed AND (moved into the pump) on every
/// reload — always on the main thread, because the decoded `!Send`
/// handle cannot cross the worker boundary.
fn watch_asset<T, D>(
    path: PathBuf,
    kind: AssetKind,
    dedup: Dedup,
    decode: D,
) -> Result<Signal<T>, AssetError>
where
    T: 'static + core::fmt::Debug,
    D: Fn(&[u8]) -> Result<T, AssetError> + 'static,
{
    // Step 0 — per-path dedup memo (C-5). Keyed by `(TypeId, PathBuf)`
    // because this one generic helper backs BOTH `watched_font`
    // (`Signal<FontHandle>`) and `watched_image` (`Signal<ImageHandle>`):
    // the `TypeId` component keeps a font and an image at the same path
    // in separate slots, and the stored `Box<dyn Any>` downcasts back to
    // the caller's `Signal<T>`. A repeat same-path call for the same
    // asset kind returns the existing signal (see the module note); the
    // memo is populated only on SUCCESS (below), so a decode failure
    // never caches.
    let memo_key = (TypeId::of::<T>(), memo_path(&path));
    if dedup == Dedup::PerFile
        && let Some(existing) = {
            let mut existing = None;
            with_asset_memo_entry(&memo_key, &mut |boxed| {
                existing = boxed
                    .and_then(|boxed| boxed.downcast_ref::<WeakSignal<T>>())
                    .and_then(WeakSignal::upgrade);
            });
            existing
        }
    {
        return Ok(existing);
    }

    // Step 1 — initial read + decode. Fail-fast BEFORE any watcher
    // spawn (SD-4 Pitfall 1: an initial-decode failure leaks no watcher).
    let initial_bytes = read_bytes_asset(&path)?;
    let initial = decode(&initial_bytes)?;

    // Step 2 — main-thread signal; the caller's handles own it, the memo
    // and the pump hold weak handles (see `theme_from_path` step 2).
    // V2-AUDIT: shared payload — `T` here is `FontHandle`/`ImageHandle`
    // wrapping ref-counted `!Send` skia handles (`openapp_paint::{Font,
    // Image}`), so the `T: Send` gate on `Signal::new` cannot apply.
    let signal = Signal::new_shared_payload(initial);

    // Step 3 — the channel carries raw file BYTES
    // (`Vec<u8>`, `Send`), NOT the decoded handle: `openapp_paint::{Font,
    // Image}` are `!Send`, so the worker cannot construct/move one. Decode
    // happens on the main thread in the pump.

    // Step 4 — the watch (the one engine): on a content change its thread
    // re-reads the file and queues the fresh bytes.
    let watch_path = path.clone();
    let (watch, rx) = watch_file(&path, move || read_asset_bytes(&watch_path))
        .map_err(|e| AssetError::WatcherInit(e.to_string()))?;

    // Step 6 — register the main-thread pump with the decode closure.
    // The pump owns the watch, receives bytes, decodes (main thread),
    // and `Signal::set`s through its weak handle.
    register_asset_pump(
        rx,
        signal.downgrade(),
        memo_key.1.clone(),
        kind,
        Box::new(decode),
        Some(watch),
    );

    // Step 7 — record the live signal in the per-path memo so a repeat
    // call for the same asset kind short-circuits at Step 0 (C-5). The
    // boxed weak handle downcasts back to `WeakSignal<T>` on the hit path.
    if dedup == Dedup::PerFile {
        insert_asset_memo(memo_key, Box::new(signal.downgrade()));
    }

    Ok(signal)
}

// `ASSET_MEMO` is named only in these non-generic fns: `watch_asset` and the
// asset pump are generic, so a hot patch compiles them into the app crate
// (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn with_asset_memo_entry(key: &(TypeId, PathBuf), f: &mut dyn FnMut(Option<&dyn Any>)) {
    ASSET_MEMO.with(|memo| f(memo.borrow().get(key).map(|boxed| &**boxed)));
}

#[cfg_attr(debug_assertions, inline(never))]
fn insert_asset_memo(key: (TypeId, PathBuf), value: Box<dyn Any>) {
    ASSET_MEMO.with(|memo| {
        memo.borrow_mut().insert(key, value);
    });
}

#[cfg_attr(debug_assertions, inline(never))]
fn forget_dead_asset(key: &(TypeId, PathBuf), is_live: &dyn Fn(&Box<dyn Any>) -> bool) {
    forget_dead(&ASSET_MEMO, key, is_live);
}

thread_local! {
    /// Per-path dedup memo for [`watched_font`] / [`watched_image`]
    /// (C-5). Keyed by `(TypeId, canonical path)` so the two asset kinds
    /// share one map without colliding; the value is a boxed
    /// `WeakSignal<T>` downcast back on lookup. Thread-local because the
    /// signals are `!Send` and the producers are main-thread only.
    static ASSET_MEMO: RefCell<HashMap<(TypeId, PathBuf), Box<dyn Any>>> =
        RefCell::new(HashMap::new());
}

/// Read a file as raw bytes, mapping I/O errors to [`AssetError`].
/// `NotFound` is broken out so callers can pattern-match the common case.
fn read_bytes_asset(path: &Path) -> Result<Vec<u8>, AssetError> {
    std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => AssetError::NotFound(path.to_path_buf()),
        _ => AssetError::Io(e),
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Internal helpers
// ─────────────────────────────────────────────────────────────────────────

/// Read a file as UTF-8, mapping I/O errors to [`ThemeError`].
/// `NotFound` is broken out as a sibling variant so callers can
/// pattern-match the common case without inspecting `io::ErrorKind`.
fn read_to_string_themed(path: &Path) -> Result<String, ThemeError> {
    std::fs::read_to_string(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ThemeError::NotFound(path.to_path_buf()),
        _ => ThemeError::Io(e),
    })
}

/// Watcher-thread read for a theme: re-read + parse the file. A failure
/// does **not** propagate: it fires a `log::error!` + `openapp_trace::event!`
/// and returns `None`, so the prior signal value stays (the
/// best-effort-recovery contract — see [`theme_from_path`]).
fn read_theme(path: &Path, previous: &mut String) -> Option<Theme> {
    let path_str = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            let err_str = e.to_string();
            log::error!("openapp-style::hot_reload: re-read failed for {path_str}: {err_str}");
            openapp_trace::event!(
                "hot_reload::reread_error",
                "path" => path_str.as_str(),
                "error" => err_str.as_str(),
            );
            return None;
        }
    };
    // Some native watchers report metadata edits as an unspecified modify.
    // Compare the source before publishing anything to the reload queue.
    if text == *previous {
        return None;
    }
    match parse_theme_toml(&text) {
        Ok(theme) => {
            *previous = text;
            Some(theme)
        }
        Err(e) => {
            let err_str = e.to_string();
            log::error!("openapp-style::hot_reload: parse error for {path_str}: {err_str}");
            openapp_trace::event!(
                "hot_reload::parse_error",
                "path" => path_str.as_str(),
                "error" => err_str.as_str(),
            );
            None
        }
    }
}

/// Watcher-thread read for an asset: the file's bytes (decoded later on the
/// main thread). A failed re-read logs + traces and keeps the prior value.
fn read_asset_bytes(path: &Path) -> Option<Vec<u8>> {
    match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            let path_str = path.display().to_string();
            let err_str = e.to_string();
            log::error!(
                "openapp-style::hot_reload: asset re-read failed for {path_str}: {err_str}"
            );
            openapp_trace::event!(
                "hot_reload::reread_error",
                "path" => path_str.as_str(),
                "error" => err_str.as_str(),
            );
            None
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Main-thread pumps
// ─────────────────────────────────────────────────────────────────────────
//
// Each `theme_from_path` / `watched_font` / `watched_image` /
// `watched_file` / `watched_style` watch registers a pump with the one
// reload queue (`openapp_async::hot_reload::register_reload`); the one
// reload call, `openapp_async::pump_pending_reloads`, drains them all once
// per `openapp_widget::Runtime::about_to_wait`. Each `Pump::drain` reports
// `(sets_made, keep_entry)`; `keep_entry` is `false` once the entry's signal
// has no owner left (the watch ended — dropping the entry drops its watch)
// or its `Sender` has DISCONNECTED (a `register_pump_for_test` entry whose
// caller dropped the sender).

/// A registered main-thread pump. `drain` applies the entry's newest queued
/// update to its signal and returns `(sets_made, keep_entry)`.
trait Pump {
    fn drain(&mut self) -> (usize, bool);
}

fn register_boxed_pump(mut pump: Box<dyn Pump>) {
    // The guard rides inside the drain: the engine dropping an ended entry
    // drops it, so `LIVE_PUMPS` counts exactly this crate's live entries.
    let live = LivePump::new();
    register_reload(move || {
        let _ = &live;
        pump.drain()
    });
}

thread_local! {
    /// How many of this crate's pumps the reload queue holds on this thread.
    static LIVE_PUMPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts one registered pump for as long as the queue keeps it.
struct LivePump;

impl LivePump {
    #[cfg_attr(debug_assertions, inline(never))]
    fn new() -> Self {
        LIVE_PUMPS.with(|n| n.set(n.get() + 1));
        Self
    }
}

impl Drop for LivePump {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // `try_with`: a queue torn down with the thread may drop entries
        // after this crate's thread-locals are gone.
        let _ = LIVE_PUMPS.try_with(|n| n.set(n.get().saturating_sub(1)));
    }
}

/// Theme pump: the worker thread parses the `Send` `Theme` off-thread
/// (see `read_theme`) and sends it ready; this only applies.
struct ThemePump {
    rx: Receiver<Theme>,
    signal: WeakSignal<Theme>,
    /// The memo key (canonical path); also the trace `path`.
    path: PathBuf,
    /// The watch feeding `rx`; `None` for a test-registered entry.
    _watcher: Option<FileWatch>,
}

impl Pump for ThemePump {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drain(&mut self) -> (usize, bool) {
        // The watch ends with its signal's last owner: drop the entry (and
        // with it the debouncer) and the memo's dead weak handle.
        let Some(signal) = self.signal.upgrade() else {
            forget_dead(&THEME_MEMO, &self.path, |weak| weak.upgrade().is_some());
            return (0, false);
        };
        // Apply only the newest queued theme (module "Coalesced drains").
        let (theme, connected) = drain_newest(&self.rx);
        let Some(theme) = theme else {
            return (0, connected);
        };
        let path_str = self.path.display().to_string();
        openapp_trace::event!(
            "hot_reload::theme_set",
            "path" => path_str.as_str(),
        );
        signal.set(theme);
        (1, connected)
    }
}

/// Asset pump: the worker sends raw file BYTES (`Send`); `decode` runs
/// HERE on the main thread (the decoded `!Send` handle cannot cross the
/// worker boundary). A reload whose bytes fail to decode is best-effort:
/// log + trace, keep the prior handle (mirrors the theme parse-error
/// recovery contract).
struct AssetPump<T: 'static> {
    rx: Receiver<Vec<u8>>,
    signal: WeakSignal<T>,
    /// The memo key's path (canonical); also the trace `path`.
    path: PathBuf,
    kind: AssetKind,
    decode: AssetDecode<T>,
    /// The watch feeding `rx`; `None` for a test-registered entry.
    _watcher: Option<FileWatch>,
}

impl<T: 'static + core::fmt::Debug> Pump for AssetPump<T> {
    fn drain(&mut self) -> (usize, bool) {
        // The watch ends with its signal's last owner (see `ThemePump`).
        let Some(signal) = self.signal.upgrade() else {
            forget_dead_asset(&(TypeId::of::<T>(), self.path.clone()), &|boxed| {
                boxed
                    .downcast_ref::<WeakSignal<T>>()
                    .is_some_and(|weak| weak.upgrade().is_some())
            });
            return (0, false);
        };
        // Decode only the newest queued bytes (module "Coalesced drains"):
        // older payloads no longer match the file on disk.
        let (bytes, connected) = drain_newest(&self.rx);
        let Some(bytes) = bytes else {
            return (0, connected);
        };
        let path_str = self.path.display().to_string();
        match (self.decode)(&bytes) {
            Ok(handle) => {
                match self.kind {
                    AssetKind::Font => openapp_trace::event!(
                        "hot_reload::font_set",
                        "path" => path_str.as_str(),
                    ),
                    AssetKind::Image => openapp_trace::event!(
                        "hot_reload::image_set",
                        "path" => path_str.as_str(),
                    ),
                    AssetKind::File => openapp_trace::event!(
                        "hot_reload::file_set",
                        "path" => path_str.as_str(),
                    ),
                    AssetKind::Style => openapp_trace::event!(
                        "hot_reload::style_set",
                        "path" => path_str.as_str(),
                    ),
                }
                signal.set(handle);
                (1, connected)
            }
            Err(e) => {
                // Best-effort recovery: the file is mid-edit / corrupt.
                // Keep the prior handle; surface a diagnostic. Same
                // contract as theme parse errors.
                let err_str = e.to_string();
                log::error!(
                    "openapp-style::hot_reload: asset decode error for \
                     {path_str}: {err_str}"
                );
                openapp_trace::event!(
                    "hot_reload::asset_decode_error",
                    "path" => path_str.as_str(),
                    "error" => err_str.as_str(),
                );
                (0, connected)
            }
        }
    }
}

/// Remove `key` from a per-path memo when its weak handle is dead. A live
/// handle there belongs to a NEWER watch of the same file and stays.
fn forget_dead<K: std::hash::Hash + Eq, V>(
    memo: &'static std::thread::LocalKey<RefCell<HashMap<K, V>>>,
    key: &K,
    is_live: impl Fn(&V) -> bool,
) {
    memo.with(|memo| {
        let mut memo = memo.borrow_mut();
        if memo.get(key).is_some_and(|handle| !is_live(handle)) {
            memo.remove(key);
        }
    });
}

fn register_pump(
    rx: Receiver<Theme>,
    signal: WeakSignal<Theme>,
    path: PathBuf,
    watcher: Option<FileWatch>,
) {
    register_boxed_pump(Box::new(ThemePump {
        rx,
        signal,
        path,
        _watcher: watcher,
    }));
}

fn register_asset_pump<T: 'static + core::fmt::Debug>(
    rx: Receiver<Vec<u8>>,
    signal: WeakSignal<T>,
    path: PathBuf,
    kind: AssetKind,
    decode: AssetDecode<T>,
    watcher: Option<FileWatch>,
) {
    register_boxed_pump(Box::new(AssetPump {
        rx,
        signal,
        path,
        kind,
        decode,
        _watcher: watcher,
    }));
}

/// Test-only entry that registers a theme pump from a caller-supplied
/// `(Receiver, Signal, path)` triple. The registry-leak witness uses
/// this to register entries whose `Sender` IT owns — so it can drop the
/// senders and prove that [`openapp_async::pump_pending_reloads`] retain-drops the now
/// `Disconnected` entries. Like a production entry, it holds `signal`
/// weakly: it lives while the caller keeps a handle to `signal`.
///
/// Gated on `#[cfg(any(test, feature = "__test-support"))]`. Mirrors the
/// `accessibility::__test_support_*` precedent for reaching a
/// crate-internal install path from the seam tests.
#[cfg(any(test, feature = "__test-support"))]
pub fn register_pump_for_test(rx: Receiver<Theme>, signal: Signal<Theme>, path: PathBuf) {
    register_pump(rx, signal.downgrade(), path, None);
}

/// Test-only read of how many of this crate's reload drains the one engine's
/// queue holds on the current thread. Lets the registry-leak witness observe
/// that `openapp_async::pump_pending_reloads` drops ended entries instead of
/// growing the queue unbounded.
///
/// Gated on `#[cfg(any(test, feature = "__test-support"))]` — there is no
/// production observable for registry length and none is needed
/// (production callers never inspect it).
#[cfg(any(test, feature = "__test-support"))]
pub fn pump_registry_len_for_test() -> usize {
    LIVE_PUMPS.with(std::cell::Cell::get)
}
