//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ A4-20 — `byte_for_utf16_units` mid-surrogate FLOOR contract.        ║
//! ║                                                                    ║
//! ║ The function's rustdoc promises: "A mid-scalar unit (the low       ║
//! ║ surrogate of a supplementary-plane char) floors to the char's      ║
//! ║ START boundary, so the result is always a valid char boundary."    ║
//! ║ The pre-A4-20 body only checked `acc >= units` AFTER folding the    ║
//! ║ whole scalar's 2 units, so a unit index landing on the LOW          ║
//! ║ surrogate half overshot to the NEXT scalar's boundary (ceil):      ║
//! ║ `byte_for_utf16_units("😀a", 1)` returned `4` (start of 'a')        ║
//! ║ instead of the documented `0` (start of '😀').                     ║
//! ║                                                                    ║
//! ║ These witnesses pin the doc contract (floor), the totality/floor   ║
//! ║ invariant over arbitrary input, and that boundary-aligned units    ║
//! ║ (the only kind the shaper callers feed) are UNCHANGED — floor and  ║
//! ║ ceil agree at every scalar boundary, so the round-trip harness     ║
//! ║ `fuzz_E_caret_unit_roundtrip` is untouched.                        ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken. Pins a public-contract fix.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named module only):
//! ```text
//! cargo nextest run -p openapp-text -E 'test(behav_a4_20_byte_for_utf16_units_floor::)'
//! ```

#![forbid(unsafe_code)]

use openapp_text::{byte_for_utf16_units, utf16_units_for_byte};
use proptest::prelude::*;

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × conversion; kind=contract-witness; mechanism=a UTF-16 unit index inside a supplementary-plane scalar's surrogate pair FLOORS to that scalar's START byte (rustdoc contract), not the NEXT scalar (pre-A4-20 ceil bug)
#[test]
fn mid_surrogate_unit_floors_to_scalar_start() {
    // "😀a": 😀 = 4 bytes / 2 UTF-16 units (a surrogate pair); a = 1 byte / 1 unit.
    let t = "😀a";
    // Unit 1 lands on the LOW-surrogate half of 😀 → floors to byte 0 (😀's start).
    assert_eq!(
        byte_for_utf16_units(t, 1),
        0,
        "FLOOR — mid-surrogate unit 1 must resolve to 😀's START byte 0 (rustdoc \
         contract); the pre-A4-20 ceil bug returned 4 (start of 'a', the NEXT boundary)"
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × conversion; kind=regression-guard; mechanism=boundary-aligned unit indices resolve identically (floor == ceil at scalar boundaries), so the shaper callers + roundtrip harness are unperturbed
#[test]
fn boundary_aligned_units_unchanged_and_clamped() {
    let t = "😀a";
    assert_eq!(byte_for_utf16_units(t, 0), 0, "unit 0 → byte 0");
    assert_eq!(
        byte_for_utf16_units(t, 2),
        4,
        "unit 2 (past 😀) → 'a' start byte 4"
    );
    assert_eq!(
        byte_for_utf16_units(t, 3),
        5,
        "unit 3 (past end) → text.len() 5"
    );
    // Past-the-end clamps to text.len().
    assert_eq!(
        byte_for_utf16_units(t, 99),
        5,
        "over-long units clamp to text.len()"
    );
    // Pure-ASCII is the identity in both directions.
    assert_eq!(byte_for_utf16_units("abcd", 2), 2, "ASCII unit 2 → byte 2");
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × conversion; kind=sibling-edge; mechanism=the FLOOR holds for the SECOND surrogate pair in a string of multiple supplementary-plane scalars (not just the leading one)
#[test]
fn mid_surrogate_floor_holds_for_second_emoji() {
    // "😀😁x": each emoji = 4 bytes / 2 units. Byte layout: 😀=0..4, 😁=4..8, x=8..9.
    // Unit layout: 😀=0..2, 😁=2..4, x=4..5.
    let t = "😀😁x";
    // Unit 3 = low-surrogate half of 😁 → floors to 😁's start byte 4.
    assert_eq!(
        byte_for_utf16_units(t, 3),
        4,
        "FLOOR — mid-surrogate unit 3 (inside 😁) → 😁's START byte 4, not 8"
    );
    // Unit 4 = boundary past 😁 → 'x' start byte 8.
    assert_eq!(byte_for_utf16_units(t, 4), 8, "unit 4 → 'x' start byte 8");
    // Unit 1 = inside 😀 → byte 0.
    assert_eq!(
        byte_for_utf16_units(t, 1),
        0,
        "FLOOR — unit 1 (inside 😀) → byte 0"
    );
}

proptest! {
    // TOTALITY + FLOOR-TIGHTNESS over arbitrary text and unit index.
    //  (1) Totality: the result is ALWAYS a valid char boundary.
    //  (2) Floor: converting the result BACK never overshoots `units`.
    //  (3) Tightness: the result is the LARGEST boundary whose unit count
    //      is <= `units` (its next boundary's unit count exceeds `units`).
    #[test]
    fn byte_for_utf16_units_is_total_and_floors(
        t in ".{0,64}",
        units in 0usize..80,
    ) {
        let b = byte_for_utf16_units(&t, units);
        prop_assert!(
            t.is_char_boundary(b),
            "totality — byte_for_utf16_units({t:?}, {units}) = {b} is not a char boundary"
        );
        let units_at_b = utf16_units_for_byte(&t, b);
        prop_assert!(
            units_at_b <= units,
            "floor — the resolved boundary's unit count {units_at_b} must not exceed \
             the requested {units} (byte {b})"
        );
        // Tightness: unless we clamped at end-of-text, the NEXT boundary's
        // unit count strictly exceeds `units` (so `b` is the floor, not an
        // under-shoot).
        if b < t.len() {
            let mut next = b + 1;
            while next < t.len() && !t.is_char_boundary(next) {
                next += 1;
            }
            let units_at_next = utf16_units_for_byte(&t, next);
            prop_assert!(
                units_at_next > units,
                "tightness — the boundary after {b} has unit count {units_at_next}, \
                 which must exceed {units} (else the floor under-shot)"
            );
        }
    }
}
