//! Mounted custom text producer: real Runtime, native paint, consumer and AT delivery.
use accesskit::{NodeId, Role, TreeUpdate};
use openapp_a11y::{
    AccessibilityNode, AxRole, AxTextContent, AxTextHeading, AxTextPosition, AxTextRun,
    AxTextSurface, AxTextSurfaceTarget, AxTextSurfaces,
};
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_paint::{Color, Paint};
use openapp_platform::{headless::HeadlessHarness, EventResult, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::AxTextRunDirection as _;
use openapp_widget::{
    Accessible as _, AxActionTable, AxActionTarget, EventCtx, PaintCtx, Renderable, Styled as _,
    Widget, WidgetApp,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[path = "rda_feature_d_common_ax_cases.rs"]
mod cases;
type Harness = HeadlessHarness<WidgetApp>;
type Delivery = (AxActionTarget, AxTextPosition, AxTextPosition);
#[derive(Clone)]
struct Controls {
    mode: Signal<usize>,
    geometry: Signal<bool>,
    focus: Signal<usize>,
    source: Signal<String>,
    described: Signal<bool>,
    reason: Signal<Option<String>>,
    preedit: Signal<Option<String>>,
    deliveries: Rc<RefCell<Vec<Delivery>>>,
    settle_mode: Rc<Cell<Option<usize>>>,
    committed: Rc<Cell<usize>>,
    scroll: openapp_widgets::ScrollController,
    adversarial_node_binding: Rc<Cell<bool>>,
}
struct Sources {
    controls: Controls,
}
struct Composition {
    preedit: Signal<Option<String>>,
}
impl openapp_widget::ImeDocumentAdapter for Composition {
    fn preedit(&self) -> Option<String> {
        self.preedit.peek()
    }
    // This fixture owns its provisional text and accepts every commit.
    fn can_commit_input(&self) -> bool {
        true
    }
}
fn semantic(role: AxRole, name: &str, value: Option<String>) -> AccessibilityNode {
    AccessibilityNode::new(role)
        .with_name(Some(name.into()))
        .with_value(value)
}
fn content(text: &str, y: f32, version: u64) -> AxTextContent {
    let mut text_version = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&(version, text), &mut text_version);
    let version = std::hash::Hasher::finish(&text_version);
    AxTextContent::new(vec![AxTextRun::new(
        text,
        text.chars().map(|c| c.len_utf8() as u8).collect(),
    )
    .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
    .with_word_starts(vec![0])
    .with_bounds(Some([11.0, y, 140.0, 18.0]))
    .with_character_positions(Some(
        text.chars()
            .enumerate()
            .map(|(i, _)| i as f32 * 10.0)
            .collect(),
    ))
    .with_character_widths(Some(vec![10.0; text.chars().count()]))
    .with_version(Some(version))])
}
impl Renderable for Sources {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        for (y, color) in [
            (31.0, Color::rgb(220, 30, 60)),
            (71.0, Color::rgb(20, 150, 90)),
        ] {
            ctx.painter.fill_rect(
                Rect::new(bounds.origin.x + 11.0, bounds.origin.y + y, 140.0, 18.0),
                &Paint::Solid(color),
            );
        }
    }
}
impl Widget for Sources {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 260.0,
            height: 150.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accepts_text_input(&self) -> bool {
        true
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let placement = Signal::new(openapp_widget::CaretPlacement::new(
            0,
            openapp_widget::Affinity::Downstream,
        ));
        let view = openapp_widget::CaretView::new(Signal::new(true), Rc::new(|| None));
        mount.editor(openapp_widget::EditorMount::ime(
            openapp_widget::ImeBinding::document(
                placement,
                view,
                Rc::new(Composition {
                    preedit: self.controls.preedit.clone(),
                }),
            ),
        ));
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        match event {
            UiEvent::ImeComposition { preedit, .. } => {
                self.controls.preedit.set(Some(preedit.clone()))
            }
            UiEvent::ImeCommit { text } => {
                self.controls.source.update(|source| source.push_str(text));
                self.controls.preedit.set(None);
                self.controls
                    .committed
                    .set(self.controls.committed.get() + 1);
                if let Some(mode) = self.controls.settle_mode.get() {
                    self.controls.mode.set(mode);
                }
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        let mode = self.controls.mode.get();
        if mode == 13 {
            return None;
        }
        let mut node = semantic(AxRole::MultilineTextField, "primary", Some("body".into()));
        node.state.disabled = mode == 14;
        Some(node)
    }
    fn accessibility_text(&self) -> Option<AxTextContent> {
        Some(content("body", 101.0, 1))
    }
    fn accessibility_text_surfaces(&self) -> Option<AxTextSurfaces> {
        let c = &self.controls;
        let mode = c.mode.get();
        if mode == 0 {
            return None;
        }
        let text = c.source.get();
        let preedit = c.preedit.get();
        let mut first = content(&text, 31.0, 2);
        if c.described.get() {
            for run in &mut first.runs {
                run.description = c.reason.get();
                run.version = None;
            }
        }
        if mode == 18 {
            let split = text
                .char_indices()
                .nth(3)
                .map_or(text.len(), |(byte, _)| byte);
            first.runs = content(&text[..split], 31.0, 2).runs;
            first.runs.extend(content(&text[split..], 31.0, 2).runs);
        }
        if let Some(preedit) = &preedit {
            first.runs.extend(content(preedit, 31.0, 3).runs);
        }
        let value = format!("{text}{}", preedit.as_deref().unwrap_or(""));
        let mut result = AxTextSurfaces::new(
            semantic(AxRole::Group, "sources", None),
            vec![
                AxTextSurface::new(
                    0,
                    semantic(AxRole::MultilineTextField, "header", Some(value)),
                    first,
                )
                .with_rect(c.geometry.get().then_some([11.0, 31.0, 140.0, 18.0]))
                .with_headings(vec![AxTextHeading::new(8, 2, 0..1)]),
                AxTextSurface::new(
                    7,
                    semantic(AxRole::MultilineTextField, "footer", Some("footer".into())),
                    content("footer", 71.0, 4),
                )
                .with_rect(Some([11.0, 71.0, 140.0, 18.0])),
            ],
        )
        .with_focus(match c.focus.get() {
            0 => Some(AxTextSurfaceTarget::Primary),
            1 => Some(AxTextSurfaceTarget::Source(0)),
            2 => Some(AxTextSurfaceTarget::Source(7)),
            3 => None,
            _ => Some(AxTextSurfaceTarget::Source(999)),
        });
        match mode {
            2 => result.additional[1].key = 0,
            3 => result.additional.clear(),
            4 => result.container.role = AxRole::Generic,
            5 => result.container.value = Some(String::new()),
            6 => result.additional[0].rect = Some([f32::NAN, 31.0, 140.0, 18.0]),
            7 => result.additional[0].rect = Some([11.0, 31.0, -1.0, 18.0]),
            8 => result.additional[0].headings[0].level = 0,
            9 => result.additional[0].headings[0].runs = 1..1,
            10 => result.additional[0]
                .headings
                .push(AxTextHeading::new(8, 3, 0..1)),
            11 => result.additional[0].headings[0].runs = 0..2,
            12 => {
                result.additional.remove(0);
            }
            15 => result.additional[0]
                .headings
                .push(AxTextHeading::new(9, 3, 0..1)),
            16 => result.additional[0].rect = Some([-11.0, -9.0, 0.0, 0.0]),
            17 => result.container.state.disabled = true,
            _ => {}
        }
        Some(result)
    }
    fn accessibility_actions(&self, target: AxActionTarget) -> AxActionTable<'_> {
        let accepts = match target {
            AxActionTarget::Node => {
                self.controls.mode.peek() == 0 || self.controls.adversarial_node_binding.get()
            }
            AxActionTarget::PrimaryText => true,
            AxActionTarget::TextSurface(key) => key == 0 || key == 7,
            AxActionTarget::Item(_) | AxActionTarget::InlineText(_) => false,
        };
        if !accepts {
            return AxActionTable::default();
        }
        AxActionTable::default().text_selection(move |anchor, focus, _| {
            self.controls
                .deliveries
                .borrow_mut()
                .push((target, anchor, focus))
        })
    }
}
fn mounted(mode: usize) -> (Harness, Controls) {
    mounted_with_parent(mode, true)
}
fn mounted_with_parent(mode: usize, nested: bool) -> (Harness, Controls) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let controls = Controls {
        mode: Signal::new(mode),
        geometry: Signal::new(true),
        focus: Signal::new(1),
        described: Signal::new(false),
        reason: Signal::new(None),
        source: Signal::new("region".into()),
        preedit: Signal::new(None),
        deliveries: Rc::default(),
        settle_mode: Rc::new(Cell::new(None)),
        committed: Rc::new(Cell::new(0)),
        scroll: openapp_widgets::ScrollController::new(),
        adversarial_node_binding: Rc::new(Cell::new(false)),
    };
    let area = Sources {
        controls: controls.clone(),
    };
    let controller = controls.scroll.clone();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 360.0,
        height: 240.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || {
        if nested {
            WidgetApp::root(
                openapp_widgets::scroll_area(
                    openapp_widgets::column()
                        .padding(openapp_geo::Insets {
                            top: 17.0,
                            left: 29.0,
                            right: 11.0,
                            bottom: 13.0,
                        })
                        .child(Box::new(area) as Box<dyn Widget>)
                        .child(openapp_widgets::spacer_of(600.0))
                        .accessibility_role(AxRole::Group)
                        .accessibility_label("published parent"),
                )
                .with_controller(controller),
            )
        } else {
            WidgetApp::root(area)
        }
    }))
    .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
    for _ in 0..3 {
        h.tick();
    }
    (h, controls)
}
fn full(h: &Harness) -> TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}
fn node(update: &TreeUpdate, name: &str) -> NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name))
        .map(|(id, _)| *id)
        .expect("actual named native node")
}
fn runs(update: &TreeUpdate, parent: NodeId) -> Vec<NodeId> {
    fn walk(update: &TreeUpdate, id: NodeId, out: &mut Vec<NodeId>) {
        let n = &update.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
        if n.role() == Role::TextRun {
            out.push(id);
        } else {
            for child in n.children() {
                walk(update, *child, out);
            }
        }
    }
    let mut result = Vec::new();
    walk(update, parent, &mut result);
    result
}
fn wire(
    target: NodeId,
    anchor: NodeId,
    focus: NodeId,
    run_anchor: usize,
    run_focus: usize,
) -> accesskit::ActionRequest {
    accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: anchor,
                    character_index: run_anchor,
                },
                focus: accesskit::TextPosition {
                    node: focus,
                    character_index: run_focus,
                },
            },
        )),
    }
}
fn send(h: &mut Harness, request: accesskit::ActionRequest) {
    openapp_widgets_testkit::queue_ax_request(
        h.app_mut().runtime_mut(WindowId::MAIN).unwrap(),
        request,
    );
    h.tick();
}
fn incremental(h: &mut Harness) -> TreeUpdate {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    rt.drain_pending_signal_dirty();
    rt.publish_ax().into_accesskit()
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
fn assert_sources(update: TreeUpdate) {
    let tree_id = update.tree_id;
    let primary = node(&update, "primary");
    let header = node(&update, "header");
    let footer = node(&update, "footer");
    let tree = accesskit_consumer::Tree::new(update, true);
    for (id, text) in [(primary, "body"), (header, "region"), (footer, "footer")] {
        let native = tree.state().node_by_tree_local_id(id, tree_id).unwrap();
        assert_eq!(native.document_range().text(), text);
        assert_eq!(native.value().as_deref(), Some(text));
    }
}

fn owner(h: &Harness) -> openapp_geo::WidgetId {
    let update = full(h);
    let id = update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("sources"))
        .or_else(|| {
            update
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some("primary"))
        })
        .unwrap()
        .0;
    openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(id.0).unwrap())
}

struct Capture(Rc<RefCell<Vec<TreeUpdate>>>);
impl openapp_widget::AdapterBackendSeal for Capture {}
impl openapp_widget::adapter_handle::AdapterBackend for Capture {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        self.0.borrow_mut().push(update.into_accesskit());
    }
}
fn capture(h: &mut Harness) -> Rc<RefCell<Vec<TreeUpdate>>> {
    let result = Rc::new(RefCell::new(Vec::new()));
    let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
            Box::new(Capture(result.clone())),
            router,
        ));
    result
}

fn send_recorded(h: &mut Harness, request: accesskit::ActionRequest) -> Vec<TreeUpdate> {
    let updates = Rc::new(RefCell::new(Vec::new()));
    let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
            Box::new(Capture(updates.clone())),
            router.clone(),
        ));
    router.at_thread_send(request);
    h.tick();
    let mut queue = updates.borrow_mut();
    std::mem::take(&mut *queue)
}

#[path = "f9c_aggregate_ax_native_controls.rs"]
mod c_aggregate_controls;
