//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Card E — caret UNIT semantics + caret_rect mid-codepoint TOTALITY. ║
//! ║                                                                    ║
//! ║ Two targeted, band-aid-immune regressions:                         ║
//! ║                                                                    ║
//! ║  1. `notify_edit_at` operates in **USV** space (Phase 3.1 D1), NOT ║
//! ║     bytes. `CursorPos.position` feeds `set_primary_position` →     ║
//! ║     `CaretPos` (a USV count by D1 BINDING). The rustdoc historic-  ║
//! ║     ally called `at` / `removed_len` / `inserted_len` "bytes",     ║
//! ║     which a doc-following caller would honour by passing BYTE      ║
//! ║     counts for a non-ASCII edit — shifting the caret out of USV    ║
//! ║     range. These witnesses pin USV semantics on adversarial byte-  ║
//! ║     != -USV fixtures (accented Latin, CJK, astral emoji) so any    ║
//! ║     future "correction" of the CODE to match the (now-fixed) byte  ║
//! ║     doc goes RED.                                                   ║
//! ║                                                                    ║
//! ║  2. `LaidOutParagraph::caret_rect` was TOTAL only for              ║
//! ║     `byte_offset > text.len()` (debug-assert + `Rect::default`);   ║
//! ║     a MID-CODEPOINT offset in `[0, len]` was NOT snapped, so       ║
//! ║     `utf16_units_for_byte` over-counted (it floors the START char  ║
//! ║     even when the byte sits INSIDE that multibyte scalar),         ║
//! ║     resolving the caret to the glyph's TRAILING edge (or a         ║
//! ║     recovered neighbour) instead of its leading edge. The snap     ║
//! ║     makes `caret_rect(mid)` identical to `caret_rect(boundary)`.   ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (named targets only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-text --test witness_E_caret_unit_and_conversion
//! ```

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{BytePos, Caret, CaretPos, LaidOutParagraph, TextModel};

// ────────────────────────────────────────────────────────────────────
// Single-worker-thread harness. The openapp-signals runtime captures the
// first-touching ThreadId in a process-wide OnceLock and debug-panics on
// later cross-thread access; cargo runs each `#[test]` on its own thread,
// so every Signal-touching body (the `Caret` mutation paths) is routed
// through ONE worker thread. (Mirrors `cov_caret_geometry.rs`.)
// ────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

fn caret_for(text: &str) -> Caret {
    // Leak the registry so the model outlives the caret for the test body;
    // the registry lifecycle is not what these witnesses exercise.
    let mut registry = TextModelRegistryImpl::new();
    let id = registry
        .register(Box::new(openapp_text::GapBuffer::from(text.to_string())) as Box<dyn TextModel>);
    let _ = Box::leak(Box::new(registry));
    Caret::new(id)
}

// ════════════════════════════════════════════════════════════════════
// (1) notify_edit_at — USV-indexed, NOT byte-indexed (defect #1).
// ════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=CARET-UNITS × L8; kind=mechanism-witness; mechanism=Caret cursor positions are USV counts (D1) — the end-of-text caret of a byte!=USV fixture reads the USV count, and notify_edit_at shifts in USV space (a byte-indexed impl would read the byte count and shift out of USV range)
#[test]
fn notify_edit_at_is_usv_indexed_not_byte_indexed() {
    on_main(|| {
        // (text, usv_len, byte_len) — every fixture has usv_len != byte_len.
        let fixtures: &[(&str, usize, usize)] = &[
            ("café", 4, 5),  // accented Latin: é is 2 bytes / 1 USV
            ("你好", 2, 6),  // CJK: 3 bytes / 1 USV each
            ("👨", 1, 4),    // astral emoji: 4 bytes / 2 UTF-16 units / 1 USV
            ("a👩‍👦b", 5, 12), // ZWJ family: multiple scalars, ASCII bookends
        ];
        for &(text, usv_len, byte_len) in fixtures {
            assert_ne!(
                usv_len, byte_len,
                "fixture {text:?} must have USV != byte to discriminate units"
            );
            let caret = caret_for(text);

            // Place the caret at the END of the text in USV units.
            caret.set_position(CaretPos(usv_len));
            // THE DISCRIMINATOR: the end-of-text caret is the USV count,
            // NOT the byte count. A byte-indexed caret would read byte_len.
            assert_eq!(
                caret.position_value().0,
                usv_len,
                "end-of-{text:?} caret must be USV {usv_len}, not byte {byte_len}"
            );

            // Insert 2 USVs at USV position 1 (removed_len=0). The trailing
            // caret at `usv_len` shifts by +2 in USV space to `usv_len + 2`,
            // which is the USV end of the enlarged text — IN RANGE.
            caret.notify_edit_at(1, 0, 2);
            let new_usv_len = usv_len + 2;
            let after = caret.position_value().0;
            assert_eq!(
                after, new_usv_len,
                "notify_edit_at(+2 USV) on {text:?} shifts {usv_len} → {new_usv_len} \
                 (USV space); got {after}"
            );
            // In-range against the USV-length oracle (byte-based arithmetic
            // would land past the USV end).
            assert!(
                after <= new_usv_len,
                "post-edit caret {after} exceeds USV length {new_usv_len} on {text:?}"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=CARET-UNITS × L8; kind=mechanism-witness; mechanism=notify_edit_at removal clamps a swallowed cursor to at+inserted_len in USV space (café: remove USV[1..3), insert 1 → caret at end clamps/ shifts consistently in USV units)
#[test]
fn notify_edit_at_removal_shifts_in_usv_space() {
    on_main(|| {
        let caret = caret_for("café"); // 4 USV / 5 bytes
        caret.set_position(CaretPos(4)); // end, USV
        assert_eq!(caret.position_value().0, 4);
        // Remove 2 USVs starting at USV 1 ("af"), insert 1 USV. The caret at
        // USV 4 is past the removed range [1,3): shifts by inserted-removed =
        // 1 - 2 = -1 → USV 3. New text is "c<x>é" = 3 USV; 3 is the USV end.
        caret.notify_edit_at(1, 2, 1);
        let after = caret.position_value().0;
        assert_eq!(
            after, 3,
            "café caret USV 4, remove 2 insert 1 at USV 1 → USV 3; got {after}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// (2) caret_rect — TOTAL for a mid-codepoint byte offset (defect #2).
// ════════════════════════════════════════════════════════════════════

fn simple(text: &str) -> LaidOutParagraph {
    LaidOutParagraph::from_simple_string(
        text,
        16.0,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    )
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=mechanism-witness; mechanism=caret_rect snaps a mid-codepoint byte offset DOWN to its char boundary — the mid-scalar rect equals the boundary rect (pre-fix the un-snapped offset over-counts UTF-16 units and lands at the glyph's TRAILING edge)
#[test]
fn caret_rect_mid_codepoint_snaps_to_char_boundary() {
    // "•" (U+2022) is 3 bytes / 1 UTF-16 unit — byte offsets 1 and 2 are
    // MID-CODEPOINT. A single bullet shapes to a real advance (the sibling
    // `behav_paragraph_byte_utf16_units` fixture relies on the same).
    let p = simple("•");
    let boundary = p.caret_rect(BytePos(0)); // leading edge of the bullet
    assert!(
        boundary.origin.x.is_finite() && boundary.size.height.is_finite(),
        "boundary caret rect must be finite; got {boundary:?}"
    );

    for mid in [1usize, 2] {
        assert!(
            !"•".is_char_boundary(mid),
            "fixture: byte {mid} must be mid-codepoint in a bullet"
        );
        let r = p.caret_rect(BytePos(mid));
        assert!(
            r.origin.x.is_finite() && r.size.height.is_finite(),
            "mid-codepoint caret_rect(BytePos({mid})) must be finite; got {r:?}"
        );
        // A mid-codepoint offset must resolve IDENTICALLY to its snapped
        // char boundary (byte 0). Pre-fix the un-snapped offset over-counts
        // to the bullet's trailing edge — a real X divergence.
        assert!(
            (r.origin.x - boundary.origin.x).abs() <= 0.5,
            "caret_rect(BytePos({mid})) must snap to byte 0 (x={}); got x={} \
             (pre-fix: bullet trailing edge)",
            boundary.origin.x,
            r.origin.x
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=shrunk-counterexample-pin; mechanism=the `fuzz_E_caret_unit_roundtrip::caret_rect_x_monotone_and_total` shrunk minimal input "é" byte 1 — the mid-codepoint offset of a lone 2-byte scalar must resolve to its leading edge (byte 0), not the trailing edge
#[test]
fn caret_rect_lone_accented_scalar_mid_byte_snaps() {
    // Shrunk fuzz counterexample: "é" (U+00E9) = 2 bytes / 1 UTF-16 unit;
    // byte 1 is mid-codepoint. Pre-fix it resolved to x≈8.9 (trailing edge)
    // while byte 0 is x≈0 (leading edge).
    let p = simple("é");
    let boundary = p.caret_rect(BytePos(0));
    let mid = p.caret_rect(BytePos(1));
    assert!(
        !"é".is_char_boundary(1),
        "fixture: byte 1 must be mid-codepoint in \"é\""
    );
    assert!(
        (mid.origin.x - boundary.origin.x).abs() <= 0.5,
        "caret_rect(BytePos(1)) of \"é\" must snap to byte 0 (x={}); got x={}",
        boundary.origin.x,
        mid.origin.x
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=mechanism-witness; mechanism=every interior byte of a multi-scalar multibyte string snaps to its own scalar's leading edge — caret_rect is a TOTAL function of any byte in 0..=len
#[test]
fn caret_rect_total_for_every_interior_byte() {
    // Mixed multibyte: accented Latin + CJK + astral emoji, ASCII bookends.
    let text = "a café 漢 👩b";
    let p = simple(text);
    let len = text.len();
    for b in 0..=len {
        let r = p.caret_rect(BytePos(b));
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "caret_rect(BytePos({b})) on {text:?} must be finite; got {r:?}"
        );
        // A mid-codepoint byte resolves to the SAME rect as its snapped
        // char boundary.
        if !text.is_char_boundary(b) {
            let mut snapped = b - 1;
            while !text.is_char_boundary(snapped) {
                snapped -= 1;
            }
            let rs = p.caret_rect(BytePos(snapped));
            assert!(
                (r.origin.x - rs.origin.x).abs() <= 0.5 && (r.origin.y - rs.origin.y).abs() <= 0.5,
                "mid-codepoint byte {b} must equal snapped boundary {snapped}: \
                 {r:?} vs {rs:?}"
            );
        }
    }
}
