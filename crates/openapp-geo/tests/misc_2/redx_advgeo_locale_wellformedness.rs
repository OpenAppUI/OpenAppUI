//! RED witnesses — `openapp_geo::Locale`'s BCP-47 parser accepts tags that are
//! not well-formed (wrong subtag ORDER, DUPLICATE script/region), and then its
//! typed accessors silently disagree with the canonical tag it stored.
//!
//! `locale.rs`'s own contract says the `FromStr` path performs "an RFC 5646 ABNF
//! subtag split" and that malformed shapes "all yield this error rather than a
//! lenient best-effort tag". But RFC 5646's `langtag` ABNF fixes both the order
//! and the multiplicity:
//!
//! ```text
//! langtag = language ["-" script] ["-" region] *("-" variant) ...
//! ```
//!
//! — at most **one** script, at most **one** region, script strictly before
//! region. The parser classifies each subtag independently by shape
//! (`classify_subtag`) and only *records* the first script / first region, so a
//! second one, or one in the wrong position, is neither rejected nor recorded —
//! it is silently carried in the canonical tag as an unclassified subtag.
//!
//! Measured (all ACCEPTED at HEAD):
//!
//! ```text
//! "en-US-Latn"      -> tag "en-US-Latn"      script ""     region "US"
//! "sr-Cyrl-Latn"    -> tag "sr-Cyrl-Latn"    script "Cyrl" region ""
//! "en-US-GB"        -> tag "en-US-GB"        script ""     region "US"
//! "en-Latn-Cyrl-US" -> tag "en-Latn-Cyrl-US" script "Latn" region "US"
//! "de-DE-DE-DE"     -> tag "de-DE-DE-DE"     script ""     region "DE"
//! ```
//!
//! # Why the divergence is the load-bearing half
//!
//! `Locale` is the framework-wide canonical locale carrier at the bottom of the
//! dependency graph, and it exposes two views of the same value: the tag
//! (`as_bcp47`, what gets persisted / logged / sent to the OS) and the typed
//! subtags (`language`/`script`/`region`, what `openapp-i18n` negotiates and
//! resolves layout direction on). For a well-formed tag those two views agree.
//! For these accepted-but-malformed tags they do not: `"en-US-Latn"` persists as
//! a tag naming the Latin script while every accessor-driven consumer sees no
//! script at all. Two subsystems reading the same `Locale` reach different
//! conclusions, with no error anywhere.
//!
//! `Locale::from_bcp47` makes this reachable from untrusted input by design — it
//! is the documented infallible "I have a string, give me a locale" entry point,
//! so an OS-supplied or config-file locale string lands here without the caller
//! ever seeing a `ParseLocaleError`.
//!
//! # What held up (checked, not defective)
//!
//! The parser is solid against the inputs that usually break hand-rolled tag
//! parsers: empty / all-dash / stray-dash input, a 300-char and a 9-char primary
//! subtag, non-ASCII (`"日本語"`, `"en-ÜS"`, an emoji region, a combining
//! accent, Turkish dotless I), an embedded NUL, a bare `"x"`, privateuse-only
//! `"x-whatever"`, and a leading singleton `"u-co-phonebk"` are each rejected
//! with a specific reason and **no panic**. Case canonicalization is idempotent
//! on every input tried, including the malformed ones. `titlecase`'s
//! `get_mut(0..1)` is safe because `classify_subtag` admits only 4-ALPHA ASCII
//! to the `Script` arm. This witness is narrow on purpose: the defect is subtag
//! grammar, not input hardening.

use openapp_geo::Locale;

/// Rebuild the tag the accessors describe, so it can be compared against the
/// canonical tag the parser actually stored.
fn accessor_view(l: &Locale) -> String {
    let mut s = l.language().to_string();
    if !l.script().is_empty() {
        s.push('-');
        s.push_str(l.script());
    }
    if !l.region().is_empty() {
        s.push('-');
        s.push_str(l.region());
    }
    s
}

/// **RED (L-1).** A region before a script violates the `langtag` ABNF order and
/// must be rejected.
#[test]
fn l1_region_before_script_must_be_rejected() {
    let parsed = "en-US-Latn".parse::<Locale>();
    assert!(
        parsed.is_err(),
        "\"en-US-Latn\" puts the region before the script, which RFC 5646's \
         langtag ABNF forbids; it parsed to tag {:?} with script {:?} / region \
         {:?}",
        parsed.as_ref().map(|l| l.as_bcp47().to_string()),
        parsed.as_ref().map(|l| l.script().to_string()),
        parsed.as_ref().map(|l| l.region().to_string()),
    );
}

/// **RED (L-2).** At most one script subtag is well-formed.
#[test]
fn l2_duplicate_script_must_be_rejected() {
    let parsed = "sr-Cyrl-Latn".parse::<Locale>();
    assert!(
        parsed.is_err(),
        "\"sr-Cyrl-Latn\" carries TWO script subtags; it parsed to tag {:?} \
         (script {:?}) — the second script is silently retained in the tag but \
         invisible to every accessor",
        parsed.as_ref().map(|l| l.as_bcp47().to_string()),
        parsed.as_ref().map(|l| l.script().to_string()),
    );
}

/// **RED (L-3).** At most one region subtag is well-formed.
#[test]
fn l3_duplicate_region_must_be_rejected() {
    for tag in ["en-US-GB", "en-US-419", "de-DE-DE-DE"] {
        let parsed = tag.parse::<Locale>();
        assert!(
            parsed.is_err(),
            "{tag:?} carries more than one region subtag; it parsed to tag {:?} \
             (region {:?})",
            parsed.as_ref().map(|l| l.as_bcp47().to_string()),
            parsed.as_ref().map(|l| l.region().to_string()),
        );
    }
}

/// **RED (L-4).** The load-bearing consequence, stated independently of the
/// grammar: whatever the parser accepts, the canonical tag and the typed
/// accessors must describe the SAME locale. Any subtag the parser keeps in the
/// tag but does not classify breaks that.
#[test]
fn l4_canonical_tag_and_accessors_must_not_diverge() {
    let mut diverged: Vec<String> = Vec::new();
    for tag in [
        "en-US",
        "sr-Cyrl-RS",
        "zh-Hant-TW", // well-formed controls
        "en-US-Latn",
        "sr-Cyrl-Latn",
        "en-US-GB",
        "en-Latn-Cyrl-US",
        "de-DE-DE-DE",
    ] {
        // Use the infallible entry point — the one an OS/config-supplied string
        // reaches, where the caller never sees a ParseLocaleError.
        let l = Locale::from_bcp47(tag);
        let stored = l.as_bcp47().to_string();
        let view = accessor_view(&l);
        if stored != view {
            diverged.push(format!("{tag:?}: tag {stored:?} vs accessors {view:?}"));
        }
    }
    assert!(
        diverged.is_empty(),
        "the canonical tag and the typed accessors describe different locales \
         for {} input(s) — one subsystem persists/logs the tag while another \
         negotiates on the accessors, and they disagree with no error raised:\n  {}",
        diverged.len(),
        diverged.join("\n  ")
    );
}

/// **CONTROL (must stay GREEN).** Well-formed tags canonicalize correctly and
/// self-consistently, so a fix that simply tightens the parser into rejecting
/// everything is caught.
#[test]
fn c_control_wellformed_tags_still_parse_and_agree() {
    for (input, tag, lang, script, region) in [
        ("en-US", "en-US", "en", "", "US"),
        ("EN-us", "en-US", "en", "", "US"),
        ("sr-cyrl-rs", "sr-Cyrl-RS", "sr", "Cyrl", "RS"),
        ("zh-hant-tw", "zh-Hant-TW", "zh", "Hant", "TW"),
        ("fr", "fr", "fr", "", ""),
        ("de-DE-u-co-phonebk", "de-DE-u-co-phonebk", "de", "", "DE"),
        ("en-x-private", "en-x-private", "en", "", ""),
    ] {
        let l = input
            .parse::<Locale>()
            .unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        assert_eq!(l.as_bcp47(), tag, "{input:?} canonical tag");
        assert_eq!(l.language(), lang, "{input:?} language");
        assert_eq!(l.script(), script, "{input:?} script");
        assert_eq!(l.region(), region, "{input:?} region");
        // Canonicalization is idempotent.
        let again = l.as_bcp47().parse::<Locale>().expect("reparse");
        assert_eq!(again.as_bcp47(), tag, "{input:?} idempotence");
    }
}
