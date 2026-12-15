//! [`LocaleService`] — the signal-driven active-locale holder.
//!
//! The service is a concrete struct, not a trait (`Translator`
//! remains the swap-seam trait). It
//! owns the application's active [`Locale`] as an `openapp_signals::Signal`, plus
//! the set of available locales and an injectable OS-preferred provider.
//! A switch flows through the production signal graph:
//!
//! ```text
//! set_locale(AR)
//!   → geo's strict FromStr already validated the tag syntactically
//!     (geo is the single syntactic validator; i18n accepts any value
//!     geo produced, including extension/privateuse locales)
//!   → equality gate vs strings.peek()  (skip Signal::set if unchanged)
//!   → self.strings.set(AR)             (openapp_signals::Signal::set — queues)
//! SignalRuntime::flush()
//!   → subscribed effects re-run, read strings == AR
//!   → derived layout_direction() recomputes AR → Rtl (data-free unic-langid)
//! ```
//!
//! [`strings_locale`](LocaleService::strings_locale_signal) and
//! [`layout_direction`](LocaleService::layout_direction_signal) return the live signal
//! handles a UI subscribes to; [`set_locale`](LocaleService::set_locale) is the
//! switch entry point. The whole API is **main-thread by construction**
//! (`Signal::set`/`flush` assert main-thread); the service makes no `Send`/`Sync`
//! claim.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Locale};
use openapp_signals::{derived, ReadSignal, Signal};
use unic_langid::{CharacterDirection, LanguageIdentifier};

thread_local! {
    /// The process-global active-locale signal handle, published by
    /// [`install_locale_service`] / [`install_locale_service_with_available`] so
    /// a deeply-nested consumer (e.g. an `openapp-widgets` paint body) can
    /// subscribe to the active locale WITHOUT threading an `Rc<LocaleService>`
    /// handle down through every widget. `Signal<Locale>` is an owning handle
    /// under the v2 token model, so a `RefCell` holds the co-owning clone that
    /// keeps the cell alive.
    ///
    /// `thread_local!`, not a `static OnceLock`: the signals runtime is
    /// main-thread-pinned (every `Signal` read asserts the owning thread), so the
    /// handle is only meaningful on the install thread — exactly where every
    /// production paint/effect runs. REPLACEABLE on re-install (the last installed
    /// service wins), mirroring the `install_translator` slot.
    static STRINGS_LOCALE_SIGNAL: RefCell<Option<Signal<Locale>>> =
        const { RefCell::new(None) };
    /// The process-global FORMAT-locale signal, published beside
    /// the strings locale by the same install / publish seams.
    static FORMAT_LOCALE_SIGNAL: RefCell<Option<ReadSignal<Locale>>> =
        const { RefCell::new(None) };
}

/// **Test-support — clear the process-global active-locale signal slot.**
///
/// Restores [`strings_locale_signal`] to `None` so a subsequent test on the same
/// (worker) thread does not read a handle whose owning `SignalScope` was already
/// dropped (`openapp-signals` panics on `Signal::get` over a dropped scope). The
/// production runtime never drops the app-global `LocaleService`, so this reset
/// is a TEST harness affordance only (the house `*_for_test_support` /
/// `__test_support_reset` precedent). No-op when no service is installed.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn __reset_current_locale_signal_for_test() {
    STRINGS_LOCALE_SIGNAL.with(|slot| *slot.borrow_mut() = None);
    FORMAT_LOCALE_SIGNAL.with(|slot| *slot.borrow_mut() = None);
}

/// Test-support writer for the installed strings cell, without flushing.
/// Preserves a queued producer change for fixtures that drive the live redraw
/// gate. Production language switches use [`LocaleService::set_locale`].
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn set_strings_locale_for_test(locale: Locale) {
    STRINGS_LOCALE_SIGNAL.with(|slot| {
        slot.borrow()
            .as_ref()
            .expect("a locale service is installed")
            .set(locale);
    });
}

/// The process-global active-locale [`Signal`], or `None` if no
/// [`LocaleService`] has been installed yet.
///
/// This is the **subscription hook** locale-reactive consumers read INSIDE their
/// reactive scope (a `derived`, an `effect`, or a widget `paint` body): reading
/// the returned signal with [`Signal::get`] records a dependency on the active
/// locale, so a [`LocaleService::set_locale`] switch (`Signal::set` → flush)
/// re-runs that consumer / marks its paint dirty. The resolution itself still
/// flows through the installed [`Translator`](crate::Translator) — the locale
/// signal supplies the *reactivity*, the translator supplies the *strings*. The
/// two are coordinated by the umbrella locale bridge / C9 hot-reload, which
/// re-installs the translator AND re-fires this signal on a switch.
///
/// Returns the SAME handle [`LocaleService::strings_locale_signal`] returns (they are
/// the identical slotmap key). `None` before any install; the consumer then
/// falls back to a non-reactive (en-US-default) resolution, which is the correct
/// degraded behavior when i18n is not wired.
///
/// **The STRINGS locale.** Read by what speaks the app's
/// language — the translator, `tr!` reactivity, the spell-check language, the
/// layout direction. A FORMATTER never reads it: numbers, dates and times read
/// [`format_locale_signal`].
#[cfg_attr(not(debug_assertions), inline)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn strings_locale_signal() -> Option<ReadSignal<Locale>> {
    // Read-only (card `w7-18a`): the language switches through
    // `LocaleService::set_locale`, never through this global handle.
    STRINGS_LOCALE_SIGNAL.with(|slot| slot.borrow().as_ref().map(Signal::read_only))
}

/// The process-global **FORMAT locale**: the
/// strings locale's language, script and Unicode extensions with the USER's
/// region ([`format_locale_for`]); the strings locale itself while no region is
/// known. Read by every formatter (numbers, dates, the numbers inside
/// translated strings). Derived — it has no setter; `None` before any install.
#[cfg_attr(not(debug_assertions), inline)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn format_locale_signal() -> Option<ReadSignal<Locale>> {
    FORMAT_LOCALE_SIGNAL.with(|slot| slot.borrow().clone())
}

/// English's own region (World English): the region CLDR's likely
/// subtags give English — `en` IS en-US, so the blob has no entry of its own for
/// en-US. One constant for the one language this rule covers (production
/// does not deserialize likely subtags); kept honest against the data by
/// openapp-i18n misc_4 `englishs_own_region_in_the_data_is_the_rules`.
const ENGLISH_OWN_REGION: &str = "US";

/// World English's region subtag: `en-001`.
const WORLD_ENGLISH_REGION: &str = "001";

/// **The one place a language and a region are paired**: the
/// format locale for a strings locale and the user's region. The strings
/// locale's language and script are kept, its region is replaced by `region`,
/// and everything after the region (variants, `-u-…` extensions such as
/// `-u-nu-latn`) is kept. `None` → the strings locale unchanged.
///
/// **World English** (the owner's ruling, English only): for an English strings
/// locale and a region that is not English's own, where the DATA has no English
/// pair (no exact blob entry — en-EG, en-SA), the region is `001`: World English
/// rather than `en`'s U.S. conventions. A pair the data has (en-CH, en-GB, the
/// U.S. territories) keeps its own formats.
pub fn format_locale_for(strings: &Locale, region: Option<&str>) -> Locale {
    let Some(region) = region else {
        return strings.clone();
    };
    if strings.language() == "en" && !region.eq_ignore_ascii_case(ENGLISH_OWN_REGION) {
        let has_pair = format!("en-{region}")
            .parse::<Locale>()
            .is_ok_and(|pair| crate::format::fallback::has_exact_entry(&pair));
        if !has_pair {
            return with_region(strings, WORLD_ENGLISH_REGION);
        }
    }
    with_region(strings, region)
}

/// `strings` with its region replaced by `region` (language, script, variants
/// and extensions kept).
fn with_region(strings: &Locale, region: &str) -> Locale {
    let tag = strings.as_bcp47();
    // The language(-script) prefix, then whatever followed the region (or, with
    // no region, whatever followed the prefix).
    let mut prefix = strings.language().to_owned();
    if !strings.script().is_empty() {
        prefix.push('-');
        prefix.push_str(strings.script());
    }
    let rest_start = if strings.region().is_empty() {
        prefix.len()
    } else {
        let at = tag[prefix.len()..]
            .find(strings.region())
            .map(|i| i + prefix.len())
            .unwrap_or(prefix.len());
        at + strings.region().len()
    };
    let rest = tag.get(rest_start..).unwrap_or("");
    format!("{prefix}-{region}{rest}")
        .parse()
        .unwrap_or_else(|_| strings.clone())
}

/// A region subtag as the format locale takes it: two ASCII letters (upper-
/// cased) or three digits; anything else is no region.
fn region_subtag(region: &str) -> Option<String> {
    let r = region.trim();
    let ok = (r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()))
        || (r.len() == 3 && r.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| r.to_ascii_uppercase())
}

/// A `Vec<Locale>` provider for the OS-preferred locale list.
///
/// Injected at install time so the platform bridge can wire the macOS
/// `NSLocale` observer WITHOUT adding a trait. The default provider
/// (used when none is supplied) yields an empty list.
type OsPreferredProvider = Box<dyn Fn() -> Vec<Locale>>;

/// The signal-driven active-locale service.
///
/// Holds the active [`Locale`] in a `Signal<Locale>` so a locale switch
/// propagates through the reactive graph (re-running subscribed effects and the
/// derived [`layout_direction`](LocaleService::layout_direction_signal) signal on the
/// next [`SignalRuntime::flush`](openapp_signals::SignalRuntime::flush)).
///
/// Constructed by [`LocaleService::new`] (not published) or
/// [`install_locale_service`] (published as the process-global locale).
/// Main-thread by construction.
pub struct LocaleService {
    /// The STRINGS locale — the negotiated active locale (CRATES.md:3065).
    strings: Signal<Locale>,
    /// The user's region for formats: the OS region setting when
    /// the platform bridge reports one ([`set_system_region`](Self::set_system_region)),
    /// else the region of the first OS-preferred language. Its producers are
    /// those two intakes only.
    region: Signal<Option<String>>,
    /// The OS region setting, as the bridge last reported it.
    os_region: Rc<RefCell<Option<String>>>,
    /// The FORMAT locale, derived from `strings` + `region` ([`format_locale_for`]).
    format: ReadSignal<Locale>,
    /// The derived reading direction off `strings`, created once at install time
    /// so [`layout_direction`](LocaleService::layout_direction_signal) returns a stable
    /// handle (memoized on a total equality, so it only notifies on an actual flip).
    layout_direction: ReadSignal<LayoutDirection>,
    /// The set of locales the application ships translations for (CRATES.md:3066)
    /// — the negotiation form of the installed catalogs
    /// ([`negotiation_locales`](crate::negotiation_locales)). Shared by every
    /// clone of the handle, so [`set_available`](LocaleService::set_available)
    /// reaches them all.
    available: Rc<RefCell<Vec<Locale>>>,
    /// The last OS preference list [`set_system_preferences`] received, kept so a
    /// catalog change ([`set_available`](LocaleService::set_available))
    /// re-negotiates against it. `None` until the first intake. Shared by every
    /// clone.
    ///
    /// [`set_system_preferences`]: LocaleService::set_system_preferences
    system_preferences: Rc<RefCell<Option<Vec<Locale>>>>,
    /// The injectable OS-preferred locale source.
    os_preferred: OsPreferredProvider,
}

impl LocaleService {
    /// Construct a [`LocaleService`] seeded with `initial`, WITHOUT publishing
    /// it.
    ///
    /// Builds the same service [`install_locale_service`] builds (the
    /// active-locale `Signal`, the derived `layout_direction` and format locale
    /// off it, the `available` set seeded with the seed, the empty OS-preferred
    /// provider) and leaves the process-global [`strings_locale_signal`] /
    /// [`format_locale_signal`] slots alone, so constructing a service to
    /// inspect it, or to install a moment later, never replaces the one the app
    /// runs on. Publishing is the install seam's job
    /// ([`publish_locale_service`]; the umbrella's `install_locale_service`).
    ///
    /// Must run on the main thread (the signals runtime is main-thread-pinned).
    /// The service's signals belong to the active signal scope (the default
    /// scope at top level), so build it once per app, not inside a
    /// short-lived scope.
    #[inline]
    pub fn new(initial: Locale) -> LocaleService {
        build_locale_service(initial.clone(), vec![initial])
    }

    /// The live STRINGS-locale signal: the negotiated active
    /// locale the translator, `tr!` reactivity and the layout direction follow.
    /// Reading it inside an `effect` / `derived` registers the dependency; a
    /// [`set_locale`](Self::set_locale) switch re-runs those subscribers on the
    /// next flush. Formatters read [`format_locale_signal`].
    #[inline]
    pub fn strings_locale_signal(&self) -> ReadSignal<Locale> {
        self.strings.read_only()
    }

    /// Write the strings locale cell — crate-internal: the hot-reload
    /// pump re-fires it with the value it already holds after a translator
    /// swap (`Signal::set` always notifies), so every `tr` subscriber re-runs.
    /// An app switches language through [`Self::set_locale`].
    #[cfg(feature = "hot-reload")]
    pub(crate) fn set_strings_locale(&self, locale: Locale) {
        self.strings.set(locale);
    }

    /// **Test-support writer** for the strings locale cell —
    /// stands in for the hot-reload pump's re-fire after a translator swap.
    /// Unlike [`Self::set_locale`] it is not equality-gated: writing the held
    /// value re-runs every `tr` subscriber.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_strings_locale_for_test(&self, locale: Locale) {
        self.strings.set(locale);
    }

    /// **The OS region intake**: the platform bridge's report of
    /// the user's region setting (macOS: `NSLocale.autoupdatingCurrentLocale.countryCode`),
    /// or `None` when the OS reports none — then the region of the first
    /// OS-preferred language stands in. Equality-gated.
    // AP#11-DEFERRED: consumed by the umbrella `openapp::WidgetApp` locale bridge (crates/openapp/src/widget_app.rs, the root_effect forwarding `region_signal()`) and its headless seam `set_headless_system_region` (card w5-87) — the umbrella crate sits outside this audit's `openapp-*` reference scope, so the live caller is invisible to the scan.
    pub fn set_system_region(&self, region: Option<&str>) {
        *self.os_region.borrow_mut() = region.and_then(region_subtag);
        self.refresh_region();
    }

    /// Recompute the region input: the OS region setting, else the first
    /// preferred language's region.
    fn refresh_region(&self) {
        let from_language = self
            .system_preferences
            .borrow()
            .as_ref()
            .and_then(|prefs| prefs.first())
            .and_then(|first| region_subtag(first.region()));
        let next = self.os_region.borrow().clone().or(from_language);
        if self.region.peek() != next {
            self.region.set(next);
        }
    }

    /// The derived reading-direction signal off [`strings_locale`](Self::strings_locale_signal).
    ///
    /// Recomputes whenever `strings` changes; memoized on a total equality so it only
    /// notifies downstream subscribers when the direction actually flips. Maps a
    /// locale to [`LayoutDirection::Ltr`] / [`LayoutDirection::Rtl`] via the
    /// data-free `unic-langid` `character_direction()` derivation; never
    /// yields [`LayoutDirection::Auto`] (that variant is resolved upstream at the
    /// App layer.
    #[inline]
    pub fn layout_direction_signal(&self) -> ReadSignal<LayoutDirection> {
        self.layout_direction.clone()
    }

    /// The set of locales the application ships translations for.
    #[inline]
    pub fn available(&self) -> Vec<Locale> {
        self.available.borrow().clone()
    }

    /// **Replace the negotiation set** — the installed catalogs changed
    /// (`openapp::WidgetApp::translations` declares the app's).
    ///
    /// Pass the negotiation form of the catalog table
    /// ([`negotiation_locales`](crate::negotiation_locales)), never a hand-written
    /// list. When an OS preference list has already arrived
    /// ([`set_system_preferences`](Self::set_system_preferences)), it is
    /// re-negotiated against the new set. The active-locale signal is then
    /// notified UNCONDITIONALLY — a catalog change changes the strings behind the
    /// active locale even when the winner is the same locale, and every
    /// locale-derived label re-resolves on that notification (the C9 hot-reload
    /// precedent: re-install the translator, re-fire the locale signal). The
    /// switch is completed with a flush, like [`set_locale`](Self::set_locale).
    pub fn set_available(&self, available: Vec<Locale>) {
        *self.available.borrow_mut() = available;
        let prefs = self.system_preferences.borrow().clone();
        let next = match prefs {
            Some(prefs) => {
                crate::negotiation::served_preference(&prefs, &self.available.borrow(), None)
            }
            None => self.strings.peek(),
        };
        self.strings.set(next);
        openapp_signals::SignalRuntime::flush();
    }

    /// The OS-preferred locale list, via the injected provider (C7 hook).
    #[inline]
    pub fn os_preferred(&self) -> Vec<Locale> {
        (self.os_preferred)()
    }

    /// **C7 intake — re-negotiate an OS preference list.**
    ///
    /// The umbrella `WidgetApp`'s locale bridge effect calls this with the
    /// ordered OS preference list (`PlatformLocaleSource::locales_signal()`'s
    /// payload, first = primary). It re-runs RFC-4647 negotiation against the
    /// service's [`available`](Self::available) set and writes the SERVED
    /// preference ([`served_preference`](crate::negotiation::served_preference):
    /// the user's tag that won, region and extensions kept — `de-AT`, not the
    /// available `de`) onto the active-locale [`strings_locale`](Self::strings_locale_signal) signal
    /// — driving the same reactive graph a [`set_locale`](Self::set_locale)
    /// switch does. Formatting reads the region; strings reach the catalog
    /// through the translator ([`catalog_for`](crate::catalog_for)).
    ///
    /// This is the **push** channel (an externally-observed list that must
    /// trigger re-negotiation NOW), distinct from the
    /// [`os_preferred`](Self::os_preferred) injectable *pull* provider (a source
    /// the service reads to seed/refresh). The two coexist: this method is
    /// additive over the base surface and does not touch
    /// [`set_locale`](Self::set_locale) / [`strings_locale`](Self::strings_locale_signal) /
    /// [`layout_direction`](Self::layout_direction_signal).
    ///
    /// **Equality-gated** on the negotiated winner against `strings.peek()`
    /// (matching the [`set_locale`](Self::set_locale) gate): `Signal::set` does
    /// not memoize, so a no-op re-negotiation must NOT spuriously re-fire
    /// active-locale subscribers — the gate lives here in the intake.
    ///
    /// Passing an empty slice negotiates the rule-5 `en-US` fallback (no app
    /// default is configured at this seam); the equality gate then leaves
    /// `strings` unchanged unless it was already non-`en-US`.
    pub fn set_system_preferences(&self, prefs: &[Locale]) {
        // Remember the list: a later catalog change re-negotiates against it.
        *self.system_preferences.borrow_mut() = Some(prefs.to_vec());
        // Re-negotiate the OS preference list against the available catalog and
        // activate the SERVED preference — the user's own tag, region included
        // (card `w5-85`: formatting follows the active locale, so the region
        // must survive; the translator reaches the catalog through
        // `catalog_for`). No app default at this seam (rule-4 is skipped): the
        // rule-5 `en-US` final fallback is the umbrella default.
        let winner = crate::negotiation::served_preference(prefs, &self.available.borrow(), None);
        // Equality gate (no spurious re-fire). `Signal::set` does NOT memoize.
        if self.strings.peek() != winner {
            self.strings.set(winner);
        }
        // The first preferred language's region stands in for an unreported
        // OS region (card `w5-87`).
        self.refresh_region();
    }

    /// Switch the active locale.
    ///
    /// 1. **Syntactic validation already happened in geo**: the
    ///    incoming `loc` is an `openapp_geo::Locale`, which can only exist by
    ///    passing geo's strict `FromStr` (or degrading to `EN_US` via
    ///    `from_bcp47`). geo is the single syntactic validator and ACCEPTS
    ///    extension/privateuse locales (a `-u-` calendar tag, a `-x-` privateuse
    ///    tag) — those are valid BCP-47 and arrive from real
    ///    `NSLocale.preferredLanguages`. `set_locale` therefore accepts ANY
    ///    `Locale` value verbatim; it does NOT re-reject via a stricter
    ///    `unic_langid::LanguageIdentifier` re-parse (which rejects every
    ///    extension/privateuse tag and would SILENTLY DROP a valid locale).
    /// 2. **Equality-gates**: if the (canonical) incoming locale equals the value
    ///    `strings` already holds, returns WITHOUT calling `Signal::set`
    ///    (`Signal::set` does not memoize on equality — only `derived` does —
    ///    so the gate must live here to avoid a spurious subscriber re-fire).
    /// 3. Otherwise `self.strings.set(loc)` writes the invalidation and the
    ///    switch is **completed synchronously** with a
    ///    [`SignalRuntime::flush`](openapp_signals::SignalRuntime::flush) — so
    ///    subscribed effects (and the derived `layout_direction()`) re-run before
    ///    `set_locale` returns. `set_locale` is the application's locale-switch
    ///    ENTRY POINT (the umbrella-surface `LocaleService::set_locale` a host app
    ///    invokes), so it owns the flush that makes the switch observable: a
    ///    caller writes `service.set_locale(loc)` and the locale signal HAS fired
    ///    by the time control returns. (Callers that batch additional signal
    ///    writes around the switch may still call `flush()` again — flushing an
    ///    empty queue is a no-op; the established `set_locale(loc); flush();`
    ///    call sites stay correct, the trailing flush is redundant.) The
    ///    equality gate in step 2 still guards against a spurious re-fire on a
    ///    same-locale set (no write ⇒ the flush has nothing queued for this
    ///    signal).
    pub fn set_locale(&self, loc: Locale) {
        // Step 1 — no re-validation. `loc` is an `openapp_geo::Locale`, so geo's
        // strict `FromStr` already validated it syntactically (D-C1-2 seam (b):
        // geo is the single syntactic validator). i18n accepts every value geo
        // can produce, INCLUDING extension/privateuse locales — a stricter
        // `unic_langid::LanguageIdentifier` re-parse here would reject every
        // `-u-`/`-t-`/`-x-` tag and silently drop a valid locale.

        // Step 2 — equality gate (no spurious re-fire). `Signal::set` does NOT
        // memoize, so compare against the held value first.
        if self.strings.peek() == loc {
            return;
        }

        // Step 3 — drive the production signal path, then COMPLETE the switch
        // synchronously. `Signal::set` writes the invalidation; the immediately
        // following `flush()` re-runs subscribed effects + recomputes the derived
        // `layout_direction()`, so the switch is observable by the time
        // `set_locale` returns (the locale-switch entry point owns the flush).
        self.strings.set(loc);
        openapp_signals::SignalRuntime::flush();
    }
}

/// Map a [`Locale`] to its base reading direction, data-free, via the
/// `unic-langid` `character_direction()` derivation.
///
/// `character_direction()` is table-only (no CLDR blob, no `icu_locale`
/// `LocaleDirectionality` — which would need the Q2 data and invert the C1→C5
/// dependency). It returns `RTL` for RTL scripts/languages (e.g. Arabic,
/// Hebrew), `LTR` otherwise. We collapse `TTB`/`LTR` to [`LayoutDirection::Ltr`]
/// (the framework lays out horizontally; vertical scripts resolve LTR at this
/// layer) and `RTL` to [`LayoutDirection::Rtl`]. [`LayoutDirection::Auto`] is
/// never produced here — it is resolved upstream at the App layer.
///
/// The direction is derived from the **language-identifier prefix** (seam (b):
/// the same extension-strip the bridge uses), so an RTL extension/privateuse
/// locale (`ar-u-ca-islamic`) resolves to `Rtl` — `unic_langid::LanguageIdentifier`
/// rejects the raw extension tag, so parsing the raw tag would wrongly fall to
/// `Ltr`. The parse-`Err` arm is the conservative `Ltr` fallback for a tag whose
/// prefix STILL does not parse (extlang / grandfathered / 4-char primary) — geo
/// accepts those, so the arm is reachable but rare.
fn direction_for(loc: &Locale) -> LayoutDirection {
    // Strip any -u-/-t-/-x- extension section: `LanguageIdentifier` rejects it,
    // and the direction is a property of the language/script anyway.
    let prefix = crate::bridge::language_identifier_prefix(loc.as_bcp47());
    let langid: LanguageIdentifier = match prefix.parse() {
        Ok(li) => li,
        Err(_) => return LayoutDirection::Ltr,
    };
    match langid.character_direction() {
        CharacterDirection::RTL => LayoutDirection::Rtl,
        CharacterDirection::LTR | CharacterDirection::TTB => LayoutDirection::Ltr,
    }
}

/// Install a [`LocaleService`] seeded with `initial`.
///
/// Allocates the active-locale `Signal` and the derived `layout_direction`
/// signal off it (so the direction handle is stable and recomputes on every
/// switch). Per CRATES.md:3070. The `available` list is seeded with the initial
/// locale and the OS-preferred provider defaults to an empty list (both extended
/// by C7 wiring).
///
/// Must run on the main thread inside a signals scope (the signals runtime is
/// main-thread-pinned).
pub fn install_locale_service(initial: Locale) -> LocaleService {
    install_locale_service_with_available(initial.clone(), vec![initial])
}

/// Install a [`LocaleService`] seeded with `initial` and an explicit set of
/// `available` (negotiation-candidate) locales.
///
/// The `available` set is the catalog
/// [`set_system_preferences`](LocaleService::set_system_preferences) (and
/// [`negotiate`](crate::negotiation::negotiate)) lookup against — the C7 umbrella
/// bridge seeds it
/// with the application's shipped bare-language catalog (R16) so an OS
/// preference list resolves to a shipped locale rather than only the seed. This
/// is the additive constructor the umbrella drives; [`install_locale_service`]
/// remains the one-arg "seed = sole available" convenience for callers that ship
/// a single locale.
///
/// `available` must be non-empty (it always at least contains the seed in
/// practice); negotiation's rule-5 `en-US` final fallback covers a degenerate
/// empty list regardless.
///
/// Must run on the main thread inside a signals scope (the signals runtime is
/// main-thread-pinned).
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_locale_service_with_available(
    initial: Locale,
    available: Vec<Locale>,
) -> LocaleService {
    let service = build_locale_service(initial, available);
    // Publish the active-locale handle into the process-global subscription slot
    // so locale-reactive consumers (widget paint bodies) can subscribe WITHOUT a
    // threaded `Rc<LocaleService>` handle. REPLACEABLE on re-install.
    publish_locale_service(&service);
    service
}

/// Build a [`LocaleService`] without publishing it — the one body behind
/// [`LocaleService::new`] and the `install_*` constructors.
fn build_locale_service(initial: Locale, available: Vec<Locale>) -> LocaleService {
    let strings = Signal::new(initial);
    // The derived direction reads `strings` (subscribing itself) and maps it to
    // a LayoutDirection. It re-runs on every `strings` change and memoizes, so it
    // only notifies downstream when the direction actually flips.
    //
    // Plain `derived`: `LayoutDirection` is a fieldless `Eq` enum declared
    // `ReflexiveEq` in `openapp-geo` alongside the type itself, so `==` is
    // already the TOTAL equality `derived`'s `MemoEq` bound asks for (finding
    // P1). No explicit comparison needed.
    let layout_direction = derived({
        let strings = strings.clone();
        move || {
            let loc = strings.get();
            direction_for(&loc)
        }
    });
    // The FORMAT locale (card `w5-87`): derived from the strings locale and the
    // region input, never set directly. `Locale` is a total-`Eq` value, so the
    // derived memoizes and notifies only on an actual change.
    let region: Signal<Option<String>> = Signal::new(None);
    let format = derived({
        let (strings, region) = (strings.clone(), region.clone());
        move || format_locale_for(&strings.get(), region.get().as_deref())
    });
    LocaleService {
        strings,
        region,
        os_region: Rc::new(RefCell::new(None)),
        format,
        layout_direction,
        available: Rc::new(RefCell::new(available)),
        system_preferences: Rc::new(RefCell::new(None)),
        os_preferred: Box::new(Vec::new),
    }
}

/// Publish an already-constructed `service`'s active-locale signal into the
/// process-global [`strings_locale_signal`] slot.
///
/// The "install this service value as the process-global locale source" seam:
/// [`LocaleService::new`] builds a service without publishing it, and the
/// umbrella `install_locale_service(service)` hands that value here to make ITS
/// `strings` the global handle.
/// REPLACEABLE — the last published service wins, mirroring the
/// [`install_translator`](crate::install_translator) slot. The slot records a
/// co-owning `.clone()` of `service.strings`, sharing the same cell without
/// moving the service's reactive state.
///
/// Must run on the main thread (the slot is `thread_local!` and the published
/// `Signal` is main-thread-affine).
#[cfg_attr(not(debug_assertions), inline)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn publish_locale_service(service: &LocaleService) {
    STRINGS_LOCALE_SIGNAL.with(|slot| *slot.borrow_mut() = Some(service.strings.clone()));
    FORMAT_LOCALE_SIGNAL.with(|slot| *slot.borrow_mut() = Some(service.format.clone()));
}

/// **What the thread's published locale slots held at one moment**: the
/// handles [`publish_locale_service`] replaces. Returned by
/// [`PublishedLocale::current`]; an owner that publishes a service for its own
/// lifetime (an application) captures it first and hands it back with
/// [`PublishedLocale::restore_over`] when it ends, so whatever was published
/// before it is published again.
#[doc(hidden)]
pub struct PublishedLocale {
    strings: Option<Signal<Locale>>,
    format: Option<ReadSignal<Locale>>,
}

impl PublishedLocale {
    /// The handles published on this thread now (none before any install).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn current() -> Self {
        Self {
            strings: STRINGS_LOCALE_SIGNAL.with(|slot| slot.borrow().clone()),
            format: FORMAT_LOCALE_SIGNAL.with(|slot| slot.borrow().clone()),
        }
    }

    /// The handles `service` publishes.
    pub fn of(service: &LocaleService) -> Self {
        Self {
            strings: Some(service.strings.clone()),
            format: Some(service.format.clone()),
        }
    }

    /// Publish these handles again if `service` is still the published one,
    /// and say whether it was. A service published after `service` stays: the
    /// last publication wins.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn restore_over(self, service: &LocaleService) -> bool {
        let still_published = STRINGS_LOCALE_SIGNAL.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|published| published.id() == service.strings.id())
        });
        if still_published {
            // The replaced handles leave the slots before they drop: a drop
            // may re-enter the signal graph.
            let strings = STRINGS_LOCALE_SIGNAL.with(|slot| slot.replace(self.strings));
            let format = FORMAT_LOCALE_SIGNAL.with(|slot| slot.replace(self.format));
            drop((strings, format));
        }
        still_published
    }
}

impl Clone for LocaleService {
    /// Clone the service handle.
    ///
    /// The reactive state — the `strings` active-locale `Signal` and the derived
    /// `layout_direction` `Signal` — are cloned as co-owning handles, so the
    /// clone shares the SAME underlying signal cells (a `set_locale` on either
    /// handle fires every
    /// subscriber of the shared `strings`). The `available` set and the remembered
    /// OS preference list are shared too (a `set_available` on either handle
    /// reaches both);
    /// the injectable C7 `os_preferred` provider — a non-`Clone` boxed closure —
    /// is re-defaulted to the empty provider (a clone is a reactive HANDLE share,
    /// not a deep copy of the injected OS-preference source; no production path
    /// relies on the provider surviving a clone).
    fn clone(&self) -> Self {
        LocaleService {
            strings: self.strings.clone(),
            region: self.region.clone(),
            os_region: Rc::clone(&self.os_region),
            format: self.format.clone(),
            layout_direction: self.layout_direction.clone(),
            available: Rc::clone(&self.available),
            system_preferences: Rc::clone(&self.system_preferences),
            os_preferred: Box::new(Vec::new),
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> std::result::Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_i18n::locale_service::signals",
        Affinity::OwnerThread,
        &[
            "openapp_i18n::locale_service::STRINGS_LOCALE_SIGNAL",
            "openapp_i18n::locale_service::FORMAT_LOCALE_SIGNAL",
        ],
        __reset_current_locale_signal_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_locale_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        let strings = openapp_signals::Signal::new(Locale::default());
        STRINGS_LOCALE_SIGNAL.with(|c| *c.borrow_mut() = Some(strings.clone()));
        FORMAT_LOCALE_SIGNAL.with(|c| *c.borrow_mut() = Some(strings.read_only()));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .unwrap();
        assert!(STRINGS_LOCALE_SIGNAL.with(|c| c.borrow().is_none()));
        assert!(FORMAT_LOCALE_SIGNAL.with(|c| c.borrow().is_none()));
    });
}
