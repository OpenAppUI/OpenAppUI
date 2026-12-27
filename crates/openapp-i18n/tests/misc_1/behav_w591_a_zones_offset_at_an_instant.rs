//! **A zone's offset at an instant** (card `w5-91`).
//!
//! The UTC offset of an IANA zone at an instant is ONE fact, supplied by the
//! zone database (jiff: the system's zoneinfo on macOS and Linux, a bundled copy
//! on Windows). Formatting stays icu's. Every zone's own transitions hold —
//! Europe's last-Sunday rule, the southern hemisphere's inverted year — and an
//! unknown zone is an error, not a panic.
//!
//! RED before the card: openapp applied the U.S. federal DST rule to every zone
//! (Berlin was +2 from the second Sunday of March; Sydney was inverted all year),
//! and an unknown zone panicked inside the offset lookup.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_i18n::format::date::zoned_date_time;

/// The UTC offset, in seconds, the formatter's zone lookup answers.
fn offset(unix_secs: i64, tz: &str) -> i32 {
    zoned_date_time(unix_secs, tz)
        .unwrap_or_else(|e| panic!("{tz} is a known zone: {e}"))
        .offset_seconds()
}

fn check(failures: &mut Vec<String>, tz: &str, cases: &[(i64, i32, &str)]) {
    for (unix_secs, want, when) in cases {
        let got = offset(*unix_secs, tz);
        if got != *want {
            failures.push(format!(
                "{tz} {when} ({unix_secs}): offset {got} s, want {want} s"
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=Europe/Berlin changes offset at the EU transitions of 2026 (last Sunday of March and of October, 01:00 UTC), to the second
#[test]
fn berlin_changes_offset_at_both_2026_transitions() {
    let mut failures = Vec::new();
    check(
        &mut failures,
        "Europe/Berlin",
        &[
            (
                1_773_100_000,
                3600,
                "10 March (the U.S. rule's DST, not Europe's)",
            ),
            (1_774_746_000 - 1, 3600, "1 s before spring forward"),
            (1_774_746_000, 7200, "at spring forward, 29 March 01:00 UTC"),
            (1_792_890_000 - 1, 7200, "1 s before fall back"),
            (1_792_890_000, 3600, "at fall back, 25 October 01:00 UTC"),
        ],
    );
    assert!(
        failures.is_empty(),
        "[w5-91 Berlin]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=the southern hemisphere's summer is January: Sydney is +11 in January and +10 in July
#[test]
fn sydney_is_on_summer_time_in_january() {
    let mut failures = Vec::new();
    check(
        &mut failures,
        "Australia/Sydney",
        &[
            (1_768_478_400, 39_600, "15 January (AEDT)"),
            (1_784_116_800, 36_000, "15 July (AEST)"),
        ],
    );
    assert!(
        failures.is_empty(),
        "[w5-91 Sydney]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=Los Angeles keeps its U.S. transitions of 2026 (second Sunday of March, first Sunday of November), to the second
#[test]
fn los_angeles_keeps_its_transitions() {
    let mut failures = Vec::new();
    check(
        &mut failures,
        "America/Los_Angeles",
        &[
            (1_772_964_000 - 1, -28_800, "1 s before spring forward"),
            (
                1_772_964_000,
                -25_200,
                "at spring forward, 8 March 10:00 UTC",
            ),
            (1_793_523_600 - 1, -25_200, "1 s before fall back"),
            (1_793_523_600, -28_800, "at fall back, 1 November 09:00 UTC"),
        ],
    );
    assert!(
        failures.is_empty(),
        "[w5-91 Los Angeles]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=an unknown zone id is an ordinary input error the door reports, never a panic inside the lookup
#[test]
fn an_unknown_zone_is_an_error_not_a_panic() {
    let outcome = std::panic::catch_unwind(|| {
        zoned_date_time(1_784_116_800, "Nowhere/Zone").map(|z| z.offset_seconds())
    });
    match outcome {
        Err(_) => panic!(
            "[w5-91 unknown zone] zoned_date_time panicked on the unknown zone `Nowhere/Zone` — a caller-supplied \
             zone id must come back as an error"
        ),
        Ok(Ok(offset)) => panic!("[w5-91 unknown zone] `Nowhere/Zone` answered an offset of {offset} s, want an error"),
        Ok(Err(error)) => assert!(
            error.to_string().contains("Nowhere/Zone"),
            "[w5-91 unknown zone] the error does not name the zone: {error}"
        ),
    }
}

// SEAM-TEST-TAXONOMY: cell=C4 × L1; kind=source-arm; mechanism=the offset has one source (jiff behind openapp-civil's CivilTimeZone, defaults off at the root, openapp-civil the lean three + tz-system, openapp-i18n no jiff edge); date.rs keeps no DST rule of its own and no icu candidate offsets; no jiff type in the public API
#[test]
fn the_offset_has_one_source() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |rel: &str| {
        std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    };
    let mut findings = Vec::new();
    // Code only: the tombstone names what was removed.
    let lexed = openapp_test_source::walk::lex(&read("src/format/date.rs"))
        .expect("source-presence input must lex");
    let date: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "fn us_dst_in_effect",
        "fn nth_sunday",
        "VariantOffsetsCalculator",
        "fn candidate_offsets",
    ] {
        if date.contains(needle) {
            findings.push(format!(
                "date.rs: `{needle}` — a DST rule or candidate offsets of our own"
            ));
        }
    }
    // The manifests: jiff with its defaults OFF at the root, declared by
    // openapp-civil alone — the zone family owns the lookup (`CivilTimeZone`),
    // and date.rs reaches the offset through it, never a second jiff edge.
    let crate_toml = read("Cargo.toml");
    let root_toml = read("../../Cargo.toml");
    let line = |toml: &str| {
        toml.lines()
            .find(|l| l.trim_start().starts_with("jiff ") || l.trim_start().starts_with("jiff="))
            .map(str::to_owned)
    };
    match line(&root_toml) {
        Some(root_line) if !root_line.contains("default-features = false") => findings.push(
            format!("the root pin does not switch jiff's defaults off: `{root_line}`"),
        ),
        Some(_) => {}
        None => findings.push("the root manifest does not pin jiff".to_owned()),
    }
    if let Some(crate_line) = line(&crate_toml) {
        findings.push(format!(
            "openapp-i18n declares jiff (`{crate_line}`) — the offset's one source is openapp-civil"
        ));
    }
    if !date.contains("CivilTimeZone::named") {
        findings.push(
            "date.rs does not resolve the offset through openapp_civil::CivilTimeZone::named"
                .to_owned(),
        );
    }
    // Heat 2 / U6-1 c (ruling, overturning w5-91 / w5-116): the user's zone is
    // read for `CalendarDate::today()` — openapp-civil adds `tz-system` to the
    // lean three, and nothing else.
    match line(&read("../openapp-civil/Cargo.toml")) {
        Some(clock_line) => {
            if !clock_line.contains("workspace = true") {
                findings.push(format!(
                    "openapp-civil does not inherit the root pin: `{clock_line}`"
                ));
            }
            let features: Vec<&str> = clock_line
                .split("features = [")
                .nth(1)
                .and_then(|rest| rest.split(']').next())
                .map(|list| {
                    list.split(',')
                        .map(|f| f.trim().trim_matches('"'))
                        .filter(|f| !f.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let want = ["std", "tz-system", "tzdb-zoneinfo", "tzdb-bundle-always"];
            for extra in features.iter().filter(|f| !want.contains(f)) {
                findings.push(format!("openapp-civil: jiff feature `{extra}` is switched on — not the lean three + tz-system"));
            }
            for missing in want.iter().filter(|w| !features.contains(w)) {
                findings.push(format!(
                    "openapp-civil: jiff feature `{missing}` is missing"
                ));
            }
        }
        None => findings.push(
            "openapp-civil does not declare jiff (the user's zone for `CalendarDate::today()`)"
                .to_owned(),
        ),
    }
    // No jiff type in the public API.
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("read source");
                for (n, l) in openapp_test_source::walk::lex(&text)
                    .expect("source-presence input must lex")
                    .without_comments()
                    .lines()
                    .enumerate()
                {
                    let code = l;
                    if (code.contains("pub use jiff")
                        || (code.trim_start().starts_with("pub ") && code.contains("jiff::")))
                        && !code.contains("pub(crate)")
                    {
                        findings.push(format!(
                            "{}:{}: a jiff type in the public API: `{}`",
                            path.display(),
                            n + 1,
                            l.trim()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-91 one source]\n{}",
        findings.join("\n")
    );
}
