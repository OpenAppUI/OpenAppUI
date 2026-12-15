//! **Phase 6 harden-verify coverage closers — `LaidOutParagraph` query edges.**
//!
//! Module owner: `crates/openapp-text/src/paragraph.rs`. These close the
//! REACHABLE branches the WF-2 `cov_paragraph_query_edges` suite left uncovered:
//!
//!   paragraph.rs:288        — `hit_test` `get_line_metrics().is_empty()` arm:
//!                             a SHAPED-but-empty paragraph (empty string) has a
//!                             positive height (so the y-band check passes) yet
//!                             reports NO line metrics, so an in-band hit returns
//!                             None via the metrics-empty arm (NOT the y-bounds
//!                             arm). The existing suite never hit_tests an empty
//!                             shaped paragraph in-band.
//!   paragraph.rs:496        — `placeholder_rects` `skia_paragraph == None` arm
//!                             via `new_empty()` (no shaped state → empty Vec).
//!   paragraph.rs:631-636    — `previous_byte_boundary` loop body (`j -= 1`):
//!                             the after-last-character caret over a MULTIBYTE
//!                             trailing grapheme ("café") walks back across the
//!                             2-byte 'é' to its leading boundary. The existing
//!                             after-last-char test uses pure ASCII ("abc"), so
//!                             the walk-back loop never iterates.
//!   paragraph.rs:719-721    — the `Paragraph::cache_key` override returns the
//!                             stamped key for a `from_simple_string` paragraph.
//!
//! AP#15 DISCIPLINE: every assertion reads a real observable — the returned
//! `Option<usize>` byte offset, the placeholder rect Vec, the caret rect
//! geometry vs an independent oracle, the cache-key payload — never a trace /
//! bool proxy. FONT-PRESENT GUARD on the geometry-bearing claims (the project's
//! `probe_p413_cov_text_*` convention); the structural facts hold on any host.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

fn style() -> TextStyle {
    let mut s = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    s.font_family = "Helvetica Neue".to_string();
    s
}

// ─────────────────────────────────────────────────────────────────────────
// paragraph.rs:288 — hit_test metrics-empty arm.
// An empty STRING shaped by the engine has a positive line-height (the
// reserved empty-line slot) but Skia reports NO line metrics. A hit at a y
// INSIDE that height band (so it clears the `y > height` early-return) must
// fall through to `metrics.is_empty()` and return None — the arm the existing
// suite never reaches (its empty-paragraph tests use new_empty / out-of-band y).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hit_test_empty_shaped_paragraph_in_band_returns_none() {
    let eng = engine();
    let st = style();
    let empty = eng.layout("", &st, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);

    // The empty paragraph still reserves a positive line-height slot.
    let height = empty.intrinsic_size().height;
    assert!(
        height > 0.0,
        "an empty shaped paragraph must reserve a positive line height (so the \
         in-band hit clears the y-bounds check); got {height}"
    );

    // A y strictly inside (0, height) passes `y < 0 || y > height`, so the
    // None must come from the metrics-empty arm (288), not the y-bounds arm.
    let mid_y = height * 0.5;
    let hit = empty.hit_test(openapp_geo::space::Point::new(0.0, mid_y));
    assert_eq!(
        hit, None,
        "an in-band hit on an empty shaped paragraph must return None via the \
         metrics-empty arm; got {hit:?}"
    );
    // And a hit at the very top edge (y == 0, in band) too.
    assert_eq!(
        empty.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            0.0, 0.0
        )),
        None,
        "an at-top in-band hit on an empty shaped paragraph must return None"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// paragraph.rs:496 — placeholder_rects None (no shaped state) arm.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn placeholder_rects_on_new_empty_is_empty_via_none_arm() {
    // new_empty() carries no skia_paragraph, so placeholder_rects takes the
    // `let Some(..) else { return Vec::new() }` arm.
    let para = LaidOutParagraph::new_empty();
    assert!(
        para.placeholder_rects().is_empty(),
        "new_empty().placeholder_rects() must be empty (no shaped state)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// paragraph.rs:631-636 — previous_byte_boundary loop body via a multibyte
// trailing grapheme. caret_rect(text.len()) on "café" (the 'é' is 2 UTF-8
// bytes) walks back from byte 5 across byte 4 (mid-scalar, not a boundary)
// to byte 3 — the loop's `j -= 1` body executes. The observable: the caret
// lands at the TRAILING edge of 'é' (≈ the line's right extent), strictly
// right of the caret BEFORE 'é' (byte 3, its leading edge).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn after_last_char_caret_over_multibyte_grapheme_walks_back_boundary() {
    let eng = engine();
    let st = style();
    const TEXT: &str = "café"; // 'é' = U+00E9 = 2 bytes; len == 5
    assert_eq!(TEXT.len(), 5, "fixture: 'café' is 5 bytes ('é' is 2)");
    assert!(
        !TEXT.is_char_boundary(4),
        "fixture: byte 4 must be mid-scalar (interior of 'é') so the walk-back \
         loop actually iterates"
    );

    let para = eng.layout(TEXT, &st, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(para.line_count(), 1, "'café' at INFINITY is one line");

    let caret_end = para.caret_rect(BytePos(TEXT.len())); // after-last-char → walk back over 'é'
    let caret_before_e = para.caret_rect(BytePos(3)); // leading edge of 'é'
    let width = para.intrinsic_size().width;

    // Carets are always zero-width with positive line height regardless of font.
    assert_eq!(
        caret_end.size.width, 0.0,
        "after-last-char caret must be zero-width; got {}",
        caret_end.size.width
    );
    assert!(
        caret_end.size.height > 0.0,
        "after-last-char caret must carry the line height; got {}",
        caret_end.size.height
    );

    // Font-present guard for the geometry claims.
    let advance = width;
    if !matches!(advance.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
        eprintln!("skip geometry: host shaped zero advance for '{TEXT}'");
        return;
    }
    // The end caret (trailing edge of 'é') must be strictly right of the
    // leading edge of 'é' — i.e. 'é' has positive advance and the walk-back
    // measured ITS box (last_start = byte 3), not a collapsed range.
    assert!(
        caret_end.origin.x > caret_before_e.origin.x + 0.5,
        "after-last-char caret x={} must be right of 'é's leading edge x={} — \
         the walk-back over the 2-byte 'é' must measure its full box",
        caret_end.origin.x,
        caret_before_e.origin.x
    );
    // And it lands at (≈) the line's right extent.
    let gap = (width - caret_end.origin.x).abs();
    assert!(
        gap <= 1.0,
        "after-last-char caret x={} must land at the line's right end (width={}, \
         |Δ|={})",
        caret_end.origin.x,
        width,
        gap
    );
}

#[test]
fn hit_test_multibyte_interior_snaps_to_char_boundary() {
    // The SAME previous_byte_boundary walk-back also guards hit_test (it snaps a
    // mid-scalar glyph position back to a boundary). Drive a multibyte hit and
    // assert every returned offset is a valid char boundary (a non-boundary
    // would panic a downstream slice). Font-present guarded.
    let eng = engine();
    let st = style();
    const TEXT: &str = "café"; // multibyte 'é' at bytes 3..5
    let para = eng.layout(TEXT, &st, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    let width = para.intrinsic_size().width;
    if !matches!(width.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
        eprintln!("skip: host shaped zero advance for '{TEXT}'");
        return;
    }
    let h = para.caret_rect(BytePos(0)).size.height.max(1.0);
    // Sweep x across the whole line at the line's mid-y; every hit must be a
    // valid char boundary of TEXT.
    let mut x = 0.0_f32;
    while x <= width {
        if let Some(off) = para.hit_test(openapp_geo::space::Point::new(x, h * 0.5)) {
            assert!(
                TEXT.is_char_boundary(off),
                "hit_test returned non-char-boundary offset {off} for '{TEXT}' at \
                 x={x} (would panic a downstream slice)"
            );
        }
        x += width / 12.0 + 0.1;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// paragraph.rs:719-721 — the Paragraph::cache_key override returns the stamped
// key for a from_simple_string paragraph (Some), and None for new_empty.
// Observable: the Option discriminant + that two identical from_simple_string
// inputs produce EQUAL keys (the key payload is the rendering fingerprint).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn cache_key_override_returns_stamped_key_and_none_for_empty() {
    // from_simple_string stamps a PaintCacheKey; the trait override returns it.
    let p = LaidOutParagraph::from_simple_string(
        "ABC",
        14.0,
        Color::rgb(10, 20, 30),
        openapp_geo::LayoutDirection::Ltr,
    );
    let k = p.cache_key();
    assert!(
        k.is_some(),
        "from_simple_string paragraph must expose a Some cache_key via the override"
    );

    // Two identical inputs → equal keys (the key IS the rendering fingerprint).
    let p2 = LaidOutParagraph::from_simple_string(
        "ABC",
        14.0,
        Color::rgb(10, 20, 30),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        p.cache_key(),
        p2.cache_key(),
        "identical from_simple_string inputs must produce equal cache keys"
    );

    // A different color → a different key (the override returns the real payload,
    // not a constant).
    let p3 = LaidOutParagraph::from_simple_string(
        "ABC",
        14.0,
        Color::rgb(200, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_ne!(
        p.cache_key(),
        p3.cache_key(),
        "a different color must change the cache key (the override returns the \
         real fingerprint, not a constant)"
    );

    // new_empty carries no rendering inputs → None.
    assert!(
        LaidOutParagraph::new_empty().cache_key().is_none(),
        "new_empty().cache_key() must be None (no rendering inputs to key on)"
    );
}
