//! Phase5.0-i18n · C2 (translator) — per-key fallback-chain HOP-ORDER witness,
//! RETARGETED TO THE LIVE PATH at p5i18n-05.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md  (card C2 — `Translator` /
//! `FluentTranslator` / catalog-bundle resolution / fallback chain).
//!
//! ── Retarget note (p5i18n-05) ────────────────────────────────────────────────────────
//!
//! At plan time this file was a GREEN coverage seam (`is_red = false`) gating on a LOCAL
//! reference walker (`resolve_fallback` over `const FixtureLocale`s) — a clean behavioral
//! RED was infeasible because the production surface (`FluentTranslator::from_bundles`,
//! `install_translator`, `tr`, `openapp_geo::Locale`) did not exist. p5i18n-05 lands it, so
//! per the in-file retarget recipe THIS file is now wired onto the real
//! `from_bundles → install_translator → tr` path: it writes four real `i18n/<locale>/app.ftl`
//! catalogs to a `tempfile` tempdir, builds
//! `FluentTranslator::from_bundles(&[fr-CA, fr, de, en-US], ftl_dir)`, installs it (the
//! requested/active locale is the HEAD of the list = `fr-CA`), and reads each hop's distinct
//! string back through the FREE FN `tr`. The local oracle is DELETED; the OBSERVABLE is the
//! resolved `Cow<'static, str>` CONTENT out of the production path — band-aid-immune (AP#15).
//!
//! ── What this seam pins (the executable acceptance contract for C2) ───────────────────
//!
//! The I18N.md:68 fallback chain is an ORDERED four-hop walk:
//!
//!   requested locale → language-only fallback → app default → `en-US`
//!
//! ## Band-aid immunity — the PER-HOP-DISTINCT fixture
//!
//! Four REAL fixture locales — `fr-CA` (requested), `fr` (language-only), `de` (app
//! default), `en-US` (terminal) — each carry the SAME key `greeting` with a DISTINCT
//! string, and each `only-at-*` key is planted at EXACTLY ONE hop. Any mutant that SKIPS a
//! hop (falls through past `fr` to `de`) or REORDERS hops (checks `en-US` before the app
//! default) returns the WRONG distinct string and the assertion fails. Distinctness at
//! every hop is precisely the band-aid immunity (AP#15): the observable is the resolved
//! string's CONTENT, not a "did we fall back" flag.
//!
//! ## The mutations that flip this seam RED (AP#18 revert-replay)
//!
//!  M1 (skip the language-only hop): `only-at-language-only` then falls through to the app
//!      default `de` → `language_only_hop_distinct` FAILS.
//!  M2 (reorder app-default / en-US): `only-at-app-default` then returns the English
//!      terminal string → `app_default_hop_distinct` FAILS.
//!  M3 (collapse to requested-or-terminal): both middle-hop tests FAIL.
//!  M4 (wrong terminal): the en-US hop returning the key literal for a key it DOES carry →
//!      `en_us_terminal_hop_distinct` FAILS (the I18N.md:68 "never return the message ID"
//!      clause / drift-G made executable).
//!
//! Reverting C2's per-key fallback loop in `translate()` (e.g. "requested, else en-US")
//! re-REDs the middle-hop tests; reverting the slot/free-fn (`tr`) re-REDs all of them.
//!
//! DO-NOT delete this file. DO-NOT `#[ignore]` it. DO-NOT weaken the per-hop-distinct
//! fixture (collapsing two hops to the same string destroys the band-aid immunity). It is a
//! registered Phase5.0-i18n acceptance seam.

use std::io::Write as _;
use std::path::Path;
use std::str::FromStr as _;

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};

// ── The four REAL fixture catalogs of the I18N.md:68 chain ──────────────────────────────
// Hop 1 (requested): fr-CA. Hop 2 (language-only): fr. Hop 3 (app default): de. Hop 4
// (terminal): en-US. The SAME key `greeting` carries a DISTINCT string at EACH hop (the
// band-aid immunity). Each `only-at-*` key is present at EXACTLY ONE hop, so resolving it
// from the fr-CA-headed chain forces the walk to traverse to precisely that hop.

const FR_CA_FTL: &str = "\
greeting = Bonjour du Canada français
only-at-requested = Présent seulement au fr-CA demandé
";

const FR_FTL: &str = "\
greeting = Bonjour du français générique
only-at-language-only = Présent seulement au fr générique
";

// App default is `de` — deliberately NOT a French descendant, so resolving a
// French-requested key here proves the chain reaches the app default rather than stopping
// at the language-only hop.
const DE_FTL: &str = "\
greeting = Hallo von der App-Standardsprache
only-at-app-default = Nur in der App-Standardsprache de vorhanden
";

const EN_US_FTL: &str = "\
greeting = Hello from the en-US terminal fallback
only-at-en-us = Present only at the en-US terminal hop
";

/// Write a real on-disk `i18n/<locale>/app.ftl` so the production
/// `FluentTranslator::from_bundles` walks `i18n/<locale>/*.ftl` (I18N.md:77).
fn write_catalog(i18n_root: &Path, locale_dir: &str, body: &str) {
    let dir = i18n_root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create i18n/<locale> dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(body.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush app.ftl");
}

/// Build + install a `FluentTranslator` whose fallback spine is, in I18N.md:68 order,
/// `fr-CA` (requested) → `fr` (language-only) → `de` (app default) → `en-US` (terminal).
/// The HEAD of the locale list is the requested/active locale, so the production
/// per-key fallback walk derives the deeper hops from it. Returns the tempdir guard
/// (kept alive so the on-disk `.ftl` survives the resolution calls).
fn install_fr_ca_chain() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let i18n = root.path().join("i18n");
    write_catalog(&i18n, "fr-CA", FR_CA_FTL);
    write_catalog(&i18n, "fr", FR_FTL);
    write_catalog(&i18n, "de", DE_FTL);
    write_catalog(&i18n, "en-US", EN_US_FTL);

    let fr_ca = Locale::from_str("fr-CA").expect("parse fr-CA");
    let fr = Locale::from_str("fr").expect("parse fr");
    let de = Locale::DE;
    let en_us = Locale::EN_US;
    let translator = FluentTranslator::from_bundles(&[fr_ca, fr, de, en_us], &i18n)
        .expect("FluentTranslator::from_bundles parses the four on-disk catalogs");
    install_translator(std::rc::Rc::new(translator));
    root
}

/// HOP 1 — requested locale. A key present at `fr-CA` resolves to the requested locale's
/// distinct string; the walk stops at hop 1.
#[test]
fn requested_hop_distinct() {
    let _root = install_fr_ca_chain();
    assert_eq!(
        tr("only-at-requested", &TranslationArgs::new()).as_ref(),
        "Présent seulement au fr-CA demandé",
        "a key present at the REQUESTED fr-CA hop must resolve to fr-CA's distinct string \
         (hop 1 of the I18N.md:68 chain)"
    );
}

/// HOP 2 — language-only fallback (`fr-CA` → `fr`). The key is ABSENT at `fr-CA` and
/// present at `fr`; the walk must fall through hop 1 to hop 2 and return `fr`'s distinct
/// string — NOT the app default `de`. M1 (delete the language-only arm) flips this RED.
#[test]
fn language_only_hop_distinct() {
    let _root = install_fr_ca_chain();
    assert_eq!(
        tr("only-at-language-only", &TranslationArgs::new()).as_ref(),
        "Présent seulement au fr générique",
        "a key present ONLY at the language-only `fr` hop must resolve there (hop 2), not \
         fall through to the app default — skipping the language-only hop returns the wrong \
         distinct string"
    );
}

/// HOP 3 — app default (`de`). The key is absent at `fr-CA` and `fr`, present at the `de`
/// app default; the walk reaches hop 3 BEFORE the en-US terminal. M2 (reorder
/// `AppDefault`/`EnUs`) returns the en-US string and flips this RED.
#[test]
fn app_default_hop_distinct() {
    let _root = install_fr_ca_chain();
    assert_eq!(
        tr("only-at-app-default", &TranslationArgs::new()).as_ref(),
        "Nur in der App-Standardsprache de vorhanden",
        "a key present ONLY at the app-default `de` hop must resolve there (hop 3), consulted \
         BEFORE the en-US terminal — reordering the en-US hop ahead of the app default \
         returns the wrong distinct string"
    );
}

/// HOP 4 — `en-US` terminal. The key is absent at the three earlier hops and present only
/// at `en-US`; the walk reaches the terminal hop and returns its distinct string — NOT the
/// key literal. M4 (return `key` instead) flips this RED — the I18N.md:68 "never return the
/// message id in release" clause (drift G) made executable.
#[test]
fn en_us_terminal_hop_distinct() {
    let _root = install_fr_ca_chain();
    let resolved = tr("only-at-en-us", &TranslationArgs::new());
    assert_eq!(
        resolved.as_ref(),
        "Present only at the en-US terminal hop",
        "a key present ONLY at the en-US terminal hop must resolve to en-US's distinct string \
         (hop 4) — not the message id literal"
    );
    // And the key literal is NOT what a present key returns.
    assert_ne!(
        resolved.as_ref(),
        "only-at-en-us",
        "the en-US terminal must return the translated string, never the raw message id, for \
         a key the terminal bundle DOES carry"
    );
}

/// The full ORDERED walk: the SAME key `greeting` is carried at EVERY hop with a distinct
/// value, so the requested fr-CA value (hop 1) wins when every hop defines the key — the
/// real-world case. This catches a mutant that gets each isolated hop right but resolves
/// the PRIORITY wrong when several hops all carry the key.
#[test]
fn shared_key_resolves_highest_priority_hop_in_order() {
    let _root = install_fr_ca_chain();
    assert_eq!(
        tr("greeting", &TranslationArgs::new()).as_ref(),
        "Bonjour du Canada français",
        "with `greeting` at every hop, the requested fr-CA value wins (hop 1)"
    );
}

/// Belt-and-suspenders: the four fixture `greeting` strings are pairwise DISTINCT, so a
/// hop-skip / reorder mutant CANNOT be masked by two hops sharing a string. Guards the
/// band-aid immunity of the fixture itself (no translator needed — pure fixture invariant).
#[test]
fn fixture_greeting_strings_are_pairwise_distinct() {
    let greetings = [
        "Bonjour du Canada français",
        "Bonjour du français générique",
        "Hallo von der App-Standardsprache",
        "Hello from the en-US terminal fallback",
    ];
    for i in 0..greetings.len() {
        for j in (i + 1)..greetings.len() {
            assert_ne!(
                greetings[i], greetings[j],
                "fixture hop {i} and hop {j} share a `greeting` string — the per-hop-distinct \
                 band-aid immunity (AP#15) is destroyed; a hop-skip/reorder mutant could no \
                 longer be detected"
            );
        }
    }
    // Each catalog literally carries its distinct `greeting` (guards a fixture edit that
    // drops a hop's greeting).
    assert!(FR_CA_FTL.contains("Bonjour du Canada français"));
    assert!(FR_FTL.contains("Bonjour du français générique"));
    assert!(DE_FTL.contains("Hallo von der App-Standardsprache"));
    assert!(EN_US_FTL.contains("Hello from the en-US terminal fallback"));
}
