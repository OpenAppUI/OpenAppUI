//! App dictionary overrides and the same platform-owned provider types.
use openapp_geo::Locale;
pub use openapp_platform_services::spellcheck::*;

/// OPTIONAL app-override persistence for "Add to Dictionary" / "Ignore".
///
/// **No required default impl ships.** The macOS default routes Add → `learnWord:`
/// and Ignore → `ignoreWord:inSpellDocumentWithTag:` on `NSSpellChecker`
/// (system-wide persistence, no storage code) — the actual routing call sites
/// live in the platform-services spell-check backend. Apps implement this trait ONLY
/// to override that OS delegate with their own storage (JSON / SQLite /
/// sync-cloud); the framework never requires it.
///
/// User-implementable: required `add`, `ignore_in_session`, `contains`, `ignored_in_session`; every other item has a default.
pub trait SpellCheckStore: 'static {
    /// Optional live dictionary epoch. A change invalidates outstanding spelling
    /// and correction-menu receipts, without editing document text. Apps own
    /// persistence and publish an epoch after reload/removal/acceptance changes.
    fn revision_signal(&self) -> Option<openapp_signals::ReadSignal<u64>> {
        None
    }

    /// Persist `word` (at `locale`) as a permanently-correct dictionary entry
    /// ("Add to Dictionary"). Survives across launches.
    fn add(&mut self, word: &str, locale: &Locale);

    /// Mark `word` (at `locale`) correct for the current session only ("Ignore").
    /// Not persisted across launches.
    fn ignore_in_session(&mut self, word: &str, locale: &Locale);

    /// Whether `word` (at `locale`) is a permanently-added dictionary entry.
    fn contains(&self, word: &str, locale: &Locale) -> bool;

    /// Whether `word` (at `locale`) is ignored for the current session.
    fn ignored_in_session(&self, word: &str, locale: &Locale) -> bool;
}
