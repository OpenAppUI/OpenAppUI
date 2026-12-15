//! PROPERTY-ORACLE — an INDEPENDENT, from-scratch re-implementation of the
//! documented `FluentTranslator` fallback chain + app-over-crate resolution, which
//! the LIVE translator must match over randomized inputs.
//!
//! The production `fallback_chain()` / `resolve_in_hop()` are private, so the
//! oracle is checked THROUGH THE PUBLIC SURFACE: a per-hop-distinct fixture (every
//! candidate locale defines the SAME key with its OWN distinct value) is built on
//! disk for a randomized "which hops carry the key" subset, and the live
//! `tr(key)` out of the installed translator must equal the value the independent
//! reference predicts as the FIRST defining hop of the documented chain.
//!
//! Two oracles:
//!   1. CHAIN ORACLE — `reference_chain(supported)` rebuilds
//!      `requested → language-only(requested) → remaining supported → en-US`
//!      (deduplicated by tag), from scratch. Invariants asserted directly:
//!      en-US always last, each tag at most once, requested first, language-only
//!      second. Then, for a random subset of hops that DEFINE the key, the live
//!      resolution must equal the reference's first-defining-hop value (C-FT-11).
//!   2. RESOLUTION ORACLE — app-over-crate (C-FT-02/C-FT-19): for a random
//!      (which-root-defines-the-key) layout, the live resolution must equal the
//!      first (highest-priority) root that defines it.
//!
//! All fixtures use `from_roots`/`from_bundles` (signal-free, follow_current_locale
//! == false): the HEAD is the static `supported[0]`, so the chain is deterministic
//! and needs NO `on_main` serializer. The observable is the resolved string CONTENT
//! (a full equality against the independently-derived expected value), never a
//! "did we fall back" flag — band-aid-immune (AP#15).

use std::io::Write as _;
use std::path::Path;
use std::str::FromStr as _;

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};
use proptest::prelude::*;

// ── The candidate locale spine (the fallback-chain universe for the oracle). ──
// `fr-CA` requested (HEAD) → `fr` language-only → `de` app-default → `en-US`
// terminal. Each is a real, distinct BCP-47 tag.
const SPINE_TAGS: &[&str] = &["fr-CA", "fr", "de", "en-US"];

/// The INDEPENDENT reference chain builder — re-implements I18N.md:68 from scratch:
/// `requested → language-only(requested) → remaining supported → en-US`,
/// deduplicated by tag (first occurrence wins). NOTHING is shared with the
/// production `fallback_chain()`.
fn reference_chain(supported: &[String]) -> Vec<String> {
    let mut chain: Vec<String> = Vec::new();
    let push = |tag: String, chain: &mut Vec<String>| {
        if !chain.contains(&tag) {
            chain.push(tag);
        }
    };
    if let Some(requested) = supported.first() {
        // language-only = the primary language subtag of the requested tag.
        let lang_only = requested.split('-').next().unwrap_or(requested).to_string();
        push(requested.clone(), &mut chain);
        push(lang_only, &mut chain);
    }
    for tag in supported {
        push(tag.clone(), &mut chain);
    }
    push("en-US".to_string(), &mut chain);
    chain
}

/// Write `<root>/<locale>/app.ftl` defining `key = <value>`.
fn write_key(root: &Path, locale_dir: &str, key: &str, value: &str) {
    let dir = root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(format!("{key} = {value}\n").as_bytes())
        .expect("write app.ftl");
    f.flush().expect("flush");
}

// ── CHAIN ORACLE invariants (pure, no translator). ───────────────────────────

proptest! {
    /// The reference chain — and therefore the documented contract — always ends
    /// at en-US, never repeats a tag, leads with the requested locale, and places
    /// the language-only fallback second. (Pure invariant of the documented
    /// chain shape, the independent reference the resolution oracle relies on.)
    #[test]
    fn prop_reference_chain_invariants(
        // A random non-empty ordering of a subset of the spine as the supported set.
        supported in proptest::sample::subsequence(
            SPINE_TAGS.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            1..=SPINE_TAGS.len(),
        ),
    ) {
        let chain = reference_chain(&supported);

        // en-US is ALWAYS PRESENT — the terminal push (hop 4) guarantees it appears
        // in every chain (deduplicated if it was already a supported/requested hop).
        prop_assert!(
            chain.iter().any(|t| t == "en-US"),
            "en-US must always be present in the fallback chain (the terminal hop)"
        );
        // en-US is the LAST hop UNLESS the requested locale's own language-only
        // fallback comes after it — which happens exactly when the requested locale
        // IS en-US (its lang-only `en` is pushed after en-US, landing last). In every
        // chain where en-US is not the requested HEAD, en-US is the terminal.
        if supported[0] != "en-US" {
            prop_assert_eq!(
                chain.last().map(String::as_str),
                Some("en-US"),
                "en-US must be the terminal (last) hop when it is not the requested locale"
            );
        } else {
            // Requested == en-US: the chain is exactly [en-US, en] (its lang-only).
            prop_assert_eq!(
                chain.last().map(String::as_str),
                Some("en"),
                "when en-US is requested, its language-only `en` is the final hop"
            );
        }
        // No tag appears twice (dedup).
        let mut seen = std::collections::BTreeSet::new();
        for tag in &chain {
            prop_assert!(seen.insert(tag.clone()), "tag {:?} appears twice in the chain", tag);
        }
        // The requested locale (supported[0]) is first.
        prop_assert_eq!(
            chain.first(),
            supported.first(),
            "the requested locale (supported[0]) must be the HEAD of the chain"
        );
        // The language-only fallback is consulted no later than the deeper supported
        // hops: it sits at index 0 (if requested IS bare language) or index 1.
        let lang_only = supported[0].split('-').next().unwrap().to_string();
        let lo_idx = chain.iter().position(|t| *t == lang_only).unwrap();
        prop_assert!(
            lo_idx <= 1,
            "the language-only fallback {:?} must be hop 1 or 2 (idx {}); chain = {:?}",
            lang_only, lo_idx, chain
        );
    }
}

// ── CHAIN ORACLE through the LIVE translator (resolution matches reference). ──

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Build a per-hop-distinct fixture for the full `fr-CA → fr → de → en-US`
    /// spine: each hop that is selected by `defines` carries the key with its OWN
    /// distinct value (`VAL-<tag>`); unselected hops omit the key. The live
    /// `tr(key)` must equal the value of the FIRST hop in `reference_chain` that
    /// defines the key — exactly the independent reference's pick (C-FT-11). If no
    /// hop defines it, the result must be the drift-G key literal.
    #[test]
    fn prop_live_resolution_matches_reference_first_defining_hop(
        // One bool per spine tag: does that locale's bundle define the key?
        defines in proptest::collection::vec(any::<bool>(), SPINE_TAGS.len()),
    ) {
        // The supported spine is the full ordered SPINE (HEAD = fr-CA).
        let supported_tags: Vec<String> = SPINE_TAGS.iter().map(|s| s.to_string()).collect();

        let root = tempfile::tempdir().expect("tempdir");
        let i18n = root.path().join("i18n");
        let key = "probe";
        // Plant the key ONLY at the selected hops, each with a distinct value.
        for (tag, &def) in SPINE_TAGS.iter().zip(defines.iter()) {
            if def {
                write_key(&i18n, tag, key, &format!("VAL-{tag}"));
            } else {
                // Materialize the dir with a DIFFERENT key so the locale's bundle
                // exists but does not define `probe` (covers the "bundle present,
                // key absent → next hop" path, not just "dir absent").
                write_key(&i18n, tag, "filler", "x");
            }
        }

        // Build the supported Locale list in spine order (HEAD = fr-CA).
        let locales: Vec<Locale> = supported_tags
            .iter()
            .map(|t| Locale::from_str(t).expect("parse spine tag"))
            .collect();
        let translator = FluentTranslator::from_bundles(&locales, &i18n)
            .expect("from_bundles parses the spine catalogs");
        install_translator(std::rc::Rc::new(translator));

        // The reference: first hop in the documented chain that defines the key.
        let chain = reference_chain(&supported_tags);
        let defines_set: std::collections::BTreeSet<&str> = SPINE_TAGS
            .iter()
            .zip(defines.iter())
            .filter(|&(_, &d)| d)
            .map(|(t, _)| *t)
            .collect();
        let expected: String = chain
            .iter()
            .find(|hop| defines_set.contains(hop.as_str()))
            .map(|hop| format!("VAL-{hop}"))
            .unwrap_or_else(|| key.to_string()); // drift-G key literal when none define it.

        let got = tr(key, &TranslationArgs::new()).into_owned();
        prop_assert_eq!(
            got,
            expected,
            "live resolution must equal the reference's first-defining-hop value \
             (chain = {:?}, defines = {:?})",
            chain,
            defines
        );
    }
}

// ── RESOLUTION ORACLE: app-over-crate priority over random root layouts. ──

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// For a randomized ordered set of roots, each of which independently may or
    /// may not define the key, the live resolution must equal the FIRST
    /// (highest-priority, lowest-index) root that defines it — the app-over-crate
    /// contract (C-FT-02 / C-FT-19). Each defining root tags its value with its own
    /// index so the winning root is identifiable. No defining root → drift-G key
    /// literal.
    #[test]
    fn prop_app_over_crate_first_defining_root_wins(
        // 1..=4 roots, each: does it define the key?
        defines in proptest::collection::vec(any::<bool>(), 1..=4),
    ) {
        let root = tempfile::tempdir().expect("tempdir");
        let key = "shared";
        // Build N independent root directories, each carrying en-US.
        let mut root_paths: Vec<std::path::PathBuf> = Vec::new();
        for (idx, &def) in defines.iter().enumerate() {
            let r = root.path().join(format!("root{idx}"));
            if def {
                write_key(&r, "en-US", key, &format!("ROOT-{idx}"));
            } else {
                // Materialize the locale dir with a different key (bundle present,
                // key absent → the resolver must walk to the next bundle).
                write_key(&r, "en-US", "other", "x");
            }
            root_paths.push(r);
        }

        let translator = FluentTranslator::from_roots(&[Locale::EN_US], &root_paths)
            .expect("from_roots parses the random root layout");
        install_translator(std::rc::Rc::new(translator));

        // Reference: the first (lowest-index) root that defines the key wins.
        let expected: String = defines
            .iter()
            .position(|&d| d)
            .map(|idx| format!("ROOT-{idx}"))
            .unwrap_or_else(|| key.to_string()); // none define it → drift-G literal.

        let got = tr(key, &TranslationArgs::new()).into_owned();
        prop_assert_eq!(
            got,
            expected,
            "app-over-crate: the FIRST (highest-priority) defining root must win \
             (defines = {:?})",
            defines
        );
    }
}

// ── DETERMINISM: repeated resolution is byte-identical (C-FT-06/C-FT-22). ──

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Two consecutive resolutions of the same key+args against the same installed
    /// translator are BYTE-IDENTICAL (deterministic resolution — CRATES.md:3132).
    #[test]
    fn prop_resolution_is_deterministic(
        name in "[A-Za-z]{1,8}",
        count in 0i64..1000,
    ) {
        let ftl = "\
welcome = Hi { $name }, you have { $count } items
";
        let root = tempfile::tempdir().expect("tempdir");
        let i18n = root.path().join("i18n");
        write_key_raw(&i18n, "en-US", ftl);

        let translator = FluentTranslator::from_bundles(&[Locale::EN_US], &i18n)
            .expect("from_bundles parses the catalog");
        install_translator(std::rc::Rc::new(translator));

        let mut args = TranslationArgs::new();
        args.set_str("name", name.clone());
        args.set_number("count", count);

        let first = tr("welcome", &args).into_owned();
        let second = tr("welcome", &args).into_owned();
        prop_assert_eq!(
            &first, &second,
            "repeated tr() of the same key+args must be byte-identical (deterministic)"
        );
        // And the resolved string is the FSI/PDI-isolated interpolation (sanity:
        // both args crossed and printed back).
        let expected = format!(
            "Hi \u{2068}{name}\u{2069}, you have \u{2068}{count}\u{2069} items"
        );
        prop_assert_eq!(first, expected, "interpolation with FSI/PDI isolation");
    }
}

/// Write `<root>/<locale>/app.ftl` with a raw body (multi-message catalogs).
fn write_key_raw(root: &Path, locale_dir: &str, body: &str) {
    let dir = root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(body.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush");
}
