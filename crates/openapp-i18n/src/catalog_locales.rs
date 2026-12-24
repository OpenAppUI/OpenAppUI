//! **The installed catalogs, reduced to the negotiation form**.
//!
//! A [`LocaleService`](crate::LocaleService) negotiates an OS preference list
//! against its `available` set. That set is never written by hand: it is
//! [`negotiation_locales`] of the tags of the catalogs actually installed, so
//! the catalog table is the ONE list of shipped locales. [`catalog_for`] is the
//! other half of the same rule — which catalog a negotiated (or explicitly set)
//! locale reads its strings from.
//!
//! # The rule
//!
//! Catalogs are grouped by **language and script** (the region is what the
//! reduction removes; a script subtag is kept exactly as the catalog wrote it —
//! there is no script matching here, so `zh-Hans` and `zh-Hant` are two
//! separate groups and a script-less `zh-TW` preference reaches neither).
//!
//! - A group with ONE catalog negotiates as its region-less tag: the catalog
//!   `en-US` is offered as `en`, so `en-GB`, `en-AU` and `en-US` all land on it
//!   (RFC-4647 rule 2).
//! - A group with SEVERAL catalogs keeps each catalog's own tag (so `de-CH`
//!   exact-matches the `de-CH` catalog) and adds the region-less tag as an
//!   alias. A preference for a region the app does not ship (`de-AT`) lands on
//!   the alias, and the alias reads the group's **first catalog in table order**
//!   — the author's explicit choice of that language's default, never the
//!   alphabet. A region-less catalog in the group (`de` itself) is its own
//!   default: an exact match beats the table-order default.

use openapp_geo::Locale;
use unic_langid::LanguageIdentifier;

use crate::bridge::language_identifier_prefix;

/// The parsed language identifier of `locale` (extensions stripped), or `None`
/// when even the prefix does not parse — such a tag is a non-match everywhere
/// (the same totality rule as negotiation).
fn langid(locale: &Locale) -> Option<LanguageIdentifier> {
    language_identifier_prefix(locale.as_bcp47()).parse().ok()
}

/// The region-less form of `id`: its language plus its script, as a [`Locale`].
fn region_less(id: &LanguageIdentifier) -> Locale {
    let mut tag = id.language.as_str().to_string();
    if let Some(script) = id.script {
        tag.push('-');
        tag.push_str(script.as_str());
    }
    Locale::from_bcp47(&tag)
}

/// Whether two identifiers are in the same group (same language and script).
pub(crate) fn same_group(a: &LanguageIdentifier, b: &LanguageIdentifier) -> bool {
    a.language == b.language && a.script == b.script
}

/// **The negotiation set of an installed catalog table** — see the module
/// rustdoc for the rule.
///
/// `catalogs` is the catalog table's locale column in table order (a
/// translator's [`supported_locales`](crate::Translator::supported_locales), or
/// the tags of a static root). The result is in first-seen group order, each
/// group's own tags before its alias. A tag whose language identifier does not
/// parse is passed through verbatim (negotiation treats it as a non-match).
pub fn negotiation_locales(catalogs: &[Locale]) -> Vec<Locale> {
    // Group the parseable catalogs by language + script, first-seen order.
    let mut groups: Vec<(LanguageIdentifier, Vec<&Locale>)> = Vec::new();
    let mut out: Vec<Locale> = Vec::new();
    for catalog in catalogs {
        let Some(id) = langid(catalog) else {
            if !out.contains(catalog) {
                out.push(catalog.clone());
            }
            continue;
        };
        match groups.iter_mut().find(|(g, _)| same_group(g, &id)) {
            Some((_, members)) => {
                if !members.contains(&catalog) {
                    members.push(catalog);
                }
            }
            None => groups.push((id, vec![catalog])),
        }
    }
    for (id, members) in groups {
        let alias = region_less(&id);
        if members.len() > 1 {
            for member in members {
                if !out.contains(member) {
                    out.push(member.clone());
                }
            }
        }
        if !out.contains(&alias) {
            out.push(alias);
        }
    }
    out
}

/// **The catalog `active` reads its strings from** — the other half of
/// [`negotiation_locales`]' rule.
///
/// An exact catalog (same language, script and region; extensions ignored)
/// wins. Otherwise the FIRST catalog of `active`'s language-and-script group in
/// table order — so the region-less alias `de` and an unshipped region `de-AT`
/// both read the group's default. `None` when no catalog shares the group.
pub fn catalog_for<'a>(catalogs: &'a [Locale], active: &Locale) -> Option<&'a Locale> {
    let want = langid(active)?;
    let parsed: Vec<(&'a Locale, LanguageIdentifier)> = catalogs
        .iter()
        .filter_map(|c| langid(c).map(|id| (c, id)))
        .collect();
    parsed
        .iter()
        .find(|(_, id)| *id == want)
        .or_else(|| parsed.iter().find(|(_, id)| same_group(id, &want)))
        .map(|(c, _)| *c)
}

/// The locale column of a static catalog table: the first-seen union of the
/// tags across `roots` (app root first), deduplicated by language identifier.
///
/// The ONE reading of a static table's locales — the supported spine of
/// [`FluentTranslator::from_static_roots`](crate::FluentTranslator::from_static_roots)
/// and the app's declared set of `openapp::WidgetApp::translations` are both
/// this function.
pub fn static_root_locales(roots: &[&[(&str, &str)]]) -> Vec<Locale> {
    let mut locales: Vec<Locale> = Vec::new();
    let mut ids: Vec<LanguageIdentifier> = Vec::new();
    for root in roots {
        for (tag, _) in *root {
            let locale = Locale::from_bcp47(tag);
            let id = crate::bridge::to_langid(&locale);
            if !ids.contains(&id) {
                ids.push(id);
                locales.push(locale);
            }
        }
    }
    locales
}
