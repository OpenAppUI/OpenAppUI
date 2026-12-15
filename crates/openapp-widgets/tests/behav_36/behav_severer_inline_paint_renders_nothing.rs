//! ════════════════════════════════════════════════════════════════════════════
//!  ⛔ INTENTIONAL RED — EXPECTED TO FAIL until phase7.3-arena-ownership `p7-3-04b`
//! ════════════════════════════════════════════════════════════════════════════
//!
//! **Painting an UNREGISTERED composite child must render NOTHING.**
//!
//! # The debt this pins (architectural_debt.md Entry 1 · T2-4)
//!
//! `Row`/`Column`/`Stack`/`Container::paint` each carry a *dual-mode inline-paint
//! fallback*: when they hold inline children that were NEVER registered into an
//! arena (`child_ids` empty, `children` non-empty) they solve an ephemeral
//! detached flex and paint the children anyway. Re-derived on the post-fold tree:
//!
//!   - `row.rs:296`     → `crate::flex_helper::paint_inline_children_flex`
//!   - `column.rs:393`  → same helper
//!   - `stack.rs:198`   → same family
//!   - `flex_helper.rs:646` `paint_inline_children_flex` → `LayoutCtx::with_detached`
//!     (`layout.rs`) → the bare `child.paint(ctx, child_bounds)` at `flex_helper.rs:694`
//!
//! That fallback is what lets a **severer** — a widget that owns its body by
//! value and inline-paints it via a bare `body.paint(ctx, bounds)` without ever
//! calling `WidgetArena::insert_dyn` — render a composite body while every
//! arena-keyed hook (reactive swap, findable, text-model, drop-target,
//! self-repaint) stays severed (see `behav_*_arena_severance.rs`). The gesture
//! renders, so the severance is silent.
//!
//! # Why RED today
//!
//! The in-test `InlineRowSeverer` fixture owns a COMPOSITE `Row`
//! (`row().child(spacer()).child(container(text).background(BUBBLE_FILL))`) and
//! paints it via the pre-fix severer gesture — a bare `self.row.paint(ctx,
//! bounds)`. The `Row` is never registered, so `child_ids` is empty and the
//! `row.rs:296` fallback fires: it solves the flex and paints the bubble → the
//! `MockPainter` records ≥1 visible fill/paragraph inside the row bounds. The
//! assertion "renders NOTHING" (`== 0`) therefore FAILS. This is the genuine
//! downstream observable off `MockPainter` vector capture — not a return value,
//! trace, or flag.
//!
//! # What greens it — `p7-3-04b`
//!
//! Card `p7-3-04b` removes the `child_ids.is_empty() && !children.is_empty()`
//! fallback branches from `Row`/`Column`/`Stack`/`Container::paint`. After that,
//! `Row::paint` on an unregistered composite falls through to the registered-case
//! no-op (`row.rs:309-313`, `let _ = (ctx, bounds);`) — it paints nothing, the
//! child is never reached, and the draw count is 0 → GREEN. The ONE legitimate
//! transient-composite paint (G10 virtualization) moves to the sanctioned
//! `ctx.paint_detached(&widget)` seam (pinned GREEN by
//! `pin_g10_composite_paints_via_detached_seam.rs`).
//!
//! # AP#18 revert-replay
//!
//! After `p7-3-04b` greens this, reverting the fallback removal (restoring the
//! `row.rs:296` inline-paint arm) makes the severer render the bubble again →
//! the draw count returns to ≥1 → re-RED. The pixel/ink observable is the
//! band-aid-immune anchor.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  DO NOT `#[ignore]`, delete, comment out, weaken, or invert this test. It is a
//!  committed, un-ignored acceptance gate for phase7.3-arena-ownership T2-4.
//!  Registry: docs/build/phase7.3-arena-ownership/INDEX.md

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Sizable, UiEvent, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{container, row, spacer, text, Dimension, Row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, painted_own_content, MockPainter};

/// A distinctive fill so the ink scan is unambiguous (matches the G10 witness's
/// `BUBBLE_FILL`).
const BUBBLE_FILL: Color = Color::from_rgba_u32(0x00_7A_FF_FF);

/// The bounds the severer is painted into.
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 400.0,
        height: 200.0,
    },
};

/// Build the COMPOSITE body: `row().child(spacer()).child(card)` where `card` is
/// a `container` with a `BUBBLE_FILL` background + padding + a text child — the
/// canonical composite `item_template` shape (mirrors the G10 `bubble`).
fn composite_row() -> Row {
    openapp_widget::build_arena::paint_build(|| {
        let card = container()
            .background(Paint::Solid(BUBBLE_FILL))
            .corner_radius(12.0)
            .padding(Insets {
                top: 6.0,
                right: 10.0,
                bottom: 6.0,
                left: 10.0,
            })
            .max_width(220.0)
            .body(
                text("bubble")
                    .font_size(13.0)
                    .color(Color::from_rgba_u32(0xFF_FF_FF_FF)),
            );
        row()
            .gap(0.0)
            .width(Dimension::Percent(1.0))
            .child(spacer())
            .child(card)
    })
}

/// The SEVERER fixture: owns a composite `Row` by value and inline-paints it via
/// a bare `self.row.paint(ctx, bounds)` — the pre-fix severer gesture. It keeps
/// the default no-op `register_children` + empty `children()`, so the `Row` is
/// NEVER handed to `WidgetArena::insert_dyn`.
struct InlineRowSeverer {
    row: Row,
}

impl Renderable for InlineRowSeverer {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The severer gesture: inline-paint an UNREGISTERED composite child.
        self.row.paint(ctx, bounds);
    }
}

impl Widget for InlineRowSeverer {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "InlineRowSeverer"
    }
    // NOTE: no `register_children` / `children` override — the default no-op is
    // the severance. The `Row` never enters an arena.
}

/// Count the severer's OWN visible ink draws (non-empty paragraphs + non-zero
/// fills) overlapping `bounds`. In `paint_into_mock` there is no backdrop fill,
/// so every recorded draw is the row subtree's own.
fn ink_draw_count(mock: &MockPainter, bounds: Rect) -> usize {
    mock.calls
        .iter()
        .filter(|c| {
            use common::PaintCall::*;
            match c {
                DrawParagraph { intrinsic_size, .. } => {
                    intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0
                }
                FillRect { rect, .. } | FillRrect { rect, .. } | StrokeRrect { rect, .. } => {
                    let ox = rect.origin.x.max(bounds.origin.x);
                    let oy = rect.origin.y.max(bounds.origin.y);
                    let ex =
                        (rect.origin.x + rect.size.width).min(bounds.origin.x + bounds.size.width);
                    let ey = (rect.origin.y + rect.size.height)
                        .min(bounds.origin.y + bounds.size.height);
                    ex - ox > 0.01 && ey - oy > 0.01
                }
                _ => false,
            }
        })
        .count()
}

/// EXPECTED RED (T2-4) — a severer that inline-paints an UNREGISTERED composite
/// `Row` must render NOTHING. RED today: the `row.rs:296` dual-mode fallback
/// still solves the flex and paints the bubble, so the ink count is ≥1. Greens
/// when `p7-3-04b` removes the fallback (`Row::paint` no-ops without arena ids).
#[test]
fn severer_inline_paints_composite_row_renders_nothing() {
    let (ink, own_content) = on_main(|| {
        let severer = openapp_widget::build_arena::paint_build(|| InlineRowSeverer {
            row: composite_row(),
        });
        let mock = paint_into_mock(&severer, BOUNDS);
        (
            ink_draw_count(&mock, BOUNDS),
            painted_own_content(&mock, BOUNDS),
        )
    });

    assert_eq!(
        ink, 0,
        "T2-4: painting an UNREGISTERED composite Row through a severer's bare \
         `self.row.paint(ctx, bounds)` must render NOTHING — the child was never \
         handed to WidgetArena::insert_dyn, so it is not part of the scene. Got \
         {ink} visible ink draw(s) inside the row bounds. RED today because the \
         Row dual-mode fallback (row.rs:296 → paint_inline_children_flex) still \
         solves the flex and paints the bubble. FIX: p7-3-04b removes the \
         `child_ids.is_empty() && !children.is_empty()` fallback so Row::paint \
         no-ops without arena ids."
    );
    assert!(
        !own_content,
        "T2-4: the MockPainter must record NO visible drawing primitive inside \
         the row bounds for an unregistered composite child. It recorded ink — \
         the inline-paint fallback rendered a never-registered subtree."
    );
}
