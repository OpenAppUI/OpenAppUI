//! F5a native AX witnesses; included with model cases in one combined AP18.
use accesskit::{Node, NodeId, Role, TreeUpdate};
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{DocCaret, HeadingLevel, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

type Harness = HeadlessHarness<WidgetApp>;
fn full(h: &Harness) -> TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}
fn nodes(update: &TreeUpdate, role: Role) -> Vec<(NodeId, &Node)> {
    update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == role)
        .map(|(id, node)| (*id, node))
        .collect()
}
fn run_ids(update: &TreeUpdate) -> Vec<NodeId> {
    nodes(update, Role::TextRun)
        .iter()
        .map(|(id, _)| *id)
        .collect()
}
fn editor<'a>(node: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if matches!(node.role(), Role::MultilineTextInput | Role::TextInput) {
        Some(node)
    } else {
        node.children().find_map(editor)
    }
}
fn assert_text(update: TreeUpdate, expected: &str) {
    let tree = accesskit_consumer::Tree::new(update, true);
    let node = editor(tree.state().root()).expect("native consumer accepts editor");
    assert!(
        node.supports_text_ranges(),
        "heading wrappers must preserve descendant text navigation"
    );
    assert_eq!(node.document_range().text(), expected);
}

#[test]
fn wrapped_bidi_body_heading_groups_original_runs_and_clear_keeps_selection_map() {
    let title = "Heading alpha beta gamma delta אבג epsilon zeta eta theta";
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), title);
    doc.push_paragraph("plain", RichStyle::plain());
    let model = SharedRichDocModel::new(doc);
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 220.0,
        height: 360.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        h.tick();
    }
    let before = full(&h);
    let original_runs = run_ids(&before);
    assert!(
        original_runs.len() > 2,
        "fixture must include real wrapping/bidi runs"
    );
    let geometry: Vec<_> = nodes(&before, Role::TextRun)
        .iter()
        .map(|(id, n)| (*id, n.bounds(), n.previous_on_line(), n.next_on_line()))
        .collect();
    openapp_widgets_testkit::dump(&mut h, "f5a-body-plain").unwrap();
    handle.set_heading_level(Some(HeadingLevel::H2));
    for _ in 0..3 {
        h.tick();
    }
    let headed = full(&h);
    let headings = nodes(&headed, Role::Heading);
    assert_eq!(headings.len(), 1);
    assert_eq!(headings[0].1.level(), Some(2));
    assert!(headings[0].1.children().len() > 1);
    assert!(headings[0].1.bounds().is_some());
    assert_eq!(run_ids(&headed), original_runs);
    assert_eq!(
        nodes(&headed, Role::TextRun)
            .iter()
            .map(|(id, n)| (*id, n.bounds(), n.previous_on_line(), n.next_on_line()))
            .collect::<Vec<_>>(),
        geometry
    );
    assert!(model
        .borrow_untracked()
        .paragraph(0)
        .props()
        .font_size
        .is_none());
    let heading_id = headings[0].0;
    assert_eq!(nodes(&full(&h), Role::Heading)[0].0, heading_id);
    assert_text(headed, &format!("{title}\nplain"));
    openapp_widgets_testkit::dump(&mut h, "f5a-body-heading").unwrap();
    handle.set_heading_level(None);
    for _ in 0..3 {
        h.tick();
    }
    let cleared = full(&h);
    assert!(nodes(&cleared, Role::Heading).is_empty());
    assert_eq!(run_ids(&cleared), original_runs);
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let owner = rt.root().unwrap();
    let state = rt.ax_state_for_test();
    for (index, id) in original_runs.iter().enumerate() {
        assert_eq!(
            state.ax_text_run_owner().get(id),
            Some(&(openapp_widget::AxTextOwner::Primary(owner), index))
        );
    }
    assert!(state
        .ax_text_heading_nodes()
        .get(&owner)
        .is_none_or(|ids| ids.is_empty()));
    drop(state);
    assert_text(cleared, &format!("{title}\nplain"));
}

#[test]
fn active_cell_headings_preserve_grid_and_native_at_selection_roundtrip() {
    let (mut h, model, handle, owner) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "first\nsecond");
    handle.select_all();
    for _ in 0..2 {
        h.tick();
    }
    let before = full(&h);
    let original_runs = run_ids(&before);
    let grid: Vec<_> = before
        .nodes
        .iter()
        .filter(|(_, n)| matches!(n.role(), Role::Table | Role::Row | Role::Cell))
        .map(|(id, n)| (*id, n.clone()))
        .collect();
    assert!(
        !grid.is_empty(),
        "fixture must retain the actual native grid subtree"
    );
    openapp_widgets_testkit::dump(&mut h, "f5a-cell-plain").unwrap();
    handle.set_heading_level(Some(HeadingLevel::H3));
    for _ in 0..3 {
        h.tick();
    }
    let headed = full(&h);
    let headings = nodes(&headed, Role::Heading);
    assert_eq!(headings.len(), 2);
    assert!(headings.iter().all(|(_, n)| n.level() == Some(3)));
    assert_eq!(run_ids(&headed), original_runs);
    assert_eq!(
        headings
            .iter()
            .flat_map(|(_, n)| n.children().iter().copied())
            .collect::<Vec<_>>(),
        original_runs
    );
    assert_eq!(
        headed
            .nodes
            .iter()
            .filter(|(_, n)| matches!(n.role(), Role::Table | Role::Row | Role::Cell))
            .map(|(id, n)| (*id, n.clone()))
            .collect::<Vec<_>>(),
        grid
    );
    assert_text(headed, "first\nsecond");
    openapp_widgets_testkit::dump(&mut h, "f5a-cell-heading").unwrap();
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    openapp_widgets_testkit::queue_ax_selection(
        rt,
        owner,
        openapp_a11y::AxTextPosition::new(0, 1),
        openapp_a11y::AxTextPosition::new(1, 2),
    );
    h.tick();
    let selected = handle.edit_state().selection;
    assert!(matches!(selected.anchor, Some(openapp_text::DocAddress::Cell {pos,..}) if pos.0==1));
    assert!(matches!(selected.caret, openapp_text::DocAddress::Cell {pos,..} if pos.0==8));
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert!(handle.commit_cell_edit());
    for _ in 0..2 {
        h.tick();
    }
    let body = full(&h);
    assert!(
        nodes(&body, Role::Heading).is_empty(),
        "inactive cell metadata cannot wrap the body stream"
    );
    assert_text(body, "unrelated body\n\n");
}

struct MetadataOnly {
    mode: openapp_signals::Signal<usize>,
}
impl openapp_widget::Renderable for MetadataOnly {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for MetadataOnly {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 60.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(openapp_widget::AccessibilityNode::new(
            openapp_widget::AxRole::TextField,
        ))
    }
    fn accessibility_text(&self) -> Option<openapp_a11y::AxTextContent> {
        Some(openapp_a11y::AxTextContent::new(
            ["one\n", "two"]
                .into_iter()
                .enumerate()
                .map(|(index, text)| {
                    openapp_a11y::AxTextRun::new(text, vec![1; text.len()])
                        .with_word_starts(vec![0])
                        .with_bounds(Some([0.0, index as f32 * 20.0, 40.0, 20.0]))
                        .with_character_positions(Some(
                            (0..text.len()).map(|i| i as f32 * 10.0).collect(),
                        ))
                        .with_character_widths(Some(vec![10.0; text.len()]))
                        .with_version(Some(index as u64))
                })
                .collect(),
        ))
    }
    fn accessibility_text_headings(
        &self,
        _: &openapp_a11y::AxTextContent,
    ) -> Vec<openapp_a11y::AxTextHeading> {
        let mode = self.mode.get();
        let heading = |key, level, runs| openapp_a11y::AxTextHeading::new(key, level, runs);
        match mode {
            0 => vec![],
            1 | 2 => vec![heading(11, mode, 0..2)],
            3 => vec![heading(11, 0, 0..2)],
            4 => vec![heading(11, 2, 0..3)],
            5 => vec![heading(11, 2, 0..1), heading(11, 2, 1..2)],
            6 => vec![heading(11, 2, 0..2), heading(12, 2, 1..2)],
            _ => vec![heading(11, 2, 1..1)],
        }
    }
}
struct Changes;
impl accesskit_consumer::TreeChangeHandler for Changes {
    fn node_added(&mut self, _: &accesskit_consumer::Node<'_>) {}
    fn node_updated(&mut self, _: &accesskit_consumer::Node<'_>, _: &accesskit_consumer::Node<'_>) {
    }
    fn node_removed(&mut self, _: &accesskit_consumer::Node<'_>) {}
    fn focus_moved(
        &mut self,
        _: Option<&accesskit_consumer::Node<'_>>,
        _: Option<&accesskit_consumer::Node<'_>>,
    ) {
    }
}
fn metadata_fixture() -> (Harness, openapp_signals::Signal<usize>) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mode = openapp_signals::Signal::new(1);
    let area = MetadataOnly { mode: mode.clone() };
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 320.0,
        height: 200.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(Box::new(area) as Box<dyn openapp_widget::Widget>)
    }))
    .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
    for _ in 0..3 {
        h.tick();
    }
    (h, mode)
}
#[test]
fn metadata_only_signal_republishes_stable_heading_without_rebuilding_text_runs() {
    let (mut h, mode) = metadata_fixture();
    let baseline = full(&h);
    let heading = nodes(&baseline, Role::Heading)[0].0;
    let runs = run_ids(&baseline);
    let mut tree = accesskit_consumer::Tree::new(baseline, true);
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    // A full activation clears the version gate; establish its incremental
    // baseline before testing a metadata-only write without forced dirt.
    let owner = rt.root().unwrap();
    rt.ax_state_for_test().ax_dirty_set_mut().insert(owner);
    let prime = rt.publish_ax().into_accesskit();
    assert_eq!(nodes(&prime, Role::TextRun).len(), 2);
    mode.set(2);
    rt.drain_pending_signal_dirty();
    let update = rt.publish_ax().into_accesskit();
    assert_eq!(
        nodes(&update, Role::Heading)
            .iter()
            .map(|(id, n)| (*id, n.level()))
            .collect::<Vec<_>>(),
        [(heading, Some(2))],
        "only heading hook reads this signal; native AX tracking must enqueue it"
    );
    assert!(
        nodes(&update, Role::TextRun).is_empty(),
        "unchanged versioned run nodes stay cached"
    );
    tree.update_and_process_changes(update, &mut Changes);
    assert_eq!(
        editor(tree.state().root()).unwrap().document_range().text(),
        "one\ntwo"
    );
    assert_eq!(run_ids(&full(&h)), runs);
    assert_eq!(nodes(&full(&h), Role::Heading)[0].0, heading);
}
#[test]
fn invalid_heading_metadata_restores_plain_runs_without_orphans_or_reordered_text() {
    let (mut h, mode) = metadata_fixture();
    let baseline = full(&h);
    let runs = run_ids(&baseline);
    let mut tree = accesskit_consumer::Tree::new(baseline, true);
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let owner = rt.root().unwrap();
    let _ = rt.publish_ax();
    for invalid in 3..=7 {
        mode.set(invalid);
        rt.drain_pending_signal_dirty();
        let update = rt.publish_ax().into_accesskit();
        assert!(
            nodes(&update, Role::Heading).is_empty(),
            "invalid metadata mode {invalid}"
        );
        let parent = update
            .nodes
            .iter()
            .find(|(id, _)| id.0 == owner.raw().get())
            .expect("metadata changes publish parent");
        assert_eq!(parent.1.children(), runs.as_slice());
        tree.update_and_process_changes(update, &mut Changes);
        assert_eq!(
            editor(tree.state().root()).unwrap().document_range().text(),
            "one\ntwo"
        );
        let state = rt.ax_state_for_test();
        assert!(state
            .ax_text_heading_nodes()
            .get(&owner)
            .is_none_or(|ids| ids.is_empty()));
        for (index, id) in runs.iter().enumerate() {
            assert_eq!(
                state.ax_text_run_owner().get(id),
                Some(&(openapp_widget::AxTextOwner::Primary(owner), index))
            );
        }
    }
    mode.set(1);
    rt.drain_pending_signal_dirty();
    let update = rt.publish_ax().into_accesskit();
    assert_eq!(nodes(&update, Role::Heading).len(), 1);
    tree.update_and_process_changes(update, &mut Changes);
}
