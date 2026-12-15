//! **Phase 6.7 — FB3 ghost-free damage: a query change contributes a real,
//! BAR-SCOPED damage rect on a partial-repaint frame (ghost-free repaint).**
//!
//! ## TIGHTENED to the behavioral form (phase6.7 p6-7-31)
//!
//! This file was authored as an `is_red = false` coverage seam (a clean
//! behavioral RED was infeasible while the find bar was a non-arena
//! `Option<Box<dyn FindBarOverlay>>` painted in a dedicated pass outside the
//! arena — it contributed NOTHING to the `DamageSet` pipeline, so a query
//! `Signal::set` produced a frame with no rect anywhere near the bar). The
//! Stage-1 arena conversion (p6-7-10 mount + p6-7-12 special-pass deletion +
//! this card's FindBarBody-paints-through-popup-overlay) supplies that
//! per-widget damage channel, so **seam (B) is now driven to its behavioral
//! partial-repaint query-change form** (`fb3_query_change_damages_only_the_bar_
//! on_a_partial_repaint_frame`): a query change flips the find-bar body's
//! `paint_dirty`, and `compute_damage_set` contributes
//! `self.bounds.get(body_id) == compute_bar_rect(viewport)`, so the committed
//! partial-repaint clip set both COVERS and is SCOPED TO the bar — the
//! multi-clip clears exactly the bar's pixels before repaint and new-query
//! glyphs cannot accumulate over old-query glyphs.
//!
//! ## What the two tests assert GREEN (mutation-resistant + behavioral)
//!
//! Driving the REAL production path — surface via `dispatch_event(cmd_f)`, then
//! mutate the query via `dispatch_event(TextInput)`, then `Runtime::tick`
//! production frames:
//!
//!  (A) **MockPainter op-stream** (`fb3_seam_query_change_backdrop_fill_covers_
//!      bar_bounds`). The bar's backdrop fill (`FindBar::paint`) is emitted as a
//!      `FillRect`/`FillRrect` whose bounding rect COVERS
//!      `compute_bar_rect(viewport)` (replicated locally from the stable layout
//!      constants). Pins the bar geometry the damage rect must cover, with a
//!      real geometrically-known paint target.
//!
//!  (B) **committed damage sidecar — BEHAVIORAL partial-repaint frame**
//!      (`fb3_query_change_damages_only_the_bar_on_a_partial_repaint_frame`).
//!      After two steady frames (past the first-after-layout FULL repaint) a
//!      query change runs ONE MORE frame, and `last_damage_rects_for_test()`'s
//!      union both COVERS the bar's shadow-inflated bounds AND is CONTAINED IN
//!      them — a bar-scoped partial-repaint frame, NOT a whole-window fallback.
//!      The committed rect is the bar rect grown by the three-sigma drop-shadow halo
//!      (`overlay_paint_overflow`, `runtime.rs` inflation) = `(345,-28) 486×122`
//!      at an 800×600 viewport, NOT the bare `400×36` fill rect.
//!
//! ## The mutation that flips these RED (DO NOT band-aid around it)
//!
//! - Revert the FindBarBody overlay-paint tracking guard / the commit-the-bar-
//!   rect-to-`self.bounds` divergence in `runtime.rs` → the query `Signal::set`
//!   marks no widget `paint_dirty` → the query-change frame produces an EMPTY
//!   damage set (idle-skip) or a whole-window fallback → (B)'s SCOPED arm fails.
//! - Restore the special non-arena FindBar paint pass (the bar leaves
//!   `id_to_slot`) → no per-widget damage rect → (B) fails.
//! - Break the bar geometry so the backdrop op no longer covers
//!   `compute_bar_rect` (anchor drift, wrong `BAR_WIDTH`/`MARGIN`) → (A) fails.
//! These are the precise plumbing facts FB3's ghost-free closure relies on.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md` (card FB3 / p6-7-31).
//! Sibling landed witnesses that MUST stay GREEN:
//! `crates/openapp-widgets/tests/misc_20/find_bar_live_target_search.rs` (the 8).
//! AP#18: a revert of the find-bar overlay-paint tracking guard / the
//! commit-the-bar-rect-to-`self.bounds` divergence in `runtime.rs` re-opens the
//! no-damage-on-query-change gap and flips the SCOPED arm of seam (B) RED.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

// ── Stable find-bar layout constants (replicated). ──────────────────────────
//
// `compute_bar_rect` is private to `openapp-widgets`; these mirror
// `crates/openapp-widgets/src/find_bar.rs` (top-right anchor):
//   BAR_WIDTH  = 400  (find_bar.rs:834; bumped 360→400, phase6.7 round 6),
//   BAR_HEIGHT = 36   (find_bar.rs:839; bumped 32→36),
//   MARGIN     = 12   (find_bar.rs:1019).
// If those constants move, observable (A) below catches the drift (the recorded
// backdrop rect no longer matches), which is the point — the bar geometry the
// damage rect must cover is exactly this rect.
const BAR_WIDTH: f32 = 400.0;
const BAR_HEIGHT: f32 = 36.0;
const MARGIN: f32 = 12.0;

/// Three standard deviations of the 14px Gaussian blur, plus one AA pixel.
/// The shadow offset is 3px down, so top/bottom reach differs by 6px.
/// Keep this independently calculated expectation: a full-window repaint must
/// still fail the scoped-damage assertion.
const BAR_SHADOW_OVERFLOW: f32 = 3.0 * 14.0 + 1.0;
const BAR_SHADOW_OFFSET_Y: f32 = 3.0;

/// Local replica of `find_bar::compute_bar_rect(viewport)` — the top-right
/// anchored bar rect the backdrop FILL op paints (bare, un-inflated). Seam (A)
/// asserts a backdrop fill covers THIS rect.
fn expected_bar_rect(viewport: Rect) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            viewport.origin.x + viewport.size.width - BAR_WIDTH - MARGIN,
            viewport.origin.y + MARGIN,
        ),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// The bar rect INFLATED by [`BAR_SHADOW_OVERFLOW`] and shifted down by the shadow offset — the shape of
/// the committed DAMAGE rect for the bar on a partial-repaint frame (the fill
/// paints the bare pill; the damage rect includes the shadow halo so a repaint
/// clears the blurred drop-shadow too). For an 800×600 viewport this is
/// `(345, -28)` `486 × 122`. Seam (B) asserts the damage union both COVERS this
/// and is SCOPED TO it (a whole-window fallback would cover but not be
/// contained).
fn expected_damage_rect(viewport: Rect) -> Rect {
    let bar = expected_bar_rect(viewport);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bar.origin.x - BAR_SHADOW_OVERFLOW,
            bar.origin.y - BAR_SHADOW_OVERFLOW + BAR_SHADOW_OFFSET_Y,
        ),
        size: Size {
            width: bar.size.width + 2.0 * BAR_SHADOW_OVERFLOW,
            height: bar.size.height + 2.0 * BAR_SHADOW_OVERFLOW,
        },
    }
}

/// `outer` fully contains `inner` (with `tol` slack on every edge to absorb
/// rounding / AA at the boundary).
// Independent fixed-canvas oracle; compare coordinates without producing a retagged rectangle.
fn covers<A, B>(
    outer: openapp_geo::space::Rect<A>,
    inner: openapp_geo::space::Rect<B>,
    tol: f32,
) -> bool {
    outer.origin.x <= inner.origin.x + tol
        && outer.origin.y <= inner.origin.y + tol
        && outer.origin.x + outer.size.width + tol >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + tol >= inner.origin.y + inner.size.height
}

/// Two rects overlap (used to find the backdrop op among the recorded calls).
fn intersects<A, B>(a: openapp_geo::space::Rect<A>, b: openapp_geo::space::Rect<B>) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────
//
// Every #[test] touches the main-thread-pinned openapp-signals runtime
// (`Signal::set` from `set_search_query`), but cargo runs each test on its own
// fresh OS thread → the 2nd test panics at the §4.3 thread-affinity assert.
// Routing all bodies through one persistent worker thread serializes them onto
// a single thread (the documented openapp-widgets signal-test pattern).

use openapp_widgets_testkit::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Fresh per-window runtime with one `TextField` root (a Findable so Cmd+F has
/// a live target), laid out at [`VIEWPORT`].
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// GREEN seam (A): with the bar surfaced and the query mutated through the live
/// dispatcher path, the production paint pass emits a backdrop fill that COVERS
/// the bar bounds. Pins that the future damage rect has a real, known paint
/// target at `compute_bar_rect(viewport)`.
#[test]
fn fb3_seam_query_change_backdrop_fill_covers_bar_bounds() {
    on_main(|| {
        let (mut runtime, _id) = make_runtime_with_text_field(wid(6731), "hello world hello");

        // Surface the bar via the real Cmd+F dispatcher path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "Cmd+F must surface the find bar (precondition)"
        );

        // Mutate the query through the LIVE D1 dispatcher arm (runtime.rs:5219).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "hello";
            let s: &str = __w606_input_0;

            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        {
            let view = runtime
                .find_bar_view()
                .expect("bar still surfaced after a query keystroke");
            assert_eq!(
                view.current_search_query(),
                "hello",
                "the TextInput dispatcher arm must have driven the production query-change path"
            );
        }

        // Run ONE production frame; record the op-stream.
        let mut painter = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut painter);

        let viewport = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: VIEWPORT,
        };
        let bar = expected_bar_rect(viewport);

        // Among the recorded fills, the bar's backdrop is the one overlapping the
        // top-right bar region; assert at least one such fill COVERS the bar.
        let covering = painter
            .rect_fill_calls()
            .filter(|(rect, _)| intersects(*rect, bar))
            .any(|(rect, _)| covers(rect, bar, 2.0));

        assert!(
            covering,
            "no recorded backdrop fill covers the find-bar bounds {bar:?}; the bar \
         must paint a backdrop over its whole rect so a repaint can fully cover \
         prior pixels. Recorded fills overlapping the bar region: {:?}",
            painter
                .rect_fill_calls()
                .filter(|(rect, _)| intersects(*rect, bar))
                .map(|(rect, _)| rect)
                .collect::<Vec<_>>(),
        );
    });
}

/// **TIGHTENED behavioral seam (B) — phase6.7 p6-7-31.** The Stage-1 arena
/// conversion (p6-7-10 mount + p6-7-12 special-pass deletion + this card's
/// FindBarBody-paints-through-popup-overlay) supplies the per-widget damage
/// channel, so the seam is now driven to its **behavioral partial-repaint
/// query-change** form (the form the original `is_red=false` seam recorded as
/// the future tightening, lines 298-303 of the planning doc):
///
///   1. surface the bar via `dispatch_event(cmd_f)` + seed a query,
///   2. drive TWO steady frames so the next frame is NOT the first-after-layout
///      FULL repaint (the first paint after layout damages the whole window —
///      it would trivially cover ANY rect and is NOT a partial-repaint frame),
///   3. mutate the query through the production TextInput path,
///   4. run ONE MORE frame — a PARTIAL-repaint query-change frame,
///   5. assert the committed damage union both **COVERS** the bar's shadow-
///      inflated bounds AND is **SCOPED TO** them (contained within
///      `compute_bar_rect` grown by the three-sigma shadow footprint + slack).
///
/// The SCOPED arm is the load-bearing tightening: a full-window fallback rect
/// (the pre-conversion behavior, where the bar contributed NO per-widget damage
/// so the frame fell back to a whole-window repaint) COVERS the bar but is NOT
/// contained in its 486×122 shadow-inflated rect, so it FAILS the scoped
/// assertion. Only a genuine bar-scoped partial-repaint frame — produced when
/// the find-bar body's `paint_dirty` flips on the query `Signal::set` and
/// `compute_damage_set` contributes `self.bounds.get(body_id)` inflated by
/// `overlay_paint_overflow` (= `compute_bar_rect` grown by the three-sigma shadow footprint) —
/// passes both arms. This is the band-aid-immune proof that the query change
/// clears exactly the bar region + its shadow halo (ghost-free repaint).
///
/// AP#18: revert the FindBarBody overlay-paint-tracking guard (or the
/// commit-the-bar-rect-to-`self.bounds` divergence) in `runtime.rs` → the query
/// `Signal::set` marks no widget `paint_dirty` → the query-change frame
/// produces an EMPTY damage set (idle-skip) or falls back to a whole-window
/// rect → the SCOPED assertion re-REDs.
#[test]
fn fb3_query_change_damages_only_the_bar_on_a_partial_repaint_frame() {
    on_main(|| {
        assert!(
            openapp_paint::partial_repaint_engaged(),
            "partial repaint must be engaged for the damage sidecar to be meaningful"
        );

        // U4-13 paints document matches reactively. Neither query below matches
        // this document: isolate bar-only damage, retaining both strict bounds arms.
        let (mut runtime, _id) = make_runtime_with_text_field(wid(6732), "unmatched document");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        // Seed an initial query so the change below is a real edit (not the
        // empty→non-empty first write) and the bar already has steady pixels.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "hello";
            let s: &str = __w606_input_0;

            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });

        let viewport = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: VIEWPORT,
        };
        // The committed damage rect is the bar rect INFLATED by the drop-shadow
        // halo (`overlay_paint_overflow` = 43px halo shifted 3px down), NOT the bare bar
        // rect the backdrop fill paints. Assert both covers arms against the
        // inflated rect = (345, -28) 486 × 122.
        let bar = expected_damage_rect(viewport);

        // STEADY frame 1 — the first paint after layout is a FULL repaint (single
        // whole-window rect). We must get PAST it so the assertion frame is a real
        // partial-repaint frame, not the trivially-covering full repaint.
        let mut painter = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut painter);

        // STEADY frame 2 — no dirty widgets ⇒ idle-skip ⇒ an EMPTY damage set. This
        // confirms the steady state contributes no damage (and that the next frame's
        // damage is attributable solely to the query change).
        let mut painter2 = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut painter2);
        assert!(
            runtime.last_damage_rects_for_test().is_empty(),
            "a steady frame (no edits) must idle-skip to an EMPTY damage set; got {:?}",
            runtime.last_damage_rects_for_test()
        );

        // QUERY CHANGE through the production path — flips the find-bar body's
        // `paint_dirty` (the overlay-paint tracking guard subscribed the body to
        // the query `Signal`).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "X";
            let s: &str = __w606_input_0;

            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        {
            let view = runtime
                .find_bar_view()
                .expect("bar still surfaced after a query keystroke");
            assert_eq!(
                view.current_search_query(),
                "helloX",
                "the production query-change path must have run"
            );
        }

        // ONE MORE frame — the PARTIAL-repaint query-change frame under assertion.
        let mut painter3 = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut painter3);

        let rects = runtime.last_damage_rects_for_test();
        assert!(
            !rects.is_empty(),
            "the query-change frame must contribute a damage rect over the bar — \
         the find-bar body's `paint_dirty` must reach `compute_damage_set`"
        );

        let union = rects
            .iter()
            .copied()
            .reduce(|a, b| {
                let min_x = a.origin.x.min(b.origin.x);
                let min_y = a.origin.y.min(b.origin.y);
                let max_x = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
                let max_y = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
                openapp_geo::space::Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
            })
            .expect("non-empty damage set has a union");

        // (i) COVERS — the bar region (plus its shadow halo) is fully damaged so
        //     the repaint reaches every prior-query glyph AND the blurred shadow.
        assert!(
            covers(union, bar, 2.0),
            "committed damage union {union:?} must COVER the find-bar shadow-\
         inflated bounds {bar:?} on the partial-repaint query-change frame"
        );
        // (ii) SCOPED — the damage is the BAR's own shadow-inflated rect, NOT a
        //      whole-window fallback. A full-window rect covers the bar but is not
        //      contained in the 486×122 inflated rect; only the genuine
        //      partial-repaint frame (body `paint_dirty` → `bounds.get(body_id)`
        //      inflated by `overlay_paint_overflow`) passes. This is the
        //      tightening that distinguishes "ghost-free partial repaint" from a
        //      brute-force whole-window repaint.
        assert!(
            covers(bar, union, 2.0),
            "committed damage union {union:?} must be SCOPED TO the bar's \
         shadow-inflated bounds {bar:?} on a partial-repaint query-change frame \
         (a whole-window fallback rect would cover the bar but NOT be contained \
         in the inflated rect). The query change must damage exactly the bar's \
         own bounds plus its three-sigma shadow halo."
        );
    });
}
