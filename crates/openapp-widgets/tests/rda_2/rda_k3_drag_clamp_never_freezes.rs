//! **Card K3 — the selection-drag arm CLAMPS, never freezes.**
//!
//! The runtime holds a native pointer capture for the whole
//! press→drag→release window, so every `MouseMove` reaches the pressed
//! `RichDocArea` even when the cursor is off the text, off the page card, or
//! outside the window. The dragging `MouseMove` arm used to write a caret only
//! when `caret_at_point` resolved `Some`, silently SKIPPING on `None` — which
//! strands the selection at the last tracked caret instead of tracking the
//! pointer. K3 routes the arm through a TOTAL resolver (`drag_caret_at`) that:
//!
//!   1. returns exactly `caret_at_point`'s result for every point that already
//!      resolves (no in-content drift — the paged drag-drift acceptance
//!      witnesses stay byte-identical), and
//!   2. on `None` clamps the point into the content bounds and re-resolves, and
//!      as a last resort anchors to the document start / end by the pointer's y.
//!
//! These witnesses assert the USER-VISIBLE invariant on the REAL production
//! path (dispatched pointer events + the public `selected_text` / caret /
//! resolver seams): a drag off the text in any direction keeps EXTENDING the
//! selection monotonically to the document edge and never sticks, in BOTH
//! continuous and paged modes; and — the load-bearing constraint — the drag
//! resolver returns the SAME caret as `caret_at_point` for every point that
//! already resolves, so no resolved drag position moves.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widgets_testkit::EditorProbeExt as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{EventResult, Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_text::{BytePos, DocCaret, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const WIN: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 30.0),
    size: Size {
        width: 520.0,
        height: 640.0,
    },
};

fn dispatch(scope: &SignalScope, w: &dyn Widget, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// Twelve short, distinct paragraphs — `selected_text` reveals exactly which
/// blocks a selection spans.
fn continuous_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    for i in 0..12 {
        m.push_paragraph(
            &format!("Paragraph {i:02} of the continuous doc."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
}

fn paged_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(400.0)
            .with_page_height(260.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(1)
            .with_column_gap(24.0)
    ));
    for i in 0..30 {
        m.push_paragraph(
            &format!("Paragraph {i:02} of the paged doc here."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting/querying, so the K3
// drag resolver is total over a widget the runtime laid out, exactly as the
// sibling `rda_paged_caret.rs` fixture does.
fn prepared_paint(area: &mut RichDocArea, bounds: Rect) -> common::MockPainter {
    let _bounds_source = common::prepare_widget_geometry(area, bounds);
    paint_into_mock(area, bounds)
}

// ── 1. Continuous: a drag far BELOW the content extends to the last block ────

#[test]
fn continuous_drag_far_below_tracks_to_last_block_and_never_sticks() {
    on_main(|| {
        let scope = SignalScope::new();
        let mut area = continuous_area();
        let _ = prepared_paint(&mut area, WIN);
        let last = area.model_rc_for_test().borrow().block_count() - 1;

        // Press well inside an early paragraph, near the right so there is text
        // to the left of the anchor.
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 120.0;
            let __w606_input_1 = WIN.origin.y + 70.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let anchor = area.probe().doc_caret();

        // Drag progressively further below the bottom edge; the caret block must
        // be NON-DECREASING (never jumps backward / sticks) and end at the last
        // block, and the selection must stay non-empty the whole way.
        let mut prev_block = anchor.block;
        for dy in [200.0, 600.0, 5_000.0, 500_000.0] {
            dispatch(&scope, &area, &{
                let __w606_input_0 = WIN.origin.x + 120.0;
                let __w606_input_1 = WIN.origin.y + WIN.size.height + dy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let c = area.probe().doc_caret();
            assert!(
                c.block >= prev_block,
                "dragging further below must not move the caret to an EARLIER block \
                 (was {prev_block}, now {} at +{dy}px)",
                c.block
            );
            assert!(
                area.selection_for_test().is_some(),
                "a drag below the text keeps a live selection (+{dy}px)"
            );
            prev_block = c.block;
        }
        assert_eq!(
            prev_block, last,
            "the deepest below-drag reaches the LAST block"
        );

        let text = area
            .handle()
            .selected_text()
            .expect("a below-drag selects text")
            .to_string();
        assert!(
            text.contains(&format!("Paragraph {last:02}")),
            "the selection reaches into the final paragraph (got {text:?})"
        );

        // Releasing outside the widget keeps the selection.
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 120.0;
            let __w606_input_1 = WIN.origin.y + WIN.size.height + 999.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert!(
            area.selection_for_test().is_some(),
            "releasing below the widget does not drop the selection"
        );
    });
}

// ── 2. Continuous: a drag far ABOVE the content extends to the first block ───

#[test]
fn continuous_drag_far_above_tracks_to_first_block() {
    on_main(|| {
        let scope = SignalScope::new();
        let mut area = continuous_area();
        let _ = prepared_paint(&mut area, WIN);

        // Press inside a LATER paragraph, then drag far above the top edge.
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 120.0;
            let __w606_input_1 = WIN.origin.y + 220.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let anchor = area.probe().doc_caret();
        assert!(anchor.block > 0, "anchor is not already the first block");

        let mut prev_block = anchor.block;
        for dy in [200.0, 5_000.0, 500_000.0] {
            dispatch(&scope, &area, &{
                let __w606_input_0 = WIN.origin.x + 120.0;
                let __w606_input_1 = WIN.origin.y - dy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let c = area.probe().doc_caret();
            assert!(
                c.block <= prev_block,
                "dragging further above must not move the caret to a LATER block \
                 (was {prev_block}, now {} at -{dy}px)",
                c.block
            );
            assert!(
                area.selection_for_test().is_some(),
                "an above-drag keeps a live selection"
            );
            prev_block = c.block;
        }
        assert_eq!(
            prev_block, 0,
            "the highest above-drag reaches the FIRST block"
        );
    });
}

// ── 3. Continuous: an x-overshoot past the line end reaches the line end ─────

#[test]
fn continuous_drag_x_overshoot_reaches_line_end() {
    on_main(|| {
        let scope = SignalScope::new();
        let mut area = continuous_area();
        let _ = prepared_paint(&mut area, WIN);

        // Press near the START of a paragraph, then overshoot far to the right
        // at the SAME y — the caret must ride to the END of that line, not stick.
        let y = WIN.origin.y + 120.0;
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 30.0;
            let __w606_input_1 = y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let anchor = area.probe().doc_caret();
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 200.0;
            let __w606_input_1 = y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let mid = area.probe().doc_caret();
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 500_000.0;
            let __w606_input_1 = y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let far = area.probe().doc_caret();

        assert_eq!(
            far.block, anchor.block,
            "x-overshoot stays on the anchor's line"
        );
        assert!(
            far.pos.0 >= mid.pos.0 && far.pos.0 > anchor.pos.0,
            "x-overshoot extends monotonically to the line end \
             (anchor {:?}, mid {:?}, far {:?})",
            anchor.pos,
            mid.pos,
            far.pos
        );
        // The line-end position is stable: overshooting further does not move it.
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 900_000.0;
            let __w606_input_1 = y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        assert_eq!(
            area.probe().doc_caret().pos.0,
            far.pos.0,
            "the line-end clamp is stable"
        );
    });
}

// ── 4. The load-bearing constraint: the drag resolver never MOVES a point
//        that `caret_at_point` already resolves (continuous AND paged). ──────

fn assert_resolver_agrees_over_grid(area: &RichDocArea) {
    // A grid spanning inside, the margins, and well off every edge.
    let xs = [
        WIN.origin.x - 300.0,
        WIN.origin.x + 4.0,
        WIN.origin.x + 120.0,
        WIN.origin.x + 260.0,
        WIN.origin.x + WIN.size.width - 4.0,
        WIN.origin.x + WIN.size.width + 300.0,
    ];
    let ys = [
        WIN.origin.y - 400.0,
        WIN.origin.y + 4.0,
        WIN.origin.y + 90.0,
        WIN.origin.y + 300.0,
        WIN.origin.y + WIN.size.height - 4.0,
        WIN.origin.y + WIN.size.height + 400.0,
    ];
    for &x in &xs {
        for &y in &ys {
            let p = openapp_geo::space::Point::new(x, y);
            if let Some(resolved) = area.caret_at_point_for_test(p) {
                assert_eq!(
                    area.drag_caret_at_for_test(p),
                    Some(resolved),
                    "the drag resolver must return caret_at_point's result verbatim \
                     wherever it resolves (at {p:?})"
                );
            }
            // Wherever caret_at_point resolves nothing, the drag resolver must
            // STILL yield a caret (totality — never a frozen skip) once painted.
            assert!(
                area.drag_caret_at_for_test(p).is_some(),
                "the drag resolver is total over a painted widget (at {p:?})"
            );
        }
    }
}

#[test]
fn drag_resolver_agrees_with_caret_at_point_continuous() {
    on_main(|| {
        let mut area = continuous_area();
        let _ = prepared_paint(&mut area, WIN);
        assert_resolver_agrees_over_grid(&area);
    });
}

#[test]
fn drag_resolver_agrees_with_caret_at_point_paged() {
    on_main(|| {
        let mut area = paged_area();
        let _ = prepared_paint(&mut area, WIN);
        assert_resolver_agrees_over_grid(&area);
    });
}

// ── 5. Paged: a drag off the card keeps clamping (no behavior change). ───────

#[test]
fn paged_drag_off_card_still_clamps_to_the_document() {
    on_main(|| {
        let scope = SignalScope::new();
        let mut area = paged_area();
        let _ = prepared_paint(&mut area, WIN);
        let last = area.model_rc_for_test().borrow().block_count() - 1;

        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 200.0;
            let __w606_input_1 = WIN.origin.y + 60.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        // Off the card entirely, far below.
        dispatch(&scope, &area, &{
            let __w606_input_0 = WIN.origin.x + 200.0;
            let __w606_input_1 = WIN.origin.y + 500_000.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let below = area
            .handle()
            .selected_text()
            .expect("a paged below-drag keeps a selection")
            .to_string();
        assert!(
            below.contains(&format!("Paragraph {last:02}")),
            "the paged below-drag reaches the final paragraph (got {below:?})"
        );
    });
}

// ── 6. The last-resort fallback: doc START above / doc END below. ────────────

#[test]
fn doc_edge_fallback_resolves_start_above_and_end_below() {
    on_main(|| {
        let mut area = continuous_area();
        let _ = prepared_paint(&mut area, WIN);
        let m = area.model_rc_for_test();
        let last = m.borrow().block_count() - 1;

        let above = area
            .doc_edge_caret_by_y_for_test(openapp_geo::space::Point::new(
                WIN.origin.x + 100.0,
                WIN.origin.y + 10.0,
            ))
            .expect("painted");
        assert_eq!(
            above,
            m.borrow().clamp(DocCaret {
                block: 0,
                pos: BytePos(0)
            }),
            "the top half resolves to the document START"
        );

        let below = area
            .doc_edge_caret_by_y_for_test(openapp_geo::space::Point::new(
                WIN.origin.x + 100.0,
                WIN.origin.y + WIN.size.height - 10.0,
            ))
            .expect("painted");
        assert_eq!(
            below,
            m.borrow().clamp(DocCaret {
                block: last,
                pos: BytePos(usize::MAX),
            }),
            "the bottom half resolves to the document END"
        );
        assert_eq!(
            below.block, last,
            "the END fallback lands on the last block"
        );
    });
}
