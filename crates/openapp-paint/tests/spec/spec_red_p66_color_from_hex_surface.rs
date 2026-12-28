//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6, stream B-color,
//! card B1 (`Color::from_hex` + the `ColorParseError` error type).
//!
//! **EXPECTED TO FAIL until phase6.6 B1 lands `pub fn from_hex(s: &str) ->
//! Result<Color, ColorParseError>` plus the free `pub enum ColorParseError {
//! InvalidLength, InvalidDigit }` (with `Display` + `std::error::Error` impls)
//! in `crates/openapp-paint/src/color.rs`.**
//!
//! # Gap (file:line — re-derived on the current tree)
//!
//! `crates/openapp-paint/src/color.rs` defines the `pub struct Color(pub u32)`
//! newtype at line 9; today it carries only `rgb`/`rgba`/`from_rgba_u32`/
//! `with_alpha` plus the `r`/`g`/`b`/`a` accessors — the `impl Color` block
//! ENDS at the `a()` accessor (line 53) and the file ends at the
//! `DIAGNOSTIC_RED` constant + the inline test module. There is:
//!   - NO `pub fn from_hex` anywhere in `crates/` (a workspace
//!     `grep -rn "from_hex" crates/` returns nothing); and
//!   - NO `ColorParseError` type anywhere in `crates/` (a workspace
//!     `grep -rn "ColorParseError" crates/` returns nothing).
//! (HSV<->RGB conversion — `from_hsv`/`hue`/`saturation`/`value` — already
//! exists in `crates/openapp-paint/src/color_convert.rs`, but there is no
//! hex-string parser and no parse-error type.)
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield API
//! surface that has no symbol to link against yet (direct precedent in THIS
//! crate: `tests/spec_red_p61_icon_resource_surface.rs` and
//! `tests/spec_red_arch-s7-paint-core.rs`). It uses only `std::fs`, so it
//! compiles today with no new API named and no new dependency. A missing
//! target file is read as `""` (NOT `.expect()`-ed) so each failure lands at
//! its genuine source-presence claim ("the spec'd symbol is absent"), never a
//! file-not-found panic.
//!
//! Band-aid-immune: the FULL spec'd signature is pinned comment-stripped (so a
//! doc-comment mention of `from_hex` cannot satisfy it — the parameter must be
//! a `&str` and the return must be `Result<Color, ColorParseError>` /
//! `Result<Self, ColorParseError>`), and BOTH error arms (`InvalidLength` AND
//! `InvalidDigit`) plus a `Display`/`std::error::Error` impl are required —
//! not merely the method name. The BEHAVIORAL observables (B1: `from_hex("#abc")`
//! == `from_hex("#aabbcc")` short-form doubling; `#RRGGBBAA` reads alpha; a
//! length not in {3,6,8} → `InvalidLength`; a non-hex byte → `InvalidDigit`)
//! are authored by the EXECUTION maker once the symbol exists; this witness
//! guards the SHAPE so the frozen surface can't drift.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **B1** greens this by landing, in `crates/openapp-paint/src/color.rs`:
//!   - `pub fn from_hex(s: &str) -> Result<Color, ColorParseError>` as an
//!     INHERENT method on the existing `Color` newtype (trims a leading `#`,
//!     validates length ∈ {3,6,8} hex digits, parses each channel via
//!     `u8::from_str_radix` on 2-char slices or nibble-doubling for the 3-digit
//!     short form, alpha defaulting to `0xFF` for the 3/6 forms and read for the
//!     8-digit form; bad length → `ColorParseError::InvalidLength`, non-hex byte
//!     → `ColorParseError::InvalidDigit`);
//!   - `pub enum ColorParseError { InvalidLength, InvalidDigit }` as a NEW free
//!     pub type alongside `Color` (derives `Debug`/`Clone`/`PartialEq`/`Eq`),
//!     with `impl std::fmt::Display for ColorParseError` and
//!     `impl std::error::Error for ColorParseError`.
//! Because `from_hex` is an inherent method on the ALREADY-re-exported `Color`,
//! it needs ZERO re-export edits (it rides the existing
//! `pub use color::{Color, DIAGNOSTIC_RED};` at `src/lib.rs:29`). The
//! `ColorParseError` re-export is card B3 (paint crate-root + umbrella +
//! prelude) — out of scope for THIS witness, which pins only the in-`color.rs`
//! definitions. Reverting either the method or an error arm re-REDs the
//! corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card B1 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream B-color, card B1).
//! Sibling source-presence shape:
//! `crates/openapp-paint/tests/spec_red_p61_icon_resource_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet. A missing target file IS the absence the gap asserts, so we map it
/// to `""` rather than `.expect()`-ing — every failure then lands at its genuine
/// source-presence claim, never a file-not-found panic.
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures and multi-line
/// `impl` headers.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized `src/color.rs` (empty until/unless
/// it exists; it exists today but carries neither the parser nor the error type).
fn color_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/color.rs")))
}

// SPEC-RED (a): `pub fn from_hex(s: &str) -> Result<Color, ColorParseError>`
// (or `-> Result<Self, ColorParseError>`) is present in `src/color.rs`.
// The FULL signature is pinned comment-stripped: a bare `from_hex` mention, a
// doc-comment, or a wrong-typed shim cannot satisfy it — the parameter must be
// a `&str` and the return must carry `ColorParseError` in the `Err` arm.
#[test]
fn color_from_hex_signature_is_declared_per_phase6_6_b1() {
    let src = color_src_code();
    let self_form = src.contains("pub fn from_hex(s: &str) -> Result<Self, ColorParseError>");
    let named_form = src.contains("pub fn from_hex(s: &str) -> Result<Color, ColorParseError>");
    assert!(
        self_form || named_form,
        "phase6.6 B-color (card B1) requires an inherent \
         `pub fn from_hex(s: &str) -> Result<Color, ColorParseError>` (or \
         `-> Result<Self, ColorParseError>`) on the `Color` newtype in \
         `crates/openapp-paint/src/color.rs` (the impl block ends at the `a()` \
         accessor, line 53 — no parser today). Checked comment-stripped + \
         whitespace-normalized: found-Self-form={self_form}, \
         found-Color-form={named_form}. Land card B1."
    );
}

// SPEC-RED (b): a free `pub enum ColorParseError` is defined in `src/color.rs`.
#[test]
fn color_parse_error_enum_is_declared_per_phase6_6_b1() {
    let src = color_src_code();
    assert!(
        src.contains("pub enum ColorParseError"),
        "phase6.6 B-color (card B1) requires a free `pub enum ColorParseError` \
         defined alongside `Color` in `crates/openapp-paint/src/color.rs` (the \
         `Err` type of `from_hex`). Absent today — a workspace \
         `grep -rn ColorParseError crates/` returns nothing (checked \
         comment-stripped). Land card B1."
    );
}

// SPEC-RED (c): the `ColorParseError` enum carries the `InvalidLength` variant.
// Pinned independently from (d) so deleting EITHER arm re-REDs its own
// assertion (AP#18) — the name-only-presence of the enum cannot satisfy it.
#[test]
fn color_parse_error_has_invalid_length_variant_per_phase6_6_b1() {
    let src = color_src_code();
    // Require the enum to exist AND name the variant, so a stray `InvalidLength`
    // token elsewhere cannot false-green the arm.
    assert!(
        src.contains("pub enum ColorParseError") && src.contains("InvalidLength"),
        "phase6.6 B-color (card B1) requires the `ColorParseError` enum in \
         `src/color.rs` to define an `InvalidLength` variant (a hex string whose \
         digit count is not in {{3, 6, 8}}). Today: \
         enum-present={enum_present}, names-InvalidLength={names_arm} (checked \
         comment-stripped). Land card B1.",
        enum_present = src.contains("pub enum ColorParseError"),
        names_arm = src.contains("InvalidLength"),
    );
}

// SPEC-RED (d): the `ColorParseError` enum carries the `InvalidDigit` variant.
#[test]
fn color_parse_error_has_invalid_digit_variant_per_phase6_6_b1() {
    let src = color_src_code();
    assert!(
        src.contains("pub enum ColorParseError") && src.contains("InvalidDigit"),
        "phase6.6 B-color (card B1) requires the `ColorParseError` enum in \
         `src/color.rs` to define an `InvalidDigit` variant (a non-hex byte in \
         the string). Today: enum-present={enum_present}, \
         names-InvalidDigit={names_arm} (checked comment-stripped). Land card B1.",
        enum_present = src.contains("pub enum ColorParseError"),
        names_arm = src.contains("InvalidDigit"),
    );
}

// SPEC-RED (e): `ColorParseError` impls BOTH `Display` and `std::error::Error`,
// so it is a first-class error type (printable + chainable via `?`), not a bare
// marker enum. The impl headers are matched comment-stripped + ws-normalized so
// rustfmt line-wrapping does not matter; the fully-qualified `std::error::Error`
// OR a `use`-imported bare `Error` form is accepted.
#[test]
fn color_parse_error_impls_display_and_error_per_phase6_6_b1() {
    let src = color_src_code();
    let impls_display = src.contains("impl std::fmt::Display for ColorParseError")
        || src.contains("impl fmt::Display for ColorParseError")
        || src.contains("impl Display for ColorParseError");
    let impls_error = src.contains("impl std::error::Error for ColorParseError")
        || src.contains("impl error::Error for ColorParseError")
        || src.contains("impl Error for ColorParseError");
    assert!(
        impls_display && impls_error,
        "phase6.6 B-color (card B1) requires `ColorParseError` to impl BOTH \
         `Display` and `std::error::Error` in `src/color.rs` (a printable, \
         `?`-chainable error type — not a bare marker enum). Today: \
         impls-Display={impls_display}, impls-Error={impls_error} (checked \
         comment-stripped + ws-normalized). Land card B1."
    );
}

// =============================================================================
// BEHAVIORAL OBSERVABLES — authored by the p6-6-09 EXECUTION maker the moment
// `Color::from_hex` / `ColorParseError` linked. These are the band-aid-immune,
// stub-RE-RED gates: they assert the REAL parse output (short-form nibble
// doubling, no-`#` acceptance, the 8-digit alpha read, and BOTH error variants),
// so a constant-returning stub (or an always-`Ok` stub) cannot satisfy them.
// AP#18: stubbing/reverting `from_hex` re-REDs every assertion below.
// =============================================================================

use openapp_paint::Color;

/// `#RGB` short-form nibble-doubling: `"abc"` ≡ `"aabbcc"` ≡ `rgb(0xaa,0xbb,0xcc)`,
/// with the default `0xFF` alpha. A constant stub that ignores the input cannot
/// satisfy BOTH the equality to the long form AND the exact `rgb` packing.
#[test]
fn from_hex_short_form_nibble_doubles() {
    let short = Color::from_hex("#abc").expect("`#abc` is a valid 3-digit hex color");
    let long = Color::from_hex("#aabbcc").expect("`#aabbcc` is a valid 6-digit hex color");
    assert_eq!(
        short, long,
        "short form `#abc` must equal long form `#aabbcc`"
    );
    assert_eq!(
        short,
        Color::rgb(0xaa, 0xbb, 0xcc),
        "`#abc` must nibble-double to rgb(0xaa,0xbb,0xcc) with alpha 0xFF"
    );
    // Alpha defaults to fully-opaque for the 3-digit form.
    assert_eq!(short.a(), 0xFF, "3-digit form defaults alpha to 0xFF");
}

/// `#RRGGBB` (and the no-`#` variant) parse to the exact RGB bytes with the
/// default `0xFF` alpha. Pins that a SINGLE leading `#` is trimmed and that the
/// six-digit form does not read alpha from the string.
#[test]
fn from_hex_six_digit_with_and_without_hash() {
    let hashed = Color::from_hex("#FF0000").expect("`#FF0000` is a valid 6-digit hex color");
    let bare = Color::from_hex("FF0000").expect("`FF0000` (no `#`) is a valid 6-digit hex color");
    assert_eq!(
        hashed, bare,
        "leading `#` is optional and must not change the result"
    );
    assert_eq!(
        hashed,
        Color::rgb(255, 0, 0),
        "`#FF0000` must parse to pure red rgb(255,0,0)"
    );
    assert_eq!(hashed.a(), 0xFF, "6-digit form defaults alpha to 0xFF");
}

/// `#RRGGBBAA` reads the trailing two digits as an explicit alpha
/// (`0x44` here), so the result is `rgba(0x11,0x22,0x33,0x44)` — NOT the
/// opaque `0xFF` default. A stub that hard-codes alpha cannot pass.
#[test]
fn from_hex_eight_digit_reads_alpha() {
    let c = Color::from_hex("#11223344").expect("`#11223344` is a valid 8-digit hex color");
    assert_eq!(
        c,
        Color::rgba(0x11, 0x22, 0x33, 0x44),
        "`#11223344` must read alpha 0x44 from the trailing two digits"
    );
    assert_eq!(
        c.a(),
        0x44,
        "8-digit form reads alpha from the string, not 0xFF"
    );
}

/// A digit count not in `{3, 6, 8}` (here 7) is the `InvalidLength` variant.
///
/// `ColorParseError` is not nameable at the `openapp_paint` crate root yet (the
/// 3-site re-export is card B3 / p6-6-11), so the EXACT variant is pinned via the
/// error's `Debug` discriminant (`"InvalidLength"`) — which is the variant name
/// itself. This is stub-immune: an always-`Ok` (or constant-`Color`) stub returns
/// `Ok`, so `unwrap_err()` panics; a wrong-variant stub yields the wrong Debug
/// string. The `InvalidLength`-vs-`InvalidDigit` distinctness is pinned too.
#[test]
fn from_hex_bad_length_is_invalid_length() {
    let err =
        Color::from_hex("#1234567").expect_err("a 7-digit hex run (not in {3,6,8}) must be an Err");
    assert_eq!(
        format!("{err:?}"),
        "InvalidLength",
        "a 7-digit hex run must be the InvalidLength variant (Debug discriminant)"
    );
    // It must NOT be the InvalidDigit variant — the two error cases are distinct.
    let digit_err = Color::from_hex("#zzzzzz").expect_err("a non-hex byte must be an Err");
    assert_ne!(
        format!("{err:?}"),
        format!("{digit_err:?}"),
        "InvalidLength and InvalidDigit must be distinct variants"
    );
}

/// A non-hex byte in an otherwise length-valid run is the `InvalidDigit`
/// variant (pinned via the `Debug` discriminant `"InvalidDigit"`, since the type
/// is not re-exported until card B3). Stub-immune: a length-only check would
/// PASS this 6-char string, and an always-`Ok` stub makes `unwrap_err()` panic.
#[test]
fn from_hex_non_hex_byte_is_invalid_digit() {
    let err = Color::from_hex("#zzzzzz")
        .expect_err("a non-hex byte (`z`) in a length-valid run must be an Err");
    assert_eq!(
        format!("{err:?}"),
        "InvalidDigit",
        "a non-hex byte in a length-valid run must be the InvalidDigit variant"
    );
    // The Display impl is exercised here too (first-class, printable error type).
    assert!(
        !format!("{err}").is_empty(),
        "ColorParseError must produce a non-empty Display message"
    );
}

/// REGRESSION (phase6.6 council, correctness lens): a multibyte-UTF-8 input
/// whose BYTE length is 3/6/8 must return `Err(InvalidDigit)`, NEVER panic on a
/// char boundary. `from_hex` byte-length-gates then byte-index-slices, so
/// without an up-front ASCII guard `"aé"` / `"1234é"` / `"123456é"` (byte-len
/// 3/6/8, with the 2-byte `é` straddling a slice boundary) panic with "byte
/// index is not a char boundary". The guard maps any non-ASCII byte to the
/// documented non-hex `InvalidDigit`. Stub-immune: a panicking impl fails the
/// test outright; a length-only check would reach the slice and panic.
#[test]
fn from_hex_multibyte_is_invalid_digit_not_panic() {
    for s in ["aé", "1234é", "123456é"] {
        assert!(
            matches!(s.len(), 3 | 6 | 8),
            "test fixture {s:?} must have byte-length in {{3,6,8}} to exercise a slice arm"
        );
        let err = Color::from_hex(s)
            .expect_err("a multibyte-UTF-8 hex run must be an Err, never a panic");
        assert_eq!(
            format!("{err:?}"),
            "InvalidDigit",
            "multibyte input {s:?} (byte-len {}) must be InvalidDigit, not a char-boundary panic",
            s.len()
        );
    }
}

/// REGRESSION (phase6.6 airtight, bug color-parse-01): a leading ASCII SIGN
/// (`+` / `-`) on any channel slice must be `Err(InvalidDigit)`, NEVER a silent
/// accept. `Rust`'s `u8::from_str_radix` accepts an optional leading sign for
/// ALL integer types — `from_str_radix("+f", 16) == Ok(15)` — so before the
/// fix, a 2-char slice of the form `"+<hexdigit>"` parsed `Ok`, leaking a wrong
/// color instead of the documented `InvalidDigit`. `'+'` is ASCII, so it slips
/// past the bare `is_ascii()` guard; only `'-'` was caught (as an arithmetic
/// side-effect: a negative value overflows `u8`). `'+'` is not a hex digit and
/// is not in any CSS hex-color grammar.
///
/// This pins the `'+'` leak across every slice arm (leading channel, middle
/// channel, the 8-digit alpha slice, all-channels), re-confirms the `'-'`
/// cases stay `Err`, and re-confirms whitespace inside the run is rejected too.
/// Stub-immune: a length-only check would PASS these length-valid strings, and
/// the pre-fix `from_str_radix`-only parse returns `Ok` for the `'+'` arms.
/// AP#18: reverting the all-hexdigit guard re-REDs the `'+'` asserts.
#[test]
fn from_hex_leading_sign_in_channel_is_invalid_digit() {
    // `'+'` in every position the slice arms reach: leading channel (6-digit),
    // middle channel, the 8-digit form (signed r AND signed alpha), all three
    // channels, and the all-zero 6-digit run the unit guidance names explicitly.
    let plus_cases = [
        "+f0000",   // 6-digit, r-slice "+f"
        "#+f0000",  // same after the `#` strip
        "ff+f00",   // 6-digit, signed MIDDLE channel g-slice "+f"
        "+f0000+f", // 8-digit, signed r AND signed alpha
        "+a+b+c",   // 6-digit, all three channels signed
        "+00000",   // 6-digit, r-slice "+0" (parses Ok(0) pre-fix)
        "#+00000",  // same after the `#` strip
    ];
    for s in plus_cases {
        // An `Ok` here IS the bug (a wrong color silently parsed); name the
        // offending input + the wrongly-accepted color in the failure message.
        match Color::from_hex(s) {
            Err(err) => assert_eq!(
                format!("{err:?}"),
                "InvalidDigit",
                "from_hex({s:?}) (leading '+') must be the InvalidDigit variant"
            ),
            Ok(c) => panic!(
                "from_hex({s:?}) must be Err(InvalidDigit) — a leading '+' is not \
                 a hex digit — but it silently parsed to Color({:#010X})",
                c.to_rgba_u32()
            ),
        }
    }

    // `'-'` was already rejected as an arithmetic side-effect; re-confirm it stays
    // `Err` so the fix does not regress it, AND that the `#-0-0-0` / `-0-0-0`
    // forms the unit guidance names map to `InvalidDigit` (not InvalidLength).
    for s in ["-f0000", "#-0-0-0", "-0-0-0", "#-00000"] {
        let err =
            Color::from_hex(s).expect_err("a leading '-' in a channel slice must stay an Err");
        assert_eq!(
            format!("{err:?}"),
            "InvalidDigit",
            "from_hex({s:?}) (leading '-') must be the InvalidDigit variant"
        );
    }

    // Whitespace inside the run is also a non-hex byte -> InvalidDigit (the
    // all-hexdigit guard subsumes it). " f0000" is byte-len 6, slice " f".
    for s in [" f0000", "ff 000", "0000 0", "f f000 "] {
        if !matches!(s.len(), 3 | 6 | 8) {
            continue;
        }
        let err = Color::from_hex(s).expect_err("whitespace inside the hex run must be an Err");
        assert_eq!(
            format!("{err:?}"),
            "InvalidDigit",
            "from_hex({s:?}) (embedded whitespace) must be the InvalidDigit variant"
        );
    }
}
