//! INTENTIONAL COVERAGE SEAM — phase7.2-glass gap **G1** (Runtime overlay
//! phase: split the paint body at the composite boundary).
//!
//! **This witness is GREEN today and MUST STAY GREEN after G1 lands** — it is
//! the **AP#18 anti-regression arm** for the overlay-phase seam
//! (`begin_overlay_phase`). It is *coverage-shaped* (`is_red = false`): it does
//! NOT prove a missing behavior; it FENCES the FB3 ghost-free behavior that
//! `11ab4d1bc` established so the G1 seam cannot silently regress it.
//!
//! # What it fences (the physical invariant `11ab4d1bc` shipped)
//!
//! On a **partial-repaint-engaged, content-retaining target** (the softbuffer
//! / `MockPainter` world — `partial_repaint_engaged() == true`
//! (`crates/openapp-paint/src/damage.rs:84`) AND
//! `target_retains_content() == true` (`crates/openapp-paint/src/painter.rs:432`),
//! so `partial_safe` is true at `crates/openapp-widget/src/runtime.rs:9055`),
//! a query change on a surfaced find bar flips ONLY the find-bar body's
//! `paint_dirty` (the write rides the embedded search field's model-mutation
//! publish — `crates/openapp-widgets/src/find_bar.rs:1558`), so
//! `compute_damage_set` contributes only the anchored bar rect
//! (`crates/openapp-widget/src/runtime.rs:9462-9478`). That is a TIGHT damage
//! sliver (bar 400×36 in an 800×600 viewport ≈ 3% of the window, far under the
//! 80% `FULL_REPAINT_THRESHOLD` at `crates/openapp-paint/src/damage.rs:72`) —
//! the multi-clip at `runtime.rs:9124-9132` narrows the widget-walk clip to the
//! bar.
//!
//! YET the overlay must **still repaint in full every painted frame**: the
//! multi-clip `save()`/`restore()` is balanced BEFORE the overlay passes run
//! (`crates/openapp-widget/src/runtime.rs:9296-9317`, `11ab4d1bc`), so the
//! find-bar popup overlay pass (`runtime.rs:9318-9478`) paints UNCLIPPED and
//! re-lays its full chrome. The ghost-free contract therefore holds by
//! **per-overlay opaque-self-background** on this backend today: paint #2's op
//! stream contains an opaque backdrop fill covering the bar rect BEFORE the new
//! query glyphs — so last frame's glyphs cannot bleed through.
//!
//! This is the **same physical invariant** as
//! `crates/openapp-widgets/tests/misc_20/p67_fb3_two_query_changes_no_accumulated_glyphs.rs`
//! (opaque-cover-precedes-query-glyphs), asserted through the real
//! `Runtime::paint` overlay pass — but this file adds the **G1-specific
//! precondition**: it PROVES the frame is a genuine damage sliver (via the
//! `paint::damage_rect` trace: `full_repaint == false` AND a small bbox) so the
//! "overlay repaints in full despite narrow damage" claim is real and not a
//! full-repaint frame in disguise.
//!
//! # Why coverage-shaped (`is_red = false`), not RED
//!
//! Already GREEN on today's code — the overlays paint unclipped after the
//! `runtime.rs:9315` restore. The G1 card must keep it green after inserting
//! `begin_overlay_phase`: the seam MUST NOT gate overlay painting on damage.
//! There is no missing behavior to drive RED here; the value is the
//! mutation-resistant fence below.
//!
//! # AP#18 revert-replay — the mutation that flips this RED
//!
//! Gate the overlay passes on damage — i.e. make overlays **skip on a
//! damage-sliver frame**. Concretely, either of:
//!   (M1) wrap the popup overlay pass (`runtime.rs:9318`, the `if let
//!        Some(viewport) = self.bounds.get(root)` overlay block) in
//!        `if !multi_clip_applied { … }` (skip overlays whenever a partial
//!        damage clip was installed), OR
//!   (M2) after G1 lands `begin_overlay_phase`, have the seam early-return the
//!        overlay pass when `partial_safe && damage sliver does not cover the
//!        overlay rect` (make the seam gate overlay painting on damage).
//! Under either mutation paint #2 no longer contains the opaque backdrop cover
//! + query glyphs (the overlay did not repaint), so
//! `overlay_repaints_in_full_on_damage_sliver_frame` FAILS at its
//! opaque-cover / query-glyph assertions. Reverting the mutation re-GREENs it.
//! This is band-aid-immune: it asserts the real op stream
//! (`Paint::Solid` alpha / all-opaque-stops gradient + `DrawParagraph` origin
//! ordering) driven through the production `Runtime::paint`, plus the real
//! `paint::damage_rect` trace — never a flag / return value / `NextWake` proxy.
//!
//! DO-NOT delete this test. DO-NOT add `#[ignore]`. DO-NOT weaken/invert its
//! assertions. It is the regression fence for the FB3 ghost-free behavior and
//! MUST stay GREEN before AND after G1.
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (RED-test registry, gap G1).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceRecord};
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

// ── Singleton main-thread worker (crate convention — the openapp-signals
//    runtime is main-thread-pinned; `cargo test` runs each `#[test]` on a
//    fresh OS thread, so every runtime touch must be serialized onto ONE
//    worker to avoid the `assert_main_thread` flake). Mirrors
//    `tests/damage_overdamage_narrowing_no_size_change.rs`. ─────────────────

use openapp_widgets_testkit::on_main;

// ── Find-bar fixture (mirrors the FB3 witness exactly). ────────────────────

/// Install both registry factories once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Fresh per-window [`Runtime`] with one [`TextField`] root laid out in an
/// 800×600 viewport (matches the FB3 witness fixture). Deliberately NO theme
/// installed — the `.no_theme()` world — so this file fences the SAME backend
/// state (`surface = Paint::TRANSPARENT`, opaque-self-background floor) the FB3
/// witness pins.
fn make_runtime() -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(wid(752));
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    runtime
}

/// The FindBar's anchored bar rect for an 800×600 viewport. Mirrors
/// `find_bar.rs::compute_bar_rect`: BAR_WIDTH=400, MARGIN=12, BAR_HEIGHT=36.
fn expected_bar_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(VIEWPORT.width - 400.0 - 12.0, 12.0),
        size: Size {
            width: 400.0,
            height: 36.0,
        },
    }
}

/// The x-coordinate of the query text origin (mirrors the FB3 witness):
/// `bar.x + SEARCH_FIELD_LEFT_INSET (22) + 26` (the magnifier clearance).
fn query_text_origin_x() -> f32 {
    expected_bar_rect().origin.x + 22.0 + 26.0
}

/// A draw-paragraph op's origin.x falls in the QUERY TEXT BAND if it sits at
/// (or just after) the query origin x but left of the counter / button region.
fn origin_in_query_band(origin: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
    let qx = query_text_origin_x();
    origin.x >= qx - 1.0 && origin.x <= qx + 100.0
}

/// Does a fill rect cover the query text band horizontally AND vertically?
fn rect_covers_query_band(rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> bool {
    let bar = expected_bar_rect();
    let qx = query_text_origin_x();
    let qy = bar.origin.y + bar.size.height * 0.5;
    let r_right = rect.origin.x + rect.size.width;
    let r_bottom = rect.origin.y + rect.size.height;
    rect.origin.x <= qx && r_right >= qx && rect.origin.y <= qy && r_bottom >= qy
}

/// FB3 opaque-cover predicate (byte-identical to
/// `p67_fb3_two_query_changes_no_accumulated_glyphs.rs`): a `Solid` with
/// `alpha == 0xFF`, or a gradient whose EVERY stop is alpha `0xFF` (Skia
/// interpolates alpha linearly, so all-opaque stops ⇒ opaque everywhere).
fn paint_fully_opaque(p: &Paint) -> bool {
    match p {
        Paint::Solid(c) => c.a() == 0xFF,
        Paint::LinearGradient(g) => {
            !g.stops.is_empty() && g.stops.iter().all(|(_, c)| c.a() == 0xFF)
        }
        _ => false,
    }
}

/// Surface the bar via the real Cmd+F path, then set the query through the
/// production live-resolution op (the same op the dispatcher's TextInput
/// intercept drives). Mirrors the FB3 witness.
fn surface_and_set_query(runtime: &mut Runtime, query: &str) {
    if runtime.find_bar_mut().is_none() {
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
            "Cmd+F must surface the FindBar (production surface path)"
        );
    }
    let mut view = runtime
        .find_bar_view()
        .expect("FindBar surfaced — find_bar_view present");
    view.set_search_query(query);
}

/// Drive `Runtime::paint` into a fresh `MockPainter` and return the op stream.
/// `MockPainter` uses the default `target_retains_content() == true`, so it is
/// a CONTENT-RETAINING target — `partial_safe` engages, exactly the softbuffer
/// world this fence targets.
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// Pull `(w, h, full_repaint)` from the last `paint::damage_rect` trace event
/// (mirrors `damage_overdamage_narrowing_no_size_change.rs::last_damage`).
fn last_damage(records: &[TraceRecord]) -> Option<(f64, f64, bool)> {
    let ev = records
        .iter()
        .rev()
        .find(|r| r.name == "paint::damage_rect")?;
    let mut w = None;
    let mut h = None;
    let mut full = None;
    for (k, v) in &ev.fields {
        match (k.as_str(), v) {
            ("w", OwnedFieldValue::F64(n)) => w = Some(*n),
            ("h", OwnedFieldValue::F64(n)) => h = Some(*n),
            ("full_repaint", OwnedFieldValue::U64(n)) => full = Some(*n != 0),
            _ => {}
        }
    }
    Some((w?, h?, full?))
}

/// G1 anti-regression fence — on a partial-repaint-engaged, content-retaining
/// target, a query-change frame is a TIGHT damage sliver, YET paint #2's op
/// stream STILL contains an opaque backdrop fill covering the bar rect BEFORE
/// the query glyphs (the overlay repaints in full despite the narrow damage).
///
/// GREEN today and MUST stay GREEN after G1. Coverage-shaped (`is_red=false`):
/// the mutation "gate overlay painting on damage" (see the file banner's AP#18
/// note) flips it RED.
#[test]
fn overlay_repaints_in_full_on_damage_sliver_frame() {
    on_main(|| {
        let mut runtime = make_runtime();

        // ── Paint #1 — query 'ab'. This establishes last-frame glyphs in the
        //    query band that paint #2 must fully cover.
        surface_and_set_query(&mut runtime, "ab");
        let _ = runtime.flush_signals();
        let _paint1 = paint_into_mock(&mut runtime);

        // ── Paint #2 — a DIFFERENT query 'cd' (its glyphs land in the SAME
        //    band as 'ab'). The query write rides the embedded search field's
        //    model publish, flipping ONLY the find-bar body's paint_dirty, so
        //    the damage set is scoped to the anchored bar rect (the tight
        //    sliver). Flush so the dirty edge reaches compute_damage_set.
        surface_and_set_query(&mut runtime, "cd");
        let _ = runtime.flush_signals();

        // Paint #2 under a trace subscriber so we observe BOTH the op stream
        // AND the damage set the frame actually used.
        let trace = TestSubscriber::install();
        let paint2 = paint_into_mock(&mut runtime);
        let records = trace.subscriber().records();
        drop(trace);

        // ── (Precondition) The frame is a genuine damage SLIVER, not a
        //    full-window repaint. Without this, "overlay repaints in full
        //    despite narrow damage" would be vacuous (a full-repaint frame
        //    trivially repaints everything). This is the G1-specific arm that
        //    distinguishes this fence from the plain FB3 op-ordering witness.
        let (dmg_w, dmg_h, full_repaint) =
            last_damage(&records).expect("paint #2 must fire a paint::damage_rect trace event");
        assert!(
            !full_repaint,
            "PRECONDITION: paint #2 must be a PARTIAL (sliver) frame, not a \
             full-window repaint — otherwise the 'overlay repaints in full \
             despite narrow damage' claim is vacuous. damage = {dmg_w}×{dmg_h}, \
             window {}×{}.",
            VIEWPORT.width, VIEWPORT.height
        );
        // The damage bbox must be far smaller than the window (the bar sliver
        // is 400×36 ≈ 3% of the 800×600 window). Bound each axis well under the
        // window: the bar is ~50% of width but only ~6% of height, so the
        // height bound is the discriminating one against a full-window collapse.
        assert!(
            dmg_h <= VIEWPORT.height as f64 * 0.5 && dmg_w <= VIEWPORT.width as f64 + 1.0,
            "PRECONDITION: paint #2's damage bbox must be a bar-scoped sliver, \
             not the full window; got {dmg_w}×{dmg_h} in an {}×{} window.",
            VIEWPORT.width,
            VIEWPORT.height
        );

        // ── The fence: DESPITE the narrow damage, paint #2 STILL contains a
        //    fully-opaque backdrop cover over the query band BEFORE any new
        //    query glyph — i.e. the overlay repainted in full (unclipped) this
        //    frame. This is the FB3 ghost-free invariant, now proven to hold on
        //    a sliver frame.
        let cover_idx = paint2
            .iter()
            .position(|c| {
                let covers = c.rect().is_some_and(rect_covers_query_band);
                let opaque = c.fill_paint().is_some_and(paint_fully_opaque);
                covers && opaque
            })
            .expect(
                "OVERLAY REGRESSED: paint #2 must contain a fully-opaque backdrop \
                 fill (Solid alpha 0xFF or all-opaque-stops gradient) covering the \
                 query band — the overlay must repaint in full every painted \
                 frame, EVEN on a damage-sliver frame. If this is absent the G1 \
                 seam is gating overlay painting on damage (see the file banner's \
                 AP#18 mutation).",
            );

        // (a) ORDERING: the opaque cover must PRECEDE every DrawParagraph whose
        // origin falls in the query band — the cover exists in THIS paint
        // before the new query glyphs are laid down (so prior glyphs cannot
        // show through).
        let mut saw_query_glyph = false;
        for (i, call) in paint2.iter().enumerate() {
            if let PaintCall::DrawParagraph { origin, .. } = call {
                if origin_in_query_band(*origin) {
                    saw_query_glyph = true;
                    assert!(
                        i > cover_idx,
                        "the opaque backdrop cover (op #{cover_idx}) must precede \
                         every query-band DrawParagraph; found a query glyph at op \
                         #{i} (origin.x={}) BEFORE the cover",
                        origin.x
                    );
                }
            }
        }

        // (b) OVERLAY PRESENCE: the overlay actually re-laid its query glyphs
        // this frame (it did not skip). Absent query glyphs = the overlay was
        // suppressed on the sliver frame (the mutation the AP#18 note names).
        assert!(
            saw_query_glyph,
            "OVERLAY REGRESSED: paint #2 must re-lay the query glyphs (a \
             query-band DrawParagraph) on the damage-sliver frame — the overlay \
             must repaint in full every painted frame. None found: the overlay \
             pass was suppressed on a partial frame (the G1 seam gated overlay \
             painting on damage — see the file banner's AP#18 mutation)."
        );

        // (c) OPACITY: re-assert the cover's paint is fully opaque — the
        // property that physically determines whether the repaint fully covers
        // prior pixels so 'ab' cannot bleed through 'cd'.
        let cover_paint = paint2[cover_idx]
            .fill_paint()
            .expect("cover op is a fill (selected as such)");
        assert!(
            paint_fully_opaque(cover_paint),
            "the per-paint backdrop cover over the query band must be FULLY \
             OPAQUE (Solid alpha 0xFF, or a gradient whose every stop is alpha \
             0xFF) so prior-frame query glyphs cannot show through; got \
             {cover_paint:?}"
        );
    });
}

/// Compilation witness — pin the public symbols this file depends on so an
/// accidental signature drift surfaces as a build error, not a silent skip.
#[allow(dead_code)]
fn _import_witness() {
    let _: fn() -> WindowId = || wid(1);
    let _: fn(u32) -> Color = Color::from_rgba_u32;
    let _: WidgetId = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
}
