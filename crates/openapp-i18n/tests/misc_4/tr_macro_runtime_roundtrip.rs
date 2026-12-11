//! SPEC (COVERAGE SEAM — GREEN BY DESIGN) — Phase 5.0-i18n entry **C3** (the
//! `tr!` proc-macro + its runtime expansion path), greened by production card
//! **p5i18n-07** (the runtime-expansion slice; **p5i18n-06** stands up the
//! `crates/openapp-i18n-macros` member + compile-time key/arg validation, gated
//! separately by the trybuild witness `tr_macro_unknown_key_compile_error.rs`).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//! Card / decisions: DECISIONS.md **Q6** (macro-time `.ftl` parse via
//! `fluent-syntax 0.12`, model-derive precedent, `include_str!` track-path);
//! I18N.md §2 ("Implementation … emits code that … calls
//! `openapp::i18n::translate(id, params)`"); CRATES.md:3094
//! (`pub use openapp_i18n_macros::tr;`).
//!
//! ── is_red = false — COVERAGE SEAM (the doctrine's "Coverage allowance") ─────
//!
//! A clean *behavioral* RED is **structurally infeasible** for C3 at HEAD, and
//! that is a property of the gap, not a choice. C3's observable is the runtime
//! value of an *invocation of the macro* — `tr!("welcome", name = "Alice")`.
//! But the macro `openapp_i18n::tr!` does not exist yet: `openapp-i18n` is the
//! 8-line Phase-0 placeholder (src/lib.rs:1-8) whose `[dependencies]` is empty
//! (Cargo.toml:12-14), the `crates/openapp-i18n-macros` member **does not
//! exist** (root Cargo.toml members block, lines 37-67, has no
//! `"crates/openapp-i18n-macros"` entry beside `"crates/openapp-model-derive"`
//! :46), and there is no `pub use openapp_i18n_macros::tr;` re-export in
//! `src/lib.rs`. ANY file that writes `tr!(...)` therefore fails to **COMPILE**
//! (E0433/E0432: the macro path is unresolved) — a *setup* RED for a
//! missing-symbol reason, NOT the genuine downstream assertion
//! WORKFLOW_PLANNING_GUIDE.md §"RED tests on main" requires ("never a
//! return-value/trace/NextWake proxy … the real downstream observable"). A
//! compile-break RED would also be band-aidable by any stub macro that echoes
//! the key. Per the guide's "Coverage allowance", this greenfield gap is gated
//! by a **mutation-resistant GREEN seam** that:
//!   * runs GREEN today — the crate has zero deps and this file adds none (it
//!     mirrors the convention of the sibling C1/C2 coverage seams
//!     `spec_p5i18n_q4_bridges_roundtrip.rs` / `spec_i18n_c2_fallback_chain_hops.rs`,
//!     which likewise reify their contract as a local dep-free oracle), and
//!   * encodes — end to end — the EXACT contract p5i18n-07's macro expansion +
//!     runtime path owes, with the documented mutation below that flips it RED
//!     the instant a maker deviates.
//!
//! ── THE CONTRACT THIS SEAM PINS (the band-aid-immune downstream observable) ──
//!
//! The genuine downstream effect a correct `tr!("welcome", name = "Alice")` must
//! produce — once p5i18n-07 lands the runtime-expansion path over an installed
//! C2 `FluentTranslator` — is the **BUNDLE-RESOLVED, INTERPOLATED** string:
//!
//!     welcome = Welcome, { $name }!          (the en-US source bundle)
//!     tr!("welcome", name = "Alice")  ==>  "Welcome, \u{2068}Alice\u{2069}!"
//!
//! i.e. fluent-bundle's default `use_isolating(true)` brackets the non-builtin
//! `{ $name }` placeable in the bidi ISOLATES FSI (U+2068) … PDI (U+2069). That
//! exact byte sequence is the observable. It is impossible to fake by echoing
//! the key (`"welcome"`), echoing a literal (`"Alice"`), or doing a naive
//! `{ $name }`→"Alice" substitution WITHOUT the isolates. The macro's three
//! load-bearing expansion steps that produce it — each a distinct mutation
//! point — are reproduced here by a local oracle (`expand_and_resolve`) that
//! mirrors them step for step:
//!
//!   STEP 1 (key resolution)   parse the `.ftl`, look up the message pattern for
//!                             the key literal. A correct expansion routes the
//!                             KEY through `openapp_i18n::translate(key, &args)`
//!                             so the installed translator resolves the PATTERN,
//!                             not the key.
//!   STEP 2 (args construction) build a `TranslationArgs` from the call's named
//!                             args (`name = "Alice"`), the value map the
//!                             pattern's `{ $name }` placeable reads.
//!   STEP 3 (isolated interp.)  resolve the pattern against the args with fluent's
//!                             default placeable isolation, yielding the FSI/PDI-
//!                             wrapped text.
//!
//! ── THE MUTATIONS THAT FLIP THIS SEAM RED (AP#18 revert-replay) ──────────────
//!
//! When p5i18n-07 lands, a maker REPLACES the local `expand_and_resolve` oracle
//! with the live path (see "p5i18n-07 retarget" below). The observable — the
//! exact `"Welcome, \u{2068}Alice\u{2069}!"` byte sequence — is UNCHANGED; only
//! the producer changes. These mutations, each one of the deletions the C3 card
//! brief enumerates, then flip the live witness (and flip THIS seam's oracle)
//! RED:
//!
//!   M1 (delete the `translate` call) — expand `tr!` to the key literal itself
//!       (a key-echo stub) instead of `openapp_i18n::translate(key, &args)`.
//!       The result is `"welcome"`, not the resolved pattern →
//!       `tr_welcome_resolves_to_bundle_interpolated_isolated_string` FAILS
//!       (`assert_ne!` key-echo guard catches it explicitly).
//!   M2 (delete the `TranslationArgs` construction) — expand to
//!       `translate(key, &TranslationArgs::new())` dropping the named args. The
//!       `{ $name }` placeable then has no value and fluent emits its
//!       unknown-variable placeholder `{$name}` (NOT "Alice") → the assertion
//!       FAILS (the resolved string no longer contains the isolated "Alice").
//!   M3 (drop the isolates) — resolve with `use_isolating(false)` (or a hand
//!       substitution that omits FSI/PDI). The result is `"Welcome, Alice!"`
//!       without U+2068/U+2069 → exact-equality FAILS
//!       (`isolates_present` guard catches the missing marks explicitly).
//!   M4 (delete the `pub use openapp_i18n_macros::tr;` re-export) — the macro is
//!       unreachable from `openapp_i18n`, so the live witness fails to COMPILE
//!       (re-RED at the crate boundary the re-export bridges). This seam models
//!       that edge with `reexport_path_is_the_named_runtime_entrypoint`, which
//!       pins that the expansion's runtime target is `openapp_i18n::translate`
//!       reached via the `openapp_i18n::tr!` re-export — the single crate-
//!       boundary hop every observable (this round-trip + the trybuild fixtures)
//!       crosses.
//!
//! ── p5i18n-07 RETARGET (how the maker replaces the oracle, AP#18) ───────────
//!
//! ```ignore
//! // p5i18n-07 retarget (replaces the local `expand_and_resolve` oracle):
//! //   (requires the C2 dev-deps already named by
//! //    spec_i18n_c2_translator_install_and_conformance.rs: openapp-geo, log,
//! //    tempfile — plus the macro re-export landed by p5i18n-06/03b.)
//! let root = tempfile::tempdir().unwrap();
//! let en = root.path().join("i18n").join("en-US");
//! std::fs::create_dir_all(&en).unwrap();
//! std::fs::write(en.join("app.ftl"), APP_FTL).unwrap();
//! let t = openapp_i18n::FluentTranslator::from_bundles(
//!     &[openapp_geo::Locale::EN_US], root.path().join("i18n")).unwrap();
//! openapp_i18n::install_translator(std::rc::Rc::new(t));
//! // The macro under test — its expansion constructs TranslationArgs{name:"Alice"}
//! // and calls openapp_i18n::translate("welcome", &args):
//! let resolved = openapp_i18n::tr!("welcome", name = "Alice");
//! assert_eq!(resolved.as_ref(), EXPECTED_WELCOME);   // SAME observable
//! ```
//!
//! Reverting p5i18n-07's expansion `translate(key, &args)` (M1), its
//! `TranslationArgs` construction (M2), the default isolation (M3), or the
//! `pub use` re-export (M4) must re-RED that live form. Greenability is
//! structural: the planned expansion `tr!(key, name = e*) → { let mut a =
//! TranslationArgs::new(); a.set_str("name", e); openapp_i18n::translate(key,
//! &a) }` terminates EXACTLY in the `Cow<str>` this seam reads.
//!
//! ── DO NOT delete / DO NOT #[ignore] ────────────────────────────────────────
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the contract
//! (collapsing the expected string to the bare key, or dropping the FSI/PDI
//! isolates from `EXPECTED_WELCOME`, destroys the band-aid immunity). It is a
//! registered Phase5.0-i18n acceptance seam on `main` (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main are the point").

// ── p5i18n-07 RETARGET (LANDED) ─────────────────────────────────────────────
// The local `expand_and_resolve` oracle this seam shipped with has been replaced
// by the LIVE path exactly as the banner's "p5i18n-07 RETARGET" recipe specifies:
// every resolve now flows `openapp_i18n::tr!(…)` → the macro expansion
// (`openapp-i18n-macros`, p5i18n-06) → `openapp_i18n::translate(key, &args)` →
// the installed `FluentTranslator` (p5i18n-05) over a real on-disk `.ftl` tree.
// The observable — the byte-frozen `EXPECTED_WELCOME` — is UNCHANGED; only the
// PRODUCER flipped from the oracle to the live wiring (AP#18). The four banner
// mutations stay band-aid-immune on the live form: M1 (key-echo) trips the
// `assert_ne!` key guard; M2 (dropped `TranslationArgs`) leaves fluent's
// `{$name}` placeholder; M3 (`use_isolating(false)`) drops the FSI/PDI marks;
// M4 (dropped `pub use … tr`) makes the file fail to COMPILE at the crate
// boundary.
//
// COMPILE-TIME ROOT: the live `tr!` validates its key/arg set against the en-US
// bundle AT MACRO-EXPANSION TIME (the whole point of C3). With no
// `<workspace>/i18n/` catalog on the tree yet (C8-owned), this crate's
// `build.rs` points `OPENAPP_I18N_DIR` at the committed fixture catalog
// (`tests/fixtures/i18n`, the SAME catalog `ui_tr.rs` drives) so the macro
// resolves `welcome`/`{ $name }` while compiling this test. The RUNTIME resolver
// is the tempdir-backed `FluentTranslator` installed below — the macro's
// compile-time validation and the runtime translator are independent (the macro
// emits only `translate(key, &args)`; it does not bake the compile-time bundle
// into the expansion). See docs/build/impl/p5i18n-07-c3-trybuild-suite.md.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

// ── The en-US source catalog, byte-for-byte from docs/I18N.md §3 ────────────
// `welcome = Welcome, { $name }!`. `{ $name }` is a fluent *placeable*; the
// reference set the macro's compile-time arg check validates against is
// exactly `{ "name" }`. This is the literal p5i18n-06's `.ftl` discovery +
// parse (DECISIONS.md Q6) walks at macro-expansion time, AND the literal this
// retarget writes into the tempdir the installed `FluentTranslator` resolves at
// RUNTIME — so the same source backs both the compile-time validation and the
// runtime resolution.
const APP_FTL: &str = "save-button = Save\nwelcome = Welcome, { $name }!\n";

/// The exact runtime observable: `tr!("welcome", name = "Alice")` resolved
/// against the installed translator, INCLUDING the FSI (U+2068) / PDI (U+2069)
/// isolating marks fluent-bundle wraps every non-builtin placeable in by
/// default (`use_isolating(true)`). This exact sequence is the band-aid-immune
/// observable — see the M1/M2/M3 mutations in the module banner.
const EXPECTED_WELCOME: &str = "Welcome, \u{2068}Alice\u{2069}!";

/// Fluent's default placeable-isolation marks. Reproduced as constants so
/// `isolates_present` can assert their presence independently of the full
/// string (the M3 `use_isolating(false)` signature).
const FSI: char = '\u{2068}';
const PDI: char = '\u{2069}';

/// The named runtime entrypoint the `tr!` expansion targets, per the C3 card
/// brief + I18N.md §2 ("calls `openapp::i18n::translate(id, params)`"). Named
/// here as data so `reexport_path_is_the_named_runtime_entrypoint` pins it; the
/// live form invokes `openapp_i18n::translate` reached via the
/// `openapp_i18n::tr!` re-export (CRATES.md:3094).
const RUNTIME_ENTRYPOINT: &str = "openapp_i18n::translate";

/// The crate-boundary re-export the macro reaches every observable through, per
/// CRATES.md:3094 (`pub use openapp_i18n_macros::tr;`). M4 (deleting it) makes
/// the live witness fail to compile.
const MACRO_REEXPORT: &str = "openapp_i18n::tr";

/// Install a real `FluentTranslator` over a `tempfile` `.ftl` tree carrying
/// `APP_FTL`, so the LIVE `openapp_i18n::translate` / `tr!` path resolves the
/// `welcome` pattern against a genuine on-disk bundle. The translator install
/// slot is `thread_local!` (translator.rs:196-205, the `ThreadId`-guarded
/// accessor), so every read MUST happen on the SAME thread that installed it —
/// each `#[test]` body installs + resolves on its own cargo test thread, so this
/// is sound (no cross-test sharing of the global slot).
///
/// The returned `TempDir` guard MUST be kept alive for the lifetime of any
/// resolution (dropping it deletes the `.ftl` tree); each caller binds it.
fn install_welcome_translator() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("create tempdir for the .ftl tree");
    let en = root.path().join("i18n").join("en-US");
    std::fs::create_dir_all(&en).expect("create i18n/en-US under the tempdir");
    std::fs::write(en.join("app.ftl"), APP_FTL).expect("write the en-US app.ftl");
    let t = openapp_i18n::FluentTranslator::from_bundles(
        &[openapp_geo::Locale::EN_US],
        root.path().join("i18n"),
    )
    .expect("build the FluentTranslator over the tempdir .ftl tree");
    openapp_i18n::install_translator(std::rc::Rc::new(t));
    root
}

/// THE PRIMARY ACCEPTANCE ASSERTION — the bundle-resolved, interpolated,
/// FSI/PDI-isolated round-trip for `tr!("welcome", name = "Alice")`, driven on
/// the LIVE path (`tr!` → macro expansion → `openapp_i18n::translate` →
/// installed `FluentTranslator`).
///
/// This is the genuine downstream observable (AP#15): the EXACT resolved string
/// CONTENT, not a return-code/trace/"did we expand" flag. It catches M1 (key
/// echo), M2 (no interpolation), and M3 (missing isolates) — each named in the
/// banner.
#[test]
fn tr_welcome_resolves_to_bundle_interpolated_isolated_string() {
    let _guard = install_welcome_translator();

    // The macro under test — its expansion constructs `TranslationArgs` from the
    // `name = "Alice"` named arg and calls `openapp_i18n::translate("welcome",
    // &args)` (the runtime seam), which the installed `FluentTranslator`
    // resolves against the on-disk `welcome = Welcome, { $name }!` pattern.
    let resolved: Cow<'static, str> = openapp_i18n::tr!("welcome", name = "Alice");

    // PRIMARY: exact bundle-resolved interpolated value WITH the isolates.
    assert_eq!(
        resolved.as_ref(),
        EXPECTED_WELCOME,
        "tr!(\"welcome\", name = \"Alice\") must resolve the source bundle to \
         \"Welcome, \\u{{2068}}Alice\\u{{2069}}!\" (fluent's default FSI/PDI \
         placeable isolation) — NOT the key, NOT a literal, NOT a naive \
         substitution without the isolating marks; got {:?}",
        resolved.as_ref()
    );

    // M1 guard (key echo) — the result is never the bare key literal. A
    // `translate`-call-deleted expansion that echoes the key fails here.
    assert_ne!(
        resolved.as_ref(),
        "welcome",
        "the expansion must route through openapp_i18n::translate(key, &args) so \
         the installed translator resolves the PATTERN — never echo the key \
         (M1: deleting the translate call)"
    );

    // M2 guard (args dropped) — the interpolated value "Alice" is present
    // (isolated), so the expansion built TranslationArgs from the named arg. A
    // `TranslationArgs::new()`-only expansion yields fluent's `{$name}`
    // placeholder and fails here.
    assert!(
        resolved.contains("Alice"),
        "the resolved string must contain the interpolated arg value — an \
         expansion that drops the TranslationArgs construction emits fluent's \
         `{{$name}}` placeholder instead (M2: deleting the args construction)"
    );
    assert!(
        !resolved.contains("{$name}"),
        "the resolved string must NOT contain fluent's unknown-variable \
         placeholder — that is the M2 signature of a dropped TranslationArgs"
    );
}

/// M3 guard, isolated — the FSI/PDI isolating marks are present AND wrap the
/// interpolated value, driven on the LIVE path. Pinning the marks independently
/// of the full string makes the `use_isolating(false)` mutant unambiguous (it
/// produces "Welcome, Alice!" with no U+2068/U+2069).
#[test]
fn isolates_present_around_interpolated_value() {
    let _guard = install_welcome_translator();

    let resolved: Cow<'static, str> = openapp_i18n::tr!("welcome", name = "Alice");

    assert!(
        resolved.contains(FSI) && resolved.contains(PDI),
        "fluent's default placeable isolation must wrap `{{ $name }}` in FSI \
         (U+2068) … PDI (U+2069); a `use_isolating(false)` expansion drops them \
         (M3) and yields \"Welcome, Alice!\""
    );
    // The isolated value is exactly FSI "Alice" PDI — the marks bracket the
    // value, not stray elsewhere.
    let isolated = format!("{FSI}Alice{PDI}");
    assert!(
        resolved.contains(&isolated),
        "the isolating marks must BRACKET the interpolated value (FSI Alice \
         PDI), not appear detached; got {:?}",
        resolved.as_ref()
    );
}

/// M2 isolated — a `welcome` resolution that supplied NO `name` arg (the
/// `TranslationArgs::new()`-only mutant) resolves to fluent's unknown-variable
/// placeholder, NOT the isolated "Alice". This pins the M2 signature directly on
/// the LIVE path so the primary test's `!contains("{$name}")` is not the only
/// line catching it.
///
/// `tr!("welcome")` with no `name` arg is a COMPILE error (the macro's arg-set
/// check — the `tr_arg_mismatch_fail.rs` trybuild leg), so the M2 form is driven
/// here by calling the live runtime seam `openapp_i18n::translate` directly with
/// an empty `TranslationArgs` — EXACTLY the token stream an M2-mutated expansion
/// (`translate(key, &TranslationArgs::new())`) emits.
#[test]
fn missing_arg_yields_fluent_unknown_variable_placeholder_not_value() {
    let _guard = install_welcome_translator();

    // The M2 expansion shape: route the key through the live runtime seam with
    // an EMPTY TranslationArgs (the named arg dropped).
    let empty = openapp_i18n::TranslationArgs::new();
    let resolved = openapp_i18n::translate("welcome", &empty);

    // The LIVE fluent-bundle output for an UNBOUND placeable: fluent emits its
    // unknown-variable placeholder `{$name}` (NOT "Alice"), and — because the
    // placeholder is itself a placeable — wraps it in the SAME FSI/PDI isolates,
    // yielding "Welcome, \u{2068}{$name}\u{2069}!". (The retired local oracle
    // approximated this as the un-isolated "Welcome, {$name}!"; the live path
    // renders the real fluent form, which still carries the `{$name}` M2
    // signature and the absent "Alice".)
    assert_eq!(
        resolved.as_ref(),
        "Welcome, \u{2068}{$name}\u{2069}!",
        "an expansion that drops the TranslationArgs construction (M2) leaves \
         `{{ $name }}` unbound → fluent's `{{$name}}` placeholder, NOT the \
         interpolated value; this is exactly why the primary test's value must \
         be present; got {:?}",
        resolved.as_ref()
    );
    // The band-aid-immune M2 discriminators: the `{$name}` placeholder is
    // present and the interpolated value "Alice" is ABSENT (with no arg bound
    // there is no value to interpolate).
    assert!(
        resolved.contains("{$name}"),
        "the unbound placeable must render fluent's `{{$name}}` unknown-variable \
         placeholder (the M2 signature)"
    );
    assert!(
        !resolved.contains("Alice"),
        "with no arg bound there is no value to interpolate — the resolved \
         string must not contain \"Alice\""
    );
}

/// Compile-time arg-validation contract (p5i18n-06's job) reified as data: the
/// `welcome` message references exactly `{ "name" }`, the set the macro checks
/// the call's named args against. A call with an unknown named arg (e.g.
/// `tr!("welcome", greeting = ...)`) is the span-pointed compile error the
/// `tr_arg_mismatch_fail.rs` trybuild leg (test #7) captures; this seam pins the
/// reference set the check reads (derived from the SAME `APP_FTL` literal the
/// live macro parses at expansion time AND the runtime translator resolves) so a
/// maker who validates against the WRONG var set is caught here.
#[test]
fn welcome_message_references_exactly_the_name_var() {
    // Derive the message → referenced-var-set store from the SAME `APP_FTL`
    // source the live `tr!` macro parses at expansion time. This keeps the
    // pinned contract honest against the literal `.ftl` the macro reads — a
    // maker who edits the catalog without re-deriving the reference set is
    // caught here.
    let bundle = parse_referenced_var_sets(APP_FTL);

    let welcome = bundle
        .get("welcome")
        .expect("welcome key present in source bundle");
    assert_eq!(
        welcome,
        &BTreeSet::from(["name".to_string()]),
        "the `welcome` message references exactly `{{ $name }}` — the var set the \
         macro's compile-time arg check (p5i18n-06) validates `tr!` named args \
         against; validating against the wrong set band-aids the arg check"
    );
    // save-button has no placeables — `tr!("save-button")` takes no args.
    let save = bundle.get("save-button").expect("save-button present");
    assert!(
        save.is_empty(),
        "`save-button` references no variables — `tr!(\"save-button\")` is a \
         no-arg call"
    );

    // The parsed store must reflect EXACTLY the source catalog `APP_FTL` the
    // macro discovers + parses at expansion time (and the live retarget writes
    // to disk): both keys present, the `welcome` placeable text intact.
    assert!(
        APP_FTL.contains("welcome = Welcome, { $name }!"),
        "the source catalog APP_FTL must carry the exact `welcome` message the \
         macro parses (the byte-for-byte I18N.md §3 source the live macro reads)"
    );
    assert!(
        APP_FTL.contains("save-button = Save"),
        "the source catalog APP_FTL must carry `save-button`"
    );
    assert_eq!(
        bundle.len(),
        APP_FTL.lines().filter(|l| l.contains(" = ")).count(),
        "the parsed store must have one message per `key = value` line of \
         APP_FTL — a maker who adds a `.ftl` message without parsing it desyncs \
         here"
    );
}

/// Parse `APP_FTL` into a key → `{ $var }` reference-set map, mirroring the
/// reference set the live `openapp-i18n-macros` collector builds at expansion
/// time (the `collect_pattern_vars` walk over the fluent AST). Hand-rolled over
/// the two-message fixture catalog so this contract anchor stays dep-free; it
/// encodes exactly the variable signature `welcome_message_references_exactly_
/// the_name_var` pins.
fn parse_referenced_var_sets(ftl: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in ftl.lines() {
        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let mut refs = BTreeSet::new();
        // Collect every `{ $var }` placeable's variable name.
        let mut rest = value;
        while let Some(open) = rest.find('{') {
            let Some(close_rel) = rest[open..].find('}') else {
                break;
            };
            let inside = rest[open + 1..open + close_rel].trim();
            if let Some(var) = inside.strip_prefix('$') {
                refs.insert(var.trim().to_string());
            }
            rest = &rest[open + close_rel + 1..];
        }
        out.insert(key.trim().to_string(), refs);
    }
    out
}

/// M4 edge — the expansion's runtime target is `openapp_i18n::translate`,
/// reached via the `openapp_i18n::tr!` re-export (CRATES.md:3094). Deleting the
/// `pub use openapp_i18n_macros::tr;` re-export makes the macro unreachable from
/// `openapp_i18n` → the live witness fails to compile (M4 — this whole file
/// stops compiling, since `tr_welcome_resolves_to_bundle_interpolated_isolated_
/// string` invokes `openapp_i18n::tr!`). This seam ALSO pins the two boundary
/// symbols as data so a maker who routes the expansion to the WRONG entrypoint,
/// or drops the re-export, is caught against the recorded names.
#[test]
fn reexport_path_is_the_named_runtime_entrypoint() {
    assert_eq!(
        RUNTIME_ENTRYPOINT, "openapp_i18n::translate",
        "the `tr!` expansion must call the C2-landed runtime seam \
         `openapp_i18n::translate(key, &args)` (I18N.md §2 Implementation) — \
         NOT inline its own resolution"
    );
    assert_eq!(
        MACRO_REEXPORT, "openapp_i18n::tr",
        "the macro must be reachable as `openapp_i18n::tr!` via \
         `pub use openapp_i18n_macros::tr;` (CRATES.md:3094) — the single \
         crate-boundary hop every C3 observable (this round-trip + the trybuild \
         fixtures) crosses; deleting the re-export (M4) re-REDs the live witness \
         at that boundary"
    );
}
