//! The document widgets' handles exist before their widget: made with
//! `XHandle::new()`, given with `.with_handle(&h)`, inert until the widget
//! mounts, and their signal accessors return the SAME signal on every call,
//! unattached and attached (a per-call derived made a computed label repaint
//! every frame — see behav_49 `behav_ergo_d2b_handle_signals_are_stable`).
//! Pinned for worker C's families: kanban board, node graph, timeline,
//! scheduler and token field.
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{ReadSignal, Signal, SignalRuntime};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::*;

type Harness = HeadlessHarness<WidgetApp>;

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> Harness {
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(build()));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 900.,
        height: 600.,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
    h
}

/// Two calls of one accessor return one signal.
fn same<T>(a: ReadSignal<T>, b: ReadSignal<T>, what: &str) {
    assert_eq!(a.id(), b.id(), "{what}: one signal per accessor");
}

fn board() -> KanbanDocument {
    KanbanDocument::new(
        vec![
            KanbanColumn::new(KanbanColumnId::new(1), "Backlog"),
            KanbanColumn::new(KanbanColumnId::new(2), "Done"),
        ],
        vec![KanbanCard::new(
            KanbanCardId::new(11),
            KanbanColumnId::new(1),
            "Card",
        )],
    )
}
fn graph() -> GraphDocument {
    GraphDocument::new(
        vec![GraphNode::new(GraphNodeId::new(1), "Node", 0., 0.)],
        vec![],
        vec![],
    )
}
fn timeline() -> TimelineDocument {
    TimelineDocument::new(
        TimelineTimebase::new(1000),
        vec![TimelineTrack::new(TimelineTrackId::new(1), "Video")],
        vec![TimelineClip::new(
            TimelineClipId::new(10),
            TimelineTrackId::new(1),
            "Clip",
            0,
            1000,
        )],
    )
}
fn schedule() -> ScheduleDocument {
    ScheduleDocument::new(vec![ScheduleEvent::new(
        ScheduleEventId::new(1),
        "Review",
        ScheduleRange::AllDay(
            CalendarDate::from_ymd(2026, 11, 1),
            CalendarDate::from_ymd(2026, 11, 2),
        ),
    )])
}
fn utc() -> CivilTimeZone {
    CivilTimeZone::named("UTC").unwrap()
}
fn tokens() -> ReadSignal<Vec<TokenOption<u32>>> {
    Signal::new(vec![TokenOption::new(1, "One"), TokenOption::new(2, "Two")]).read_only()
}

#[test]
fn kanban_handle_signals_are_stable_unattached_and_attached() {
    openapp_widgets_testkit::on_main(|| {
        let handle = KanbanBoardHandle::new();
        same(
            handle.selected_signal(),
            handle.selected_signal(),
            "selected",
        );
        same(
            handle.error_signal(),
            handle.clone().error_signal(),
            "error",
        );
        let _h = {
            let handle = handle.clone();
            mount(move || {
                Box::new(
                    KanbanBoard::new(Signal::new(board()))
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        same(
            handle.selected_signal(),
            handle.selected_signal(),
            "selected",
        );
        same(handle.error_signal(), handle.error_signal(), "error");
    });
}

#[test]
fn a_pre_made_kanban_handle_drives_the_board() {
    openapp_widgets_testkit::on_main(|| {
        let handle = KanbanBoardHandle::new();
        let early = handle.selected_signal();
        let card = KanbanCardId::new(11);
        let moved = KanbanMove::new(card, KanbanColumnId::new(2), None);
        assert_eq!(
            handle.move_card(moved).unwrap_err().kind(),
            PropertyErrorKind::Unavailable,
            "inert before mount"
        );
        assert!(!handle.select(card));
        let source = Signal::new(board());
        let _h = {
            let (handle, source) = (handle.clone(), source.clone());
            mount(move || {
                Box::new(
                    KanbanBoard::new(source.clone())
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        assert!(handle.move_card(moved).unwrap());
        assert_eq!(source.peek().cards[0].column, KanbanColumnId::new(2));
        assert!(handle.select(card));
        SignalRuntime::flush();
        assert_eq!(
            early.get(),
            Some(card),
            "the early signal follows the board"
        );
    });
}

#[test]
fn graph_handle_signals_are_stable_unattached_and_attached() {
    openapp_widgets_testkit::on_main(|| {
        let handle = NodeGraphHandle::new();
        same(
            handle.selection_signal(),
            handle.selection_signal(),
            "selection",
        );
        same(
            handle.error_signal(),
            handle.clone().error_signal(),
            "error",
        );
        assert!(!handle.view_handle().is_live());
        let _h = {
            let handle = handle.clone();
            mount(move || {
                Box::new(
                    NodeGraph::new(Signal::new(graph()))
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        same(
            handle.selection_signal(),
            handle.selection_signal(),
            "selection",
        );
        same(handle.error_signal(), handle.error_signal(), "error");
    });
}

#[test]
fn a_pre_made_graph_handle_drives_the_graph() {
    openapp_widgets_testkit::on_main(|| {
        let handle = NodeGraphHandle::new();
        let early = handle.selection_signal();
        let node = GraphObject::Node(GraphNodeId::new(1));
        assert!(!handle.select(node), "inert before mount");
        let source = Signal::new(graph());
        let _h = {
            let (handle, source) = (handle.clone(), source.clone());
            mount(move || Box::new(NodeGraph::new(source.clone()).unwrap().with_handle(&handle)))
        };
        assert!(handle.view_handle().is_live());
        assert!(handle.select(node));
        SignalRuntime::flush();
        assert_eq!(
            early.get(),
            Some(node),
            "the early signal follows the graph"
        );
        assert!(handle
            .edit(GraphEdit::MoveNode {
                id: GraphNodeId::new(1),
                x: 40.,
                y: 50.,
            })
            .unwrap());
        assert_eq!(source.peek().nodes[0].x, 40.);
    });
}

#[test]
fn timeline_handle_signals_are_stable_unattached_and_attached() {
    openapp_widgets_testkit::on_main(|| {
        let handle = TimelineViewHandle::new();
        same(
            handle.selection_signal(),
            handle.selection_signal(),
            "selection",
        );
        same(
            handle.playhead_signal(),
            handle.playhead_signal(),
            "playhead",
        );
        same(
            handle.error_signal(),
            handle.clone().error_signal(),
            "error",
        );
        let _h = {
            let handle = handle.clone();
            mount(move || {
                Box::new(
                    TimelineView::new(Signal::new(timeline()))
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        same(
            handle.selection_signal(),
            handle.selection_signal(),
            "selection",
        );
        same(
            handle.playhead_signal(),
            handle.playhead_signal(),
            "playhead",
        );
        same(handle.error_signal(), handle.error_signal(), "error");
    });
}

#[test]
fn a_pre_made_timeline_handle_drives_the_timeline() {
    openapp_widgets_testkit::on_main(|| {
        let handle = TimelineViewHandle::new();
        let playhead = handle.playhead_signal();
        handle.set_playhead(500);
        assert_eq!(playhead.get(), 0, "inert before mount");
        let source = Signal::new(timeline());
        let _h = {
            let (handle, source) = (handle.clone(), source.clone());
            mount(move || {
                Box::new(
                    TimelineView::new(source.clone())
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        handle.set_playhead(500);
        SignalRuntime::flush();
        assert_eq!(playhead.get(), 500, "the early signal follows the timeline");
        assert!(handle
            .edit(TimelineEdit::RenameClip {
                id: TimelineClipId::new(10),
                label: "Renamed".into(),
            })
            .unwrap());
        assert_eq!(source.peek().clips[0].label, "Renamed");
    });
}

#[test]
fn scheduler_handle_signals_are_stable_unattached_and_attached() {
    openapp_widgets_testkit::on_main(|| {
        let handle = SchedulerViewHandle::new();
        let check = |h: &SchedulerViewHandle| {
            same(h.selection_signal(), h.selection_signal(), "selection");
            same(h.mode_signal(), h.clone().mode_signal(), "mode");
            same(h.anchor_signal(), h.anchor_signal(), "anchor");
            same(h.display_zone_signal(), h.display_zone_signal(), "zone");
            same(h.projection_signal(), h.projection_signal(), "projection");
            same(h.window_signal(), h.window_signal(), "window");
            same(h.error_signal(), h.error_signal(), "error");
        };
        check(&handle);
        let _h = {
            let handle = handle.clone();
            mount(move || {
                Box::new(
                    SchedulerView::new(
                        Signal::new(schedule()),
                        CalendarDate::from_ymd(2026, 11, 1),
                        utc(),
                    )
                    .unwrap()
                    .with_handle(&handle),
                )
            })
        };
        check(&handle);
    });
}

#[test]
fn a_pre_made_scheduler_handle_drives_the_scheduler() {
    openapp_widgets_testkit::on_main(|| {
        let handle = SchedulerViewHandle::new();
        let mode = handle.mode_signal();
        let window = handle.window_signal();
        handle.set_mode(ScheduleMode::Day);
        assert_eq!(mode.get(), ScheduleMode::Week, "inert before mount");
        assert_eq!(window.get(), None);
        let source = Signal::new(schedule());
        let _h = {
            let (handle, source) = (handle.clone(), source.clone());
            mount(move || {
                Box::new(
                    SchedulerView::new(source.clone(), CalendarDate::from_ymd(2026, 11, 1), utc())
                        .unwrap()
                        .with_handle(&handle),
                )
            })
        };
        handle.set_mode(ScheduleMode::Day);
        SignalRuntime::flush();
        assert_eq!(mode.get(), ScheduleMode::Day, "the early signal follows");
        assert!(window.get().is_some(), "the early window follows");
        assert!(handle
            .edit(ScheduleEdit::Delete(ScheduleEventId::new(1)))
            .unwrap());
        assert!(source.peek().events.is_empty());
    });
}

#[test]
fn token_handle_signals_are_stable_unattached_and_attached() {
    openapp_widgets_testkit::on_main(|| {
        let handle = TokenFieldHandle::<u32>::new();
        same(
            handle.selected_signal(),
            handle.selected_signal(),
            "selected",
        );
        same(
            handle.query_signal(),
            handle.clone().query_signal(),
            "query",
        );
        same(handle.error_signal(), handle.error_signal(), "error");
        let _h = {
            let handle = handle.clone();
            mount(move || {
                Box::new(token_field(Signal::new(vec![1u32]), tokens()).with_handle(&handle))
            })
        };
        same(
            handle.selected_signal(),
            handle.selected_signal(),
            "selected",
        );
        same(handle.query_signal(), handle.query_signal(), "query");
        same(handle.error_signal(), handle.error_signal(), "error");
    });
}

#[test]
fn a_pre_made_token_handle_drives_the_field() {
    openapp_widgets_testkit::on_main(|| {
        let handle = TokenFieldHandle::<u32>::new();
        let early = handle.selected_signal();
        assert_eq!(
            handle.add(2),
            Err(TokenFieldError::Retired),
            "inert before mount"
        );
        assert!(early.get().is_empty());
        let selected = Signal::new(vec![1u32]);
        let _h = {
            let (handle, selected) = (handle.clone(), selected.clone());
            mount(move || Box::new(token_field(selected.clone(), tokens()).with_handle(&handle)))
        };
        SignalRuntime::flush();
        assert_eq!(early.get(), vec![1], "the early signal follows the field");
        assert_eq!(handle.add(2), Ok(true));
        assert_eq!(selected.peek(), vec![1, 2]);
    });
}

/// Mount `build(n)` for incarnation `n`, rebuilt when `incarnation` changes.
fn mount_rebuilt(
    incarnation: &Signal<u32>,
    build: impl Fn(u32) -> Box<dyn Widget> + 'static,
) -> Harness {
    openapp_text::install_default_text_model_registry_factory();
    let incarnation = incarnation.clone();
    let build = std::rc::Rc::new(build);
    let app = WidgetApp::new(move || {
        let build = build.clone();
        WidgetApp::root(openapp_widget::dynamic(
            incarnation.clone(),
            (),
            move |n: &u32, _| build(*n),
        ))
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 900.,
        height: 600.,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
    h
}
fn frames(h: &mut Harness) {
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
}

/// The scroll controller a handle hands out before mount is the one the
/// mounted widget scrolls with: the engine commits the mounted viewport into
/// it, before and after a rebuild.
#[test]
fn kanban_and_scheduler_controllers_exist_before_mount_and_are_the_mounted_ones() {
    openapp_widgets_testkit::on_main(|| {
        let board_handle = KanbanBoardHandle::new();
        let schedule_handle = SchedulerViewHandle::new();
        let board_scroll = board_handle.controller();
        let schedule_scroll = schedule_handle.controller();
        assert_eq!(board_scroll.viewport_size_signal().peek(), Size::default());
        assert_eq!(
            schedule_scroll.viewport_size_signal().peek(),
            Size::default()
        );
        let incarnation = Signal::new(1u32);
        let mut h = {
            let (board_handle, schedule_handle) = (board_handle.clone(), schedule_handle.clone());
            mount_rebuilt(&incarnation, move |_| {
                Box::new(
                    column()
                        .fill()
                        .child(
                            container().height(250.).body(
                                KanbanBoard::new(Signal::new(board()))
                                    .unwrap()
                                    .with_handle(&board_handle),
                            ),
                        )
                        .child(
                            container().height(300.).body(
                                SchedulerView::new(
                                    Signal::new(schedule()),
                                    CalendarDate::from_ymd(2026, 11, 1),
                                    utc(),
                                )
                                .unwrap()
                                .with_handle(&schedule_handle),
                            ),
                        ),
                )
            })
        };
        assert!(
            board_scroll.viewport_size_signal().peek().width > 0.,
            "the board scrolls with the controller taken before mount"
        );
        assert!(
            schedule_scroll.viewport_size_signal().peek().width > 0.,
            "the scheduler scrolls with the controller taken before mount"
        );
        incarnation.set(2);
        frames(&mut h);
        assert!(board_scroll.viewport_size_signal().peek().width > 0.);
        assert!(schedule_scroll.viewport_size_signal().peek().width > 0.);
    });
}

/// The view handle a graph or timeline handle hands out before mount is inert
/// until the widget mounts, then drives that widget's canvas, and follows a
/// rebuilt widget.
#[test]
fn graph_and_timeline_view_handles_exist_before_mount_and_follow_the_widget() {
    openapp_widgets_testkit::on_main(|| {
        let graph_handle = NodeGraphHandle::new();
        let timeline_handle = TimelineViewHandle::new();
        let graph_view = graph_handle.view_handle();
        let timeline_view = timeline_handle.view_handle();
        assert!(
            !graph_view.is_live() && !timeline_view.is_live(),
            "inert before mount"
        );
        let incarnation = Signal::new(1u32);
        let mut h = {
            let (graph_handle, timeline_handle) = (graph_handle.clone(), timeline_handle.clone());
            mount_rebuilt(&incarnation, move |_| {
                Box::new(
                    column()
                        .fill()
                        .child(
                            container().height(280.).body(
                                NodeGraph::new(Signal::new(graph()))
                                    .unwrap()
                                    .with_handle(&graph_handle),
                            ),
                        )
                        .child(
                            container().height(280.).body(
                                TimelineView::new(Signal::new(timeline()))
                                    .unwrap()
                                    .with_handle(&timeline_handle),
                            ),
                        ),
                )
            })
        };
        for (name, view, handle_view) in [
            ("graph", &graph_view, graph_handle.view_handle()),
            ("timeline", &timeline_view, timeline_handle.view_handle()),
        ] {
            assert!(view.is_live(), "{name}: live once mounted");
            let before = handle_view.viewport_peek();
            view.pan_by(7., 9.);
            assert_ne!(
                handle_view.viewport_peek(),
                before,
                "{name}: the early view handle drives the mounted canvas"
            );
        }
        incarnation.set(2);
        frames(&mut h);
        assert!(
            graph_view.is_live() && timeline_view.is_live(),
            "follows the rebuild"
        );
    });
}

/// A widget that only hands out its handle after it is built publishes it
/// into a `RebuildSlot` on every build: after a rebuild the slot holds the
/// new widget's handle, and a reader of the slot runs again.
#[test]
fn a_rebuild_slot_holds_the_latest_builds_handle_and_wakes_its_readers() {
    openapp_widgets_testkit::on_main(|| {
        type Field = TextFieldHandle<openapp_text::EditHistory<openapp_text::GapBuffer>>;
        let slot = openapp_widget::RebuildSlot::<Field>::new();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let _reader = {
            let (slot, seen) = (slot.clone(), seen.clone());
            openapp_signals::guarded_effect(move || {
                seen.borrow_mut()
                    .push(slot.get().map(|field| field.text().with(str::to_owned)));
            })
        };
        let incarnation = Signal::new(0_u32);
        let publish = slot.clone();
        let mut h = mount_rebuilt(&incarnation, move |n| {
            let field = text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from(format!("build {n}").as_str()),
            ));
            publish.publish(field.handle());
            Box::new(field.build())
        });
        let first = slot.get().expect("the first build published");
        assert_eq!(first.text(), "build 0");
        incarnation.set(1);
        frames(&mut h);
        let second = slot.get().expect("the rebuild published");
        assert_eq!(
            second.text(),
            "build 1",
            "the slot holds the rebuilt field's handle"
        );
        assert_eq!(
            first.text(),
            "build 0",
            "the old build's handle is not the new field"
        );
        let seen = seen.borrow();
        assert_eq!(seen.first(), Some(&None), "the reader ran before any build");
        assert_eq!(
            seen.last(),
            Some(&Some("build 1".to_owned())),
            "the reader ran again when the rebuild published: {seen:?}"
        );
    });
}
