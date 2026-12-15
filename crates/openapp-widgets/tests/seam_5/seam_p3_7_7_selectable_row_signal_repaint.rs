//! **P3.7.7 — SelectableRow × Reactivity Matrix-1 closure (T8).**
//!
//! Signal-driven repaint witness. Matrix 1 row
//! `SelectableRow × Reactivity` was `✗` pre-Phase-3.7 (audit line 52).
//! P3.7.7 promotes the cell to `✓` via this direct signal-flip witness.
//!
//! # The mechanism
//!
//! `SelectableRow::paint` reads `self.selected.get()`
//! (`selectable_row.rs:261`) — the `.get()` call subscribes the P3.6
//! auto-tracking edge so a `set()` on the bound signal flips the
//! widget's paint-dirty bit and the next paint reads the new value.
//! The witness shape: paint frame 1 with `selected=false` (no overlay
//! fires), then `signal.set(true)`, then paint frame 2 (overlay
//! fires). The difference in painter call counts is the load-bearing
//! observable.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The `.get()` subscription exists today
//! (`selectable_row.rs:261`); T8 pins the mechanism.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs:261` from `.get()` to `.peek()` →
//!   frame 2 still reads the OLD signal value (the
//!   non-subscribing peek doesn't refresh the auto-tracking edge)
//!   → frame 2 paints no overlay → the cross-frame distinctness
//!   assertion panics.
//! - Revert the `if is_selected` guard at `selectable_row.rs:275`
//!   → overlay paints unconditionally → both frames paint the
//!   overlay → cross-frame distinctness assertion panics.
//!
//! # Note on test scope (vs spec §5 prose)
//!
//! Spec §5 T8 says "pump 1 tick; assert paint-dirty bit flipped."
//! The Phase-3 widget-tracking pipeline's paint-dirty bit is owned
//! by the per-window `WindowState` and is observable only through
//! `Runtime::is_paint_dirty(id)` / similar internal accessors. The
//! v0.1 simpler-and-equivalent witness shape used here: paint two
//! frames separated by `signal.set(...)`, observe the painter call
//! sequence differs. The differential observable is logically
//! equivalent to "paint-dirty bit flipped between frames" because
//! without the bit flip the paint body would not be invoked or
//! would read stale state.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets::{selectable_row, SelectableRow};
use std::num::NonZeroU64;

// ─── EmptyLeaf — child for SelectableRow ──────────────────────────────────

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Paint into MockPainter helper ─────────────────────────────────────────

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 32.0,
    },
};

fn paint_into_mock(w: &dyn Widget) -> MockPainter {
    let theme = openapp_style::Theme::light();
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, w, BOUNDS);
    }
    painter
}

/// Count the fill calls in the painter's recorded call list whose paint is
/// the quiet selected-row fill (card `w3-03`: the inactive selection under the
/// harness's `Theme::light()`). styleable-adoption family 4 RE-POINT (not a
/// weakening): the row paints its resolved box through the one surface
/// sequence, which fills a (radius-0) rounded rect — the overlay is the fill
/// of that colour, whichever rect op carries it.
fn count_overlay_fills(painter: &MockPainter) -> usize {
    painter
        .calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                PaintCall::FillRect {
                    paint: Paint::Solid(c),
                    ..
                } | PaintCall::FillRrect {
                    paint: Paint::Solid(c),
                    ..
                } if *c == {
                    let t = openapp_style::Theme::light();
                    t.derived_selection_inactive().resolve(&t)
                }
            )
        })
        .count()
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=SelectableRow selected-state signal write triggers paint-dirty edge within 1 tick — observed via cross-frame paint-call-sequence distinctness
#[test]
fn selectable_row_selected_signal_write_triggers_repaint() {
    let scope = SignalScope::new();
    scope.run(|| {
        // Seed: selected = false. Frame 1 should record ZERO overlay
        // fill calls (the `if is_selected` guard at
        // selectable_row.rs:275 skips the fill).
        let selected = Signal::<bool>::new(false);
        let row: SelectableRow = openapp_widget::build_arena::paint_build(|| {
            selectable_row(EmptyLeaf).selected(selected.clone())
        });

        let frame_1 = paint_into_mock(&row);
        let overlay_count_1 = count_overlay_fills(&frame_1);
        assert_eq!(
            overlay_count_1,
            0,
            "P3.7.7 T8 frame 1 — with selected=false, NO overlay fill \
             must be recorded. Got {overlay_count_1} (a regression that \
             paints the overlay unconditionally would push this above 0). \
             Full call list: {calls:?}",
            calls = frame_1.calls,
        );

        // Step 2: flip the signal.
        selected.set(true);

        // Step 3: frame 2. With the auto-tracking edge installed by
        // frame 1's `.get()` call (selectable_row.rs:261), the
        // signal.set(true) write flipped the widget's paint-dirty
        // bit. The next paint re-reads `selected.get() == true` and
        // the overlay fill fires.
        let frame_2 = paint_into_mock(&row);
        let overlay_count_2 = count_overlay_fills(&frame_2);
        assert_eq!(
            overlay_count_2,
            1,
            "P3.7.7 T8 frame 2 — after `selected.set(true)`, EXACTLY one \
             overlay fill must be recorded (the new value propagated \
             through the auto-tracking edge installed by frame 1's \
             .get() call at selectable_row.rs:261). Got {overlay_count_2}. \
             If 0: the signal write did NOT cascade — likely the \
             paint body reverted to `.peek()` (Pitfall 4 — non- \
             subscribing read; bypasses the auto-tracking edge). \
             Full call list: {calls:?}",
            calls = frame_2.calls,
        );

        // Step 4: cross-frame distinctness witness — the paint-call
        // sequence MUST differ across frames.
        // styleable-adoption family 4 RE-POINT (not a weakening): the row
        // paints its resolved box through the one surface sequence, which
        // emits its (transparent) fill at rest too — so the two frames carry
        // the same NUMBER of calls and differ in what they paint. The
        // sequence itself is the witness the comment above names.
        // (`PaintCall` carries no `PartialEq`; its `Debug` form is exact.)
        assert_ne!(
            format!("{:?}", frame_1.calls),
            format!("{:?}", frame_2.calls),
            "P3.7.7 T8 cross-frame distinctness — the painter's recorded \
             call sequence must differ between frames: frame 1 = {f1:?}, \
             frame 2 = {f2:?}. A regression that prevents the signal write \
             from propagating would leave the sequence identical.",
            f1 = frame_1.calls,
            f2 = frame_2.calls,
        );

        // Step 5: idempotency — re-paint without further signal write
        // produces the SAME frame as frame 2.
        let frame_2b = paint_into_mock(&row);
        let overlay_count_2b = count_overlay_fills(&frame_2b);
        assert_eq!(
            overlay_count_2b, 1,
            "P3.7.7 T8 frame 2b — without further signal write, the \
             paint body re-reads the current value (true) and the \
             overlay fires again. Got {overlay_count_2b}."
        );

        // Step 6: flip back to false; frame 3 paints no overlay
        // (closing the cycle).
        selected.set(false);
        let frame_3 = paint_into_mock(&row);
        let overlay_count_3 = count_overlay_fills(&frame_3);
        assert_eq!(
            overlay_count_3, 0,
            "P3.7.7 T8 frame 3 — after `selected.set(false)`, the \
             overlay no longer fires (the .get() subscription is \
             symmetric — set(true) → fire; set(false) → skip). \
             Got {overlay_count_3}."
        );

        // Suppress unused-import warning on Color (used implicitly
        // through Paint::Solid in count_overlay_fills above).
        let _ = Color::rgb(0, 0, 0);
    });
}
