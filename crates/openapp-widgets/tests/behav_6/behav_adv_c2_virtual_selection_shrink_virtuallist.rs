//! **CARD E (adversarial-conformance) — C2 · `VirtualList` windowing vs a model
//! that shrinks BELOW a scrolled-to-bottom window.**
//!
//! `VirtualList` is the paint-only virtualization *substrate* (`ListView` /
//! `TableView` layer selection on top). Its C2 obligations under "the model
//! shrinks while the view is scrolled to the tail" are geometry-safety, not
//! selection:
//!
//! 1. **`row_at(local_y)` never resolves an out-of-model index.** The hit
//!    helper (`virtual_list/widget.rs:320`) guards `row < model.len()`; after a
//!    shrink the guard must read the LIVE `len`, so a window-local Y that mapped
//!    to a now-deleted tail row resolves `None` (or a still-live row), NEVER a
//!    stale index `>= len`.
//! 2. **The recycled paint window recomputes off the LIVE `model.len()`.** The
//!    materialized-row count each frame is `clamp(window, len)` — after the
//!    shrink the loop is `first_visible..min(last_visible, len)`, so it
//!    materializes only live rows (or zero when the whole window fell past the
//!    new tail), and `model.item(i)` is never called for `i >= len`.
//! 3. **The a11y item collection tracks the LIVE model.** `total == model.len()`
//!    and every emitted item's `position < len` — the AX nodes and the painted
//!    rows recompute from the SAME window math, so neither enumerates a phantom
//!    tail row.
//!
//! ## Oracle
//!
//! `docs/WIDGETS.md` §28: "the view clamps its painting to the live row range".
//! `VirtualList::row_at` rustdoc: "Returns `None` when `local_y` is … past the
//! last." These are the documented post-conditions; the witnesses assert them
//! through the real paint + hit-test + a11y path.
//!
//! ## Band-aid-immune observables
//!
//! - a per-frame `item_template` invocation *counter* + a captured index list
//!   (the recomputed window — cannot be faked by a no-op paint);
//! - `VirtualList::row_at` return values swept across the whole viewport
//!   (public geometry API);
//! - `Widget::accessibility_items()` `total` + each item `position` (public AX
//!   surface).
//!
//! No-crash is NOT the oracle: every assertion pins a concrete recomputed value.
//!
//! **Card `w6-05a` re-point.** `VirtualList::row_at` is retired (the runtime
//! resolves the row under the pointer through the list's item host). The
//! witnesses below read `VirtualList::item_at_for_test` — the SAME keys and
//! geometry the list declares at mount — wherever their prose says `row_at`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ListModel, VecModel};
use openapp_widget::Widget;
use openapp_widgets::{virtual_list, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 20.0;
const N: usize = 100;
const VIEWPORT_ROWS: usize = 10;

// Viewport shows exactly VIEWPORT_ROWS rows; the full model is 10x taller, so
// the tail is genuinely off-screen and windowing is load-bearing.
fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: VIEWPORT_ROWS as f32 * ROW_H,
        },
    }
}

// A leaf row that records the item VALUE it was built for. For a `VecModel<usize>`
// seeded `0..N` and shrunk by removing the highest index each time, the value AT
// index i is exactly i for every surviving row — so the captured values ARE the
// materialized window's absolute indices.
struct SpyRow {
    index: usize,
    mounts: crate::common::RowMounts,
}
impl openapp_widget::Renderable for SpyRow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for SpyRow {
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

// Remove the highest index repeatedly until the model holds `target` rows, so
// every surviving row keeps its original value==index identity (no compaction of
// the retained prefix). Mirrors the phantom-selection witness's tail removal.
fn shrink_to(model: &Rc<VecModel<usize>>, target: usize) {
    while model.len() > target {
        model.remove(model.len() - 1);
    }
}

// Sweep window-local Y across (and just past) the whole viewport, returning
// every `row_at` result. Sub-row granularity so a boundary is not skipped.
fn row_at_sweep(
    vl: &openapp_widgets::VirtualList<Rc<VecModel<usize>>, SpyRow>,
) -> Vec<Option<usize>> {
    let mut out = Vec::new();
    let mut y = 0.0f32;
    // Sweep a little PAST the viewport bottom to exercise the past-the-tail arm.
    while y <= VIEWPORT_ROWS as f32 * ROW_H + 2.0 * ROW_H {
        out.push(vl.item_at_for_test(y));
        y += ROW_H / 3.0;
    }
    out
}

/// What a shrink leaves the MOUNTED list showing.
struct AfterShrink {
    /// The rows a viewer saw before the shrink (window rects over the list).
    shown_before: Vec<usize>,
    /// ...and after it.
    shown_after: Vec<usize>,
    /// Every row still mounted under the list after the shrink (the band).
    live_after: Vec<usize>,
    /// The scroll offset after the shrink (the runtime re-clamps it).
    offset_after: f32,
    /// `row_at` swept across the viewport after the shrink.
    sweep_after: Vec<Option<usize>>,
    /// The accessibility collection after the shrink: total and positions.
    ax_total_after: usize,
    ax_positions_after: Vec<usize>,
}

/// Card `w6-05b2-i` re-point. A row is a MOUNTED node now: a detached list
/// mounts none.
/// The list mounted in the production runtime, scrolled to the tail; the
/// model shrinks to `len`; the viewport's extent commit re-clamps the offset to
/// the new range. The oracle is the runtime's geometry (`RowMounts`) and the
/// offset the runtime actually holds — never the list's own window math.
fn shrink_mounted_to(len: usize) -> AfterShrink {
    on_main(move || {
        let model: Rc<VecModel<usize>> = Rc::new((0..N).collect::<Vec<_>>().into());
        let controller = ScrollController::new();
        let mounts = crate::common::RowMounts::new();
        let m = mounts.clone();
        let vl = virtual_list(Rc::clone(&model), move |v: &usize, _| SpyRow {
            index: *v,
            mounts: m.clone(),
        })
        .row_height(ROW_H)
        .scroll(controller.clone());
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            vl,
            bounds().size,
            openapp_style::Theme::light(),
        );
        let settle = |probe: &mut crate::common::runtime_probe::RuntimeProbe| {
            let h = probe.harness_mut();
            for _ in 0..2 {
                let _ = h.now();
                let _ = h.tick();
            }
        };
        settle(&mut probe);
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                0.0,
                (N - VIEWPORT_ROWS) as f32 * ROW_H,
            ),
        );
        settle(&mut probe);
        let list = probe.root_id();
        let shown_before = mounts.visible(probe.harness_mut(), list);

        shrink_to(&model, len);
        assert_eq!(model.len(), len, "setup: model shrank to {len} rows");
        settle(&mut probe);

        let shown_after = mounts.visible(probe.harness_mut(), list);
        let live_after = mounts
            .live(probe.harness_mut(), list)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        let offset_after = controller.offset_signal().peek().y;
        let (sweep_after, ax_total_after, ax_positions_after) = probe.with_widget(
            list,
            |vl: &openapp_widgets::VirtualList<Rc<VecModel<usize>>, SpyRow>| {
                let ax = Widget::accessibility_items(vl).expect("VirtualList publishes item nodes");
                (
                    row_at_sweep(vl),
                    ax.total,
                    ax.items.iter().map(|it| it.position).collect(),
                )
            },
        );
        AfterShrink {
            shown_before,
            shown_after,
            live_after,
            offset_after,
            sweep_after,
            ax_total_after,
            ax_positions_after,
        }
    })
}

/// The rows a `VIEWPORT_ROWS`-row viewport at content offset `offset` shows
/// over `len` rows — the test's own arithmetic over the runtime's offset.
fn expected_shown(offset: f32, len: usize) -> Vec<usize> {
    let first = (offset.max(0.0) / ROW_H).floor() as usize;
    let end = (((offset.max(0.0) + VIEWPORT_ROWS as f32 * ROW_H) / ROW_H).ceil() as usize).min(len);
    (first..end).collect()
}

// ─────────────────────────────────────────────────────────────────────────
// Cell VL-1 — overlap shrink: model drops from 100→93 (below the scrolled tail
// window [90,100)). The list must show only live rows of the re-clamped
// window; no mounted row, `row_at` result or a11y item may reference an index
// >= 93.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn shrink_below_scrolled_window_recomputes_window_and_row_at_never_oob() {
    let after = shrink_mounted_to(93);

    // Precondition: before the shrink the tail window showed rows 90..100.
    assert_eq!(
        after.shown_before,
        (90..100).collect::<Vec<_>>(),
        "precondition: scrolled to the bottom, the list shows rows 90..100"
    );

    // (2) The window recomputes off the LIVE length: what it shows is exactly
    //     the live rows under the offset the runtime holds, and it is not
    //     empty (the tail is still on screen).
    let want = expected_shown(after.offset_after, 93);
    assert!(
        !want.is_empty(),
        "control: the re-clamped offset {} still shows live rows",
        after.offset_after
    );
    assert_eq!(
        after.shown_after, want,
        "VL-1: after 100→93 the list must show exactly the live rows under offset {} — \
         never a row >= the live len. Got {:?}.",
        after.offset_after, after.shown_after
    );
    assert!(
        after.live_after.iter().all(|&i| i < 93),
        "VL-1: no mounted row may outlive the shrink past the live len 93: {:?}",
        after.live_after
    );

    // (1) row_at never resolves an out-of-model index after the shrink.
    for (k, r) in after.sweep_after.iter().enumerate() {
        if let Some(idx) = r {
            assert!(
                *idx < 93,
                "VL-1: row_at (sweep sample {k}) resolved index {idx} >= live len 93 — a stale \
                 out-of-model row. The `row < model.len()` guard must read the LIVE len."
            );
        }
    }

    // (3) The a11y collection tracks the live model — total is honest, and
    //     its window is the shown window.
    assert_eq!(
        after.ax_total_after, 93,
        "VL-1: accessibility_items().total must equal the live model.len() (93), got {}.",
        after.ax_total_after
    );
    assert_eq!(
        after.ax_positions_after, want,
        "VL-1: the a11y window must enumerate exactly the shown live rows {want:?}, got {:?}.",
        after.ax_positions_after
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell VL-2 — total-overhang shrink: model drops 100→15, so the scrolled tail
// window [90,100) lies ENTIRELY past the new tail. Whatever offset the
// runtime holds afterwards, the list shows only live rows, mounts none past
// the tail, `row_at` never resolves an out-of-model index, and every a11y item
// is live.
//
// A mounted viewport re-clamps its offset on the extent commit, so the oracle
// is the re-clamped offset's live window (empty exactly when the offset is
// past the tail).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn shrink_far_below_window_shows_only_live_rows_and_row_at_never_oob() {
    let after = shrink_mounted_to(15);

    let want = expected_shown(after.offset_after, 15);
    assert_eq!(
        after.shown_after, want,
        "VL-2: after 100→15 the list must show exactly the live rows under offset {} \
         (empty only past the tail), got {:?}.",
        after.offset_after, after.shown_after
    );
    assert!(
        after.live_after.iter().all(|&i| i < 15),
        "VL-2: no mounted row may outlive the shrink past the live len 15: {:?}",
        after.live_after
    );
    for (k, r) in after.sweep_after.iter().enumerate() {
        if let Some(idx) = r {
            assert!(
                *idx < 15,
                "VL-2: row_at (sweep sample {k}) resolved index {idx} >= live len 15."
            );
        }
    }
    assert_eq!(
        after.ax_total_after, 15,
        "VL-2: accessibility_items().total must equal the live len 15, got {}.",
        after.ax_total_after
    );
    assert_eq!(
        after.ax_positions_after, want,
        "VL-2: the a11y window must enumerate exactly the shown live rows {want:?}, got {:?}.",
        after.ax_positions_after
    );
}
