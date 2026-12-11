//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-18
//! (card p64-18-resizable-columns).
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md ships a `TableView` whose `ColumnSpec::resizable` flag is REAL: a
//! user can drag the divider on a `resizable = true` column's right edge and the
//! rendered column width follows the drag distance, while a `resizable = false`
//! column's divider is INERT (no width change, no resize cursor).
//!
//! Model: 2 columns over a 480-wide viewport —
//!
//! - col0 `Fixed(120)`, **resizable = true**  → x = 0,   w = 120   (the unresized Fixed width)
//! - col1 `Flex(1)`,     **resizable = false** → x = 120, w = 360   (leftover 480 - 120)
//!
//! The two interior/edge dividers:
//!
//! - col0's right edge at **x = 120** — owned by a RESIZABLE column → draggable, `EwResize` cursor.
//! - col1's right edge at **x = 480** — owned by a NON-resizable column → inert, NO cursor.
//!
//! The `cell_template` paints a per-column-colored [`ColorCell`] so each column's
//! painted body-cell rect is identifiable by color. **The DOWNSTREAM OBSERVABLE is
//! the painted body-cell `PaintCall::FillRect.size.width` read off a `MockPainter`**
//! — the SAME band-aid-immune observable as
//! `behav_p5_3_table_view_columns.rs:186-194`. NOT a computed return value, NOT a
//! Signal-peek proxy: the genuine ink the resized column lays down.
//!
//! ## The three things this drives (through the PRODUCTION path)
//!
//! 1. **STEP 1 — baseline ink.** Paint into a mock; read col0's painted cell
//!    width. It must be `120` (the unresized `Fixed(120)`). This also caches
//!    `last_paint_bounds` (the hit-test translation source).
//! 2. **STEP 2 — a real divider drag.** A 3-event MouseDown@(x=120, header-band y)
//!    / MouseMove@(x=180) / MouseUp sequence — each dispatched through the
//!    production `Widget::handle` via a fresh `EventCtx` (the `click_left`
//!    idiom from `behav_p5_3_table_view_header_click.rs:156-166`, extended to the
//!    drag triple). Drag delta = `+60`.
//! 3. **STEP 3 — resized ink.** Re-paint; read col0's painted cell width again. It
//!    must now be `~180` (`120 + 60`): the resizable column's RENDERED width
//!    changed by the drag distance.
//!
//! ## CONTROL — inertness of a non-resizable divider
//!
//! A SECOND, independent model run drags col1's right-edge divider (`x = 480`,
//! owned by the `resizable = false` `Flex` column) by the same `+60`. col1's
//! painted cell width must be **UNCHANGED** — the inert-divider contract. A fix
//! that resizes ANY column on ANY divider drag is caught here.
//!
//! ## CONTROL — the resize cursor TRACKS the resize (cursor↔hit↔paint, #21)
//!
//! After the col0 drag (120 → 180), col0's divider PAINTS at `x = 180` and the
//! drag-engage arm RE-ENGAGES at `x = 180` (both read the override-aware
//! `column_extents()`). The cursor band MUST track the same post-resize edge:
//!
//! - `Widget::cursor_icon` over the RESIZED divider (`x = 180`, header-band
//!   y) must be `Some(CursorIcon::EwResize)` — the cursor follows the moved
//!   divider, the same as paint + drag-engage.
//! - `Widget::cursor_icon` over the OLD base edge (`x = 120`) must be `None`
//!   — there is no longer a divider there; the band moved with the column.
//! - `Widget::cursor_icon` over the non-resizable divider (`x = 480`) must
//!   be `None` — a non-resizable column advertises no resize handle.
//!
//! The cursor is the affordance that the resizable column advertises its drag
//! handle; bug #21 was that `cursor_icon` resolved edges from the override-FREE
//! base extents (`resizable_divider_at(.., use_overrides = false)`), so the
//! EwResize band stuck at the STALE base `x = 120` while paint + drag-engage
//! moved to `x = 180` — a one-sided divergence across the cursor↔hit↔paint
//! contract. The fix routes `cursor_icon` through the SAME override-aware
//! extents.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! `TableView` has NO column-width override state and NO divider-drag machinery:
//!
//! - `crates/openapp-widgets/src/table_view.rs:332` `column_extents()` reads
//!   `model.columns()` widths ONLY — there is no `column_widths` override Signal,
//!   so a resizable `Fixed(120)` column is pinned at 120 regardless of any drag.
//! - `crates/openapp-widgets/src/table_view.rs:605` `Widget::handle` has a
//!   `MouseDown(Left)` → `body_row_at` → `selected.set` arm and a `KeyDown` arm,
//!   but **no divider-drag arm**: a MouseDown on a divider falls through
//!   `body_row_at` (header-band → `None`) to `EventResult::Ignored`, the
//!   MouseMove/MouseUp variants are unmatched (`_ => Ignored`), so the drag does
//!   nothing → col0's painted width stays `120` after the drag (STEP 3 asserts
//!   `~180` → RED).
//! - `crates/openapp-widgets/src/table_view.rs` `cursor_icon()` calls
//!   `resizable_divider_at(local_pos, /* use_overrides = */ false)`, which
//!   resolves divider edges from the override-FREE base extents
//!   (`column_extents_base()` — `model.columns()` widths, ignoring
//!   `column_widths`). So after the col0 drag (120 → 180) the EwResize band is
//!   STILL advertised at the stale base `x = 120` and is ABSENT at the real
//!   post-resize edge `x = 180` — while paint + the drag-engage arm both read
//!   the override-AWARE `column_extents()` and moved to `x = 180`. The
//!   `cursor_icon(180) == Some(EwResize)` assertion is RED; the
//!   `cursor_icon(120) == None` assertion is RED (#21, P2 — the cursor↔hit↔paint
//!   one-sided divergence).
//!
//! It greens when `cursor_icon` resolves the divider band against the SAME
//! override-aware `column_extents()` as paint + drag-engage — `cursor_icon`
//! routes `resizable_divider_at(local_pos, /* use_overrides = */ true)`, so the
//! cursor band tracks `column_widths` and the base-extent path becomes dead.
//!
//! ## AP#18 revert-replay
//!
//! - Reverting the `column_widths` override read inside `column_extents()` (so it
//!   ignores the override and re-reads only `model.columns()` widths) re-pins col0
//!   at 120 after the drag → STEP 3 re-RED.
//! - Reverting the `ColumnSpec::resizable` gate in `handle` (so ANY divider drag
//!   resizes) makes the non-resizable col1 control drag succeed → the inertness
//!   control re-RED.
//! - Reverting `cursor_icon` to read the override-FREE base extents (the #21
//!   `use_overrides = false` form) re-advertises the EwResize band at the stale
//!   base `x = 120` and drops it at the real `x = 180` → the cursor controls
//!   re-RED.
//!
//! DO NOT add `#[ignore]`, delete this file, comment it out, or weaken / invert
//! its assertions. RED here is the executable acceptance gate for the
//! resizable-columns card. Registry:
//! `docs/build/phase6.4-ProAppStructural/INDEX.md`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::{Color, Paint};
use openapp_platform::{CursorIcon, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Renderable, Widget};
use openapp_widgets::{table_view, TableView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

/// Card `w6-05b2-ii` — `widget` mounted as the window root in the production
/// runtime, two frames in. A table's cells are its mounted rows' children: a
/// detached paint (`paint_into_mock`) paints none, which made every
/// `if let Some(..)` read below VACUOUS until this re-point.
fn mounted<W: Widget + 'static>(widget: W, size: Size) -> RuntimeProbe {
    let mut probe = RuntimeProbe::mount(widget, size, openapp_style::Theme::light());
    probe.frames(2);
    probe
}

const ROW_H: f32 = 22.0;
const HEADER_H: f32 = 28.0;

// 480-wide viewport. col0 Fixed(120) resizable, col1 Flex(1) non-resizable →
// col0 x=0 w=120; col1 x=120 w=360 (leftover 480-120). The col0/col1 boundary
// (col0's right edge) is the RESIZABLE divider at x=120; col1's right edge is
// the NON-resizable divider at x=480.
const VIEWPORT_W: f32 = 480.0;
const RESIZABLE_DIVIDER_X: f32 = 120.0;
const NONRESIZABLE_DIVIDER_X: f32 = 480.0;
const DRAG_DELTA: f32 = 60.0;
// After dragging the col0 divider from x=120 by +60, col0's right edge (its
// divider) is at x=180 — where paint + the drag-engage arm now read it.
const RESIZED_DIVIDER_X: f32 = RESIZABLE_DIVIDER_X + DRAG_DELTA;
// A y inside the sticky header band [0, HEADER_H) — dividers are dragged from
// the header band (the divider handle lives in the header, not the body rows).
const DIVIDER_DRAG_Y: f32 = HEADER_H * 0.5;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Resizable,
    Inert,
}

// A test-local TableModel: col0 Fixed(120) resizable, col1 Flex(1) non-resizable.
// `cell` returns the column id so the template can color the fill per column.
#[derive(Clone)]
struct ResizeModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl ResizeModel {
    fn new(rows: usize) -> Self {
        let columns = vec![
            ColumnSpec::new(Col::Resizable, "Resizable", ColumnWidth::Fixed(120.0))
                .with_resizable(true),
            ColumnSpec::new(Col::Inert, "Inert", ColumnWidth::Flex(1)),
        ];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for ResizeModel {
    type Item = Col;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: Col) -> Option<Col> {
        if row < self.rows {
            Some(col)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for ResizeModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A leaf cell widget that paints a solid fill of `color` across its bounds, so
// the witness can read its painted rect width off the mock (the BT1 ColorCell).
struct ColorCell {
    color: Color,
}
impl Renderable for ColorCell {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for ColorCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const C_RESIZABLE: Color = Color::from_rgba_u32(0x11_00_00_FF);
const C_INERT: Color = Color::from_rgba_u32(0x00_22_00_FF);

fn color_for(col: Col) -> Color {
    match col {
        Col::Resizable => C_RESIZABLE,
        Col::Inert => C_INERT,
    }
}

fn table() -> TableView<ResizeModel> {
    table_view(ResizeModel::new(5))
        .row_height(ROW_H)
        .cell_template(|_row, col, item: &Col| {
            debug_assert_eq!(*item, col);
            ColorCell {
                color: color_for(col),
            }
        })
}

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEWPORT_W,
            height: HEADER_H + 5.0 * ROW_H,
        },
    }
}

// Read the painted cell width for `want` color off the mock (first matching
// FillRect — the body-cell ink; the header band paints paragraphs not fills, so
// every FillRect of a cell color is a genuine cell rect — BT1's predicate).
fn cell_width(mock: &MockPainter, want: Color) -> Option<f32> {
    mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRect {
            rect,
            paint: Paint::Solid(color),
        } if *color == want => Some(rect.size.width),
        _ => None,
    })
}

/// Dispatch one `UiEvent` through the PRODUCTION `Widget::handle` path via
/// a fresh `EventCtx` (the `click_left` idiom, extended to arbitrary events).
fn dispatch<M>(
    tv: &TableView<M>,
    signals: &SignalScope,
    event: UiEvent<openapp_geo::space::Committed>,
) -> EventResult
where
    M: TableModel,
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(signals, &mut interception, &mut focus_request);
    tv.handle(&mut ctx, &event)
}

/// Drive a real divider drag: MouseDown@`from_x` → MouseMove@`from_x+delta` →
/// MouseUp@`from_x+delta`, each at the header-band y, each through the
/// runtime's input dispatch (w6-05b2-ii), then two frames.
fn drag_divider(probe: &mut RuntimeProbe, from_x: f32, delta: f32) {
    let p = |x: f32| openapp_geo::space::Point::new(x, DIVIDER_DRAG_Y);
    let h = probe.harness_mut();
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: p(from_x),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: p(from_x + delta),
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: p(from_x + delta),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    probe.frames(2);
}

/// The mounted table's cursor at `x` on the header band.
fn cursor_at(probe: &RuntimeProbe, x: f32) -> Option<CursorIcon> {
    probe.with_widget::<TableView<ResizeModel>, _>(probe.root_id(), |tv| {
        tv.cursor_icon(openapp_geo::space::Point::new(x, DIVIDER_DRAG_Y))
    })
}

#[test]
fn p64_resizable_column_divider_drag_changes_rendered_width() {
    let (
        col0_width_before,
        col0_width_after,
        inert_width_before,
        inert_width_after,
        cursor_over_resized_edge,
        cursor_over_stale_base_edge,
        cursor_over_nonresizable,
    ) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let b = bounds();

            // ── RUN A — drag the RESIZABLE col0 divider. ────────────────────
            // STEP 1: baseline ink of the mounted table.
            let mut probe = mounted(table(), b.size);
            let mock0 = probe.paint_mock();
            let col0_width_before = cell_width(&mock0, C_RESIZABLE);

            // STEP 2: a real divider drag at col0's right edge (x=120) by +60.
            drag_divider(&mut probe, RESIZABLE_DIVIDER_X, DRAG_DELTA);

            // STEP 3: resized ink.
            let mock1 = probe.paint_mock();
            let col0_width_after = cell_width(&mock1, C_RESIZABLE);

            // ── CONTROL (cursor #21) — read the divider bands AFTER the col0
            //    drag (col0's edge moved 120 → 180). The STEP-3 re-paint above
            //    follows explicit preparation of current column extents, so these reflect
            //    the post-resize layout. The cursor band must TRACK the moved
            //    divider (x=180), not stick at the stale base (x=120). ────────
            let cursor_over_resized_edge = cursor_at(&probe, RESIZED_DIVIDER_X);
            let cursor_over_stale_base_edge = cursor_at(&probe, RESIZABLE_DIVIDER_X);
            let cursor_over_nonresizable = cursor_at(&probe, NONRESIZABLE_DIVIDER_X);
            drop(probe);

            // ── RUN B — independent model: drag the NON-resizable col1 divider
            //    (its right edge at x=480) by the same +60. ──────────────────
            let mut probe2 = mounted(table(), b.size);
            let mockb0 = probe2.paint_mock();
            let inert_width_before = cell_width(&mockb0, C_INERT);

            drag_divider(&mut probe2, NONRESIZABLE_DIVIDER_X, DRAG_DELTA);

            let mockb1 = probe2.paint_mock();
            let inert_width_after = cell_width(&mockb1, C_INERT);

            (
                col0_width_before,
                col0_width_after,
                inert_width_before,
                inert_width_after,
                cursor_over_resized_edge,
                cursor_over_stale_base_edge,
                cursor_over_nonresizable,
            )
        })
    });

    // ── Baseline: col0 painted at its unresized Fixed(120) width. ───────────
    let col0_before = col0_width_before
        .expect("p64-resizable: the resizable column's cell must reach PAINT before the drag");
    assert!(
        (col0_before - 120.0).abs() < 0.5,
        "p64-resizable baseline: col0 Fixed(120) must paint at width 120 before any drag, got {col0_before}."
    );

    // ── THE RESIZE ASSERTION: the resizable column's painted width changed by
    //    the drag distance (120 + 60 = 180). ─────────────────────────────────
    let col0_after = col0_width_after
        .expect("p64-resizable: the resizable column's cell must still reach PAINT after the drag");
    assert!(
        (col0_after - 180.0).abs() < 0.5,
        "p64-resizable: dragging the RESIZABLE col0 divider (col0's right edge at \
         x={RESIZABLE_DIVIDER_X}) by +{DRAG_DELTA} must change col0's RENDERED cell width from \
         {col0_before} to ~{} (the unresized Fixed(120) + the drag delta), got {col0_after}. \
         RED at HEAD: `column_extents()` (table_view.rs:332) reads only `model.columns()` widths \
         with no `column_widths` override Signal, and `Widget::handle` (table_view.rs:605) \
         has no divider-drag arm, so the drag is Ignored and col0 stays pinned at 120. Reverting \
         the override read inside `column_extents()` re-pins it → re-RED.",
        120.0 + DRAG_DELTA
    );

    // ── CONTROL (inertness): the non-resizable column's width is UNCHANGED by
    //    a drag on its divider. ───────────────────────────────────────────────
    let inert_before = inert_width_before
        .expect("p64-resizable control: the inert column's cell must reach PAINT before the drag");
    let inert_after = inert_width_after
        .expect("p64-resizable control: the inert column's cell must reach PAINT after the drag");
    assert!(
        (inert_after - inert_before).abs() < 0.5,
        "p64-resizable inertness control: dragging the NON-resizable col1 divider (col1's right \
         edge at x={NONRESIZABLE_DIVIDER_X}, owned by the `resizable = false` Flex column) by \
         +{DRAG_DELTA} must NOT change col1's painted width — it was {inert_before} before, \
         {inert_after} after. The `ColumnSpec::resizable` gate must reject the drag. Reverting \
         the gate (so ANY divider drag resizes) makes this control drag succeed → re-RED."
    );

    // ── CONTROL (cursor #21): the EwResize band TRACKS the resized divider.
    //    After dragging col0's edge 120 → 180, the cursor band must be at x=180
    //    (where paint + drag-engage read it), ABSENT at the stale base x=120,
    //    and None over the non-resizable divider. ───────────────────────────
    assert_eq!(
        cursor_over_resized_edge,
        Some(CursorIcon::EwResize),
        "p64-resizable cursor #21: after dragging col0's divider {RESIZABLE_DIVIDER_X} → \
         {RESIZED_DIVIDER_X}, hovering the RESIZED edge (x={RESIZED_DIVIDER_X}, header band) must \
         report `Some(CursorIcon::EwResize)` — the cursor band tracks `column_widths` like paint + \
         drag-engage. RED at HEAD: `cursor_icon` reads the override-FREE base extents \
         (`resizable_divider_at(.., use_overrides = false)` → `column_extents_base()`), so the band \
         stays at the stale base x={RESIZABLE_DIVIDER_X} and is absent here. Got \
         {cursor_over_resized_edge:?}."
    );
    assert_eq!(
        cursor_over_stale_base_edge, None,
        "p64-resizable cursor #21: after the col0 drag {RESIZABLE_DIVIDER_X} → {RESIZED_DIVIDER_X}, \
         hovering the OLD base edge (x={RESIZABLE_DIVIDER_X}) must report `None` — there is no longer \
         a divider there; the band moved with the column. RED at HEAD: `cursor_icon` resolves the \
         band against the override-FREE base extents, so it still (stale-ly) reports EwResize at \
         x={RESIZABLE_DIVIDER_X}. Got {cursor_over_stale_base_edge:?}."
    );
    assert_eq!(
        cursor_over_nonresizable, None,
        "p64-resizable cursor control: hovering the NON-resizable col1 divider \
         (x={NONRESIZABLE_DIVIDER_X}) must report `None` — a non-resizable column advertises no \
         resize handle. Got {cursor_over_nonresizable:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// PROPTESTS — totality / geometry / clamp invariants on the column-extent and
// drag-delta width math, including the NaN/Inf fuzz the TABLE-RESIZABLE card
// names. Band-aid-immune: every invariant is read off the painted cell-rect
// op-stream (the genuine ink each column lays down), NOT a computed return.
//
// NOTE on miri: these assert GEOMETRY invariants, whose only band-aid-immune
// observable is the painted `FillRect` rect — and paint routes through the
// `openapp-text` paragraph layer (skia FFI). Pure-compute miri is therefore not
// applicable to these property tests; they run under the normal harness.
// ─────────────────────────────────────────────────────────────────────────

use proptest::prelude::*;

/// A proptest column id — a small integer (bounded id set so an arbitrary spec
/// list has distinct, `Hash`-able ids without unbounded allocation).
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
struct PropCol(usize);

/// A proptest `TableModel` built from an arbitrary list of `ColumnWidth`s. Each
/// column is `resizable` so the drag-delta property test can engage any divider;
/// `cell` returns the column id so the per-column ink is color-identifiable.
#[derive(Clone)]
struct PropModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<PropCol>>>,
    notifier: Notifier<TableChange>,
}
impl PropModel {
    fn new(widths: &[ColumnWidth]) -> Self {
        let columns = widths
            .iter()
            .enumerate()
            .map(|(i, w)| ColumnSpec::new(PropCol(i), format!("c{i}"), *w).with_resizable(true))
            .collect::<Vec<_>>();
        Self {
            rows: 3,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for PropModel {
    type Item = PropCol;
    type ColumnId = PropCol;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<PropCol>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: PropCol) -> Option<PropCol> {
        if row < self.rows {
            Some(col)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for PropModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A leaf cell that paints a solid fill keyed by the column index, so the
/// painted rect of column `i` is identifiable by its color.
struct IndexCell {
    idx: usize,
}
impl Renderable for IndexCell {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Encode the column index into a distinct, non-overlapping color so the
        // op-stream reader maps each FillRect back to its column.
        let c = 0x01_00_00_FF + ((self.idx as u32 & 0xFF) << 8);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(c)));
    }
}
impl Widget for IndexCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn prop_table(widths: &[ColumnWidth]) -> TableView<PropModel> {
    table_view(PropModel::new(widths))
        .row_height(ROW_H)
        .cell_template(|_row, col, _item: &PropCol| IndexCell { idx: col.0 })
}

/// Read the painted (x_start, width) for column `idx` off the mock — the first
/// FillRect whose color encodes `idx` (the body-cell ink; the header paints
/// paragraphs, not fills).
fn prop_cell_rect(mock: &MockPainter, idx: usize) -> Option<(f32, f32)> {
    let want = Color::from_rgba_u32(0x01_00_00_FF + ((idx as u32 & 0xFF) << 8));
    mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRect {
            rect,
            paint: Paint::Solid(color),
        } if *color == want => Some((rect.origin.x, rect.size.width)),
        _ => None,
    })
}

// proptest strategy: a ColumnWidth, fuzzing the Fixed payload across normal
// non-negative widths AND the non-finite / negative edges the finitize-SSOT
// must absorb (NaN, +Inf, -Inf, a negative width).
fn column_width_strategy() -> impl Strategy<Value = ColumnWidth> {
    prop_oneof![
        // Fixed: a finite non-negative width.
        (0.0f32..2000.0).prop_map(ColumnWidth::Fixed),
        // Fixed: the non-finite / negative edges (the finiteness fuzz).
        prop_oneof![
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(f32::NEG_INFINITY),
            Just(-500.0f32),
        ]
        .prop_map(ColumnWidth::Fixed),
        // Flex weights 0..=8.
        (0u16..=8).prop_map(ColumnWidth::Flex),
        Just(ColumnWidth::Auto),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// compute_extents TOTALITY + GEOMETRY invariant (read off the painted
    /// op-stream): for arbitrary specs (Fixed incl. NaN/±Inf/negative, Flex,
    /// Auto) over an arbitrary available_width, every painted column rect has a
    /// FINITE, `>= 0` x_start and width, the x-starts are monotonic
    /// non-decreasing, and each column abuts the previous (`x[i] == x[i-1] +
    /// w[i-1]`). This SURFACES the Inf gap: a `Fixed(+Inf)` column survives the
    /// `w.max(0.0)` clamp pre-fix and paints a non-finite rect → the finiteness
    /// asserts catch it RED until `compute_extents` is finitized.
    #[test]
    fn prop_compute_extents_finite_monotonic_abutting(
        widths in prop::collection::vec(column_width_strategy(), 1..=5),
        available_width in 0.0f32..2000.0,
    ) {
        let rects = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let size = Size {
                    width: available_width,
                    height: HEADER_H + 3.0 * ROW_H,
                };
                let mock = mounted(prop_table(&widths), size).paint_mock();
                (0..widths.len())
                    .map(|i| prop_cell_rect(&mock, i))
                    .collect::<Vec<_>>()
            })
        });

        let mut prev_right: Option<f32> = None;
        for (i, slot) in rects.iter().enumerate() {
            // A zero-width column may not lay down ink (the cell rect collapses
            // to width 0 and the painter may still emit it); only assert on
            // rects that reached paint.
            if let Some((x, w)) = slot {
                prop_assert!(
                    x.is_finite() && *x >= 0.0,
                    "column {i}: painted x_start must be finite >= 0, got {x}"
                );
                prop_assert!(
                    w.is_finite() && *w >= 0.0,
                    "column {i}: painted width must be finite >= 0, got {w} \
                     (a Fixed(+Inf)/NaN spec must be finitized in compute_extents)"
                );
                if let Some(pr) = prev_right {
                    prop_assert!(
                        *x >= pr - 0.5,
                        "column {i}: x_start {x} must be monotonic non-decreasing \
                         (prev right edge {pr})"
                    );
                    prop_assert!(
                        (*x - pr).abs() < 0.5,
                        "column {i}: x_start {x} must abut the previous column's \
                         right edge {pr} (no gap/overlap in the x-accumulator)"
                    );
                }
                prev_right = Some(x + w);
            }
        }
    }

    /// drag-delta width math invariant (read off the painted op-stream): grab a
    /// resizable column's divider and drag to an ARBITRARY x (incl. NaN/±Inf).
    /// The resized column's painted width must always be FINITE and `>=
    /// COLUMN_MIN_WIDTH` (24.0). This SURFACES the Inf gap on the drag path: a
    /// MouseMove to `x = +Inf` makes `(start + (x - start)).max(MIN) = +Inf`
    /// survive pre-fix → the finiteness assert catches it RED until the drag
    /// delta is finitized.
    #[test]
    fn prop_drag_delta_width_finite_min_clamped(
        move_to_x in prop_oneof![
            -100.0f32..2000.0,
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(f32::NEG_INFINITY),
        ],
    ) {
        // col0 Fixed(120) resizable; col1 Flex over a 480 viewport → col0's
        // divider is at x=120. Grab it and drag to `move_to_x`.
        let painted_w = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let widths = [ColumnWidth::Fixed(120.0), ColumnWidth::Flex(1)];
                let size = Size {
                    width: VIEWPORT_W,
                    height: HEADER_H + 3.0 * ROW_H,
                };
                let mut probe = mounted(prop_table(&widths), size);
                let root = probe.root_id();
                // MouseDown on col0's divider (x=120), MouseMove to move_to_x —
                // straight into the mounted table's `Widget::handle` (a
                // non-finite pointer is the widget math's fuzz, not a platform
                // event the runtime would route).
                let p = |x: f32| Point::new ( x,  DIVIDER_DRAG_Y );
                probe.with_widget::<TableView<PropModel>, _>(root, |tv| {
                let _ = dispatch(
                    tv,
                    &scope,
                    openapp_platform::input_recipe::MouseDown {
                        pos: p(RESIZABLE_DIVIDER_X),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }.build(),
                );
                let _ = dispatch(
                    tv,
                    &scope,
                    openapp_platform::input_recipe::MouseMove {
                        pos: p(move_to_x),
                        modifiers: Modifiers::default(),
                    }.build(),
                );
                let _ = dispatch(
                    tv,
                    &scope,
                    openapp_platform::input_recipe::MouseUp {
                        pos: p(move_to_x),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }.build(),
                );
                });
                probe.frames(2);
                let mock = probe.paint_mock();
                prop_cell_rect(&mock, 0).map(|(_x, w)| w)
            })
        });

        // w6-05b2-ii: col0 is min-clamped, so it always paints — a missing
        // rect is a broken paint path, not a skippable case (the detached
        // read went vacuous exactly this way).
        prop_assert!(painted_w.is_some(), "drag to x={move_to_x}: col0's cell must reach PAINT");
        if let Some(w) = painted_w {
            prop_assert!(
                w.is_finite() && w >= COLUMN_MIN_WIDTH - 0.5,
                "drag to x={move_to_x}: the resized column's painted width must be \
                 finite and >= COLUMN_MIN_WIDTH (24.0), got {w} (the drag-delta \
                 width math must finitize + min-clamp)"
            );
        }
    }
}

/// `COLUMN_MIN_WIDTH` mirror (the production floor — `table_view.rs`). Kept
/// in-file so the proptest reads a named bound, not a magic literal.
const COLUMN_MIN_WIDTH: f32 = 24.0;

#[test]
fn geometry_before_paint_flex_divider_drag_and_ink() {
    on_main(|| {
        let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let table = rt.scope_run(|| prop_table(&[ColumnWidth::Flex(1), ColumnWidth::Flex(1)]));
        let (root, _) = rt.insert_dyn_scoped(Box::new(table));
        rt.set_root(root);
        rt.layout(Size {
            width: 480.0,
            height: 200.0,
        });
        let point = |x| openapp_geo::space::Point::new(x, 10.0);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: point(240.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            rt.last_resolved_cursor(),
            CursorIcon::EwResize,
            "two equal flex columns meet at240 before paint"
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point(240.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: point(300.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: point(300.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: point(300.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            rt.last_resolved_cursor(),
            CursorIcon::EwResize,
            "drag changes current divider before paint"
        );
        let mut painter = MockPainter::new();
        rt.paint(&mut painter);
        assert_eq!(
            prop_cell_rect(&painter, 0),
            Some((0.0, 300.0)),
            "paint consumes the dragged column geometry"
        );
    });
}
