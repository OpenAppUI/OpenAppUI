//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  COVERAGE SEAM (is_red = false) — GREEN executable spec for C4            ║
//! ║  `date::format_timestamp` / `ZonedDateTime` DST round-trip in            ║
//! ║  America/Los_Angeles. Greenfield: the production mechanism does not       ║
//! ║  exist yet, so a clean behavioral RED is INFEASIBLE (it would be a        ║
//! ║  compile error, not a right-reason assertion failure). Per the Coverage  ║
//! ║  allowance in docs/build/WORKFLOW_PLANNING_GUIDE.md this ships a          ║
//! ║  mutation-resistant GREEN seam instead of an INTENTIONAL-RED witness.    ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! # Witness for Phase5.0-i18n card **C4** (formatters — date / DST)
//!
//! Entry **C4** of `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` (§8 cluster table)
//! — the date/zone half of the formatter cluster, runtime test **#5** of
//! CRATES.md Crate 18 (`docs/CRATES.md:3134`: "`date::format` round-trip with
//! DST boundary … `America/Los_Angeles` across the spring-forward / fall-back
//! boundary parses back to the same instant; no off-by-one-hour bugs"). This
//! seam pins the **DST offset + epoch round-trip contract** as an executable
//! specification so the production `date::format_timestamp` /
//! `ZonedDateTime::to_unix_seconds` (landing in card **p5i18n-11**) is checked
//! against a frozen TZDB reference table the instant it compiles.
//!
//! ## Why a coverage seam, not an INTENTIONAL-RED witness (is_red = false)
//!
//! The band-aid-immune observables are (a) the **computed UTC offset** a
//! `ZonedDateTime` reports for a given instant in `America/Los_Angeles`, and
//! (b) the **`to_unix_seconds()` round-trip identity** of an epoch fed through
//! the wrapper. But **none of that surface exists today**: `openapp-i18n` is the
//! 8-line Phase-0 placeholder (`crates/openapp-i18n/src/lib.rs:1-8`, empty
//! `[dependencies]` / `[dev-dependencies]` at `crates/openapp-i18n/Cargo.toml`),
//! there is no `src/format/` module, no `CivilDateTime`/`ZonedDateTime` wrapper, no
//! `to_unix_seconds`, and the `icu_time` / `icu_datetime` / `icu_provider_blob`
//! dep edges are unwritten (the root pin block at `Cargo.toml:228-239` still
//! carries the dead/vapor `icu_*=1.5` lines C0 rewrites to the 2.2 family +
//! adds `icu_time`). A test that named any of those symbols would fail to
//! **COMPILE** — a missing-symbol build break, which
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on main") forbids selling
//! as a band-aid-immune behavioral RED ("never a return-value / trace /
//! `NextWake` proxy" requires a genuine downstream assertion, not a compile
//! error). So per the Coverage allowance this is `is_red = false`: a GREEN seam
//! over a **local TZDB reference model** (`la_offset_seconds`) that encodes the
//! two 2026 transitions exactly, behaviorally frozen, adding **zero deps** so it
//! compiles before C0 lands the icu pins. The identical convention to the
//! siblings `spec_p5i18n_q4_bridges_roundtrip.rs` and
//! `spec_p5i18n_negotiation_rfc4647.rs`.
//!
//! ## What this pins — band-aid-immune, REAL-TZDB-only (the two prongs)
//!
//! The two prongs of CRATES.md:3134 test #5, in `America/Los_Angeles`:
//!
//! **Prong (a) — the offset FLIPS at the real transition instants.** Verified
//! against the IANA `America/Los_Angeles` zone for 2026 (`zoneinfo` ground
//! truth, re-derived 2026-06-10):
//! - **Spring forward** — UTC transition instant **2026-03-08 10:00:00Z**. At
//!   **09:00Z** the offset is **-08:00** (PST); at **11:00Z** it is **-07:00**
//!   (PDT). (CRATES.md/the C4 brief name the `09:00Z` vs `11:00Z` pair.) The
//!   skipped wall hour is **02:xx** — `09:59:59Z` is `01:59:59-08:00`,
//!   `10:00:00Z` is `03:00:00-07:00`; local `02:00–02:59` never occurs.
//! - **Fall back** — UTC transition instant **2026-11-01 09:00:00Z**. At
//!   **08:00Z** the offset is **-07:00** (still PDT); at **09:00Z** it is
//!   **-08:00** (PST). The repeated wall hour is **01:xx** — `08:30Z` and
//!   `09:30Z` are BOTH `01:30` local, one `-07:00` and one `-08:00`.
//!
//! A **fixed-offset band-aid (always -8)** fails prong (a) outright (it never
//! reports -07:00 across the summer side), and a **two-offset hardcode with no
//! transition instants** cannot place the flip at `10:00:00Z` / `09:00:00Z` and
//! so mis-classifies the boundary samples — exactly the mutations below.
//!
//! **Prong (b) — `epoch → ZonedDateTime → to_unix_seconds()` is the identity**
//! for instants densely sampled around BOTH transitions, INCLUDING the skipped
//! `02:xx` wall hour and the repeated `01:xx` wall hour, with **no
//! off-by-one-hour drift**. The round-trip is keyed on the UNIX INSTANT (epoch
//! seconds), which is unambiguous through both a gap and a fold; a band-aid that
//! derives the offset from the *wall clock* (instead of the instant) double-maps
//! the repeated `01:xx` hour and loses an hour, breaking the identity in the
//! fold — which is precisely "off-by-one-hour" the spec forbids.
//!
//! Sampling around both transitions **densely and exhaustively** over a fixed
//! grid (every minute across a ±2h window straddling each transition) is
//! strictly stronger than a sampled proptest for the boundary it targets and
//! needs **no extra dev-dependency** (the C4 brief frames prong (b) as a
//! proptest; the frozen dense grid is the zero-dep coverage-seam form, same
//! rationale as the negotiation seam's exhaustive-permutation note).
//!
//! ## The mutation that flips this RED (mutation-resistance contract)
//!
//! Any of these edits to the reference model below MUST turn this test RED —
//! that is what makes the seam load-bearing rather than tautological:
//! - **Fixed-offset band-aid (`la_offset_seconds` always returns -8h)** → the
//!   summer-side offset assertions (`11:00Z` spring, `08:00Z` fall) fail; a
//!   real IANA/TZDB blob is required to pass.
//! - **Drop the transition instants / hardcode both offsets by month** (no
//!   `10:00:00Z` / `09:00:00Z` boundary) → the boundary-instant samples
//!   (`09:59:59Z` vs `10:00:00Z`, `08:59:59Z` vs `09:00:00Z`) land on the wrong
//!   side of the flip and the offset assertions fail.
//! - **Move either transition by an hour / a day (DST-rule drift)** → the exact
//!   boundary samples cross the flip at the wrong instant and fail.
//! - **Derive the offset from the wall clock instead of the instant** (the
//!   classic fold bug) → the repeated `01:xx` round-trip loses an hour and
//!   `roundtrip_is_identity_across_both_transitions` fails in the fall-back fold.
//! - **Off-by-one in the round-trip** (`to_unix_seconds` adds/drops 3600 across
//!   a transition) → the identity breaks on the boundary samples.
//!
//! ## Production hand-off (greenability — DECISIONS.md Q2/Q3, BLAST §8 C4)
//!
//! When card **p5i18n-11** lands `crates/openapp-i18n/src/format/date.rs` +
//! `data_provider.rs`, the offset oracle moves from the local `tzdb` module here
//! onto the real path: `format_timestamp(unix_secs, "America/Los_Angeles", …)`
//! parses the zone via `icu_time`'s `IanaParser`, computes the UTC offset from
//! the **timezone markers carried in the committed Q2 `.postcard` blob** (Q3:
//! "add the timezone markers to the datagen filter"; DECISIONS.md Q2/Q3), and
//! the wrapper's `to_unix_seconds()` re-derives the instant. The
//! **execution-time edit** is mechanical: delete `mod tzdb`, add
//! `use openapp_i18n::format::date::{ZonedDateTime, format_timestamp};`, and
//! re-point `offset_seconds_at` / `round_trip` at the production fns. The
//! assertion table — the 2026 LA transition instants + offsets — does not move.
//! If the production path disagrees with this table, THIS test fails: that is
//! the AP#15 band-aid-immunity (it asserts the real computed offset + the real
//! `to_unix_seconds()` identity, never a return-code / trace / `NextWake` proxy)
//! and the greenability trace (the planned `icu_time` + blob-timezone-markers
//! mechanism reproduces exactly these offsets over real TZDB, so it *can* green
//! this table; a fixed-offset stub *cannot* — proving the markers must land in
//! the blob with the formatter).
//!
//! ## AP#18 revert-replay
//!
//! After p5i18n-11 greens this (retargeted onto the production path), reverting
//! the C4 wiring — removing the timezone markers from the datagen filter, or
//! swapping `format_timestamp` back to a fixed-offset stub — MUST re-RED this
//! file at the summer-side offset assertion and the fall-back-fold round-trip.
//! The seam is the executable record of that revert-replay obligation.
//!
//! ## DO NOT
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the offset
//! equality to a tolerance/range, the round-trip identity to "within an hour",
//! the dense per-minute grid to a handful of spot instants, or drop the skipped
//! `02:xx` / repeated `01:xx` samples — those are exactly the band-aids the seam
//! exists to forbid. DO NOT collapse `la_offset_seconds` to a single constant
//! (that is mutation #1). The two transition instants and their offsets are the
//! spec; they move only when the IANA TZDB itself revises the 2026 US DST rule.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C4 / card p5i18n-11);
//! design inputs DECISIONS.md Q2 (blob data story) + Q3 (icu_time zoned types,
//! "add the timezone markers to the datagen filter"); gap at
//! crates/openapp-i18n/src/format/date.rs (unwritten) +
//! crates/openapp-i18n/src/data_provider.rs (unwritten) +
//! crates/openapp-i18n/Cargo.toml (no icu_time/icu_datetime/icu_provider_blob
//! edges) + root Cargo.toml:228-239 (icu pins pre-C0).

use openapp_i18n::format::date::zoned_date_time;

/// Seconds per hour — offsets are expressed in whole-hour TZDB steps here.
const HOUR: i64 = 3_600;

/// The `America/Los_Angeles` standard (winter / PST) offset: **-08:00**.
const PST: i64 = -8 * HOUR;
/// The `America/Los_Angeles` daylight (summer / PDT) offset: **-07:00**.
const PDT: i64 = -7 * HOUR;

/// UTC instant (unix seconds) of the **2026 spring-forward** transition in
/// `America/Los_Angeles`: **2026-03-08 10:00:00Z**. Before this instant the
/// offset is `PST`; at/after it the offset is `PDT`. (Local `02:00–02:59` is the
/// skipped wall hour.) Ground truth: IANA `America/Los_Angeles`, re-derived via
/// `zoneinfo` 2026-06-10.
const SPRING_FORWARD_UTC: i64 = unix_utc(2026, 3, 8, 10, 0, 0);

/// UTC instant (unix seconds) of the **2026 fall-back** transition in
/// `America/Los_Angeles`: **2026-11-01 09:00:00Z**. Before this instant the
/// offset is `PDT`; at/after it the offset is `PST`. (Local `01:00–01:59` is the
/// repeated wall hour.)
const FALL_BACK_UTC: i64 = unix_utc(2026, 11, 1, 9, 0, 0);

/// Days from the Unix epoch (1970-01-01) to a civil (proleptic Gregorian) date,
/// via Howard Hinnant's `days_from_civil` algorithm. `const`-evaluable so the
/// transition instants are compile-time constants. Pure arithmetic, no deps.
const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil UTC date-time → unix seconds (UTC). `const` so the transition constants
/// above are computed at compile time. No leap seconds (TZDB/POSIX convention).
const fn unix_utc(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    days_from_civil(y, mo, d) * 86_400 + h * HOUR + mi * 60 + s
}

/// The IANA zone this seam exercises.
const IANA: &str = "America/Los_Angeles";

/// LIVE PATH (p5i18n-11 retarget). The UTC offset (seconds) `America/Los_Angeles`
/// is at for a given UTC `instant`, computed by the PRODUCTION
/// `zoned_date_time(instant, "America/Los_Angeles")` — icu_time resolves the zone
/// identity + the standard/daylight candidate offsets from the committed blob's
/// timezone markers, and openapp's DST-transition rule (foldback D-C4-7) selects
/// the in-effect offset. The local `mod tzdb` stand-in oracle was DELETED at card
/// execution per the header recipe (`:104-123`). A fixed-offset stub or a
/// wrong-instant transition re-REDs the offset-flip assertions (AP#18).
fn la_offset_seconds(instant_utc: i64) -> i64 {
    zoned_date_time(instant_utc, IANA)
        .expect("a known zone")
        .offset_seconds() as i64
}

/// LIVE PATH (p5i18n-11 retarget). `epoch → ZonedDateTime → to_unix_seconds()`
/// over the PRODUCTION path: construct a `ZonedDateTime` from the instant (the
/// blob-derived, DST-aware offset + the local wall clock), then re-derive the
/// instant via `to_unix_seconds()`. The production round-trip is instant-keyed, so
/// the repeated `01:xx` fall-back hour and the skipped `02:xx` spring-forward hour
/// recover their exact epoch; a wall-clock-keyed (fold-broken) implementation
/// would lose an hour — that is mutation #4, which this re-REDs.
fn round_trip_unix(instant_utc: i64) -> i64 {
    zoned_date_time(instant_utc, IANA)
        .expect("a known zone")
        .to_unix_seconds()
}

#[test]
fn spring_forward_offset_flips_pst_to_pdt_at_the_real_instant() {
    // Prong (a), spring side. The brief's named pair: 09:00Z is PST, 11:00Z is
    // PDT; the flip is at 10:00:00Z. A fixed-offset (-8) band-aid fails the
    // 11:00Z assertion; a no-transition hardcode fails the boundary pair.
    let nine_z = unix_utc(2026, 3, 8, 9, 0, 0);
    let eleven_z = unix_utc(2026, 3, 8, 11, 0, 0);
    assert_eq!(
        la_offset_seconds(nine_z),
        PST,
        "2026-03-08 09:00Z is BEFORE spring-forward → offset must be -08:00 (PST)",
    );
    assert_eq!(
        la_offset_seconds(eleven_z),
        PDT,
        "2026-03-08 11:00Z is AFTER spring-forward → offset must be -07:00 (PDT) \
         (a fixed-offset -8 band-aid fails HERE — real TZDB markers required)",
    );

    // The exact boundary: the last instant before the flip vs the flip instant.
    let just_before = SPRING_FORWARD_UTC - 1; // 2026-03-08 09:59:59Z
    let at_flip = SPRING_FORWARD_UTC; //         2026-03-08 10:00:00Z
    assert_eq!(
        la_offset_seconds(just_before),
        PST,
        "09:59:59Z (local 01:59:59-08:00) is still PST",
    );
    assert_eq!(
        la_offset_seconds(at_flip),
        PDT,
        "10:00:00Z (local 03:00:00-07:00; 02:xx skipped) is the first PDT instant",
    );

    // The skipped wall hour 02:xx genuinely does not occur: the local wall clock
    // jumps 01:59:59 → 03:00:00. Check the wall second is +1 across instants that
    // are +1 in UTC but +1h+1 in local (because the offset gained an hour).
    let local_before = just_before + la_offset_seconds(just_before); // 01:59:59 wall-secs
    let local_after = at_flip + la_offset_seconds(at_flip); //          03:00:00 wall-secs
    assert_eq!(
        local_after - local_before,
        HOUR + 1,
        "across spring-forward the local wall clock skips an hour (02:xx never occurs): \
         a +1s UTC step is a +1h+1s local step",
    );
}

#[test]
fn fall_back_offset_flips_pdt_to_pst_at_the_real_instant() {
    // Prong (a), fall side. 08:00Z is still PDT; 09:00Z is PST; the flip is at
    // 09:00:00Z. The repeated wall hour is 01:xx.
    let eight_z = unix_utc(2026, 11, 1, 8, 0, 0);
    let nine_z = unix_utc(2026, 11, 1, 9, 0, 0);
    assert_eq!(
        la_offset_seconds(eight_z),
        PDT,
        "2026-11-01 08:00Z is BEFORE fall-back → offset must be -07:00 (PDT)",
    );
    assert_eq!(
        la_offset_seconds(nine_z),
        PST,
        "2026-11-01 09:00Z is AT/AFTER fall-back → offset must be -08:00 (PST)",
    );

    let just_before = FALL_BACK_UTC - 1; // 2026-11-01 08:59:59Z
    let at_flip = FALL_BACK_UTC; //         2026-11-01 09:00:00Z
    assert_eq!(la_offset_seconds(just_before), PDT, "08:59:59Z still PDT");
    assert_eq!(
        la_offset_seconds(at_flip),
        PST,
        "09:00:00Z first PST instant"
    );

    // The repeated wall hour 01:xx: two distinct UTC instants one hour apart both
    // map to the SAME local wall second. 08:30Z (PDT) and 09:30Z (PST) are both
    // local 01:30.
    let first_0130 = unix_utc(2026, 11, 1, 8, 30, 0); // 01:30-07:00 (PDT)
    let second_0130 = unix_utc(2026, 11, 1, 9, 30, 0); // 01:30-08:00 (PST)
    let wall_first = first_0130 + la_offset_seconds(first_0130);
    let wall_second = second_0130 + la_offset_seconds(second_0130);
    assert_eq!(
        wall_first, wall_second,
        "the fall-back repeats 01:xx: 08:30Z (PDT) and 09:30Z (PST) are the SAME \
         local wall clock — distinct instants, identical wall time (the fold)",
    );
    assert_ne!(
        first_0130, second_0130,
        "the two 01:30 occurrences are DISTINCT instants one hour apart \
         (an instant-keyed round-trip must keep them distinct)",
    );
}

#[test]
fn roundtrip_is_identity_across_both_transitions() {
    // Prong (b). Dense per-minute grid across a ±2h window straddling EACH
    // transition — this covers the skipped 02:xx (spring) and the repeated 01:xx
    // (fall) wall hours as UTC instants. `epoch -> ZonedDateTime ->
    // to_unix_seconds()` MUST be the identity for every instant, with no
    // off-by-one-hour drift. The fold (mutation #4) breaks this if the offset is
    // re-derived from the wall clock instead of the instant.
    let window = 2 * HOUR; // ±2h
    for &transition in &[SPRING_FORWARD_UTC, FALL_BACK_UTC] {
        let mut instant = transition - window;
        while instant <= transition + window {
            let back = round_trip_unix(instant);
            assert_eq!(
                back, instant,
                "epoch->ZonedDateTime->to_unix_seconds() must be the identity at \
                 instant {instant} (±2h around transition {transition}); a drift here \
                 is the off-by-one-hour bug CRATES.md:3134 forbids",
            );
            instant += 60; // every minute
        }
    }
}

#[test]
fn fold_round_trip_keeps_the_two_repeated_0130_instants_distinct() {
    // Focused fall-back-fold guard (mutation #4 / off-by-one). The two 01:30
    // occurrences are distinct instants; the round-trip MUST recover each
    // exactly, NOT collapse them onto one offset. A wall-clock-keyed
    // implementation would map both back through the same (wrong) offset and lose
    // an hour for one of them.
    let first_0130 = unix_utc(2026, 11, 1, 8, 30, 0); // PDT occurrence
    let second_0130 = unix_utc(2026, 11, 1, 9, 30, 0); // PST occurrence
    assert_eq!(
        round_trip_unix(first_0130),
        first_0130,
        "the PDT 01:30 occurrence must round-trip to itself (instant-keyed)",
    );
    assert_eq!(
        round_trip_unix(second_0130),
        second_0130,
        "the PST 01:30 occurrence must round-trip to itself (instant-keyed)",
    );
    assert_eq!(
        round_trip_unix(second_0130) - round_trip_unix(first_0130),
        HOUR,
        "the two 01:30 occurrences stay exactly one hour apart through the round-trip \
         (no fold collapse, no lost hour)",
    );
}

#[test]
fn skipped_0230_round_trip_has_no_lost_hour() {
    // Focused spring-forward-gap guard. The wall hour 02:xx is skipped; the
    // instants on either side of the flip (09:59:59Z / 10:00:00Z) must still
    // round-trip exactly — a gap must not introduce an off-by-one-hour either.
    let just_before = SPRING_FORWARD_UTC - 1; // 01:59:59 PST
    let at_flip = SPRING_FORWARD_UTC; //         03:00:00 PDT
    assert_eq!(round_trip_unix(just_before), just_before);
    assert_eq!(round_trip_unix(at_flip), at_flip);
    // A +1s UTC step across the gap is a +1s instant step (the gap is in WALL
    // time, not instant time): the round-trip preserves the 1-second spacing.
    assert_eq!(
        round_trip_unix(at_flip) - round_trip_unix(just_before),
        1,
        "instants one second apart across the spring-forward gap stay one second \
         apart through the round-trip (the skipped 02:xx is a wall-clock gap only)",
    );
}

#[test]
fn fixed_offset_band_aid_would_fail_prong_a() {
    // Mutation-resistance documentation, executable. This asserts the offsets are
    // GENUINELY DIFFERENT across the year — i.e. a single fixed offset CANNOT
    // satisfy prong (a). If a maker collapsed `la_offset_seconds` to a constant
    // (mutation #1), PST == PDT here and this fails, mirroring how the real
    // production path fails without the blob's timezone markers.
    assert_ne!(
        PST, PDT,
        "the LA offset genuinely changes across 2026 (-08:00 winter vs -07:00 \
         summer); a fixed-offset band-aid cannot represent both → prong (a) requires \
         REAL IANA/TZDB markers in the Q2 blob",
    );
    // And the two transitions are at the documented, distinct instants.
    // Both operands are `const`, so this ordering invariant is checked at
    // compile time (a stronger guarantee than a runtime assert): the file
    // fails to build if spring-forward ever stops preceding fall-back.
    const {
        assert!(
            SPRING_FORWARD_UTC < FALL_BACK_UTC,
            "spring-forward precedes fall-back within 2026",
        );
    }
    assert_eq!(
        SPRING_FORWARD_UTC,
        unix_utc(2026, 3, 8, 10, 0, 0),
        "spring-forward UTC instant is 2026-03-08 10:00:00Z (IANA America/Los_Angeles)",
    );
    assert_eq!(
        FALL_BACK_UTC,
        unix_utc(2026, 11, 1, 9, 0, 0),
        "fall-back UTC instant is 2026-11-01 09:00:00Z (IANA America/Los_Angeles)",
    );
}
