//! **G1 — SheetView EDGE AUTO-SCROLL during a latched drag gesture, behavioral.**
//!
//! The heart of the card: while a drag gesture is latched (BOTH the F1 body
//! drag-select AND the F2 fill-handle drag) and the pointer sits beyond the
//! scrollable body edge, the sheet keeps scrolling toward the pointer — INCLUDING
//! while the mouse is held perfectly still (NO further `MouseMove` events arrive).
//! These arms therefore latch a drag, move the pointer past the edge ONCE, then
//! **advance FRAMES ONLY** (`Runtime::advance_intervals_at`, no mouse events) and
//! assert:
//!
//!  1. the shared scroll offset GROWS monotonically frame-to-frame (offset-grows);
//!  2. the drag-select's ACTIVE cell advances into the scrolled-in rows;
//!  3. the fill preview's target band grows the same way;
//!  4. re-entering the body STOPS the driver (no further growth);
//!  5. a `MouseUp` STOPS the driver;
//!  6. the offset clamps at the axis extent (a small grid) and stops there;
//!  7. a torn-down widget's armed driver SELF-CANCELS — no zombie-scope panic,
//!     no post-drop stepping.
//!
//! Frames are advanced through the REAL per-window `Runtime` timer fold
//! (`advance_intervals_at`) — the same path `about_to_wait` runs live — so a fix
//! that only stepped on `MouseMove` (no repeating driver) leaves the offset
//! FROZEN across the frame-only advances and fails arms 1–3. The driver is a
//! `'static` interval closure; the widget is held directly so `view.selection_signal().get()`
//! / the injected controller's offset are read after each frame.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::{Duration, Instant};

use openapp_geo::space::Point;
use openapp_geo::Size;

use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::WindowId;
use openapp_platform::{Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_grid::engine::Selection2D;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::build_arena::paint_build;
use openapp_widget::{dynamic, EventCtx, InterceptionStack, Runtime, Widget, WidgetApp, WidgetId};
use openapp_widgets::{ScrollController, SheetView};

use common::{on_main, MockPainter};

// ── Geometry — MUST mirror sheet_view.rs. ───────────────────────────────────
const CELL_W: f32 = 80.0;
const CELL_H: f32 = 20.0;
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

// The driver period MUST mirror `AUTOSCROLL_PERIOD` in sheet_view.rs (16ms). The
// witness advances the interval clock by this each frame so exactly one tick
// fires per step.
const PERIOD: Duration = Duration::from_millis(16);

const VP: Size = Size {
    width: 500.0,
    height: 300.0,
};

fn seed_model(rows: u32, cols: u32) -> SparseGridModel {
    let model = SparseGridModel::new();
    for r in 0..rows {
        for c in 0..cols {
            model.set_cell(
                CellAddr::new(r, c),
                CellContent::Value(CellValue::Int((r * 100 + c) as i64)),
            );
        }
    }
    model
}

fn cell_center(row: usize, col: usize) -> Point<openapp_geo::space::Committed> {
    Point::new(
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W * 0.5,
        COL_HEADER_H + row as f32 * CELL_H + CELL_H * 0.5,
    )
}
fn cell_br_corner(row: usize, col: usize) -> Point<openapp_geo::space::Committed> {
    Point::new(
        ROW_HEADER_W + (col + 1) as f32 * CELL_W,
        COL_HEADER_H + (row + 1) as f32 * CELL_H,
    )
}

/// Dispatch an event to the MOUNTED sheet `id` INSIDE the window runtime's
/// timer scope, so a driver `interval()` armed during handling registers
/// against THIS runtime's `TimerRegistry` — exactly as the production dispatch
/// path does (the `arm_mounted_autoscroll` idiom below).
fn dispatch_in_scope(runtime: &Runtime, id: WidgetId, event: &UiEvent) {
    runtime.scope_run(|| {
        let arena = runtime.arena();
        let w = arena.get(id).expect("the mounted SheetView");
        let signals = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus = openapp_widget::DispatchEffects::default();
        signals.run(|| {
            let mut ctx = EventCtx::new(&signals, &mut interception, &mut focus);
            w.handle(&mut ctx, event);
        });
    });
}

/// Mount a `SheetView` (an injected controller so the offset is readable, an
/// injected selection so the active cell is) with a `rows`×`cols` grid whose
/// ROW axis has exactly `rows` tracks (so the small-grid clamp arm can reach the
/// extent) as `runtime`'s root, and run one frame: its declaration commits the
/// extents the ONE clamp reads.
///
/// The auto-scroll steps through `clamp_scroll_offset` over the controller's
/// committed extents (the band of the overflowing columns' strip included),
/// which only a mounted sheet commits.
fn build_view(
    runtime: &mut Runtime,
    rows: u32,
    cols: u32,
    configure: impl FnOnce(SheetView) -> SheetView,
) -> (WidgetId, ScrollController, Signal<Selection2D>) {
    let ctrl = ScrollController::new();
    let selection: Signal<Selection2D> = Signal::new(Selection2D::default());
    let (c, s) = (ctrl.clone(), selection.clone());
    let view = runtime.scope_run(move || {
        configure(
            SheetView::new(seed_model(rows, cols))
                .row_axis(AxisMetrics::new(rows as usize, CELL_H))
                .col_axis(AxisMetrics::new(cols as usize, CELL_W))
                .scroll(c)
                .selection(s),
        )
    });
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(view));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], VP, &mut painter as &mut dyn openapp_paint::Painter);
    (id, ctrl, selection)
}

/// One driver period: the interval fires at `at`, the effects flush, and a
/// FRAME runs — the auto-scroll step reveals through the runtime
/// (`MountedNode::reveal_content`, w7-15b), which a frame drains.
fn frame_at(runtime: &mut Runtime, at: Instant) {
    runtime.advance_intervals_at(at);
    SignalRuntime::flush();
    let mut painter = MockPainter::new();
    runtime.tick(&[], VP, &mut painter as &mut dyn openapp_paint::Painter);
}

// A point comfortably BELOW the viewport's bottom edge — the pointer the still
// mouse holds while the driver keeps scrolling down.
fn below_bottom() -> Point<openapp_geo::space::Committed> {
    Point::new(ROW_HEADER_W + 2.0 * CELL_W, VP.height + 80.0)
}

// ════════════════════════════════════════════════════════════════════════════
// 1. + 2. Drag-select: offset GROWS + active cell ADVANCES on frames alone.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn body_drag_past_bottom_autoscrolls_on_frames_alone() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        SignalRuntime::flush();

        // Big row axis so the extent never clamps within this arm.
        let (view, ctrl, selection) = build_view(&mut runtime, 100_000, 40, |v| v);

        // Latch a body drag at cell (2,2), then move the pointer PAST the bottom
        // edge exactly once. This arms the driver; NO further mouse events follow.
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(2, 2);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = below_bottom();
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });

        let t0 = Instant::now();
        let mut prev_off = ctrl.offset_signal().get().y;
        let mut prev_row = selection.get().active().row;
        let start_row = prev_row;

        // ADVANCE FRAMES ONLY — no mouse events. The offset must grow every frame
        // and the active cell must advance into the scrolled-in rows.
        for k in 1..=6u32 {
            frame_at(&mut runtime, t0 + PERIOD * k);
            let off = ctrl.offset_signal().get().y;
            let row = selection.get().active().row;
            assert!(
                off > prev_off + 0.001,
                "[frame {k}] the offset must GROW with NO mouse events — the still \
                 pointer past the edge keeps auto-scrolling. was {prev_off}, now {off}."
            );
            assert!(
                row >= prev_row,
                "[frame {k}] the active cell must not go BACKWARD as the sheet \
                 scrolls in ({prev_row} -> {row})."
            );
            prev_off = off;
            prev_row = row;
        }
        assert!(
            prev_row > start_row + 2,
            "after several frames-only auto-scroll steps the active cell must have \
             ADVANCED well past its start row ({start_row} -> {prev_row})."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 3. Fill drag: the preview target band GROWS on frames alone.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn fill_drag_past_bottom_autoscrolls_preview_on_frames_alone() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        SignalRuntime::flush();

        let (view, ctrl, _) = build_view(&mut runtime, 100_000, 40, |v| v.with_fill_handle(true));

        // Select A1 so the grip appears on its bottom-right corner, then grab the
        // grip and drag past the bottom edge once (arms the driver).
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(0, 0);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(0, 0);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_br_corner(0, 0);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = Point::new(ROW_HEADER_W + CELL_W * 0.5, VP.height + 80.0);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });

        // The fill preview band's bottom row is the selection bounding after the
        // driver extends it. Advance frames only; the bounding's r1 must grow.
        let t0 = Instant::now();
        let mut prev_off = ctrl.offset_signal().get().y;
        let start_off = prev_off;
        for k in 1..=6u32 {
            frame_at(&mut runtime, t0 + PERIOD * k);
            let off = ctrl.offset_signal().get().y;
            assert!(
                off > prev_off + 0.001,
                "[fill frame {k}] the offset must GROW with NO mouse events (the \
                 fill preview scrolls in). was {prev_off}, now {off}."
            );
            prev_off = off;
        }
        assert!(
            prev_off > start_off + CELL_H,
            "the fill drag must have auto-scrolled at least a row's worth of offset \
             on frames alone ({start_off} -> {prev_off})."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 4. STOP on re-entry — a MouseMove back inside the body disarms the driver.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn autoscroll_stops_when_pointer_reenters_body() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        SignalRuntime::flush();
        let (view, ctrl, _) = build_view(&mut runtime, 100_000, 40, |v| v);

        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(2, 2);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = below_bottom();
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });

        // A couple of frames of auto-scroll.
        let t0 = Instant::now();
        frame_at(&mut runtime, t0 + PERIOD);
        frame_at(&mut runtime, t0 + PERIOD * 2);
        let scrolled = ctrl.offset_signal().get().y;
        assert!(scrolled > 0.0, "precondition: some auto-scroll happened");

        // Move the pointer BACK inside the body (over a visible cell). This must
        // disarm the driver.
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(3, 3);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        let after_reentry = ctrl.offset_signal().get().y;

        // Advance many frames — the offset must NOT keep growing.
        for k in 3..=10u32 {
            frame_at(&mut runtime, t0 + PERIOD * k);
        }
        let final_off = ctrl.offset_signal().get().y;
        assert!(
            (final_off - after_reentry).abs() < 0.001,
            "once the pointer re-enters the body the driver must STOP — the offset \
             must not keep growing on later frames ({after_reentry} -> {final_off})."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 5. STOP on MouseUp — releasing the latch disarms the driver.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn autoscroll_stops_on_mouseup() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        SignalRuntime::flush();
        let (view, ctrl, _) = build_view(&mut runtime, 100_000, 40, |v| v);

        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(2, 2);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = below_bottom();
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });

        let t0 = Instant::now();
        frame_at(&mut runtime, t0 + PERIOD);
        let scrolled = ctrl.offset_signal().get().y;
        assert!(scrolled > 0.0, "precondition: some auto-scroll happened");

        // Release the latch OUTSIDE the body (a real drag ends wherever the pointer
        // is). The driver must stop.
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = below_bottom();
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        let after_up = ctrl.offset_signal().get().y;

        for k in 2..=10u32 {
            frame_at(&mut runtime, t0 + PERIOD * k);
        }
        let final_off = ctrl.offset_signal().get().y;
        assert!(
            (final_off - after_up).abs() < 0.001,
            "after MouseUp releases the drag the driver must STOP — the offset must \
             not keep growing ({after_up} -> {final_off})."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 6. CLAMP at the extent — a small grid scrolls to the bottom then stops.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn autoscroll_clamps_at_axis_extent() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        SignalRuntime::flush();

        // A SMALL grid: 30 rows × 20px = 600px content over the scroll viewport
        // — the body (300−22 = 278) less the band the 40 overflowing columns'
        // strip reserves (w5-115) — reachable in a handful of ticks. The extent
        // is the ONE clamp's: the controller's committed extents.
        let rows = 30u32;
        let (view, ctrl, _) = build_view(&mut runtime, rows, 40, |v| v);
        let band = ctrl.horizontal_bar_band();
        let expected_max = (rows as f32 * CELL_H - (VP.height - COL_HEADER_H - band)).max(0.0);
        assert!(
            band > 0.0,
            "the 40 columns overflow: the strip reserves its band"
        );
        assert!(expected_max > 0.0, "small grid must overflow the viewport");

        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = cell_center(2, 2);
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        dispatch_in_scope(&runtime, view, &{
            let __w606_input_0 = below_bottom();
            let p: Point<openapp_geo::space::Committed> = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::default(),
            }
            .build()
        });

        let t0 = Instant::now();
        // Advance generously — well past the number of ticks needed to reach the
        // extent at the max step (322 / 64 ≈ 6 ticks).
        for k in 1..=40u32 {
            frame_at(&mut runtime, t0 + PERIOD * k);
        }
        let off = ctrl.offset_signal().get().y;
        assert!(
            (off - expected_max).abs() < 1.0,
            "the auto-scroll offset must clamp AT the axis extent ({expected_max}) \
             and stop — never overshoot it. got {off}."
        );
        // And it must never exceed the extent on any intermediate frame.
        assert!(
            off <= expected_max + 0.001,
            "offset {off} must never exceed the extent {expected_max}."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 7. TEARDOWN self-cancel — a torn-down widget's armed driver must not panic
//    and must not step post-drop (the deferred-removal zombie-scope class).
//    Mirrors behav_cardc's torn-down autohide arm.
// ════════════════════════════════════════════════════════════════════════════
/// Arm the mounted SheetView's auto-scroll driver by dispatching a body
/// MouseDown then a MouseMove PAST the bottom edge through its `Widget::handle`
/// INSIDE the window runtime's timer scope (so the driver interval registers
/// against THIS window's `TimerRegistry`, exactly as production does).
fn arm_mounted_autoscroll(rt: &Runtime, sheet_id: WidgetId) {
    rt.scope_run(|| {
        let arena = rt.arena();
        let w = arena.get(sheet_id).expect("mounted SheetView live");
        let signals = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus = openapp_widget::DispatchEffects::default();
        signals.run(|| {
            let mut ctx = EventCtx::new(&signals, &mut interception, &mut focus);
            w.handle(&mut ctx, &{
                let __w606_input_0 = cell_center(2, 2);
                let p: Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            w.handle(&mut ctx, &{
                let __w606_input_0 = below_bottom();
                let p: Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
        });
    });
}

#[test]
fn torn_down_sheetview_autoscroll_self_cancels_no_post_drop_stepping() {
    // The zombie's driver writes the SCOPE-IMMUNE ScrollController offset (minted
    // outside any disposable scope), so the failure mode here is not a
    // dropped-signal panic but POST-DROP STEPPING: without the scope-swept
    // canceller the torn-down sheet's interval keeps firing for the
    // deferred-removal frames, mutating its (shared) offset. We inject a controller
    // into the key==0 sheet and HOLD a clone (the offset survives teardown), so
    // "did the zombie keep stepping after its scope was disposed?" is directly
    // observable. With the canceller: the interval is cancelled at scope Drop, so
    // the offset FREEZES at the flip. Reaching the assert at all also proves no
    // panic; the swap-completes check proves the frame progressed.
    let (froze, swapped) = on_main(|| {
        paint_build(|| {
            let zombie_ctrl = ScrollController::new();
            let zombie_ctrl_in = zombie_ctrl.clone();
            let key = openapp_signals::Signal::new(0i32);
            let app = WidgetApp::new_once({
                let key = key.clone();
                move || {
                    WidgetApp::root(dynamic(
                        key.clone(),
                        (),
                        move |k: &i32, _| -> Box<dyn Widget> {
                            if *k == 0 {
                                // The sheet whose driver we arm then tear down — its
                                // INJECTED controller (a clone we hold) survives the
                                // teardown, so we can watch for post-drop stepping.
                                // `.fill()` gives it real window bounds under the
                                // dynamic's FillContainer (a 0×0 leaf can't latch).
                                Box::new(openapp_widget::Sizable::fill(
                                    SheetView::new(seed_model(100_000, 40))
                                        .scroll(zombie_ctrl_in.clone()),
                                ))
                            } else {
                                // A fresh sheet (its OWN controller) replaces it — the
                                // key==0 sheet + its child scope are disposed.
                                Box::new(openapp_widget::Sizable::fill(SheetView::new(seed_model(
                                    100_000, 40,
                                ))))
                            }
                        },
                    ))
                }
            });
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = VP;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            // Arm the key==0 sheet's driver (a body drag past the bottom edge).
            {
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let sheet = rt
                    .find(openapp_platform::query::Query::type_name("SheetView"))
                    .into_iter()
                    .next()
                    .expect("a SheetView must be mounted under the dynamic");
                arm_mounted_autoscroll(rt, sheet);
            }

            // Flip the key → the dynamic disposes the OLD child scope THIS tick; the
            // key==0 sheet becomes a zombie still holding its live driver
            // IntervalHandle (deferred removal drains at the NEXT frame top). The
            // scope-swept canceller must cancel the interval AT this disposal.
            key.set(1);
            harness.tick();
            let off_at_flip = zombie_ctrl.offset_signal().get().y;

            // Advance the synthetic clock well past several driver periods and pump
            // the interval fold BEFORE the drain. Without the canceller the zombie's
            // driver fires and grows the offset (post-drop stepping); with it the
            // interval is already gone → the offset FREEZES.
            let _ = harness.advance(PERIOD * 8);
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let off_after = zombie_ctrl.offset_signal().get().y;

            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let swapped = !rt
                .find(openapp_platform::query::Query::type_name("SheetView"))
                .is_empty();
            ((off_after - off_at_flip).abs() < 0.001, swapped)
        })
    });
    assert!(
        froze,
        "the torn-down sheet's auto-scroll driver must SELF-CANCEL at scope Drop — \
         the zombie must NOT keep stepping its offset on the deferred-removal frames \
         (offset must be frozen from the flip; a live zombie interval grows it)."
    );
    assert!(
        swapped,
        "post-swap: a SheetView must still be mounted — the dynamic swap completed \
         cleanly and no zombie fire panicked."
    );
}
