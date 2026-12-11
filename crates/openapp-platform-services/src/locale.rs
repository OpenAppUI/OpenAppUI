//! OS-locale source: the [`LocaleSource`] trait, the test mock and the
//! fallback source.
//!
//! A `LocaleSource` publishes the **ordered** OS language preference list
//! (first = primary) as a `Signal<Vec<openapp_geo::Locale>>`, and the user's
//! formatting region as an independent `Signal<Option<String>>`.
//! [`crate::PlatformLocaleSource`] reads them natively on every launch host:
//!
//! - **macOS** — `NSLocale::preferredLanguages`, re-read on
//!   `NSCurrentLocaleDidChangeNotification`.
//! - **Windows** — `GetUserPreferredUILanguages`, re-read on the
//!   `WM_SETTINGCHANGE("intl")` broadcast.
//! - **Linux** — the POSIX locale environment (`LANGUAGE`, `LC_ALL`,
//!   `LC_MESSAGES`, `LANG`).
//!
//! The umbrella `WidgetApp` constructs ONE app-global source and installs ONE
//! bridge effect that pushes the list into `openapp-i18n`'s `LocaleService`
//! negotiation. Unparsable tags are skipped with a `log::warn`; an empty list
//! falls back to `vec![Locale::EN_US]`. When the OS reports no region, the
//! `LocaleService` falls back to the preferred language's region.

use openapp_geo::Locale;
use openapp_signals::Signal;

/// Abstract OS-locale source consumed by the umbrella `WidgetApp`'s
/// locale bridge.
///
/// [`locales_signal`](Self::locales_signal) is the **ordered** OS locale
/// preference list, first = primary; the bridge subscribes to it and pushes
/// the list into `openapp-i18n`'s `LocaleService` negotiation. The host
/// sources ([`crate::PlatformLocaleSource`]; see the module docs) write it on
/// the main thread; `MockLocaleSource` (test support) drives it from a test;
/// [`NoopLocaleSource`] pins it to `vec![Locale::EN_US]`.
pub trait LocaleSource {
    /// Returns the signal published by this source: the ordered OS locale
    /// preference list (first = primary). Subscribers re-run on the next
    /// `SignalRuntime::flush` after the source `Signal::set`s a new list.
    fn locales_signal(&self) -> Signal<Vec<Locale>>;

    /// Returns the signal of the user's REGION setting: the OS
    /// region formats follow, independent of the language list — a two-letter
    /// (or three-digit) region subtag, `None` when the OS reports none (the
    /// `LocaleService` then takes the first preferred language's region).
    fn region_signal(&self) -> Signal<Option<String>>;
}

// ─────────────────────────────────────────────────────────────────────
// MockLocaleSource (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`LocaleSource`] trait.
///
/// Backed by an inner `Signal<Vec<Locale>>` initialized to
/// `vec![Locale::EN_US]`. [`Self::trigger`] writes a new ordered list, firing
/// all subscribers on the next `SignalRuntime::flush()` (the canonical
/// write-now / observe-next-frame contract — mirrors [`crate::power::MockPowerService`]).
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]`. The mock is not part
/// of the public surface.
///
/// # Scope binding
///
/// `Self::new` allocates the inner `Signal<Vec<Locale>>` via `Signal::new`,
/// which auto-resolves to the currently-active `SignalScope` (or the per-thread
/// default scope when none is active) — see
/// `crates/openapp-signals/src/signal.rs` for the auto-scope rule.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockLocaleSource {
    /// Backing signal. A `Signal<T>` is an owning handle (the value lives in
    /// the signal graph), so storing it by value is the right shape — no
    /// `RefCell` indirection. `trigger` writes THIS signal and
    /// `locales_signal()` returns THIS signal, so the mock→signal seam observes
    /// the write inside a subscribed effect.
    locales: Signal<Vec<Locale>>,
    /// Backing region signal, `None` until triggered.
    region: Signal<Option<String>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockLocaleSource {
    /// Constructs a new mock seeded to `vec![Locale::EN_US]` — the same en-US
    /// default the [`NoopLocaleSource`] pins (mirrors `MockPowerService::new`'s
    /// `PowerState::Active` seed).
    ///
    /// The inner `Signal<Vec<Locale>>` is allocated via `Signal::new`, which
    /// auto-resolves to the currently-active `SignalScope` (or the per-thread
    /// default scope when none is active).
    pub fn new() -> Self {
        Self {
            locales: Signal::new(vec![Locale::EN_US]),
            region: Signal::new(None),
        }
    }

    /// Drives an OS region-setting change.
    pub fn trigger_region(&self, region: Option<String>) {
        self.region.set(region);
    }

    /// Drives an OS-locale preference change. Calls `Signal::set(locales)` on
    /// the inner signal — subscribers re-fire on the next
    /// `SignalRuntime::flush()` per the write-now / observe-next-frame contract.
    ///
    /// The ordered list is written **verbatim** (no reorder, dedup, or drop),
    /// so a subscribed effect observes the EXACT list passed here — the
    /// primary-first ordering contract C1's RFC-4647 negotiation consumes.
    pub fn trigger(&self, locales: Vec<Locale>) {
        self.locales.set(locales);
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockLocaleSource {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl LocaleSource for MockLocaleSource {
    fn region_signal(&self) -> Signal<Option<String>> {
        self.region.clone()
    }

    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.locales.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopLocaleSource (fallback for a target without a native source)
// ─────────────────────────────────────────────────────────────────────

/// Parse an OS-ordered list of BCP-47 tags into `Locale`s, skipping (and
/// logging) unparsable tags, and falling back to `[EN_US]` when nothing
/// parses — the one loop the macOS (`NSLocale.preferredLanguages`) and
/// Windows (`GetUserPreferredUILanguages`) sources share.
pub fn parse_preferred_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<Locale> {
    use std::str::FromStr;
    let mut out: Vec<Locale> = Vec::new();
    for tag in tags {
        match Locale::from_str(tag) {
            Ok(loc) => {
                if !out.contains(&loc) {
                    out.push(loc);
                }
            }
            Err(err) => {
                log::warn!("skipping unparsable OS preferred-language tag {tag:?}: {err}");
            }
        }
    }
    if out.is_empty() {
        out.push(Locale::EN_US);
    }
    out
}

/// Extract only an explicit formatting region from a valid BCP-47 locale tag.
/// Preserve two-letter/three-digit regions and return None for neutral or invalid
/// tags. Unlike preferred-language parsing, never invent an EN_US fallback.
pub fn formatting_region_from_tag(tag: &str) -> Option<String> {
    let locale = tag.parse::<Locale>().ok()?;
    let region = locale.region();
    (!region.is_empty()).then(|| region.to_owned())
}

/// Explicit fallback for hosts without a native locale preference source.
///
/// Publishes `vec![Locale::EN_US]` forever and never reports a region.
/// macOS, Windows and Linux each have a native source behind
/// [`crate::PlatformLocaleSource`]; this type backs it only on a target
/// without one.
pub struct NoopLocaleSource {
    /// Pinned-to-en-US locale list signal. Initialized once at construction;
    /// never written.
    locales: Signal<Vec<Locale>>,
    /// No region is ever reported.
    region: Signal<Option<String>>,
}

impl NoopLocaleSource {
    /// Construct a new no-op source. Initializes the inner signal to
    /// `vec![Locale::EN_US]` under the currently-active `SignalScope`.
    pub fn new() -> Self {
        Self {
            locales: Signal::new(vec![Locale::EN_US]),
            region: Signal::new(None),
        }
    }
}

impl Default for NoopLocaleSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LocaleSource for NoopLocaleSource {
    fn region_signal(&self) -> Signal<Option<String>> {
        self.region.clone()
    }

    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.locales.clone()
    }
}
