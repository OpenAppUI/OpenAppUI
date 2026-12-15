//! INTENTIONAL RED — Phase 4.15 (taffy migration): a width-filling
//! `ChipGroup` in a main-axis-shrunk `Row` re-wraps (at PAINT time) to MORE
//! chip rows than its frozen reserved height holds, so the extra row(s) of
//! chips spill BELOW the group's committed rect and over-print whatever sits
//! beneath the Row.
//!
//! EXPECTED TO FAIL until Phase 4.15 P4.15.13 (driver swap), with the
//! ChipGroup width→Size measure context authored in P4.15.6 (text
//! measure contexts + measure-side shaping memo + ChipGroup).
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! sizing-ssot-32: the mounting `row()` carries an EXPLICIT
//! `.align(AlignItems::Start)` opt-out so the S3 bare-row Stretch default does
//! not inflate the ChipGroup leaf's cross (height) extent to the full viewport
//! (600px) — a cross-axis anchor that leaves the width-resolved wrap-height
//! reservation contract this witness governs entirely untouched (not a weaken;
//! it only neutralises the S3 flip's orthogonal cross-stretch side-effect).
//!
//! THE GAP (why this is RED):
//!
//!   1. `chip/group.rs:231-255` — `ChipGroup::layout` freezes its wrap height
//!      at the PRE-MEASURE width: it probes `compute_layout` at
//!      `max_w = c.max.width` (the Row content-box max) and returns
//!      `c.constrain(Size { width: max_w, height })`. Returning
//!      `width == c.max.width` makes the leaf FILL the parent main axis.
//!   2. `layout_ctx.rs:515-526` — the GROW-FILL discriminator in
//!      `compute_flex_inner` flips any `flex_grow == 0.0` leaf whose
//!      pre-measured main extent reaches the parent content-box main max to
//!      `flex_shrink = 1.0`. The width-filling ChipGroup trips it, so with a
//!      fixed-width sibling overfilling the Row, taffy shrinks the GROUP's
//!      width while its cross-axis height stays frozen at the pre-measure
//!      wrap height (`Length(intrinsic.height)`, layout_ctx.rs:90-94).
//!   3. `chip/group.rs:271` + `:204-208` — `ChipGroup::paint` re-runs
//!      `compute_layout(bounds, ..)` at the RESOLVED (shrunk) bounds; the
//!      wrap loop (`cursor_x + w > max_x` → new row) emits MORE rows at the
//!      narrower width, and `chip.paint_at` stamps each chip at its
//!      re-wrapped rect — rows beyond the committed bottom included.
//!      `paint_subtree` enforces NO per-widget clip (see the
//!      `redx_p413_row-shrink-rewrap-spill.rs` banner), so the overflow chips
//!      over-print the widget beneath the Row.
//!
//! NOT covered by any existing test: `widget_chip_group_wrap_and_dismiss.rs`
//! drives only the PURE `compute_layout` fn — it never crosses the
//! layout→bounds-commit→paint seam where the freeze lives.
//!
//! WHAT THIS ASSERTS (the genuine user-visible observable, two legs, both on
//! the REAL production path — `Runtime::layout` for the committed geometry
//! and the real `Renderable::paint` body for pixels):
//!
//!   LEG 1 (reserved-vs-needed-height geometry oracle): the group's committed
//!   rect (read back via `Runtime::bounds_for_test_support()`, the production
//!   layout-to-bounds walk) must be TALL ENOUGH to hold the chip wrap at the
//!   width the group is actually PAINTED at. The oracle is the SAME pure
//!   `compute_layout` the production `layout`/`paint` bodies both call
//!   (group.rs:243/:271), probed at the LIVE resolved width — exactly what
//!   `paint` will re-wrap to. With the defect: 8 chips wrap 4-per-row at the
//!   300px pre-measure (2 rows ≈ 62px committed) but 2-per-row at the ~180px
//!   resolved width (4 rows ≈ 130px needed) → reserved < needed → RED.
//!
//!   LEG 2 (painted-pixel spill): render an identically-configured twin group
//!   (same `Signal`, same chip_builder — `compute_layout` is pure, so the
//!   re-wrap is bit-identical) through its real `Renderable::paint` into a
//!   white raster surface at EXACTLY the committed rect, then scan for the
//!   lowest inked row. The chip pill ink is the `fill_rrect` BACKGROUND fill
//!   (chip_widget.rs:223) with an explicit near-black `.color(..)` override —
//!   FONT-INDEPENDENT, so this leg cannot go inconclusive on a font-less
//!   host. With the defect the overflow chip rows ink ~68px below the
//!   committed bottom → RED. That ink is the literal user-visible overlap
//!   with the widget beneath the Row.
//!
//! Neither leg is a return-value/trace proxy: LEG 1 compares the production
//! committed geometry against the production wrap routine evaluated at the
//! production-resolved width; LEG 2 scans real composited Skia pixels from
//! `Renderable::paint`.
//!
//! NON-VACUOUS / TRIP PREMISES (mirroring redx_p413_row-shrink-rewrap-spill
//! :299-308): the test FIRST proves (a) the Row actually resolved the group
//! NARROWER than its pre-measure width (else the config no longer exercises
//! the defect — re-tune BUTTON_LABEL/chip count), (b) the production
//! committed height equals ONE of the two production-meaningful wrap extents
//! — the pre-measure wrap height (defect build) or the resolved-width wrap
//! height (correct build) — anchoring the oracle to the production
//! theme/font-size cascade WITHOUT foreclosing the fix, and (c) the narrower
//! width genuinely crosses a wrap boundary (more rows at the resolved width).
//! Premises (a)/(c) hold on a CORRECT build too — post-migration the group
//! still legitimately resolves narrower (its flex share) and wraps to more
//! rows; what changes is that the reservation MATCHES (committed == the
//! resolved-width wrap height, satisfying premise (b)'s second arm and both
//! legs). So a correct implementation is GREEN here, never vacuously.
//!
//! BAND-AID-IMMUNE: both legs assert relations derived LIVE from the
//! production-resolved width (`committed_height >= wrap_height_at(resolved)`,
//! `lowest_inked_row <= committed_bottom`), not fixed row counts or widths.
//! HEIGHT_EPS tolerates only sub-row noise (4px vs a 34px genuine extra row).
//! Acknowledged residual: a constant over-reservation large enough to swallow
//! the extra rows would green this witness alone — the suite-level guards
//! (the P4.15.5 shadow-parity harness and the ink-subset invariants) own that
//! direction; this witness owns the under-reservation spill.
//!
//! AP#18 REVERT-REPLAY: revert the fix → this witness must flip back RED at
//! LEG 1/LEG 2. It greens ONLY when the committed height becomes the wrap
//! height AT THE RESOLVED WIDTH: the Phase 4.15 connected per-window taffy
//! tree (P4.15.13 driver swap) where ChipGroup is an Auto-sized leaf carrying
//! the width→Size measure context authored in P4.15.6 (one
//! `compute_layout_with_measure` per root, single bounds-commit walk). A
//! bridge-local re-measure of the leaf at its post-shrink resolved width
//! would also genuinely green it. DELIBERATE ASYMMETRY with the p413
//! row-shrink banner (whose "fix A greens it" claim is the known doc-defect):
//! a fix that merely STOPS the shrink (e.g. exempting wrap containers from
//! the GROW-FILL override) does NOT green this witness — trip premise (a)
//! fails loudly instead, BY DESIGN: that "fix" regresses the GROW-FILL flex
//! share and forecloses the migration's semantics, and the loud premise
//! failure demands a witness redesign rather than a silent vacuous green.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It is committed un-ignored
//! per AP#15 and stays RED until Phase 4.15 P4.15.13 lands (AP#18).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY
// (matching `redx_p413_row-shrink-rewrap-spill.rs`). The pixel leg's ink is
// the chip pill `fill_rrect`, which needs no fonts at all.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Styled as _};
use openapp_widgets::{button, chip, row, ChipGroup};
use openapp_widgets_testkit::strip_fixture::MountedStrip;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Eight 5-char-label chips. At the default theme font size (14.0) each chip
/// estimates `5 * 14 * 0.6 + 24 = 66px` wide (chip_widget.rs:192-200), 28px
/// tall, default 6px group gap: 4 chips/row at the 300px pre-measure width
/// (2 rows), 2 chips/row at the ~180px resolved width (4 rows).
const N_CHIPS: usize = 8;

/// Fixed-width Row sibling whose intrinsic width (~112px) makes
/// group(300) + gap(8) + button(112) = 420 > 300, forcing taffy to shrink the
/// (GROW-FILL-made-shrinkable) ChipGroup well past a chip wrap boundary.
const BUTTON_LABEL: &str = "Continue Now";

/// Row geometry (mirrors redx_p413_row-shrink-rewrap-spill.rs).
const WINDOW_W: f32 = 300.0;
const WINDOW_H: f32 = 600.0;
const ROW_GAP: f32 = 8.0;

/// Pixel surface for the paint-spill leg — taller than the committed rect so
/// the overflow chip rows are observable rather than clipped at the surface
/// edge.
const SURFACE_W: i32 = 320;
const SURFACE_H: i32 = 240;
const BG: u8 = 255;
const INK_DELTA: u8 = 40;

/// Sub-row slack: a genuine extra chip row is `28 + 6 = 34px`, far above this.
const HEIGHT_EPS: f32 = 4.0;

/// Near-black explicit chip color — guarantees pill-fill ink against the
/// white surface regardless of theme palette or font availability.
const CHIP_INK: Color = Color::rgb(10, 10, 10);

/// Build a ChipGroup with the EXACT configuration under test. Called twice
/// with the same (Copy) `Signal`: once for the arena-resident production
/// instance, once for the oracle/paint twin — `compute_layout` is a pure fn
/// of (items, builder, bounds, font_size), so the twin's wrap is
/// bit-identical to what the production instance computes in `layout`/`paint`.
fn make_group(items: Signal<Vec<String>>) -> ChipGroup<String> {
    ChipGroup::new(items)
        .chip_builder(|t| chip(t.clone()).background(Paint::Solid(CHIP_INK)))
        .wrap(true)
}

/// The probe rect `ChipGroup::layout` itself uses (group.rs:236-242), at an
/// arbitrary width.
fn probe(width: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width,
            height: WINDOW_H,
        },
    }
}

/// The wrap extent `ChipGroup::layout` commits as its height
/// (group.rs:244-249): the last chip rect's bottom edge.
fn wrap_extent<S>(rects: &[openapp_geo::space::Rect<S>]) -> f32 {
    rects
        .last()
        .map(|r| r.origin.y + r.size.height)
        .unwrap_or(0.0)
}

/// Lowest inked row index of the ChipGroup rendered through its REAL
/// `Renderable::paint` at exactly `bounds` (origin at surface 0,0), plus the
/// inked-pixel count for non-vacuity. Ink = the chips' near-black pill fills
/// — font-independent.
fn lowest_inked_row_painting_group(
    group: &MountedStrip<ChipGroup<String>>,
    bounds: Rect,
) -> (Option<i32>, u64) {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(BG, BG, BG, 255)),
    );

    group.paint_with(bounds, &mut painter);

    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let w = surface.width();
    let h = surface.height();
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(
        ok,
        "Surface::read_pixels failed in lowest_inked_row_painting_group"
    );

    let mut max_y = -1i32;
    let mut ink_pixels: u64 = 0;
    for y in 0..h as usize {
        let r = &rgba[y * row_bytes..y * row_bytes + row_bytes];
        let mut row_has_ink = false;
        for x in 0..w as usize {
            let is_ink = BG.saturating_sub(r[x * 4]) >= INK_DELTA
                || BG.saturating_sub(r[x * 4 + 1]) >= INK_DELTA
                || BG.saturating_sub(r[x * 4 + 2]) >= INK_DELTA;
            if is_ink {
                ink_pixels += 1;
                row_has_ink = true;
            }
        }
        if row_has_ink {
            max_y = y as i32;
        }
    }
    let lowest = if ink_pixels > 0 { Some(max_y) } else { None };
    (lowest, ink_pixels)
}

/// INTENTIONAL RED — a width-filling ChipGroup in a shrunk Row must reserve
/// enough height for the chip rows it re-wraps to at its PAINTED (resolved)
/// width, and its painted chip ink must stay within the committed rect. See
/// the module banner for the gap (chip/group.rs:231-255 + :271/:204-208,
/// layout_ctx.rs:515-526) and the AP#18 revert-replay note. DO NOT
/// `#[ignore]`; DO NOT delete. Greens at Phase 4.15 P4.15.13.
#[test]
fn narrowed_chip_group_reserves_wrap_height_for_paint_and_does_not_spill() {
    let (
        group_rect,
        premeasure_h,
        premeasure_rows,
        needed_h,
        resolved_rows,
        lowest_row,
        ink_pixels,
    ) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<String>> =
                Signal::new((0..N_CHIPS).map(|i| format!("Tag {i}")).collect());
            let g = make_group(items.clone());
            let b = button(BUTTON_LABEL);
            // sizing-ssot-32: anchor the mounting row to explicit Start so the
            // ChipGroup leaf keeps its intrinsic wrap height (the S3 default is
            // now Stretch) — an anchor, not a weaken; assertion byte-identical.
            let r = openapp_widget::build_arena::paint_build(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(ROW_GAP)
                    .child(g)
                    .child(b)
            });

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            let mut scratch = openapp_paint::test_support::mock::MockPainter::new();
            for _ in 0..3 {
                runtime.tick(
                    &[],
                    Size {
                        width: WINDOW_W,
                        height: WINDOW_H,
                    },
                    &mut scratch,
                );
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena.get(root_id).expect("row root present");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                2,
                "Row should have 2 children (chip group, button); got {} ids",
                child_ids.len()
            );

            let bounds = runtime.bounds_for_test_support();
            let group_rect = bounds
                .get(child_ids[0])
                .expect("ChipGroup child bounds present in production layout-to-bounds walk");

            // Compare two actual mounted receivers with the same declaration.
            // The wrap oracle reads their prepared geometry after real frames.
            let pre = MountedStrip::new(make_group(items.clone()));
            pre.paint(probe(WINDOW_W));
            let (pre_rects, premeasure_rows) =
                pre.inspect(|group| (group.chip_rects_for_test(), group.row_count_for_test()));
            let premeasure_h = wrap_extent(&pre_rects);
            let twin = MountedStrip::new(make_group(items));
            let paint_bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: group_rect.size,
            };
            twin.paint(paint_bounds);
            let (res_rects, resolved_rows) =
                twin.inspect(|group| (group.chip_rects_for_test(), group.row_count_for_test()));
            let needed_h = wrap_extent(&res_rects);
            let (lowest_row, ink_pixels) = lowest_inked_row_painting_group(&twin, paint_bounds);

            (
                group_rect,
                premeasure_h,
                premeasure_rows,
                needed_h,
                resolved_rows,
                lowest_row,
                ink_pixels,
            )
        })
    });

    // ── Trip premise (a): the Row actually RESOLVED the group narrower than
    //    its pre-measure width (mirrors redx_p413_row-shrink-rewrap-spill.rs
    //    :299-308). If not, the config no longer exercises the gap — widen
    //    BUTTON_LABEL or re-tune the chip count. ──────────────────────────────
    assert!(
        group_rect.size.width < WINDOW_W - 1.0,
        "trip premise (a): the Row did not shrink the ChipGroup \
         (resolved width {:.1} not below pre-measure width {:.1}); \
         this config no longer exercises the chip/group.rs:231-255 freeze — \
         widen BUTTON_LABEL or re-tune N_CHIPS against the live wrap boundary.",
        group_rect.size.width,
        WINDOW_W
    );

    // ── Trip premise (b): oracle anchoring — the production committed height
    //    must equal ONE of the two production-meaningful wrap extents:
    //    the pre-measure wrap height (defect build: frozen at c.max.width,
    //    group.rs:231-255) or the resolved-width wrap height (correct build:
    //    height committed at the resolved width). Matching NEITHER means the
    //    oracle twin is not running at the production theme font size / chip
    //    metrics. Deliberately NOT `== premeasure_h` alone — that would bake
    //    the defect relation into a premise and foreclose the sanctioned
    //    green (the p413-banner doc-defect class). ────────────────────────────
    let anchored_to_premeasure = (group_rect.size.height - premeasure_h).abs() <= 1.0;
    let anchored_to_resolved = (group_rect.size.height - needed_h).abs() <= 1.0;
    assert!(
        anchored_to_premeasure || anchored_to_resolved,
        "trip premise (b): committed height {:.1} matches NEITHER the pre-measure \
         wrap height {:.1} NOR the resolved-width wrap height {:.1} — the oracle \
         twin is not anchored to the production theme cascade (font-size \
         divergence?); re-derive the oracle inputs.",
        group_rect.size.height,
        premeasure_h,
        needed_h
    );

    // ── Trip premise (c): the narrower resolve genuinely crosses a wrap
    //    boundary. Holds on a CORRECT build too (the group legitimately takes
    //    its flex share and wraps to more rows); what a correct build changes
    //    is the RESERVATION, asserted in LEG 1. ───────────────────────────────
    assert!(
        premeasure_rows >= 1,
        "trip premise (c): pre-measure produced {premeasure_rows} rows — empty wrap, \
         witness config invalid"
    );
    assert!(
        resolved_rows > premeasure_rows,
        "trip premise (c): narrowing the ChipGroup from {:.1}px ({} rows) to {:.1}px \
         did NOT add a wrap row ({} rows) — the chip metrics no longer straddle a \
         wrap boundary, so the spill cannot occur. Re-tune N_CHIPS/labels.",
        WINDOW_W,
        premeasure_rows,
        group_rect.size.width,
        resolved_rows
    );

    // ── LEG 1 — RESERVED-VS-NEEDED HEIGHT (geometry oracle) ─────────────────
    assert!(
        group_rect.size.height + HEIGHT_EPS >= needed_h,
        "CHIPGROUP NARROW-RESOLVE WRAP SPILL (chip/group.rs:231-255 + \
         layout_ctx.rs:515-526): the ChipGroup's committed rect is \
         {reserved_h:.1}px tall ({premeasure_rows} rows, frozen at the \
         {premeasure_w:.1}px pre-measure width), but `ChipGroup::paint` re-wraps at \
         `bounds.size.width` = the RESOLVED {resolved_w:.1}px (group.rs:271), where \
         the wrap needs {needed_h:.1}px ({resolved_rows} rows). The GROW-FILL \
         override made the width-filling group main-axis-shrinkable, taffy shrank \
         its width, and the {extra:.1}px of extra chip row(s) spill below the \
         committed rect onto the widget beneath the Row. RED until the connected \
         taffy tree gives ChipGroup a width->Size measure context (P4.15.6) and the \
         driver swap commits heights at resolved widths (Phase 4.15 P4.15.13, AP#18).",
        reserved_h = group_rect.size.height,
        premeasure_w = WINDOW_W,
        resolved_w = group_rect.size.width,
        extra = (needed_h - group_rect.size.height).max(0.0),
    );

    // ── LEG 2 — PAINTED-PIXEL SPILL ─────────────────────────────────────────
    // The chip pill ink is font-independent (`fill_rrect` of CHIP_INK), so an
    // inkless surface is a genuine failure, never an inconclusive host.
    let lowest = lowest_row.unwrap_or_else(|| {
        panic!(
            "non-vacuity: the ChipGroup painted ZERO ink (ink_pixels={ink_pixels}) — \
             the chip pill `fill_rrect` is font-independent, so an inkless surface \
             means the paint path itself broke, not a font-less host."
        )
    });
    assert!(
        ink_pixels >= 256,
        "non-vacuity: too few inked pixels ({ink_pixels}) to trust the painted spill scan"
    );

    let committed_bottom = group_rect.size.height; // origin.y == 0 in the paint surface
    assert!(
        (lowest as f32) <= committed_bottom + HEIGHT_EPS,
        "CHIPGROUP NARROW-RESOLVE WRAP SPILL (chip/group.rs:231-255 + \
         layout_ctx.rs:515-526): painted chip ink reaches row {lowest} but the \
         group's committed rect bottom is {committed_bottom:.1}px — {spill:.1}px of \
         chip ink spill BELOW the committed rect. `paint_subtree` enforces no \
         per-widget clip, so this ink over-prints whatever sits beneath the Row. \
         The group was narrowed to {resolved_w:.1}px (re-wrapping to {resolved_rows} \
         rows) while its committed height stayed frozen at {reserved_h:.1}px \
         ({premeasure_rows} rows). RED until Phase 4.15 P4.15.13 (AP#18).",
        spill = ((lowest as f32) - committed_bottom).max(0.0),
        resolved_w = group_rect.size.width,
        reserved_h = group_rect.size.height,
    );
}
