//! **CARD A — TOML parser hardening witnesses (AP#15 + AP#18 BINDING).**
//!
//! Pins two confirmed defects in the hand-written TOML→`Theme` parser
//! (`crates/openapp-style/src/hot_reload/toml_parser.rs`), driven through
//! the PUBLIC `theme_from_path` boundary (the only re-exported entry —
//! `parse_theme_toml` is crate-private):
//!
//! 1. **Multibyte UTF-8 panic (headline).** `as_color` gates the hex
//!    length in BYTES but slices `&hex[0..2]/[2..4]/[4..6]` assuming
//!    ASCII. A multibyte char straddling a slice boundary panics with
//!    `byte index N is not a char boundary`. The panic is *recoverable*
//!    (`catch_unwind` catches it) but it crosses the parser totality
//!    contract: an adversarial theme file must yield `Err`, never a
//!    panic. Root fix gates `!hex.is_ascii()` → clean `Err` BEFORE the
//!    byte slices.
//!
//! 2. **Non-finite / out-of-domain float leak.** `s.parse::<f32>()`
//!    saturates overflow to `±Inf` with no `is_finite` guard, so
//!    `[type_scale] body = 1.0e999` lands a non-finite value into the
//!    `Theme`. Negative spacing/radius steps and non-positive sizes also
//!    pass verbatim. The parser is the trust boundary for adversarial file
//!    bytes; root fix rejects non-finite floats + enforces the token
//!    domains (type steps finite & > 0, spacing/radius steps finite & >= 0).
//!    (CARD B3: the vocabulary is the TOKEN vocabulary — the retired
//!    sub-state `opacity` keys are gone; these witnesses re-pin onto the
//!    surviving token ramps.)
//!
//! **Witness doctrine.** Every assertion observes a REAL value: a
//! parsed `Theme` color-channel tuple, a `Theme` f32 field's value /
//! `is_finite()`, a `ThemeError::Parse` variant + its `Display` string,
//! or `catch_unwind(...).is_ok()` for the no-panic totality contract.
//!
//! **AP#18 revert-replay.** The multibyte + finiteness witnesses are
//! RED at HEAD (pre-fix) and GREEN post-fix; reverting either root fix
//! re-REDs the corresponding witness. The valid-parse + clean-Err
//! negative controls stay GREEN both before and after the fix (they
//! pin that the fix is a no-op on conforming input).
//!
//! **Signal / main-thread affinity.** A *successful* `theme_from_path`
//! allocates a `Signal<Theme>` (P0.3 thread-pinned, `!Send`) and
//! registers a pump. Every test body that takes the success path is
//! routed through the singleton `on_main` worker + `serial_test`,
//! mirroring `seam_hot_reload_round_trip_under_200ms.rs`. The *error*
//! path returns BEFORE the signal allocation, so error-path bodies are
//! main-thread-agnostic — but we route them through `on_main` too for
//! uniformity (and because `catch_unwind` of the headline panic must
//! observe the same boundary the production debouncer worker hits).

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::{theme_from_path, ThemeError};
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker-thread routing (mirrors seam_hot_reload_*) ──
//
// `openapp-signals` enforces process-global single-threaded affinity.
// `cargo test` spawns a fresh OS thread per `#[test]`, so the second
// `theme_from_path` success-path body would trip the thread sentinel
// without serialization. Route every body through ONE worker thread.

use openapp_test_worker::on_main;

/// Write `contents` to a fresh `theme.toml` and return the temp dir
/// (kept alive by the caller) plus the file path. The `TempDir` must
/// outlive the `theme_from_path` call.
fn write_theme(contents: &str) -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("tempdir");
    let path = temp.path().join("theme.toml");
    std::fs::write(&path, contents).expect("write theme toml");
    (temp, path)
}

// ─────────────────────────────────────────────────────────────────────
// (a) MULTIBYTE — headline AP#15 totality witness.
// ─────────────────────────────────────────────────────────────────────

/// HEADLINE (AP#15). A theme file whose color hex contains a multibyte
/// UTF-8 char straddling a slice boundary must NOT panic — the parser
/// totality contract is "always Ok or Err, never panic". This is the
/// EMPIRICALLY-CONFIRMED repro: `#X\u{e9}BCD` — `é` is 2 bytes, so the
/// inner hex `X\u{e9}BCD` is 6 BYTES, hitting the `6 =>` arm; the
/// `&hex[0..2]` slice cuts inside `é` and panics at toml_parser.rs:281.
///
/// Pre-fix: `theme_from_path` (which calls `parse_theme_toml`) panics →
/// `catch_unwind(...).is_err()` → THIS TEST IS RED.
/// Post-fix (`!hex.is_ascii()` gate): clean `Err(Parse)` → `is_ok()`.
#[test]
#[serial(theme_system_signal)]
fn multibyte_hex_straddling_boundary_returns_err_not_panic() {
    on_main(|| {
        // `é` = U+00E9 = 2 UTF-8 bytes. `#X` + `é`(2) + `BCD`(3) → the
        // post-`#` hex slice is 6 BYTES, so `match hex.len()` enters the
        // `6 =>` arm and `&hex[0..2]` falls inside `é`.
        let (_temp, path) = write_theme("[colors]\nbackground = \"#X\u{e9}BCD\"\n");

        // Totality: the parse must complete without unwinding.
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| theme_from_path(&path)));
        assert!(
            outcome.is_ok(),
            "parser totality contract violated: a multibyte hex char straddling \
             a slice boundary PANICKED instead of returning Err"
        );

        // And the recovered result must be a clean Parse error whose
        // diagnostic mentions the color contract.
        let result = outcome.unwrap();
        match result {
            Err(ThemeError::Parse(_, _, msg)) => {
                let display = ThemeError::Parse(0, 0, msg.clone()).to_string();
                assert!(
                    msg.contains("color")
                        || msg.contains("hex")
                        || msg.contains("#RRGGBB")
                        || display.contains("color")
                        || display.contains("hex"),
                    "Parse diagnostic should reference the color/hex contract, got: {msg:?}"
                );
            }
            Err(other) => panic!(
                "expected Err(ThemeError::Parse(..)) for a multibyte color hex, got {other:?}"
            ),
            Ok(_) => {
                panic!("multibyte color hex must not parse to a valid Theme; expected Err(Parse)")
            }
        }
    });
}

/// NEGATIVE CONTROL (stays GREEN before AND after the fix). A multibyte
/// char that is BYTE-ALIGNED to EVERY slice cut point does NOT panic at
/// HEAD — it already returns a clean `Err` because `u8::from_str_radix`
/// on the multibyte slice fails to parse. `é` = U+00E9 = 2 UTF-8 bytes;
/// placed at offset 0 of the post-`#` hex it occupies bytes 0..2, so the
/// `6 =>` arm's cuts at bytes 2/4/6 ALL land on char boundaries
/// (`é`|`0`|`0`|`F`|`F` → hex = `é00FF`, 2+4 = 6 bytes). No slice
/// straddles a char, so no panic; `from_str_radix("é", 16)` errors →
/// clean `Err(Parse)`. This is the TRUE byte-aligned control: same
/// `Err` outcome the headline fix produces, reached WITHOUT a panic
/// even at HEAD. (NB: a 3-byte char like `€` at offset 0 is NOT
/// byte-aligned — its end at byte 3 straddles the cut at byte 2 — so it
/// panics at HEAD just like the headline case; that is covered by the
/// totality proptest, not used as the static negative control here.)
#[test]
#[serial(theme_system_signal)]
fn multibyte_hex_byte_aligned_stays_clean_err() {
    on_main(|| {
        // `é`(2 bytes) + `00FF`(4 ASCII bytes) = 6-byte hex; cuts at
        // 2/4/6 all align to char boundaries → no panic at HEAD.
        let (_temp, path) = write_theme("[colors]\nbackground = \"#\u{e9}00FF\"\n");

        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| theme_from_path(&path)));
        assert!(
            outcome.is_ok(),
            "byte-aligned multibyte hex must not panic (negative control)"
        );
        assert!(
            matches!(outcome.unwrap(), Err(ThemeError::Parse(..))),
            "byte-aligned multibyte hex must return a clean Parse Err"
        );
    });
}

/// VALID-PARSE CONTROL (stays GREEN before AND after the fix). A pure
/// ASCII `#RRGGBB` and `#RRGGBBAA` must still parse to the EXACT channel
/// tuple — proves the `!hex.is_ascii()` gate is a no-op on conforming
/// hex and the `6 =>` / `8 =>` arms are unchanged.
#[test]
#[serial(theme_system_signal)]
fn valid_ascii_hex_parses_to_exact_channels() {
    on_main(|| {
        // #RRGGBB
        let (_t1, p1) = write_theme("[colors]\nbackground = \"#abcdef\"\n");
        let sig = theme_from_path(&p1).expect("valid #RRGGBB parses");
        let bg = sig.peek().background;
        assert_eq!(
            (bg.r(), bg.g(), bg.b(), bg.a()),
            (0xab, 0xcd, 0xef, 0xff),
            "#abcdef must decode to (0xab,0xcd,0xef,0xff)"
        );
        assert_eq!(bg, Color::rgb(0xab, 0xcd, 0xef));

        // #RRGGBBAA
        let (_t2, p2) = write_theme("[colors]\nbackground = \"#11223344\"\n");
        let sig2 = theme_from_path(&p2).expect("valid #RRGGBBAA parses");
        let bg2 = sig2.peek().background;
        assert_eq!(
            (bg2.r(), bg2.g(), bg2.b(), bg2.a()),
            (0x11, 0x22, 0x33, 0x44),
            "#11223344 must decode to (0x11,0x22,0x33,0x44)"
        );
        assert_eq!(bg2, Color::rgba(0x11, 0x22, 0x33, 0x44));
    });
}

// ─────────────────────────────────────────────────────────────────────
// (b) FINITENESS / DOMAIN — AP#15 leak witnesses.
// ─────────────────────────────────────────────────────────────────────

/// HEADLINE finiteness leak (AP#18 revert-replay). `font_size_body =
/// 1.0e999` saturates `f32::parse` to `+Inf`.
///
/// Pre-fix: `theme_from_path` SUCCEEDS and the parsed
/// `theme.font_size_body` is NOT finite (+Inf leaks into the Theme).
/// Because this body takes the SUCCESS path at HEAD it allocates a
/// signal; we assert the leaked value is non-finite → RED at HEAD.
/// Post-fix: `theme_from_path` returns `Err(Parse)` (non-finite float
/// rejected) → the `Err` branch asserts the rejection → GREEN.
#[test]
#[serial(theme_system_signal)]
fn font_size_overflow_exponent_rejected_not_infinite() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = 1.0e999\n");
        match theme_from_path(&path) {
            Ok(sig) => {
                // PRE-FIX leak path: the parse succeeded, so the only way
                // this is acceptable is if the value is FINITE. At HEAD it
                // is +Inf, which fails this assertion → RED-for-the-right
                // -reason (the leak). Post-fix this Ok arm is unreachable.
                let v = sig.peek().font_size_body();
                assert!(
                    v.is_finite(),
                    "font_size_body = 1.0e999 leaked a NON-FINITE value ({v}) into the Theme; \
                     the parser must reject non-finite floats"
                );
            }
            Err(ThemeError::Parse(_, _, msg)) => {
                // POST-FIX: rejected with a clear non-finite diagnostic.
                assert!(
                    msg.contains("finite") || msg.contains("range") || msg.contains("font_size"),
                    "non-finite rejection should explain itself, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected Parse Err or finite Ok, got {other:?}"),
        }
    });
}

/// Companion finiteness leak: `1.5e40` overflows `f32` to `+Inf` too.
/// Same RED-at-HEAD / GREEN-post-fix shape.
#[test]
#[serial(theme_system_signal)]
fn font_size_e40_rejected_not_infinite() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nheading = 1.5e40\n");
        match theme_from_path(&path) {
            Ok(sig) => {
                let v = sig.peek().font_size_heading();
                assert!(
                    v.is_finite(),
                    "font_size_heading = 1.5e40 leaked a non-finite value ({v}); must be rejected"
                );
            }
            Err(ThemeError::Parse(..)) => { /* post-fix: rejected. ok. */ }
            Err(other) => panic!("expected Parse Err or finite Ok, got {other:?}"),
        }
    });
}

/// Non-positive font size must be rejected post-fix (a size of 0 or
/// negative is nonsensical layout input). At HEAD it leaks verbatim.
#[test]
#[serial(theme_system_signal)]
fn nonpositive_font_size_rejected() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = -1.0\n");
        match theme_from_path(&path) {
            Ok(sig) => {
                let v = sig.peek().font_size_body();
                assert!(
                    v > 0.0,
                    "font_size_body = -1.0 leaked a non-positive value ({v}); must be rejected"
                );
            }
            Err(ThemeError::Parse(..)) => { /* post-fix: rejected. ok. */ }
            Err(other) => panic!("expected Parse Err or positive Ok, got {other:?}"),
        }
    });
}

/// CARD B3 re-pin. A
/// negative SPACING step is the surviving out-of-domain case: `validate_nonneg`
/// must reject it as a clean `Err`, never leak a negative inset into the Theme.
#[test]
#[serial(theme_system_signal)]
fn negative_spacing_rejected() {
    on_main(|| {
        let (_temp, path) = write_theme("[spacing]\nmd = -1.0\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("non-negative"),
                    "a negative spacing step must reject with a non-negative diagnostic, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected a non-negative Parse Err, got {other:?}"),
            Ok(_) => panic!("spacing.md = -1.0 must be REJECTED, not leaked into the Theme"),
        }
    });
}

/// CARD B3 re-pin. A valid spacing step must
/// still parse to the exact value — proves the `validate_nonneg` guard is a
/// no-op on conforming input.
#[test]
#[serial(theme_system_signal)]
fn valid_spacing_parses_exact() {
    on_main(|| {
        let (_temp, path) = write_theme("[spacing]\nmd = 6.0\n");
        let sig = theme_from_path(&path).expect("valid spacing parses");
        assert_eq!(
            sig.peek().spacing.md,
            6.0,
            "spacing.md = 6.0 must parse exact"
        );
    });
}

/// NEGATIVE CONTROL (stays GREEN both sides). A valid finite font size
/// must still parse to the exact value. Proves the finiteness guard is
/// a no-op on conforming input.
#[test]
#[serial(theme_system_signal)]
fn valid_font_size_parses_exact() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = 14.0\n");
        let sig = theme_from_path(&path).expect("valid font size parses");
        assert_eq!(sig.peek().font_size_body(), 14.0);
    });
}

/// CARD B3F regression class. The type SIZES moved out of `[typography]`
/// (which now carries ONLY `font_family`) into the `[type_scale]` ramp, so
/// the RETIRED `[typography] font_size_body` key is now a HARD parse error,
/// NOT a silently-tolerated legacy alias. This is the exact class that RED'd
/// the two `phase3_hot_reload_state_preservation` fixtures on the branch: a
/// fixture STILL emitting the old key must be REJECTED with the specific
/// unknown-field diagnostic naming both the table and the key — never
/// accepted, never leaked as `type_scale.body`. Band-aid-immune: an alias
/// shim that quietly mapped `[typography] font_size_body` back onto
/// `type_scale.body` would take the `Ok` arm and flip this RED.
#[test]
#[serial(theme_system_signal)]
fn retired_typography_font_size_body_key_is_a_hard_parse_error() {
    on_main(|| {
        let (_temp, path) = write_theme("[typography]\nfont_size_body = 14.0\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("unknown field")
                        && msg.contains("typography")
                        && msg.contains("font_size_body"),
                    "the retired `[typography] font_size_body` key must reject with an \
                     unknown-field diagnostic naming the table AND key, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected an unknown-field Parse Err, got {other:?}"),
            Ok(_) => panic!(
                "the retired `[typography] font_size_body` key must be REJECTED, not \
                 accepted (or silently aliased onto type_scale.body)"
            ),
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// Preserved clean-Err contracts (stay GREEN both sides). These pin that
// the finiteness fix does NOT change the pre-existing error behavior for
// bare `nan`/`inf` (no dot → i64 parse path) and dotless overflow.
// ─────────────────────────────────────────────────────────────────────

/// Bare `nan` (no dot) already routes to the i64-parse path → clean
/// "malformed integer" Err at HEAD; must stay that way.
#[test]
#[serial(theme_system_signal)]
fn bare_nan_stays_integer_parse_err() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = nan\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("integer"),
                    "bare `nan` must stay a 'malformed integer' Err, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected integer Parse Err for bare `nan`, got {other:?}"),
            Ok(_) => panic!("bare `nan` must not parse to a valid Theme"),
        }
    });
}

/// Bare `inf` (no dot) → same i64-parse 'malformed integer' Err.
#[test]
#[serial(theme_system_signal)]
fn bare_inf_stays_integer_parse_err() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = inf\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("integer"),
                    "bare `inf` must stay a 'malformed integer' Err, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected integer Parse Err for bare `inf`, got {other:?}"),
            Ok(_) => panic!("bare `inf` must not parse to a valid Theme"),
        }
    });
}

/// INTEGER OVERFLOW — the `s.parse::<i64>()` branch (toml_parser.rs) must
/// REJECT an out-of-`i64`-range literal as a clean "malformed integer"
/// `Err`, never silently wrap/truncate it into the `Theme`. At HEAD the
/// `parse::<i64>()` Errs on overflow (no wrap) — this pins that property.
///
/// MUTATION GUARD: widening the parse to a larger type that *accepts* the
/// literal and casts back (`s.parse::<i128>().map(|n| n as i64)`) would
/// truncate `99999999999999999999999` (> `i64::MAX`) into some in-range
/// `i64`, coerce it to a finite `f32`, and `theme_from_path` would
/// SUCCEED with a garbage font size — flipping the `Err` arm below RED.
/// Band-aid-immune: the only way to keep this GREEN is to genuinely
/// reject the overflowing literal (which `parse::<i64>()` does), not to
/// reproduce a value. The dotless overflow also exercises the i64 path
/// rather than the float arm.
#[test]
#[serial(theme_system_signal)]
fn i64_overflow_integer_rejected_not_wrapped() {
    on_main(|| {
        // 23 nines ≈ 1e23, far beyond i64::MAX (≈9.22e18). No dot → the
        // float arm is skipped → `s.parse::<i64>()` is the failing step.
        let (_temp, path) = write_theme("[type_scale]\nbody = 99999999999999999999999\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("integer"),
                    "an out-of-i64-range literal must be a 'malformed integer' Err \
                     (not a wrapped value), got: {msg:?}"
                );
            }
            Err(other) => panic!("expected a 'malformed integer' Parse Err, got {other:?}"),
            Ok(_) => panic!(
                "an out-of-i64-range integer must be REJECTED, not silently \
                 wrapped/truncated into the Theme"
            ),
        }
    });
}

/// Companion: a NEGATIVE out-of-i64-range literal (below `i64::MIN`) must
/// also reject cleanly. Pins the lower overflow edge of the same branch.
#[test]
#[serial(theme_system_signal)]
fn i64_underflow_integer_rejected_not_wrapped() {
    on_main(|| {
        let (_temp, path) = write_theme("[type_scale]\nbody = -99999999999999999999999\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_, _, msg)) => {
                assert!(
                    msg.contains("integer"),
                    "a below-i64::MIN literal must be a 'malformed integer' Err, got: {msg:?}"
                );
            }
            Err(other) => panic!("expected a 'malformed integer' Parse Err, got {other:?}"),
            Ok(_) => panic!("a below-i64::MIN integer must be REJECTED, not wrapped"),
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// (d) ROUND-TRIP — a Theme built from valid finite/in-range overrides
// serialized to the supported TOML subset re-parses equal on the
// parseable fields. Stays GREEN both sides (no defect; pins the
// happy-path is preserved end-to-end).
// ─────────────────────────────────────────────────────────────────────

#[test]
#[serial(theme_system_signal)]
fn round_trip_valid_overrides_reparses_equal() {
    on_main(|| {
        // Serialize a known-good set of overrides into the supported TOKEN
        // subset (colors as #RRGGBBAA, the type ramp, a spacing step). Then
        // re-parse and assert each parseable field. CARD B3 re-pin: the type
        // sizes moved from `[typography] font_size_*` into `[type_scale]`, and
        // the retired `[button.hover] opacity` line is replaced by a `[spacing]`
        // step (a surviving token).
        let toml = "\
[colors]
background = \"#10203040\"
primary = \"#ddccbb\"
[type_scale]
body = 13.0
heading = 22.0
[spacing]
md = 9.0
";
        let (_temp, path) = write_theme(toml);
        let sig = theme_from_path(&path).expect("round-trip overrides parse");
        let theme = sig.peek();

        assert_eq!(theme.background, Color::rgba(0x10, 0x20, 0x30, 0x40));
        assert_eq!(theme.primary, Color::rgb(0xdd, 0xcc, 0xbb));
        assert_eq!(theme.font_size_body(), 13.0);
        assert_eq!(theme.font_size_heading(), 22.0);
        assert_eq!(theme.spacing.md, 9.0);
    });
}

/// Card `w3-03` — `[disabled] opacity` hot-reloads THE disabled dim; a value
/// outside `0..=1` (or non-finite) is a parse error, never a silent clamp.
#[test]
#[serial(theme_system_signal)]
fn the_disabled_opacity_key_round_trips_and_rejects_out_of_range() {
    on_main(|| {
        let (_temp, path) = write_theme("[disabled]\nopacity = 0.42\n");
        let t = theme_from_path(&path)
            .expect("`[disabled] opacity` parses")
            .peek();
        assert_eq!(t.disabled_opacity, 0.42);
        for bad in ["1.5", "-0.1"] {
            let (_temp, path) = write_theme(&format!("[disabled]\nopacity = {bad}\n"));
            assert!(
                matches!(theme_from_path(&path), Err(ThemeError::Parse(..))),
                "`[disabled] opacity = {bad}` must be rejected"
            );
        }
    });
}

/// Card `w3-03` — `[muted] opacity` hot-reloads the secondary-ink opacity; a
/// value outside `0..=1` is a parse error.
#[test]
#[serial(theme_system_signal)]
fn the_muted_opacity_key_round_trips_and_rejects_out_of_range() {
    on_main(|| {
        let (_temp, path) = write_theme("[muted]\nopacity = 0.61\n");
        let t = theme_from_path(&path)
            .expect("`[muted] opacity` parses")
            .peek();
        assert_eq!(t.muted_opacity, 0.61);
        for bad in ["1.5", "-0.1"] {
            let (_temp, path) = write_theme(&format!("[muted]\nopacity = {bad}\n"));
            assert!(
                matches!(theme_from_path(&path), Err(ThemeError::Parse(..))),
                "`[muted] opacity = {bad}` must be rejected"
            );
        }
    });
}

/// theme-roles: every `[colors]` key — the eighteen roles — parses into its own
/// field (distinct values, so a key wired to the wrong field is caught).
#[test]
#[serial(theme_system_signal)]
fn every_color_role_key_round_trips() {
    on_main(|| {
        const KEYS: [&str; 18] = [
            "primary",
            "on_primary",
            "secondary",
            "on_secondary",
            "background",
            "surface",
            "on_background",
            "on_background_muted",
            "error",
            "on_error",
            "success",
            "on_success",
            "warning",
            "on_warning",
            "info",
            "on_info",
            "selection",
            "on_selection",
        ];
        let mut toml = String::from("[colors]\n");
        for (i, key) in KEYS.iter().enumerate() {
            toml.push_str(&format!("{key} = \"#{:02x}5a7b\"\n", i + 1));
        }
        let (_temp, path) = write_theme(&toml);
        let t = theme_from_path(&path)
            .expect("every color key parses")
            .peek();
        let got = [
            t.primary,
            t.on_primary,
            t.secondary,
            t.on_secondary,
            t.background,
            t.surface,
            t.on_background,
            t.on_background_muted,
            t.error,
            t.on_error,
            t.success,
            t.on_success,
            t.warning,
            t.on_warning,
            t.info,
            t.on_info,
            t.selection,
            t.on_selection,
        ];
        for (i, (key, color)) in KEYS.iter().zip(got).enumerate() {
            assert_eq!(color, Color::rgb(i as u8 + 1, 0x5a, 0x7b), "[colors] {key}");
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// (e) PARSE-TIME FINITENESS FILTER — distinct-diagnostic mutation pin.
//
// `parse_value`'s float arm rejects a non-finite `f32` with the SPECIFIC
// message "non-finite number is not allowed" at the VALUE's lex column,
// BEFORE `as_f32`/`validate_positive`/`validate_nonneg` ever run. The
// apply-time domain validators ALSO reject non-finite values, but with a
// DIFFERENT message ("must be a finite, positive number" /
// "must be a finite, non-negative number") and at col 1 (they hard-code the
// column). The older finiteness witnesses only check `msg.contains("finite")`,
// which BOTH messages satisfy — so dropping the parse-time guard survives
// them. These two pins assert the EXACT parse-time message string AND the
// value-position column (col > 1), so deleting / no-op'ing the
// `if !v.is_finite()` reject in `parse_value` (toml_parser.rs) — which
// shifts the diagnostic to the apply-time validator's wording at col 1 —
// flips them RED. Band-aid-immune: a band-aid that re-derives the parse
// message at apply time would have to reproduce the value-column too,
// which the apply layer structurally does not carry.
// ─────────────────────────────────────────────────────────────────────

/// The PARSE-TIME non-finite filter owns the diagnostic for a non-finite
/// dotted `font_size_body`. Pinning the exact message + value-column kills
/// a "drop the `parse_value` is_finite guard" mutant (which would instead
/// surface `validate_font_size`'s "must be a finite, positive number" at
/// col 1).
#[test]
#[serial(theme_system_signal)]
fn parse_time_filter_owns_nonfinite_font_size_diagnostic() {
    on_main(|| {
        // `1.0e999` overflows `f32::parse` to `+Inf`. The float arm's
        // `is_finite` reject fires before the value ever reaches
        // `validate_font_size`.
        let (_temp, path) = write_theme("[type_scale]\nbody = 1.0e999\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_line, col, msg)) => {
                assert_eq!(
                    msg, "non-finite number is not allowed: `1.0e999`",
                    "the PARSE-TIME float-arm filter must own this diagnostic; \
                     a different message means the parse_value is_finite guard \
                     was dropped and the apply-time validator caught it instead"
                );
                assert!(
                    col > 1,
                    "the parse-time filter reports the VALUE's lex column (>1); \
                     col == 1 means the apply-time validator produced the Err, got col {col}"
                );
            }
            Err(other) => panic!("expected a parse-time non-finite Parse Err, got {other:?}"),
            Ok(_) => panic!("font_size_body = 1.0e999 must be rejected, not parsed"),
        }
    });
}

/// CARD B3 re-pin.
/// Same parse-time-filter ownership for a non-finite dotted RADIUS step (a
/// surviving token). Dropping the `parse_value` `is_finite` guard would instead
/// surface `validate_nonneg`'s "must be a finite, non-negative number" at col 1.
#[test]
#[serial(theme_system_signal)]
fn parse_time_filter_owns_nonfinite_radius_diagnostic() {
    on_main(|| {
        let (_temp, path) = write_theme("[radius]\nlg = 1.0e999\n");
        match theme_from_path(&path) {
            Err(ThemeError::Parse(_line, col, msg)) => {
                assert_eq!(
                    msg, "non-finite number is not allowed: `1.0e999`",
                    "the PARSE-TIME float-arm filter must own this diagnostic; \
                     a different message means the parse_value is_finite guard was dropped"
                );
                assert!(
                    col > 1,
                    "parse-time filter reports the value column (>1); col {col} == 1 \
                     would mean the apply-time validator produced the Err"
                );
            }
            Err(other) => panic!("expected a parse-time non-finite Parse Err, got {other:?}"),
            Ok(_) => panic!("radius.lg = 1.0e999 must be rejected, not parsed"),
        }
    });
}
