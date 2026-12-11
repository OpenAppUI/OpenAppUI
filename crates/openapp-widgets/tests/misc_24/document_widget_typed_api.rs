//! The document widgets' public API is typed: refusals carry a kind an app can
//! match on (not only a message).
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use std::{cell::RefCell, rc::Rc};

type Harness = HeadlessHarness<WidgetApp>;

fn board_document() -> KanbanDocument {
    KanbanDocument::new(
        vec![
            KanbanColumn::new(KanbanColumnId::new(1), "Backlog"),
            KanbanColumn::new(KanbanColumnId::new(2), "Done"),
        ],
        vec![
            KanbanCard::new(KanbanCardId::new(11), KanbanColumnId::new(1), "Open"),
            KanbanCard::new(KanbanCardId::new(12), KanbanColumnId::new(1), "Frozen").locked(true),
        ],
    )
}

fn mount_board(doc: KanbanDocument) -> (Harness, KanbanBoardHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let source = Signal::new(doc);
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let board = KanbanBoard::new(source).unwrap();
        *output.borrow_mut() = Some(board.handle());
        WidgetApp::root(board)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 800.,
            height: 500.,
        },
    );
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle)
}

/// A locked card, a stale revision and a missing card are three different
/// refusals an app tells apart by kind, not by parsing the message.
#[test]
fn kanban_refusals_carry_a_matchable_kind() {
    openapp_widgets_testkit::on_main(|| {
        let (_h, board) = mount_board(board_document());
        let locked = board
            .move_card(KanbanMove::new(
                KanbanCardId::new(12),
                KanbanColumnId::new(2),
                None,
            ))
            .unwrap_err();
        assert_eq!(locked.kind(), PropertyErrorKind::Locked);
        assert!(!locked.to_string().is_empty());
        let stale = board
            .move_card_at_revision(
                KanbanMove::new(KanbanCardId::new(11), KanbanColumnId::new(2), None),
                99,
            )
            .unwrap_err();
        assert_eq!(stale.kind(), PropertyErrorKind::Stale);
        let missing = board
            .move_card(KanbanMove::new(
                KanbanCardId::new(404),
                KanbanColumnId::new(2),
                None,
            ))
            .unwrap_err();
        assert_eq!(missing.kind(), PropertyErrorKind::Missing);
    });
}

/// The pure validators and the graph JSON door classify their refusals too.
#[test]
fn validators_and_graph_json_refusals_carry_a_matchable_kind() {
    let duplicate = KanbanDocument::new(
        vec![
            KanbanColumn::new(KanbanColumnId::new(1), "A"),
            KanbanColumn::new(KanbanColumnId::new(1), "B"),
        ],
        vec![],
    );
    assert_eq!(
        duplicate.validate().unwrap_err().kind(),
        PropertyErrorKind::Invalid
    );
    assert_eq!(
        GraphFragment::from_json("{ not json").unwrap_err().kind(),
        PropertyErrorKind::Malformed
    );
    let mut timeline = TimelineDocument::new(
        TimelineTimebase::new(1000),
        vec![TimelineTrack::new(TimelineTrackId::new(1), "Video")],
        vec![TimelineClip::new(
            TimelineClipId::new(10),
            TimelineTrackId::new(1),
            "Clip",
            0,
            1000,
        )],
    );
    timeline.clips[0].end = timeline.clips[0].start;
    assert_eq!(
        validate_timeline(&timeline).unwrap_err().kind(),
        PropertyErrorKind::Invalid
    );
}

/// A wall-clock time inside a daylight-saving gap is a `LocalTime` refusal.
#[test]
fn a_skipped_local_time_is_a_local_time_refusal() {
    let gap = DateTime::new(CalendarDate::from_ymd(2026, 3, 8), Time::from_hms(2, 30, 0));
    let error = resolve_schedule_local(
        &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        gap,
        ScheduleFold::Earlier,
    )
    .unwrap_err();
    assert_eq!(error.kind(), PropertyErrorKind::LocalTime);
}

/// A read-only property and a host revision that moved on refuse with
/// different kinds.
#[test]
fn property_refusals_carry_a_matchable_kind() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(1u32);
        let read_only = Property::bound("value", "Value", source.clone()).read_only(true);
        read_only.set_draft(2);
        assert_eq!(
            read_only.apply().unwrap_err().kind(),
            PropertyErrorKind::ReadOnly
        );

        let revision = Rc::new(std::cell::Cell::new(1u64));
        let host = revision.clone();
        let versioned =
            Property::bound("value", "Value", source.clone()).versioned(move || host.get());
        versioned.set_draft(3);
        revision.set(2);
        assert_eq!(
            versioned.apply().unwrap_err().kind(),
            PropertyErrorKind::Stale
        );
    });
}

/// The default number parser says whether text was unreadable.
#[test]
fn number_parser_refusals_carry_a_matchable_kind() {
    let policy = NumberInputPolicy::<f64>::default();
    let error = policy.parse("twelve", &Locale::EN_US).unwrap_err();
    assert_eq!(error.kind(), NumberInputErrorKind::Unparsable);
    assert!(!error.to_string().is_empty());
}

/// The error channel says "no error" with `None`, and an error with the typed
/// refusal itself (not an empty or non-empty string).
#[test]
fn error_signals_carry_the_typed_refusal_or_none() {
    openapp_widgets_testkit::on_main(|| {
        let (_h, board) = mount_board(board_document());
        assert_eq!(board.error_signal().peek(), None);
        let _ = board.move_card(KanbanMove::new(
            KanbanCardId::new(12),
            KanbanColumnId::new(2),
            None,
        ));
        let shown: Option<PropertyError> = board.error_signal().peek();
        assert_eq!(shown.map(|e| e.kind()), Some(PropertyErrorKind::Locked));

        let property = Property::bound("value", "Value", Signal::new(1u32)).read_only(true);
        assert_eq!(property.error_signal().peek(), None);
        property.set_draft(2);
        let _ = property.apply();
        assert_eq!(
            property.error_signal().peek().map(|e| e.kind()),
            Some(PropertyErrorKind::ReadOnly)
        );
    });
}

/// Graph JSON is the identity numbers on the wire, unchanged by typed IDs:
/// these exact bytes were produced before the IDs were typed.
#[test]
fn graph_json_bytes_are_unchanged_by_typed_ids() {
    const JSON: &str = concat!(
        r#"{"version":1,"#,
        r#""nodes":[{"id":1,"label":"Source","x":10.0,"y":20.0,"locked":false},"#,
        r#"{"id":2,"label":"Sink","x":200.0,"y":20.0,"locked":true}],"#,
        r#""ports":[{"id":3,"node":1,"label":"out","type_key":"number","direction":"Output","capacity":null},"#,
        r#"{"id":4,"node":2,"label":"in","type_key":"number","direction":"Input","capacity":1}],"#,
        r#""edges":[{"id":5,"from":3,"to":4}]}"#
    );
    let fragment = GraphFragment::from_json(JSON).unwrap();
    assert_eq!(fragment.to_json().unwrap(), JSON);
    let document = GraphDocument::new(
        fragment.nodes.clone(),
        fragment.ports.clone(),
        fragment.edges.clone(),
    );
    let ids: Vec<_> = document.nodes.iter().map(|n| n.id).collect();
    assert_eq!(
        GraphFragment::from_nodes(&document, &ids)
            .unwrap()
            .to_json()
            .unwrap(),
        JSON
    );
}

/// Each document widget names its identities with its own `Copy` type, so a
/// card ID cannot stand where a column ID belongs; each carries its number.
#[test]
fn document_identities_are_typed_per_kind() {
    let card = KanbanCardId::new(11);
    let movement = KanbanMove::new(card, KanbanColumnId::new(2), Some(KanbanCardId::new(12)));
    assert_eq!(movement.card, card);
    assert_eq!(movement.column.get(), 2);
    let edge = GraphEdge::new(
        GraphEdgeId::new(5),
        GraphPortId::new(3),
        GraphPortId::new(4),
    );
    assert_eq!((edge.id.get(), edge.from.get(), edge.to.get()), (5, 3, 4));
    let clip = TimelineClip::new(
        TimelineClipId::new(10),
        TimelineTrackId::new(1),
        "Clip",
        0,
        1,
    );
    assert_eq!((clip.id.get(), clip.track.get()), (10, 1));
    assert_eq!(
        TimelineObject::Marker(TimelineMarkerId::new(20)),
        TimelineObject::Marker(TimelineMarkerId::new(20))
    );
    assert_eq!(
        GraphObject::Node(GraphNodeId::new(1)),
        GraphObject::Node(GraphNodeId::new(1))
    );
    let event = ScheduleEvent::new(
        ScheduleEventId::new(7),
        "Review",
        ScheduleRange::Timed(0, 60),
    );
    assert_eq!(event.id.get(), 7);
    let group = FilterGroup::new(FilterNodeId::new(1), FilterLogic::And);
    assert_eq!(FilterNode::Group(group).id(), FilterNodeId::new(1));
    assert_eq!(KanbanCardId::new(42).to_string(), "42");
}

/// The kanban board takes the same document door as the node graph and
/// timeline: any `SignalBinding`, here an owner's explicit writer.
#[test]
fn kanban_accepts_an_owner_binding() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let owned = Signal::new(board_document());
        let writes = Rc::new(std::cell::Cell::new(0));
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        let (store, counter) = (owned.clone(), writes.clone());
        let app = WidgetApp::new_once(move || {
            let binding = openapp_signals::SignalBinding::with_writer(store.read_only(), {
                let store = store.clone();
                move |next| {
                    counter.set(counter.get() + 1);
                    store.set_if_changed(next)
                }
            });
            let board = kanban_board(binding).unwrap();
            *output.borrow_mut() = Some(board.handle());
            WidgetApp::root(board)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 800.,
                height: 500.,
            },
        );
        h.tick_until_presented();
        let board = capture.borrow_mut().take().unwrap();
        let moved = KanbanMove::new(KanbanCardId::new(11), KanbanColumnId::new(2), None);
        assert!(board.move_card(moved).unwrap());
        assert_eq!(writes.get(), 1);
        let moved_card = owned
            .peek()
            .cards
            .into_iter()
            .find(|c| c.id == KanbanCardId::new(11))
            .unwrap();
        assert_eq!(moved_card.column, KanbanColumnId::new(2));
    });
}

/// The scheduler's half of the shared document door.
#[test]
fn scheduler_accepts_an_owner_binding() {
    openapp_widgets_testkit::on_main(|| {
        let schedule = Signal::new(ScheduleDocument::new(vec![]));
        let binding = {
            let store = schedule.clone();
            move || {
                openapp_signals::SignalBinding::with_writer(store.read_only(), {
                    let store = store.clone();
                    move |next| store.set_if_changed(next)
                })
            }
        };
        let (_h, view) = mount_scheduler(binding, CivilTimeZone::named("UTC").unwrap());
        assert_eq!(view.document().unwrap(), schedule.peek());
    });
}

fn mount_scheduler(
    binding: impl FnOnce() -> openapp_signals::SignalBinding<ScheduleDocument> + 'static,
    zone: CivilTimeZone,
) -> (Harness, SchedulerViewHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let view = scheduler_view(binding(), CalendarDate::from_ymd(2026, 11, 1), zone).unwrap();
        *output.borrow_mut() = Some(view.handle());
        WidgetApp::root(view)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 800.,
            height: 500.,
        },
    );
    h.tick();
    h.tick();
    h.tick();
    h.advance(std::time::Duration::from_millis(220));
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle)
}

/// A zone name is checked once, at the app's edge; the scheduler takes and
/// publishes the typed zone.
#[test]
fn the_scheduler_takes_and_publishes_a_typed_zone() {
    openapp_widgets_testkit::on_main(|| {
        assert!(CivilTimeZone::named("Mars/Olympus_Mons").is_err());
        let schedule = Signal::new(ScheduleDocument::new(vec![]));
        let (_h, view) = mount_scheduler(
            move || schedule.into(),
            CivilTimeZone::named("America/Los_Angeles").unwrap(),
        );
        let berlin = CivilTimeZone::named("Europe/Berlin").unwrap();
        view.set_display_zone(berlin.clone()).unwrap();
        let shown: CivilTimeZone = view.display_zone_signal().peek();
        assert_eq!(shown, berlin);
        let projection = project_schedule(
            &view.document().unwrap(),
            CalendarDate::from_ymd(2026, 11, 1),
            ScheduleMode::Day,
            &berlin,
        )
        .unwrap();
        assert_eq!(projection.window.zone.name(), "Europe/Berlin");
    });
}

/// Connection rules are a named builder, not a positional bool.
#[test]
fn graph_rules_name_the_cycle_policy() {
    let looped = |rules: GraphRules| {
        GraphDocument::new(
            vec![GraphNode::new(GraphNodeId::new(1), "Loop", 0., 0.)],
            vec![
                GraphPort::new(
                    GraphPortId::new(2),
                    GraphNodeId::new(1),
                    "out",
                    "n",
                    PortDirection::Output,
                ),
                GraphPort::new(
                    GraphPortId::new(3),
                    GraphNodeId::new(1),
                    "in",
                    "n",
                    PortDirection::Input,
                ),
            ],
            vec![GraphEdge::new(
                GraphEdgeId::new(4),
                GraphPortId::new(2),
                GraphPortId::new(3),
            )],
        )
        .rules(rules)
    };
    assert_eq!(GraphRules::new(), GraphRules::default());
    assert_eq!(
        validate_graph(&looped(GraphRules::new()))
            .unwrap_err()
            .kind(),
        PropertyErrorKind::Rule
    );
    assert!(validate_graph(&looped(GraphRules::new().allow_cycles(true))).is_ok());
}

/// The node graph hands out the shared SceneView command handle instead of
/// re-declaring pan, zoom and the viewport signal.
#[test]
fn node_graph_view_commands_are_the_shared_scene_view_handle() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        let app = WidgetApp::new_once(move || {
            let graph = NodeGraph::new(Signal::new(GraphDocument::new(
                vec![GraphNode::new(GraphNodeId::new(1), "Node", 0., 0.)],
                vec![],
                vec![],
            )))
            .unwrap();
            *output.borrow_mut() = Some(graph.handle());
            WidgetApp::root(graph)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 800.,
                height: 500.,
            },
        );
        h.tick_until_presented();
        let graph = capture.borrow_mut().take().unwrap();
        let view: openapp_scene::SceneViewHandle = graph.view_handle();
        let before = view.viewport_signal().peek();
        view.pan_by(7., 9.);
        assert_ne!(graph.view_handle().viewport_signal().peek(), before);
    });
}
