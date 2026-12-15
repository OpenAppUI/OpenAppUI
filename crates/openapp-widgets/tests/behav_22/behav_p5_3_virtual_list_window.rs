//! **B18-v — VirtualList virtualization (paint-only visible window).**
//! Phase 5.3 p5-3-14. INDEX behavioral registry row B18.
//!
//! ## What this pins (band-aid-immune)
//!
//! The genuine virtualization guarantee: painting a `VirtualList` over a
//! 1,000,000-row `RangeModel` builds + paints ONLY the ~viewport-window rows,
//! NOT a million. The observable is a REAL spy: the `item_template` closure
//! bumps an `AtomicUsize TEMPLATE_CALLS` once per invocation, and a shared
//! `RefCell<Vec<usize>>` records every row index actually built. After a
//! paint:
//!
//! - `TEMPLATE_CALLS.load()` is a small constant (≈ the visible window span),
//!   and EMPHATICALLY `!= 1_000_000`;
//! - the queried-index set equals the contiguous `[first_visible,
//!   last_visible)` window (over `RangeModel(0..N)`, `item(i) == i`, so the
//!   built value IS the index).
//!
//! Scrolling `offset.y` by 100 rows and repainting shifts the window — the
//! newly-built indices start at row 100, NOT 0. The observable is the
//! row-builder call count + the built-index set — never a return value, trace,
//! or `NextWake` proxy.
//!
//! ## Why this is RED-for-the-right-reason before the card, greenable by it
//!
//! `VirtualList`/`virtual_list` are ABSENT before this card, so this file
//! cannot even compile until the widget lands; it greens on the SAME commit.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the D.4 `first/last_visible` window clamp so `paint()` iterates
//! `0..len()` drives `TEMPLATE_CALLS` to `len()` (1,000,000) and re-REDs the
//! `<= window_upper_bound` + `!= 1_000_000` assertions. Do NOT weaken, ignore,
//! invert, or delete this witness to pass.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_geo::Size;
use openapp_model::RangeModel;
use openapp_widgets::{virtual_list, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A tiny leaf row widget the `item_template` builds per visible row. It paints
// a single fill so the MockPainter records real ink, but the load-bearing spy
// is the per-call counter + the built-index recorder in the template closure.
struct SpyRow {
    index: usize,
    mounts: crate::common::RowMounts,
}
impl openapp_widget::Renderable for SpyRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(0x10, 0x10, 0x10, 0xFF)),
        );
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

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

const ROW_H: f32 = 22.0;
const VISIBLE_ROWS: usize = 20;
const N: usize = 1_000_000;

#[test]
fn virtual_list_paints_only_the_visible_window_over_a_million_rows() {
    // Card `w6-05b2-i` re-point. A row is a MOUNTED node now: a detached list
    // mounts none,
    // and the template runs once per row MINT — the visible window widened by
    // the one overscan default (`ItemRows::OVERSCAN`). The list mounted in
    // the production runtime; frame 1 counts the first mints, the scroll counts
    // the mints the 100-row jump causes, and `visible_after_scroll` is the
    // runtime's own answer to which rows a viewer sees (their window rects).
    let (calls_frame1, built_frame1, calls_after_scroll, built_after_scroll, visible_after_scroll) =
        on_main(|| {
            // Spies: total template calls + the exact row indices built.
            let template_calls = Rc::new(AtomicUsize::new(0));
            let built_indices: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let mounts = crate::common::RowMounts::new();

            let tc = Rc::clone(&template_calls);
            let bi = Rc::clone(&built_indices);
            let m = mounts.clone();
            // RangeModel(0..N): `item(i) == i`, so the built VALUE is the index.
            let model = RangeModel::new(0..N);
            let controller = ScrollController::new();
            let vlist = virtual_list(model, move |value: &usize, _| {
                tc.fetch_add(1, Ordering::SeqCst);
                bi.borrow_mut().push(*value);
                SpyRow {
                    index: *value,
                    mounts: m.clone(),
                }
            })
            .row_height(ROW_H)
            .scroll(controller.clone());

            // A viewport that fits exactly VISIBLE_ROWS rows.
            let size = Size {
                width: 300.0,
                height: VISIBLE_ROWS as f32 * ROW_H,
            };
            let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
                vlist,
                size,
                openapp_style::Theme::light(),
            );
            let tick = |probe: &mut crate::common::runtime_probe::RuntimeProbe| {
                let h = probe.harness_mut();
                for _ in 0..2 {
                    let _ = h.now();
                    let _ = h.tick();
                }
            };

            // ── Frame 1 — offset 0 ───────────────────────────────────────
            tick(&mut probe);
            let calls_frame1 = template_calls.load(Ordering::SeqCst);
            let built_frame1 = built_indices.borrow().clone();

            // ── Scroll by 100 rows ───────────────────────────────────────
            template_calls.store(0, Ordering::SeqCst);
            built_indices.borrow_mut().clear();
            controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 100.0 * ROW_H),
            );
            tick(&mut probe);
            let calls_after_scroll = template_calls.load(Ordering::SeqCst);
            let mut built_after_scroll = built_indices.borrow().clone();
            built_after_scroll.sort_unstable();
            let list = probe.root_id();
            let visible_after_scroll = mounts.visible(probe.harness_mut(), list);

            (
                calls_frame1,
                built_frame1,
                calls_after_scroll,
                built_after_scroll,
                visible_after_scroll,
            )
        });
    let overscan = openapp_widget::ItemRows::<usize>::OVERSCAN;

    // The visible-window upper bound: VISIBLE_ROWS exactly fits, plus at most
    // one partial-row fringe on each edge (ceil of the bottom). A generous
    // constant ceiling well below `len()`.
    let window_upper_bound = VISIBLE_ROWS + 4;

    // ── Frame 1 assertions (offset 0) ───────────────────────────────────
    assert!(
        calls_frame1 <= window_upper_bound,
        "B18-v: a VirtualList over {N} rows must build ONLY the visible window \
         (<= {window_upper_bound} rows), but the item_template fired {calls_frame1} \
         times. A non-virtualizing paint (revert the D.4 first/last_visible clamp \
         to iterate 0..len()) drives this to len() and FAILS here."
    );
    assert_ne!(
        calls_frame1, N,
        "B18-v: the item_template MUST NOT fire once per model row — that is the \
         exact non-virtualizing regression this witness exists to catch."
    );
    assert!(
        calls_frame1 >= VISIBLE_ROWS,
        "B18-v: the visible window must actually be painted — expected >= \
         {VISIBLE_ROWS} rows built at offset 0, got {calls_frame1}."
    );
    // The built indices are the contiguous window starting at row 0.
    assert_eq!(
        built_frame1.first().copied(),
        Some(0),
        "B18-v: at offset 0 the first built row index must be 0, got {:?}.",
        built_frame1.first()
    );
    assert!(
        built_frame1.iter().all(|&i| i < window_upper_bound),
        "B18-v: at offset 0 every built row index must fall inside the top window \
         (< {window_upper_bound}), got {built_frame1:?}."
    );

    // ── After-scroll assertions (offset = 100 rows) ─────────────────────
    assert!(
        calls_after_scroll <= window_upper_bound,
        "B18-v: after scrolling, the window is still O(visible) (<= \
         {window_upper_bound}), got {calls_after_scroll}."
    );
    assert_ne!(
        calls_after_scroll, N,
        "B18-v: still must not build every row after scroll"
    );
    assert_eq!(
        visible_after_scroll.first().copied(),
        Some(100),
        "B18-v: after scrolling offset.y by 100 rows, the window MUST shift — the \
         first VISIBLE row must be 100 (the row now at the viewport top), got \
         {visible_after_scroll:?}. A window that ignores the scroll offset would \
         still show 0 and FAIL here."
    );
    assert_eq!(
        visible_after_scroll,
        (100..100 + VISIBLE_ROWS).collect::<Vec<_>>(),
        "B18-v: after the scroll the viewer sees exactly rows [100, {}).",
        100 + VISIBLE_ROWS
    );
    assert!(
        built_after_scroll
            .iter()
            .all(|&i| (100 - overscan..100 + VISIBLE_ROWS + overscan).contains(&i)),
        "B18-v: after scroll, every minted index must fall inside the shifted window \
         widened by the overscan [{}, {}), got {built_after_scroll:?}.",
        100 - overscan,
        100 + VISIBLE_ROWS + overscan
    );
}
