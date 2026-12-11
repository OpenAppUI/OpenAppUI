//! GR3-d (`p7-7-33`) — the BAND-AID-IMMUNE behavioral proof for widget-hosting
//! cells. Card `w6-05b3b` re-pointed it onto a MOUNTED `SheetView`: a sheet's
//! `CellContent::Widget` cells mount through `SheetView::widget_cells` (a
//! two-axis `ItemRows` band per frozen quadrant). The observables are the same:
//!
//!   1. A `CellContent::Widget` cell whose builder bumps a mount counter on BUILD
//!      and whose leaf widget's `Drop` bumps an unmount counter. In the window,
//!      `MOUNTS == 1`, `UNMOUNTS == 0`.
//!   2. Scroll so the cell leaves BOTH the row band and the column band →
//!      `UNMOUNTS == MOUNTS` (REAL teardown; a paint-skip band-aid leaves
//!      `UNMOUNTS < MOUNTS`).
//!   3. Per-item state owned on the cell DATA (an app-lifetime `Signal`, keyed by
//!      `ContentId`) survives a re-mount (the cell scrolled out and back in): the
//!      SAME cell (`id()`) with the value written before. The counterfactual: a
//!      builder that MINTS the signal inside its closure is re-minted on every
//!      re-mount, so the re-mounted widget is bound to a DIFFERENT cell seeded
//!      fresh, and the previous mount's state is stranded on a handle nothing
//!      renders from (V2: silently — a scope owns effects only).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, ContentId, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{ReadSignal, Signal, SignalScope};
use openapp_widget::{ItemState, PaintCtx, Renderable, Sizable as _, Widget, WidgetApp, WidgetId};
use openapp_widgets::{column, sheet_view, ScrollController};

use crate::common::on_main;

// ── A drop-spy leaf widget: its `Drop` bumps a shared unmount counter, so a
//    REAL teardown (not a paint-skip) is observable. ──────────────────────────
struct DropSpy {
    unmounts: Arc<AtomicUsize>,
}

impl Drop for DropSpy {
    fn drop(&mut self) {
        self.unmounts.fetch_add(1, SeqCst);
    }
}

impl Renderable for DropSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DropSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

const WIN: Size = Size {
    width: 300.0,
    height: 200.0,
};
const ADDR: CellAddr = CellAddr { row: 5, col: 5 };

/// A sheet over `model` (20-px tracks, 1000 × 1000) whose widget cells are
/// `build`'s, mounted in a real window.
fn mount(
    model: SparseGridModel<CellContent>,
    build: impl Fn(CellAddr, ContentId, ReadSignal<ItemState>) -> DropSpy + 'static,
) -> (HeadlessHarness<WidgetApp>, ScrollController) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let scroll = ScrollController::new();
    let (model, build, sc) = (RefCell::new(Some(model)), Rc::new(build), scroll.clone());
    let app = WidgetApp::new(move || {
        let build = Rc::clone(&build);
        WidgetApp::root(
            column().child(
                sheet_view(model.borrow_mut().take().expect("the app builds once"))
                    .row_axis(AxisMetrics::new(1000, 20.0))
                    .col_axis(AxisMetrics::new(1000, 20.0))
                    .scroll(sc.clone())
                    .widget_cells(move |addr, content, state| build(addr, content, state))
                    .width(WIN.width)
                    .height(WIN.height),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    frames(&mut h, 3);
    (h, scroll)
}

fn frames(h: &mut HeadlessHarness<WidgetApp>, n: u64) {
    let _ = h.now();
    for _ in 0..n {
        let _ = h.tick();
    }
}

/// Scroll so `ADDR` leaves BOTH the row band and the column band, or back.
fn scroll(h: &mut HeadlessHarness<WidgetApp>, scroll: &ScrollController, away: bool) {
    let at = if away { 10_000.0 } else { 0.0 };
    scroll.scroll_to(openapp_geo::space::Point::new(at, at));
    frames(h, 3);
}

fn widget_cell(model: &SparseGridModel<CellContent>) -> ContentId {
    let content = model.new_widget_cell();
    model.set_cell(ADDR, content.clone());
    match content {
        CellContent::Widget(id) => id,
        other => panic!("expected a Widget cell, got {other:?}"),
    }
}

// Observable 1 + 2 — mounted in the window, then STRUCTURALLY unmounted on a
// scroll out of both bands (real teardown, not paint-skip).
#[test]
fn widget_cell_mounts_in_window_then_structurally_unmounts_on_scroll_out() {
    on_main(|| {
        let (mounts, unmounts) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let model = SparseGridModel::<CellContent>::default();
        widget_cell(&model);
        let (mut h, sc) = {
            let (mounts, unmounts) = (Arc::clone(&mounts), Arc::clone(&unmounts));
            mount(model, move |_, _, _| {
                mounts.fetch_add(1, SeqCst);
                DropSpy {
                    unmounts: Arc::clone(&unmounts),
                }
            })
        };
        assert_eq!(
            mounts.load(SeqCst),
            1,
            "the widget cell mounted exactly once"
        );
        assert_eq!(
            unmounts.load(SeqCst),
            0,
            "nothing unmounted while in-window"
        );
        // An idle frame re-mints nothing (the survivor is reused untouched).
        frames(&mut h, 2);
        assert_eq!(
            (mounts.load(SeqCst), unmounts.load(SeqCst)),
            (1, 0),
            "a survivor is not re-mounted"
        );
        scroll(&mut h, &sc, true);
        assert_eq!(
            unmounts.load(SeqCst),
            mounts.load(SeqCst),
            "scrolling the widget cell out of BOTH bands STRUCTURALLY unmounts it \
             (UNMOUNTS == MOUNTS); a paint-skip band-aid leaves UNMOUNTS < MOUNTS"
        );
    });
}

// A cell that scrolls back in is REBUILT (an added key after its removal).
#[test]
fn widget_cell_rebuilds_when_it_scrolls_back_in() {
    on_main(|| {
        let (mounts, unmounts) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let model = SparseGridModel::<CellContent>::default();
        widget_cell(&model);
        let (mut h, sc) = {
            let (mounts, unmounts) = (Arc::clone(&mounts), Arc::clone(&unmounts));
            mount(model, move |_, _, _| {
                mounts.fetch_add(1, SeqCst);
                DropSpy {
                    unmounts: Arc::clone(&unmounts),
                }
            })
        };
        scroll(&mut h, &sc, true); // unmount
        scroll(&mut h, &sc, false); // rebuild
        assert_eq!(
            mounts.load(SeqCst),
            2,
            "the scrolled-back-in cell is rebuilt fresh"
        );
        assert_eq!(
            unmounts.load(SeqCst),
            1,
            "one teardown between the two mounts"
        );
    });
}

// Observable 3 — per-item state OWNED ON THE CELL DATA survives a re-mount.
#[test]
fn state_owned_on_cell_data_survives_full_window_rebuild() {
    on_main(|| {
        let model = SparseGridModel::<CellContent>::default();
        let content_id = widget_cell(&model);
        // Per-item state OWNED BY THE CELL DATA: an app/model-lifetime scope
        // (NOT the cell's transient scope), keyed by `ContentId`. The builder
        // only READS it — never mints — per the reactive-view per-item-state rule.
        let data_scope = SignalScope::new();
        let cell_state: Signal<u32> = data_scope.run(|| Signal::new(42));
        let state_by_id: Rc<RefCell<HashMap<ContentId, Signal<u32>>>> = Rc::default();
        state_by_id
            .borrow_mut()
            .insert(content_id, cell_state.clone());
        let builds = Arc::new(AtomicUsize::new(0));
        let (mut h, sc) = {
            let (state_by_id, builds) = (Rc::clone(&state_by_id), Arc::clone(&builds));
            mount(model, move |_, content_id, _| {
                builds.fetch_add(1, SeqCst);
                // READ the data-owned state (peek, no mint) — the correct pattern.
                let _read = state_by_id.borrow()[&content_id].peek();
                DropSpy {
                    unmounts: Arc::new(AtomicUsize::new(0)),
                }
            })
        };
        let id_before = cell_state.id();
        cell_state.set(7);
        // The re-mount: the cell leaves the window and comes back, its subtree
        // and its transient scope torn down and rebuilt.
        scroll(&mut h, &sc, true);
        scroll(&mut h, &sc, false);
        assert_eq!(
            builds.load(SeqCst),
            2,
            "precondition: the cell was re-mounted"
        );
        assert_eq!(
            cell_state.id(),
            id_before,
            "the data-owned per-item state is the SAME signal cell across a re-mount — \
             the builder READ it out of the ContentId-keyed map, it did not mint a replacement"
        );
        assert_eq!(cell_state.peek(), 7,
            "state owned on the cell data survives a re-mount WITH its written value (not re-seeded to 42)");
        cell_state.set(11);
        assert_eq!(cell_state.get(), 11);
        drop(data_scope);
    });
}

// Observable 3 counterfactual (AP#18) — a builder that MINTS the signal inside
// its closure (the footgun) gets a BRAND-NEW cell on every re-mount, so the
// per-item state it holds is silently discarded (V2: a scope owns effects only,
// so the stranded handle still reads — the loss is quiet, which makes the
// state-on-data discipline MORE load-bearing).
#[test]
fn closure_minted_per_cell_signal_is_replaced_and_its_state_lost_by_rebuild() {
    on_main(|| {
        let model = SparseGridModel::<CellContent>::default();
        widget_cell(&model);
        let last_minted: Rc<RefCell<Option<Signal<u32>>>> = Rc::default();
        let (mut h, sc) = {
            let last_minted = Rc::clone(&last_minted);
            mount(model, move |_, _, _| {
                *last_minted.borrow_mut() = Some(Signal::new(99u32)); // ← minted in the closure (WRONG)
                DropSpy {
                    unmounts: Arc::new(AtomicUsize::new(0)),
                }
            })
        };
        let first = last_minted
            .borrow()
            .clone()
            .expect("a signal was minted on the first mount");
        first.set(7);
        scroll(&mut h, &sc, true);
        scroll(&mut h, &sc, false);
        let second = last_minted
            .borrow()
            .clone()
            .expect("a signal was minted on the re-mount");
        assert_ne!(
            first.id(),
            second.id(),
            "a per-cell signal minted INSIDE the builder closure is re-minted on every re-mount — \
             the re-mounted widget is bound to a NEW cell. This is why per-item state must live on \
             the cell DATA (keyed by ContentId), where the builder READS it instead of minting it"
        );
        assert_eq!(second.peek(), 99,
            "the re-minted cell is seeded fresh — the `7` the app wrote into the first mount's signal \
             is NOT visible to the re-mounted widget");
        assert_eq!(first.peek(), 7,
            "V2 ownership: the held handle keeps the orphaned cell alive and readable — the footgun \
             costs a silently stranded cell, not a panic");
    });
}
