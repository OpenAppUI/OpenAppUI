//! INTENTIONAL RED — C5 committed ICU4X data blob exists AND its on-disk byte size is bounded.
//!
//! Card: Phase5.0-i18n C5 (p5i18n-08 — `cargo xtask i18n-datagen` generates + commits the
//! 5-locale (en/fr/de/ja/ar) build-time-filtered `.postcard` data blob consumed by the number +
//! date formatters via `BlobDataProvider`).
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//!
//! Gap: the canonical data blob `crates/openapp-i18n/data/openapp_i18n_v01.postcard`
//! (= `env!("CARGO_MANIFEST_DIR")/data/openapp_i18n_v01.postcard`; the path was fixed by
//! D-C5-2 before this witness was authored) DOES NOT EXIST on `main` today — its parent `data/`
//! directory is absent entirely (re-derived 2026-06-10; the `openapp-i18n` crate is still the
//! 8-line Phase-0 placeholder with an empty `[dependencies]` block, Cargo.toml:12-14, and there
//! is no `src/data_provider.rs`). The blast-radius's spec'd `data_provider.rs`
//! (CRATES.md:3038 — `// Build-time-filtered ICU4X provider (BlobDataProvider)`) `include_bytes!`s
//! exactly this file, so until the blob is committed there is no shipped data artifact at all.
//!
//! ── EXPECTED TO FAIL until Phase5.0-i18n C5 (p5i18n-08) ────────────────────────────────────
//!
//! WHY THIS ASSERTS THE GENUINE OBSERVABLE (band-aid-immune, AP#15): the blob IS the shipped
//! artifact — not a proxy for it. `data_provider.rs` does
//! `static BLOB: &[u8] = include_bytes!("../../data/openapp_i18n_v01.postcard");` +
//! `BlobDataProvider::try_new_from_static_blob(BLOB)`, so `include_bytes!` embeds these exact
//! committed bytes 1:1 into the binary — they ARE the binary-size term `cargo bloat --release`
//! measures (Roadmap:185) and the ~80KB/5-locale bound (I18N.md:221 "~80KB if data is filtered …
//! We will filter."; CRATES.md:3152 "~80KB shipped for 5 locales (en, fr, de, ja, ar)";
//! Roadmap:167 "build-time-filtered … is ~80KB"). This witness reads the REAL file on disk via
//! `std::fs::metadata().len()` — never a return value, a trace, a constant, or a build-time
//! computed length. The committed bytes are the observable; this test reads them directly.
//!
//! WHY RED (two genuine, independently-failing assertions):
//!   (1) EXISTENCE — `std::fs::metadata(<blob>)` errors because the file (and its `data/` parent)
//!       is absent. This is the primary RED today and forecloses any green that does not actually
//!       produce the shipped artifact.
//!   (2) SIZE BAND — once the blob exists, its `len()` must fall in `[16 KiB, 768 KiB]`
//!       (`16_384 ..= 786_432` bytes). The CEILING was RAISED 112→768 KiB on 2026-06-14 via the
//!       D-C5-5 escalation (user-authorized; INDEX.md Appendix A): the real filtered v0.1 blob
//!       measures ~559 KiB because ruling R8 bakes the full `icu_time` timezone set in (the
//!       ~80KB/112KiB estimate predated R8). The band is now a COARSE sanity bound (catches a
//!       multi-MB over-locale / fully-unfiltered regeneration); filter-correctness is enforced by
//!       the paired content + lockfile + dep-absence witnesses, not by the size band alone. The
//!       FLOOR (16 KiB) forecloses a trivial green: an empty file, a
//!       `touch`ed 0-byte placeholder, or a few-hundred-byte stub blob carrying no real
//!       filtered CLDR data for 5 locales × (decimal + datetime + calendar + plurals +
//!       locale-fallback + timezone) markers cannot satisfy it.
//!
//! STUB-IMMUNITY / WHY THE BAND IS NOT SUFFICIENT ALONE: a hostile actor could drop a
//! 16-KiB file of random bytes to pass BOTH legs here. That garbage-bytes green is foreclosed by
//! the PAIRED content witness (C5 witness 2) which asserts the blob deserializes through the real
//! `BlobDataProvider` path and yields genuine CLDR symbols (e.g. Arabic-Indic digits for `ar`),
//! and by the Cargo.lock no-formatter-`*_data` fence (C5 witness 3). This file is the
//! committed-bytes + byte-budget leg of that three-witness size gate; together they are
//! hermetic. Asserting both existence AND a non-trivial size band — not merely "file present" —
//! is what makes THIS leg resist the empty/dummy-touch green on its own.
//!
//! GREENS ON: p5i18n-08 landing `cargo xtask i18n-datagen` (drives
//! `icu_provider_export::ExportDriver` → `BlobExporter`, filtered to locales {en,fr,de,ja,ar} and
//! ONLY the DecimalFormatter + DateTimeFormatter-fieldset + calendar + plurals + locale-fallback
//! + timezone markers per D2/Q3/Q5 — NO currency/unit/relative-time) and COMMITTING the produced
//! `data/openapp_i18n_v01.postcard`. No production source outside the new datagen xtask + the
//! committed blob is needed to green THIS witness.
//!
//! AP#18 REVERT-REPLAY: once C5 greens this, DELETING the committed blob (or truncating it below
//! the 16-KiB floor, or letting a multi-MB over-locale/unfiltered regeneration push it past the
//! 768-KiB ceiling) must re-RED the corresponding assertion. The existence leg and the size-band
//! leg are independently load-bearing and independently observed against the real file.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions. The
//! ceiling was raised 112→768 KiB ONCE, on 2026-06-14, via the sanctioned D-C5-5 escalation
//! (user-authorized; INDEX.md Appendix A) to admit the real ~559 KiB R8-timezone blob — do NOT
//! widen it FURTHER without a fresh escalation + sign-off. This was an intentional RED acceptance
//! gate on `main` and STAYED RED until C5 landed the real wiring; a RED here is NOT a CI failure
//! to "fix" by editing the test (see docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main
//! are the point").

use std::fs;
use std::path::PathBuf;

/// The canonical committed blob path, fixed by D-C5-2:
/// `<CARGO_MANIFEST_DIR>/data/openapp_i18n_v01.postcard`. Resolving it from
/// `CARGO_MANIFEST_DIR` (the same idiom the sibling source-presence scaffold guard uses) reads
/// the GENUINE on-disk artifact `data_provider.rs` will `include_bytes!`, never a copy — the
/// `include_bytes!("../../data/openapp_i18n_v01.postcard")` in `src/data_provider.rs` resolves to
/// this exact same file relative to the same manifest dir.
fn blob_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data")
        .join("openapp_i18n_v01.postcard")
}

/// Floor of the size band: 16 KiB. Below this, the blob cannot be carrying real filtered CLDR
/// data for 5 locales × (decimal + datetime + calendar + plurals + locale-fallback + timezone)
/// markers — it forecloses an empty / `touch`ed / few-hundred-byte stub green.
const SIZE_FLOOR_BYTES: u64 = 16 * 1024; // 16_384

/// Ceiling of the size band: **3 MiB**. This has now been raised TWICE, and both raises are
/// recorded here rather than quietly folded into the number, because a size band that gets
/// widened whenever it fails is not a gate.
///
/// ── Raise 1: 112 KiB -> 768 KiB (2026-06-14, D-C5-5 escalation, user-authorized;
///    `docs/build/Phase5.0-i18n/INDEX.md` Appendix A) ────────────────────────────────────────
/// The original ~80KB/112KiB figure was an investigation-time ESTIMATE that predated ruling R8's
/// decision to bake the full `icu_time` timezone marker set into the first blob (Q3). The real
/// six-family blob measured ~559 KiB, dominated by locale-independent IANA timezone data.
///
/// ── Raise 2: 768 KiB -> 3 MiB (2026-07-14, the D2 reversal) ──────────────────────────────────
/// DECISIONS.md D2 deferred the currency / unit / relative-time formatters; that deferral was
/// ruled INVALID and the trio now ships. Their CLDR markers had to be baked into the blob (a
/// formatter whose markers are absent compiles and then panics at runtime on `Missing data` —
/// the blob IS the feature), and the data is genuinely large. Measured, per family, by
/// regenerating with each in isolation:
///
///   | filter                    | blob        | delta vs core-6 |
///   |---------------------------|-------------|-----------------|
///   | core 6 families           |   562.5 KiB | (baseline)      |
///   | + relative-time (24 mk)   |   597.9 KiB |     +35 KiB     |
///   | + currency (4 markers)    | 1,064.5 KiB |    +502 KiB     |
///   | + units (1 marker)        | 1,963.5 KiB |  +1,401 KiB     |
///   | ALL (the committed blob)  | ~2,563 KiB  |  +2,001 KiB     |
///
/// The cost is wildly asymmetric and worth understanding before anyone tries to shrink it:
/// relative-time is nearly free; `CurrencyExtendedDataV1` carries the plural-aware long display
/// name of EVERY ISO-4217 currency in every shipped locale; and `UnitsDisplayNamesV1` — a SINGLE
/// marker — carries every CLDR unit (~370) x 3 widths x plural forms x 5 locales, which alone is
/// more than double the entire pre-existing blob.
///
/// **This was NOT rubber-stamped.** The alternative was to attribute-filter the unit ids and
/// currency codes down to a curated subset (`ExportDriver::with_marker_attributes_filter`), which
/// would cut the blob by well over half. That was REJECTED on the same principle that reversed
/// D2: an API that claims to format CLDR units but silently knows only the 40 units someone
/// guessed at is a covert deferral wearing a formatter's clothes — precisely the thing the owner
/// just ruled out. Shipping complete CLDR data is the faithful reading of the ruling. The lever
/// remains available and is documented in DECISIONS.md D2 if the size is later judged to outweigh
/// the coverage.
///
/// 3 MiB = ~20% headroom over the measured ~2,563 KiB for postcard framing + CLDR-rev drift. It
/// still catches what this band exists to catch: a multi-MB over-locale or FULLY-UNFILTERED
/// regeneration (unfiltered ICU4X data is tens of MB, an order of magnitude past this).
///
/// The FINE-GRAINED filter-correctness guarantee does NOT rest on this band — it rests on the
/// paired content witness (`spec_c5_blob_content_five_locales_filtered`: genuine per-locale CLDR
/// symbols load, and the datagen filter names each required marker family) plus the
/// `spec_c5_no_compiled_data_in_lockfile` fence (which now also forbids `icu_experimental_data`).
///
/// Do NOT widen FURTHER without a fresh escalation + sign-off.
const SIZE_CEILING_BYTES: u64 = 3 * 1024 * 1024; // 3_145_728

// ── (1) EXISTENCE — the committed shipped artifact is on disk ───────────────────────────────
//
// This is the primary RED today: the file (and its `data/` parent) does not exist, so
// `fs::metadata` errors. It forecloses any "green" that does not actually produce + commit the
// shipped data artifact `data_provider.rs` embeds via `include_bytes!`.
#[test]
fn blob_is_committed_on_disk() {
    let path = blob_path();
    let meta = fs::metadata(&path);
    assert!(
        meta.is_ok(),
        "C5 (p5i18n-08) requires the build-time-filtered ICU4X data blob to be COMMITTED at \
         the canonical path `{}` (= CARGO_MANIFEST_DIR/data/openapp_i18n_v01.postcard, fixed by \
         D-C5-2; the path `src/data_provider.rs` `include_bytes!`s per CRATES.md:3038). It is \
         ABSENT today — the `data/` directory does not exist and `openapp-i18n` is still the \
         8-line Phase-0 placeholder. The blob IS the shipped artifact, not a proxy. GREENS when \
         `cargo xtask i18n-datagen` generates + commits the 5-locale blob. \
         (fs::metadata error: {:?})",
        path.display(),
        meta.err(),
    );
}

// ── (2) SIZE BAND — the committed blob's real byte length is bounded ────────────────────────
//
// Reads the GENUINE file length via `std::fs::metadata().len()` — the same bytes
// `include_bytes!` embeds (so this is the literal binary-size term `cargo bloat --release`
// measures). Asserts `16_384 ..= 786_432` bytes: FLOOR forecloses an empty/dummy-touch green;
// CEILING (768 KiB, raised from 112 KiB per the D-C5-5 escalation — the real R8-timezone blob is
// ~559 KiB) is a coarse sanity bound that fails on a multi-MB over-locale/unfiltered regression.
// Today this fails because the file is absent (metadata error), the same RED leg; once the blob
// exists, this leg enforces the byte budget. Fine-grained filter-correctness is the paired
// content witness (C5 witness 2) + the lockfile fence (C5 witness 3) + the structural D2 guard.
#[test]
fn blob_size_is_within_filtered_budget() {
    let path = blob_path();
    let meta = fs::metadata(&path).unwrap_or_else(|err| {
        panic!(
            "C5 (p5i18n-08): the committed data blob `{}` is absent, so its size cannot be \
             checked. The blob IS the shipped artifact (the bytes `src/data_provider.rs` \
             `include_bytes!`s and `cargo bloat --release` measures). GREENS when \
             `cargo xtask i18n-datagen` commits the 5-locale filtered blob. \
             (fs::metadata error: {err:?})",
            path.display(),
        )
    });

    let len = meta.len();
    assert!(
        len >= SIZE_FLOOR_BYTES,
        "C5: the committed data blob `{}` is {len} bytes — BELOW the {SIZE_FLOOR_BYTES}-byte \
         (16 KiB) floor. A real build-time-filtered blob covering 5 locales (en/fr/de/ja/ar) × \
         the decimal + datetime + calendar + plurals + locale-fallback + timezone markers cannot \
         be this small; an empty/touched/stub file is NOT the shipped artifact. The floor \
         forecloses a trivial green. GREENS when datagen writes the genuine filtered blob.",
        path.display(),
    );
    assert!(
        len <= SIZE_CEILING_BYTES,
        "C5: the committed data blob `{}` is {len} bytes — ABOVE the {SIZE_CEILING_BYTES}-byte \
         (768 KiB) ceiling (raised from 112 KiB per the D-C5-5 escalation; INDEX.md Appendix A — \
         the real filtered R8-timezone blob is ~559 KiB). This coarse sanity bound catches a \
         multi-MB over-locale or fully-unfiltered regeneration: a datagen that baked far more \
         than the {{en,fr,de,ja,ar}} × {{decimal,datetime,calendar,plurals,locale-fallback,\
         timezone}} marker set (e.g. all CLDR locales, or D2-excluded currency/unit families). \
         Re-run `cargo xtask i18n-datagen` with the locale + marker filter applied.",
        path.display(),
    );
}
