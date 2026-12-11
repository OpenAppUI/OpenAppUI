//! **V02-A live-class proof — a Cmd+V paste into a `SheetView` mounted in a
//! real `Runtime` PAINTS the pasted value on the very next tick, under
//! engaged partial repaint.**
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! This is the owner's exact live repro reduced to a harness: click a
//! source cell, `Cmd+C`, click a target cell, `Cmd+V`, then tick ONCE
//! with partial repaint engaged. `SheetView` is an IMMEDIATE-MODE leaf —
//! its `paint` walks the `SparseGridModel` directly.
//!
//! ════════════════════════════════════════════════════════════════════
//! Model-owned publication (docs/model-publication-plan.md)
//! ════════════════════════════════════════════════════════════════════
//!
//! RE-POINTED for model-owned publication. Before that wave SheetView's
//! repaint was driven by a `GridChange` subscription firing
//! `mark_pending_paint_for(owner)` (plus a paste key-bind broadcast),
//! with ZERO arena widgets dirtied — the old D3 subscription boundary.
//! `docs/model-publication-plan.md` DELIBERATELY removed that captured-
//! window paint listener: `SparseGridModel` now owns reactive publication
//! through `ModelReactivity`, and SheetView's FRAME-1 paint subscribes the
//! model's content channel via its ordinary tracked `model.cell()` reads
//! (under the runtime's per-window widget-tracking + subscription-owner
//! scopes). The paste's `set_cell` publishes that channel, so the window
//! owes its repaint through the per-window WIDGET-DIRTY channel
//! (`owner_has_pending_widget_dirty`) — the SheetView's own arena node is
//! marked paint-dirty by the flushed signal write, which produces a
//! non-empty `DamageSet` over its bounds. The paste tick therefore repaints
//! and PAINTS the pasted cell's text through the runtime's NORMAL
//! dirty-widget path — no re-introduced subscription adapter, and the
//! end-to-end behaviour (the pasted value appears on the next tick) is
//! unchanged from the owner's repro.
//!
//! ════════════════════════════════════════════════════════════════════
//! What the assertion proves
//! ════════════════════════════════════════════════════════════════════
//!
//! The paste tick is rendered into a FRESH `MockPainter`; the assertion
//! is on REAL painted output: a `draw_paragraph` whose `glyph_count`
//! equals the pasted text's length, positioned in the TARGET row's band.
//! Pre-fix that painter is empty (idle-skip); post-fix it carries the
//! pasted label. A sanity arm first confirms a no-interaction idle tick
//! still paints nothing (the skip is intact for genuinely-idle frames).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ── Geometry constants — MUST mirror sheet_view.rs. ─────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

const VIEWPORT: Size = Size {
    width: 500.0,
    height: 300.0,
};

const PASTED: &str = "ZZPASTE"; // 7 chars — a glyph_count no header label shares.

/// Pointer position at the center of body cell `(row, col)` at scroll origin.
fn cell_center(row: usize, col: usize) -> (f32, f32) {
    (
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W / 2.0,
        COL_HEADER_H + row as f32 * cell_h() + cell_h() / 2.0,
    )
}

// ── event dispatch helpers (the sheet-test idiom). ──────────────────────
fn dispatch<W: Widget + ?Sized>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

#[test]
fn cmd_v_paste_paints_the_pasted_value_on_the_next_tick() {
    on_main(|| {
        // Engaged partial repaint is the crate default; assert no stray override
        // from a sibling test leaked into this process.
        assert_eq!(
            openapp_env::var_os("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT"),
            None,
            "this proof requires the engaged (default) partial-repaint path"
        );

        let scope = SignalScope::new();
        scope.run(|| {
            // Source model: cell (0,0) holds the value we will copy.
            let model = SparseGridModel::new();
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text(PASTED.to_string())),
            );
            let view = SheetView::new(model);

            let window = WindowId::from_raw(NonZeroU64::new(770).unwrap());
            let owner = window.raw().get();
            let mut runtime = Runtime::new(window);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(view));
            runtime.set_root(root_id);

            // Frame 1: fresh insert → all-dirty → full paint. Establishes the
            // SheetView's last_paint_bounds (needed for hit-testing the clicks),
            // arms the idle-skip fingerprint, AND — under the runtime's per-window
            // widget-tracking + subscription-owner scopes — subscribes the
            // model's content channel via SheetView's tracked `model.cell()`
            // reads (the model-owned publication seam, docs/model-publication-plan.md;
            // there is no `register_children` subscription any more).
            {
                let mut p = MockPainter::new();
                runtime.tick(&[], VIEWPORT, &mut p);
                assert!(
                    p.paragraph_records()
                        .iter()
                        .any(|r| r.glyph_count == PASTED.len() as u32),
                    "frame 1 (all-dirty) must paint the SOURCE cell's label"
                );
            }

            // w5-115 — the sheet's first commit states the band its horizontal
            // bar reserves (its columns overflow), a layout-affecting fact its
            // natural height reads: the next frame re-measures once. The idle
            // sanity runs after that settle frame.
            {
                let mut p = MockPainter::new();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // Frame 2 — SANITY: a genuinely-idle tick (no interaction, no owed
            // mark) still idle-skips → paints NO widget content. Pins that the
            // fix does NOT blanket-disable the steady-idle skip for a SheetView
            // window; the empty-damage frame must PAINT only when a debt is owed.
            {
                let sub = openapp_trace::TestSubscriber::install();
                let mut p = MockPainter::new();
                assert!(
                    !openapp_signals::SignalRuntime::owner_has_pending_paint(owner),
                    "pre-condition: an idle frame owes no pending paint"
                );
                runtime.tick(&[], VIEWPORT, &mut p);
                let idle_skips = sub
                    .subscriber()
                    .records()
                    .iter()
                    .filter(|r| {
                        r.kind == openapp_trace::TraceKind::Event && r.name == "paint::idle_skip"
                    })
                    .count();
                drop(sub);
                assert_eq!(
                    idle_skips, 1,
                    "a genuinely-idle SheetView tick must idle-skip exactly once"
                );
                assert!(
                    p.paragraph_records().is_empty(),
                    "the idle tick must paint NO cell labels — paragraphs = {}",
                    p.paragraph_records().len()
                );
            }

            with_mock_backend(|| {
                // Drive the owner's repro directly against the mounted widget
                // (SheetView does not self-focus, so KeyDown would not route
                // through the Runtime's focus manager). The clicks resolve
                // against the last_paint_bounds established by frame 1; the
                // copy/paste hit the mock clipboard; the paste's set_cell fires
                // the GridChange subscription's mark_pending_paint_for(owner) and
                // the key-bind's broadcast — with NO arena widget dirtied.
                {
                    let arena = runtime.arena();
                    let w = arena.get(root_id).expect("root mounted");
                    let (sx, sy) = cell_center(0, 0);
                    assert_eq!(
                        dispatch(&scope, w, &{
                            let __w606_input_0 = sx;
                            let __w606_input_1 = sy;
                            let x: f32 = __w606_input_0;
                            let y: f32 = __w606_input_1;

                            openapp_platform::input_recipe::MouseDown {
                                pos: openapp_geo::space::Point::new(x, y),
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }
                            .build()
                        }),
                        EventResult::Handled,
                        "clicking the source cell selects it"
                    );
                    assert_eq!(
                        dispatch(&scope, w, &{
                            let __w606_input_0 = "c";
                            let c: &str = __w606_input_0;
                            openapp_platform::input_recipe::KeyDown {
                                key: Key::Character(c.to_string()),
                                modifiers: Modifiers::NONE.with_accelerator(true),
                                repeat: false,
                            }
                            .build()
                        }),
                        EventResult::Handled,
                        "Cmd+C copies the source selection"
                    );
                    let (tx, ty) = cell_center(3, 0);
                    assert_eq!(
                        dispatch(&scope, w, &{
                            let __w606_input_0 = tx;
                            let __w606_input_1 = ty;
                            let x: f32 = __w606_input_0;
                            let y: f32 = __w606_input_1;

                            openapp_platform::input_recipe::MouseDown {
                                pos: openapp_geo::space::Point::new(x, y),
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }
                            .build()
                        }),
                        EventResult::Handled,
                        "clicking the target cell selects it"
                    );
                    assert_eq!(
                        dispatch(&scope, w, &{
                            let __w606_input_0 = "v";
                            let c: &str = __w606_input_0;
                            openapp_platform::input_recipe::KeyDown {
                                key: Key::Character(c.to_string()),
                                modifiers: Modifiers::NONE.with_accelerator(true),
                                repeat: false,
                            }
                            .build()
                        }),
                        EventResult::Handled,
                        "Cmd+V pastes at the target (writes model (3,0))"
                    );
                    // arena Ref dropped here, before the &mut runtime tick below.
                }

                // Confirm this window now OWES a repaint through the
                // model-owned publication channel — the debt the owed-frame
                // repaint will read and act on.
                //
                // RE-POINTED for model-owned publication
                // (docs/model-publication-plan.md, "Scope and removals" →
                // SheetView's "captured-window paint listener" removed;
                // model-publication-report.md: "Sheet's ... mounted model
                // subscription are gone"). Before that wave the paste's
                // `set_cell` fired a `GridChange` subscription that called
                // `mark_pending_paint_for(owner)`, so this window owed the
                // repaint through `owner_has_pending_paint`. The plan
                // DELIBERATELY removed that adapter: `SparseGridModel` now owns
                // reactive publication and SheetView's frame-1 paint subscribed
                // the model's content channel (a tracked `model.cell()` read
                // under this window's subscription-owner scope). The paste's
                // `set_cell` publishes that channel, so the window owes its
                // repaint through the per-window WIDGET-DIRTY channel
                // (`owner_has_pending_widget_dirty`), NOT the retired
                // `mark_pending_paint_for` / `owner_has_pending_paint` path —
                // `hpp` is now `false` by design. The owed-frame full-window
                // repaint below then paints the pasted cell all the same
                // (the end-to-end behaviour is unchanged).
                assert!(
                    openapp_signals::SignalRuntime::owner_has_pending_widget_dirty(owner),
                    "after the paste, this window must owe a repaint through the model-owned \
                     publication channel — set_cell published the content channel the frame-1 \
                     paint subscribed, so owner_has_pending_widget_dirty(owner) is true (the \
                     per-window wake that replaces the removed mark_pending_paint_for adapter; \
                     docs/model-publication-plan.md)"
                );

                // THE WITNESS TICK — one tick, empty platform events, partial
                // repaint engaged. Pre-fix: empty damage + stable fingerprint →
                // idle-skip → nothing painted. Post-fix: the owed debt forces a
                // full-window repaint that paints the pasted cell.
                let mut paste_painter = MockPainter::new();
                runtime.tick(&[], VIEWPORT, &mut paste_painter);

                // The pasted label must have painted in the TARGET row's band.
                let row3_top = COL_HEADER_H + 3.0 * cell_h();
                let row3_bot = COL_HEADER_H + 4.0 * cell_h();
                let painted_target = paste_painter.paragraph_records().iter().any(|r| {
                    r.glyph_count == PASTED.len() as u32
                        && r.origin.y >= row3_top - cell_h()
                        && r.origin.y <= row3_bot + cell_h()
                });
                assert!(
                    painted_target,
                    "the owed paste tick must PAINT the pasted label in the target \
                     row band [{row3_top}, {row3_bot}] — paragraph records = {:?}",
                    paste_painter
                        .paragraph_records()
                        .iter()
                        .map(|r| (r.origin.y, r.glyph_count))
                        .collect::<Vec<_>>()
                );
            });
        });
    });
}
