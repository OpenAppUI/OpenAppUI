//! INTENTIONAL RED (greenfield acceptance gate) — C2 CLDR plural selector, Arabic six-form
//! (CRATES.md:3131 test #2, runtime half).
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n C2 lands `crates/openapp-i18n/src/translator.rs` +
//! `fluent_translator.rs` + the `openapp-geo`/`tempfile` dev-dep edges, and C1 lands
//! `openapp_geo::Locale`.**
//!
//! Card: Phase5.0-i18n C2 (`Translator` trait + `FluentTranslator` + `install_translator`/`tr`
//! free-fn slot + `TranslationArgs` numeric values → `FluentValue::Number`). Registry:
//! docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//! Gap: crates/openapp-i18n/src/lib.rs:1-8 — the crate is the 8-line Phase-0 placeholder
//! (empty `[dependencies]` AND empty `[dev-dependencies]` at crates/openapp-i18n/Cargo.toml:12-17;
//! no `translator.rs`, no `fluent_translator.rs`, no `error.rs`; no `tr`/`install_translator`/
//! `Translator`/`FluentTranslator`/`TranslationArgs` public surface) and `openapp-geo` exports no
//! `Locale`.
//!
//! # is_red classification — is_red = false (greenfield / "coverage allowance")
//!
//! Per the Phase-0 investigation this is a **greenfield acceptance gate**, not a
//! behavioral-RED-against-live-code gate: `is_red = false`. Today this file does NOT COMPILE — the
//! production symbols it drives (`openapp_geo::Locale`, `openapp_i18n::{install_translator, tr,
//! FluentTranslator, TranslationArgs}`) and the `tempfile`/`openapp-geo` dev-dep edges all do not
//! exist yet (`openapp-i18n` is the 8-line Phase-0 placeholder, `src/lib.rs:1-8`). A witness that
//! names absent symbols fails to **compile** — a missing-symbol build break, which
//! WORKFLOW_PLANNING_GUIDE.md §"RED tests on main" forbids selling as a band-aid-immune behavioral
//! RED ("never a return-value/trace/NextWake proxy" requires a genuine downstream assertion, not a
//! compile error). So it is committed un-`#[ignore]`'d as the C2 maker's executable target: the
//! "does-not-compile-then-RED" state IS the greenfield-RED status (identical convention to the
//! sibling `spec_i18n_c2_translator_install_and_conformance.rs` and the C1
//! `spec_p5i18n_locale_service_signal_switch.rs`). C2 makes it COMPILE (adds the production surface
//! + dev-deps) AND green in the SAME landing; the maker greens it by landing the real wiring, never
//! by editing the test. The rich band-aid-immune contract below is the acceptance check the maker's
//! diff is reviewed against — and the assertion that either greens (correct wiring) or stays RED
//! (band-aid / wrong CLDR selection) the moment the file compiles.
//!
//! ── The contract this gate pins (band-aid-immune the instant it compiles) ─────────────────
//! This witness is the RUNTIME half of CRATES.md:3131 test #2 ("CLDR plural rules across the
//! 5 shipped locales … arabic's six-form plural matches CLDR"). The compile-time `tr!`-invocation
//! half (numeric-arg type-checking at macro expansion) belongs to C3. Here we drive the FULL
//! PRODUCTION lookup path — the same one C3's `tr!` expansion, C8's widget strings, and C9's
//! hot-reload all inherit — and assert the resolved STRING CONTENT:
//!
//!     install_translator(std::rc::Rc::new(FluentTranslator::from_bundles(&[AR, EN_US], <tempdir>/i18n)))
//!         → the thread_local owner-ThreadId-guarded REPLACEABLE slot
//!         → tr("inbox-count", args{count: <i64>})       // the free fn — NEVER an internal method
//!         → TranslationArgs → FluentArgs (count as FluentValue::Number)   // C2b conversion
//!         → FluentTranslator bundle resolution over real on-disk i18n/ar/app.ftl
//!         → fluent-bundle's `{ $count -> [zero|one|two|few|many|other] }` CLDR selector
//!         → resolved `Cow<'static, str>`                 // the observable
//!
//! WHY RED (genuine downstream assertion, band-aid-immune — AP#15):
//!   The observable is the EXACT resolved string read out of the production free fn `tr()`, NOT a
//!   return-value/trace/NextWake proxy and NOT any internal method. Two band-aid-immune properties:
//!
//!     (A) ARABIC SIX-FORM CLDR SELECTION. Arabic is the ONLY shipped locale exercising all six
//!         CLDR cardinal categories. The `ar/app.ftl` catalog carries `inbox-count` keyed ONLY by
//!         the six CLDR category KEYWORDS (`[zero] [one] [two] [few] [many] *[other]`) — NO exact
//!         `[N]` integer branches — so the ONLY way to pick the right arm is to run the count
//!         through fluent-bundle's CLDR plural-category selector (the transitive `intl-pluralrules`
//!         path; Q5: no DIRECT `intl-pluralrules` edge). The six probe counts map, by the published
//!         Arabic CLDR cardinal rules, to SIX DISTINCT categories:
//!             count 0  → zero   (n == 0)
//!             count 1  → one    (n == 1)
//!             count 2  → two    (n == 2)
//!             count 5  → few    (n % 100 ∈ 3..=10)
//!             count 11 → many   (n % 100 ∈ 11..=99)
//!             count 100→ other  (n % 100 == 0, falls through to *[other])
//!         The test asserts each of the six returns its category's DISTINCT Arabic string, AND that
//!         the six are pairwise distinct. A stub that returns the key, a constant, the source
//!         message, or that hard-codes en-style one/other (collapsing zero/two/few/many) FAILS:
//!         e.g. count==2 must be the `[two]` dual ("رسالتان"), not the `[other]` arm.
//!     (B) THE NUMBER REACHES FLUENT AS A NUMBER. The `[few]`/`[many]`/`[other]` arms interpolate
//!         `{ $count }` back into the string, so the resolved text for count==5 must CONTAIN "5"
//!         (and 11→"11", 100→"100"). This proves `TranslationArgs`'s numeric value crossed the
//!         C2b boundary as a `FluentValue::Number` that BOTH (a) drove the CLDR selector and
//!         (b) printed back into the pattern. A conversion that dropped the numeric value, or
//!         shipped it as a bare `FluentValue::String("5")` (which the CLDR selector cannot
//!         categorise — a string arg yields `other` regardless), FAILS the category assertions.
//!
//!   And the EN cross-check pins the contract from the other side: English CLDR has exactly the
//!   `one`/`other` pair, so the SAME six probe counts against `en/app.ftl` collapse to exactly TWO
//!   distinct strings — count==1 → the `[one]` arm, every other count → the `*[other]` arm. A
//!   resolver that ignored the locale's CLDR rules (e.g. always used Arabic rules, or always used
//!   exact-integer matching) would not produce exactly-two distinct English strings.
//!
//! All assertions read REAL on-disk catalogs this test writes into a `tempfile` tempdir, so the
//! witness cannot be band-aided by an in-memory shim that skips the `.ftl` parse / bundle-build /
//! `TranslationArgs`→`FluentArgs` / `format_pattern` path C2b must wire.
//!
//! GREENS ON: C2b's `FluentTranslator` `.ftl` parse/resolution PLUS the `TranslationArgs`→`FluentArgs`
//! numeric conversion (count as `FluentValue::Number`) inside `FluentTranslator::translate`, reached
//! through C2a's `install_translator` slot + free-fn `tr()`. No production file OUTSIDE
//! crates/openapp-i18n changes (greenfield wiring); prereqs consumed = C0 (fluent "0.17" pin; the
//! DIRECT `intl-pluralrules` pin at root Cargo.toml is DROPPED per Q5 — fluent-bundle keeps its own
//! transitive pluralizer for `.ftl` selectors) + C1 (`openapp_geo::Locale` + the Q4
//! `to_langid(&Locale)` bridge that keys each bundle's CLDR plural rules to the right locale).
//!
//! AP#18 REVERT-REPLAY: once C2 greens this, reverting C2b's `FluentValue::Number` conversion (so the
//! count crosses as a string, or not at all) must re-RED it — the Arabic categories collapse to
//! `other` and the `{ $count }` interpolations vanish. Reverting C2a's free-fn slot re-REDs it too
//! (the `tr` symbol disappears). Greenability is structural: `install_translator`→slot→
//! `FluentTranslator::translate`→fluent CLDR selector terminates exactly in the `Cow<str>` read here.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions (collapsing
//! two CLDR categories to the same Arabic string destroys the six-form band-aid immunity). It is an
//! intentional RED acceptance gate on `main` and STAYS RED until C2 lands the real wiring; its RED
//! status is NOT a CI failure to "fix" by editing the test (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main are the point").

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};

use std::io::Write as _;

// ── The Arabic catalog: `inbox-count` keyed ONLY by the six CLDR category KEYWORDS. ──
// Deliberately NO exact `[0]`/`[1]`/`[2]` integer branches — that forces resolution through
// fluent-bundle's CLDR plural-category selector rather than exact-value matching. Mirrors
// docs/I18N.md §3's `i18n/ar/app.ftl` example (with the `[0]` exact branch removed so the `zero`
// CLDR category, not an exact match, carries count==0). The `{ $count }` in few/many/other proves
// the number is interpolated back. Each category's string is DISTINCT (the band-aid immunity).
const AR_FTL: &str = "\
inbox-count = { $count ->
    [zero]  لا توجد رسائل غير مقروءة.
    [one]   لديك رسالة واحدة غير مقروءة.
    [two]   لديك رسالتان غير مقروءتين.
    [few]   لديك { $count } رسائل غير مقروءة.
    [many]  لديك { $count } رسالة غير مقروءة.
   *[other] لديك { $count } رسالة.
}
";

// ── The English catalog: the `one`/`other` pair (English CLDR cardinal has exactly two). ──
const EN_FTL: &str = "\
inbox-count = { $count ->
    [one]   You have one unread message.
   *[other] You have { $count } unread messages.
}
";

// Expected Arabic resolved string per CLDR category. The `{ $count }`-bearing arms include the
// interpolated count (proving the number reached fluent AS A NUMBER and printed back).
// fluent-bundle 0.16 isolates EVERY `VariableReference` placeable by AST type — `{ $count }` is
// wrapped in FSI (U+2068) … PDI (U+2069) exactly like `{ $name }`, regardless of the value's
// runtime type (Number vs String). (Empirically verified against this fluent version: the witness
// author's earlier premise that numbers are a "builtin type" emitted WITHOUT isolates does not hold
// — fluent isolates at the placeable AST node, not the resolved value. `set_use_isolating` is
// bundle-wide and intentionally LEFT ON: it is OpenApp's non-optional BiDi correctness goal, and
// the sibling `spec_i18n_c2_translator_install_and_conformance.rs` pins the SAME isolates for its
// `{ $name }` placeable — so the marks are re-blessed into these constants, not switched off.)
// The isolates wrap ONLY the interpolated digits; each category's surrounding Arabic prose is still
// DISTINCT, so the six-form CLDR band-aid immunity is fully preserved.
const AR_ZERO: &str = "لا توجد رسائل غير مقروءة."; // count 0  → [zero]
const AR_ONE: &str = "لديك رسالة واحدة غير مقروءة."; // count 1  → [one]
const AR_TWO: &str = "لديك رسالتان غير مقروءتين."; // count 2  → [two]  (dual)
const AR_FEW_5: &str = "لديك \u{2068}5\u{2069} رسائل غير مقروءة."; // count 5  → [few]  (FSI 5 PDI)
const AR_MANY_11: &str = "لديك \u{2068}11\u{2069} رسالة غير مقروءة."; // count 11 → [many] (FSI 11 PDI)
const AR_OTHER_100: &str = "لديك \u{2068}100\u{2069} رسالة."; // count 100 → *[other] (FSI 100 PDI)

const EN_ONE: &str = "You have one unread message."; // count 1 → [one]
                                                     // `{N}` is the per-count placeholder for the FSI/PDI-isolated interpolated number; the English test
                                                     // fills it with `\u{2068}<n>\u{2069}` (matching what fluent emits). Every other count → *[other].
const EN_OTHER_TMPL: &str = "You have {N} unread messages.";

/// Write a real on-disk `i18n/<locale>/app.ftl` so the production
/// `FluentTranslator::from_bundles` walks `i18n/<locale>/*.ftl` (I18N.md:77). An in-memory shim
/// that skips the parse/bundle-build path cannot satisfy this.
fn write_catalog(i18n_root: &std::path::Path, locale_dir: &str, body: &str) {
    let dir = i18n_root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create i18n/<locale> dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(body.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush app.ftl");
}

/// Build `TranslationArgs` carrying a single numeric `count`. The numeric setter is the
/// band-aid-immune lever: C2b must convert this to `FluentValue::Number` so it BOTH drives the
/// CLDR plural-category selector AND interpolates back into `{ $count }`. (Parallels the sibling
/// `set_str` in spec_i18n_c2_translator_install_and_conformance.rs.)
fn count_args(count: i64) -> TranslationArgs {
    let mut args = TranslationArgs::new();
    args.set_number("count", count);
    args
}

/// ARABIC SIX-FORM — the core CRATES.md:3131 assertion. Install a translator over the on-disk
/// `ar`/`en-US` catalogs, then resolve `inbox-count` for the six probe counts through the FREE FN
/// `tr()` and assert each hits its DISTINCT CLDR-category Arabic string.
#[test]
fn arabic_inbox_count_resolves_six_distinct_cldr_categories_through_tr() {
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let i18n = root.path().join("i18n");
    write_catalog(&i18n, "ar", AR_FTL);
    write_catalog(&i18n, "en-US", EN_FTL);

    // Drive the FULL production path: from_bundles → install_translator (slot) → free-fn tr.
    // `Locale::AR` is the const constructor DECISIONS.md Q1 names; C1 lands it in `openapp-geo`.
    let translator = FluentTranslator::from_bundles(&[Locale::AR, Locale::EN_US], &i18n)
        .expect("FluentTranslator::from_bundles parses the real on-disk ar/app.ftl");
    install_translator(std::rc::Rc::new(translator));

    // count 0 → CLDR `zero` (not the en-style `other`).
    assert_eq!(
        tr("inbox-count", &count_args(0)).as_ref(),
        AR_ZERO,
        "Arabic count==0 must select the CLDR `[zero]` arm via fluent's plural selector"
    );
    // count 1 → CLDR `one`.
    assert_eq!(
        tr("inbox-count", &count_args(1)).as_ref(),
        AR_ONE,
        "Arabic count==1 must select the CLDR `[one]` arm"
    );
    // count 2 → CLDR `two` (the Arabic dual — absent from English, the discriminating form).
    assert_eq!(
        tr("inbox-count", &count_args(2)).as_ref(),
        AR_TWO,
        "Arabic count==2 must select the CLDR `[two]` dual arm — NOT `other`; \
         a resolver using en-style one/other rules collapses this and fails"
    );
    // count 5 → CLDR `few` (n % 100 ∈ 3..=10) AND interpolates "5".
    assert_eq!(
        tr("inbox-count", &count_args(5)).as_ref(),
        AR_FEW_5,
        "Arabic count==5 must select the CLDR `[few]` arm and interpolate the number 5 \
         (proving count crossed as FluentValue::Number, not a bare string)"
    );
    // count 11 → CLDR `many` (n % 100 ∈ 11..=99) AND interpolates "11".
    assert_eq!(
        tr("inbox-count", &count_args(11)).as_ref(),
        AR_MANY_11,
        "Arabic count==11 must select the CLDR `[many]` arm and interpolate the number 11"
    );
    // count 100 → CLDR `other` (n % 100 == 0 falls through to *[other]) AND interpolates "100".
    assert_eq!(
        tr("inbox-count", &count_args(100)).as_ref(),
        AR_OTHER_100,
        "Arabic count==100 must fall through to the `*[other]` arm and interpolate the number 100"
    );

    // BAND-AID IMMUNITY: the six resolved strings are pairwise DISTINCT. A stub that returns the
    // key, a constant, or collapses categories cannot produce six distinct Arabic strings.
    let six = [
        tr("inbox-count", &count_args(0)).into_owned(),
        tr("inbox-count", &count_args(1)).into_owned(),
        tr("inbox-count", &count_args(2)).into_owned(),
        tr("inbox-count", &count_args(5)).into_owned(),
        tr("inbox-count", &count_args(11)).into_owned(),
        tr("inbox-count", &count_args(100)).into_owned(),
    ];
    for i in 0..six.len() {
        for j in (i + 1)..six.len() {
            assert_ne!(
                six[i], six[j],
                "Arabic CLDR categories {i} and {j} resolved to the SAME string — the six-form \
                 band-aid immunity is destroyed; a category-collapsing mutant is undetectable"
            );
        }
    }
}

/// ENGLISH CROSS-CHECK — the SAME six probe counts against the `en` catalog collapse to exactly
/// the CLDR `one`/`other` PAIR. This pins that the selector is LOCALE-AWARE: it uses English CLDR
/// rules for the en bundle, not Arabic rules and not exact-integer matching. The `en` bundle is
/// reached by installing a translator whose FIRST (highest-priority) locale is `en-US`, so the
/// active resolution uses the English plural rules.
#[test]
fn english_inbox_count_resolves_exactly_the_one_other_pair() {
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let i18n = root.path().join("i18n");
    write_catalog(&i18n, "en-US", EN_FTL);
    write_catalog(&i18n, "ar", AR_FTL);

    // en-US first → English CLDR plural rules drive the selector for this translator.
    let translator = FluentTranslator::from_bundles(&[Locale::EN_US, Locale::AR], &i18n)
        .expect("FluentTranslator::from_bundles parses the real on-disk en-US/app.ftl");
    install_translator(std::rc::Rc::new(translator));

    // count 1 → the `[one]` arm.
    assert_eq!(
        tr("inbox-count", &count_args(1)).as_ref(),
        EN_ONE,
        "English count==1 must select the `[one]` arm"
    );

    // Every other probe count → the `*[other]` arm, with the number interpolated. English CLDR has
    // NO zero/two/few/many categories, so 0/2/5/11/100 ALL land on `other` (each printing its own
    // count). This is the locale-awareness discriminator: Arabic split these into 5 distinct
    // categories; English collapses them to one template.
    for n in [0_i64, 2, 5, 11, 100] {
        // fluent-bundle isolates the interpolated `{ $count }` placeable in FSI (U+2068) …
        // PDI (U+2069) — fill `{N}` with the isolate-wrapped number, matching what fluent emits.
        let expected = EN_OTHER_TMPL.replace("{N}", &format!("\u{2068}{n}\u{2069}"));
        assert_eq!(
            tr("inbox-count", &count_args(n)).as_ref(),
            expected,
            "English count=={n} must select the `*[other]` arm and interpolate {n} \
             (English CLDR has only one/other — no zero/two/few/many)"
        );
    }

    // The DISTINCTNESS contract from the English side: across the six probe counts there are
    // exactly TWO distinct CLDR forms — the `one` string, and the `other` template (which varies
    // only by the interpolated number). Strip the digits to collapse the `other` instances, then
    // the set has exactly two members: the `[one]` arm and the digit-free `*[other]` shape.
    let shapes: std::collections::BTreeSet<String> = [0_i64, 1, 2, 5, 11, 100]
        .iter()
        .map(|&n| {
            tr("inbox-count", &count_args(n))
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect::<String>()
        })
        .collect();
    assert_eq!(
        shapes.len(),
        2,
        "English `inbox-count` over six counts must reduce to exactly TWO CLDR shapes \
         (one + other); got {} distinct shapes: {:?}",
        shapes.len(),
        shapes
    );
}
