//! Populated document editors in the canonical widget/style census.
use openapp_signals::Signal;
use openapp_widgets::*;
pub(crate) fn collection() -> CollectionView<openapp_model::VecModel<u32>, Text, u32> {
    collection_view(
        openapp_model::VecModel::from((0..40).collect::<Vec<_>>()),
        // The second tile: a tile with a neighbour on BOTH sides, so either
        // horizontal arrow moves the selection.
        Signal::new(openapp_model::Selection::single(1)),
        |id| *id,
        |value, _| {
            text::text_fn(move || {
                value
                    .get()
                    .map_or_else(String::new, |id| format!("Asset {id}"))
            })
        },
    )
    .tile_size(120.0, 80.0, 8.0)
}
pub(crate) fn paging() -> InfiniteScroll {
    use std::rc::Rc;
    let owner = openapp_signals::SignalScope::new();
    let model = Rc::new(openapp_model::PagedListModel::new(
        |v: &u32| *v,
        openapp_model::PageLimits::default(),
    ));
    model
        .admit(
            &model.request_next().unwrap(),
            openapp_model::Page::<_, u32>::new(vec![1, 2, 3], None),
        )
        .unwrap();
    let paging = PagedCollection::new(&owner, (), model.clone(), |_| async {
        Ok::<_, String>(openapp_model::Page::new(Vec::new(), None))
    });
    openapp_widget::__private::scope_owned_guard(owner);
    let list = ListView::new_live(model, |value, _| {
        text::text_fn(move || {
            value
                .get()
                .map_or_else(String::new, |v| format!("Record {v}"))
        })
    });
    infinite_scroll(list, paging).manual(true)
}
pub(crate) fn timeline() -> TimelineView {
    TimelineView::new(Signal::new(
        TimelineDocument::new(
            TimelineTimebase::default(),
            vec![TimelineTrack::new(TimelineTrackId::new(1), "Track")],
            vec![TimelineClip::new(
                TimelineClipId::new(10),
                TimelineTrackId::new(1),
                "Clip",
                0,
                2000,
            )],
        )
        .markers(vec![TimelineMarker::new(
            TimelineMarkerId::new(20),
            "Cue",
            1000,
        )])
        .revision(1),
    ))
    .unwrap()
}
pub(crate) fn graph() -> NodeGraph {
    NodeGraph::new(Signal::new(
        GraphDocument::new(
            vec![
                GraphNode::new(GraphNodeId::new(1), "Source", 20., 30.),
                GraphNode::new(GraphNodeId::new(2), "Result", 250., 100.),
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
                )
                .capacity(Some(1)),
            ],
            vec![GraphEdge::new(
                GraphEdgeId::new(30),
                GraphPortId::new(11),
                GraphPortId::new(21),
            )],
        )
        .revision(1),
    ))
    .unwrap()
}
pub(crate) fn diff() -> DiffView<openapp_text::GapBuffer, openapp_text::GapBuffer> {
    DiffView::new(
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("before\n")),
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("after\n")),
    )
}

pub(crate) fn tokens() -> TokenField<u64> {
    TokenField::new(
        Signal::new(vec![1]),
        Signal::new(vec![
            TokenOption::new(1, "Alex"),
            TokenOption::new(2, "Sam"),
        ]),
    )
    .label("Assignees")
}
pub(crate) fn board() -> KanbanBoard {
    // Three lanes and a lane of two cards: the board scrolls on both axes at
    // EVERY reading scale. (A viewport that only starts to overflow under a
    // larger scale flashes its bar on a fresh mount and not on the change.)
    KanbanBoard::new(Signal::new(KanbanDocument::new(
        vec![
            KanbanColumn::new(KanbanColumnId::new(1), "Todo"),
            KanbanColumn::new(KanbanColumnId::new(2), "Doing"),
            KanbanColumn::new(KanbanColumnId::new(3), "Done"),
        ],
        vec![
            KanbanCard::new(KanbanCardId::new(10), KanbanColumnId::new(1), "Review")
                .description("Native card"),
            KanbanCard::new(KanbanCardId::new(11), KanbanColumnId::new(1), "Ship")
                .description("Native card"),
        ],
    )))
    .unwrap()
}

pub(crate) fn preview() -> PrintPreview {
    let mut doc = openapp_text::RichDocModel::new();
    doc.push_paragraph("Native print preview", openapp_text::RichStyle::default());
    // Enough lines for several pages: the page list scrolls at EVERY reading
    // scale (see `board`).
    for line in 0..120 {
        doc.push_paragraph(&format!("Line {line}"), openapp_text::RichStyle::default());
    }
    let style = RichDocPdfStyle::from_theme(openapp_style::Theme::light())
        .text(openapp_text::TextStyle::plain(
            12.,
            openapp_paint::Color::rgb(25, 35, 48),
        ))
        .computed(openapp_style::ComputedStyle::root_default())
        .direction(openapp_geo::LayoutDirection::Ltr)
        .block_gap(9.)
        .table_rule(openapp_widget::HairlineStyle::new());
    PrintPreview::from_document(
        &doc,
        style,
        &Default::default(),
        None,
        std::rc::Rc::new(openapp_platform_services::NoopPrintService),
    )
    .unwrap()
}

pub(crate) fn pivot() -> PivotView<u64> {
    use openapp_model::*;
    let mut fields = PivotFields::new();
    let team = fields.field("Team", |r: &(u64, String, i64)| r.1.clone());
    let amount = fields.field("Amount", |r: &(u64, String, i64)| r.2);
    let model = PivotModel::from_fields(
        std::rc::Rc::new(VecModel::from(vec![
            (1u64, "Support".to_owned(), 25i64),
            (2, "Sales".to_owned(), 40),
        ])),
        fields,
        |r| r.0,
        PivotSpec::grouped(vec![team], vec![]).measure("Amount", PivotAggregate::Sum, amount),
    )
    .unwrap();
    PivotView::new(model)
}
pub(crate) fn scheduler() -> SchedulerView {
    SchedulerView::new(
        Signal::new(ScheduleDocument::new(vec![ScheduleEvent::new(
            ScheduleEventId::new(1),
            "Review",
            ScheduleRange::AllDay(
                openapp_civil::CalendarDate::from_ymd(2026, 11, 1),
                openapp_civil::CalendarDate::from_ymd(2026, 11, 2),
            ),
        )])),
        openapp_civil::CalendarDate::from_ymd(2026, 11, 1),
        openapp_widgets::CivilTimeZone::named("America/Los_Angeles").unwrap(),
    )
    .unwrap()
}
