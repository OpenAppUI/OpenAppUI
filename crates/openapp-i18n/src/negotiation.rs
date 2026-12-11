//! RFC 4647 locale negotiation (lookup) — five rules, hand-rolled over
//! [`unic_langid::LanguageIdentifier`], re-wrapping the winner into geo
//! [`Locale`].
//!
//! [`negotiate`] picks the best available locale for a user's preference list.
//! It is hand-rolled rather than delegated to `fluent-langneg`: rule 3's
//! same-language sibling-region fallback is not `fluent-langneg`'s Lookup-strategy
//! semantics, and dep-minimalism applies. The five rules, in priority order
//! (`docs/I18N.md:134-139`):
//!
//! 1. **Exact match** — `fr-CA` requested, `fr-CA` available → `fr-CA`.
//! 2. **Language-region fallback** — `fr-CA` requested, `fr` available → `fr`.
//! 3. **Same-language sibling region** — `en-AU` requested, `en-GB` available
//!    → `en-GB`.
//! 4. **App default** — no language match at all → the configured default.
//! 5. **`en-US` final fallback** — no match and no app default → `en-US`.
//!
//! # Preference priority + determinism
//!
//! The lookup honors **preference priority**: each rule tier is tried against the
//! WHOLE available list in preference order before falling to the next tier (a
//! stronger rule for a lower-priority preference beats a weaker rule for a
//! higher-priority one). The winner is therefore invariant under reordering the
//! *available* list — the determinism property `docs/I18N.md:134` /
//! `docs/CRATES.md:3132` demand. The headline case (`docs/CRATES.md:3132`):
//! preferred `[fr-CA, fr-FR, en]` vs available `[fr-FR, en-US]` → `fr-FR`.
//!
//! Matching is performed on parsed [`unic_langid::LanguageIdentifier`] subtags;
//! the winning *available* [`Locale`] is returned verbatim (already canonical),
//! so `negotiate(..).as_bcp47()` is the syntactically-canonical tag the witness
//! (`tests/spec_p5i18n_negotiation_rfc4647.rs`) asserts.
//!
//! # Totality
//!
//! `negotiate` is **TOTAL**: it never panics. A candidate whose
//! language-identifier prefix the strict `unic-langid` parser rejects (an extlang
//! `zh-yue`, a grandfathered `en-GB-oed`, a 4-char-primary `abcd`) is simply a
//! NON-MATCH — it is skipped during matching, never crashes negotiation — and the
//! rule-5 `en-US` final fallback always returns a value.
//!
//! # Determinism — order-independent intra-tier tie-break
//!
//! The published determinism claim (`docs/CRATES.md:3268`) carves out NO
//! exception, so the winner must be invariant under permuting the *available*
//! list even when ONE preferred tag matches MULTIPLE available entries within a
//! tier (e.g. `en-AU` sibling-matches both `en-GB` and `en-CA`). The tie-break is
//! therefore the **lexicographically-smallest canonical available tag** among the
//! tier's matches for the highest-priority preference that matches, NOT
//! available-list order. Preference priority across tiers (and within a tier, the
//! earlier preference) is preserved.

use openapp_geo::Locale;
use unic_langid::LanguageIdentifier;

use crate::bridge::language_identifier_prefix;

/// The parsed view of one candidate [`Locale`], paired so the winner can be
/// returned as the original (canonical) geo `Locale` without a re-parse.
struct Candidate<'a> {
    locale: &'a Locale,
    langid: LanguageIdentifier,
}

impl<'a> Candidate<'a> {
    /// Parse the candidate's **language-identifier prefix** (seam (b): the same
    /// extension-stripping rule the bridge uses). Returns `None` when even the
    /// prefix is not a parseable `LanguageIdentifier` (extlang / grandfathered /
    /// 4-char-primary) — such a `Locale` is a NON-MATCH, so negotiation stays
    /// TOTAL (it is filtered out rather than panicking).
    fn new(locale: &'a Locale) -> Option<Candidate<'a>> {
        let prefix = language_identifier_prefix(locale.as_bcp47());
        let langid = prefix.parse::<LanguageIdentifier>().ok()?;
        Some(Candidate { locale, langid })
    }
}

/// Whether two parsed tags are an EXACT match (rule 1): identical language,
/// script, and region.
fn exact(want: &LanguageIdentifier, cand: &LanguageIdentifier) -> bool {
    want.language == cand.language && want.script == cand.script && want.region == cand.region
}

/// Whether `cand` is the bare-language fallback of `want` (rule 2): same
/// language, `want` carries a region, and `cand` is the bare language form
/// (no script, no region) — `fr-CA` requested, `fr` available → `fr`.
fn language_region_fallback(want: &LanguageIdentifier, cand: &LanguageIdentifier) -> bool {
    want.language == cand.language
        && want.region.is_some()
        && cand.region.is_none()
        && cand.script.is_none()
}

/// Whether `cand` is a same-language sibling region of `want` (rule 3): same
/// language, both carry a region, and the regions differ — `en-AU` requested,
/// `en-GB` available → `en-GB`.
fn sibling_region(want: &LanguageIdentifier, cand: &LanguageIdentifier) -> bool {
    want.language == cand.language
        && want.region.is_some()
        && cand.region.is_some()
        && want.region != cand.region
}

/// Pick the deterministic winner among `avail` for one tier predicate and the
/// preference list. Sweeps the preferences in priority order; the FIRST
/// preference with any matching available entry wins the tier, and among that
/// preference's matches the **lexicographically-smallest canonical available
/// tag** is chosen — so the result is invariant under permuting `available`
/// (`docs/CRATES.md:3268`). Returns `None` when no preference matches in this
/// tier.
fn best_in_tier<'a, 'p>(
    pref: &[Candidate<'p>],
    avail: &[Candidate<'a>],
    pred: impl Fn(&LanguageIdentifier, &LanguageIdentifier) -> bool,
) -> Option<(&'p Locale, &'a Locale)> {
    for want in pref {
        // All available entries matching this preference under `pred`. The winner
        // is the canonical-tag-min (order-independent tie-break), NOT the first in
        // available-list order.
        let winner = avail
            .iter()
            .filter(|c| pred(&want.langid, &c.langid))
            .min_by(|a, b| a.locale.as_bcp47().cmp(b.locale.as_bcp47()));
        if let Some(c) = winner {
            return Some((want.locale, c.locale));
        }
    }
    None
}

/// Rules 1-3: the `(served preference, winning available entry)` pair, or
/// `None` when no preference matches any available entry in any tier.
fn lookup<'a, 'p>(
    preferred: &'p [Locale],
    available: &'a [Locale],
) -> Option<(&'p Locale, &'a Locale)> {
    // Parse the prefixes; an unparseable preference can match nothing, so dropping
    // it is correct (and keeps negotiation total). Order is preserved.
    let pref: Vec<Candidate<'p>> = preferred.iter().filter_map(Candidate::new).collect();
    // An unparseable available entry is a NON-MATCH — filter it out (total).
    let avail: Vec<Candidate<'a>> = available.iter().filter_map(Candidate::new).collect();
    // Rules 1-3, each swept over the whole available list in preference order with
    // the order-independent canonical-min tie-break.
    best_in_tier(&pref, &avail, exact)
        .or_else(|| best_in_tier(&pref, &avail, language_region_fallback))
        .or_else(|| best_in_tier(&pref, &avail, sibling_region))
}

/// RFC 4647 lookup over BCP-47 tags. Honors preference priority: each rule tier
/// is tried against the whole `available` list (in preference order) before the
/// next tier. Returns the winning *available* [`Locale`] — already canonical, so
/// its `as_bcp47()` is the canonical winning tag. Falls back to `app_default`
/// (rule 4) then `en-US` (rule 5).
///
/// **TOTAL** (seam (b)): a `preferred` / `available` entry whose language-
/// identifier prefix `unic-langid` rejects is a NON-MATCH (skipped), never a
/// panic. The result is deterministic and independent of the order of `available`
/// (`docs/CRATES.md:3268`) — including the multi-sibling case (the intra-tier
/// tie-break is the canonical-min available tag, not list order).
pub fn negotiate(
    preferred: &[Locale],
    available: &[Locale],
    app_default: Option<&Locale>,
) -> Locale {
    if let Some((_, l)) = lookup(preferred, available) {
        return l.clone();
    }
    // Rule 4: app default.
    if let Some(d) = app_default {
        return d.clone();
    }
    // Rule 5: en-US final fallback.
    Locale::EN_US
}

/// **The preference [`negotiate`] serves** — the user's own tag,
/// region and extensions included, where [`negotiate`] returns the available
/// entry it matched.
///
/// The SAME rules 1-3 (same tiers, same preference priority, same tie-break) —
/// only the returned side differs: `[de-AT, en-US]` against `[de, en]` serves
/// `de-AT` (where [`negotiate`] returns `de`), so the active locale keeps the
/// user's region for formatting (a British user's dates, a Swiss user's
/// separators) and the catalog is reached through the translator's fallback
/// ([`catalog_for`](crate::catalog_for)). When no preference matches, the
/// rule-4 `app_default` and then the rule-5 `en-US` fallback apply, as in
/// [`negotiate`]. TOTAL, like [`negotiate`].
pub fn served_preference(
    preferred: &[Locale],
    available: &[Locale],
    app_default: Option<&Locale>,
) -> Locale {
    match lookup(preferred, available) {
        Some((served, _)) => served.clone(),
        None => app_default.cloned().unwrap_or(Locale::EN_US),
    }
}
