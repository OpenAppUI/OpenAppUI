//! `.ftl` hot reload: watch catalog directories and re-install the translator
//! when a catalog changes.
//!
//! cfg-gated on the `hot-reload` feature. The pipeline:
//!
//! ```text
//! fs::write(changed .ftl into the watched i18n root)
//!   → the shared hot-reload engine (`openapp_async::hot_reload`): file watch +
//!     debounce, so an editor's multi-event save is one logical edit
//!     → background thread: re-read + parse → validate as FluentResource
//!       → on parse-Ok:  queue a reload
//!       → on parse-Err: log::error! + openapp_trace::event!, queue NOTHING
//!     → openapp_async::pump_pending_reloads()        (the ONE drain, MAIN thread)
//!       → rebuild the FluentTranslator from the watched roots
//!       → install_translator(new translator)
//!       → re-fire the locale signal (same Locale)
//! ```
//!
//! # Main-thread rebuild
//!
//! The installed `FluentTranslator` (a `thread_local!` slot) and
//! `Signal<Locale>` are main-thread-pinned, and the watch callback runs on a
//! worker thread, so it cannot touch either. The worker therefore only
//! re-reads and PARSE-VALIDATES the `.ftl` sources; the main-thread pump
//! rebuilds the `FluentBundle`s by re-running
//! [`FluentTranslator::from_layers`] (the one place a `FluentBundle` is
//! constructed), installs the rebuilt translator, and re-fires the locale
//! signal.
//!
//! # Best-effort parse failure — keep the prior bundle
//!
//! A `.ftl` that is parser-invalid mid-edit does NOT propagate as an error and
//! does NOT swap the bundle. The background thread `log::error!`s +
//! `openapp_trace::event!`s and sends NOTHING over the channel, so the pump drains
//! nothing for that event — the prior valid bundle stays installed and
//! `tr(key)` keeps returning the prior string. A SUBSEQUENT valid write recovers
//! through the normal success path — the same rule the theme hot reload
//! follows.
//!
//! # Initial-parse failure starts no watch
//!
//! [`watch_translator`] reads + parses the roots BEFORE starting the watch.
//! If the initial parse fails, the watcher is never created — no resource leak.
//!
//! # Watch lifetime — one active watch
//!
//! The pump entry OWNS its watch. The translator slot holds ONE translator,
//! so only the active configuration's watch can ever publish: selecting another
//! root set releases the previous entry (dropping it stops the OS watch), and reselecting it later starts a fresh one. Roots are compared by
//! their canonical paths, so `root/sub/..` and `root` are one root set.
//!
//! # A later install supersedes the watch
//!
//! An app that installs its own translator after watching catalogs has
//! replaced the watched one. The next drain (or watch call) releases the
//! watch, so a later save never re-installs the watched catalogs over the
//! app's translator; watching again starts afresh.
//!
//! # Coalesced drains
//!
//! Reloads queued between two drains are one rebuild: the pump reads the disk
//! once, after the newest save, and re-fires the locale signal once.
//!
//! # Who drains the queue
//!
//! The `.ftl` watch runs on the one hot-reload engine (`openapp_async::hot_reload`):
//! its watch, debounce and content rule, and its one reload queue. The widget
//! runtime drains that queue (`openapp_async::pump_pending_reloads`) once per
//! event-loop turn, so an app needs no pump call. Tests and
//! custom `App`s that do not run the runtime call it explicitly — on the main
//! thread, per `openapp-signals`'s per-thread runtime affinity.
//!
//! # Layers
//!
//! [`watch_translator`] takes the static catalogs to layer UNDER the watched disk
//! catalogs (`base`; `&[]` = the disk catalogs alone), and every reload rebuilds
//! the SAME layering ([`FluentTranslator::from_layers`]). The umbrella's
//! `WidgetApp::translations` passes the framework's bundled widget catalogs, so a
//! widget string the app does not translate keeps its catalog across reloads.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use openapp_async::hot_reload::{register_reload, watch_trees, FileWatch};

use crate::LocaleService;
use openapp_geo::Locale;

use crate::error::I18nError;
use crate::fluent_translator::FluentTranslator;
use crate::translator::{install_count, install_translator};

/// The Send-safe unit payload the background thread delivers on a successful
/// (parse-Ok) reload. It carries no `FluentBundle` (which is `!Send`); the
/// main-thread pump rebuilds the bundles by re-running
/// [`FluentTranslator::from_layers`] over the watched roots and the static base. A parse-`Err` delivers
/// NOTHING (the keep-prior branch), so a `ReloadReady` in the channel means "a
/// valid `.ftl` set is on disk — rebuild + swap + re-fire".
struct ReloadReady;

/// Install (or replace) the process [`FluentTranslator`] from the watched `.ftl`
/// `roots`, then watch every root for `.ftl` changes and hot-reload on each
/// successful edit.
///
/// On a successful `.ftl` edit the pump (drained by `openapp_async::pump_pending_reloads` on
/// the main thread) rebuilds the translator from `roots`, re-installs it through
/// the C2 [`install_translator`] slot, and re-fires `current` — the
/// `LocaleService.current` signal handle — via a same-cell [`Signal::set`](openapp_signals::Signal::set) of the
/// value it already holds, so every subscribed effect re-runs (signal `set` does
/// not memoize) and the signal's `SignalId` is preserved.
///
/// Reusing a watched root set replaces its ordered roots, locales, base catalogs
/// and locale service without adding native watches. An exact repeated
/// active configuration is idempotent. Selecting a different root set releases
/// the previous watch (module "Watch lifetime"). Roots compare by canonical
/// path. A failed replacement keeps the prior translator and its watch.
///
/// `roots[0]` is the highest-priority root (the app); later roots are
/// lower-priority (crate-shipped), matching [`FluentTranslator::from_roots`].
/// `base` is the static catalog layer UNDER all of them — pass `&[]` for the disk
/// catalogs alone, or the framework's bundled widget catalogs for the layering the
/// umbrella's `WidgetApp::translations` installs. The initial install and every
/// reload build the same [`FluentTranslator::from_layers`]; the translator follows
/// the active locale.
///
/// # Errors
///
/// - [`I18nError::MissingCatalogDir`] if a root does not exist, and
///   [`I18nError::Parse`] / [`I18nError::BundleBuild`] if the INITIAL load of
///   `roots` fails to parse/build — each returned WITHOUT starting any watch
///   (no leak).
/// - [`I18nError::WatcherInit`] if the file watcher fails to initialize or to
///   register a watch on a root (platform-specific).
///
/// # Panics / threading
///
/// Must run on the main thread inside a signals scope: it installs the translator
/// into the main-thread `thread_local!` slot and registers a pump entry holding
/// the `!Send` `Signal<Locale>` in the main-thread pump registry.
#[cfg_attr(debug_assertions, inline(never))]
pub fn watch_translator(
    locales: &[Locale],
    roots: &[PathBuf],
    base: &'static [&'static [(&'static str, &'static str)]],
    service: &LocaleService,
) -> Result<(), I18nError> {
    release_if_superseded();
    // Canonical roots, so every spelling of a directory is one root set. A root
    // that cannot be resolved stays as given; loading it reports the error.
    let roots: Vec<PathBuf> = roots
        .iter()
        .map(|root| root.canonicalize().unwrap_or_else(|_| root.clone()))
        .collect();
    let roots = roots.as_slice();
    // Validate the requested configuration before replacing a working one.
    let translator = FluentTranslator::from_layers(locales, roots, base)?;
    let requested_snapshot = catalog_snapshot(locales, roots)?;
    let requested = WatchConfig {
        locales: locales.to_vec(),
        roots: roots.to_vec(),
    };
    let reused = PUMP_REGISTRY.with(|registry| {
        let mut entries = registry.borrow_mut();
        for (index, entry) in entries.iter_mut().enumerate() {
            let mut config = entry
                .config
                .lock()
                .expect("translation watch config poisoned");
            if !same_root_set(&config.roots, roots) {
                continue;
            }
            // Resource equivalence is only a root set; configuration equivalence
            // also includes ordered roots, locales, base catalogs and signal owner.
            if ACTIVE_PUMP.with(|active| active.get()) == Some(index)
                && *config == requested
                && entry.base == base
                && entry.service.strings_locale_signal().id()
                    == service.strings_locale_signal().id()
            {
                return Some(false);
            }
            ACTIVE_PUMP.with(|active| active.set(Some(index)));
            *config = requested.clone();
            *entry
                .snapshot
                .lock()
                .expect("translation watch snapshot poisoned") = requested_snapshot.clone();
            entry.base = base;
            entry.service = service.clone();
            while entry.rx.try_recv().is_ok() {}
            return Some(true);
        }
        None
    });
    if let Some(changed) = reused {
        if changed {
            release_inactive();
            activate(translator, service);
        }
        return Ok(());
    }
    // Install only after watcher registration succeeds below.

    // Step 3 — the watch (the one engine, `openapp_async::hot_reload`): every
    // root's tree, narrowed to catalog paths (`is_catalog_path`); on a content
    // change its thread re-reads + parse-validates the roots
    // (`read_catalogs`) and queues a unit `ReloadReady` for the main-thread
    // drain, which rebuilds + swaps + re-fires. The installed translator and
    // `Signal<Locale>` are `!Send`, so only the validation runs off-thread.
    let config = Arc::new(Mutex::new(requested));
    let (relevant, read) = (Arc::clone(&config), Arc::clone(&config));
    let snapshot = Arc::new(Mutex::new(requested_snapshot));
    let previous = Arc::clone(&snapshot);
    let (watch, rx) = watch_trees(
        roots,
        move |path| {
            is_catalog_path(
                path,
                &relevant.lock().expect("translation watch config poisoned"),
            )
        },
        move || {
            let config = read
                .lock()
                .expect("translation watch config poisoned")
                .clone();
            read_changed_catalogs(&config.locales, &config.roots, &previous)
        },
    )
    .map_err(|e| I18nError::WatcherInit {
        message: e.to_string(),
    })?;

    // Step 6 — register the main-thread pump entry: the receiver + the rebuild
    // inputs (locales + roots) + the locale signal to re-fire.
    // The entry owns the watch; releasing the entry stops it.
    register_pump(PumpEntry {
        rx,
        config,
        snapshot,
        base,
        // w7-18a — a handle share of the service; the re-fire goes through its
        // crate-internal `set_strings_locale`.
        service: service.clone(),
        _watcher: Some(watch),
    });
    release_inactive();

    activate(translator, service);

    Ok(())
}

// Every successful activation selects the translator and invalidates observers.
#[cfg_attr(debug_assertions, inline(never))]
fn activate(translator: FluentTranslator, service: &LocaleService) {
    install_translator(std::rc::Rc::new(translator));
    WATCH_INSTALL.with(|own| own.set(Some(install_count())));
    service.set_strings_locale(service.strings_locale_signal().peek());
}

/// Release every watch once another translator was installed over the
/// watched one (module "A later install supersedes the watch").
#[cfg_attr(debug_assertions, inline(never))]
fn release_if_superseded() {
    let superseded = WATCH_INSTALL.with(|own| own.get().is_some_and(|n| n != install_count()));
    if superseded {
        PUMP_REGISTRY.with(|reg| reg.borrow_mut().clear());
        ACTIVE_PUMP.with(|active| active.set(None));
        WATCH_INSTALL.with(|own| own.set(None));
    }
}

/// Single-root convenience over [`watch_translator`]
/// (`watch_translator(locales, &[ftl_dir], base, current)`), mirroring
/// [`FluentTranslator::from_bundles`] over [`FluentTranslator::from_roots`].
/// `base` as in [`watch_translator`]: `&[]` installs the disk catalogs alone.
///
/// # Errors
///
/// As [`watch_translator`].
pub fn watch_bundles(
    locales: &[Locale],
    ftl_dir: impl AsRef<Path>,
    base: &'static [&'static [(&'static str, &'static str)]],
    service: &LocaleService,
) -> Result<(), I18nError> {
    watch_translator(locales, &[ftl_dir.as_ref().to_path_buf()], base, service)
}

/// Whether a changed path concerns the watched catalogs: a `.ftl` file, or a
/// locale directory itself (a replaced `<root>/<bcp47>` directory).
fn is_catalog_path(path: &Path, config: &WatchConfig) -> bool {
    path.extension().and_then(|x| x.to_str()) == Some("ftl")
        || config.roots.iter().any(|root| {
            config.locales.iter().any(|locale| {
                root.join(locale.as_bcp47()).starts_with(path)
                    || root
                        .canonicalize()
                        .is_ok_and(|canonical| canonical.join(locale.as_bcp47()).starts_with(path))
            })
        })
}

/// The watched catalogs' bytes, in a stable order.
type CatalogSnapshot = Vec<(PathBuf, Vec<u8>)>;

fn catalog_snapshot(locales: &[Locale], roots: &[PathBuf]) -> Result<CatalogSnapshot, I18nError> {
    let mut snapshot = Vec::new();
    for root in roots {
        for locale in locales {
            for path in crate::catalog_discovery::catalog_paths(root, locale)? {
                let bytes = std::fs::read(&path).map_err(|error| I18nError::Parse {
                    path: path.clone(),
                    message: format!("could not read .ftl file: {error}"),
                })?;
                snapshot.push((path, bytes));
            }
        }
    }
    // Reordering the precedence of an existing watch is handled by activation;
    // it must not make the next unrelated directory notification look like an edit.
    snapshot.sort();
    Ok(snapshot)
}

/// [`read_catalogs`], but only for a changed catalog set: Windows can deliver
/// a locale directory's write notification in a later batch, after unrelated
/// sibling-file churn, and an unchanged set must not publish a reload.
fn read_changed_catalogs(
    locales: &[Locale],
    roots: &[PathBuf],
    previous: &Mutex<CatalogSnapshot>,
) -> Option<ReloadReady> {
    if let Ok(current) = catalog_snapshot(locales, roots) {
        let mut previous = previous
            .lock()
            .expect("translation watch snapshot poisoned");
        if *previous == current {
            return None;
        }
        *previous = current;
    }
    read_catalogs(locales, roots)
}

/// Watcher-thread read: re-read + PARSE-VALIDATE the watched roots. A fully
/// valid set is one [`ReloadReady`]; ANY parse failure `log::error!`s +
/// `openapp_trace::event!`s and yields nothing (the best-effort keep-prior
/// branch — only parse-`Ok` sets reach the drain).
fn read_catalogs(locales: &[Locale], roots: &[PathBuf]) -> Option<ReloadReady> {
    let validate = || -> Result<(), I18nError> {
        for root in roots {
            for locale in locales {
                for path in crate::catalog_discovery::catalog_paths(root, locale)? {
                    crate::catalog_discovery::read_resource(&path)?;
                }
            }
        }
        Ok(())
    };
    match validate() {
        Ok(()) => Some(ReloadReady),
        Err(error) => {
            let message = error.to_string();
            log::error!("openapp-i18n::hot_reload: {message}; keeping the prior bundle");
            openapp_trace::event!("i18n_hot_reload::validation_error", "error" => message.as_str());
            None
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Main-thread pump registry
// ─────────────────────────────────────────────────────────────────────────
//
// Each `watch_translator` call registers a pump entry (the channel Receiver + the
// rebuild inputs + the `LocaleService.current` signal). The entries register ONE
// drain with the one reload queue (`openapp_async::hot_reload`), which the one
// reload call, `openapp_async::pump_pending_reloads`, runs: per delivered
// `ReloadReady` it rebuilds + installs the translator + re-fires the locale
// signal. The registry is thread-local because `Signal<Locale>` is `!Send`.

#[derive(Clone, PartialEq, Eq)]
struct WatchConfig {
    locales: Vec<Locale>,
    roots: Vec<PathBuf>,
}

struct PumpEntry {
    rx: Receiver<ReloadReady>,
    config: Arc<Mutex<WatchConfig>>,
    /// The catalog bytes the watch last published (or activated with).
    snapshot: Arc<Mutex<CatalogSnapshot>>,
    /// The static layer under the disk catalogs — rebuilt identically on reload.
    base: &'static [&'static [(&'static str, &'static str)]],
    service: LocaleService,
    /// The watch feeding `rx`; `None` for a test-registered entry.
    _watcher: Option<FileWatch>,
}

thread_local! {
    static PUMP_REGISTRY: RefCell<Vec<PumpEntry>> = const { RefCell::new(Vec::new()) };
    static ACTIVE_PUMP: Cell<Option<usize>> = const { Cell::new(None) };
    /// The install count right after the watch's own last install; `None`
    /// while no watch has installed.
    static WATCH_INSTALL: Cell<Option<u64>> = const { Cell::new(None) };
    /// Whether this thread's catalog drain is in the one reload queue.
    static DRAIN_REGISTERED: Cell<bool> = const { Cell::new(false) };
}

#[cfg_attr(debug_assertions, inline(never))]
fn register_pump(entry: PumpEntry) {
    PUMP_REGISTRY.with(|reg| {
        let mut entries = reg.borrow_mut();
        ACTIVE_PUMP.with(|active| active.set(Some(entries.len())));
        entries.push(entry);
    });
    // One drain for every catalog entry; it leaves the queue once the
    // entries are gone and comes back with the next one.
    if !DRAIN_REGISTERED.with(|registered| registered.replace(true)) {
        register_reload(|| {
            let applied = drain_catalogs();
            let keep = PUMP_REGISTRY.with(|reg| !reg.borrow().is_empty());
            if !keep {
                DRAIN_REGISTERED.with(|registered| registered.set(false));
            }
            (applied, keep)
        });
    }
}

/// Keep only the active entry (module "Watch lifetime"): an inactive watch can
/// never publish, so its watch is dropped instead of kept running.
#[cfg_attr(debug_assertions, inline(never))]
fn release_inactive() {
    PUMP_REGISTRY.with(|reg| {
        ACTIVE_PUMP.with(|active| {
            let Some(index) = active.get() else {
                return;
            };
            let mut entries = reg.borrow_mut();
            let mut position = 0;
            entries.retain(|_| {
                let keep = position == index;
                position += 1;
                keep
            });
            active.set((!entries.is_empty()).then_some(0));
        });
    });
}

/// Watch resources treat roots as a set; precedence is retained separately in
/// `WatchConfig` and never inferred from this resource comparison.
fn same_root_set(a: &[PathBuf], b: &[PathBuf]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort_unstable();
    a.dedup();
    b.sort_unstable();
    b.dedup();
    a == b
}

/// Test-only observable for the per-root-set watcher dedup: the number of
/// registered pump entries on the current thread. Each DISTINCT watched root set
/// contributes exactly ONE entry; repeat [`watch_translator`] / [`watch_bundles`]
/// calls for the same root set add none (they dedup at Step 0). `__`-prefixed +
/// `#[doc(hidden)]` — not public surface (the
/// `__reset_current_locale_signal_for_test` precedent).
#[doc(hidden)]
#[must_use]
#[cfg(any(test, feature = "__test-support"))]
pub fn __watch_pump_len_for_test() -> usize {
    PUMP_REGISTRY.with(|reg| reg.borrow().len())
}

/// The catalog drain the one reload queue runs (see the registry note). For
/// each delivered (parse-`Ok`) [`ReloadReady`]: rebuild the
/// [`FluentTranslator`] from the entry's watched roots (main-thread, where
/// `FluentBundle` is constructed), re-install it through the C2
/// [`install_translator`] slot, then re-fire `LocaleService.current` via a
/// same-cell [`Signal::set`](openapp_signals::Signal::set) of the value it
/// already holds (so subscribers re-run and the `SignalId` is preserved).
/// Returns the number of bundle swaps — at most one: reloads queued since the
/// last drain are one rebuild from the disk as it is now.
#[cfg_attr(debug_assertions, inline(never))]
fn drain_catalogs() -> usize {
    release_if_superseded();
    let mut total = 0;
    PUMP_REGISTRY.with(|reg| {
        let entries = reg.borrow();
        for (index, entry) in entries.iter().enumerate() {
            // Queued reloads coalesce: the rebuild reads the disk once, as the
            // newest save left it.
            let mut pending = false;
            while entry.rx.try_recv().is_ok() {
                pending = true;
            }
            if pending && ACTIVE_PUMP.with(|active| active.get()) == Some(index) {
                // Rebuild the translator from disk on the MAIN thread (DD3 — the
                // one place FluentBundle is constructed). A rare TOCTOU re-parse
                // failure here keeps the prior bundle (best-effort).
                let config = entry
                    .config
                    .lock()
                    .expect("translation watch config poisoned")
                    .clone();
                match FluentTranslator::from_layers(&config.locales, &config.roots, entry.base) {
                    Ok(translator) => {
                        // Swap the bundle by re-installing the rebuilt translator
                        // into the C2 replaceable slot. After this, the production
                        // `tr(key)` path resolves through the NEW bundle.
                        activate(translator, &entry.service);
                        openapp_trace::event!("i18n_hot_reload::translator_swapped");
                        total += 1;
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        log::error!(
                            "openapp-i18n::hot_reload: main-thread rebuild failed: {err_str}; \
                             keeping the prior bundle"
                        );
                        openapp_trace::event!(
                            "i18n_hot_reload::rebuild_error",
                            "error" => err_str.as_str(),
                        );
                    }
                }
            }
        }
    });
    total
}

#[cfg(test)]
mod tests {
    use openapp_async::pump_pending_reloads;
    use std::sync::mpsc;
    use std::time::Duration;

    // A test's scopes must not leave pump entries holding disposed signals for
    // the next test on the shared main worker. Native callbacks own only Send
    // configuration; dropping these receivers also detaches their delivery.
    struct PumpCleanup(usize);

    impl Drop for PumpCleanup {
        fn drop(&mut self) {
            let _ = super::PUMP_REGISTRY.try_with(|reg| reg.borrow_mut().truncate(self.0));
        }
    }

    #[test]
    fn watched_configuration_replacement_applies_order_locales_base_and_service() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let a = tempfile::tempdir().unwrap();
                let b = tempfile::tempdir().unwrap();
                for (root, value) in [(a.path(), "A"), (b.path(), "B")] {
                    for locale in ["en-US", "fr"] {
                        std::fs::create_dir(root.join(locale)).unwrap();
                        std::fs::write(
                            root.join(locale).join("app.ftl"),
                            format!("hello = {value}-{locale}\n"),
                        )
                        .unwrap();
                    }
                }
                let en = Locale::EN_US;
                let fr = Locale::from_bcp47("fr");
                let service = crate::install_locale_service(en.clone());
                let before = __watch_pump_len_for_test();
                let roots = [a.path().to_path_buf(), b.path().to_path_buf()];
                watch_translator(std::slice::from_ref(&en), &roots, &[], &service).unwrap();
                assert_eq!(tr("hello", &TranslationArgs::new()), "A-en-US");
                let roots = [roots[1].clone(), roots[0].clone()];
                watch_translator(std::slice::from_ref(&en), &roots, &[], &service).unwrap();
                assert_eq!(tr("hello", &TranslationArgs::new()), "B-en-US");
                let replacement = crate::install_locale_service(fr.clone());
                const BASE: &[&[(&str, &str)]] = &[&[("fr", "fallback = New base\n")]];
                for _ in 0..2 {
                    watch_translator(std::slice::from_ref(&fr), &roots, BASE, &replacement)
                        .unwrap();
                    assert_eq!(tr("hello", &TranslationArgs::new()), "B-fr");
                    assert_eq!(tr("fallback", &TranslationArgs::new()), "New base");
                }
                assert_eq!(__watch_pump_len_for_test(), before + 1);

                // Exercise the native callback with the replacement locales, and
                // ensure the replacement service receives the reload invalidation.
                let fires = std::rc::Rc::new(std::cell::Cell::new(0));
                let seen = fires.clone();
                let signal = replacement.strings_locale_signal();
                let _effect = openapp_signals::guarded_effect(move || {
                    let _ = signal.get();
                    seen.set(seen.get() + 1);
                });
                openapp_signals::SignalRuntime::flush();
                let initial_fires = fires.get();
                watch_translator(std::slice::from_ref(&fr), &roots, BASE, &replacement).unwrap();
                openapp_signals::SignalRuntime::flush();
                assert_eq!(fires.get(), initial_fires, "an exact repeat is idempotent");
                std::fs::write(b.path().join("fr/app.ftl"), "hello = Reloaded\n").unwrap();
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                while tr("hello", &TranslationArgs::new()) != "Reloaded" {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "replacement configuration did not reload"
                    );
                    let _ = pump_pending_reloads();
                    std::thread::sleep(Duration::from_millis(10));
                }
                openapp_signals::SignalRuntime::flush();
                assert!(fires.get() > initial_fires);
            })
        });
    }

    #[test]
    fn activation_reselects_resources_invalidates_effects_and_ignores_inactive_events() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                use openapp_signals::{guarded_effect, SignalRuntime};
                use std::rc::Rc;
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let a = tempfile::tempdir().unwrap();
                let b = tempfile::tempdir().unwrap();
                for (root, value) in [(a.path(), "A"), (b.path(), "B")] {
                    std::fs::create_dir(root.join("en-US")).unwrap();
                    std::fs::write(root.join("en-US/app.ftl"), format!("hello = {value}\n"))
                        .unwrap();
                }
                let service = crate::install_locale_service(Locale::EN_US);
                let select = |root: &Path| {
                    watch_translator(&[Locale::EN_US], &[root.to_owned()], &[], &service).unwrap()
                };
                select(a.path());
                let rendered = Rc::new(RefCell::new(String::new()));
                let output = rendered.clone();
                let _effect = guarded_effect(move || {
                    *output.borrow_mut() = tr("hello", &TranslationArgs::new()).into_owned()
                });
                SignalRuntime::flush();
                assert_eq!(&*rendered.borrow(), "A");
                select(b.path());
                SignalRuntime::flush();
                assert_eq!(&*rendered.borrow(), "B");
                std::fs::write(a.path().join("en-US/app.ftl"), "hello = inactive\n").unwrap();
                let until = std::time::Instant::now() + Duration::from_millis(450);
                while std::time::Instant::now() < until {
                    assert_eq!(pump_pending_reloads(), 0);
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(tr("hello", &TranslationArgs::new()), "B");
                select(a.path());
                SignalRuntime::flush();
                assert_eq!(&*rendered.borrow(), "inactive");
                select(b.path());
                select(a.path());
                SignalRuntime::flush();
                assert_eq!(&*rendered.borrow(), "inactive");
            });
        });
    }

    #[test]
    fn native_locale_directory_replacement_reloads_catalogs() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let root = tempfile::tempdir().unwrap();
                let staging = tempfile::tempdir().unwrap();
                std::fs::create_dir(root.path().join("en-US")).unwrap();
                std::fs::write(root.path().join("en-US/app.ftl"), "hello = Before\n").unwrap();
                std::fs::create_dir(staging.path().join("replacement")).unwrap();
                std::fs::write(
                    staging.path().join("replacement/app.ftl"),
                    "hello = After\n",
                )
                .unwrap();
                let service = crate::install_locale_service(Locale::EN_US);
                watch_translator(&[Locale::EN_US], &[root.path().to_owned()], &[], &service)
                    .unwrap();
                std::fs::rename(root.path().join("en-US"), staging.path().join("old")).unwrap();
                std::fs::rename(
                    staging.path().join("replacement"),
                    root.path().join("en-US"),
                )
                .unwrap();
                let until = std::time::Instant::now() + Duration::from_secs(3);
                while std::time::Instant::now() < until {
                    let _ = pump_pending_reloads();
                    if tr("hello", &TranslationArgs::new()) == "After" {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("directory replacement did not reload catalogs");
            });
        });
    }

    #[test]
    fn invalid_locale_directory_keeps_prior_at_validation_and_pump() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let root = tempfile::tempdir().unwrap();
                let locale_dir = root.path().join("en-US");
                std::fs::create_dir(&locale_dir).unwrap();
                std::fs::write(locale_dir.join("app.ftl"), "hello = Prior\n").unwrap();
                let locale = Locale::EN_US;
                let service = crate::install_locale_service(locale.clone());
                let roots = [root.path().to_path_buf()];
                watch_translator(std::slice::from_ref(&locale), &roots, &[], &service).unwrap();
                std::fs::remove_dir_all(&locale_dir).unwrap();
                std::fs::write(&locale_dir, "not a directory").unwrap();
                assert!(
                    read_catalogs(std::slice::from_ref(&locale), &roots).is_none(),
                    "an invalid set is never queued"
                );
                let (tx, rx) = mpsc::channel();
                // Model a previously queued valid event whose disk state became
                // invalid before the main thread rebuilt it (TOCTOU).
                tx.send(ReloadReady).unwrap();
                register_pump(PumpEntry {
                    rx,
                    config: Arc::new(Mutex::new(WatchConfig {
                        locales: vec![locale],
                        roots: roots.to_vec(),
                    })),
                    snapshot: Arc::new(Mutex::new(Vec::new())),
                    base: &[],
                    service,
                    _watcher: None,
                });
                assert_eq!(pump_pending_reloads(), 0);
                assert_eq!(tr("hello", &TranslationArgs::new()), "Prior");
            })
        });
    }

    /// One catalog directory `<root>/en-US/app.ftl` holding `hello = <value>`.
    fn catalog_root(value: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("en-US")).unwrap();
        std::fs::write(
            root.path().join("en-US/app.ftl"),
            format!("hello = {value}\n"),
        )
        .unwrap();
        root
    }

    // Ported from main's watcher (Windows fix): a notification with the
    // catalogs' bytes unchanged publishes nothing; a real edit still does.
    #[test]
    fn an_unchanged_catalog_set_publishes_no_reload() {
        use super::*;
        let root = catalog_root("One");
        let (locales, roots) = ([Locale::EN_US], [root.path().to_owned()]);
        let previous = Mutex::new(catalog_snapshot(&locales, &roots).unwrap());
        assert!(
            read_changed_catalogs(&locales, &roots, &previous).is_none(),
            "same bytes: no reload"
        );
        std::fs::write(root.path().join("en-US/sibling.txt"), "churn").unwrap();
        assert!(
            read_changed_catalogs(&locales, &roots, &previous).is_none(),
            "sibling churn: no reload"
        );
        std::fs::write(root.path().join("en-US/app.ftl"), "hello = Two\n").unwrap();
        assert!(
            read_changed_catalogs(&locales, &roots, &previous).is_some(),
            "an edit reloads"
        );
        assert!(
            read_changed_catalogs(&locales, &roots, &previous).is_none(),
            "and publishes once"
        );
    }

    #[test]
    fn queued_reloads_rebuild_the_translator_once() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let root = catalog_root("One");
                let service = crate::install_locale_service(Locale::EN_US);
                watch_translator(&[Locale::EN_US], &[root.path().to_owned()], &[], &service)
                    .unwrap();
                // Feed the active entry from this test instead of the watcher.
                let (tx, rx) = mpsc::channel();
                PUMP_REGISTRY.with(|reg| reg.borrow_mut().last_mut().unwrap().rx = rx);
                for _ in 0..3 {
                    tx.send(ReloadReady).unwrap();
                }
                assert_eq!(
                    pump_pending_reloads(),
                    1,
                    "three queued reloads are one rebuild and one locale re-fire"
                );
                assert_eq!(pump_pending_reloads(), 0);
            });
        });
    }

    #[test]
    fn selecting_another_root_set_releases_the_previous_watch() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let a = catalog_root("A");
                let b = catalog_root("B");
                let service = crate::install_locale_service(Locale::EN_US);
                let before = __watch_pump_len_for_test();
                for root in [&a, &b, &a, &b] {
                    watch_translator(&[Locale::EN_US], &[root.path().to_owned()], &[], &service)
                        .unwrap();
                }
                assert_eq!(tr("hello", &TranslationArgs::new()), "B");
                assert_eq!(
                    __watch_pump_len_for_test(),
                    before + 1,
                    "only the active root set keeps a watch; switching releases the previous one"
                );
            });
        });
    }

    #[test]
    fn differently_spelled_roots_are_one_configuration() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use openapp_signals::{guarded_effect, SignalRuntime};
                use std::rc::Rc;
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let root = catalog_root("Same");
                std::fs::create_dir(root.path().join("sub")).unwrap();
                let service = crate::install_locale_service(Locale::EN_US);
                let before = __watch_pump_len_for_test();
                watch_translator(&[Locale::EN_US], &[root.path().to_owned()], &[], &service)
                    .unwrap();
                let fires = Rc::new(Cell::new(0));
                let seen = fires.clone();
                let signal = service.strings_locale_signal();
                let _effect = guarded_effect(move || {
                    let _ = signal.get();
                    seen.set(seen.get() + 1);
                });
                SignalRuntime::flush();
                let initial = fires.get();
                let respelled = root.path().join("sub").join("..");
                watch_translator(&[Locale::EN_US], &[respelled], &[], &service).unwrap();
                SignalRuntime::flush();
                assert_eq!(
                    fires.get(),
                    initial,
                    "`root/sub/..` is the active root: an exact repeat, no re-fire"
                );
                assert_eq!(
                    __watch_pump_len_for_test(),
                    before + 1,
                    "one watch, not two"
                );
            });
        });
    }

    /// An app that installs its own translator after watching catalogs has
    /// replaced the watched one: the watch is released, a later save never
    /// re-installs the watched catalogs over the app's translator, and watching
    /// the same configuration again activates it again.
    #[test]
    fn a_later_install_translator_supersedes_the_watch() {
        openapp_test_worker::on_main(|| {
            openapp_signals::SignalScope::new().run(|| {
                use super::*;
                use crate::{tr, TranslationArgs};
                let _cleanup = PumpCleanup(__watch_pump_len_for_test());
                let root = catalog_root("Watched");
                let service = crate::install_locale_service(Locale::EN_US);
                let before = __watch_pump_len_for_test();
                let watch = || {
                    watch_translator(&[Locale::EN_US], &[root.path().to_owned()], &[], &service)
                        .unwrap()
                };
                watch();
                assert_eq!(tr("hello", &TranslationArgs::new()), "Watched");

                const APP: &[&[(&str, &str)]] = &[&[("en-US", "hello = App\n")]];
                install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(APP)));
                let _ = pump_pending_reloads();
                assert_eq!(
                    __watch_pump_len_for_test(),
                    before,
                    "a superseded watch is released at the next drain"
                );

                std::fs::write(root.path().join("en-US/app.ftl"), "hello = Edited\n").unwrap();
                let until = std::time::Instant::now() + Duration::from_millis(1500);
                while std::time::Instant::now() < until {
                    assert_eq!(pump_pending_reloads(), 0);
                    assert_eq!(
                        tr("hello", &TranslationArgs::new()),
                        "App",
                        "a save must not re-install the watched catalogs over the app's translator"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }

                watch();
                assert_eq!(
                    tr("hello", &TranslationArgs::new()),
                    "Edited",
                    "watching the same configuration again re-activates it"
                );
            });
        });
    }
}
