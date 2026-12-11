//! [`ScopedTheme`] — the cached resolution a `with_theme` scope installs on
//! BOTH cascade channels for its subtree.
//!
//! A scope resolves its [`ThemeSpec`] payload ONCE (at the scope widget's
//! effect) into this struct and caches it behind an `Rc`. The per-frame paint
//! bracket clones the [`Rc`] (channel 2 — `PaintCtx::app_theme`) and borrows
//! [`Self::root`] as the cascade parent (channel 1), never deep-cloning the
//! [`Theme`] (five `ButtonTheme`s × five `Style`s + sub-themes).

use std::rc::Rc;

use crate::computed::ComputedStyle;
use crate::theme::Theme;
use crate::theme_spec::ThemeSpec;
use crate::AccessibilityPreferences;

/// The cached, fully-resolved theme a `with_theme` scope re-roots its subtree
/// on — both cascade channels in one datum.
///
/// # `[AMEND-3]` No `PartialEq`
///
/// This struct deliberately does NOT derive `PartialEq`: [`ComputedStyle`] is
/// intentionally non-`PartialEq` (its `Paint` gradient / image arms are not
/// value-comparable — `computed.rs`). The scope's effect dedups on the
/// [`ThemeSpec`] payload (which IS `PartialEq`), NEVER on a resolved
/// `ScopedTheme`, so no `ScopedTheme` equality is ever needed.
///
/// # `[AMEND-4]` `theme` is `Rc<Theme>`
///
/// [`Self::theme`] is `Rc<Theme>`, not an owned `Theme`: the per-frame paint
/// bracket clones the `Rc` into `PaintCtx::app_theme` (a refcount bump), never
/// a deep `Theme` clone.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ScopedTheme {
    /// The fully-resolved scoped [`Theme`] (buttons derived), shared behind an
    /// [`Rc`] so the paint bracket clones only the refcount (channel 2 —
    /// `PaintCtx::app_theme`).
    pub theme: Rc<Theme>,
    /// The cascade-root [`ComputedStyle`] for the scope
    /// ([`ComputedStyle::from_theme`], UNSCALED — the same shape as the window
    /// root). Owned (only ever borrowed as the cascade parent — channel 1).
    pub root: ComputedStyle,
}

impl ScopedTheme {
    /// A scope from an already-resolved theme and its cascade root. Scopes
    /// build theirs through [`Self::resolve`]; this spelling is for a caller
    /// (a test, a fixture) that holds both parts already.
    pub fn new(theme: Rc<Theme>, root: ComputedStyle) -> Self {
        Self { theme, root }
    }

    /// Resolve a [`ThemeSpec`] into a cached [`ScopedTheme`] — the SOLE
    /// construction path a scope's effect calls.
    ///
    /// Runs the SOLE p57 resolver ([`ThemeSpec::resolve`]) once, adapts the
    /// result to the accessibility `prefs` EXACTLY like the window root does
    /// (`Theme::adapted_for_accessibility` — increase-contrast,
    /// reduce-transparency; the identity when both are off), then builds the
    /// cascade root via [`ComputedStyle::from_theme`] over the adapted theme,
    /// and caches the theme behind an [`Rc`] ([AMEND-4]). `prefs` is explicit
    /// so no caller can forget the adaptation: a scope's resolve effect passes
    /// the process-global [`AccessibilityPreferences::signal`] value it
    /// subscribes to.
    pub fn resolve(spec: ThemeSpec, prefs: &AccessibilityPreferences) -> Self {
        let theme = spec.resolve().adapted_for_accessibility(prefs);
        let root = ComputedStyle::from_theme(&theme);
        Self {
            theme: Rc::new(theme),
            root,
        }
    }
}
