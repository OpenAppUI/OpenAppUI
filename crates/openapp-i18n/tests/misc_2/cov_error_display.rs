//! COVERAGE — `openapp-i18n :: error.rs` (0% line state: NOTHING exercises the
//! `Display` arms or variants) + the `data_provider.rs` BLOB-presence /
//! buffer-provider seam beyond the format::number C4 tables.
//!
//! Idiom: openapp-model `*_gap_witnesses.rs` — each test drives a SPECIFIC
//! reachable line/branch and asserts the STRONG behavioral oracle (exact bytes /
//! exact U+FFFD substitution / exact band), never "it ran". Lines/branches
//! targeted, per the module map's coverage_gaps:
//!
//!   - error.rs:60-66 — `MissingCatalogDir` Display arm (+ empty-path edge).
//!   - error.rs:67-69 — `Parse` Display arm (path.display() semantics, incl. the
//!     NON-UTF8 lossy U+FFFD substitution + empty-message edge).
//!   - error.rs:70-76 — `BundleBuild` Display arm: the `as_bcp47()` rendering
//!     channel for region-bearing, language-only, and extension-bearing tags.
//!   - error.rs:77-79 — `WatcherInit` Display arm (+ empty-message edge).
//!   - error.rs:23 — `#[derive(Debug)]` round-trip carries field payloads.
//!   - error.rs:84 — `impl std::error::Error` (source()==None, ?-composition).
//!   - error.rs:88 — `Result<T>` alias on the Ok path (T != ()).
//!   - data_provider.rs:50-56 — `BLOB` is non-empty + within the C5 16KiB..3MiB
//!     band (the same on-disk artifact `include_bytes!` embeds), and behaviorally
//!     backs a working formatter for ALL FIVE shipped locales over the SAME blob.
//!
//! NO signals runtime is touched (error.rs is pure, data_provider only reads the
//! embedded blob), so NO `on_main()`.
//!
//! NOTE (deliberate coverage limit, NOT a gap to force-green): the `.expect()`
//! corrupt-blob panic message at data_provider.rs:91-93 is UNREACHABLE for the
//! genuine committed artifact — exercising it would need a corruption fixture +
//! a private hook into `provider()`, neither of which exists. It is correctly
//! left uncovered; see the file-tail report.

use std::error::Error as StdError;
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use door::number::{format, NumberOptions};
use openapp_geo::Locale;
use openapp_i18n::I18nError;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

// ── error.rs:60-66 — MissingCatalogDir Display arm ───────────────────────────

/// Drives the `MissingCatalogDir` Display arm for a deep multi-segment path AND
/// the empty-path edge. Oracle: EXACT string, prefix-pinned, and proves the
/// path is rendered via `path.display()` (no quotes — distinguishes from
/// `{path:?}`).
#[test]
fn missing_catalog_dir_display_paths() {
    let deep = PathBuf::from("/Users/x/proj/i18n/sr-Cyrl-RS");
    let e = I18nError::MissingCatalogDir { path: deep.clone() };
    assert_eq!(
        e.to_string(),
        "i18n catalog directory does not exist: /Users/x/proj/i18n/sr-Cyrl-RS",
    );
    // Empty path → trailing space then nothing (path.display() of "" is empty).
    let empty = I18nError::MissingCatalogDir {
        path: PathBuf::new(),
    };
    assert_eq!(
        empty.to_string(),
        "i18n catalog directory does not exist: ",
        "empty PathBuf renders as the empty string after the colon-space",
    );
    // NOT the Debug quote-escaped form `"..."`.
    assert!(
        !e.to_string().contains('"'),
        "path is rendered via Display, not Debug quoting",
    );
}

// ── error.rs:67-69 — Parse Display arm (path.display() semantics) ─────────────

/// Drives the `Parse` Display arm + pins `path.display()` SEMANTICS for a
/// NON-UTF8 path: an invalid byte (0xFF) is LOSSILY substituted with U+FFFD (the
/// Unicode replacement char), exactly as `path.display()` does — NOT the
/// quote-escaped `{path:?}` form. Empirically verified: the Display contains
/// U+FFFD. This is the bug-hypothesis guard against a refactor to `{path:?}`.
#[cfg(unix)]
#[test]
fn parse_display_nonutf8_path_uses_lossy_u_fffd() {
    let p = PathBuf::from(OsStr::from_bytes(b"/tmp/\xFFcat.ftl"));
    let e = I18nError::Parse {
        path: p.clone(),
        message: "Expected a message body".to_string(),
    };
    let got = e.to_string();
    // Must equal the `path.display()` rendering, not a Debug-quoted form.
    assert_eq!(
        got,
        format!("failed to parse {}: Expected a message body", p.display()),
    );
    assert!(
        got.contains('\u{FFFD}'),
        "non-UTF8 byte must lossily substitute U+FFFD (path.display() semantics); got `{got}`",
    );
    // `{path:?}` would quote-escape with a leading `"` — assert that did NOT happen.
    assert!(
        !got.contains("\"/tmp"),
        "Parse must use path.display(), NOT the Debug `{{path:?}}` quoting; got `{got}`",
    );
}

/// Windows twin of the test above (Windows-port Wave 0, build-03): the
/// non-UTF-8 `OsStr` on Windows is a lone UTF-16 surrogate; `path.display()`
/// substitutes U+FFFD for it exactly as for the invalid byte on Unix.
#[cfg(windows)]
#[test]
fn parse_display_nonutf8_path_uses_lossy_u_fffd_windows() {
    use std::os::windows::ffi::OsStringExt;
    let mut wide: Vec<u16> = "C:\\tmp\\".encode_utf16().collect();
    wide.push(0xD800);
    wide.extend("cat.ftl".encode_utf16());
    let p = PathBuf::from(std::ffi::OsString::from_wide(&wide));
    let e = I18nError::Parse {
        path: p.clone(),
        message: "Expected a message body".to_string(),
    };
    let got = e.to_string();
    assert_eq!(
        got,
        format!("failed to parse {}: Expected a message body", p.display()),
    );
    assert!(
        got.contains('\u{FFFD}'),
        "lone surrogate must lossily substitute U+FFFD (path.display() semantics); got `{got}`",
    );
    assert!(
        !got.contains("\"C:"),
        "Parse must use path.display(), NOT the Debug `{{path:?}}` quoting; got `{got}`",
    );
}

/// Drives the `Parse` arm with an empty message — the colon-space is still
/// present, the message segment is just empty (no defensive trimming).
#[test]
fn parse_display_empty_message_keeps_colon_space() {
    let e = I18nError::Parse {
        path: PathBuf::from("a.ftl"),
        message: String::new(),
    };
    assert_eq!(e.to_string(), "failed to parse a.ftl: ");
}

// ── error.rs:70-76 — BundleBuild Display arm (as_bcp47 channel) ───────────────

/// Drives the `BundleBuild` arm across region-bearing, language-only, and
/// `-u-nu`-extension-bearing tags. Oracle: the locale term ALWAYS equals
/// `locale.as_bcp47()` (the full canonical tag), proving the rendering channel
/// is `as_bcp47()` — never `{locale}`/`{locale:?}`.
#[test]
fn bundle_build_display_renders_full_canonical_tag() {
    let cases: [(&str, &str); 4] = [
        (
            "en-US",
            "failed to build fluent bundle for en-US: dup id `x`",
        ),
        ("fr", "failed to build fluent bundle for fr: dup id `x`"),
        (
            "sr-Cyrl-RS",
            "failed to build fluent bundle for sr-Cyrl-RS: dup id `x`",
        ),
        (
            "ar-u-nu-arab",
            "failed to build fluent bundle for ar-u-nu-arab: dup id `x`",
        ),
    ];
    for (tag, expected) in cases {
        let locale = loc(tag);
        let e = I18nError::BundleBuild {
            locale: locale.clone(),
            message: "dup id `x`".to_string(),
        };
        assert_eq!(e.to_string(), expected, "exact Display for tag `{tag}`");
        // Channel identity: the term is precisely as_bcp47(), not Debug/Display.
        assert!(
            e.to_string().contains(locale.as_bcp47()),
            "BundleBuild must embed as_bcp47() (`{}`) for tag `{tag}`",
            locale.as_bcp47(),
        );
    }
}

// ── error.rs:77-79 — WatcherInit Display arm ─────────────────────────────────

/// Drives the `WatcherInit` arm with a populated message AND the empty-message
/// edge (the trailing colon-space stays).
#[test]
fn watcher_init_display_message_and_empty() {
    let e = I18nError::WatcherInit {
        message: "FSEvents stream could not be started".to_string(),
    };
    assert_eq!(
        e.to_string(),
        "i18n hot-reload watcher init failed: FSEvents stream could not be started",
    );
    let empty = I18nError::WatcherInit {
        message: String::new(),
    };
    assert_eq!(empty.to_string(), "i18n hot-reload watcher init failed: ");
}

// ── error.rs:23 — Debug carries the field payloads ───────────────────────────

/// The derived `Debug` carries each variant's FIELD VALUES (not just the variant
/// name), so it is useful in `unwrap`/`expect`/trace output. Asserts the Parse
/// Debug contains both the path and the message text.
#[test]
fn debug_carries_field_payloads() {
    let e = I18nError::Parse {
        path: PathBuf::from("greet.ftl"),
        message: "boom".to_string(),
    };
    let dbg = format!("{e:?}");
    assert!(dbg.contains("Parse"), "names the variant: {dbg}");
    assert!(dbg.contains("greet.ftl"), "carries the path: {dbg}");
    assert!(dbg.contains("boom"), "carries the message: {dbg}");
}

// ── error.rs:84 — impl std::error::Error: ?-composition + source()==None ──────

/// `I18nError` composes through `?` into a `Box<dyn std::error::Error>`-returning
/// fn (the impl is what makes the `?` conversion legal), and its `source()` is
/// the defaulted `None`. Drives the `From<I18nError> for Box<dyn Error>` blanket
/// + the trait-object Display path.
#[test]
fn std_error_composition_through_question_mark() {
    fn fallible() -> std::result::Result<(), Box<dyn StdError>> {
        // `?` here requires `I18nError: std::error::Error` for the blanket
        // `From<E: Error> for Box<dyn Error>` conversion to apply.
        Err(I18nError::MissingCatalogDir {
            path: PathBuf::from("/missing"),
        })?;
        Ok(())
    }
    let boxed = fallible().expect_err("constructed the Err arm");
    assert_eq!(
        boxed.to_string(),
        "i18n catalog directory does not exist: /missing",
    );
    assert!(boxed.source().is_none(), "leaf error has no source()");
}

// ── error.rs:88 — Result<T> alias on the Ok path with a real T ────────────────

/// The `Result<T>` alias is usable on the Ok path with a non-`()` payload (the
/// `from_bundles` shape returns `Result<Self>`). Drives an Ok-returning fn typed
/// with the alias + reads the payload back.
#[test]
fn result_alias_ok_path_carries_payload() {
    fn make() -> openapp_i18n::Result<Vec<u8>> {
        Ok(vec![1, 2, 3])
    }
    assert_eq!(make().unwrap(), vec![1, 2, 3]);
}

// ── data_provider.rs:50-56 — BLOB non-empty + within the C5 band + backs all
//    five shipped locales over the SAME blob ───────────────────────────────────

/// The committed blob on disk (the EXACT bytes `include_bytes!` embeds at
/// data_provider.rs:56) is non-empty and within the C5 sanity band
/// [16 KiB, 3 MiB]. Reads the real file via `fs::metadata().len()` — the same
/// observable the C5 size witness floors. (A compiling crate already implies the
/// file is present, since `include_bytes!` is a compile error if absent; this
/// documents the non-empty contract + guards a future 0-byte placeholder swap.)
///
/// The CEILING was raised 768 KiB -> 3 MiB on 2026-07-14 when the DECISIONS.md D2
/// deferral was reversed: the currency / unit / relative-time formatters shipped, and
/// their CLDR markers had to be baked into the blob (a formatter whose markers are
/// absent compiles and then panics at runtime on `Missing data`). The measured blob
/// grew ~559 KiB -> ~2,563 KiB, dominated by `UnitsDisplayNamesV1` (every CLDR unit x
/// 3 widths x 5 locales).
///
/// This is the SECOND copy of the band — the canonical one, with the full
/// per-family measurements and the rationale for NOT attribute-filtering the unit
/// set down, lives on `SIZE_CEILING_BYTES` in
/// `spec_c5_blob_committed_and_size_bounded.rs`. Keep the two in sync; they are
/// hard-coded separately, which is exactly how a band silently drifts.
#[test]
fn blob_on_disk_is_nonempty_and_within_c5_band() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data")
        .join("openapp_i18n_v01.postcard");
    let len = fs::metadata(&path)
        .unwrap_or_else(|e| panic!("committed blob `{}` must exist: {e:?}", path.display()))
        .len();
    assert!(len > 0, "BLOB must be non-empty; got {len} bytes");
    assert!(
        (16 * 1024..=3 * 1024 * 1024).contains(&len),
        "BLOB len {len} must be within the C5 sanity band [16 KiB, 3 MiB]",
    );
}

/// The SAME committed blob backs a working `DecimalFormatter` (via `provider()`
/// over the buffer-provider path) for ALL FIVE shipped locales {en,fr,de,ja,ar}.
/// Exact per-locale CLDR grouping output proves the blob carries genuine filtered
/// data for every shipped locale, not just en. Ground truth from
/// spec_c4_number_format_cldr_table (en/de/fr/ja/ar rows for 1,234,567).
#[test]
fn blob_backs_all_five_shipped_locales() {
    let cases: [(&str, &str); 5] = [
        ("en", "1,234,567"),
        ("de", "1.234.567"),
        ("fr", "1\u{202F}234\u{202F}567"),
        ("ja", "1,234,567"),
        (
            "ar-u-nu-arab",
            "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66C}\u{665}\u{666}\u{667}",
        ),
    ];
    for (tag, expected) in cases {
        let got = format(1_234_567.0, &loc(tag), NumberOptions::defaults());
        assert_eq!(got, expected, "blob-backed CLDR grouping for `{tag}`");
    }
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
