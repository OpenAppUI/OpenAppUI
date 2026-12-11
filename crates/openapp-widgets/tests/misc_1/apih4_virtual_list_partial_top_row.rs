//! apih4 mutation-kill — the `VirtualList` window's `first_visible` is a
//! **FLOOR**, so a partially-scrolled top row is still painted.
//!
//! Wave-4 mutation verification found a GENUINE GAP: swapping
//!
//! ```text
//! let first_visible = (oy / row_h).floor() as usize;
//! ```
//!
//! for `.ceil()` in `VirtualList::paint` (`virtual_list/widget.rs`) survived
//! `apih3_collection_window_math` AND every landed `*virtual_list*` target.
//! The reason is uniform across those files: they all scroll by EXACT
//! multiples of `row_height` (`100.0 * ROW_H`, `k * ROW_H`), where
//! `floor == ceil`. Nothing drove a FRACTIONAL scroll offset — the only
//! regime in which the rounding mode is observable.
//!
//! At a fractional offset the two differ by exactly the row that is
//! partially scrolled off the viewport top. `floor` keeps building it (it is
//! still visible — the clip handles its off-top fringe); `ceil` skips it,
//! leaving a blank strip `(1 - frac) * row_height` tall at the top of the
//! viewport, and at any offset in `(0, row_h)` the FIRST row of the list
//! vanishes outright.
//!
//! Band-aid-immune: the observable is a real spy — the `item_template`
//! closure records every row index the production `Renderable::paint` builds
//! — plus the published `AxItemCollection` positions for the sibling window
//! computation in `accessibility_items`. Positive controls bound the window
//! size (so a "build everything" cheat is caught) and pin the exact-multiple
//! regime unchanged. Re-applying either `.floor()` → `.ceil()` mutant re-REDs
//! this file.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::RangeModel;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, UiEvent, Widget};
use openapp_widgets::{virtual_list, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const ROW_H: f32 = 20.0;
const VISIBLE_ROWS: usize = 10;
const N: usize = 1_000;

struct SpyRow;
impl Renderable for SpyRow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
}

fn viewport() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 300.0,
            height: VISIBLE_ROWS as f32 * ROW_H,
        },
    }
}

/// A row that records its mount — the mounted-row oracle's fixture.
struct MountedRow {
    index: usize,
    mounts: crate::common::RowMounts,
}
impl Renderable for MountedRow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MountedRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.mounts
            .record(self.index, openapp_widgets_testkit::mount_id(mount));
    }
}

/// Scroll a mounted list to `offset_y` and return the rows a viewer sees, top
/// to bottom.
///
/// Card `w6-05b2-i` re-point. A
/// row is a MOUNTED node now: a detached list mounts none, and a mounted
/// list mints its band (the window plus the overscan) once. The mounted
/// rows whose window rects overlap the list (`RowMounts::visible`, the
/// runtime's committed geometry under the real scroll translate).
fn built_indices_at(offset_y: f32) -> Vec<usize> {
    on_main(move || {
        let mounts = crate::common::RowMounts::new();
        let m = mounts.clone();
        // RangeModel(0..N): `item(i) == i`, so the built VALUE is the index.
        let controller = ScrollController::new();
        let vlist = virtual_list(RangeModel::new(0..N), move |value: &usize, _| MountedRow {
            index: *value,
            mounts: m.clone(),
        })
        .row_height(ROW_H)
        .scroll(controller.clone());
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            vlist,
            viewport().size,
            openapp_style::Theme::light(),
        );
        let tick = |probe: &mut crate::common::runtime_probe::RuntimeProbe| {
            let h = probe.harness_mut();
            for _ in 0..2 {
                let _ = h.now();
                let _ = h.tick();
            }
        };
        tick(&mut probe);
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, offset_y),
        );
        tick(&mut probe);
        let list = probe.root_id();
        mounts.visible(probe.harness_mut(), list)
    })
}

/// Publish `accessibility_items` after a paint at `offset_y`; return the item
/// positions.
fn ax_positions_at(offset_y: f32) -> Vec<usize> {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let mut vlist = virtual_list(RangeModel::new(0..N), |_value: &usize, _| SpyRow)
                .row_height(ROW_H)
                .scroll(controller.clone());
            controller.offset_for_test_set(openapp_geo::space::Point::new(
                // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
                0.0, offset_y,
            ));
            let _bounds_source = crate::common::prepare_widget_geometry(&mut vlist, viewport());
            let _ = paint_into_mock(&vlist, viewport());
            Widget::accessibility_items(&vlist)
                .expect("VirtualList publishes an item collection")
                .items
                .iter()
                .map(|i| i.position)
                .collect::<Vec<_>>()
        })
    })
}

/// A HALF-row scroll from the very top: row 0 is 50% off the viewport top and
/// MUST still be built. `ceil` drops it and the list's first row disappears.
#[test]
fn half_row_scroll_from_top_still_paints_row_zero() {
    let built = built_indices_at(0.5 * ROW_H);
    assert_eq!(
        built.first().copied(),
        Some(0),
        "at a half-row scroll offset row 0 is still 50% visible — the window \
         start is floor(oy / row_h) = 0, not ceil = 1. Built: {built:?}"
    );
    // Control: still virtualized (not a "build everything" cheat).
    assert!(
        built.len() <= VISIBLE_ROWS + 4,
        "the window must stay ~viewport-sized; built {} rows",
        built.len()
    );
    // Control: contiguous ascending window.
    assert!(
        built.windows(2).all(|w| w[1] == w[0] + 1),
        "the visible window must be contiguous + ascending: {built:?}"
    );
}

/// Deep in the list at a fractional offset: the partially-visible top row
/// (index 100) must be built, not skipped to 101.
#[test]
fn fractional_scroll_deep_in_list_keeps_the_partial_top_row() {
    let built = built_indices_at(100.5 * ROW_H);
    assert_eq!(
        built.first().copied(),
        Some(100),
        "row 100 is half-scrolled off the top but still visible — the window \
         must START at it. Built: {built:?}"
    );
    assert!(
        built.len() <= VISIBLE_ROWS + 4,
        "the window must stay ~viewport-sized; built {} rows",
        built.len()
    );
}

/// Control: the EXACT-multiple regime (the only one the landed suite covered)
/// is unchanged — floor and ceil agree there, so this arm must pass either
/// way and proves the fractional arms are not asserting a shifted window.
#[test]
fn exact_row_multiple_offset_window_is_unchanged() {
    let built = built_indices_at(100.0 * ROW_H);
    assert_eq!(
        built.first().copied(),
        Some(100),
        "at an exact row multiple the window starts at that row. Built: {built:?}"
    );
}

/// The sibling window computation in `accessibility_items` uses the SAME
/// floor — the AT enumeration must not drop the partially-visible top row
/// either (a VoiceOver reader would skip a row that is on screen).
#[test]
fn accessibility_items_window_keeps_the_partial_top_row() {
    let positions = ax_positions_at(100.5 * ROW_H);
    assert_eq!(
        positions.first().copied(),
        Some(100),
        "accessibility_items must enumerate the partially-visible top row \
         (floor(oy / row_h) = 100). Positions: {positions:?}"
    );
    assert_eq!(
        ax_positions_at(0.5 * ROW_H).first().copied(),
        Some(0),
        "a half-row scroll from the top must still enumerate row 0"
    );
}
