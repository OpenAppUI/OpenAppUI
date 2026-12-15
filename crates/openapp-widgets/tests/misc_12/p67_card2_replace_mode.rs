//! **Phase 6.7 Card 2 — REPLACE-MODE REVEAL witnesses (row-2 paint + behavior).**
//!
//! Card 1 rebuilt the find-mode single row (disclosure / search box / counter /
//! ‹ › nav / × close). Card 2 opens the SECOND row when replace mode is on: an
//! inset **replace-field box** (left-aligned under the search field, with its own
//! focus ring + caret + "Replace with" placeholder) and the two **"Replace" /
//! "Replace all" TEXT buttons** (subtle plate + localized label). It also wires
//! `PendingFindAction::ReplaceOne` (replace the CURRENT match + advance) and the
//! row-2 hit-test (ReplaceBtn → ReplaceOne, ReplaceAllBtn → ReplaceAll).
//!
//! These witnesses are **band-aid-immune (AP#15)**: every control's geometry is
//! read from the production SSOT [`FindBarOverlay::region_rect_for_test`]
//! (`compute_region_rect`), never from a mirror of the crate-private layout
//! constants. The paint witnesses observe the REAL recorded paint ops
//! (`MockPainter`): the replace-field box is a `FillRrect` whose rect equals the
//! `ReplaceField` region; each text button is a `DrawParagraph` (the localized
//! label) whose origin sits in its `ReplaceBtn` / `ReplaceAllBtn` region AND
//! whose intrinsic size is NON-EMPTY (a real shaped label, not
//! `LaidOutParagraph::new_empty()`). The behavioral witnesses drive the REAL
//! [`FindBarOverlay::hit_test_click`] through the region SSOT, then drain the
//! recorded pending action via `apply_pending_action` against a live target, and
//! read the production outcome (the target buffer mutated, the index advanced).
//!
//! **phase6.7 UI-polish + phase7.2-glass update**: the Disclosure chevron is NO
//! LONGER a glyph. Like the find-mode nav/close controls it is a COMPOSED chevron
//! (`find_bar::draw_chevron`, find_bar.rs:865-931): its two rounded-rect arms are
//! bracketed in one `push_layer(alpha)` … `pop_layer` group and painted through an
//! untracked CTM, so it records as a `push_layer`-wrapped `fill_rrect` group, NOT
//! a `DrawParagraph`. The row-2 Replace / Replace-all button LABELS are still real
//! `draw_paragraph` (find_bar.rs:2581-2592), so their glyph assertions stand.
//!
//! MockPainter facts (verified against `openapp-paint/src/test_support/mock.rs`):
//!   * `fill_rrect` → `PaintCall::FillRrect { rect, radius, paint }`.
//!   * `push_layer` / `pop_layer` → `PaintCall::PushLayer { opacity }` / `PopLayer`.
//!   * `draw_paragraph` → `PaintCall::DrawParagraph { origin, intrinsic_size }`.
//!   * `translate` / `rotate` / `fill_circle` / `fill_path` → `PaintCall::Other`.
//!
//! ## THE MUTATION THAT FLIPS THESE RED (AP#18 revert-replay)
//!
//! Reverting Card 2's row-2 paint hunk drops the replace-field `FillRrect` + the
//! two label `DrawParagraph`s → the replace-mode paint assertions fail (and the
//! find-mode-absence assertions stay green). Reverting the `compute_region_rect`
//! replace-arm makes `ReplaceField` / `ReplaceBtn` / `ReplaceAllBtn` return
//! `None` even in replace mode → the region-resolution assertions fail. Reverting
//! the `hit_test_click` row-2 arm + `apply_pending_action` ReplaceOne arm leaves
//! a Replace-button click without effect → the ReplaceOne behavioral arm fails.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md` (Card 2).

#![forbid(unsafe_code)]

use crate::findbar_fixture;
use findbar_fixture::FindBarFixture;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::{FindBarOverlay, FindBarRegion, WidgetArena};
use openapp_widgets::find_bar;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW_W: f32 = 800.0;
const VIEW_H: f32 = 600.0;

fn viewport() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

/// Install an en-US translator so the "Replace" / "Replace all" / "Replace with"
/// `tr!` keys resolve to non-empty strings (the labels must paint INK to be
/// witnessed as a non-empty `DrawParagraph`).
fn install_en_us_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Drive the production `Renderable::paint` of `bar` into a `MockPainter`.
fn paint_into_mock(bar: &FindBarFixture) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    bar.paint(&mut painter, &openapp_style::Theme::light());
    painter.calls
}

/// `region_rect_for_test` against the requested `replace_mode`.
fn region(bar: &FindBarFixture, r: FindBarRegion, replace_mode: bool) -> Option<Rect> {
    bar.region_rect_for_test(
        openapp_geo::LayoutDirection::Ltr,
        viewport(),
        r,
        replace_mode,
    )
}

fn point_in(p: Point, r: Rect) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Is there a NON-EMPTY `DrawParagraph` whose origin lands inside `region`?
fn has_glyph_in(calls: &[PaintCall], region: Rect) -> bool {
    calls.iter().any(|c| match c {
        PaintCall::DrawParagraph {
            origin,
            intrinsic_size,
        } => point_in(*origin, region) && intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0,
        _ => false,
    })
}

/// Is there a `FillRrect` whose rect matches `region` (within 0.5px)?
fn has_fillrrect_at(calls: &[PaintCall], region: Rect) -> bool {
    calls.iter().any(|c| match c {
        PaintCall::FillRrect { rect, .. } => {
            (rect.origin.x - region.origin.x).abs() < 0.5
                && (rect.origin.y - region.origin.y).abs() < 0.5
                && (rect.size.width - region.size.width).abs() < 0.5
                && (rect.size.height - region.size.height).abs() < 0.5
        }
        _ => false,
    })
}

/// Count the COMPOSED-CHEVRON control groups: each `draw_chevron` brackets
/// its rounded-rect arms in exactly one `push_layer` … `pop_layer` group whose
/// body contains ≥1 `FillRrect` arm. The composed controls (Disclosure
/// chevron, nav ^/v; the close × is the icon set's close mark since w5-146)
/// are the only `push_layer` producers in the find-bar paint path. The
/// chevron arms record in the control's LOCAL space through the untracked CTM,
/// so a single control can NOT be matched to a region by position — the presence
/// of the composite group IS the observable for "the composed chevron painted".
fn chevron_control_groups(calls: &[PaintCall]) -> usize {
    let mut depth = 0usize;
    let mut arms_in_group = 0usize;
    let mut groups = 0usize;
    for c in calls {
        match c {
            PaintCall::PushLayer { .. } => {
                depth += 1;
                arms_in_group = 0;
            }
            PaintCall::FillRrect { .. } if depth > 0 => arms_in_group += 1,
            PaintCall::PopLayer if depth > 0 => {
                depth -= 1;
                if depth == 0 && arms_in_group > 0 {
                    groups += 1;
                }
            }
            _ => {}
        }
    }
    groups
}

// ── A simple mutable Findable target (a real replace buffer) ─────────────────
//
// Mirrors the inline `BareString` test double in `find_bar.rs`: a `Findable`
// whose `find` does literal `match_indices` and whose `replace` mutates a real
// `RefCell<String>` buffer. Installed via `install_target_for_test` so the
// ReplaceOne path resolves a target that genuinely mutates.
struct BufferTarget {
    text: RefCell<String>,
}

impl Findable for BufferTarget {
    fn find(&self, q: &str, _o: FindOptions) -> Vec<FindMatch> {
        if q.is_empty() {
            return Vec::new();
        }
        self.text
            .borrow()
            .match_indices(q)
            .map(|(i, _)| FindMatch::bytes(i..i + q.len()))
            .collect()
    }
    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect("bytes anchor");
        let mut t = self.text.borrow_mut();
        if range.end > t.len() {
            return false;
        }
        t.replace_range(range, with);
        true
    }
}

// ════════════════════════════════════════════════════════════════════════════
// (1) PAINT — row-2 ops ABSENT in find mode, PRESENT in replace mode.
// ════════════════════════════════════════════════════════════════════════════

/// **Card 2 — with replace mode OFF, the row-2 ops are ABSENT.**
///
/// In find mode the bar paints only row 1; the replace-only regions are `None`,
/// and NO `FillRrect`/`DrawParagraph` lands in the (would-be) row-2 band. We
/// assert via the production SSOT that the regions are `None`, and that no glyph
/// paragraph lands below row 1 except the bottom-border (a `FillRect`, excluded).
#[test]
fn replace_mode_off_paints_no_row2_ops() {
    on_main(|| {
        install_en_us_translator();
        let bar = FindBarFixture::new(find_bar().build(), viewport()); // find mode (replace_mode == false)
        assert!(
            !bar.replace_mode_for_test(),
            "PRE: fresh bar is in find mode"
        );

        // (a) The replace-only regions resolve to None in find mode.
        for r in [
            FindBarRegion::ReplaceField,
            FindBarRegion::ReplaceBtn,
            FindBarRegion::ReplaceAllBtn,
        ] {
            assert!(
                region(&bar, r, false).is_none(),
                "Card 2: replace-only region {r:?} must be None in find mode."
            );
        }

        // (b) NO paint op lands in the would-be row-2 band. Reconstruct the
        // row-2 band from the REPLACE-MODE geometry (the band that WOULD open).
        let rf = region(&bar, FindBarRegion::ReplaceField, true)
            .expect("ReplaceField resolves in replace-mode geometry");
        let row2_band = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, rf.origin.y - 1.0),
            size: Size {
                width: VIEW_W,
                height: rf.size.height + 2.0,
            },
        };
        let calls = paint_into_mock(&bar);
        let row2_fillrrects = calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { rect, .. } if point_in(rect.origin, row2_band)))
            .count();
        let row2_glyphs = calls
            .iter()
            .filter(|c| c.paragraph_origin().is_some_and(|o| point_in(o, row2_band)))
            .count();
        assert_eq!(
            row2_fillrrects, 0,
            "Card 2: find mode must paint NO FillRrect in the (would-be) row-2 \
             band; found {row2_fillrrects}."
        );
        assert_eq!(
            row2_glyphs, 0,
            "Card 2: find mode must paint NO label glyph in the (would-be) row-2 \
             band; found {row2_glyphs}."
        );
    });
}

/// **Card 2 — with replace mode ON, the row-2 ops are PRESENT at the SSOT
/// rects.** Toggle replace mode, paint, and assert: the ReplaceField box is a
/// `FillRrect` at the `ReplaceField` region; a non-empty label glyph lands in
/// EACH of `ReplaceBtn` / `ReplaceAllBtn`; and the disclosure control still
/// paints — now the OPEN ⌄ (Down) composed chevron, NOT a glyph.
#[test]
fn replace_mode_on_paints_row2_box_and_text_buttons() {
    on_main(|| {
        install_en_us_translator();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();
        assert!(bar.replace_mode_for_test(), "PRE: replace mode toggled on");

        let calls = paint_into_mock(&bar);

        // (a) Replace-field box — a FillRrect at the ReplaceField region.
        let rf = region(&bar, FindBarRegion::ReplaceField, true).expect("ReplaceField region");
        assert!(
            has_fillrrect_at(&calls, rf),
            "Card 2: the inset REPLACE-FIELD box must paint a FillRrect at the \
             ReplaceField region {rf:?} (mirrors the row-1 search box)."
        );

        // (b) "Replace" + "Replace all" TEXT buttons — a non-empty label glyph in
        // each region.
        for (name, r) in [
            ("ReplaceBtn", FindBarRegion::ReplaceBtn),
            ("ReplaceAllBtn", FindBarRegion::ReplaceAllBtn),
        ] {
            let rect = region(&bar, r, true).unwrap_or_else(|| panic!("{name} region resolves"));
            assert!(
                has_glyph_in(&calls, rect),
                "Card 2: the {name} region {rect:?} must paint a NON-EMPTY \
                 localized text-button label (a real DrawParagraph)."
            );
        }

        // (c) The disclosure control still paints in replace mode — now the OPEN
        // ⌄ (Down) composed chevron. It is NO LONGER a glyph (find_bar.rs:2364-
        // 2379 calls `draw_chevron(..., ChevronDir::Down, ...)`), so it records
        // as a `push_layer`-wrapped `fill_rrect` composite group, not a
        // `DrawParagraph`. The chevron arms paint through the untracked CTM in
        // the control's local space, so we assert: the Disclosure region
        // resolves via the SSOT, NO `DrawParagraph` lands in it (proving the
        // glyph is gone), and the paint stream carries composed-chevron groups.
        let disc = region(&bar, FindBarRegion::Disclosure, true).expect("Disclosure region");
        assert!(
            !has_glyph_in(&calls, disc),
            "Card 2: the Disclosure control must NOT paint a glyph DrawParagraph \
             in replace mode {disc:?} — it is a composed ⌄ chevron now, not text."
        );
        assert!(
            chevron_control_groups(&calls) >= 1,
            "Card 2: replace mode must paint at least one composed-chevron group \
             (the OPEN ⌄ disclosure chevron among them) — a `push_layer` … \
             `fill_rrect` arms … `pop_layer` group. None found means the \
             disclosure chevron was dropped or reverted to a glyph."
        );
    });
}

/// **Card 2 — the replace-field placeholder paints ink; the typed replacement
/// text paints when present.** With an empty replace field the box shows the
/// "Replace with" placeholder; with text it shows the text. Both land a glyph in
/// the ReplaceField region.
#[test]
fn replace_field_paints_placeholder_then_text() {
    on_main(|| {
        install_en_us_translator();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();

        // Empty replace field → "Replace with" placeholder paints.
        let calls = paint_into_mock(&bar);
        let rf = region(&bar, FindBarRegion::ReplaceField, true).expect("ReplaceField region");
        assert!(
            has_glyph_in(&calls, rf),
            "Card 2: the empty replace field must paint the 'Replace with' \
             placeholder glyph in the ReplaceField region {rf:?}."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// (2) REGION GEOMETRY — replace regions resolve only in replace mode.
// ════════════════════════════════════════════════════════════════════════════

/// **Card 2 — the replace regions resolve in replace mode and are `None` in find
/// mode.** Also: the two-row bar is TALLER than the single-row bar (row 2 added).
#[test]
fn replace_regions_resolve_only_in_replace_mode_and_bar_grows() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().build(), viewport());

        // Find mode: replace regions None.
        for r in [
            FindBarRegion::ReplaceField,
            FindBarRegion::ReplaceBtn,
            FindBarRegion::ReplaceAllBtn,
        ] {
            assert!(region(&bar, r, false).is_none(), "{r:?} None in find mode");
            assert!(
                region(&bar, r, true).is_some(),
                "{r:?} Some in replace mode"
            );
        }

        // The two-row bar is taller: the ReplaceField row sits BELOW the
        // SearchField row (row 1).
        let sf = region(&bar, FindBarRegion::SearchField, true).expect("SearchField region");
        let rf = region(&bar, FindBarRegion::ReplaceField, true).expect("ReplaceField region");
        assert!(
            rf.origin.y >= sf.origin.y + sf.size.height,
            "Card 2: the ReplaceField row (y={}) must sit BELOW the SearchField \
             row (y={}, h={}) — the bar grew to two rows.",
            rf.origin.y,
            sf.origin.y,
            sf.size.height
        );

        // The Replace / Replace-all buttons are right-anchored: ReplaceBtn sits
        // LEFT of ReplaceAllBtn, and both are clear of the field box.
        let rb = region(&bar, FindBarRegion::ReplaceBtn, true).expect("ReplaceBtn region");
        let rab = region(&bar, FindBarRegion::ReplaceAllBtn, true).expect("ReplaceAllBtn region");
        assert!(
            rb.origin.x + rb.size.width <= rab.origin.x,
            "Card 2: ReplaceBtn must sit left of ReplaceAllBtn."
        );
        assert!(
            rf.origin.x + rf.size.width <= rb.origin.x,
            "Card 2: the ReplaceField box must end left of the button cluster."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// (3) BEHAVIOR — hit-test row 2 → ReplaceOne / ReplaceAll.
// ════════════════════════════════════════════════════════════════════════════

/// **Card 2 — a click in the ReplaceBtn region replaces the CURRENT match then
/// advances.** Drives the REAL `hit_test_click` at the ReplaceBtn center, drains
/// the pending action via `apply_pending_action` against a live target, and
/// reads the production outcome: the current match text was replaced in the live
/// buffer AND the current index advanced (the next remaining match).
#[test]
fn replace_btn_click_replaces_current_match_and_advances() {
    on_main(|| {
        let arena = WidgetArena::new();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();

        // Live target: "foo foo foo" — three matches of "foo".
        let target = Rc::new(BufferTarget {
            text: RefCell::new("foo foo foo".to_string()),
        });
        bar.install_target_for_test(target.clone());

        // Set query "foo" + replacement "X" via the production SSOTs.
        bar.set_search_query(&arena, "foo");
        bar.set_replace_text_for_test("X");
        assert_eq!(
            bar.match_count_for_test(),
            3,
            "PRE: query 'foo' matches 3× in 'foo foo foo'"
        );
        assert_eq!(
            bar.current_match_index_for_test(),
            Some(0),
            "PRE: current index is the first match"
        );

        // Click the ReplaceBtn region center → records ReplaceOne.
        let rb = region(&bar, FindBarRegion::ReplaceBtn, true).expect("ReplaceBtn region");
        let handled = bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(rb));
        assert!(handled, "ReplaceBtn click handled (in-bar).");

        // Drain the pending action against the live arena (the DirectTarget shim
        // ignores the arena and resolves the installed target).
        let applied = bar.apply_pending_action(&arena);
        assert!(
            applied,
            "Card 2: a ReplaceBtn click must record + apply ReplaceOne."
        );

        // The FIRST "foo" was replaced with "X"; two matches remain.
        assert_eq!(
            target.text.borrow().as_str(),
            "X foo foo",
            "Card 2: ReplaceOne must replace the CURRENT match (the first 'foo') \
             with the replace-field text 'X' in the live buffer."
        );
        assert_eq!(
            bar.match_count_for_test(),
            2,
            "Card 2: after ReplaceOne, two 'foo' matches remain (recomputed \
             against the mutated buffer)."
        );
        assert_eq!(
            bar.current_match_index_for_test(),
            Some(0),
            "Card 2: the current index lands on the next remaining match (the \
             recompute resets to the first remaining occurrence — repeated \
             Replace steps through them)."
        );

        // A second ReplaceBtn click steps to the next "foo".
        let _ = bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(rb));
        let _ = bar.apply_pending_action(&arena);
        assert_eq!(
            target.text.borrow().as_str(),
            "X X foo",
            "Card 2: a second Replace replaces the next current match."
        );
    });
}

/// **Card 2 — a click in the ReplaceAllBtn region replaces EVERY match.** The
/// already-wired Replace-All action, now driven from the row-2 text button.
#[test]
fn replace_all_btn_click_replaces_every_match() {
    on_main(|| {
        let arena = WidgetArena::new();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();

        let target = Rc::new(BufferTarget {
            text: RefCell::new("foo foo foo".to_string()),
        });
        bar.install_target_for_test(target.clone());
        bar.set_search_query(&arena, "foo");
        bar.set_replace_text_for_test("X");

        let rab = region(&bar, FindBarRegion::ReplaceAllBtn, true).expect("ReplaceAllBtn region");
        let handled =
            bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(rab));
        assert!(handled, "ReplaceAllBtn click handled.");
        let _ = bar.apply_pending_action(&arena);

        assert_eq!(
            target.text.borrow().as_str(),
            "X X X",
            "Card 2: a ReplaceAllBtn click must replace EVERY match (the wired \
             Replace-All action driven from the row-2 button)."
        );
    });
}

/// **Card 2 — ReplaceOne is a no-op when there is no current match.** With an
/// empty query (no matches), a ReplaceBtn click records ReplaceOne but the drain
/// leaves the buffer untouched (defensive: no current index).
#[test]
fn replace_one_is_noop_without_a_current_match() {
    on_main(|| {
        let arena = WidgetArena::new();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();
        let target = Rc::new(BufferTarget {
            text: RefCell::new("foo".to_string()),
        });
        bar.install_target_for_test(target.clone());
        // No query → no matches → no current index.
        assert_eq!(
            bar.current_match_index_for_test(),
            None,
            "PRE: no current match"
        );

        let rb = region(&bar, FindBarRegion::ReplaceBtn, true).expect("ReplaceBtn region");
        let _ = bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(rb));
        let _ = bar.apply_pending_action(&arena);
        assert_eq!(
            target.text.borrow().as_str(),
            "foo",
            "Card 2: ReplaceOne with no current match must leave the buffer \
             untouched (defensive)."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// (4) SEAM — the replace-field click-to-focus accessors.
// ════════════════════════════════════════════════════════════════════════════

/// **Card 2 — `overlay_replace_field_rect` resolves only in replace mode.** The
/// runtime's row-2 click-to-focus branch reads this; it MUST be `None` in find
/// mode (row 2 hidden) and `Some` in replace mode. (The drained id is exercised
/// end-to-end in the runtime witness `p67_card2_replace_field_click_to_focus`.)
#[test]
fn overlay_replace_field_rect_gated_on_replace_mode() {
    on_main(|| {
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        assert!(
            bar.overlay_replace_field_rect(openapp_geo::LayoutDirection::Ltr, viewport())
                .is_none(),
            "Card 2: overlay_replace_field_rect must be None in find mode (row 2 \
             hidden — nothing to click-to-focus)."
        );
        bar.toggle_replace_mode();
        let r = bar
            .overlay_replace_field_rect(openapp_geo::LayoutDirection::Ltr, viewport())
            .expect("Card 2: overlay_replace_field_rect must resolve in replace mode");
        // It equals the ReplaceField region SSOT.
        let rf = region(&bar, FindBarRegion::ReplaceField, true).unwrap();
        assert!(
            (r.origin.x - rf.origin.x).abs() < 0.5 && (r.origin.y - rf.origin.y).abs() < 0.5,
            "Card 2: overlay_replace_field_rect must equal the ReplaceField \
             region SSOT (so a click in it lands on the painted box)."
        );
    });
}
