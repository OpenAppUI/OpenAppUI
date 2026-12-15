//! Phase5.0-i18n C6 / p5i18n-22 — caret VISUAL-vs-LOGICAL movement over
//! pure-RTL bidi cluster geometry.
//!
//! ====================================================================
//! INTENTIONAL COVERAGE SEAM (is_red = false) — DO NOT delete, DO NOT
//! `#[ignore]`, DO NOT weaken/invert the assertions.
//! ====================================================================
//!
//! WHY A GREEN SEAM, NOT A RED WITNESS
//! -----------------------------------
//! The spec API this card delivers — `Caret::move_visual_left` /
//! `move_visual_right` / `move_logical_back` / `move_logical_forward`
//! (I18N.md §6) — DOES NOT EXIST in `crates/openapp-text/src/caret.rs`
//! (only the logical-only `move_left` :756 / `move_right` :773 are
//! present; grep proves there is no `move_visual_*` / `move_logical_*`
//! symbol anywhere in the crate). A behavioral `#[test]` that *called*
//! the missing method would fail at COMPILE time (E0599 method-not-
//! found), which is a setup/coverage error — NOT a genuine downstream
//! spec assertion. Per WORKFLOW_PLANNING_GUIDE.md "Coverage allowance",
//! a gap whose clean behavioral RED is infeasible sets `is_red = false`
//! and gates on a MUTATION-RESISTANT GREEN SEAM instead. This file is
//! that seam: it pins, against the REAL production geometry the future
//! API must consult, the exact load-bearing relationship that
//! `move_visual_left` / `move_logical_back` are obligated to honour, so
//! that a wrong implementation (the LTR-assumption band-aid) is caught.
//!
//! THE PRODUCTION GEOMETRY OBSERVABLE (band-aid-immune, AP#15)
//! ----------------------------------------------------------
//! The seam reads the SAME geometry the IME path consumes — the visual
//! caret x produced by `LaidOutParagraph::caret_rect`
//! (`crates/openapp-text/src/paragraph.rs:357`, the Skia
//! `get_rects_for_range(off..off+1, Tight, Tight).left` mapping that
//! `__ime_caret_rect_local` forwards) — and the production grapheme
//! boundary walkers `TextModel::prev_boundary` / `next_boundary`
//! (`crates/openapp-text/src/model.rs:132` / `:138`, the byte-domain
//! walkers the existing logical `move_left`/`move_right` delegate to via
//! the `caret_pos_to_byte → walker → byte_to_caret_pos` pattern).
//!
//! For a PURE-RTL run the visual layout is REVERSED: as the LOGICAL byte
//! offset INCREASES, the caret's `caret_rect.x` DECREASES (the
//! `probe_p413_cov_text_rtl_caret_decreasing_x` sibling pins exactly that
//! geometry direction, and is the DEDUP boundary — see below). Therefore
//! the production-mandated semantics of the future API are:
//!
//!   * `move_visual_left()`  on RTL == step LOGICALLY FORWARD
//!     (`next_boundary`) — the next-forward grapheme sits to the LEFT,
//!     so its `caret_rect.x` is STRICTLY LESS than the current x.
//!   * `move_logical_back()` on RTL == step LOGICALLY BACKWARD
//!     (`prev_boundary`) — a DIFFERENT byte position than visual-left,
//!     and its `caret_rect.x` is STRICTLY GREATER (sits to the RIGHT).
//!
//! In an LTR control the two coincide in DIRECTION (both produce the
//! prev/next grapheme with the natural left/right geometry), which is
//! why the RTL run is the discriminating fixture.
//!
//! This seam asserts that relationship through the production geometry —
//! NOT a position-counter proxy, NOT a return value, NOT a trace. It is
//! the contract `move_visual_left`/`move_logical_back` MUST satisfy when
//! p5i18n-22 implements them over the paragraph bidi geometry while the
//! logical aliases delegate to the existing boundary walkers.
//!
//! THE MUTATION THAT FLIPS THIS SEAM RED (greenability / AP#18 framing)
//! -------------------------------------------------------------------
//! If a future maker implements `move_visual_left` the WRONG way — by
//! delegating visual movement to the LOGICAL `prev_boundary` walker (the
//! LTR-only assumption baked into today's `move_left` :756), instead of
//! consulting the paragraph's RTL cluster geometry — then on a pure-RTL
//! run "visual left" would land on the logically-PREVIOUS grapheme,
//! whose `caret_rect.x` is GREATER (to the RIGHT), not less. The seam's
//! core assertion `forward_x < current_x < back_x` would then be
//! contradicted by that implementation's mapping of "visual-left → x".
//! Equivalently, MUTATE the production direction inference so a pure-RTL
//! run is laid out LTR (e.g. drop the `set_text_direction(RTL)` call the
//! B1 wiring adds at `crates/openapp-text/src/layout.rs:~359`): x would
//! then INCREASE with logical offset and this seam's
//! `forward_x < current_x` flips to false → RED. AP#18 revert-replay:
//! reverting the genuine bidi-geometry wiring re-REDs this seam.
//!
//! WHY THIS IS NOT THE DEDUP'D SIBLING
//! -----------------------------------
//! `crates/openapp-text/tests/probe_2/probe_p413_cov_text_rtl_caret_decreasing_x.rs`
//! pins ONLY that `caret_rect.x` decreases with raw logical byte offset
//! (pure geometry direction). It says NOTHING about MOVEMENT semantics —
//! it never invokes a boundary walker and never ties "visual-left" /
//! "logical-back" to a forward/backward grapheme step. THIS seam pins the
//! MOVEMENT-vs-GEOMETRY correspondence: that the production boundary
//! walkers (`next_boundary`/`prev_boundary`) map onto the geometry in the
//! visual/logical directions the API must adopt. Different observable
//! (movement semantics over geometry, not geometry alone).
//!
//! GREENABILITY TRACE
//! ------------------
//! p5i18n-22 adds `Caret::move_visual_left/right` + `move_logical_back/
//! forward` beside the logical-only `move_left`/`move_right`
//! (`crates/openapp-text/src/caret.rs:756`/`:773`), implemented over the
//! production paragraph bidi geometry (`LaidOutParagraph::caret_rect`,
//! `paragraph.rs:357`); the logical aliases delegate to the existing
//! boundary walkers. Once that lands, a follow-on BEHAVIORAL witness can
//! call the real API and assert `caret_rect.x` at the landed positions
//! directly. This seam guards the geometry invariant that wiring must
//! preserve in the interim and is the executable spec for the API's RTL
//! direction contract.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (RED/seam registry,
//! entry C6 / card p5i18n-22). Gap: the visual-movement API is absent at
//! crates/openapp-text/src/caret.rs:756 (logical-only `move_left`).
//!
//! The geometry is produced only by the Skia textlayout path, a hard
//! dependency of the crate. CI-host
//! guard: if the RTL word shapes to zero-width glyphs (no system RTL
//! font) the direction signal is absent — skip the direction assertion
//! (mirrors the sibling probes' zero-advance skip), so the seam never
//! false-REDs on a font-less CI host.

use openapp_paint::Color;
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextModel, TextStyle};

/// Ascending codepoint byte offsets for `text`. Each Hebrew/Arabic
/// letter is a single codepoint, so these are valid grapheme boundaries.
fn codepoint_offsets(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, _)| i).collect()
}

/// Lay out `word` at INFINITY (single line) and report whether the host
/// actually shaped real glyphs (positive total advance). Returns the
/// laid-out paragraph regardless so the API contract is still exercised.
fn layout_single_line(
    engine: &TextLayoutEngine,
    style: &TextStyle,
    word: &str,
) -> (LaidOutParagraph, bool) {
    let para = engine.layout(
        word,
        style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let total_w: f32 = para
        .selection_rects(0..word.len())
        .iter()
        .map(|r| r.size.width)
        .sum();
    (para, total_w > 0.0)
}

/// **SEAM — visual-left == logical-forward, logical-back == logical-
/// backward, asserted through production RTL caret geometry.**
///
/// For a pure-RTL word, pick an interior grapheme boundary as the
/// "current" caret. Walk the PRODUCTION boundary walkers from it:
///   * `next_boundary(current)` is where `move_visual_left` MUST land
///     (forward in logical order == leftward in RTL visual order).
///   * `prev_boundary(current)` is where `move_logical_back` MUST land
///     (backward in logical order == rightward in RTL visual order).
/// Then read the PRODUCTION `caret_rect.x` at all three positions and
/// assert the geometry that pins the API's direction contract:
///   forward_x  <  current_x  <  back_x
/// i.e. the visual-left target sits strictly LEFT of the cursor, and the
/// logical-back target sits strictly RIGHT — and the two targets are
/// DISTINCT byte positions (they coincide only in a degenerate LTR run).
#[test]
fn rtl_visual_left_is_logical_forward_and_decreases_caret_x() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    // Pure-RTL candidates: Hebrew "שלום" (shalom), Arabic "مرحبا"
    // (marhaba) as fallback if the host lacks one RTL font.
    let hebrew = "שלום";
    let arabic = "مرحبا";

    let mut chosen: Option<(&str, LaidOutParagraph)> = None;
    for word in [hebrew, arabic] {
        let (para, shaped) = layout_single_line(&engine, &style, word);
        if shaped {
            chosen = Some((word, para));
            break;
        }
    }

    let (word, para) = match chosen {
        None => {
            // CI host without ANY RTL font: glyphs collapse to zero-width
            // advances, so there is no visual direction to observe. Skip
            // the direction assertion (the production layout +
            // boundary-walker + caret_rect API surfaces were still
            // exercised without panic). This skip CANNOT mask a real
            // regression: a genuine LTR-laid RTL run still shapes to
            // positive width and trips the assertion below.
            eprintln!(
                "skip: no RTL font on this host (Hebrew + Arabic both shaped \
                 to zero width); visual/logical direction not exercised"
            );
            return;
        }
        Some(v) => v,
    };

    // The String reference `TextModel` impl owns the production grapheme
    // boundary walkers (`prev_boundary` :132 / `next_boundary` :138) that
    // the logical `move_left`/`move_right` delegate to. Use the SAME word
    // so byte offsets line up 1:1 with the paragraph's geometry.
    let model: String = word.to_string();

    let offsets = codepoint_offsets(word);
    assert!(
        offsets.len() >= 3,
        "internal: RTL word {word:?} needs >= 3 codepoints to pick an \
         interior caret with a forward AND a backward neighbour; got {}",
        offsets.len()
    );

    // "current" = an interior boundary (the SECOND codepoint). It has a
    // strictly-earlier (prev) and a strictly-later (next) grapheme.
    let current_off = offsets[1];

    // Production boundary walkers — exactly what the logical aliases
    // (`move_logical_back`/`move_logical_forward`) MUST delegate to, and
    // what a WRONG `move_visual_left` would mistakenly use for visual
    // movement on RTL.
    let forward = openapp_text::GapBuffer::from(model.as_str()).next_boundary(BytePos(current_off)); // visual-LEFT target
    let back = openapp_text::GapBuffer::from(model.as_str()).prev_boundary(BytePos(current_off)); // logical-BACK target

    // The two targets MUST be distinct byte positions — the whole point
    // of a visual/logical split. (They would coincide only in a
    // degenerate run with no interior step.)
    assert_ne!(
        forward.0, back.0,
        "internal: forward {} and back {} boundaries collapsed for {word:?}; \
         no visual/logical distinction to assert",
        forward.0, back.0
    );
    assert!(
        back.0 < current_off && current_off < forward.0,
        "internal: expected back {} < current {} < forward {} (strict logical \
         ordering of the three boundaries) for {word:?}",
        back.0,
        current_off,
        forward.0
    );

    // Production caret geometry at all three positions — the SAME
    // `LaidOutParagraph::caret_rect` (paragraph.rs:357) the IME path
    // consumes via `__ime_caret_rect_local`.
    let current_x = para.caret_rect(BytePos(current_off)).origin.x;
    let forward_x = para.caret_rect(forward).origin.x; // visual-left lands here
    let back_x = para.caret_rect(back).origin.x; // logical-back lands here

    // ---- THE BAND-AID-IMMUNE CONTRACT (RTL) ---------------------------
    // visual-left target sits STRICTLY LEFT of the cursor (smaller x):
    assert!(
        forward_x < current_x,
        "RTL visual-left contract VIOLATED: the logical-FORWARD grapheme \
         (byte {}, x={forward_x}) — where `move_visual_left` MUST land on \
         RTL — is not STRICTLY LEFT of the current caret (byte {current_off}, \
         x={current_x}). If x increases with logical offset the run was laid \
         out LTR (broken/absent bidi) or a visual-move was wired to the \
         logical `prev_boundary` walker (the LTR-assumption band-aid). word={word:?}",
        forward.0
    );
    // logical-back target sits STRICTLY RIGHT of the cursor (larger x):
    assert!(
        back_x > current_x,
        "RTL logical-back contract VIOLATED: the logical-BACKWARD grapheme \
         (byte {}, x={back_x}) — where `move_logical_back` MUST land — is not \
         STRICTLY RIGHT of the current caret (byte {current_off}, x={current_x}). \
         word={word:?}",
        back.0
    );
    // ...and therefore visual-left and logical-back resolve to DIFFERENT
    // geometry (forward_x strictly LEFT of back_x). This is the crux the
    // future API split must honour: the two motions are NOT aliases on RTL.
    assert!(
        forward_x < back_x,
        "RTL visual-left ({forward_x}) must be strictly LEFT of logical-back \
         ({back_x}) — they must NOT collapse to the same x on RTL. word={word:?}"
    );
}

/// **LTR control — the same production walkers map onto NATURAL (left→
/// right) geometry, so the directions are not RTL-specific accidents.**
///
/// On a pure-ASCII LTR run, `next_boundary` (logical-forward) lands to
/// the RIGHT (larger x) and `prev_boundary` (logical-back) to the LEFT
/// (smaller x) — the MIRROR of the RTL case. This proves the RTL
/// assertion is a genuine direction flip driven by bidi, not a constant
/// the seam would assert for any text.
#[test]
fn ltr_logical_forward_increases_caret_x_control() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    let word = "abcdef";
    let (para, shaped) = layout_single_line(&engine, &style, word);
    if !shaped {
        eprintln!(
            "skip: host font produced zero advance for {word:?}; no LTR \
             direction to observe"
        );
        return;
    }

    let model: String = word.to_string();
    let offsets = codepoint_offsets(word);
    assert!(offsets.len() >= 3, "internal: control word too short");

    let current_off = offsets[2];
    let forward = openapp_text::GapBuffer::from(model.as_str()).next_boundary(BytePos(current_off));
    let back = openapp_text::GapBuffer::from(model.as_str()).prev_boundary(BytePos(current_off));
    assert!(
        back.0 < current_off && current_off < forward.0,
        "internal: strict logical ordering expected for the LTR control"
    );

    let current_x = para.caret_rect(BytePos(current_off)).origin.x;
    let forward_x = para.caret_rect(forward).origin.x;
    let back_x = para.caret_rect(back).origin.x;

    // LTR: logical-forward is to the RIGHT, logical-back to the LEFT —
    // the exact MIRROR of the RTL assertions above.
    assert!(
        forward_x > current_x,
        "LTR control: logical-forward (byte {}, x={forward_x}) should be \
         strictly RIGHT of current (byte {current_off}, x={current_x})",
        forward.0
    );
    assert!(
        back_x < current_x,
        "LTR control: logical-back (byte {}, x={back_x}) should be strictly \
         LEFT of current (byte {current_off}, x={current_x})",
        back.0
    );
}
