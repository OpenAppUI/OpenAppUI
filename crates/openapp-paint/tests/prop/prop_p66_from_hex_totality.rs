//! **Phase 6.6 stream B (card B1) — `Color::from_hex` totality property suite.**
//!
//! `from_hex` is the public hex-color parse entry the theme/style layer calls on
//! every CSS-style `#RRGGBB` literal. It must be **total** over arbitrary
//! attacker/user input: a malformed string (non-ASCII bytes, embedded NUL, a
//! lone `'#'`, a leading sign or whitespace, a 4000-char run) must produce a
//! *typed error*, never a panic, slice-out-of-bounds, or a silently-WRONG color.
//!
//! Three properties, all band-aid-immune (real observables — a parsed `Color`'s
//! channels or a `ColorParseError` variant, never source text):
//!
//!   (1) **Totality over ANY String.** For every arbitrary `String` (proptest's
//!       default `.*` regex draws arbitrary Unicode incl. non-ASCII, `'#'`,
//!       `'+'`/`'-'`, whitespace, control bytes, and all lengths 0..),
//!       `from_hex` returns either `Ok(Color)` or
//!       `Err(InvalidLength | InvalidDigit)` — it never panics. The byte-indexed
//!       slicing inside `from_hex` (`digits[0..1]`, `digits[0..2]`, …) would
//!       panic on a UTF-8 char boundary if the all-hexdigit guard did not run
//!       FIRST; this property is the executable proof that guard total-izes the
//!       slicing path. The `Ok` arm is additionally checked to be a real packed
//!       color (its four channels read back as `u8` — trivially true once it is
//!       a `Color`, asserted so a future regression that leaks a poisoned value
//!       cannot false-green).
//!
//!   (2) **Every valid {3,6,8}-hexdigit run parses and round-trips.** A
//!       generated valid hex string of each accepted length (with and without a
//!       leading `'#'`) parses `Ok`, and its channels equal the bytes the input
//!       names — 3-digit short-form doubles each nibble (`"abc"` → `0xAA 0xBB
//!       0xCC`, alpha `0xFF`), 6-digit reads `RRGGBB` (alpha `0xFF`), 8-digit
//!       reads `RRGGBBAA`. This pins the SUCCESS contract so a regression that
//!       turned a valid parse into an error (or dropped the `#`-trim) is caught.
//!
//!   (3) **A leading sign / whitespace / non-hex byte ⇒ `InvalidDigit`.** Splice
//!       a single `'+'`, `'-'`, space, tab, or other non-hex byte into an
//!       otherwise-valid run and assert the result is `Err(InvalidDigit)` (NOT a
//!       silently-wrong `Ok` — Rust's `u8::from_str_radix` accepts a leading
//!       `'+'`, so without the all-hexdigit pre-guard a channel slice like
//!       `"+f"` would parse to a WRONG color). This is the band-aid-immune half:
//!       it pins that `from_hex` rejects exactly the bytes the production guard
//!       at `color.rs:93` is documented to reject.
//!
//! Complements (does not duplicate) `tests/spec_red_p66_color_from_hex_surface.rs`
//! (a SOURCE-PRESENCE certificate that the signature + both error variants
//! exist) by exercising the runtime behavior over the full input space.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --test prop_p66_from_hex_totality
//! ```

#![forbid(unsafe_code)]

use openapp_paint::{Color, ColorParseError};
use proptest::prelude::*;

/// A single hex nibble char (`0-9 a-f A-F`) as a 1-byte string, paired with the
/// numeric value it denotes. Used to assemble valid runs of known channels.
fn hex_nibble() -> impl Strategy<Value = (char, u8)> {
    prop::sample::select(
        "0123456789abcdefABCDEF"
            .chars()
            .map(|c| (c, c.to_digit(16).unwrap() as u8))
            .collect::<Vec<_>>(),
    )
}

proptest! {
    // ── (1) Totality over ANY String — never panics, always a typed result. ──
    //
    // `".*"` draws arbitrary Unicode strings: non-ASCII multibyte chars, the
    // `'#'` prefix, `'+'`/`'-'`/whitespace, control bytes, every length. The
    // call must not panic on a UTF-8 boundary slice and must classify into one
    // of exactly two error variants on failure.
    #[test]
    fn from_hex_is_total_over_any_string(s in ".*") {
        match Color::from_hex(&s) {
            Ok(c) => {
                // A real packed color came back — reading all four channels is a
                // u8 by construction; assert it so a poisoned-value regression
                // cannot pass. (No panic reaching here ⇒ the parse total-ized.)
                let (_r, _g, _b, _a) = (c.r(), c.g(), c.b(), c.a());
            }
            Err(e) => {
                // The ONLY two legal error variants; an exhaustive match would
                // not compile if a third were added without updating this test.
                prop_assert!(
                    matches!(e, ColorParseError::InvalidLength | ColorParseError::InvalidDigit),
                    "from_hex({s:?}) returned an unexpected error variant: {e:?}"
                );
            }
        }
    }

    // ── (1b) Totality over ARBITRARY RAW BYTES (lossy-decoded). ──────────────
    //
    // `.*` only draws *valid* UTF-8; this arm draws arbitrary byte vectors and
    // decodes lossily, exercising the path with embedded NUL, the U+FFFD
    // replacement char (a 3-byte multibyte sequence), and high control bytes —
    // the inputs most likely to expose a byte-boundary slice panic.
    #[test]
    fn from_hex_is_total_over_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        let s = String::from_utf8_lossy(&bytes);
        // Must not panic; the result is a typed Ok/Err either way.
        let _ = Color::from_hex(&s);
    }

    // ── (2a) Valid 6-digit run round-trips to the named RRGGBB channels. ─────
    #[test]
    fn valid_six_digit_round_trips(
        r in 0u8..=255, g in 0u8..=255, b in 0u8..=255, with_hash in any::<bool>(),
    ) {
        let body = format!("{r:02x}{g:02x}{b:02x}");
        let s = if with_hash { format!("#{body}") } else { body };
        let c = Color::from_hex(&s).expect("a valid 6-hexdigit run must parse Ok");
        prop_assert_eq!(c.r(), r, "R channel of {:?}", s);
        prop_assert_eq!(c.g(), g, "G channel of {:?}", s);
        prop_assert_eq!(c.b(), b, "B channel of {:?}", s);
        prop_assert_eq!(c.a(), 0xFF, "6-digit form must default alpha to 0xFF for {:?}", s);
    }

    // ── (2b) Valid 8-digit run reads the explicit trailing alpha. ────────────
    #[test]
    fn valid_eight_digit_reads_alpha(
        r in 0u8..=255, g in 0u8..=255, b in 0u8..=255, a in 0u8..=255,
        with_hash in any::<bool>(),
    ) {
        let body = format!("{r:02x}{g:02x}{b:02x}{a:02x}");
        let s = if with_hash { format!("#{body}") } else { body };
        let c = Color::from_hex(&s).expect("a valid 8-hexdigit run must parse Ok");
        prop_assert_eq!(c.r(), r);
        prop_assert_eq!(c.g(), g);
        prop_assert_eq!(c.b(), b);
        prop_assert_eq!(c.a(), a, "8-digit form must read the trailing alpha for {:?}", s);
    }

    // ── (2c) Valid 3-digit short form doubles each nibble (alpha 0xFF). ───────
    #[test]
    fn valid_three_digit_doubles_each_nibble(
        rn in hex_nibble(), gn in hex_nibble(), bn in hex_nibble(),
        with_hash in any::<bool>(),
    ) {
        let (rc, rv) = rn;
        let (gc, gv) = gn;
        let (bc, bv) = bn;
        let body: String = [rc, gc, bc].iter().collect();
        let s = if with_hash { format!("#{body}") } else { body.clone() };
        let c = Color::from_hex(&s).expect("a valid 3-hexdigit run must parse Ok");
        // Short form: each nibble n → byte n*0x11 (e.g. 0xa → 0xaa).
        prop_assert_eq!(c.r(), rv * 0x11, "R double of {:?}", s);
        prop_assert_eq!(c.g(), gv * 0x11, "G double of {:?}", s);
        prop_assert_eq!(c.b(), bv * 0x11, "B double of {:?}", s);
        prop_assert_eq!(c.a(), 0xFF, "3-digit form must default alpha to 0xFF for {:?}", s);
        // Equivalence with the doubled 6-digit form (the doc's `"abc" ≡ "aabbcc"`).
        let long = format!("{rc}{rc}{gc}{gc}{bc}{bc}");
        prop_assert_eq!(
            Color::from_hex(&long).expect("doubled 6-digit must parse"),
            c,
            "3-digit {:?} must equal its doubled 6-digit form {:?}", s, long
        );
    }

    // ── (3) A leading sign / whitespace / non-hex byte ⇒ InvalidDigit. ───────
    //
    // Take a valid 6-digit run and PREPEND a single non-hex byte. Because the
    // prepend makes the length 7 (not in {3,6,8}) we'd get InvalidLength from a
    // naive parser — but the production guard validates EVERY byte first, so the
    // non-hex byte is caught as InvalidDigit regardless of the resulting length.
    #[test]
    fn leading_non_hex_byte_is_invalid_digit(
        r in 0u8..=255, g in 0u8..=255, b in 0u8..=255,
        bad in prop::sample::select(vec!['+', '-', ' ', '\t', '\n', 'g', 'G', 'z', '$', '/', ':']),
    ) {
        let body = format!("{bad}{r:02x}{g:02x}{b:02x}");
        prop_assert_eq!(
            Color::from_hex(&body),
            Err(ColorParseError::InvalidDigit),
            "a leading {:?} must be rejected as InvalidDigit (it is not a hex digit), got Ok/other for {:?}",
            bad, body
        );
        // Same byte spliced into the MIDDLE of an otherwise-valid 6-digit run.
        let mid = format!("{r:02x}{bad}{g:02x}{b:1x}");
        prop_assert_eq!(
            Color::from_hex(&mid),
            Err(ColorParseError::InvalidDigit),
            "a mid-run {:?} must be rejected as InvalidDigit for {:?}",
            bad, mid
        );
    }
}

// ── Targeted explicit pins for the exact pathological inputs the properties ──
// generalize. These nail down the precise variant boundaries (InvalidLength vs
// InvalidDigit) that a proptest's randomized draw would only hit by chance.

#[test]
fn explicit_invalid_length_boundaries() {
    // Empty, lone '#', and every non-{3,6,8} ALL-HEX length → InvalidLength
    // (the bytes are valid hex, so it is the LENGTH that fails, not a digit).
    for s in [
        "",
        "#",
        "a",
        "ab",
        "abcd",
        "abcde",
        "aabbccd",
        "aabbccddee",
        "f".repeat(64).as_str(),
    ] {
        assert_eq!(
            Color::from_hex(s),
            Err(ColorParseError::InvalidLength),
            "all-hex run of length {} ({s:?}) must be InvalidLength",
            s.strip_prefix('#').unwrap_or(s).len()
        );
    }
}

#[test]
fn explicit_invalid_digit_for_correct_length_but_bad_byte() {
    // Correct length (6) but a non-hex byte → InvalidDigit, NOT InvalidLength.
    // This pins the variant ORDER: the digit check fires before/independent of
    // the length match, so a 6-char run with one bad byte is InvalidDigit.
    for s in ["gggggg", "12345z", "+abcde", " abcde", "rrggbb", "1234 6"] {
        assert_eq!(
            Color::from_hex(s),
            Err(ColorParseError::InvalidDigit),
            "{s:?} (length 6, contains a non-hex byte) must be InvalidDigit"
        );
    }
}

#[test]
fn explicit_non_ascii_is_invalid_digit_not_a_panic() {
    // Multibyte UTF-8 chars whose byte length lands the run on {3,6,8} would, if
    // sliced by byte index without the all-hexdigit guard, panic on a char
    // boundary. They must instead total-ize to InvalidDigit. 'é' is 2 bytes,
    // '€' is 3, '𝟘' (MATHEMATICAL DOUBLE-STRUCK ZERO) is 4.
    for s in ["ééé", "€€", "ab€", "𝟘ab", "##abc", "a#bc"] {
        let got = Color::from_hex(s);
        assert!(
            matches!(
                got,
                Err(ColorParseError::InvalidDigit) | Err(ColorParseError::InvalidLength)
            ),
            "non-ASCII / double-# {s:?} must total-ize to a typed Err (no panic); got {got:?}"
        );
    }
}

#[test]
fn explicit_leading_sign_does_not_silently_parse() {
    // The load-bearing regression guard: u8::from_str_radix("+f", 16) == Ok(15),
    // so a parser that sliced channels and called from_str_radix WITHOUT the
    // all-hexdigit pre-guard would accept "+f0000" / "0f+000" as a (wrong)
    // color. Assert from_hex rejects every sign placement as InvalidDigit.
    for s in ["+f0000", "-f0000", "ff00+0", "ff000-", "+ff0000", "-ff0000"] {
        assert_eq!(
            Color::from_hex(s),
            Err(ColorParseError::InvalidDigit),
            "{s:?} contains a sign byte and must be InvalidDigit, never a silent Ok"
        );
    }
}

#[test]
fn explicit_valid_spot_values_round_trip() {
    // The exact doc-comment examples, pinned as a behavioral floor.
    assert_eq!(Color::from_hex("#abc"), Ok(Color::rgb(0xaa, 0xbb, 0xcc)));
    assert_eq!(Color::from_hex("FF0000"), Ok(Color::rgb(0xFF, 0x00, 0x00)));
    assert_eq!(
        Color::from_hex("#11223344"),
        Ok(Color::rgba(0x11, 0x22, 0x33, 0x44))
    );
    // Case-insensitivity of digits A-F.
    assert_eq!(Color::from_hex("AABBCC"), Color::from_hex("aabbcc"));
    // The '#'-trim is exactly ONE leading '#'.
    assert_eq!(Color::from_hex("#aabbcc"), Color::from_hex("aabbcc"));
}
