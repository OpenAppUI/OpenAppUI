//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB6** (normal-looking
//! layout: an embedded search-field BOX, not floating query text).
//!
//! EXPECTED TO FAIL until phase6.7-findbar card FB6 (the VISUAL half of
//! the Stage-1 arena conversion + Stage-2 `TextField` embed) lands.
//!
//! # The observable (band-aid-immune)
//!
//! A normal native find bar draws the query inside a *visible inset
//! search field* — its own rounded background rect, strictly contained
//! within and smaller than the bar's backdrop pill, sitting in the
//! bar's LEFT (search) region where the query text lives. This witness
//! drives the real Cmd+F production path (`dispatch_event(cmd_f)` →
//! `surface_find_bar`) and then the real `Runtime::paint` overlay pass
//! into a `MockPainter`, and asserts the op-stream contains **TWO
//! distinct `FillRrect` ops** in the bar region:
//!
//!   1. the **backdrop** pill — the largest rrect spanning the bar
//!      (theme `surface`, or the `.no_theme()` `FALLBACK_BACKDROP_COLOR`
//!      fallback on this bare-`Runtime` paint path), AND
//!   2. an **inset search-field box** — a SEPARATE, smaller `FillRrect`
//!      that is *strictly contained in* the backdrop, *smaller than* it,
//!      and *covers the left/search region* (it spans the query-text
//!      origin at `bar_rect.left + ~10px`). This is the embedded
//!      `TextField`'s background fill (`text_field.rs:1374`
//!      `fill_rrect(bounds, computed.corner_radius, &computed.background)`).
//!
//! # Why this is RED on `origin/main` c1cdfc0b4
//!
//! The gap is in `crates/openapp-widgets/src/find_bar.rs`:
//!   - the bar paints exactly ONE backdrop `fill_rrect` (find_bar.rs:983,
//!     the full `bar_rect`), plus 5 right-clustered *button-plate*
//!     `fill_rrect`s (find_bar.rs:1073, x ≥ ~664 in an 800-wide viewport);
//!   - the query is drawn as a **floating paragraph directly on the
//!     backdrop** (find_bar.rs:1011-1015 `draw_paragraph` at
//!     `bar_rect.left + 10`), with NO inset field background rrect.
//! So today the ONLY rrects in the search (left) region is the backdrop
//! itself — there is no second, smaller, contained rrect covering the
//! query origin → the search-field-box assertion fires RED.
//!
//! The button-plate rrects do NOT satisfy the assertion: they are
//! right-clustered (x ≥ 664) and never cover the left search region
//! (query origin x ≈ 438). The probe is anchored to the search region
//! precisely so a band-aid cannot green it by repointing at a button.
//!
//! # Production mechanism it greens on
//!
//! Stage-2 embeds a real `TextField` as the find bar's search input;
//! that field paints its own rounded background (`text_field.rs:1374`),
//! producing the inset field box in the left region. The FindBarBody
//! (`Popup<FindBarBody>`, CommandPalette precedent) paints the backdrop
//! pill (theme `surface`, command_palette.rs:555) and lays the field out
//! inside it.
//!
//! # AP#18 revert-replay
//!
//! After the fix is GREEN, revert the `TextField` embed (back to the
//! floating `draw_paragraph` query with no inset field rrect) → only the
//! single backdrop (+ button plates) `FillRrect`s remain → the
//! search-field-box assertion fires RED again. (Coupled to FB2 / Stage-2.)
//!
//! # Registry pointer / discipline
//!
//! Registry: docs/build/phase6.7-findbar/INDEX.md (gap FB6).
//! DO NOT delete this file. DO NOT `#[ignore]` it. It lands un-ignored
//! RED and stays RED until card FB6 greens it (WORKFLOW_PLANNING_GUIDE.md
//! "RED tests on main are the point").

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Test setup (mirrors find_bar_live_target_search.rs) ─────────────

/// Install both registry factories once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window `Runtime` containing one `TextField` as
/// the root, laid out into an 800×600 viewport so the bar's top-right
/// anchor (`compute_bar_rect`) lands at a known rect.
fn make_runtime() -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(67).unwrap()));
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    runtime
}

/// Drive a `Runtime::paint` into a fresh `MockPainter` and return the
/// recorded op-stream.
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// Expected bar rect for an 800×600 viewport — mirror of
/// `find_bar.rs::compute_bar_rect`. RE-ANCHORED 2026-07-04 to the CURRENT
/// production geometry (BAR_WIDTH=400, find-mode BAR_HEIGHT=36 — UI-polish
/// round 4 grew the bar; this stale 360×32 mirror had silently redded the
/// containment arms since): origin (800-400-12, 12) = (388, 12), size 400×36.
fn expected_bar_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(388.0, 12.0),
        size: Size {
            width: 400.0,
            height: 36.0,
        },
    }
}

/// The left/search-region probe point: the CENTER of the inset search-field box,
/// derived from the production region SSOT (`find_bar_region_rect_for_test(
/// SearchField)`) — NOT a hardcoded `bar.x + 14` mirror.
///
/// phase6.7 (search-field-clearance fix): the inset box was shifted right to
/// clear the far-left disclosure chevron, so a static `bar.x + 14` probe no
/// longer lands inside it. Tracking the live SSOT keeps the probe inside the
/// box's center wherever the box lands, so the witness stays band-aid-immune to
/// the box geometry. The right-anchored nav/close cluster never covers this
/// search-region point.
fn search_region_point(runtime: &mut Runtime) -> Point {
    let sf = runtime
        .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
        .expect("surfaced find bar exposes the SearchField region from the live geometry");
    openapp_geo::space::Point::new(
        sf.origin.x + sf.size.width * 0.5,
        sf.origin.y + sf.size.height * 0.5,
    )
}

/// All filled rounded-rect ops as `(rect, radius)`: every `FillRrect`, plus
/// the `GlassRrect` backdrop material.
///
/// Contract (card `single-channel-roles`): the backdrop is the glass material
/// whenever the theme's `surface` role is opaque, and the painter, not the
/// widget, degrades it to opaque frost on a non-split target — so the backdrop
/// pill may be either op.
fn fill_rrects(
    calls: &[PaintCall],
) -> Vec<(openapp_geo::space::Rect<openapp_geo::space::Committed>, f32)> {
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { rect, radius, .. }
            | PaintCall::Material { rect, radius, .. } => Some((*rect, *radius)),
            _ => None,
        })
        .collect()
}

/// Does `inner` lie STRICTLY inside `outer` (all four edges strictly
/// within, with a small epsilon)?
fn strictly_contained(inner: Rect, outer: Rect) -> bool {
    let eps = 0.01_f32;
    let i_right = inner.origin.x + inner.size.width;
    let i_bottom = inner.origin.y + inner.size.height;
    let o_right = outer.origin.x + outer.size.width;
    let o_bottom = outer.origin.y + outer.size.height;
    inner.origin.x > outer.origin.x - eps
        && inner.origin.y > outer.origin.y - eps
        && i_right < o_right + eps
        && i_bottom < o_bottom + eps
        // and at least one edge STRICTLY inset (it is genuinely smaller,
        // not equal to the backdrop).
        && (inner.origin.x > outer.origin.x + eps
            || inner.origin.y > outer.origin.y + eps
            || i_right < o_right - eps
            || i_bottom < o_bottom - eps)
}

fn area(r: Rect) -> f32 {
    r.size.width * r.size.height
}

// This native probe and recorded ink share this untransformed overlay fixture.
fn covers(r: Rect, p: Point) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

/// Does `inner` lie within `outer` (edges inside, with a small
/// epsilon; NOT requiring it to be strictly smaller)?
fn contained_in(inner: Rect, outer: Rect) -> bool {
    let eps = 0.01_f32;
    let i_right = inner.origin.x + inner.size.width;
    let i_bottom = inner.origin.y + inner.size.height;
    let o_right = outer.origin.x + outer.size.width;
    let o_bottom = outer.origin.y + outer.size.height;
    inner.origin.x >= outer.origin.x - eps
        && inner.origin.y >= outer.origin.y - eps
        && i_right <= o_right + eps
        && i_bottom <= o_bottom + eps
}

// ── The witness ─────────────────────────────────────────────────────

/// FB6 — the search field is its own inset BOX, distinct from the
/// backdrop. After Cmd+F surfaces the bar, the paint op-stream must
/// contain a backdrop rrect AND a SEPARATE smaller rrect strictly
/// contained in it that covers the left search region.
#[test]
fn findbar_search_field_box_is_distinct_inset_rrect() {
    on_main(|| {
        let mut runtime = make_runtime();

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
            "Cmd+F must surface the FindBar (production path)"
        );

        let calls = paint_into_mock(&mut runtime);

        // The FindBar's OWN backdrop is the find-bar pill — the largest
        // rrect that is itself CONTAINED IN the bar's anchored region.
        // (The root `TextField` also fills a viewport-sized background
        // rrect at (0,0,800,600); that op INTERSECTS the bar but is NOT
        // contained in it, so the containment filter excludes it. This is
        // crucial: keying off "largest intersecting" would wrongly pick
        // the 800×600 root fill as the backdrop and then mis-read the
        // 360×32 find-bar backdrop as an "inset field box".)
        let bar = expected_bar_rect();
        let bar_padded = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(bar.origin.x - 1.0, bar.origin.y - 1.0),
            size: Size {
                width: bar.size.width + 2.0,
                height: bar.size.height + 2.0,
            },
        };
        let contained_rrects: Vec<(Rect, f32)> = fill_rrects(&calls)
            .into_iter()
            .filter(|(r, _)| contained_in(*r, bar_padded))
            .collect();

        assert!(
            !contained_rrects.is_empty(),
            "the surfaced bar must paint at least its backdrop rrect \
             contained in the bar region; got none"
        );

        // The backdrop is the largest-area rrect contained in the bar
        // region (the full ~360px bar pill). Identified WITHOUT keying on
        // color so the assertion holds on both the themed and
        // `.no_theme()` fallback paint paths.
        let (backdrop, _backdrop_radius) = contained_rrects
            .iter()
            .copied()
            .max_by(|(a, _), (b, _)| {
                area(*a)
                    .partial_cmp(&area(*b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("at least one bar-contained rrect");

        // Sanity: the backdrop really is the bar pill — it spans most of
        // the bar width.
        assert!(
            backdrop.size.width > bar.size.width * 0.8,
            "the largest bar-contained rrect should be the ~360px backdrop \
             pill; got width {} (bar width {})",
            backdrop.size.width,
            bar.size.width
        );

        // The search-field BOX: a SEPARATE rrect (not the backdrop) that
        // is strictly contained in the backdrop, smaller than it, and
        // covers the left search region (the inset box center, from the SSOT).
        let probe = search_region_point(&mut runtime);
        let search_field_box = contained_rrects.iter().copied().find(|(r, _)| {
            // distinct from the backdrop instance
            *r != backdrop
                && strictly_contained(*r, backdrop)
                && area(*r) < area(backdrop)
                && covers(*r, probe)
        });

        assert!(
            search_field_box.is_some(),
            "FB6: the find bar must paint an INSET search-field box — a \
             FillRrect strictly contained in (and smaller than) the \
             backdrop pill, covering the left search region at {probe:?} \
             where the query is drawn. On origin/main the query is a \
             floating paragraph on the single backdrop (find_bar.rs:\
             1011-1015) with NO inset field rrect, so only the backdrop \
             (+ right-clustered button plates at x ≥ ~664, which do NOT \
             cover the left search region) exist → RED. Greens when \
             Stage-2 embeds a real TextField whose paint fills its own \
             background rrect (text_field.rs:1374). AP#18: revert the \
             TextField embed → only one search-region rrect → RED. \
             Recorded bar-contained rrects: {:#?}",
            contained_rrects
        );

        // And it must be a genuinely SEPARATE paint op from the backdrop
        // (a second FillRrect instance), not the same rect re-read.
        let (field_rect, _) = search_field_box.unwrap();
        let backdrop_count = contained_rrects
            .iter()
            .filter(|(r, _)| *r == backdrop)
            .count();
        let field_count = contained_rrects
            .iter()
            .filter(|(r, _)| *r == field_rect)
            .count();
        assert!(
            backdrop_count >= 1 && field_count >= 1 && field_rect != backdrop,
            "the search-field box must be a SEPARATE FillRrect from the \
             backdrop (backdrop instances={backdrop_count}, field \
             instances={field_count}, distinct={})",
            field_rect != backdrop
        );
    });
}

// ── Compilation witness for the unused import (suppress dead-code) ────

#[allow(dead_code)]
fn _import_witness() -> WidgetId {
    WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap())
}
