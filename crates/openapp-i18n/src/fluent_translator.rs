//! The production [`Translator`] backend: [`FluentTranslator`] loads on-disk
//! `.ftl` catalogs and resolves keys through the translator seam.
//!
//! This is the **backend half** of the translator seam. The other half is
//! the public surface — the [`Translator`] trait, [`TranslationArgs`], the
//! replaceable `install_translator` slot, and the free fns `translate`/`tr`.
//! THIS module fills that slot with the one production `impl Translator` real
//! catalogs flow through.
//!
//! # The public surface
//!
//! - [`FluentTranslator::from_bundles`] — the CRATES.md:3061 single-directory
//!   constructor (KEPT verbatim): walk `ftl_dir/<locale-bcp47>/*.ftl`, parse each
//!   into a [`fluent::FluentResource`], build one [`fluent::FluentBundle`] per
//!   locale.
//! - [`FluentTranslator::from_roots`] — the **recorded ordered-multi-root
//!   public-surface ADDITION** covering the I18N.md:109 app-over-crate bundle
//!   priority contract: each locale's bundle list is built from the roots IN
//!   PRIORITY ORDER (`roots[0]` = app = highest priority; later = crate-shipped).
//!   On a key conflict the FIRST defining bundle wins (app over crate); a
//!   crate-only key still resolves from the crate root. `from_bundles(locales,
//!   ftl_dir)` is the single-root special case `from_roots(locales, &[ftl_dir])`.
//!
//! # The Cow contract (binding for future impls)
//!
//! [`Translator::translate`] returns `Cow<'static, str>`. Resolved messages are
//! always [`Cow::Owned`]: `fluent`'s `format_pattern` borrows from the bundle, and
//! the `'static` bound forbids borrowing transient bundle state out of the
//! translator, so the resolved text is copied into an owned `String`.
//! [`Cow::Borrowed`] is reserved for true `'static` fallbacks (the drift-G key
//! literal is owned because the `key: &str` argument is itself non-`'static`).
//!
//! # FSI/PDI isolation (design goal 4 — BiDi non-optional)
//!
//! `fluent-bundle`'s `FluentBundle::new` defaults `use_isolating(true)`, which
//! wraps every interpolated placeable in FSI (U+2068) … PDI (U+2069). The translator
//! KEEPS that default — every exact-string witness encodes the marks.
//!
//! # CLDR plurals and numbers — ONE source
//!
//! Numeric [`TranslationArgs`] values cross into `fluent` as
//! [`fluent::FluentValue::Number`]. Every catalog is loaded through
//! `fluent_select::resource`, which rewrites each plural select onto the
//! registered `OPENAPP_PLURAL` function: variants are chosen by
//! `format::number::plural_category` in the BUNDLE's language, and numeric
//! placeables print through `format::number` in the ACTIVE locale.
//! `fluent-bundle`'s own `intl_pluralrules` selector (older CLDR, no `many` for
//! fr/es/it) never chooses a plural variant, and its raw number printing never
//! reaches the screen.

use std::borrow::Cow;
use std::path::Path;
use std::str::FromStr as _;

use fluent::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use openapp_geo::Locale;

use crate::bridge::to_langid;
use crate::error::I18nError;
use crate::translator::{ArgValue, TranslationArgs, Translator};

/// One locale's loaded catalogs: its cached Q4 [`LanguageIdentifier`] (the key the
/// fallback walk matches on AND the driver of the bundle's CLDR plural rules) and
/// the **ordered** list of [`FluentBundle`]s — one per root, index 0 = highest
/// priority (the app root). A key present in more than one root resolves to the
/// first (highest-priority) bundle that defines it.
struct LocaleCatalog {
    langid: LanguageIdentifier,
    /// Priority-ordered bundles (index 0 = highest = app root).
    bundles: Vec<FluentBundle<FluentResource>>,
}

/// The default [`Translator`]: loads on-disk `.ftl` catalogs and resolves keys
/// through the per-locale ordered [`FluentBundle`] lists.
///
/// Construct it with [`from_bundles`](FluentTranslator::from_bundles) (a single
/// catalog directory, CRATES.md:3061) or
/// [`from_roots`](FluentTranslator::from_roots) (ordered app-over-crate roots,
/// I18N.md:109), then install it through `openapp_i18n::install_translator`. Every
/// later consumer (the `tr!` macro, widget strings, hot-reload) routes through the
/// free fns `translate`/`tr` (ruling R6), which delegate to
/// [`Translator::translate`] below.
pub struct FluentTranslator {
    /// The fallback-chain spine — the ordered locales this translator carries
    /// catalogs for. The HEAD is the requested/active locale; the per-key
    /// fallback walk (I18N.md:68) derives the deeper hops from it.
    supported: Vec<Locale>,
    /// Per-locale loaded catalogs, indexed in parallel to `supported`. Looked up
    /// by [`LanguageIdentifier`] during the fallback walk.
    catalogs: Vec<LocaleCatalog>,
}

impl FluentTranslator {
    /// Load `.ftl` catalogs from a SINGLE directory (CRATES.md:3059-3062).
    ///
    /// For each `locale` in `locales`, walks `ftl_dir/<locale-bcp47>/*.ftl`
    /// (I18N.md:77), parses each file into a [`fluent::FluentResource`], and builds
    /// one [`fluent::FluentBundle`] keyed by the cached Q4 `to_langid` (the
    /// crate-internal `bridge::to_langid`) result so `fluent` selects that locale's
    /// CLDR plural rules. FSI/PDI placeable isolation is left ON (the `fluent`
    /// default — design goal 4).
    ///
    /// This is the single-root special case of [`from_roots`](Self::from_roots)
    /// (`from_roots(locales, &[ftl_dir])`).
    ///
    /// # Errors
    ///
    /// Returns [`I18nError::MissingCatalogDir`] if `ftl_dir` itself does not
    /// exist (a wrong path must not load as an empty catalog that shows raw
    /// message keys), [`I18nError::Parse`] (path-tagged) if any `.ftl` file fails
    /// to parse and [`I18nError::BundleBuild`] if a locale's bundle rejects a
    /// resource (e.g. duplicate message ids). A locale directory that does not
    /// exist under an existing `ftl_dir` yields an EMPTY bundle list for that
    /// locale (a single root need not ship every locale) rather than an error.
    pub fn from_bundles(locales: &[Locale], ftl_dir: impl AsRef<Path>) -> Result<Self, I18nError> {
        Self::from_roots(locales, &[ftl_dir])
    }

    /// Load `.ftl` catalogs from an ORDERED list of roots (I18N.md:109).
    ///
    /// `roots[0]` is the highest-priority root (the app); later roots are
    /// lower-priority (crate-shipped, e.g. a third-party `DatePicker`'s bundle). For
    /// each locale, each root contributes ONE bundle to that locale's
    /// priority-ordered bundle list, so a key present in BOTH the app root and a
    /// crate root resolves to the **app** root's string, while a **crate-only** key
    /// still resolves from the crate root.
    ///
    /// This is the recorded public-surface ADDITION beyond the CRATES.md:3061
    /// single-dir `from_bundles`; it exists to satisfy the I18N.md:109 "app bundles,
    /// then per-crate bundles; conflicts resolve to the highest-priority bundle"
    /// contract.
    ///
    /// # Errors
    ///
    /// As [`from_bundles`](Self::from_bundles): [`I18nError::MissingCatalogDir`]
    /// naming the first root that does not exist, [`I18nError::Parse`]
    /// (path-tagged) on catalog discovery, read or parse failure,
    /// [`I18nError::BundleBuild`] on a bundle-construction failure. A locale
    /// directory absent under an existing root is skipped for that root (a root
    /// need not ship every locale); the locale's bundle list is built from
    /// whichever roots DO carry it, in priority order.
    ///
    /// Like every constructor, the translator FOLLOWS the active locale:
    /// its head is the live locale's catalog
    /// ([`catalog_for`](crate::catalog_for)), falling back to `locales[0]` only
    /// when no locale service is installed. This is [`from_layers`](Self::from_layers)
    /// with no static layer.
    pub fn from_roots(locales: &[Locale], roots: &[impl AsRef<Path>]) -> Result<Self, I18nError> {
        Self::from_layers(locales, roots, &[])
    }

    /// **Disk catalogs over static ones**: `roots` (the `.ftl`
    /// directories, `<root>/<bcp47>/*.ftl`, highest priority first) over `base`
    /// (in-memory `(tag, ftl source)` tables, e.g.
    /// `openapp_widgets::BUNDLED_WIDGET_CATALOGS`), per key: a key the disk
    /// catalogs define resolves there, any other key falls through to the base.
    ///
    /// The supported spine is `locales` (table order) followed by the base
    /// table's locales not already present. The translator follows the active
    /// locale (head through [`catalog_for`](crate::catalog_for)), like
    /// [`from_static_roots`](Self::from_static_roots). The hot-reload watcher
    /// rebuilds with the SAME layers on every reload.
    ///
    /// # Errors
    ///
    /// As [`from_roots`](Self::from_roots) for the disk layer.
    ///
    /// # Panics
    ///
    /// As [`from_static_roots`](Self::from_static_roots) for the base layer (a
    /// malformed compiled-in catalog is a programmer error).
    pub fn from_layers(
        locales: &[Locale],
        roots: &[impl AsRef<Path>],
        base: &[&[(&str, &str)]],
    ) -> Result<Self, I18nError> {
        let mut supported: Vec<Locale> = Vec::new();
        let mut langids: Vec<LanguageIdentifier> = Vec::new();
        for locale in locales
            .iter()
            .cloned()
            .chain(crate::catalog_locales::static_root_locales(base))
        {
            let langid = to_langid(&locale);
            if !langids.contains(&langid) {
                langids.push(langid);
                supported.push(locale);
            }
        }
        let on_disk: Vec<LanguageIdentifier> = locales.iter().map(to_langid).collect();
        let mut catalogs = Vec::with_capacity(supported.len());
        for (locale, langid) in supported.iter().zip(langids) {
            let mut bundles = Vec::new();
            if on_disk.contains(&langid) {
                for root in roots {
                    if let Some(bundle) = load_bundle_for_locale(root.as_ref(), locale, &langid)? {
                        bundles.push(bundle);
                    }
                }
            }
            bundles.extend(static_bundles_for(base, &langid));
            catalogs.push(LocaleCatalog { langid, bundles });
        }
        Ok(FluentTranslator {
            supported,
            catalogs,
        })
    }

    /// Build a [`FluentTranslator`] from **in-memory** `(locale-tag, ftl-source)`
    /// catalog pairs — the disk-free constructor.
    ///
    /// Each pair is `(bcp47_tag, ftl_source)`: the tag names the locale (parsed
    /// via the geo [`Locale::from_bcp47`] carrier) and `ftl_source` is the raw
    /// Fluent text for that locale's single bundle (e.g.
    /// `("en-US", "greeting = Hello")`). It is the in-memory analogue of
    /// [`from_bundles`](Self::from_bundles) / [`from_roots`](Self::from_roots):
    /// it runs the IDENTICAL bundle-construction machinery
    /// ([`fluent::FluentResource::try_new`] → [`fluent::FluentBundle::add_resource`],
    /// FSI/PDI isolation left ON, the Q4 `to_langid` driving CLDR plural rules)
    /// over inline strings instead of reading `<root>/<locale>/*.ftl` off disk.
    /// The supported-locale fallback spine is the pairs in order (HEAD = active).
    ///
    /// The seam reaches the SAME [`Translator::translate`] resolve path the
    /// on-disk constructors feed, so an installed `from_test_catalogs` translator
    /// resolves keys (and falls back, and emits the drift-G terminal) identically
    /// to an on-disk one. It exists so callers (and the umbrella surface seam)
    /// can drive the full install → resolve path without a tempdir of `.ftl`
    /// files.
    ///
    /// # Panics
    ///
    /// Panics if an `ftl_source` fails to parse as Fluent or a bundle rejects it
    /// (a duplicate message id) — the catalog text is a compile-time literal in
    /// every caller, so a malformed catalog is a programmer error, not a runtime
    /// condition to handle (unlike the on-disk path, where the `.ftl` is external
    /// data and parse failure is an [`I18nError`]).
    pub fn from_test_catalogs(catalogs_src: &[(&str, &str)]) -> FluentTranslator {
        let mut supported = Vec::with_capacity(catalogs_src.len());
        let mut catalogs = Vec::with_capacity(catalogs_src.len());
        for (tag, ftl_source) in catalogs_src {
            let locale = Locale::from_bcp47(tag);
            let langid = to_langid(&locale);
            // One in-memory bundle per locale, keyed by the cached Q4 langid so
            // `fluent` selects this locale's CLDR plural rules. FSI/PDI isolation
            // is the `fluent` default and is KEPT (design goal 4) — identical to
            // the on-disk `load_bundle_for_locale` path.
            let mut bundle = crate::fluent_select::bundle(&langid);
            let resource =
                crate::fluent_select::resource(ftl_source).unwrap_or_else(|(_, errs)| {
                    panic!("from_test_catalogs: fluent parse error(s) in {tag:?} catalog: {errs:?}")
                });
            bundle.add_resource(resource).unwrap_or_else(|errs| {
                panic!("from_test_catalogs: bundle rejected the {tag:?} catalog: {errs:?}")
            });
            supported.push(locale);
            catalogs.push(LocaleCatalog {
                langid,
                bundles: vec![bundle],
            });
        }
        // The in-memory translator carries every locale's bundle at once, so a
        // single installed instance follows the live active-locale signal: a
        // `set_locale` switch re-resolves against the new locale's bundle with
        // no re-install. Degrades to `supported[0]` when no service is installed.
        FluentTranslator {
            supported,
            catalogs,
        }
    }

    /// Build a [`FluentTranslator`] from an ORDERED list of **in-memory**
    /// catalog roots — the compiled-in, disk-free analogue of
    /// [`from_roots`](Self::from_roots).
    ///
    /// Each root is a slice of `(bcp47_tag, ftl_source)` pairs (one catalog per
    /// locale, e.g. `&[("en-US", EN_SRC), ("fr", FR_SRC)]`). `roots[0]` is the
    /// highest-priority root (the app); later roots are lower-priority
    /// (crate-shipped). For each locale, each root that carries it contributes
    /// ONE bundle to that locale's priority-ordered bundle list, so a key
    /// present in BOTH the app root and a crate root resolves to the **app**
    /// root's string, while a **crate-only** key still resolves from the crate
    /// root — the same app-over-crate contract as [`from_roots`](Self::from_roots),
    /// but over inline `&'static str` catalogs `include_str!`'d into the binary
    /// instead of `.ftl` read off disk. The supported-locale fallback spine is
    /// the first-seen union of tags across all roots (app-root order leads).
    ///
    /// Like every constructor, it follows the active locale: a single installed
    /// instance carrying every
    /// shipped locale re-resolves against the active locale's bundle on a
    /// [`LocaleService::set_locale`](crate::LocaleService::set_locale) switch
    /// with NO re-install (degrading to the first-seen locale when no locale
    /// service is installed). It is the constructor the framework's compiled-in
    /// widget-catalog default (`openapp_widgets::BUNDLED_WIDGET_CATALOGS`) and
    /// any app that layers its own catalogs over that baseline use.
    ///
    /// [`from_test_catalogs`](Self::from_test_catalogs) is the single-root,
    /// one-bundle-per-locale special case (`from_static_roots(&[catalogs])`).
    ///
    /// # Panics
    ///
    /// Panics if any `ftl_source` fails to parse as Fluent or a bundle rejects
    /// it (a duplicate message id) — the catalog text is a compile-time literal
    /// (typically an `include_str!` of a shipped catalog) in every caller, so a
    /// malformed catalog is a programmer error, not a runtime condition to
    /// handle (unlike the on-disk path, where the `.ftl` is external data and
    /// parse failure is an [`I18nError`]).
    pub fn from_static_roots(roots: &[&[(&str, &str)]]) -> FluentTranslator {
        // The first-seen ordered union of locale tags across every root — the
        // app-root (roots[0]) order leads the supported/fallback spine, matching
        // `from_roots`'s locale-order semantics.
        let supported: Vec<Locale> = crate::catalog_locales::static_root_locales(roots);
        let langids: Vec<LanguageIdentifier> = supported.iter().map(to_langid).collect();
        // For each supported locale, collect its ordered bundle list (roots[0]
        // highest-priority first) so `resolve_in_hop`'s first-defining-bundle
        // walk yields app-over-crate priority.
        let mut catalogs = Vec::with_capacity(supported.len());
        for langid in &langids {
            catalogs.push(LocaleCatalog {
                langid: langid.clone(),
                bundles: static_bundles_for(roots, langid),
            });
        }
        FluentTranslator {
            supported,
            catalogs,
        }
    }

    /// The ordered per-key fallback chain (I18N.md:68) for the active locale.
    ///
    /// `requested → language-only(requested) → the other catalogs of its language →
    /// remaining supported locales (the app-default hop lives here) → en-US`. Deduplicated by [`LanguageIdentifier`]
    /// so each hop is consulted at most once. The active/requested locale is the
    /// HEAD of `supported` (the first locale passed to the constructor — the witness
    /// install paths set the active locale via install order).
    fn fallback_chain(&self) -> Vec<LanguageIdentifier> {
        let mut chain: Vec<LanguageIdentifier> = Vec::new();
        let push = |id: LanguageIdentifier, chain: &mut Vec<LanguageIdentifier>| {
            if !chain.contains(&id) {
                chain.push(id);
            }
        };

        // The requested (HEAD) locale: the LIVE active locale's catalog when a
        // service is installed AND this translator carries a catalog of that
        // language (`catalog_for`) — so a `set_locale` switch
        // re-resolves keys against the new locale's bundle WITHOUT a re-install.
        // The read tracks (card `w5-120a`, see `active_head_locale`): a
        // `translate` inside a reactive scope subscribes it. When
        // no service is installed, or the live locale's language is not
        // supported, the HEAD is the static `supported[0]`.
        let head: Option<Locale> = self.active_head_locale();
        let requested_ref: Option<&Locale> = head.as_ref().or_else(|| self.supported.first());

        // Hop 1 — the requested locale (the live-or-static HEAD).
        if let Some(requested) = requested_ref {
            let req_id = to_langid(requested);
            // Hop 2 — language-only fallback of the requested locale
            // (`fr-CA` → `fr`): the language subtag with no script/region.
            let lang_only = LanguageIdentifier::from_str(requested.language())
                .unwrap_or_else(|_| req_id.clone());
            push(req_id.clone(), &mut chain);
            push(lang_only, &mut chain);
            // The other catalogs of the requested language, in order: a reader of
            // `en-GB` gets a word it lacks from `en-US`, not from `de`.
            for locale in self.supported.iter() {
                let id = to_langid(locale);
                if crate::catalog_locales::same_group(&id, &req_id) {
                    push(id, &mut chain);
                }
            }
        }
        // Hop 3 — the remaining supported locales in order (the app-default hop is
        // the next supported locale after the requested one). Iterate ALL supported
        // locales; the `push`-dedup drops whichever one was already the HEAD, so
        // this is correct whether the HEAD is the static `supported[0]` or the live
        // active locale (which may be any supported entry).
        for locale in self.supported.iter() {
            push(to_langid(locale), &mut chain);
        }
        // Hop 4 — the en-US terminal (always last).
        push(to_langid(&Locale::EN_US), &mut chain);

        chain
    }

    /// The live active-locale HEAD, or `None` to fall back to the static
    /// `supported[0]` HEAD.
    ///
    /// `Some(loc)` only when BOTH hold: a [`LocaleService`] is installed
    /// (`strings_locale_signal()` is `Some`), and this translator carries a
    /// catalog of the live locale's language ([`catalog_for`](crate::catalog_for)). The
    /// signal is read with [`Signal::get`](openapp_signals::Signal::get) — a
    /// TRACKING read: resolving a key inside a reactive scope (an
    /// effect, a widget's paint, layout or accessibility) subscribes that scope to
    /// the strings locale, so the scope that shows the string is the scope that
    /// re-runs when the locale changes or a hot reload re-fires it. Outside any
    /// scope (an event handler, construction) it is a plain read.
    fn active_head_locale(&self) -> Option<Locale> {
        let live = crate::strings_locale_signal()?.get();
        // The catalog the live locale reads from (card `w5-85`): its exact
        // catalog, else its language's default — the first catalog of its
        // language-and-script group in table order, the same rule the
        // negotiation set's region-less alias is built on. `None` when this
        // translator carries no catalog of that language (the static HEAD is the
        // better starting point then).
        crate::catalog_for(&self.supported, &live).cloned()
    }

    /// Resolve `key` over the per-locale ordered bundle list for `langid`, walking
    /// the bundles in priority order (app root first). Returns the first bundle that
    /// defines `key` with a value pattern, formatted with `fluent_args`. `None` if
    /// no bundle for this hop defines the key.
    fn resolve_in_hop(
        &self,
        langid: &LanguageIdentifier,
        key: &str,
        fluent_args: Option<&FluentArgs>,
    ) -> Option<String> {
        let catalog = self.catalogs.iter().find(|c| &c.langid == langid)?;
        for bundle in &catalog.bundles {
            let Some(message) = bundle.get_message(key) else {
                continue;
            };
            let Some(pattern) = message.value() else {
                continue;
            };
            let mut errors = Vec::new();
            // `format_pattern` borrows from the bundle (`Cow<'bundle, str>`); the
            // `'static` return bound forces an owned copy (the Cow contract).
            let formatted = bundle
                .format_pattern(pattern, fluent_args, &mut errors)
                .into_owned();
            if !errors.is_empty() {
                // Best-effort: a partial format still returns its string; surface
                // the resolver diagnostics without aborting the resolution.
                log::warn!(
                    "i18n: fluent reported {} resolution error(s) formatting key {key:?} \
                     for locale {langid}: {errors:?}",
                    errors.len()
                );
            }
            return Some(formatted);
        }
        None
    }
}

/// The in-memory bundles for `langid` across static `roots`, highest priority
/// first: one bundle per root, from the first pair whose tag maps to `langid`.
/// FSI/PDI isolation is the `fluent` default and is KEPT (design goal 4) —
/// identical to the on-disk path.
///
/// # Panics
///
/// On a fluent parse error or a bundle rejection (a compile-time catalog is a
/// programmer error — see [`FluentTranslator::from_static_roots`]).
fn static_bundles_for(
    roots: &[&[(&str, &str)]],
    langid: &LanguageIdentifier,
) -> Vec<FluentBundle<FluentResource>> {
    let mut bundles = Vec::new();
    for root in roots {
        for (tag, ftl_source) in *root {
            if to_langid(&Locale::from_bcp47(tag)) != *langid {
                continue;
            }
            let mut bundle = crate::fluent_select::bundle(langid);
            let resource =
                crate::fluent_select::resource(ftl_source).unwrap_or_else(|(_, errs)| {
                    panic!("from_static_roots: fluent parse error(s) in {tag:?} catalog: {errs:?}")
                });
            bundle.add_resource(resource).unwrap_or_else(|errs| {
                panic!("from_static_roots: bundle rejected the {tag:?} catalog: {errs:?}")
            });
            bundles.push(bundle);
            break;
        }
    }
    bundles
}

/// Build one [`FluentBundle`] for `locale` from `root/<locale-bcp47>/*.ftl`.
///
/// Returns `Ok(None)` when the locale directory does not exist under this root (a
/// root need not ship every locale). Parse failures map to [`I18nError::Parse`]
/// (path-tagged); bundle-construction failures to [`I18nError::BundleBuild`].
fn load_bundle_for_locale(
    root: &Path,
    locale: &Locale,
    langid: &LanguageIdentifier,
) -> Result<Option<FluentBundle<FluentResource>>, I18nError> {
    let ftl_paths = crate::catalog_discovery::catalog_paths(root, locale)?;
    let mut bundle = crate::fluent_select::bundle(langid);

    let mut added_any = false;
    for path in ftl_paths {
        let resource = crate::catalog_discovery::read_resource(&path)?;
        bundle
            .add_resource(resource)
            .map_err(|errs| I18nError::BundleBuild {
                locale: locale.clone(),
                message: format!("{path:?}: {errs:?}"),
            })?;
        added_any = true;
    }

    if added_any {
        Ok(Some(bundle))
    } else {
        // The locale dir existed but held no `.ftl` files — no bundle to contribute.
        Ok(None)
    }
}

/// Convert the openapp-owned [`TranslationArgs`] into a `fluent` [`FluentArgs`].
///
/// Numeric variants cross as [`FluentValue::Number`] (so `OPENAPP_PLURAL`
/// categorises them — AND `{ $count }` prints them through
/// `format::number`); string variants as [`FluentValue::String`]. A count must
/// cross as a `Number`: a bare `FluentValue::String("5")` passes the plural
/// selector unchanged and matches no category key (the `other` variant).
///
/// The returned `FluentArgs` BORROWS from `args` (keys + string values), so it lives
/// only for the duration of the `translate` call — which is exactly where
/// `format_pattern` consumes it.
fn translation_args_to_fluent(args: &TranslationArgs) -> FluentArgs<'_> {
    let mut fluent_args = FluentArgs::new();
    for (name, value) in args.iter() {
        let fluent_value: FluentValue<'_> = match value {
            ArgValue::Str(s) => FluentValue::from(s.as_ref()),
            ArgValue::I64(n) => FluentValue::from(*n),
            ArgValue::U64(n) => FluentValue::from(*n),
            ArgValue::F64(n) => FluentValue::from(*n),
        };
        fluent_args.set(name, fluent_value);
    }
    fluent_args
}

impl Translator for FluentTranslator {
    /// Resolve `key` against the active locale's ordered bundles, interpolating
    /// `args`, per the I18N.md:68 fallback chain.
    ///
    /// Walks the chain `requested → language-only → the other catalogs of its
    /// language → app-default → en-US`; for each
    /// hop, walks that hop's priority-ordered bundle list (app root first) and
    /// returns the FIRST bundle whose message + value pattern resolves. Numeric args
    /// cross as [`FluentValue::Number`] so `OPENAPP_PLURAL` picks the right
    /// `{ $count -> }` arm and the number prints through `format::number` in the
    /// active locale; FSI/PDI isolation is ON.
    ///
    /// # The DD1 / drift-G terminal contract (ruling R5)
    ///
    /// A `key` absent from EVERY bundle in EVERY hop returns the **key literal**
    /// ([`Cow::Owned`]) AND emits a [`log::error!`] naming the absent key — in ALL
    /// build profiles (the LOUD terminal). The `tr!`-authored case is structurally
    /// prevented upstream (Q6 macro-time check + Q8 Strict CI), so this terminal is
    /// reached only via the dynamic free-fn path or catalog drift; it is always loud
    /// when reached.
    fn translate(&self, key: &str, args: &TranslationArgs) -> Cow<'static, str> {
        let fluent_args = translation_args_to_fluent(args);
        let fluent_args = if fluent_args.iter().next().is_some() {
            Some(&fluent_args)
        } else {
            None
        };

        // w5-109 / w5-87: numbers print in the FORMAT locale, whichever hop's
        // bundle the message resolves from; the number printer (fluent_select)
        // reads it — the translator reads the strings locale only.
        let resolved =
            crate::fluent_select::with_format_locale(self.supported.first().cloned(), || {
                self.fallback_chain()
                    .into_iter()
                    .find_map(|langid| self.resolve_in_hop(&langid, key, fluent_args))
            });
        if let Some(resolved) = resolved {
            return Cow::Owned(resolved);
        }

        // Drift-G / DD1 terminal (ruling R5): the key is absent from every bundle in
        // every hop. Return the key literal AND emit a loud `log::error` in ALL
        // build profiles.
        log::error!(
            "i18n: translation key {key:?} is absent from every bundle across the full \
             fallback chain; returning the key literal as the terminal fallback (drift-G)"
        );
        Cow::Owned(key.to_owned())
    }

    fn supported_locales(&self) -> &[Locale] {
        &self.supported
    }
}

#[cfg(test)]
mod audit_regressions {
    use super::*;

    #[test]
    fn locale_path_that_is_a_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("en-US"), "not a directory").unwrap();
        assert!(FluentTranslator::from_bundles(&[Locale::EN_US], dir.path()).is_err());
    }
}
