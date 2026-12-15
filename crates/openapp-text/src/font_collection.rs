//! Multi-script font collection for the text shaper.
//!
//! A [`FontCollection`] carries three kinds of font policy, and the shaper
//! reads all three once the collection is handed to an engine
//! ([`crate::TextLayoutEngine::with_font_collection`]) or installed app-wide
//! ([`crate::install_font_collection`]):
//!
//! - **App-bundled faces** ([`FontCollection::register_font`]): installed on
//!   the shaper's asset font manager, so naming the family in
//!   [`crate::TextStyle::font_family`] shapes against the registered face.
//! - **Family aliases** ([`FontCollection::set_family_alias`]): a requested
//!   family that is not present shapes against its alias target.
//! - **Codepoint-range fallback chains** ([`FontCollection::set_fallback_chain`],
//!   the catch-all [`FontCollection::set_default_fallback`], the platform
//!   tables [`FontCollection::with_default_chain`] /
//!   [`FontCollection::platform_default`]) and the **locale**
//!   ([`FontCollection::set_locale`]) that orders the Han chain.
//!
//! ## How a fallback chain shapes text
//!
//! The shaper splits each styled run into stretches of text whose characters
//! fall under the same chain (whitespace stays with the text around it, and a
//! grapheme cluster is never split). For each stretch it tries, in order:
//!
//! 1. the family the style requests (or the platform default when the style
//!    names none);
//! 2. the families of the chain that covers the stretch's characters — the
//!    most recently registered range wins on overlap — or the catch-all chain
//!    when no range covers them;
//! 3. the platform's own fallback.
//!
//! A family the host does not have is skipped. The name `system-fallback` in
//! a chain stands for step 3 and is not looked up as a family. The Han chain
//! (a chain covering U+4E00..U+9FFF) is reordered for the language of the
//! run's locale, or the collection's [`FontCollection::set_locale`] when the
//! run carries none, so a Japanese run tries the Japanese face first.
//!
//! The policy is read when the collection is handed to an engine or
//! installed; later changes to the same `FontCollection` value do not reach
//! an engine that was already built from it.
//!
//! The framework's default engine ([`crate::TextLayoutEngine::new`] with
//! nothing installed) applies the platform family aliases only, not the
//! platform fallback chains; an app opts into a chain by handing over or
//! installing a collection that carries one.
//!
//! ## Foreign-type discipline
//!
//! No `skia_safe::*` types appear in any `pub` signature in this module.
//! Internal storage of skia-managed bytes lives behind `pub(crate)` —
//! the same pattern `LaidOutParagraph::skia_paragraph` uses.

use core::ops::RangeInclusive;
use std::borrow::Cow;

use openapp_geo::{Locale, Platform};

/// One codepoint-range entry of a [`FallbackPolicy`]: an inclusive Unicode
/// range and the families to try for it, first match wins.
#[derive(Clone)]
pub(crate) struct FontFallbackChain {
    /// Inclusive Unicode codepoint range this chain entry covers.
    pub(crate) range: RangeInclusive<u32>,
    /// Ordered list of font family names to try, first-match wins.
    pub(crate) families: Vec<String>,
}

/// The codepoint-range fallback policy of a [`FontCollection`], in the form
/// the shaper reads (see the module docs, "How a fallback chain shapes text").
#[derive(Clone)]
pub(crate) struct FallbackPolicy {
    /// Codepoint-range registry in registration order; the resolver walks it
    /// in reverse, so the most recently registered overlapping range wins.
    chains: Vec<FontFallbackChain>,
    /// Catch-all chain for codepoints no range covers. Empty means the
    /// platform's own fallback decides.
    default_chain: Vec<String>,
    /// `(language, family)`: the family moved to the front of the Han chain
    /// (U+4E00..U+9FFF) for a run in that language.
    cjk_preferences: Vec<(&'static str, &'static str)>,
    /// The locale a run without its own locale resolves under.
    active_locale: Locale,
}

impl FallbackPolicy {
    fn new() -> Self {
        Self {
            chains: Vec::new(),
            default_chain: Vec::new(),
            cjk_preferences: Vec::new(),
            active_locale: Locale::EN_US,
        }
    }

    /// Whether the policy adds nothing to shaping: no range and no catch-all.
    pub(crate) fn is_empty(&self) -> bool {
        self.chains.is_empty() && self.default_chain.is_empty()
    }

    /// The chain covering `codepoint` (most recent registration wins), or
    /// `None` for the catch-all.
    pub(crate) fn chain_for(&self, codepoint: u32) -> Option<usize> {
        self.chains
            .iter()
            .rposition(|chain| chain.range.contains(&codepoint))
    }

    /// The language a run without its own locale resolves under.
    pub(crate) fn active_language(&self) -> &str {
        self.active_locale.language()
    }

    /// The families of `chain` (an index from [`Self::chain_for`], `None` =
    /// the catch-all) as a run in `language` tries them: the Han chain is
    /// reordered so the language's preferred family comes first.
    pub(crate) fn families(&self, chain: Option<usize>, language: &str) -> Cow<'_, [String]> {
        let Some(index) = chain else {
            return Cow::Borrowed(&self.default_chain);
        };
        let chain = &self.chains[index];
        let covers_han = chain.range.contains(&0x4E00) || chain.range.contains(&0x9FFF);
        let preferred = self
            .cjk_preferences
            .iter()
            .find(|(lang, _)| lang.eq_ignore_ascii_case(language))
            .map(|(_, family)| *family);
        if covers_han
            && let Some(preferred) = preferred
            && let Some(pos) = chain.families.iter().position(|f| f == preferred)
            && pos > 0
        {
            let mut families = chain.families.clone();
            let family = families.remove(pos);
            families.insert(0, family);
            return Cow::Owned(families);
        }
        Cow::Borrowed(&chain.families)
    }
}

/// Multi-script font collection for the text shaper: app-bundled faces,
/// family aliases, and the codepoint-range fallback chains plus the locale
/// that orders them (see the module docs for how the shaper reads each).
///
/// # CJK Unified ordering
///
/// The Han chain of the platform tables is authored zh-CN-first (for macOS:
/// `PingFang SC → Hiragino Kaku Gothic → Apple SD Gothic Neo`).
/// [`Self::platform_default`] adds the per-language preference that moves the
/// Japanese or Korean face to the front for a run in that language.
pub struct FontCollection {
    /// The codepoint-range chains, the catch-all and the locale.
    policy: FallbackPolicy,
    /// Skia-side typeface registry for app-bundled fonts registered via
    /// [`Self::register_font`]. Keyed by family name; each family holds one
    /// face per style (weight / width / slant), and the latest registration
    /// of a given style wins (idempotent semantics per the doc-block on
    /// `register_font`). `pub(crate)` per foreign-type discipline.
    pub(crate) bundled: std::collections::HashMap<String, Vec<skia_safe::Typeface>>,
    /// Render-time family-substitution table (G117): a `from` family name
    /// that is **not itself present** resolves to its `to` alias. Keyed by
    /// the requested (`from`) family; latest [`Self::set_family_alias`] for a
    /// given `from` wins. `pub(crate)` for
    /// [`crate::fonts::build_skia_font_collection`], which — when this
    /// collection is installed / handed to an engine — registers the `to`
    /// face on the Skia asset font manager UNDER the `from` name, so naming
    /// `from` in [`crate::TextStyle::font_family`] shapes against `to`. The
    /// alias is a SHAPER-side substitution only: it never leaks into a
    /// document model (`TextStyle::font_family` keeps saying `from`).
    pub(crate) aliases: std::collections::HashMap<String, String>,
}

impl FontCollection {
    /// Construct an empty `FontCollection`: no bundled faces, no aliases, no
    /// fallback chain.
    pub fn new() -> Self {
        Self {
            policy: FallbackPolicy::new(),
            bundled: std::collections::HashMap::new(),
            aliases: std::collections::HashMap::new(),
        }
    }

    /// Construct a `FontCollection` with the macOS fallback chain registered.
    ///
    /// Covers Latin, CJK (Han, Hiragana, Katakana, Hangul), Arabic,
    /// Hebrew, Cyrillic, Greek, Devanagari, emoji, and symbols using
    /// macOS system fonts. The chain shapes text once the collection is
    /// handed to an engine or installed (see the module docs); a family a
    /// host lacks is skipped. [`Self::platform_default`] is the
    /// cross-platform constructor (it also adds the family aliases and the
    /// per-language Han ordering).
    ///
    /// The registered ranges:
    ///
    /// | Codepoint range | Script | Font priority |
    /// |---|---|---|
    /// | `0x0000..=0x024F` | Latin (ASCII + extended) | SF Pro Text → Helvetica → Arial |
    /// | `0x0370..=0x03FF` | Greek | SF Pro Text |
    /// | `0x0400..=0x04FF` | Cyrillic | SF Pro Text → Helvetica |
    /// | `0x0590..=0x05FF` | Hebrew | SF Hebrew → Lucida Grande |
    /// | `0x0600..=0x06FF` | Arabic | SF Arabic → Geeza Pro |
    /// | `0x0750..=0x077F` | Arabic Supplement | SF Arabic → Geeza Pro |
    /// | `0x0900..=0x097F` | Devanagari | Devanagari Sangam MN → Kohinoor Devanagari |
    /// | `0x3040..=0x309F` | Hiragana | Hiragino Kaku Gothic ProN → Hiragino Sans |
    /// | `0x30A0..=0x30FF` | Katakana | Hiragino Kaku Gothic ProN |
    /// | `0x4E00..=0x9FFF` | CJK Unified | PingFang SC → Hiragino Kaku Gothic → Apple SD Gothic Neo |
    /// | `0xAC00..=0xD7AF` | Hangul Syllables | Apple SD Gothic Neo |
    /// | `0x1F300..=0x1F9FF` | Emoji | Apple Color Emoji |
    /// | (catch-all) | — | SF Pro Text → Helvetica → system-fallback |
    pub fn with_default_chain() -> Self {
        let mut fc = Self::new();

        // Latin (ASCII + Latin-1 + Latin Extended A/B).
        fc.set_fallback_chain(0x0000..=0x024F, &["SF Pro Text", "Helvetica", "Arial"]);
        // Greek + Greek Extended (note: spec only mandates the BMP block).
        fc.set_fallback_chain(0x0370..=0x03FF, &["SF Pro Text"]);
        // Cyrillic (incl. supplement; spec mandates only the base block).
        fc.set_fallback_chain(0x0400..=0x04FF, &["SF Pro Text", "Helvetica"]);
        // Hebrew.
        fc.set_fallback_chain(0x0590..=0x05FF, &["SF Hebrew", "Lucida Grande"]);
        // Arabic — base block.
        fc.set_fallback_chain(0x0600..=0x06FF, &["SF Arabic", "Geeza Pro"]);
        // Arabic — Supplement (same chain, separate range).
        fc.set_fallback_chain(0x0750..=0x077F, &["SF Arabic", "Geeza Pro"]);
        // Devanagari (Sangam MN may be absent on minimal macOS installs; the
        // next family takes over).
        fc.set_fallback_chain(
            0x0900..=0x097F,
            &["Devanagari Sangam MN", "Kohinoor Devanagari"],
        );
        // Hiragana.
        fc.set_fallback_chain(
            0x3040..=0x309F,
            &["Hiragino Kaku Gothic ProN", "Hiragino Sans"],
        );
        // Katakana.
        fc.set_fallback_chain(0x30A0..=0x30FF, &["Hiragino Kaku Gothic ProN"]);
        // CJK Unified Ideographs — zh-CN-first; `platform_default` adds the
        // per-language reordering.
        fc.set_fallback_chain(
            0x4E00..=0x9FFF,
            &["PingFang SC", "Hiragino Kaku Gothic", "Apple SD Gothic Neo"],
        );
        // Hangul Syllables.
        fc.set_fallback_chain(0xAC00..=0xD7AF, &["Apple SD Gothic Neo"]);
        // Emoji (Apple Color Emoji covers more than this range; the
        // catch-all and the platform fallback take the rest).
        fc.set_fallback_chain(0x1F300..=0x1F9FF, &["Apple Color Emoji"]);

        // Catch-all.
        fc.set_default_fallback(&["SF Pro Text", "Helvetica", "system-fallback"]);

        fc
    }

    /// The OS-correct default collection: the
    /// platform's fallback chain PLUS the family aliases that make the
    /// portable names resolve — `system-ui`, `monospace`, `monospace-ui`, and the other
    /// platform's concrete names, so an app that says "Menlo" gets Consolas on
    /// Windows and one that says "Segoe UI" gets SF Pro on macOS. This is what
    /// `TextLayoutEngine::default()` uses for family aliases. All three policies
    /// are constructible on every host (no `cfg`). Linux declares Noto/DejaVu
    /// families; the layout engine probes installed families when resolving its
    /// Linux aliases. The fallback chains shape text once the collection is handed to an engine or installed.
    pub fn platform_default(platform: Platform) -> Self {
        match platform {
            Platform::MacOs => {
                let mut fc = Self::with_default_chain();
                fc.policy.cjk_preferences = vec![
                    ("zh", "PingFang SC"),
                    ("ja", "Hiragino Kaku Gothic"),
                    ("ko", "Apple SD Gothic Neo"),
                ];
                for (from, to) in [
                    ("system-ui", "SF Pro Text"),
                    ("monospace-ui", "Menlo"),
                    ("monospace", "Menlo"),
                    ("Segoe UI", "SF Pro Text"),
                    ("Consolas", "Menlo"),
                    ("Segoe UI Emoji", "Apple Color Emoji"),
                ] {
                    fc.set_family_alias(from, to);
                }
                fc
            }
            Platform::Linux => {
                let mut fc = Self::new();
                let latin = &["Noto Sans", "DejaVu Sans", "Liberation Sans"];
                for range in [0x0000..=0x024F, 0x0370..=0x03FF, 0x0400..=0x04FF] {
                    fc.set_fallback_chain(range, latin);
                }
                fc.set_fallback_chain(0x0590..=0x05FF, &["Noto Sans Hebrew", "DejaVu Sans"]);
                for range in [0x0600..=0x06FF, 0x0750..=0x077F] {
                    fc.set_fallback_chain(range, &["Noto Sans Arabic", "DejaVu Sans"]);
                }
                fc.set_fallback_chain(0x0900..=0x097F, &["Noto Sans Devanagari"]);
                for range in [0x3040..=0x309F, 0x30A0..=0x30FF] {
                    fc.set_fallback_chain(
                        range,
                        &["Noto Sans CJK JP", "Source Han Sans", "Droid Sans Fallback"],
                    );
                }
                fc.set_fallback_chain(
                    0x4E00..=0x9FFF,
                    &[
                        "Noto Sans CJK SC",
                        "Noto Sans CJK JP",
                        "Noto Sans CJK KR",
                        "Source Han Sans",
                        "WenQuanYi Zen Hei",
                        "Droid Sans Fallback",
                    ],
                );
                fc.set_fallback_chain(
                    0xAC00..=0xD7AF,
                    &["Noto Sans CJK KR", "Source Han Sans", "Droid Sans Fallback"],
                );
                fc.set_fallback_chain(0x1F300..=0x1F9FF, &["Noto Color Emoji"]);
                fc.set_default_fallback(&["sans-serif", "system-fallback"]);
                fc.policy.cjk_preferences = vec![
                    ("zh", "Noto Sans CJK SC"),
                    ("ja", "Noto Sans CJK JP"),
                    ("ko", "Noto Sans CJK KR"),
                ];
                for from in [
                    "system-ui",
                    "SF Pro",
                    "SF Pro Text",
                    "SF Pro Display",
                    "Segoe UI",
                ] {
                    fc.set_family_alias(from, "Noto Sans");
                }
                for from in ["monospace", "monospace-ui", "Menlo", "SF Mono", "Consolas"] {
                    fc.set_family_alias(from, "DejaVu Sans Mono");
                }
                for from in ["Apple Color Emoji", "Segoe UI Emoji"] {
                    fc.set_family_alias(from, "Noto Color Emoji");
                }
                fc
            }
            _ => {
                // Windows: the DirectWrite-managed Segoe / Yu / Nirmala set.
                let mut fc = Self::new();
                fc.set_fallback_chain(0x0000..=0x024F, &["Segoe UI"]);
                fc.set_fallback_chain(0x0370..=0x03FF, &["Segoe UI"]);
                fc.set_fallback_chain(0x0400..=0x04FF, &["Segoe UI"]);
                fc.set_fallback_chain(0x0590..=0x05FF, &["Segoe UI", "Segoe UI Historic"]);
                fc.set_fallback_chain(0x0600..=0x06FF, &["Segoe UI", "Segoe UI Historic"]);
                fc.set_fallback_chain(0x0750..=0x077F, &["Segoe UI", "Segoe UI Historic"]);
                fc.set_fallback_chain(0x0900..=0x097F, &["Nirmala UI"]);
                fc.set_fallback_chain(0x3040..=0x309F, &["Yu Gothic UI", "Meiryo UI"]);
                fc.set_fallback_chain(0x30A0..=0x30FF, &["Yu Gothic UI", "Meiryo UI"]);
                fc.set_fallback_chain(
                    0x4E00..=0x9FFF,
                    &["Microsoft YaHei UI", "Yu Gothic UI", "Malgun Gothic"],
                );
                fc.set_fallback_chain(0xAC00..=0xD7AF, &["Malgun Gothic"]);
                fc.set_fallback_chain(0x1F300..=0x1F9FF, &["Segoe UI Emoji"]);
                fc.set_default_fallback(&["Segoe UI", "system-fallback"]);
                fc.policy.cjk_preferences = vec![
                    ("zh", "Microsoft YaHei UI"),
                    ("ja", "Yu Gothic UI"),
                    ("ko", "Malgun Gothic"),
                ];
                for (from, to) in [
                    ("system-ui", "Segoe UI"),
                    ("monospace-ui", "Consolas"),
                    ("monospace", "Consolas"),
                    ("SF Pro Text", "Segoe UI"),
                    ("SF Pro Display", "Segoe UI"),
                    ("Helvetica", "Segoe UI"),
                    ("Menlo", "Consolas"),
                    ("SF Mono", "Consolas"),
                    ("Apple Color Emoji", "Segoe UI Emoji"),
                ] {
                    fc.set_family_alias(from, to);
                }
                fc
            }
        }
    }

    /// The concrete family `from` is aliased to, if any.
    pub fn family_alias(&self, from: &str) -> Option<&str> {
        self.aliases.get(from).map(String::as_str)
    }

    /// Register an already decoded font under the app's chosen family name.
    ///
    /// Decode encoded TTF/OTF bytes with [`crate::Font::from_bytes`] first.
    /// Invalid bytes fail at that decoder and cannot reach this registration.
    /// `family` is the name used by fallback chains and `TextStyle::font_family`.
    /// Registration shares the font face; the caller may retain or reuse the Font.
    ///
    /// Re-registering the same style (weight / width / slant) under the same
    /// family replaces the prior face. A different style joins the family, so
    /// bundled Regular, Bold, Italic and Bold Italic faces remain matchable.
    pub fn register_font(&mut self, font: &crate::Font, family: &str) {
        let typeface = openapp_paint::__private::font_typeface(font).clone();
        let faces = self.bundled.entry(family.to_string()).or_default();
        let style = typeface.font_style();
        match faces.iter_mut().find(|face| face.font_style() == style) {
            Some(existing) => *existing = typeface,
            None => faces.push(typeface),
        }
    }

    /// Set the fallback chain for a codepoint range.
    ///
    /// For text whose characters fall in `range`, the shaper tries the
    /// requested family first, then `families` in order, then the platform's
    /// own fallback (see the module docs). Ranges may overlap; on overlap the
    /// **most recently set range wins**, and overlapping chains are not
    /// merged. A family registered with [`Self::register_font`] or named by
    /// [`Self::set_family_alias`] may appear in `families`.
    ///
    /// An empty `families` slice is allowed: codepoints in the range then go
    /// from the requested family straight to the platform's fallback (the
    /// catch-all chain does not apply to them).
    ///
    /// # Example
    ///
    /// ```ignore
    /// let mut fc = openapp_text::FontCollection::new();
    /// fc.set_fallback_chain(0x0600..=0x06FF, &["MyArabicFont", "Geeza Pro"]);
    /// ```
    pub fn set_fallback_chain(&mut self, range: RangeInclusive<u32>, families: &[&str]) {
        self.policy.chains.push(FontFallbackChain {
            range,
            families: families.iter().map(|s| (*s).to_string()).collect(),
        });
    }

    /// Set the catch-all chain: the families tried for codepoints no
    /// [`Self::set_fallback_chain`] range covers, after the requested family
    /// and before the platform's own fallback.
    ///
    /// [`Self::with_default_chain`] sets
    /// `["SF Pro Text", "Helvetica", "system-fallback"]`. An app may override
    /// it, e.g. to put a brand face first. An empty `families` slice clears
    /// the catch-all: uncovered codepoints go from the requested family
    /// straight to the platform's fallback.
    pub fn set_default_fallback(&mut self, families: &[&str]) {
        self.policy.default_chain = families.iter().map(|s| (*s).to_string()).collect();
    }

    /// **G117.** Alias the requested family `from` to the family `to` for
    /// render-time substitution.
    ///
    /// When this collection is installed app-wide (via
    /// [`crate::install_font_collection`]) or handed to an engine (via
    /// [`crate::TextLayoutEngine::with_font_collection`]), naming `from` in
    /// [`crate::TextStyle::font_family`] shapes against `to` **when `from` is
    /// not itself present** — either as a bundled face
    /// ([`Self::register_font`]) or as a real host family. Resolution order for
    /// a requested `from`:
    ///
    /// 1. `from` bundled / host-present → used directly (the alias is inert;
    ///    a real face always wins over its own alias);
    /// 2. else `to` resolvable (bundled first, then a host family) → the `to`
    ///    face is used;
    /// 3. else → the platform default (the alias is dropped — never a panic).
    ///
    /// The canonical consumer case: `set_family_alias("Calibri", "Carlito")`
    /// with `Carlito` bundled, so a document that names Calibri renders in the
    /// metric-compatible Carlito on a host that lacks Calibri — matching the
    /// consumer's PDF export.
    ///
    /// The alias is a SHAPER-side substitution only; it never leaks into a
    /// document model (`TextStyle::font_family` still reads `from`). Idempotent
    /// — re-aliasing the same `from` replaces the prior target. Aliasing a
    /// family to itself is accepted and inert.
    ///
    /// The shaper READS the resulting `fc.aliases` in
    /// `build_skia_font_collection` (wired); this builder method is called by
    /// the APP — a document editor, for example, sets the Word-family
    /// aliases (e.g. Calibri→Carlito) before installing via
    /// `WidgetApp::with_font_collection`.
    // AP#11-DEFERRED: app-side alias builder; an app calls it before installing the collection via WidgetApp::with_font_collection
    pub fn set_family_alias(&mut self, from: &str, to: &str) {
        self.aliases.insert(from.to_string(), to.to_string());
    }

    /// The registered families for a single codepoint, in authored order:
    /// the covering range's chain (most recent registration wins), else the
    /// catch-all.
    #[cfg(test)]
    pub(crate) fn resolve(&self, codepoint: u32) -> &[String] {
        match self.policy.chain_for(codepoint) {
            Some(index) => &self.policy.chains[index].families,
            None => &self.policy.default_chain,
        }
    }

    /// Set the locale a run without its own locale shapes under.
    ///
    /// The locale's language orders the Han chain (U+4E00..U+9FFF) of a
    /// collection that carries per-language preferences
    /// ([`Self::platform_default`]): a Japanese locale tries the Japanese face
    /// first, a Korean locale the Korean face; any other language keeps the
    /// authored order. A run whose style carries its own locale (a language
    /// span) uses that locale instead. Defaults to [`Locale::EN_US`].
    pub fn set_locale(&mut self, locale: &Locale) {
        self.policy.active_locale = locale.clone();
    }

    /// The families the shaper tries, after the requested family and before
    /// the platform's own fallback, for `codepoint` in a run whose locale is
    /// `locale` — the covering range's chain (most recent registration wins)
    /// or the catch-all, with the Han chain ordered for `locale`'s language.
    /// The `system-fallback` entry stands for the platform's fallback.
    pub fn resolve_for_locale(&self, codepoint: u32, locale: &Locale) -> Vec<String> {
        self.policy
            .families(self.policy.chain_for(codepoint), locale.language())
            .into_owned()
    }

    /// The fallback policy the shaper reads, or `None` when it adds nothing.
    pub(crate) fn fallback_policy(&self) -> Option<std::rc::Rc<FallbackPolicy>> {
        (!self.policy.is_empty()).then(|| std::rc::Rc::new(self.policy.clone()))
    }

    /// Total number of registered codepoint-range entries (NOT counting
    /// the catch-all).
    #[cfg(test)]
    pub(crate) fn chain_count(&self) -> usize {
        self.policy.chains.len()
    }

    /// Whether a family was successfully registered via
    /// [`Self::register_font`].
    #[cfg(test)]
    pub(crate) fn has_bundled(&self, family: &str) -> bool {
        self.bundled.contains_key(family)
    }
}

impl Default for FontCollection {
    /// Equivalent to [`FontCollection::new`] (an empty collection).
    fn default() -> Self {
        Self::new()
    }
}

/// Pick the first family the supplied font-manager probe can resolve.
fn pick_first_available<'a>(
    candidates: &[&'a str],
    mut present: impl FnMut(&str) -> bool,
) -> Option<&'a str> {
    candidates.iter().copied().find(|family| present(family))
}

/// Resolve the pure platform policy against the host once per layout thread.
pub(crate) fn platform_family_aliases(
    platform: Platform,
) -> std::collections::HashMap<String, String> {
    let mut fc = FontCollection::platform_default(platform);
    if platform == Platform::Linux {
        let mgr = skia_safe::FontMgr::new();
        let present = |family: &str| mgr.match_family(family).count() > 0;
        let ui = pick_first_available(
            &[
                "Cantarell",
                "Noto Sans",
                "Ubuntu",
                "DejaVu Sans",
                "Liberation Sans",
            ],
            present,
        );
        let mono = pick_first_available(
            &[
                "DejaVu Sans Mono",
                "Noto Sans Mono",
                "Liberation Mono",
                "Ubuntu Mono",
                "Source Code Pro",
                "FreeMono",
            ],
            present,
        );
        for to in fc.aliases.values_mut() {
            let resolved = match to.as_str() {
                "Noto Sans" => ui,
                "DejaVu Sans Mono" => mono,
                _ => None,
            };
            if let Some(family) = resolved {
                *to = family.to_string();
            }
        }
    }
    fc.aliases
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_probe_picks_first_present_family_in_priority_order() {
        let candidates = ["missing", "first", "second"];
        let mut visited = Vec::new();
        let picked = pick_first_available(&candidates, |family| {
            visited.push(family.to_string());
            family != "missing"
        });
        assert_eq!(picked, Some("first"));
        assert_eq!(visited, ["missing", "first"]);
    }

    #[test]
    fn font_probe_handles_missing_and_empty_candidates() {
        assert_eq!(pick_first_available(&["absent"], |_| false), None);
        assert_eq!(
            pick_first_available(&[], |_| panic!("empty list must not probe")),
            None
        );
    }

    /// Sanity: `with_default_chain` registers exactly the 12 codepoint-
    /// range entries (11 distinct scripts + Arabic Supplement as a
    /// separate range entry, since the Arabic fallback row
    /// lists two ranges: `0x0600..=0x06FF` and
    /// `0x0750..=0x077F`). Counting scripts gives 11; the
    /// implementation registers each range as a separate
    /// `FontFallbackChain` because they're separate `RangeInclusive`s
    /// that share the same family list.
    #[test]
    fn with_default_chain_registers_eleven_ranges() {
        let fc = FontCollection::with_default_chain();
        // 11 script rows from ARCH §9.6, but Arabic ships TWO ranges
        // (base + supplement) → 12 chain entries.
        assert_eq!(
            fc.chain_count(),
            12,
            "with_default_chain should register 12 codepoint-range \
             entries (11 scripts; Arabic ships base + supplement as two \
             ranges per ARCH §9.6 table)"
        );
        // Catch-all set to the spec'd 3-family list.
        assert_eq!(fc.policy.default_chain.len(), 3);
        assert_eq!(fc.policy.default_chain[0], "SF Pro Text");
        assert_eq!(fc.policy.default_chain[1], "Helvetica");
        assert_eq!(fc.policy.default_chain[2], "system-fallback");

        // PER-RANGE FAMILY-LIST PINS (ARCH §9.6 L3683-3709 default
        // macOS chain table). The count + catch-all asserts above say
        // NOTHING about WHICH range resolves to WHICH family list, so
        // perturbing a script row's families (e.g. Hebrew → ["Comic
        // Sans"], or dropping "Arial" from the Latin row) keeps
        // chain_count()==12 and the catch-all intact → still GREEN.
        // Drive the pub(crate) `resolve()` against one codepoint inside
        // each §9.6 range and pin the exact family vector. Each assert
        // FAILS under any per-range family-list perturbation.
        assert_eq!(
            fc.resolve(0x0041), // Latin 'A'
            ["SF Pro Text", "Helvetica", "Arial"],
            "Latin range 0x0000..=0x024F must bind [SF Pro Text, \
             Helvetica, Arial] per ARCH §9.6"
        );
        assert_eq!(
            fc.resolve(0x05D0), // Hebrew alef
            ["SF Hebrew", "Lucida Grande"],
            "Hebrew range 0x0590..=0x05FF must bind [SF Hebrew, \
             Lucida Grande] per ARCH §9.6"
        );
        assert_eq!(
            fc.resolve(0x0627), // Arabic
            ["SF Arabic", "Geeza Pro"],
            "Arabic base 0x0600..=0x06FF must bind [SF Arabic, Geeza Pro]"
        );
        assert_eq!(
            fc.resolve(0x0750), // Arabic Supplement — pins base/supplement split
            ["SF Arabic", "Geeza Pro"],
            "Arabic Supplement 0x0750..=0x077F must bind the same chain \
             as the base block per the §9.6 two-range Arabic row"
        );
        assert_eq!(
            fc.resolve(0x3042), // Hiragana
            ["Hiragino Kaku Gothic ProN", "Hiragino Sans"],
            "Hiragana range 0x3040..=0x309F must bind [Hiragino Kaku \
             Gothic ProN, Hiragino Sans]"
        );

        // CJK ORDERING (ARCH §9.6 L3693 + SA18): CJK Unified must be
        // zh-CN-default — PingFang SC FIRST. Reordering to Korean-first
        // ([Apple SD Gothic Neo, Hiragino Kaku Gothic, PingFang SC])
        // keeps chain_count()==12 and the same catch-all → would pass
        // the count-only check; this vector + first-element pin trips
        // RED on any reorder.
        let cjk = fc.resolve(0x4E00);
        assert_eq!(
            cjk,
            ["PingFang SC", "Hiragino Kaku Gothic", "Apple SD Gothic Neo"],
            "§9.6/SA18 CJK chain must be zh-CN-default: PingFang SC first"
        );
        assert_eq!(cjk[0], "PingFang SC");
        // Latin first-element + Hangul vector ordering pins.
        assert_eq!(fc.resolve(0x0041)[0], "SF Pro Text");
        assert_eq!(
            fc.resolve(0xAC00), // Hangul syllable
            ["Apple SD Gothic Neo"],
            "Hangul Syllables 0xAC00..=0xD7AF must bind [Apple SD Gothic Neo]"
        );
    }

    /// Re-registering the same style replaces the prior face under that family.
    #[test]
    fn register_font_idempotent_on_same_family() {
        let first = crate::Font::from_bytes(include_bytes!("../test_fonts/NotoSans-Regular.ttf"))
            .expect("bundled TTF decodes");
        let second = crate::Font::from_bytes(include_bytes!("../test_fonts/NotoSerif-Regular.ttf"))
            .expect("bundled TTF decodes");
        assert_eq!(
            openapp_paint::__private::font_typeface(&first).font_style(),
            openapp_paint::__private::font_typeface(&second).font_style(),
            "fixture: matching styles"
        );
        assert_ne!(
            first.family_name(),
            second.family_name(),
            "fixture: distinct faces"
        );
        let mut fc = FontCollection::new();
        fc.register_font(&first, "TestFamily");
        fc.register_font(&second, "TestFamily");
        fc.register_font(&second, "TestFamily");
        assert_eq!(fc.bundled.len(), 1, "one family name");
        let faces = fc
            .bundled
            .get("TestFamily")
            .expect("valid fixture actually registers");
        assert_eq!(faces.len(), 1, "matching style replaces, never accumulates");
        assert_eq!(
            faces[0].family_name(),
            second.family_name(),
            "latest face wins"
        );
    }

    #[test]
    fn register_font_retains_distinct_styles_and_reuses_a_decoded_face() {
        let regular = crate::Font::from_bytes(include_bytes!("../test_fonts/NotoSans-Regular.ttf"))
            .expect("regular TTF decodes");
        let bold = crate::Font::from_bytes(include_bytes!("../test_fonts/NotoSans-Bold.ttf"))
            .expect("bold TTF decodes");
        let regular_style = openapp_paint::__private::font_typeface(&regular).font_style();
        let bold_style = openapp_paint::__private::font_typeface(&bold).font_style();
        assert_ne!(regular_style, bold_style, "fixture: distinct styles");
        let mut fc = FontCollection::new();
        fc.register_font(&regular, "StyledFamily");
        fc.register_font(&bold, "StyledFamily");
        fc.register_font(&regular, "StyledFamily");
        fc.register_font(&regular, "OtherFamily");
        let faces = fc.bundled.get("StyledFamily").unwrap();
        assert_eq!(faces.len(), 2, "each distinct style joins once");
        assert_eq!(
            faces
                .iter()
                .filter(|face| face.font_style() == regular_style)
                .count(),
            1
        );
        assert_eq!(
            faces
                .iter()
                .filter(|face| face.font_style() == bold_style)
                .count(),
            1
        );
        assert_eq!(
            fc.bundled.get("OtherFamily").unwrap().len(),
            1,
            "borrowed Font is reusable"
        );
    }

    /// Rejection belongs to the sole decoder, so no invalid Font reaches registration.
    #[test]
    fn invalid_font_decode_cannot_register_family() {
        let mut fc = FontCollection::new();
        let error = crate::Font::from_bytes(b"not a ttf").expect_err("invalid font is rejected");
        assert!(matches!(error, openapp_paint::PaintError::InvalidFont(_)));
        assert!(
            !fc.has_bundled("InvalidFamily"),
            "failed decode produces no Font to register"
        );
        let valid = crate::Font::from_bytes(include_bytes!("../test_fonts/NotoSans-Regular.ttf"))
            .expect("recovery font decodes");
        fc.register_font(&valid, "RecoveredFamily");
        assert!(
            fc.has_bundled("RecoveredFamily"),
            "valid registration remains usable after rejection"
        );
    }

    /// Pitfall 7: two overlapping ranges → most-recently-set wins.
    #[test]
    fn set_fallback_chain_overlapping_ranges_most_recent_wins() {
        let mut fc = FontCollection::new();
        fc.set_fallback_chain(0x0600..=0x06FF, &["FirstFont"]);
        fc.set_fallback_chain(0x0600..=0x07BF, &["SecondFont"]);
        // Codepoint 0x0610 is in BOTH ranges. The most-recently-set
        // (`SecondFont`) must win.
        let resolved = fc.resolve(0x0610);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0], "SecondFont");
        // Codepoint 0x0700 is ONLY in the second range.
        let resolved2 = fc.resolve(0x0700);
        assert_eq!(resolved2[0], "SecondFont");
    }

    /// A collection without per-language preferences (`with_default_chain`
    /// alone) resolves every locale in the authored order.
    #[test]
    fn resolve_for_locale_without_preferences_keeps_authored_order() {
        let mut fc = FontCollection::with_default_chain();
        let ja: Locale = "ja-JP".parse().expect("ja-JP is a valid BCP-47 tag");
        fc.set_locale(&ja);
        assert_eq!(fc.resolve_for_locale(0x4E00, &ja), fc.resolve(0x4E00));
        let ar = Locale::AR;
        assert_eq!(fc.resolve_for_locale(0x0041, &ar), fc.resolve(0x0041));
    }

    /// Pitfall 9: an empty catch-all means codepoints outside all ranges
    /// resolve to the empty slice (the platform's own fallback decides).
    #[test]
    fn set_default_fallback_empty_means_no_catchall() {
        let mut fc = FontCollection::new();
        fc.set_fallback_chain(0x0000..=0x007F, &["AsciiFont"]);
        fc.set_default_fallback(&[]);
        // Codepoint 0x0600 (Arabic) — no range matches; catch-all is
        // empty → resolver returns empty slice.
        let resolved = fc.resolve(0x0600);
        assert!(
            resolved.is_empty(),
            "set_default_fallback(&[]) should leave the catch-all empty \
             so codepoints outside all ranges resolve to no chain"
        );
    }
}
