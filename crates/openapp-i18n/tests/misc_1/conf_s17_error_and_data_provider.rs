//! §17 CONFORMANCE — `openapp-i18n` error surface (`src/error.rs`) + the
//! `BlobDataProvider` data-provider seam (`src/data_provider.rs`).
//!
//! ARCHITECTURE.md §17 (Internationalization & BiDi); CRATES.md Crate-18 block
//! (Result<Self> at :3061; LocaleService / negotiation determinism). Each
//! `#[test]` GREEN-asserts ONE discrete documented contract THROUGH THE PUBLIC
//! SURFACE — never reaching into private fields — per the openapp-model
//! `conf_*` idiom ("assert the behavioral consequence").
//!
//! Reachability findings (verified empirically, 2026-06-15, before authoring —
//! these CORRECT the module map's `#[non_exhaustive]` claim):
//!   * `I18nError` is `#[non_exhaustive]` (error.rs:24). Empirically this does
//!     NOT block an EXTERNAL crate (an integration test in `tests/` is a
//!     separate crate) from CONSTRUCTING its struct-variants with all fields
//!     named — all four construct + format here. `#[non_exhaustive]` ONLY forces
//!     an external `match` to carry a wildcard `_` arm (E0004), asserted in
//!     `nonexhaustive_forces_wildcard_arm_externally` below. So the exact-Display
//!     conformance lives HERE in `tests/`, not in an in-`src/` `#[cfg(test)]`
//!     module (production source is frozen this phase).
//!   * `data_provider::provider()` is `pub(crate)` (data_provider.rs:88) and the
//!     `data_provider` module is private (lib.rs:98) — an external test CANNOT
//!     call `provider()` directly. The seam is therefore exercised BEHAVIORALLY
//!     through the public `format::number::format` wrapper, which constructs a
//!     `DecimalFormatter` over `provider()` (number.rs:218-219).
//!
//! NO signals runtime is touched anywhere in this file (error.rs is pure;
//! data_provider only reads the embedded blob), so NO `on_main()` wrapper.

use std::error::Error as StdError;
use std::path::PathBuf;

use door::number::{format, NumberOptions};
use openapp_geo::Locale;
use openapp_i18n::I18nError;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

// ── I. I18nError — exact Display contract, one test per variant ──────────────

/// DOC: `I18nError::MissingCatalogDir { path }` Displays EXACTLY
/// "i18n catalog directory does not exist: <path.display()>"
/// (error.rs:60-66). Note the Display text is "does not exist" — the rustdoc
/// variant comment (error.rs:26) adds "on disk", but the Display string is the
/// contract and carries NO "on disk" suffix. (C-ERR-1)
#[test]
fn conf_err_missing_catalog_dir_exact_display() {
    let path = PathBuf::from("/tmp/openapp/i18n/zz");
    let err = I18nError::MissingCatalogDir { path: path.clone() };
    assert_eq!(
        err.to_string(),
        format!("i18n catalog directory does not exist: {}", path.display()),
        "MissingCatalogDir Display is the EXACT contract string (no `on disk` suffix)",
    );
    // Spell the literal out independently so a drift in the prose is also caught.
    assert_eq!(
        err.to_string(),
        "i18n catalog directory does not exist: /tmp/openapp/i18n/zz",
    );
}

/// DOC: `I18nError::Parse { path, message }` Displays EXACTLY
/// "failed to parse <path.display()>: <message>" — path-tagged so the offending
/// `.ftl` is nameable; a colon-space separates path and message (error.rs:67-69,
/// variant doc 31-38). (C-ERR-2)
#[test]
fn conf_err_parse_exact_display() {
    let path = PathBuf::from("i18n/fr/errors.ftl");
    let err = I18nError::Parse {
        path: path.clone(),
        message: "unexpected token at line 4".to_string(),
    };
    assert_eq!(
        err.to_string(),
        format!(
            "failed to parse {}: unexpected token at line 4",
            path.display()
        ),
        "Parse Display must be `failed to parse <path>: <message>` with a colon-space sep",
    );
    assert_eq!(
        err.to_string(),
        "failed to parse i18n/fr/errors.ftl: unexpected token at line 4",
    );
}

/// DOC: `I18nError::BundleBuild { locale, message }` Displays EXACTLY
/// "failed to build fluent bundle for <locale.as_bcp47()>: <message>" — the
/// locale term is rendered via `Locale::as_bcp47()` (the FULL canonical BCP-47
/// tag, e.g. "fr-FR"), NOT `Display`/`Debug` of `Locale` (error.rs:70-76;
/// openapp-geo locale.rs:185-189). (C-ERR-3)
#[test]
fn conf_err_bundle_build_renders_locale_via_as_bcp47() {
    // A region-bearing tag so the contract sharply distinguishes as_bcp47() (full
    // tag "fr-FR") from a language-only or Debug rendering.
    let locale = loc("fr-FR");
    assert_eq!(locale.as_bcp47(), "fr-FR", "ground-truth canonical tag");
    let err = I18nError::BundleBuild {
        locale: locale.clone(),
        message: "duplicate message id `greeting`".to_string(),
    };
    // (a) exact literal — pins the FULL canonical tag is present, no Debug wrapping.
    assert_eq!(
        err.to_string(),
        "failed to build fluent bundle for fr-FR: duplicate message id `greeting`",
    );
    // (b) channel-identity — the locale term equals as_bcp47() specifically (so a
    // regression to `{locale}`/`{locale:?}` is caught even if the tag round-trips).
    assert_eq!(
        err.to_string(),
        format!(
            "failed to build fluent bundle for {}: duplicate message id `greeting`",
            locale.as_bcp47()
        ),
    );
    // (c) it is NOT the Debug rendering of the Locale (the bug hypothesis).
    assert!(
        !err.to_string().contains(&format!("{locale:?}")),
        "BundleBuild must NOT render the locale via Debug; got `{err}`",
    );
}

/// DOC: `I18nError::WatcherInit { message }` Displays EXACTLY
/// "i18n hot-reload watcher init failed: <message>" (error.rs:77-79, variant
/// doc 47-54). (C-ERR-4)
#[test]
fn conf_err_watcher_init_exact_display() {
    let err = I18nError::WatcherInit {
        message: "inotify instance limit reached".to_string(),
    };
    assert_eq!(
        err.to_string(),
        "i18n hot-reload watcher init failed: inotify instance limit reached",
    );
}

/// DOC: `I18nError` is `#[derive(Debug)]` (error.rs:23) — every variant is
/// Debug-formattable (required so it works through `unwrap`/`expect`/`?` + trace
/// output). Asserts the Debug form is non-empty AND names the variant for each
/// of the four shipped variants. (C-ERR-5)
#[test]
fn conf_err_is_debug_for_all_variants() {
    let cases: [(I18nError, &str); 4] = [
        (
            I18nError::MissingCatalogDir {
                path: PathBuf::from("/x"),
            },
            "MissingCatalogDir",
        ),
        (
            I18nError::Parse {
                path: PathBuf::from("/y.ftl"),
                message: "m".into(),
            },
            "Parse",
        ),
        (
            I18nError::BundleBuild {
                locale: Locale::FR,
                message: "m".into(),
            },
            "BundleBuild",
        ),
        (
            I18nError::WatcherInit {
                message: "m".into(),
            },
            "WatcherInit",
        ),
    ];
    for (err, variant) in cases {
        let dbg = format!("{err:?}");
        assert!(
            dbg.contains(variant),
            "Debug of the {variant} variant must name it; got `{dbg}`",
        );
    }
}

/// DOC: `impl std::error::Error for I18nError` (error.rs:84) — the error
/// satisfies the `std::error::Error` bound so it composes with
/// `anyhow`/`Box<dyn Error>` + the `?` operator. Asserts via a trait-bound
/// function AND by boxing an instance into `Box<dyn std::error::Error>` (which
/// requires the impl) and reading its `Display` back through the trait object.
/// `source()` is the defaulted `None`. (C-ERR-6)
#[test]
fn conf_err_implements_std_error() {
    fn assert_is_error<E: StdError>() {}
    assert_is_error::<I18nError>();

    let boxed: Box<dyn StdError> = Box::new(I18nError::WatcherInit {
        message: "boom".to_string(),
    });
    assert_eq!(
        boxed.to_string(),
        "i18n hot-reload watcher init failed: boom",
        "Display flows through the Box<dyn Error> trait object",
    );
    assert!(
        boxed.source().is_none(),
        "the defaulted source() is None for this leaf error",
    );
}

/// DOC: `pub type Result<T> = core::result::Result<T, I18nError>`
/// (error.rs:86-88) — the alias resolves the CRATES.md:3061 `Result<Self>` spec
/// literal in `FluentTranslator::from_bundles` to `Result<_, I18nError>`.
/// Contract: `openapp_i18n::Result<T>` is the SAME type as
/// `core::result::Result<T, I18nError>` for any `T`. Pinned by type-identity:
/// a value of one type is ASSIGNED to the other (unifies only if identical), and
/// the `Err` payload is matched as `I18nError`. (C-ERR-7)
#[test]
fn conf_result_alias_is_core_result_with_i18nerror() {
    // Type-identity: a `core::result::Result<u32, I18nError>` value flows into an
    // `openapp_i18n::Result<u32>` binding with NO conversion — they must be the
    // identical type for this to compile.
    let made: core::result::Result<u32, I18nError> = Err(I18nError::WatcherInit {
        message: "x".into(),
    });
    let aliased: openapp_i18n::Result<u32> = made;
    // And the Err arm is matchable AS I18nError (the payload type is pinned).
    match aliased {
        Ok(_) => panic!("constructed the Err arm"),
        Err(e) => assert_eq!(e.to_string(), "i18n hot-reload watcher init failed: x"),
    }

    // The reverse assignment also unifies (identity is symmetric).
    let ok_alias: openapp_i18n::Result<&str> = Ok("hi");
    let ok_core: core::result::Result<&str, I18nError> = ok_alias;
    match ok_core {
        Ok(v) => assert_eq!(v, "hi"),
        Err(e) => panic!("constructed the Ok arm, got Err: {e}"),
    }
}

/// DOC: `I18nError` is `#[non_exhaustive]` (error.rs:24) — an EXTERNAL crate
/// cannot `match` it exhaustively without a wildcard `_` arm. This is the
/// load-bearing placement fact for the v0.1-stable surface: adding a 5th variant
/// later does NOT break external matchers that carry the wildcard. The four
/// CURRENT variants are still enumerated explicitly to document the shipped
/// surface; the `_` arm is what `#[non_exhaustive]` forces. (C-ERR-9)
#[test]
fn conf_err_nonexhaustive_forces_wildcard_arm_externally() {
    let err = I18nError::Parse {
        path: PathBuf::from("a.ftl"),
        message: "m".into(),
    };
    // This match COMPILES only because of the trailing `_` arm — removing it is
    // E0004 from an external crate (verified empirically). The four explicit arms
    // document the v0.1 surface.
    let tag = match err {
        I18nError::MissingCatalogDir { .. } => "missing",
        I18nError::Parse { .. } => "parse",
        I18nError::BundleBuild { .. } => "bundle",
        I18nError::WatcherInit { .. } => "watcher",
        _ => "unknown_future_variant",
    };
    assert_eq!(tag, "parse");
}

// ── II. BlobDataProvider seam — exercised BEHAVIORALLY via the public
//        `format::number::format` wrapper (provider() is pub(crate)). ─────────

/// DOC: `provider()` deserializes the committed `.postcard` blob without
/// panicking and backs a WORKING `DecimalFormatter` over the buffer-provider
/// path (data_provider.rs:88-96; number.rs:218-219 constructs the formatter via
/// `try_new_with_buffer_provider(&provider(), …)`). Asserting genuine CLDR
/// output (en grouping) proves the seam deserialized real data, not that "it
/// ran". (C-DP-3 / C-DP-7) GREEN proof of the §17/Q2 conformance leg.
#[test]
fn conf_provider_backs_working_en_decimal_formatter() {
    let en = loc("en");
    // 1,234,567 with en grouping — genuine CLDR decimal output. If provider()
    // panicked on deserialize, or the buffer-provider path were bypassed, this
    // public call could not produce the exact grouped string.
    let got = format(1_234_567.0, &en, NumberOptions::defaults());
    assert_eq!(
        got, "1,234,567",
        "the committed blob deserializes + backs a working en DecimalFormatter",
    );
}

/// DOC: the SAME committed blob backs locale-EXACT CLDR data for a non-Latin
/// numbering system — `ar-u-nu-arab` renders Arabic-Indic digits (U+0660…U+0669)
/// plus the U+066C thousands group mark. This pins that `provider()` hands the
/// formatter the genuine filtered CLDR symbols for `ar`, byte-for-byte
/// (data_provider.rs Q2; ground truth from spec_c4_number_format_cldr_table:230).
/// (C-DP-1 / C-DP-3)
#[test]
fn conf_provider_backs_arabic_indic_digits_for_ar() {
    let ar = loc("ar-u-nu-arab");
    let got = format(1_234_567.0, &ar, NumberOptions::defaults());
    assert_eq!(
        got, "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66C}\u{665}\u{666}\u{667}",
        "ar-u-nu-arab must render Arabic-Indic digits + U+066C group marks from the blob",
    );
}

/// DOC: the provider is cached in a `thread_local! OnceCell` (data_provider.rs
/// :58-64, :89-96) — the SECOND `provider()` call on the SAME thread takes the
/// cached `get()` path (`get_or_init` runs the deserialize closure at most once
/// per thread), and the cheap `.clone()` it returns (data_provider.rs:95) is
/// fully usable. Observable behaviorally: two same-thread public `format` calls
/// (each reaching `provider()`) on the same thread produce BYTE-IDENTICAL output.
/// (C-DP-5 / C-DP-6)
#[test]
fn conf_provider_oncecell_cache_returns_working_clone_on_repeat() {
    // Both calls run on this one cargo test thread → the first inits the OnceCell,
    // the second takes the cached path. Both must format identically (the cached
    // clone is a working provider, not a poisoned/empty one).
    let en = loc("en");
    let first = format(9_876_543.0, &en, NumberOptions::defaults());
    let second = format(9_876_543.0, &en, NumberOptions::defaults());
    assert_eq!(first, "9,876,543");
    assert_eq!(
        first, second,
        "the cached OnceCell provider clone backs identical CLDR output on the repeat call",
    );
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
