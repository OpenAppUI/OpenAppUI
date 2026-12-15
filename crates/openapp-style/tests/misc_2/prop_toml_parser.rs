//! **CARD A — TOML parser TOTALITY proptest (headline airtight win).**
//!
//! The hand-written TOML→`Theme` parser had ~ONE proptest in the whole
//! crate and the parser itself was entirely unfuzzed. This file is the
//! adversarial-bytes property suite: for arbitrary `&str` (including
//! `String::from_utf8_lossy` of arbitrary `Vec<u8>`, multibyte-heavy
//! generators, and a targeted `#<random unicode>` color generator
//! biased to the byte-length-7/9 straddle cases that triggered the
//! headline panic), the PUBLIC `theme_from_path` boundary must:
//!
//! 1. **Never panic** — always `Ok` or `Err` (the parser totality
//!    contract; observed via `catch_unwind(...).is_ok()`).
//! 2. **Never leak a non-finite or out-of-domain float** into any
//!    populated `Theme` field on the `Ok` path — every `type_scale` step
//!    is finite & > 0, and every `spacing` / `radius` step is finite &
//!    >= 0 (CARD B3 — the vocabulary is the TOKEN vocabulary; the retired
//!    sub-state `opacity` keys are gone).
//!
//! These are real observables: a `catch_unwind` `Result`, and the
//! `is_finite()` / range of the actual parsed `Theme` f32 fields.
//!
//! **Signal affinity.** A *successful* `theme_from_path` allocates a
//! main-thread-pinned `Signal<Theme>` and (on the success path) leaks a
//! debouncer per call. Every case is routed through the singleton
//! `on_main` worker so the thread sentinel is satisfied; the case count
//! is kept conservative so success-path cases don't exhaust file
//! descriptors with watchers. The vast majority of adversarial inputs
//! land on the `Err` path (no signal, no watcher).

#![forbid(unsafe_code)]

use openapp_style::theme_from_path;
use proptest::prelude::*;
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker-thread routing (shared idiom). ──

use openapp_test_worker::on_main;

/// Drive one adversarial body through `theme_from_path` and assert the
/// totality + finiteness contracts. Runs on the singleton worker thread
/// (signal affinity). Returns nothing; panics on a contract violation
/// (which proptest reports as a failing case with the shrunk input).
fn assert_total_and_finite(contents: String) {
    on_main(move || {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        // Writing arbitrary bytes-as-string is fine; `String` is valid
        // UTF-8 by construction (from_utf8_lossy upstream).
        std::fs::write(&path, contents.as_bytes()).expect("write theme toml");

        // (1) Totality: the parse must not unwind.
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| theme_from_path(&path)));
        assert!(
            outcome.is_ok(),
            "PARSER TOTALITY VIOLATED: theme_from_path PANICKED on adversarial input"
        );

        // (2) Finiteness/domain on the Ok path.
        if let Ok(signal) = outcome.unwrap() {
            let theme = signal.peek();

            // Type ramp: every step finite & strictly positive.
            for (label, v) in [
                ("type_scale.caption", theme.type_scale.caption),
                ("type_scale.small", theme.type_scale.small),
                ("type_scale.body", theme.type_scale.body),
                ("type_scale.title", theme.type_scale.title),
                ("type_scale.heading", theme.type_scale.heading),
            ] {
                assert!(
                    v.is_finite() && v > 0.0,
                    "Ok(theme) leaked a non-finite / non-positive {label}: {v}"
                );
            }

            // Spacing + radius ramps: every step finite & non-negative.
            for (label, v) in [
                ("spacing.xs", theme.spacing.xs),
                ("spacing.sm", theme.spacing.sm),
                ("spacing.md", theme.spacing.md),
                ("spacing.lg", theme.spacing.lg),
                ("spacing.xl", theme.spacing.xl),
                ("radius.sm", theme.radius.sm),
                ("radius.md", theme.radius.md),
                ("radius.lg", theme.radius.lg),
                ("radius.xl", theme.radius.xl),
            ] {
                assert!(
                    v.is_finite() && v >= 0.0,
                    "Ok(theme) leaked an out-of-domain {label}: {v}"
                );
            }
        }
    });
}

// ── Generators. ──

/// A single char strategy biased toward 1/2/3-byte UTF-8 chars (ASCII,
/// Latin-1 supplement like `é`, and BMP like `€`) so multibyte
/// boundaries are exercised densely.
fn weighted_char() -> impl Strategy<Value = char> {
    prop_oneof![
        3 => prop::char::range('\u{0}', '\u{7f}'),    // 1-byte ASCII
        3 => prop::char::range('\u{80}', '\u{7ff}'),  // 2-byte (incl. é)
        2 => prop::char::range('\u{800}', '\u{ffff}'), // 3-byte (incl. €)
        1 => any::<char>(),                            // anything
    ]
}

/// Targeted color-hex generator: `[colors]\nbackground = "#<random>"`
/// where the random hex body is biased to byte-lengths 7 and 9 (the
/// 6/8-byte post-`#` straddle cases) with 2/3-byte chars sprinkled at
/// boundary offsets. This is the generator that densely hits the
/// headline `as_color` slice-boundary panic class.
fn color_hex_doc() -> impl Strategy<Value = String> {
    prop::collection::vec(weighted_char(), 1..=9).prop_map(|chars| {
        let hex: String = chars.into_iter().collect();
        format!("[colors]\nbackground = \"#{hex}\"\n")
    })
}

/// Targeted type-scale generator: random numeric-ish tokens into the
/// `body` / `heading` steps, biased toward overflow exponents + signs so the
/// finiteness path is exercised (CARD B3 — `[type_scale]`, not `[typography]`).
fn typography_doc() -> impl Strategy<Value = String> {
    let token = prop_oneof![
        Just("1.0e999".to_string()),
        Just("1.5e40".to_string()),
        Just("-1.0".to_string()),
        Just("0.0".to_string()),
        Just("nan".to_string()),
        Just("inf".to_string()),
        Just("1e999".to_string()),
        (-1.0e6f64..1.0e6).prop_map(|v| format!("{v}")),
        any::<i32>().prop_map(|v| format!("{v}")),
        Just(".5".to_string()),
    ];
    (token.clone(), token)
        .prop_map(|(body, heading)| format!("[type_scale]\nbody = {body}\nheading = {heading}\n"))
}

/// Targeted spacing/radius ramp generator biased to out-of-domain + non-finite
/// values (CARD B3 — the ramp steps replace the retired sub-state opacity keys
/// as the exercised numeric domain: finite & non-negative on the Ok path).
fn opacity_doc() -> impl Strategy<Value = String> {
    let token = prop_oneof![
        Just("-1.0".to_string()),
        Just("5.0".to_string()),
        Just("1.0e999".to_string()),
        Just("0.5".to_string()),
        Just("1.0".to_string()),
        Just("0.0".to_string()),
        (-10.0f64..10.0).prop_map(|v| format!("{v:.3}")),
    ];
    (
        prop::sample::select(vec![
            ("spacing", "md"),
            ("spacing", "xs"),
            ("radius", "lg"),
            ("radius", "sm"),
        ]),
        token,
    )
        .prop_map(|((table, key), val)| format!("[{table}]\n{key} = {val}\n"))
}

proptest! {
    // Conservative case count: each Ok-path case leaks one debouncer +
    // watcher fd, so we cap below the default 256 to stay well clear of
    // the per-process fd limit while still exercising thousands of
    // characters across the generators.
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Arbitrary UTF-8 (from arbitrary bytes via lossy) NEVER panics
    /// and never leaks a non-finite/out-of-domain float.
    #[test]
    #[serial(theme_system_signal)]
    fn arbitrary_utf8_is_total_and_finite(raw in prop::collection::vec(any::<u8>(), 0..256)) {
        let contents = String::from_utf8_lossy(&raw).into_owned();
        assert_total_and_finite(contents);
    }

    /// Multibyte-heavy free text NEVER panics / leaks.
    #[test]
    #[serial(theme_system_signal)]
    fn multibyte_heavy_text_is_total_and_finite(s in prop::collection::vec(weighted_char(), 0..128)) {
        let contents: String = s.into_iter().collect();
        assert_total_and_finite(contents);
    }

    /// The targeted color-hex straddle generator NEVER panics / leaks.
    /// This is the headline panic class.
    #[test]
    #[serial(theme_system_signal)]
    fn targeted_color_hex_is_total_and_finite(doc in color_hex_doc()) {
        assert_total_and_finite(doc);
    }

    /// The targeted typography generator NEVER leaks a non-finite size.
    #[test]
    #[serial(theme_system_signal)]
    fn targeted_typography_is_total_and_finite(doc in typography_doc()) {
        assert_total_and_finite(doc);
    }

    /// The targeted spacing/radius ramp generator NEVER leaks an
    /// out-of-domain step (CARD B3).
    #[test]
    #[serial(theme_system_signal)]
    fn targeted_ramp_is_total_and_finite(doc in opacity_doc()) {
        assert_total_and_finite(doc);
    }
}
