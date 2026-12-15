//! Popup preservation across an equal-size edit followed by a narrower solve.
//! Candidate geometry/work is observed before constructing independent cold rigs.
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Dimension;
use openapp_test_worker::on_main;
use openapp_widget::test_support::layout_work_counts_for_test;
use openapp_widget::{
    FlexDirection, LayoutStyle, OverlayOrigin, PaintCtx, Popup, PopupAnchor, Renderable, Runtime,
    TaffyStyleContribution, Widget, WidgetArena,
};
use std::{
    cell::Cell,
    num::NonZeroU64,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
const WIDE: Size = Size {
    width: 200.0,
    height: 300.0,
};
const NARROW: Size = Size {
    width: 108.0,
    height: 300.0,
};
struct Root;
impl Renderable for Root {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
struct WrapLeaf {
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
}
impl Renderable for WrapLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.painted.set(self.marker.get());
    }
}
impl Widget for WrapLeaf {
    fn type_name(&self) -> &'static str {
        "W602WrapLeaf"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let glyphs: f32 = match self.marker.get() {
            0 => 20.0,
            3 => 45.0,
            _ => 25.0,
        };
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                match width {
                    Some(width) => Size {
                        width: (glyphs * 10.0).min(width),
                        height: (glyphs / (width / 10.0).floor().max(1.0)).ceil() * 20.0,
                    },
                    None => Size {
                        width: glyphs * 10.0,
                        height: 20.0,
                    },
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}
struct PopupColumn {
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
    child: Option<WidgetId>,
    fixed_height: bool,
}
impl Renderable for PopupColumn {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupColumn {
    fn type_name(&self) -> &'static str {
        "W602PopupColumn"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> LayoutStyle {
        {
            let mut sync_fixture = LayoutStyle::default();
            sync_fixture.height = self.fixed_height.then_some(Dimension::Px(300.0));
            sync_fixture
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = Some(
            arena
                .insert_dyn(Box::new(WrapLeaf {
                    marker: self.marker.clone(),
                    painted: self.painted.clone(),
                }))
                .0,
        );
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_padding(Insets::uniform(4.0)))
    }
}
fn tick(rt: &mut Runtime, size: Size) {
    rt.tick(&[], size, &mut MockPainter::new());
}
struct Rig {
    runtime: Runtime,
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
    popup: WidgetId,
    leaf: WidgetId,
}
fn rig(marker: u32, size: Size) -> Rig {
    rig_with_height(marker, size, true)
}
fn rig_with_height(marker: u32, size: Size, fixed_height: bool) -> Rig {
    static NEXT: AtomicU64 = AtomicU64::new(602_700);
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).unwrap(),
    ));
    let (root, _) = runtime.insert_dyn_scoped(Box::new(Root));
    runtime.set_root(root);
    tick(&mut runtime, size);
    let marker = runtime.scope_run(|| Signal::new(marker));
    let painted = Rc::new(Cell::new(u32::MAX));
    let popup = runtime
        .push_popup(
            Popup::new(PopupColumn {
                marker: marker.clone(),
                painted: painted.clone(),
                child: None,
                fixed_height,
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::space::Point::ZERO)),
            OverlayOrigin::Window,
        )
        .widget_id();
    for _ in 0..3 {
        tick(&mut runtime, size);
    }
    assert_eq!(runtime.popup_stack_depth(), 1);
    let leaf = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, _)| {
            (runtime.arena().get(id).unwrap().type_name() == "W602WrapLeaf").then_some(id)
        })
        .unwrap();
    Rig {
        runtime,
        marker,
        painted,
        popup,
        leaf,
    }
}
fn rect(rig: &Rig) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rig.runtime.bounds_for_test_support().get(rig.leaf).unwrap()
}
fn bits(rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> [u32; 4] {
    [
        rect.origin.x.to_bits(),
        rect.origin.y.to_bits(),
        rect.size.width.to_bits(),
        rect.size.height.to_bits(),
    ]
}
fn snapshot(rig: &Rig) -> Vec<(String, [u32; 4])> {
    let arena = rig.runtime.arena();
    let bounds = rig.runtime.bounds_for_test_support();
    let mut pending = vec![rig.popup];
    let mut out = Vec::new();
    while let Some(id) = pending.pop() {
        let widget = arena.get(id).unwrap();
        out.push((widget.type_name().to_owned(), bits(bounds.get(id).unwrap())));
        let mut children = Vec::new();
        widget.children(&mut children);
        pending.extend(children.into_iter().rev());
    }
    assert_eq!(
        out.len(),
        3,
        "actual popup wrapper, column and measured leaf"
    );
    out
}
#[test]
fn popup_equal_size_edit_then_resize_matches_new_cold_geometry() {
    on_main(|| {
        let mut warm = rig(0, WIDE);
        let original = snapshot(&warm);
        assert_eq!(
            rect(&warm).size,
            Size {
                width: 192.0,
                height: 40.0
            },
            "wide equal-size premise"
        );
        warm.marker.set(2);
        let _ = warm.runtime.flush_signals();
        tick(&mut warm.runtime, WIDE);
        assert_eq!(
            warm.painted.get(),
            2,
            "production paint reads the new content"
        );
        assert_eq!(
            snapshot(&warm),
            original,
            "equal-size edit keeps complete popup geometry"
        );
        let before = warm.runtime.root_solve_work_for_test();
        let popup_root = before
            .iter()
            .find(|(_, kind, _, _)| *kind == "Intrinsic")
            .expect("actual popup content root uses Intrinsic stamp")
            .0;
        let previous = before.iter().find(|row| row.0 == popup_root).unwrap().3;
        let _ = layout_work_counts_for_test();
        tick(&mut warm.runtime, NARROW);
        let after = warm.runtime.root_solve_work_for_test();
        assert_eq!(
            after.iter().find(|row| row.0 == popup_root).unwrap().3,
            previous + 1,
            "dirty popup resize invokes its retained intrinsic root exactly once"
        );
        let work = layout_work_counts_for_test();
        assert!(
            work.0 > 0 && work.1 > 0,
            "resize really solved/measured: {work:?}"
        );
        assert_eq!(
            rect(&warm).size,
            Size {
                width: 100.0,
                height: 60.0
            },
            "new closure survives until resize"
        );
        let candidate = snapshot(&warm);
        let cold = rig(2, NARROW);
        let old = rig(0, NARROW);
        assert_eq!(
            rect(&old).size.height,
            40.0,
            "old closure would produce a distinct wrong answer"
        );
        assert_eq!(
            candidate,
            snapshot(&cold),
            "independent fresh runtime, same final declaration, all subtree rectangle bits"
        );
        assert!(warm.runtime.check_root_layouts_for_test().unwrap() >= 2);
    });
}
#[test]
fn popup_equal_size_edit_uses_its_owner_memo_and_zero_solves() {
    on_main(|| {
        let mut warm = rig(0, WIDE);
        let original = snapshot(&warm);
        let _ = layout_work_counts_for_test();
        tick(&mut warm.runtime, WIDE);
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "unchanged popup is genuinely idle"
        );
        warm.marker.set(2);
        let _ = warm.runtime.flush_signals();
        let dirty = warm.runtime.arena().dirty_bits_for(warm.leaf).unwrap();
        assert!(
            dirty.paint_dirty() && !dirty.layout_dirty(),
            "edit must take the actual popup-owner same-size downgrade: {}",
            warm.runtime.t1_memo_snapshot_for_test(warm.leaf)
        );
        let _ = layout_work_counts_for_test();
        tick(&mut warm.runtime, WIDE);
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "equal-size edit does not solve or remeasure either root"
        );
        assert_eq!(warm.painted.get(), 2);
        assert_eq!(snapshot(&warm), original);
    });
}

#[test]
fn consumed_popup_restamp_does_not_solve_again_on_later_idle_frames() {
    on_main(|| {
        let mut warm = rig(0, WIDE);
        warm.marker.set(2);
        let _ = warm.runtime.flush_signals();
        tick(&mut warm.runtime, WIDE);
        tick(&mut warm.runtime, NARROW);
        assert_eq!(
            rect(&warm).size,
            Size {
                width: 100.0,
                height: 60.0
            }
        );
        let settled = snapshot(&warm);
        for _ in 0..3 {
            let before = warm.runtime.root_solve_work_for_test();
            let popup_root = before
                .iter()
                .find(|(_, kind, _, _)| *kind == "Intrinsic")
                .expect("actual popup content root uses Intrinsic stamp")
                .0;
            let previous = before.iter().find(|row| row.0 == popup_root).unwrap().3;
            let _ = layout_work_counts_for_test();
            tick(&mut warm.runtime, NARROW);
            let after = warm.runtime.root_solve_work_for_test();
            assert_eq!(
                after.iter().find(|row| row.0 == popup_root).unwrap().3,
                previous,
                "idle popup retains its actual root invocation count"
            );
            assert_eq!(layout_work_counts_for_test(), (0, 0), "a served producer pass cannot become pending merely because the frame counter advanced");
            assert_eq!(snapshot(&warm), settled);
        }
    });
}

#[test]
fn memo_probe_uses_popup_owner_without_work() {
    on_main(|| {
        let warm = rig(0, WIDE);
        let before = warm.runtime.root_solve_work_for_test();
        let _ = layout_work_counts_for_test();
        let receipt = warm
            .runtime
            .t1_measure_memo_at_bounds_for_test(warm.leaf)
            .unwrap();
        assert!(
            receipt.0 && receipt.1.is_some(),
            "actual popup owner has a fresh natural receipt"
        );
        assert!(
            warm.runtime
                .t1_memo_has_entry_at_committed_width_for_test(warm.leaf),
            "memo probe must inspect the measured popup leaf's owner"
        );
        assert_eq!(
            warm.runtime.root_solve_work_for_test(),
            before,
            "inspection never solves"
        );
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "inspection never measures"
        );
    });
}

#[test]
fn memo_probe_survives_unrelated_main_root_solve() {
    on_main(|| {
        let mut warm = rig(0, WIDE);
        let before = warm.runtime.root_solve_work_for_test();
        let main = warm.runtime.root().unwrap();
        let popup_root = before.iter().find(|r| r.1 == "Intrinsic").unwrap().0;
        let popup_before = before.iter().find(|r| r.0 == popup_root).unwrap();
        let main_before = before.iter().find(|r| r.0 == main).unwrap().3;
        assert!(warm.runtime.arena().mark_layout_dirty_for_test(main));
        tick(&mut warm.runtime, WIDE);
        let after = warm.runtime.root_solve_work_for_test();
        assert_eq!(
            after.iter().find(|r| r.0 == main).unwrap().3,
            main_before + 1,
            "another root really solved, advancing the runtime's layout frame"
        );
        assert_eq!(
            after.iter().find(|r| r.0 == popup_root).unwrap(),
            popup_before,
            "the popup's cached owner and solve epoch remain unchanged"
        );
        let receipt = warm
            .runtime
            .t1_measure_memo_at_bounds_for_test(warm.leaf)
            .unwrap();
        assert!(
            receipt.0 && receipt.1.is_some(),
            "owner receipt remains fresh after unrelated work"
        );
        let _ = layout_work_counts_for_test();
        assert!(
            warm.runtime
                .t1_memo_has_entry_at_committed_width_for_test(warm.leaf),
            "freshness must use this owner rather than the runtime's broader frame"
        );
        assert_eq!(layout_work_counts_for_test(), (0, 0));
        assert_eq!(warm.runtime.root_solve_work_for_test(), after);
    });
}

// Wider pre-stretch probes may only be bounded under a fixed-height chain.
// Auto-height owners retain the ordinary conservative solve and cold oracle.
#[test]
fn auto_height_popup_keeps_intrinsic_reflow_and_matches_cold() {
    on_main(|| {
        let mut warm = rig_with_height(0, WIDE, false);
        warm.marker.set(2);
        let _ = warm.runtime.flush_signals();
        assert!(
            warm.runtime
                .arena()
                .dirty_bits_for(warm.leaf)
                .unwrap()
                .layout_dirty(),
            "a content-sized ancestor excludes the bounded-probe downgrade"
        );
        let _ = layout_work_counts_for_test();
        tick(&mut warm.runtime, WIDE);
        let work = layout_work_counts_for_test();
        assert!(
            work.0 > 0 && work.1 > 0,
            "auto-height growth really solves and measures: {work:?}"
        );
        let candidate = snapshot(&warm);
        assert_eq!(
            candidate,
            snapshot(&rig_with_height(2, WIDE, false)),
            "auto-height warm result equals a fresh native tree"
        );
    });
}

#[test]
fn popup_growth_at_committed_width_still_reflows_and_matches_cold() {
    on_main(|| {
        let mut warm = rig(0, WIDE);
        warm.marker.set(3);
        let _ = warm.runtime.flush_signals();
        assert!(
            warm.runtime
                .arena()
                .dirty_bits_for(warm.leaf)
                .unwrap()
                .layout_dirty(),
            "actual committed-width height growth never takes the bounded-probe downgrade"
        );
        let _ = layout_work_counts_for_test();
        tick(&mut warm.runtime, WIDE);
        let work = layout_work_counts_for_test();
        assert!(
            work.0 > 0 && work.1 > 0,
            "actual growth solves and measures: {work:?}"
        );
        let candidate = snapshot(&warm);
        assert_eq!(
            rect(&warm).size.height,
            60.0,
            "new content requires a third wrapped line"
        );
        assert_eq!(
            candidate,
            snapshot(&rig(3, WIDE)),
            "growth uses the fresh closure"
        );
    });
}
