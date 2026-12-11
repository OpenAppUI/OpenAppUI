//! Collection regions are prepared without drawing or per-item geometry nodes.
use crate::common::runtime_probe::RuntimeProbe;
use crate::common::{on_main, prepare_widget_geometry};
use openapp_geo::{Point, Rect, Size};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::Widget;

#[test]
fn list_metrics_and_row_selection_exist_before_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let list_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let list = openapp_widgets::list_view(
                openapp_model::RangeModel::new(0..100),
                |_row: &usize, _| openapp_widgets::text("row"),
            )
            .selection(list_sel.clone(), |v: &usize| *v)
            .row_height(24.0);
            let bounds = Rect::new(40.0, 40.0, 200.0, 96.0);
            // Card `w6-05a` re-point (SUBJECT): the list mounted at its
            // non-zero origin in the production runtime, the click the
            // harness's; a click's row is the runtime's item host's, through
            // the committed frame.
            let mut probe = RuntimeProbe::mount_placed(
                list,
                bounds,
                Size {
                    width: 320.0,
                    height: 200.0,
                },
                Theme::light(),
            );
            let _ = probe.harness_mut().click_at(Point::new(60.0, 45.0));
            assert!(list_sel.peek().contains(&0));
            assert!(!list_sel.peek().contains(&1));

            // w5-14b — the scroll metrics are the MOUNTED list's declaration's:
            // a layout (which prepares geometry) commits them, before any paint.
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
                std::num::NonZeroU64::new(0x16_0001).unwrap(),
            ));
            let mounted = runtime.scope_run(|| {
                openapp_widgets::list_view(
                    openapp_model::RangeModel::new(0..100),
                    |_row: &usize, _| openapp_widgets::text("row"),
                )
                .row_height(24.0)
            });
            let controller = mounted.controller().clone();
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(mounted));
            runtime.set_root(id);
            runtime.layout(bounds.size);
            assert_eq!(controller.viewport_size_signal().peek(), bounds.size);
            assert_eq!(controller.content_size_signal().peek().height, 2400.0);
        });
    });
}

#[derive(Clone)]
struct Node(&'static str);
impl Node {
    fn label(&self) -> &str {
        self.0
    }
    fn is_expandable(&self) -> bool {
        self.0 == "root"
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct Model {
    node: [Node; 2],
    notifier: openapp_model::TreeNotifier,
}
impl openapp_model::TreeNavigation for Model {
    type NodeId = usize;
    fn root_untracked(&self) -> usize {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 { vec![1] } else { vec![] })
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for Model {
    type Item = Node;

    fn parent_untracked(&self, id: usize) -> Option<usize> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: usize) -> Option<Node> {
        let node: &Node = { &self.node[id] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: usize) -> bool {
        let node: &Node = { &self.node[id] };
        node.is_expandable()
    }
}

#[test]
fn tree_hit_uses_current_nonzero_origin_before_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tree = openapp_widgets::Tree::new(
                Model {
                    node: [Node("root"), Node("leaf")],
                    notifier: Default::default(),
                },
                openapp_widgets::TreeCell::display,
            );
            let selection = tree.selection_signal().clone();
            // Card `w6-05a` re-point (SUBJECT): the tree mounted at its
            // non-zero origin in the production runtime, the click the
            // harness's.
            let mut probe = RuntimeProbe::mount_placed(
                tree,
                Rect::new(40.0, 40.0, 200.0, 100.0),
                Size {
                    width: 320.0,
                    height: 200.0,
                },
                Theme::light(),
            );
            let _ = probe.harness_mut().click_at(Point::new(100.0, 45.0));
            assert_eq!(selection.peek().first().copied(), Some(0));
        });
    });
}

#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;
use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

#[test]
fn menu_anchor_and_activation_exist_before_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = std::rc::Rc::new(std::cell::Cell::new(false));
            let action = fired.clone();
            let mut menu =
                openapp_widgets::Menu::new(vec![{
        let __u48_label = "Action";
        let __u48_shortcut = None;
        let __u48_callback = move || action.set(true);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        openapp_platform_services::MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_16.collection_geometry_preparation.rs:150", __u48_sink)
    }]);
            let _source = prepare_widget_geometry(&mut menu, openapp_geo::space::Rect::new(40.0, 40.0, 200.0, 40.0));
            let row = menu
                .row_anchor_rect(0)
                .expect("prepared row anchor before paint");
            // This row is Local to the explicit (40,40) allocation.
            assert!(40.0 + row.origin.x >= 40.0 && 40.0 + row.origin.y >= 40.0);
            // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are
            // its items — the runtime resolves the row under a press from the
            // geometry it PREPARED — so the activation half mounts the menu on
            // a runtime, runs layout and the preparation pass (NO painter), and
            // presses its row through the runtime.
            let action = fired.clone();
            let live = openapp_widgets::Menu::new(vec![{
        let __u48_label = "Action";
        let __u48_shortcut = None;
        let __u48_callback = move || action.set(true);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        openapp_platform_services::MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_16.collection_geometry_preparation.rs:168", __u48_sink)
    }]);
            let mut m = MenuOnARuntime::mount_unpainted(1_6001, live, menu_on_a_runtime::Point::new(40.0, 40.0));
            let at = m.row_center(0);
            let _ = runtime_input::press(&mut m.rt, at).down;
            assert!(fired.get());
        });
    });
}

#[derive(Clone)]
struct MutableList {
    values: std::rc::Rc<std::cell::RefCell<Vec<u32>>>,
    changes: openapp_model::Notifier<openapp_model::ListChange>,
}
impl MutableList {
    fn push(&self, value: u32) {
        let index = self.values.borrow().len();
        self.values.borrow_mut().push(value);
        self.changes.notify(&openapp_model::ListChange::Inserted {
            start: index,
            len: 1,
        });
    }
}
impl openapp_model::ListModel for MutableList {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.values.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.values.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for MutableList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.changes.clone()
    }
}

#[test]
fn model_events_invalidate_prepared_rows_for_virtual_list_and_list_view() {
    on_main(|| {
        for selection_wrapper in [false, true] {
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let (view, model, built) = runtime.scope_run(|| {
                let model = MutableList {
                    values: std::rc::Rc::new(std::cell::RefCell::new(vec![1])),
                    changes: openapp_model::Notifier::<openapp_model::ListChange>::new(),
                };
                let built = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let observer = built.clone();
                let make_row = move |value: &u32,
                                         _: openapp_signals::ReadSignal<
                        openapp_widget::ItemState,
                    >| {
                        observer.borrow_mut().push(*value);
                        openapp_widgets::text(value.to_string())
                    };
                let view: Box<dyn Widget> = if selection_wrapper {
                    Box::new(openapp_widgets::list_view(model.clone(), make_row))
                } else {
                    Box::new(openapp_widgets::virtual_list(model.clone(), make_row))
                };
                (view, model, built)
            });
            let (root, _) = runtime.insert_dyn_scoped(view);
            runtime.set_root(root);
            runtime.layout(openapp_geo::Size {
                width: 200.0,
                height: 100.0,
            });
            runtime.prepare_geometry();
            built.borrow_mut().clear();
            model.push(2);
            // Card `w6-05b2-i` re-point. A row is a MOUNTED node
            // now, minted by the layout's row commit: the frame's dirt is
            // applied and its layout runs (the moved content revision re-mints
            // the band: both rows).
            let frame = |runtime: &mut openapp_widget::Runtime| {
                openapp_signals::SignalRuntime::flush();
                runtime.drain_pending_signal_dirty();
                runtime.layout(openapp_geo::Size {
                    width: 200.0,
                    height: 100.0,
                });
                runtime.prepare_geometry();
            };
            frame(&mut runtime);
            assert_eq!(
                &*built.borrow(),
                &[1, 2],
                "a model event must rebuild the current visible rows"
            );
            frame(&mut runtime);
            assert_eq!(
                &*built.borrow(),
                &[1, 2],
                "an unchanged query must not rebuild the visible rows"
            );
        }
    });
}

fn specialized_wave_list_offset_case(origin: Point) {
    on_main(move || {
        let list_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
        let list =
            openapp_widgets::list_view(openapp_model::RangeModel::new(0..100), |_: &usize, _| {
                openapp_widgets::text("row")
            })
            .selection(list_sel.clone(), |v: &usize| *v)
            .row_height(24.0);
        let controller = list.controller().clone();
        let bounds = Rect::new(origin.x, origin.y, 200.0, 96.0);
        // Card `w6-05a` re-point (SUBJECT): the list mounted at `origin` in the
        // production runtime, scrolled two rows, the click the harness's; the
        // item geometry folds the offset in once and the committed frame
        // translates once.
        let mut probe = RuntimeProbe::mount_placed(
            list,
            bounds,
            Size {
                width: 320.0,
                height: 240.0,
            },
            Theme::light(),
        );
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 48.0));
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let _ = probe
            .harness_mut()
            .click_at(Point::new(origin.x + 10.0, origin.y + 5.0));
        assert!(
            list_sel.peek().contains(&2),
            "viewport first row must apply scroll offset exactly once"
        );
        assert!(!list_sel.peek().contains(&0));
        assert!(!list_sel.peek().contains(&4));
    });
}
#[test]
fn specialized_wave_list_scroll_offset_once() {
    specialized_wave_list_offset_case(Point::ZERO);
}
#[test]
fn specialized_wave_list_scroll_and_translation_once() {
    specialized_wave_list_offset_case(Point::new(73.0, 91.0));
}

/// A row that records its mount (the mounted-row oracle's fixture).
struct MountedRow {
    index: usize,
    mounts: crate::common::RowMounts,
}
impl openapp_widget::Renderable for MountedRow {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for MountedRow {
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

// Card `w6-05b2-i` re-point. A row is a MOUNTED node now: a detached list
// mounts none.
// The list inside the scroll area that owns its offset, mounted in a
// 200×48 window; the rows a viewer sees through that viewport are {2, 3}, and
// the list mounts only its band around them (never the whole allocation).
#[test]
fn specialized_wave_parent_scrolled_list_only_prepares_parent_viewport() {
    on_main(|| {
        let controller = openapp_widgets::ScrollController::new();
        let mounts = crate::common::RowMounts::new();
        let (m, c) = (mounts.clone(), controller.clone());
        // The scroll area adopts the list: both are built in the app's build session.
        let app = openapp_widget::WidgetApp::new(move || {
            let m = m.clone();
            let list = openapp_widgets::VirtualList::new(
                openapp_model::RangeModel::new(0..100),
                move |row: &usize, _| MountedRow {
                    index: *row,
                    mounts: m.clone(),
                },
            )
            .row_height(24.0)
            .scroll(c.clone())
            .parent_offset_windowing(true);
            openapp_widget::WidgetApp::root(
                openapp_widgets::scroll_area(list).with_controller(c.clone()),
            )
        });
        let mut h = crate::common::MountSpec::new(openapp_geo::Size {
            width: 200.0,
            height: 48.0,
        })
        .unpainted()
        .install(app);
        let settle =
            |h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
                for _ in 0..2 {
                    let _ = h.now();
                    let _ = h.tick();
                }
            };
        settle(&mut h);
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 48.0));
        settle(&mut h);
        let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
        let root = rt.root().expect("the scroll area is the root");
        let list = rt
            .descendants(root)
            .into_iter()
            .find(|id| {
                rt.arena()
                    .get(*id)
                    .is_some_and(|w| w.type_name() == "VirtualList")
            })
            .expect("the list is mounted");
        let viewport = h.widget_bounds(root).expect("the scroll area is laid out");
        let shown = mounts.visible_in(&h, list, viewport);
        assert_eq!(shown,vec![2usize,3],"parent-owned scrolling must window against the parent viewport, not the full content allocation");
        let overscan = openapp_widget::ItemRows::<usize>::OVERSCAN;
        let live: Vec<usize> = mounts.live(&h, list).into_iter().map(|(i, _)| i).collect();
        assert!(live.iter().all(|i|(2usize.saturating_sub(overscan)..4+overscan).contains(i)),
            "the parent-windowed list mounts only its band around the shown rows {shown:?}, got {live:?}");
    });
}
