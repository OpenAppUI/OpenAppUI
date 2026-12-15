//! **Phase 6.7 Card 1 — FIND-MODE REDESIGN witnesses (find mode only).**
//!
//! The find bar's default single row is rebuilt from the FIVE equal ~24px
//! square plate-buttons (Prev / Next / Replace / Replace-All / Close, whose
//! text labels did not fit the squares and read as mush) into the macOS
//! find-bar idiom: a far-left **disclosure chevron** (▶ closed), the inset
//! **search-field box** (kept), the dim **match counter**, two **borderless nav
//! chevrons** (‹ prev / › next), and a borderless **× close**. NO plates, NO
//! Prev/Next/Replace/Replace-All/Close text-button labels in find mode.
//!
//! These witnesses are **band-aid-immune (AP#15)**: every control's geometry is
//! read from the production SSOT [`FindBarOverlay::region_rect_for_test`]
//! (`compute_region_rect`), never from a mirror of the crate-private layout
//! constants. The paint witnesses observe the REAL recorded paint ops
//! (`MockPainter`) — a glyph control is a `DrawParagraph` whose origin sits in
//! its region rect AND whose intrinsic size is NON-EMPTY (a real shaped glyph,
//! not `LaidOutParagraph::new_empty()`); the search-field box is a `FillRrect`
//! whose rect equals the `SearchField` region. The behavioral witnesses drive
//! the REAL [`FindBarOverlay::hit_test_click`] through the region SSOT and read
//! the production outcome (`replace_mode_for_test`, the recorded pending
//! action via `apply_pending_action`, `wants_dismiss`).
//!
//! **phase6.7 UI-polish + phase7.2-glass update**: the Disclosure / NavPrev /
//! NavNext controls are NO LONGER glyphs. They are COMPOSED chevrons
//! (`find_bar::draw_chevron`); the Close is the icon set's close mark, an
//! image (w5-146 retired the composed `draw_cross`). Each chevron
//! wraps its two rounded-rect arms in one `push_layer(alpha)` … `pop_layer`
//! group, painting the arms with `save`/`translate`/`rotate`/`fill_rrect`. Per
//! the source comment (find_bar.rs:863-864) these `translate`/`rotate`/
//! `fill_rrect` ops record as `MockPainter::Other`/`FillRrect` in the CONTROL's
//! LOCAL space (the CTM is not tracked by the mock), NEVER as `DrawParagraph`.
//! So a control's identity in the op-stream is its `push_layer`-wrapped
//! composite GROUP, not a positioned paragraph. In find mode the ONLY
//! `push_layer` groups are these three chevrons (the magnifier and the close
//! are icon images; the backdrop is one `fill_rrect`/`glass_rrect`), so
//! exactly three composite groups == all three chevrons painted.
//!
//! MockPainter facts (verified against `openapp-paint/src/test_support/mock.rs`):
//!   * `fill_rrect` → `PaintCall::FillRrect { rect, radius, paint }`.
//!   * `push_layer` / `pop_layer` → `PaintCall::PushLayer { opacity }` / `PopLayer`.
//!   * `draw_paragraph` → `PaintCall::DrawParagraph { origin, intrinsic_size }`
//!     (only the query placeholder + counter in find mode — NOT the controls).
//!   * `fill_circle` / `translate` / `rotate` / `fill_path` → `PaintCall::Other`
//!     (NO position) — so the (optional, decorative) magnifier is unwitnessed.
//!
//! ## THE MUTATION THAT FLIPS THESE RED (AP#18 revert-replay)
//!
//! Reverting Card 1's find-mode paint hunk back to the old 5-plate + 5-label
//! loop re-paints five `FillRrect` plates at `compute_button_rect(0..5)` and
//! drops the disclosure / nav / × glyphs → the find-mode-control assertions
//! (a glyph in each of Disclosure / NavPrev / NavNext / Close) fail AND the
//! "5-plate set is GONE" assertion fails. Reverting the `hit_test_click` rewire
//! re-RED's the behavioral arms (disclosure-click no longer toggles replace
//! mode, etc.). See the orchestrator's AP#18 confirmation.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md` (Card 1).

#![forbid(unsafe_code)]

use crate::findbar_fixture;
use findbar_fixture::FindBarFixture;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_widget::{FindBarOverlay, FindBarRegion, WidgetArena};
use openapp_widgets::find_bar;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A generous viewport so the 400×36 top-right-anchored bar sits well away from
/// the origin (and inside the surface).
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

/// Build a bare find bar with an en-US translator installed so the placeholder /
/// counter `tr!` keys resolve (the counter region needs a non-empty string to
/// paint ink — but the glyph controls do NOT depend on the catalog).
fn install_en_us_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Drive the production `Renderable::paint` of `bar` into a `MockPainter`
/// and return the recorded op-stream (the genuine paint path the runtime
/// overlay pass drives).
fn paint_into_mock(bar: &FindBarFixture) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    bar.paint(&mut painter, &openapp_style::Theme::light());
    painter.calls
}

/// The icon images the production paint of `bar` draws inside `region`
/// (by image centre) — the icon set's glyphs record as `draw_image` dest rects.
fn images_in(bar: &FindBarFixture, region: Rect) -> usize {
    let mut painter = MockPainter::new();
    bar.paint(&mut painter, &openapp_style::Theme::light());
    painter
        .image_rects
        .iter()
        .filter(|r| {
            point_in(
                Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                ),
                region,
            )
        })
        .count()
}

/// `region_rect_for_test` against the bar's CURRENT mode (find mode unless the
/// test toggled replace mode). `replace_mode = false` for the find-mode row-1
/// regions Card 1 paints.
fn region(bar: &FindBarFixture, r: FindBarRegion) -> Option<Rect> {
    bar.region_rect_for_test(openapp_geo::LayoutDirection::Ltr, viewport(), r, false)
}

/// Is `p` inside `r` (half-open on the far edges, matching the production
/// `rect_contains`)? Used to assert a glyph origin falls in its region.
fn point_in(p: Point, r: Rect) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

/// Center of a region rect (the click point the behavioral arms drive).
fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Is there a NON-EMPTY `DrawParagraph` (a real shaped glyph, non-zero
/// intrinsic size) whose origin lands inside `region`? (Still used by the
/// counter-glyph witness — the counter IS a real `draw_paragraph`.)
fn has_glyph_in(calls: &[PaintCall], region: Rect) -> bool {
    calls.iter().any(|c| match c {
        PaintCall::DrawParagraph {
            origin,
            intrinsic_size,
        } => point_in(*origin, region) && intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0,
        _ => false,
    })
}

/// Count the COMPOSED-CHEVRON control groups in the op-stream: each
/// `find_bar::draw_chevron` brackets its two rounded-rect arms in exactly one
/// `push_layer(alpha)` … `pop_layer` group whose body contains ≥1 `FillRrect`
/// arm. In FIND mode the only `push_layer` groups are the three chevrons
/// (Disclosure / NavPrev / NavNext) — the close is the icon set's close mark
/// (an image, w5-146), the magnifier an icon image too, and the
/// backdrop is a single `fill_rrect`/`glass_rrect`. So this count == the number
/// of composed chevron controls painted. (The chevron arms record in the
/// control's LOCAL space through the untracked CTM, so they can NOT be matched
/// to a region rect by position — the composite group IS the observable.)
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

// ── (1) FIND-MODE CONTROL SET via the region SSOT + the OLD set is GONE ──────

/// **Card 1 — the find-mode redesign paints the NEW glyph control set, and the
/// OLD five-plate set is GONE.**
///
/// Driven through the production `Renderable::paint` into a `MockPainter`:
///   (a) the SearchField region paints a `FillRrect` (the kept inset box);
///   (b) EACH of Disclosure / NavPrev / NavNext / Close resolves via the region
///       SSOT, and the paint stream contains exactly THREE composed-chevron
///       control groups (`push_layer` … `fill_rrect` arms … `pop_layer`) — one
///       per chevron — and ONE icon image in the Close region (w5-146). The
///       chevrons are composed shapes, NOT
///       `DrawParagraph` glyphs (find_bar.rs:863-966), and the CTM the arms
///       paint through is untracked by the mock, so the control's identity in
///       the stream is its composite group, not a positioned paragraph.
///   (c) the counter region is present (its rect resolves) — the counter glyph
///       itself only paints with a query, asserted separately below;
///   (d) the OLD 5-plate set is GONE: there are NOT five `FillRrect` plates at
///       `compute_button_rect(bar, 0..5)` (the redesign removed them).
///
/// AP#18: reverting to the 5-plate/5-label loop re-paints the five plates and
/// drops the chevron groups → (b) (three composite groups) + (d) fail.
#[test]
fn findmode_paints_glyph_controls_and_old_plate_set_is_gone() {
    on_main(|| {
        install_en_us_translator();
        let bar = FindBarFixture::new(find_bar().build(), viewport());
        let calls = paint_into_mock(&bar);

        // (a) SearchField box — a FillRrect at the SearchField region.
        let sf = region(&bar, FindBarRegion::SearchField).expect("SearchField region resolves");
        let sf_box = calls.iter().any(|c| match c {
            PaintCall::FillRrect { rect, .. } => {
                (rect.origin.x - sf.origin.x).abs() < 0.5
                    && (rect.origin.y - sf.origin.y).abs() < 0.5
                    && (rect.size.width - sf.size.width).abs() < 0.5
                    && (rect.size.height - sf.size.height).abs() < 0.5
            }
            _ => false,
        });
        assert!(
            sf_box,
            "Card 1: the inset SEARCH-FIELD box must paint a FillRrect at the \
             SearchField region {sf:?} (kept from the FB6 box)."
        );

        // (b) Each NEW borderless control region resolves via the SSOT, and the
        // paint stream carries the three chevrons as composed groups
        // (Disclosure ›/⌄, NavPrev ^, NavNext v) and the Close × as the icon
        // set's close mark. The chevrons are composed shapes (draw_chevron)
        // recorded as `push_layer`-wrapped `fill_rrect`
        // arms, NOT `DrawParagraph` glyphs, and the CTM the arms paint through
        // is not tracked by the mock — so we assert the composite GROUP count,
        // not a per-region positioned paragraph.
        for (name, r) in [
            ("Disclosure", FindBarRegion::Disclosure),
            ("NavPrev", FindBarRegion::NavPrev),
            ("NavNext", FindBarRegion::NavNext),
            ("Close", FindBarRegion::Close),
        ] {
            assert!(
                region(&bar, r).is_some(),
                "Card 1: the {name} region must resolve via the region SSOT in \
                 find mode."
            );
        }
        // The Close × is the icon set's close mark — ONE icon image inside
        // the Close region — and the three chevrons are composed groups.
        let groups = chevron_control_groups(&calls);
        assert_eq!(
            groups, 3,
            "Card 1: find mode must paint exactly THREE composed-chevron \
             control groups (Disclosure ›/⌄ + NavPrev ^ + NavNext v), each a \
             `push_layer` … `fill_rrect` arms … `pop_layer` group; found \
             {groups}. Fewer means a control was dropped or reverted to the \
             5-plate/glyph set; more means a composed close cross is back."
        );
        let close = region(&bar, FindBarRegion::Close).expect("Close region resolves");
        let close_images = images_in(&bar, close);
        assert_eq!(
            close_images, 1,
            "Card 1: the Close region {close:?} must hold the icon set's close \
             mark (ONE icon image, w5-146); found {close_images}."
        );

        // (c) The Counter region resolves (the counter band exists). The counter
        // GLYPH paints only with a query (asserted in the dedicated test below).
        assert!(
            region(&bar, FindBarRegion::Counter).is_some(),
            "Card 1: the Counter region must resolve in find mode."
        );

        // (d) The OLD five-plate set is GONE: there are NOT five FillRrect plates
        // at the legacy `compute_button_rect(bar, 0..5)` slots. We mirror the
        // legacy slot rects ONLY to PROVE THEIR ABSENCE — the redesign no longer
        // paints them. (Mirroring is acceptable here because the assertion is a
        // negative: if production were to RE-ADD plates, even a drifted mirror
        // would still catch ≥1 of them via the count.)
        // Reconstruct the bar rect from a known region: NavPrev == legacy
        // button slot 0, so bar.right = navprev.right + BAR_PAD; bar.top =
        // navprev.top - (BAR_HEIGHT - BUTTON_WIDTH)/2. We instead recompute
        // the legacy slots directly from the bar geometry below.
        let bar_rect = region(&bar, FindBarRegion::NavPrev);
        let _ = bar_rect;
        // Count FillRrect ops that look like a legacy plate: radius ~4.0 AND a
        // 24×24 square (the old `compute_button_rect` size). The kept SearchField
        // box has radius 6.0 and is wide, so it is not miscounted; the backdrop
        // pill has radius 8.0 and is 360-wide.
        let legacy_plates = calls
            .iter()
            .filter(|c| match c {
                PaintCall::FillRrect { radius, rect, .. } => {
                    (*radius - 4.0).abs() < 0.01
                        && (rect.size.width - 24.0).abs() < 0.01
                        && (rect.size.height - 24.0).abs() < 0.01
                }
                _ => false,
            })
            .count();
        assert_eq!(
            legacy_plates, 0,
            "Card 1: the OLD 5-plate button set (24×24 FillRrect, radius 4) must \
             be GONE in find mode; found {legacy_plates} legacy plate(s). The \
             redesign paints borderless glyphs, not plates."
        );

        // Belt-and-suspenders: NO `find-bar-prev/next/replace/replace-all/close`
        // TEXT-BUTTON labels paint at the right cluster. The legacy 5-label loop
        // drew a paragraph at EACH of the five 24px slots; the redesign paints
        // the nav ^/v and close × as COMPOSED chevrons/cross (no paragraphs at
        // all), so ZERO label paragraphs land in the cluster band. (Disclosure
        // is far-left, outside this band; the query/counter paragraphs sit in
        // the search-field region to the LEFT of the cluster.)
        let np = region(&bar, FindBarRegion::NavPrev).unwrap();
        let close = region(&bar, FindBarRegion::Close).unwrap();
        let cluster_band = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(np.origin.x, np.origin.y),
            size: Size {
                width: close.origin.x + close.size.width - np.origin.x,
                height: np.size.height,
            },
        };
        let paras_in_cluster = calls
            .iter()
            .filter(|c| {
                c.paragraph_origin()
                    .is_some_and(|o| point_in(o, cluster_band))
            })
            .count();
        assert_eq!(
            paras_in_cluster, 0,
            "Card 1: find mode must paint NO button-label paragraphs in the \
             right cluster (the old Prev/Next/Replace/ReplaceAll/Close label \
             loop is deleted). Found {paras_in_cluster}; the redesign paints the \
             nav ^/v + close × as composed chevrons/cross, not text glyphs."
        );
    });
}

/// **Card 1 — the match counter glyph paints when there are matches.** The
/// counter region carries the dim "N of M" string; with a snapshot installed it
/// paints ink in the Counter region.
#[test]
fn findmode_counter_glyph_paints_with_matches() {
    on_main(|| {
        install_en_us_translator();
        let bar = FindBarFixture::new(find_bar().query("o").build(), viewport());
        bar.install_match_snapshot_for_test(vec![0..1, 4..5]); // "1 of 2"
        let calls = paint_into_mock(&bar);
        let counter = region(&bar, FindBarRegion::Counter).expect("Counter region resolves");
        assert!(
            has_glyph_in(&calls, counter),
            "Card 1: with matches installed the Counter region {counter:?} must \
             paint a NON-EMPTY counter glyph ('1 of 2')."
        );
    });
}

// ── (2) BEHAVIORAL — hit-test through the region SSOT ────────────────────────

/// **Card 1 — a click in the Disclosure region flips replace mode.** Drives the
/// REAL `hit_test_click` with the Disclosure region's center; reads the
/// production `replace_mode_for_test()` (row 2 is not painted until Card 2, but
/// the toggle MUST fire).
#[test]
fn disclosure_click_toggles_replace_mode() {
    on_main(|| {
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        assert!(
            !bar.replace_mode_for_test(),
            "PRE: a fresh bar starts in find mode (replace_mode == false)."
        );
        let disc = region(&bar, FindBarRegion::Disclosure).expect("Disclosure region resolves");
        let handled =
            bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(disc));
        assert!(handled, "Disclosure click must be handled (in-bar).");
        assert!(
            bar.replace_mode_for_test(),
            "Card 1: a click in the Disclosure region must toggle replace mode \
             ON via hit_test_click → toggle_replace_mode()."
        );
        // A second click toggles it back OFF (the disclosure rect tracks the
        // bar's current mode via region_rect_for_test).
        let disc2 = bar
            .region_rect_for_test(
                openapp_geo::LayoutDirection::Ltr,
                viewport(),
                FindBarRegion::Disclosure,
                true,
            )
            .expect("Disclosure region resolves in replace mode");
        let _ = bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(disc2));
        assert!(
            !bar.replace_mode_for_test(),
            "Card 1: a second Disclosure click must toggle replace mode back OFF."
        );
    });
}

/// **Card 1 — a click in NavPrev records `Previous`; NavNext records `Next`.**
/// Drives the REAL `hit_test_click`, then drains the recorded pending action via
/// `apply_pending_action` against a 2-match snapshot and reads the resulting
/// match index (Previous from index 0 wraps to the last match; Next advances).
#[test]
fn nav_clicks_record_previous_and_next() {
    on_main(|| {
        // NavNext → Next: from index 0 of 2 matches advances to index 1.
        {
            let mut bar = FindBarFixture::new(find_bar().build(), viewport());
            bar.install_match_snapshot_for_test(vec![0..1, 4..5]);
            assert_eq!(bar.current_match_index_for_test(), Some(0), "PRE: index 0");
            let next = region(&bar, FindBarRegion::NavNext).expect("NavNext region");
            let handled =
                bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(next));
            assert!(handled, "NavNext click handled.");
            // Drain the pending action (apply against an empty arena — the
            // DirectTarget-free snapshot path advances the index without a live
            // target; the snapshot already seeded matches/index).
            let _ = bar.apply_pending_action(&WidgetArena::new());
            assert_eq!(
                bar.current_match_index_for_test(),
                Some(1),
                "Card 1: a NavNext click must record PendingFindAction::Next, \
                 which apply_pending_action drains to find_next (0 → 1)."
            );
        }
        // NavPrev → Previous: from index 0 of 2 matches wraps to index 1.
        {
            let mut bar = FindBarFixture::new(find_bar().build(), viewport());
            bar.install_match_snapshot_for_test(vec![0..1, 4..5]);
            assert_eq!(bar.current_match_index_for_test(), Some(0), "PRE: index 0");
            let prev = region(&bar, FindBarRegion::NavPrev).expect("NavPrev region");
            let handled =
                bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(prev));
            assert!(handled, "NavPrev click handled.");
            let _ = bar.apply_pending_action(&WidgetArena::new());
            assert_eq!(
                bar.current_match_index_for_test(),
                Some(1),
                "Card 1: a NavPrev click must record PendingFindAction::Previous, \
                 which apply_pending_action drains to find_previous (0 wraps → 1)."
            );
        }
    });
}

/// **Card 1 — a click in the Close region sets `wants_dismiss`.** Drives the
/// REAL `hit_test_click`; reads the production one-shot `wants_dismiss()`.
#[test]
fn close_click_sets_wants_dismiss() {
    on_main(|| {
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        let close = region(&bar, FindBarRegion::Close).expect("Close region resolves");
        let handled =
            bar.hit_test_click(openapp_geo::LayoutDirection::Ltr, viewport(), center(close));
        assert!(handled, "Close click must be handled (in-bar).");
        assert!(
            bar.wants_dismiss(),
            "Card 1: a click in the Close region must set the dismiss request \
             (the runtime polls wants_dismiss and routes through dismiss_find_bar)."
        );
        // One-shot: a second poll reads false.
        assert!(
            !bar.wants_dismiss(),
            "wants_dismiss is one-shot (replace-with-false on read)."
        );
    });
}

/// **Card 1 — the replace-only regions return `None` in find mode.** The card's
/// scope keeps `ReplaceField` / `ReplaceBtn` / `ReplaceAllBtn` unrendered until
/// Card 2; their region rects MUST be `None` while the bar is in find mode.
#[test]
fn replace_only_regions_are_none_in_find_mode() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().build(), viewport());
        for r in [
            FindBarRegion::ReplaceField,
            FindBarRegion::ReplaceBtn,
            FindBarRegion::ReplaceAllBtn,
        ] {
            assert!(
                bar.region_rect_for_test(openapp_geo::LayoutDirection::Ltr, viewport(), r, false)
                    .is_none(),
                "Card 1: replace-only region {r:?} must be None in find mode \
                 (Card 2 wires row 2)."
            );
        }
        // Disclosure / SearchField / Counter / NavPrev / NavNext / Close all
        // resolve (find-mode controls are present).
        for r in [
            FindBarRegion::Disclosure,
            FindBarRegion::SearchField,
            FindBarRegion::Counter,
            FindBarRegion::NavPrev,
            FindBarRegion::NavNext,
            FindBarRegion::Close,
        ] {
            assert!(
                bar.region_rect_for_test(openapp_geo::LayoutDirection::Ltr, viewport(), r, false)
                    .is_some(),
                "Card 1: find-mode region {r:?} must resolve."
            );
        }
    });
}
