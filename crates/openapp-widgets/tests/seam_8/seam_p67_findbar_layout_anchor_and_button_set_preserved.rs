//! **Phase 6.7 Card 1 — MIGRATED: the find-bar keeps its top-right anchor
//! across the find-mode REDESIGN, AND ships the NEW find-mode control set while
//! the OLD five-plate button set is GONE.**
//!
//! ## What changed (Card-1 migration)
//!
//! This seam PREVIOUSLY pinned the FIVE 24px plate-buttons (Prev / Next /
//! Replace / Replace-All / Close — five `FillRrect` plates + five label
//! `DrawParagraph`s at `compute_button_rect(0..5)`). Card 1's find-mode redesign
//! REPLACES those plates with the macOS find-bar idiom: a far-left **disclosure
//! chevron**, the inset **search-field box** (kept), the dim **match counter**,
//! two **borderless nav chevrons** (^ prev / v next), and a borderless **×
//! close**. NO plates, NO Prev/Next/Replace/Replace-All/Close text-button labels
//! in find mode.
//!
//! **phase6.7 UI-polish + phase7.2-glass update**: the Disclosure / NavPrev /
//! NavNext controls are NO LONGER glyphs. They are COMPOSED chevrons
//! (`find_bar::draw_chevron`); the Close is the icon set's close mark, an image
//! (w5-146 retired the composed `draw_cross`). Each chevron brackets its two
//! rounded-rect arms in one `push_layer(alpha)` … `pop_layer` group painted through an untracked CTM, so a control records as a
//! `push_layer`-wrapped `fill_rrect` GROUP, NOT a `DrawParagraph`. In find mode
//! the only `push_layer` groups are these three chevrons, so exactly three
//! composite groups == all three chevrons painted; the Close is one image in
//! its region.
//!
//! The seam is now REWRITTEN to assert the NEW control set (read from the
//! production geometry SSOT [`Runtime::find_bar_region_rect_for_test`] /
//! `FindBarOverlay::region_rect_for_test`, NOT a mirror of the layout constants)
//! AND that the OLD 5-plate set is GONE — while KEEPING the original top-right
//! anchor assertion.
//!
//! # What it asserts (band-aid-immune, AP#15)
//!
//! Driven through the REAL Cmd+F dispatcher + `Runtime::paint` overlay pass into
//! a `MockPainter`:
//!
//!   (a) ANCHOR — the backdrop pill fill op's rect equals
//!       `compute_bar_rect(viewport)`: its RIGHT edge == `viewport.right -
//!       MARGIN` and its TOP == `viewport.top + MARGIN` (KEPT verbatim).
//!   (b) NEW CONTROL SET — EACH of the Disclosure / NavPrev / NavNext / Close
//!       regions resolves (read from `region_rect_for_test`), and the paint
//!       stream carries exactly THREE composed-chevron control groups
//!       (`push_layer` … `fill_rrect` arms … `pop_layer`) — one per chevron —
//!       and ONE icon image in the Close region (w5-146); the
//!       SearchField region paints a `FillRrect`; the Counter region resolves.
//!   (c) OLD SET GONE — there are NOT five 24×24 radius-4 `FillRrect` plates at
//!       the legacy `compute_button_rect(0..5)` slots (the redesign removed
//!       them).
//!
//! An en-US translator is installed (like the sibling
//! `find_bar_live_target_search.rs`) so the placeholder / counter `tr!` keys
//! resolve; the glyph controls do NOT depend on the catalog.
//!
//! # MUTATION THAT FLIPS THIS RED (AP#18)
//!
//!   * Re-anchor the bar (center / top-LEFT) ⇒ the backdrop rect no longer
//!     matches `compute_bar_rect(viewport)` ⇒ (a) FAILS.
//!   * Drop a find-mode control ⇒ fewer than three composite chevron groups (or no close image) ⇒
//!     (b) FAILS.
//!   * Re-add the 5-plate set (the Card-1 paint revert) ⇒ five 24×24 plates
//!     return + the chevron groups vanish ⇒ (c) FAILS (and (b)'s group count
//!     drops).
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//!
//! This seam lands un-`#[ignore]`'d and GREEN through the rest of Phase 6.7.
//!
//! Registry: see `docs/build/phase6.7-findbar/INDEX.md` (Card 1).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Layout constants — mirror `find_bar.rs` ONLY for the anchor + the
//    legacy-plate ABSENCE check (a negative assertion). ────────────────
// BAR_WIDTH 360→400 (find_bar.rs:834, phase6.7 round 6); BAR_HEIGHT 32→36
// (find_bar.rs:839); MARGIN 12 (find_bar.rs:1019).
const BAR_WIDTH: f32 = 400.0;
const BAR_HEIGHT: f32 = 36.0;
const MARGIN: f32 = 12.0;

/// Install both registry factories once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Construct a fresh per-window [`Runtime`] with one [`TextField`] root,
/// laid out in an 800x600 viewport. Installs an en-US translator over this
/// crate's i18n catalog so the placeholder / counter `tr!` keys resolve.
fn make_runtime(window_id: WindowId) -> (Runtime, Size) {
    install_defaults();
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    let viewport = Size {
        width: 800.0,
        height: 600.0,
    };
    runtime.layout(viewport);
    (runtime, viewport)
}

/// Replicate `find_bar.rs::compute_bar_rect` (find mode): top-right anchor.
fn compute_bar_rect(viewport: Size) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(viewport.width - BAR_WIDTH - MARGIN, MARGIN),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// Are two rects equal within a small float tolerance?
fn rects_match(a: Rect, b: Rect) -> bool {
    const EPS: f32 = 0.01;
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

// The FindBar fixture has no ancestor transform/scroll: compare the native
// hit region independently against raw committed paint with the same epsilon.
fn native_region_matches_paint(a: Rect, b: openapp_geo::Rect) -> bool {
    const EPS: f32 = 0.01;
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

/// Count the COMPOSED-CHEVRON control groups in the op-stream: each
/// `find_bar::draw_chevron` brackets its two rounded-rect arms in exactly one
/// `push_layer(alpha)` … `pop_layer` group whose body contains ≥1 `FillRrect`
/// arm. In FIND mode the only `push_layer` groups are the three chevron
/// controls (Disclosure / NavPrev / NavNext); the Close is the icon set's
/// close mark, an image (w5-146). The chevron
/// arms record in the control's LOCAL space through the untracked CTM, so a
/// control can NOT be tied to a region by position — the composite group is the
/// observable.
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

/// Card-1 seam: surface the bar via the real Cmd+F path, paint through the
/// production overlay pass, and assert (a) the top-right anchor (KEPT) + (b) the
/// NEW find-mode control set (via the region SSOT) + (c) the OLD 5-plate set is
/// GONE.
#[test]
fn findbar_keeps_top_right_anchor_and_new_findmode_control_set() {
    on_main(|| {
        let (mut runtime, viewport) = make_runtime(wid(672));

        // Surface the bar via the canonical Cmd+F production path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: Cmd+F must surface the find bar (production surfacing path)."
        );

        // Drive the production overlay paint pass into the spy painter.
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let images = std::mem::take(&mut painter.image_rects);
        let calls = painter.calls;
        let bar_rect = compute_bar_rect(viewport);

        // ── (a) ANCHOR ───────────────────────────────────────────────
        // Contract (card `single-channel-roles`): the backdrop is the glass
        // material whenever the theme's `surface` role is opaque, and the
        // painter degrades it to opaque frost on a non-split target — so the
        // anchored backdrop is the `GlassRrect` at the bar rect (or the solid
        // alpha-0-token floor fill).
        let backdrop = calls.iter().find(|c| match c {
            PaintCall::Material { rect, .. } => rects_match(*rect, bar_rect),
            _ => {
                c.rect().is_some_and(|r| rects_match(r, bar_rect))
                    && c.fill_paint().and_then(paint_solid_color).is_some()
            }
        });
        assert!(
            backdrop.is_some(),
            "Card 1 ANCHOR: the find-bar overlay paint must record its backdrop \
             (the glass op, or the solid floor fill) at compute_bar_rect(viewport) \
             = {bar_rect:?} (top-right anchor preserved through the find-mode \
             redesign)."
        );
        let expected_right = viewport.width - MARGIN;
        let actual_right = bar_rect.origin.x + bar_rect.size.width;
        assert!(
            (actual_right - expected_right).abs() <= 0.01,
            "Card 1 ANCHOR: bar right edge must be viewport.right - MARGIN \
             ({expected_right}); got {actual_right}."
        );
        assert!(
            (bar_rect.origin.y - MARGIN).abs() <= 0.01,
            "Card 1 ANCHOR: bar top must be viewport.top + MARGIN ({MARGIN}); \
             got {}",
            bar_rect.origin.y
        );

        // ── (b) NEW CONTROL SET — read from the production region SSOT ─
        // The SearchField box (a FillRrect at the SearchField region).
        let sf = runtime
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
            .expect("SearchField region resolves on the surfaced bar");
        let sf_box = calls.iter().any(|c| match c {
            PaintCall::FillRrect { rect, .. } => native_region_matches_paint(*rect, sf),
            _ => false,
        });
        assert!(
            sf_box,
            "Card 1 CONTROL SET: the inset SEARCH-FIELD box must paint a \
             FillRrect at the SearchField region {sf:?}."
        );

        // Each NEW borderless control region resolves via the SSOT.
        for (name, region) in [
            ("Disclosure", FindBarRegion::Disclosure),
            ("NavPrev", FindBarRegion::NavPrev),
            ("NavNext", FindBarRegion::NavNext),
            ("Close", FindBarRegion::Close),
        ] {
            assert!(
                runtime
                    .find_bar_region_rect_for_test(region, false)
                    .is_some(),
                "Card 1 CONTROL SET: the {name} region must resolve via the \
                 region SSOT."
            );
        }
        // The paint stream carries exactly THREE composed-chevron control
        // groups (Disclosure ›/⌄ + NavPrev ^ + NavNext v) — composed shapes
        // recorded as `push_layer`-wrapped `fill_rrect` arms through the
        // untracked CTM, NOT `DrawParagraph` glyphs — and the Close × is the
        // icon set's close mark: ONE icon image inside the Close region.
        let groups = chevron_control_groups(&calls);
        assert_eq!(
            groups, 3,
            "Card 1 CONTROL SET: find mode must paint exactly THREE composed-\
             chevron control groups (Disclosure + NavPrev + NavNext); found \
             {groups}. Fewer means a control was dropped or reverted to the \
             5-plate/glyph set; more means a composed close cross is back."
        );
        let close = runtime
            .find_bar_region_rect_for_test(FindBarRegion::Close, false)
            .expect("Close region resolves on the surfaced bar");
        let close_images = images
            .iter()
            .filter(|r| {
                let (cx, cy) = (
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                );
                cx >= close.origin.x
                    && cx <= close.origin.x + close.size.width
                    && cy >= close.origin.y
                    && cy <= close.origin.y + close.size.height
            })
            .count();
        assert_eq!(
            close_images, 1,
            "Card 1 CONTROL SET: the Close region {close:?} must hold the icon \
             set's close mark (ONE icon image, w5-146); found {close_images}."
        );
        assert!(
            runtime
                .find_bar_region_rect_for_test(FindBarRegion::Counter, false)
                .is_some(),
            "Card 1 CONTROL SET: the Counter region must resolve."
        );

        // ── (c) OLD 5-PLATE SET IS GONE ──────────────────────────────
        // Count FillRrect ops that look like a legacy plate: radius ~4.0 AND a
        // 24×24 square (the old `compute_button_rect` size). The kept SearchField
        // box has radius 14.0 + is wide; the backdrop pill has radius 10.0 + is
        // 400-wide — neither is miscounted. (The composed chevron arms are tiny
        // rounded rects with radius ~1-2, also excluded.)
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
            "Card 1 OLD SET GONE: the five 24×24 radius-4 plate buttons must be \
             GONE in find mode; found {legacy_plates}. The redesign paints \
             borderless glyphs, not plates."
        );
    });
}

/// Compilation witness — pin the public symbols this file depends on.
#[allow(dead_code)]
fn _import_witness() {
    let _: fn(u64) -> WindowId = wid;
    let _: WidgetId = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let _ = FindBarRegion::Disclosure;
}
