//! Commands of the document widgets: a timeline names why a track cannot be
//! removed, `select` answers whether the object is selected, the Kanban Move
//! menu offers only moves that change the order, the node graph's toolbar zooms
//! about the middle of the canvas and its inspector labels come from the
//! catalog, a pivot handle gives no configuration after its view is gone, and
//! a paged collection says when loading was cancelled.
#![cfg(feature = "__test-support")]

use openapp_geo::{Locale, Size};
use openapp_model::{
    Page, PageLimits, PageRequest, PageSide, PagedListModel, PivotAggregate, PivotFields,
    PivotModel, PivotSpec, VecModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

type Harness = HeadlessHarness<WidgetApp>;

fn mount<W: openapp_widget::Widget + 'static, H: 'static>(
    build: impl FnOnce() -> (W, H) + 'static,
) -> (Harness, H) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let (view, handle) = build();
        *output.borrow_mut() = Some(handle);
        WidgetApp::root(view)
    });
    // Tall enough that a lane of three cards is fully inside the window.
    let mut h = Harness::new(
        app,
        Size {
            width: 1000.,
            height: 900.,
        },
    );
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle)
}

fn catalog_word(tag: &str, key: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join(tag)
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the {tag} catalog has no `{key}`"))
}

fn labels(h: &Harness) -> Vec<String> {
    h.ax_hits()
        .into_iter()
        .filter_map(|hit| hit.announced_label)
        .collect()
}

// ── Timeline ───────────────────────────────────────────────────────────────

fn timeline() -> TimelineDocument {
    TimelineDocument::new(
        TimelineTimebase::new(1000),
        vec![
            TimelineTrack::new(TimelineTrackId::new(1), "Video"),
            TimelineTrack::new(TimelineTrackId::new(2), "Audio"),
        ],
        vec![TimelineClip::new(
            TimelineClipId::new(10),
            TimelineTrackId::new(1),
            "Opening",
            1000,
            3000,
        )],
    )
    .markers(vec![TimelineMarker::new(
        TimelineMarkerId::new(20),
        "Cue",
        4000,
    )])
    .revision(1)
}

#[test]
fn removing_a_track_names_the_rule_that_refuses_it() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut locked = timeline();
        locked.tracks[1].locked = true;
        let refused = TimelineEdit::RemoveTrack(TimelineTrackId::new(2))
            .apply(&mut locked)
            .expect_err("a locked track is not removed");
        assert_eq!(
            refused.kind(),
            PropertyErrorKind::Locked,
            "an empty locked track is refused because it is locked"
        );
        assert_eq!(
            refused.message(),
            catalog_word("en-US", "timeline-error-track-locked")
        );
        assert_eq!(locked.tracks.len(), 2);

        let mut occupied = timeline();
        let refused = TimelineEdit::RemoveTrack(TimelineTrackId::new(1))
            .apply(&mut occupied)
            .expect_err("a track with clips is not removed");
        assert_eq!(refused.kind(), PropertyErrorKind::Rule);
        assert_eq!(
            refused.message(),
            catalog_word("en-US", "timeline-error-track-not-empty")
        );

        let mut empty = timeline();
        TimelineEdit::RemoveTrack(TimelineTrackId::new(2))
            .apply(&mut empty)
            .expect("an empty unlocked track is removed");
        assert_eq!(empty.tracks.len(), 1);
    });
}

#[test]
fn timeline_select_answers_whether_the_object_is_selected() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(timeline());
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new_once(move || {
            let view = TimelineView::new(source).unwrap();
            *output.borrow_mut() = Some(view.handle());
            WidgetApp::root(view)
        });
        // Mounted, not yet laid out: the object cannot be revealed yet, and
        // is selected all the same.
        let mut h = Harness::new(
            app,
            Size {
                width: 1000.,
                height: 600.,
            },
        );
        let view: TimelineViewHandle = capture.borrow_mut().take().unwrap();
        let clip = TimelineObject::Clip(TimelineClipId::new(10));
        assert!(
            view.select(clip),
            "select answers true once the object is selected, laid out or not"
        );
        assert_eq!(view.selection_signal().peek(), Some(clip));
        h.tick_until_presented();
        for object in [
            TimelineObject::Track(TimelineTrackId::new(2)),
            TimelineObject::Marker(TimelineMarkerId::new(20)),
            clip,
        ] {
            assert!(view.select(object), "{object:?} is selected");
            assert_eq!(view.selection_signal().peek(), Some(object));
        }
        assert!(
            !view.select(TimelineObject::Clip(TimelineClipId::new(99))),
            "an unknown object is not selected"
        );
        assert_eq!(view.selection_signal().peek(), Some(clip));
    });
}

// ── Node graph ─────────────────────────────────────────────────────────────

fn graph() -> GraphDocument {
    GraphDocument::new(
        vec![
            GraphNode::new(GraphNodeId::new(1), "Source", 30., 40.),
            GraphNode::new(GraphNodeId::new(2), "Result", 360., 100.),
        ],
        vec![
            GraphPort::new(
                GraphPortId::new(11),
                GraphNodeId::new(1),
                "Out",
                "number",
                PortDirection::Output,
            ),
            GraphPort::new(
                GraphPortId::new(21),
                GraphNodeId::new(2),
                "In",
                "number",
                PortDirection::Input,
            ),
        ],
        vec![GraphEdge::new(
            GraphEdgeId::new(30),
            GraphPortId::new(11),
            GraphPortId::new(21),
        )],
    )
    .revision(1)
}

#[test]
fn node_graph_select_answers_whether_the_object_is_selected() {
    openapp_widgets_testkit::on_main(|| {
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new_once(move || {
            let view = NodeGraph::new(Signal::new(graph())).unwrap();
            *output.borrow_mut() = Some(view.handle());
            WidgetApp::root(view)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 1000.,
                height: 600.,
            },
        );
        let view: NodeGraphHandle = capture.borrow_mut().take().unwrap();
        let node = GraphObject::Node(GraphNodeId::new(1));
        assert!(
            view.select(node),
            "select answers true once the object is selected, laid out or not"
        );
        assert_eq!(view.selection_signal().peek(), Some(node));
        h.tick_until_presented();
        for object in [
            GraphObject::Port(GraphPortId::new(21)),
            GraphObject::Edge(GraphEdgeId::new(30)),
            node,
        ] {
            assert!(view.select(object), "{object:?} is selected");
            assert_eq!(view.selection_signal().peek(), Some(object));
        }
        assert!(!view.select(GraphObject::Node(GraphNodeId::new(99))));
        assert_eq!(view.selection_signal().peek(), Some(node));
    });
}

#[test]
fn the_node_graph_toolbar_zooms_about_the_middle_of_the_canvas() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view) = mount(|| {
            let view = NodeGraph::new(Signal::new(graph())).unwrap();
            let handle = view.handle();
            (view, handle)
        });
        let scene = view.view_handle();
        let centre = scene.viewport_center();
        assert!(
            centre.x > 0. && centre.y > 0.,
            "control: the canvas is laid out"
        );
        for (label, grows) in [("Zoom in", true), ("Zoom out", false), ("Zoom out", false)] {
            let before = scene.viewport_signal().peek();
            let held = before.screen_to_scene(centre);
            h.click_label(label);
            h.tick_until_presented();
            let after = scene.viewport_signal().peek();
            assert_eq!(
                after.zoom().get() > before.zoom().get(),
                grows,
                "{label} changes the zoom"
            );
            let now = after.screen_to_scene(centre);
            assert!(
                (now.x - held.x).abs() < 0.01 && (now.y - held.y).abs() < 0.01,
                "{label} keeps the scene point at the middle of the canvas in place: \
                 {held:?} became {now:?}"
            );
        }
    });
}

#[test]
fn the_node_inspector_labels_its_position_fields_from_the_catalog() {
    openapp_widgets_testkit::on_main(|| {
        let (x, y) = (
            catalog_word("ar", "graph-position-x"),
            catalog_word("ar", "graph-position-y"),
        );
        assert_ne!(
            x,
            catalog_word("en-US", "graph-position-x"),
            "non-vacuity: the Arabic word differs"
        );
        let scope = SignalScope::new();
        let published = scope.run(|| {
            let _service = openapp_i18n::install_locale_service(Locale::AR);
            let (mut h, view) = mount(|| {
                let view = NodeGraph::new(Signal::new(graph())).unwrap();
                let handle = view.handle();
                (view, handle)
            });
            assert!(view.select(GraphObject::Node(GraphNodeId::new(1))));
            SignalRuntime::flush();
            h.tick_until_presented();
            labels(&h)
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        for word in [x, y] {
            assert!(
                published.contains(&word),
                "the selected node's inspector labels a position field {word:?}; \
                 published: {published:?}"
            );
        }
    });
}

// ── Kanban ─────────────────────────────────────────────────────────────────

fn board() -> KanbanDocument {
    KanbanDocument::new(
        [(1, "Backlog"), (2, "In progress")]
            .into_iter()
            .map(|(id, title)| KanbanColumn::new(KanbanColumnId::new(id), title))
            .collect(),
        [
            (11, 1, "Design review"),
            (12, 1, "Documentation"),
            (13, 1, "Release notes"),
            (14, 2, "Verification"),
        ]
        .into_iter()
        .map(|(id, column, title)| {
            KanbanCard::new(KanbanCardId::new(id), KanbanColumnId::new(column), title)
        })
        .collect(),
    )
}

/// Which of Move up / Move down / Move to top / Move to bottom the Move menu
/// of `card` offers enabled.
fn offered_moves(card: u64) -> [bool; 4] {
    let (mut h, view) = mount(|| {
        let board = KanbanBoard::new(Signal::new(board())).unwrap();
        let handle = board.handle();
        (board, handle)
    });
    let root = view
        .mounted_cards_for_test()
        .iter()
        .find(|(key, _)| key.get() == card)
        .unwrap()
        .1;
    let rect = h
        .app()
        .runtime(h.window_id())
        .unwrap()
        .native_allocation_for_test(root)
        .expect("the card is laid out");
    let menu = h
        .ax_hits()
        .into_iter()
        .find(|hit| {
            hit.announced_label.as_deref() == Some("Move…")
                && hit.bounds.is_some_and(|b| {
                    b.origin.x >= rect.origin.x
                        && b.origin.x < rect.origin.x + rect.size.width
                        && b.origin.y >= rect.origin.y
                        && b.origin.y < rect.origin.y + rect.size.height
                })
        })
        .expect("the card's Move menu");
    h.click_hit(&menu);
    h.tick_until_presented();
    let hits = h.ax_hits();
    ["Move up", "Move down", "Move to top", "Move to bottom"].map(|label| {
        let item = hits
            .iter()
            .find(|hit| {
                hit.node.role == openapp_a11y::AxRole::MenuItem
                    && hit.announced_label.as_deref() == Some(label)
            })
            .unwrap_or_else(|| {
                panic!(
                    "the open Move menu of card {card} lists {label:?}; published: {:?}",
                    hits.iter()
                        .map(|hit| (
                            hit.node.role,
                            hit.announced_label.clone(),
                            hit.node.state.disabled
                        ))
                        .collect::<Vec<_>>()
                )
            });
        !item.node.state.disabled
    })
}

#[test]
fn the_kanban_move_menu_offers_only_moves_that_change_the_order() {
    openapp_widgets_testkit::on_main(|| {
        assert_eq!(
            offered_moves(11),
            [false, true, false, true],
            "the first card of a lane cannot move up or to the top"
        );
        assert_eq!(
            offered_moves(12),
            [true, true, true, true],
            "a middle card can move every way"
        );
        assert_eq!(
            offered_moves(13),
            [true, false, true, false],
            "the last card of a lane cannot move down or to the bottom"
        );
        assert_eq!(
            offered_moves(14),
            [false, false, false, false],
            "the only card of a lane has nowhere to move within it"
        );
    });
}

// ── Pivot ──────────────────────────────────────────────────────────────────

type Row = (u64, String, i64);
fn pivot_model() -> PivotModel<u64> {
    let mut fields = PivotFields::new();
    let team = fields.field("Team", |r: &Row| r.1.clone());
    let amount = fields.field("Amount", |r: &Row| r.2);
    PivotModel::from_fields(
        Rc::new(VecModel::from(vec![
            (1u64, "Support".to_owned(), 25i64),
            (2, "Sales".to_owned(), 40),
        ])),
        fields,
        |r| r.0,
        PivotSpec::grouped(vec![team], vec![]).measure("Amount", PivotAggregate::Sum, amount),
    )
    .unwrap()
}

#[test]
fn a_pivot_handle_gives_no_configuration_after_its_view_is_gone() {
    openapp_test_worker::on_main(|| {
        let handle: PivotViewHandle<u64> = PivotViewHandle::new();
        let attached = handle.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(PivotView::new(pivot_model()).with_handle(&attached).fill())
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 900.0,
            height: 700.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            let _ = h.tick();
        }
        SignalRuntime::flush();
        assert!(handle.configuration().is_some(), "control: attached");
        let model = handle.model().expect("attached");
        let column = model.columns().first().expect("a measure column").id;
        drop(h);
        SignalRuntime::flush();
        assert!(
            handle.apply_configuration().is_err(),
            "control: the view is gone, commands refuse"
        );
        assert!(
            handle.configuration().is_none(),
            "no configuration session outlives the view that owned it"
        );
        assert!(
            handle.model().is_some(),
            "the shared model stays readable after the view is gone"
        );
        assert_eq!(
            handle
                .drill_through(openapp_model::PivotNodeId::GRAND_TOTAL, column)
                .len(),
            2,
            "and still answers a drill-through"
        );
    });
}

// ── Paged collection ───────────────────────────────────────────────────────

#[test]
fn a_cancelled_load_says_so_and_load_more_resumes() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let paging = PagedCollection::new(&owner, (), model.clone(), move |_| {
            std::future::pending::<Result<Page<u32, u32>, String>>()
        });
        let shown = paging.clone();
        let app = WidgetApp::new_once(move || {
            let list = list_view(model, |v, _| text(v.to_string())).height(300.0);
            WidgetApp::root(infinite_scroll(list, shown))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_presented();
        assert_eq!(
            paging.phase_signal().peek(),
            openapp_widget::TaskPhase::Running,
            "control: the first page is loading"
        );
        paging.cancel();
        SignalRuntime::flush();
        h.tick_until_presented();
        assert_eq!(
            paging.phase_signal().peek(),
            openapp_widget::TaskPhase::Cancelled
        );
        let cancelled = catalog_word("en-US", "paging-cancelled");
        assert!(
            labels(&h).iter().any(|label| label.contains(&cancelled)),
            "the footer says loading was cancelled; published: {:?}",
            labels(&h)
        );
        assert!(
            !paging.retry(),
            "retry is for a failed load, not a cancelled one"
        );
        assert!(paging.load_more(), "Load more resumes after a cancel");
        assert_eq!(
            paging.phase_signal().peek(),
            openapp_widget::TaskPhase::Running
        );
    });
}

#[test]
fn a_document_built_at_a_stored_revision_keeps_it() {
    assert_eq!(board().revision, 0);
    assert_eq!(board().revision(7).revision, 7);
    assert_eq!(ScheduleDocument::new(vec![]).revision(7).revision, 7);
}

#[test]
fn a_page_request_can_ask_for_the_earlier_side() {
    let request = PageRequest::new("query", Some(3_u32), 20);
    assert_eq!(request.side, PageSide::After);
    let earlier = request.with_side(PageSide::Before);
    assert_eq!(earlier.side, PageSide::Before);
    assert_eq!((earlier.continuation, earlier.limit), (Some(3), 20));
}

#[test]
fn scoped_outside_a_scope_names_the_constructor_that_takes_one() {
    openapp_widgets_testkit::on_main(|| {
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            PagedCollection::scoped((), model, move |_| {
                std::future::pending::<Result<Page<u32, u32>, String>>()
            })
        }));
        let Err(payload) = refused else {
            panic!("no scope is current here, so `scoped` has no owner to register in");
        };
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        assert!(
            message.contains("PagedCollection::scoped") && message.contains("PagedCollection::new"),
            "the panic names the call and the constructor that takes the scope: {message:?}"
        );
    });
}
