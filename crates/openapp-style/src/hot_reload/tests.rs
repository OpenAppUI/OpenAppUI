//! Unit tests for the hand-written TOML parser (SD-6).
//!
//! The boundary seam tests (SD-8/9/10) live in
//! `crates/openapp-style/tests/seam_hot_reload_*.rs` and exercise the
//! full filesystem → debouncer → signal pipeline. These unit tests
//! cover the parser in isolation:
//!
//! - Successful parses (every supported TOKEN field — color roles + the
//!   type / spacing / radius / elevation ramps + the light/dark selector)
//! - Error paths (every unsupported TOML production + every
//!   unknown-field diagnostic) — verifies the line/col tracking
//!   and the diagnostic message quality
//!
//! These tests are intentionally exhaustive: a regression in parser
//! diagnostic quality is a user-facing regression, and the parser is
//! judged by its diagnostics rather than by correctness alone.

use openapp_paint::Color;

use super::toml_parser::parse_theme_toml;
use crate::error::ThemeError;

// ─── Happy-path coverage ─────────────────────────────────────────────────

#[test]
fn parser_returns_light_theme_for_empty_input() {
    let theme = parse_theme_toml("").expect("empty input parses to light defaults");
    assert_eq!(theme.background, Color::rgb(0xF5, 0xF5, 0xF7));
}

#[test]
fn parser_overrides_colors_table_background() {
    let toml = r##"
[colors]
background = "#000000"
"##;
    let theme = parse_theme_toml(toml).expect("valid TOML parses");
    assert_eq!(theme.background, Color::rgb(0, 0, 0));
}

#[test]
fn parser_handles_rgba_color_hex() {
    let toml = r##"
[colors]
primary = "#abcdef80"
"##;
    let theme = parse_theme_toml(toml).expect("valid 8-hex parses");
    assert_eq!(theme.primary, Color::rgba(0xab, 0xcd, 0xef, 0x80));
}

// CARD B3 re-pin: font_family stays under `[typography]`; the type SIZES moved
// out of `[typography].font_size_{body,heading}` into the `[type_scale]` ramp
// (`body` / `heading`). PINNED BEFORE B3: `[typography] font_size_body = 16.5,
// font_size_heading = 28`.
#[test]
fn parser_overrides_typography_and_type_scale_fields() {
    let toml = r##"
[typography]
font_family = "Helvetica Neue"

[type_scale]
body = 16.5
heading = 28
"##;
    let theme = parse_theme_toml(toml).expect("typography + type_scale parse");
    assert_eq!(theme.font_family, "Helvetica Neue");
    assert!((theme.font_size_body() - 16.5).abs() < 1e-6);
    assert!((theme.font_size_heading() - 28.0).abs() < 1e-6);
}

#[test]
fn parser_skips_comments_and_blank_lines() {
    let toml = r##"
# top-level comment

[colors]
# inline comment before key
background = "#000000"  # trailing comment

# blank table not allowed but blank line is
"##;
    let theme = parse_theme_toml(toml).expect("comments + blank lines are skipped");
    assert_eq!(theme.background, Color::rgb(0, 0, 0));
}

#[test]
fn parser_accepts_integer_where_float_expected() {
    let toml = r##"
[type_scale]
body = 14
"##;
    let theme = parse_theme_toml(toml).expect("int coerces to f32");
    assert!((theme.font_size_body() - 14.0).abs() < 1e-6);
}

// ─── Error-path coverage (diagnostic quality) ───────────────────────────

#[test]
fn parser_rejects_unknown_field_with_line_col_and_table() {
    let toml = "[colors]\nbackround = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("typo must error");
    match err {
        ThemeError::Parse(line, _col, msg) => {
            assert_eq!(line, 2, "line must be 2");
            assert!(
                msg.contains("unknown field") && msg.contains("backround"),
                "msg must mention the typo: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_unknown_table() {
    let toml = "[colours]\nbackground = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("unknown table errors");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 1);
            assert!(msg.contains("unknown table") && msg.contains("colours"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_top_level_key_without_table() {
    let toml = "background = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("top-level key errors");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 1);
            assert!(msg.contains("table"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_arrays_of_tables() {
    let toml = "[[layers]]\nname = \"a\"\n";
    let err = parse_theme_toml(toml).expect_err("[[ syntax errors");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 1);
            assert!(msg.contains("arrays of tables"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_unterminated_table_header() {
    let toml = "[colors\nbackground = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("missing `]` errors");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 1);
            assert!(msg.contains("unterminated table header"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_deep_nested_table_headers() {
    let toml = "[colors.shades.dark]\nblack = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("[a.b.c] errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("one level deep"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_inline_tables() {
    let toml = "[colors]\nbackground = { r = 0, g = 0, b = 0 }\n";
    let err = parse_theme_toml(toml).expect_err("inline tables error");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("inline tables"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_array_values() {
    let toml = "[colors]\nbackground = [0, 0, 0]\n";
    let err = parse_theme_toml(toml).expect_err("arrays error");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("array values"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_hex_integer_literal() {
    let toml = "[type_scale]\nbody = 0xff\n";
    let err = parse_theme_toml(toml).expect_err("hex int errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("hex/octal/binary"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_unterminated_string() {
    let toml = "[colors]\nbackground = \"#000\n";
    let err = parse_theme_toml(toml).expect_err("unterminated string errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("unterminated string"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_malformed_color() {
    let toml = "[colors]\nbackground = \"red\"\n";
    let err = parse_theme_toml(toml).expect_err("named color errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("color must start with `#`"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_malformed_hex_digits() {
    let toml = "[colors]\nbackground = \"#ZZGGBB\"\n";
    let err = parse_theme_toml(toml).expect_err("non-hex chars error");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("malformed color hex digits"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_type_mismatch_color_as_float() {
    let toml = "[colors]\nbackground = 0.5\n";
    let err = parse_theme_toml(toml).expect_err("float-as-color errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("expected a hex color string"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_type_mismatch_string_as_float() {
    let toml = "[type_scale]\nbody = \"fourteen\"\n";
    let err = parse_theme_toml(toml).expect_err("string-as-float errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("expected a number"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_dotted_key_at_value_position() {
    let toml = "[colors]\nshades.dark = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("dotted keys error");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("dotted keys are not supported"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_rejects_missing_value() {
    let toml = "[colors]\nbackground =\n";
    let err = parse_theme_toml(toml).expect_err("missing value errors");
    match err {
        ThemeError::Parse(_, _, msg) => {
            assert!(msg.contains("missing value"));
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

#[test]
fn parser_line_numbers_are_one_indexed() {
    // 5-line file; the unknown field is on line 4.
    let toml = "\n\n[colors]\nbackround = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("typo must error");
    match err {
        ThemeError::Parse(line, _, _) => assert_eq!(line, 4),
        other => panic!("expected Parse, got {other:?}"),
    }
}

// ─── WF-3 airtight: remaining genuinely-uncovered diagnostics ────────────
//
// These cover the `parse_table_header` / `parse_key_value` / `as_f32` /
// `as_string` / `parse_value` / `apply_field` error arms that were not yet
// driven by any unit OR integration test (per the WF-3 `--show-missing-lines`
// triage: toml_parser.rs lines 153-157, 172-176, 202-207, 210-214, 312-316,
// 323-327, 419-423, 435/438, 523-530, 548-555, 560-567, 574-579, 583-591).
// Each asserts the SPECIFIC `ThemeError::Parse(line, col, msg)` substring —
// the documented "no silent breakage" v0.1 diagnostic contract — never a bare
// `is_err()` proxy.

/// `parse_table_header`: an EMPTY header `[]` is a HARD ERROR (lines 153-157).
#[test]
fn parser_rejects_empty_table_header() {
    let toml = "[]\nbackground = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("empty header `[]` must error");
    match err {
        ThemeError::Parse(line, col, msg) => {
            assert_eq!(line, 1, "the `[]` is on line 1");
            assert_eq!(col, 2, "diagnostic points at the empty inner at col 2");
            assert!(
                msg.contains("empty table header"),
                "msg must name the empty-header diagnostic: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `parse_table_header`: an INVALID character inside a header (a space here)
/// is a HARD ERROR (lines 172-176). The header passes the bracket + dot-count
/// gates but fails the per-char allowlist.
#[test]
fn parser_rejects_invalid_char_in_table_header() {
    let toml = "[col ors]\nbackground = \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("space in header must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 1);
            assert!(
                msg.contains("invalid character") && msg.contains("col ors"),
                "msg must name the invalid char + the header text: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `parse_key_value`: a non-header, non-blank line with NO `=` is a HARD
/// ERROR — "expected `=` in key-value pair" (lines 202-207). Distinct from the
/// missing-VALUE case (`key =` with nothing after); here there is no `=` at all.
#[test]
fn parser_rejects_key_value_line_without_equals() {
    let toml = "[colors]\nbackground\n";
    let err = parse_theme_toml(toml).expect_err("a bare key with no `=` must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("expected `=`"),
                "msg must name the missing `=`: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `parse_key_value`: an EMPTY key (`= "#000"`, nothing on the left of `=`)
/// is a HARD ERROR — "empty key on left of `=`" (lines 210-214).
#[test]
fn parser_rejects_empty_key_left_of_equals() {
    let toml = "[colors]\n= \"#000\"\n";
    let err = parse_theme_toml(toml).expect_err("an empty key must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("empty key"),
                "msg must name the empty-key diagnostic: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `TomlValue::as_color`: a hex of the WRONG LENGTH (here `#fff` — 3 digits,
/// not 6 or 8) is a HARD ERROR — "color must be #RRGGBB or #RRGGBBAA"
/// (lines 312-316). It passes the `#`-prefix + ASCII gates but lands on the
/// `_ =>` length arm.
#[test]
fn parser_rejects_color_hex_of_wrong_length() {
    let toml = "[colors]\nbackground = \"#fff\"\n";
    let err = parse_theme_toml(toml).expect_err("3-digit hex must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("color must be #RRGGBB or #RRGGBBAA"),
                "msg must name the length contract: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `TomlValue::as_string`: a NON-string value where a string is expected
/// (`font_family = 14`, an int) is a HARD ERROR — "expected a string"
/// (lines 323-327). `font_family` is the only `as_string` consumer.
#[test]
fn parser_rejects_non_string_for_font_family() {
    let toml = "[typography]\nfont_family = 14\n";
    let err = parse_theme_toml(toml).expect_err("int-as-font-family must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("expected a string"),
                "msg must name the string-type mismatch: got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `parse_value`: a TRIPLE-QUOTED string surfaces the trailing-junk diagnostic
/// — the lexer finds the closing `"` at the SECOND of the three opening quotes
/// (`end == 0`), leaving the third `"` as non-empty `after`, so the
/// trailing-junk gate (which precedes the multiline guard) fires first. This
/// pins the OBSERVED diagnostic for `"""...`; the `rest.starts_with("\"\"")`
/// multiline arm (lines 418-424) is consequently dominated/unreachable and is
/// classified EQUIVALENT (a redundant defensive
/// guard — triple-quotes always trip the trailing-junk check first).
#[test]
fn parser_triple_quote_surfaces_trailing_junk_diagnostic() {
    let toml = "[colors]\nbackground = \"\"\"\n";
    let err = parse_theme_toml(toml).expect_err("triple-quote must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("trailing junk after string value"),
                "msg must surface the trailing-junk diagnostic (the multiline \
                 guard is dominated): got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

/// `parse_value`: a bare `true` / `false` BOOL literal is recognized by the
/// lexer — there is no Theme field with a `bool` type,
/// so the parsed `Bool` flows to `as_color`'s non-`Str` arm and surfaces a
/// clean type-mismatch diagnostic. This drives the `Bool(true)` AND
/// `Bool(false)` lexer arms (the observable is the downstream type-mismatch
/// message that NAMES the `Bool` variant, proving the lexer produced it).
#[test]
fn parser_lexes_bool_literals_then_type_mismatches() {
    for (literal, needle) in [("true", "Bool(true)"), ("false", "Bool(false)")] {
        let toml = format!("[colors]\nbackground = {literal}\n");
        let err = parse_theme_toml(&toml).expect_err("bool-as-color must error");
        match err {
            ThemeError::Parse(line, _, msg) => {
                assert_eq!(line, 2);
                assert!(
                    msg.contains("expected a hex color string") && msg.contains(needle),
                    "msg must show the lexer produced {needle}: got {msg}"
                );
            }
            other => panic!("expected Parse, got {other:?}"),
        }
    }
}

// ─── pump_pending_reloads return-count contract (deterministic) ──────────

/// **Deterministic, FS-free witness of the `pump_pending_reloads`
/// return-value contract** (the count of `Signal::set` calls made).
///
/// Reloads queued between two drains COALESCE: the pump applies only the
/// NEWEST queued theme (the one that matches the file on disk now), so a
/// burst of three sends is ONE `Signal::set` and one subscriber wave.
/// Driven through the private `register_pump` seam with CONTROLLED `mpsc`
/// sends, so the count is a pure function of the channel contents — no
/// debouncer, no filesystem, no timing. A `total += 2` mutation yields 2;
/// a constant return diverges; a `total` that never increments yields 0;
/// applying the OLDEST instead of the newest leaves the wrong background.
#[test]
fn pump_pending_reloads_applies_only_the_newest_queued_theme() {
    use crate::theme::Theme;
    use openapp_signals::Signal;
    use std::path::PathBuf;
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<Theme>();
    let signal = Signal::new(Theme::light());
    super::register_pump(
        rx,
        signal.downgrade(),
        PathBuf::from("/test/pump-count/theme.toml"),
        None,
    );

    // Nothing sent yet => no drains => exactly 0 sets.
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        0,
        "no pending channel sends must drain to 0 Signal::set calls"
    );

    // Three queued themes => ONE set, carrying the newest.
    let oldest = parse_theme_toml("[colors]\nbackground = \"#010101\"\n").expect("oldest");
    let middle = parse_theme_toml("[colors]\nbackground = \"#020202\"\n").expect("middle");
    let newest = parse_theme_toml("[colors]\nbackground = \"#030303\"\n").expect("newest");
    for theme in [oldest, middle, newest.clone()] {
        tx.send(theme).expect("send into live channel");
    }
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        1,
        "3 queued themes => exactly 1 Signal::set (the pump coalesces to the newest)"
    );
    assert_eq!(
        signal.peek().background,
        newest.background,
        "the coalesced set must carry the NEWEST queued theme"
    );

    // Drained => the next pump returns 0 (the try_recv loop emptied it).
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        0,
        "an already-drained channel must pump to 0"
    );
}

// ─── SD-5 asset producers (`watched_font` / `watched_image`) ──────────────
//
// The v0.1 `unimplemented!()` deferral is GONE: `watched_font` /
// `watched_image` now watch + decode real files (the live FS → debouncer →
// reload pipeline is pinned by `tests/seam_hot_reload_watched_font_reloads_on_change`
// + `..._image_...`). Here we pin only the deterministic, FS-free fail-fast
// contract: a missing path returns `AssetError::NotFound` BEFORE any watcher
// is spawned (SD-4 Pitfall 1) — NOT a panic, and NOT a silent never-firing
// signal. A regression that swaps fail-fast back to an unwrap/panic, or that
// returns a live watcher for a missing file, RED-flips these.

#[test]
fn watched_font_missing_path_is_not_found_not_panic() {
    let err = super::watched_font("/nonexistent/hot-reload/missing.ttf")
        .expect_err("a missing font path must return Err, not a live watcher");
    match err {
        crate::error::AssetError::NotFound(p) => {
            assert!(
                p.to_string_lossy().contains("missing.ttf"),
                "NotFound must carry the requested path; got {p:?}"
            );
        }
        other => panic!("expected AssetError::NotFound, got {other:?}"),
    }
}

#[test]
fn watched_image_missing_path_is_not_found_not_panic() {
    let err = super::watched_image("/nonexistent/hot-reload/missing.png")
        .expect_err("a missing image path must return Err, not a live watcher");
    match err {
        crate::error::AssetError::NotFound(p) => {
            assert!(
                p.to_string_lossy().contains("missing.png"),
                "NotFound must carry the requested path; got {p:?}"
            );
        }
        other => panic!("expected AssetError::NotFound, got {other:?}"),
    }
}

// ─── AssetPump drain arms (deterministic, FS-free, no real Skia decode) ───
//
// Drive `AssetPump::drain` through the private `register_asset_pump` seam
// with a CONTROLLED decode closure + caller-owned `Sender`, so every arm
// (Ok→set+count, Err→keep-prior+no-count, Disconnected→drop) is a pure
// function of channel contents. The handle's `path()` is the observable
// (needs no Skia); `Image::new_empty()` is a valid no-Skia placeholder.
// These pin the best-effort-recovery contract + the count contract + the
// heterogeneous `Box<dyn Pump>` generalization that the FS seam tests
// exercise non-deterministically.

/// Decode closure: bytes `"BAD"` fail; any other bytes decode to an
/// `ImageHandle` whose `path()` is the UTF-8 of the bytes (the observable).
fn marker_decode(bytes: &[u8]) -> Result<super::ImageHandle, crate::error::AssetError> {
    let s = std::str::from_utf8(bytes).unwrap_or("non-utf8").to_string();
    if s == "BAD" {
        Err(crate::error::AssetError::Parse(
            "controlled decode failure".into(),
        ))
    } else {
        Ok(super::ImageHandle::new(
            std::path::PathBuf::from(s),
            openapp_paint::Image::new_empty(),
        ))
    }
}

#[test]
fn asset_pump_sets_on_ok_and_keeps_prior_on_decode_err() {
    use openapp_signals::Signal;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let signal = Signal::new(super::ImageHandle::new(
        PathBuf::from("seed"),
        openapp_paint::Image::new_empty(),
    ));
    super::register_asset_pump(
        rx,
        signal.downgrade(),
        PathBuf::from("watch.png"),
        super::AssetKind::Image,
        Box::new(marker_decode),
        None,
    );

    // A decodable reload => exactly one Signal::set, new value applied.
    tx.send(b"reloaded".to_vec()).expect("send");
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        1,
        "one decodable reload => exactly one Signal::set"
    );
    assert_eq!(signal.peek().path(), Path::new("reloaded"));

    // A decode-FAILING reload => NO Signal::set (count 0) and the prior
    // handle survives (best-effort recovery — the documented contract).
    tx.send(b"BAD".to_vec()).expect("send");
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        0,
        "a decode-failing reload must NOT Signal::set (best-effort keep-prior)"
    );
    assert_eq!(
        signal.peek().path(),
        Path::new("reloaded"),
        "the prior valid handle must survive a failed reload"
    );

    // The entry is still live after a failure — a later good reload applies.
    tx.send(b"reloaded2".to_vec()).expect("send");
    assert_eq!(openapp_async::pump_pending_reloads(), 1);
    assert_eq!(signal.peek().path(), Path::new("reloaded2"));
}

/// Reloads queued between two drains COALESCE for assets too: only the
/// NEWEST bytes are decoded (one Skia decode, one `Signal::set`), and when the
/// newest bytes fail to decode the prior handle stays — an OLDER queued
/// payload is never applied, because it no longer matches the file on disk.
#[test]
fn asset_pump_decodes_only_the_newest_queued_bytes() {
    use openapp_signals::Signal;
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let signal = Signal::new(super::ImageHandle::new(
        PathBuf::from("seed"),
        openapp_paint::Image::new_empty(),
    ));
    let decodes = Rc::new(Cell::new(0_usize));
    let counter = decodes.clone();
    super::register_asset_pump(
        rx,
        signal.downgrade(),
        PathBuf::from("watch.png"),
        super::AssetKind::Image,
        Box::new(move |bytes: &[u8]| {
            counter.set(counter.get() + 1);
            marker_decode(bytes)
        }),
        None,
    );

    for bytes in [&b"first"[..], b"second", b"third"] {
        tx.send(bytes.to_vec()).expect("send");
    }
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        1,
        "3 queued payloads => exactly 1 Signal::set"
    );
    assert_eq!(
        decodes.get(),
        1,
        "only the newest queued payload is decoded"
    );
    assert_eq!(signal.peek().path(), Path::new("third"));

    // Newest payload broken: keep the prior handle, never fall back to the
    // older (valid) queued payload.
    tx.send(b"older-valid".to_vec()).expect("send");
    tx.send(b"BAD".to_vec()).expect("send");
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        0,
        "a broken newest payload => no Signal::set"
    );
    assert_eq!(
        signal.peek().path(),
        Path::new("third"),
        "an older queued payload must not be applied in place of a broken newest one"
    );
}

#[test]
fn asset_pump_drops_entry_on_sender_disconnect() {
    use openapp_signals::Signal;
    use std::path::PathBuf;
    use std::sync::mpsc;

    let before = super::pump_registry_len_for_test();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let signal = Signal::new(super::ImageHandle::new(
        PathBuf::from("seed"),
        openapp_paint::Image::new_empty(),
    ));
    super::register_asset_pump(
        rx,
        signal.downgrade(),
        PathBuf::from("watch.png"),
        super::AssetKind::Image,
        Box::new(marker_decode),
        None,
    );
    assert_eq!(
        super::pump_registry_len_for_test(),
        before + 1,
        "registering an asset pump grows the registry by one"
    );

    // Sender gone (the watcher was released) => the entry can never fire
    // again, so the next drain retain-DROPS it (bounds registry growth).
    drop(tx);
    let _ = openapp_async::pump_pending_reloads();
    assert_eq!(
        super::pump_registry_len_for_test(),
        before,
        "a disconnected asset pump must be retain-dropped, not leaked"
    );
}

#[test]
fn one_pump_drains_theme_and_asset_entries_together() {
    use crate::theme::Theme;
    use openapp_signals::Signal;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    // A heterogeneous registry: a Theme pump (worker-parsed) + an asset
    // pump (main-decoded). ONE `pump_pending_reloads` must drain both —
    // the whole point of the `Box<dyn Pump>` generalization.
    let (theme_tx, theme_rx) = mpsc::channel::<Theme>();
    let theme_sig = Signal::new(Theme::light());
    super::register_pump(
        theme_rx,
        theme_sig.downgrade(),
        PathBuf::from("theme.toml"),
        None,
    );

    let (asset_tx, asset_rx) = mpsc::channel::<Vec<u8>>();
    let asset_sig = Signal::new(super::ImageHandle::new(
        PathBuf::from("seed"),
        openapp_paint::Image::new_empty(),
    ));
    super::register_asset_pump(
        asset_rx,
        asset_sig.downgrade(),
        PathBuf::from("asset.png"),
        super::AssetKind::Image,
        Box::new(marker_decode),
        None,
    );

    theme_tx.send(Theme::dark()).expect("send theme");
    asset_tx.send(b"applied".to_vec()).expect("send asset");

    // One drain, two heterogeneous sets.
    assert_eq!(
        openapp_async::pump_pending_reloads(),
        2,
        "one pump must drain BOTH the theme and the asset entry (2 sets)"
    );
    assert_eq!(theme_sig.peek().background, Theme::dark().background);
    assert_eq!(asset_sig.peek().path(), Path::new("applied"));
}

// ─── Initial-decode-failure fail-fast (corrupt bytes, not a missing file) ─
//
// A file that EXISTS but whose bytes fail to decode returns
// `AssetError::Parse` and spawns NO watcher (SD-4 Pitfall 1) — distinct
// from the `NotFound` (missing file) case above. Deterministic: real Skia
// decode of non-asset bytes fails synchronously at call time.

#[test]
fn watched_image_corrupt_initial_bytes_is_parse_not_panic() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let path = temp.path().join("corrupt.png");
    std::fs::write(&path, b"this is definitely not a PNG").expect("write");
    let err = super::watched_image(&path)
        .expect_err("corrupt initial image bytes must Err (fail-fast), not panic or watch");
    assert!(
        matches!(err, crate::error::AssetError::Parse(_)),
        "corrupt image bytes => AssetError::Parse; got {err:?}"
    );
}

#[test]
fn watched_font_corrupt_initial_bytes_is_parse_not_panic() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let path = temp.path().join("corrupt.ttf");
    std::fs::write(&path, b"this is definitely not a font").expect("write");
    let err = super::watched_font(&path)
        .expect_err("corrupt initial font bytes must Err (fail-fast), not panic or watch");
    assert!(
        matches!(err, crate::error::AssetError::Parse(_)),
        "corrupt font bytes => AssetError::Parse; got {err:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CARD B3 — the TOML vocabulary IS the TOKEN vocabulary.
//
// The sub-theme tables ([button.*], [text_field.*], [dialog]) are DELETED; the
// vocabulary is now color roles ([colors]), the type / spacing / radius /
// elevation token ramps, and a light/dark base selector ([theme].dark). These
// witnesses pin each token round-tripping through the parser + resolve.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn parser_type_scale_table_sets_all_steps() {
    let toml = r##"
[type_scale]
caption = 10.0
small = 12.0
body = 15.0
title = 17.0
heading = 30.0
"##;
    let theme = parse_theme_toml(toml).expect("[type_scale] parses");
    assert!((theme.type_scale.caption - 10.0).abs() < 1e-6);
    assert!((theme.type_scale.small - 12.0).abs() < 1e-6);
    assert!((theme.type_scale.body - 15.0).abs() < 1e-6);
    assert!((theme.type_scale.title - 17.0).abs() < 1e-6);
    assert!((theme.type_scale.heading - 30.0).abs() < 1e-6);
}

/// Identity through the parser → spec → resolve → from_theme: a `type_scale.body`
/// override moves the cascade ROOT font size (`ComputedStyle::from_theme`).
#[test]
fn parser_type_scale_body_moves_cascade_root() {
    let toml = "[type_scale]\nbody = 20.0\n";
    let theme = parse_theme_toml(toml).expect("[type_scale] body parses");
    let root = crate::ComputedStyle::from_theme(&theme);
    assert!(
        (root.font_size - 20.0).abs() < 1e-6,
        "the parsed type_scale.body must seed the cascade-root font size; got {}",
        root.font_size
    );
}

#[test]
fn parser_spacing_table_sets_all_steps() {
    let toml = r##"
[spacing]
xs = 3.0
sm = 5.0
md = 9.0
lg = 13.0
xl = 17.0
"##;
    let theme = parse_theme_toml(toml).expect("[spacing] parses");
    assert!((theme.spacing.xs - 3.0).abs() < 1e-6);
    assert!((theme.spacing.sm - 5.0).abs() < 1e-6);
    assert!((theme.spacing.md - 9.0).abs() < 1e-6);
    assert!((theme.spacing.lg - 13.0).abs() < 1e-6);
    assert!((theme.spacing.xl - 17.0).abs() < 1e-6);
}

#[test]
fn parser_radius_table_sets_all_steps() {
    let toml = r##"
[radius]
sm = 3.0
md = 5.0
lg = 7.0
xl = 9.0
"##;
    let theme = parse_theme_toml(toml).expect("[radius] parses");
    assert!((theme.radius.sm - 3.0).abs() < 1e-6);
    assert!((theme.radius.md - 5.0).abs() < 1e-6);
    assert!((theme.radius.lg - 7.0).abs() < 1e-6);
    assert!((theme.radius.xl - 9.0).abs() < 1e-6);
}

#[test]
fn parser_focus_ring_table_sets_width_and_offset() {
    let toml = r##"
[focus_ring]
width = 3.0
offset = -1.5
"##;
    let theme = parse_theme_toml(toml).expect("[focus_ring] parses");
    assert!((theme.focus_ring.width - 3.0).abs() < 1e-6);
    assert!((theme.focus_ring.offset + 1.5).abs() < 1e-6);
    // A negative width is a hard error; a negative offset is legal (inset).
    assert!(parse_theme_toml("[focus_ring]\nwidth = -1.0\n").is_err());
    assert!(parse_theme_toml("[focus_ring]\nstyle = 1.0\n").is_err());
}

#[test]
fn parser_elevation_subtables_set_shadow_fields() {
    let toml = r##"
[elevation.menu]
color = "#11223344"
offset_x = 1.0
offset_y = 2.0
blur = 6.0
spread = -1.0
"##;
    let theme = parse_theme_toml(toml).expect("[elevation.menu] parses");
    let m = theme.elevation.menu;
    assert_eq!(m.color, Color::rgba(0x11, 0x22, 0x33, 0x44));
    assert!((m.offset.x - 1.0).abs() < 1e-6);
    assert!((m.offset.y - 2.0).abs() < 1e-6);
    assert!((m.blur - 6.0).abs() < 1e-6);
    assert!((m.spread - (-1.0)).abs() < 1e-6);
}

/// The three elevation presets (`page`, `drag`,
/// `floating`) are themeable from TOML like `menu` / `dialog` — each
/// sub-table reaches ITS step and no other.
#[test]
fn parser_elevation_page_drag_floating_subtables_reach_their_step() {
    let toml = r##"
[elevation.page]
blur = 1.0
[elevation.drag]
blur = 2.0
[elevation.floating]
blur = 3.0
"##;
    let theme = parse_theme_toml(toml).expect("the w3-04 elevation sub-tables parse");
    let stock = crate::ElevationScale::baseline();
    assert_eq!(theme.elevation.page.blur, 1.0);
    assert_eq!(theme.elevation.drag.blur, 2.0);
    assert_eq!(theme.elevation.floating.blur, 3.0);
    assert_eq!(
        theme.elevation.page.color, stock.page.color,
        "only `blur` was set"
    );
    assert_eq!(theme.elevation.menu, stock.menu, "no other step moved");
    assert_eq!(theme.elevation.dialog, stock.dialog, "no other step moved");
}

/// A `[colors] primary` override flows to the Primary button pack (CARD B1: the
/// pack derives its accent fill from the `primary` role, resolved on read by
/// `defaults::button_slots`): the pack's `base` must reflect the new role, never
/// the stale light default.
#[test]
fn parser_colors_primary_reresolves_button_set() {
    let toml = "[colors]\nprimary = \"#00FF00\"\n";
    let theme = parse_theme_toml(toml).expect("[colors] primary parses");
    assert_eq!(theme.primary, Color::rgb(0x00, 0xFF, 0x00));
    // The default Primary pack derived from the OVERRIDDEN role must NOT equal
    // the default-light pack — it follows the new role by construction.
    let overridden = crate::defaults::button_slots(&theme, crate::ButtonVariantKind::Primary);
    let default_light =
        crate::defaults::button_slots(&crate::Theme::light(), crate::ButtonVariantKind::Primary);
    assert_ne!(
        overridden.base, default_light.base,
        "a primary-role override must flow to the Primary button pack, not leave \
         the stale light default"
    );
}

/// The `[theme] dark = true` selector seeds the DARK token set (light/dark
/// sets). Absent the selector the base is light.
#[test]
fn parser_theme_dark_base_selects_dark_set() {
    let dark = parse_theme_toml("[theme]\ndark = true\n").expect("[theme] dark parses");
    assert!(dark.is_dark, "dark = true selects the dark token set");
    assert_eq!(dark.background, crate::Theme::dark().background);

    let light = parse_theme_toml("").expect("default light");
    assert!(!light.is_dark, "no base selector → light token set");
}

/// A `[theme] dark` selector applies BEFORE the color-role overrides regardless
/// of source order, so an override on top of a dark base is preserved (no
/// clobber footgun).
#[test]
fn parser_theme_dark_base_then_override_preserves_override() {
    let toml = "[colors]\nbackground = \"#010203\"\n\n[theme]\ndark = true\n";
    let theme = parse_theme_toml(toml).expect("dark base + override parses");
    assert!(
        theme.is_dark,
        "dark base selected even though [theme] came last"
    );
    assert_eq!(
        theme.background,
        Color::rgb(0x01, 0x02, 0x03),
        "the color override on a dark base must survive (applied after seeding)"
    );
}

// ─── Removed sub-theme vocabulary is a HARD PARSE ERROR (SD-6). ───────────

#[test]
fn parser_rejects_removed_button_subtheme_table() {
    for header in ["[button]", "[button.hover]", "[button.focus]"] {
        let toml = format!("{header}\nopacity = 0.5\n");
        let err = parse_theme_toml(&toml)
            .expect_err("removed [button*] sub-theme table must be a parse error");
        match err {
            ThemeError::Parse(line, _, msg) => {
                assert_eq!(line, 1, "{header}: error on the header line");
                assert!(
                    msg.contains("unknown table"),
                    "{header}: must diagnose an unknown table, got {msg}"
                );
            }
            other => panic!("{header}: expected Parse, got {other:?}"),
        }
    }
}

#[test]
fn parser_rejects_removed_text_field_and_dialog_tables() {
    for header in ["[text_field]", "[text_field.disabled]", "[dialog]"] {
        let toml = format!("{header}\nopacity = 0.5\n");
        let err =
            parse_theme_toml(&toml).expect_err("removed sub-theme table must be a parse error");
        match err {
            ThemeError::Parse(_, _, msg) => assert!(
                msg.contains("unknown table"),
                "{header}: must diagnose an unknown table, got {msg}"
            ),
            other => panic!("{header}: expected Parse, got {other:?}"),
        }
    }
}

/// Unknown keys inside a KNOWN token table are still hard errors (the
/// error-prone-design rule: never silently ignore).
#[test]
fn parser_rejects_unknown_key_in_token_table() {
    let err = parse_theme_toml("[type_scale]\ngigantic = 99.0\n")
        .expect_err("unknown [type_scale] key must error");
    match err {
        ThemeError::Parse(line, _, msg) => {
            assert_eq!(line, 2);
            assert!(
                msg.contains("type_scale") && msg.contains("gigantic"),
                "must name the table + the unknown key, got {msg}"
            );
        }
        other => panic!("expected Parse, got {other:?}"),
    }
}

// ─── Shipped fixture ─────────────────────────────────────────────────────

/// `examples/todo/theme.toml` is read ONLY by the todo example under its
/// off-by-default `hot-reload` feature, and `run()` degrades a parse error
/// to an `eprintln` + the built-in theme — so a vocabulary change could rot
/// the shipped file silently (B3 retargeted it to the token vocabulary by
/// hand). This pins the file itself against the parser it ships with:
/// it must parse, and the token values it declares must land on the
/// resolved `Theme`.
#[test]
#[ignore = "reads files that are not in this repository"]
fn shipped_todo_theme_toml_parses_against_the_current_vocabulary() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/todo/theme.toml"
    );
    let text = std::fs::read_to_string(path).expect("examples/todo/theme.toml is shipped");
    let theme = parse_theme_toml(&text)
        .unwrap_or_else(|e| panic!("shipped examples/todo/theme.toml no longer parses: {e}"));
    // The file declares the type-scale body/heading steps and a font family;
    // a parse that silently DROPPED a table would still return Ok, so pin the
    // values the file actually sets (read them from the text, not from memory).
    for (key, expected) in [
        ("body", theme.type_scale.body),
        ("heading", theme.font_size_heading()),
    ] {
        let declared = text
            .lines()
            .map(str::trim)
            .find_map(|l| {
                l.strip_prefix(key)
                    .and_then(|r| r.trim_start().strip_prefix('='))
            })
            .unwrap_or_else(|| panic!("fixture declares `{key} = ...`"))
            .trim()
            .parse::<f32>()
            .expect("numeric step");
        assert_eq!(
            expected, declared,
            "type_scale `{key}` from the fixture must land on the Theme"
        );
    }
}
