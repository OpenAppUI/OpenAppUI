//! Real full/incremental publication and AT delivery through the aggregate door.
use super::*;
struct Aggregate {
    base: Sources,
    calls: Rc<Cell<usize>>,
    revision: Signal<usize>,
}
impl Renderable for Aggregate {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.base.paint(ctx, bounds);
    }
}
impl Widget for Aggregate {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.base.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.base.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.base.taffy_style_contribution()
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
        self.base.mount(mount);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(semantic(
            AxRole::MultilineTextField,
            "probe",
            Some("probe".into()),
        ))
    }
    fn accessibility_text(&self) -> Option<AxTextContent> {
        panic!("aggregate primary cannot call a legacy text hook")
    }
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        panic!("aggregate grids cannot call a legacy grid hook")
    }
    fn accessibility_text_headings(&self, _: &AxTextContent) -> Vec<AxTextHeading> {
        panic!("aggregate headings cannot call a legacy heading hook")
    }
    fn accessibility_text_surfaces(&self) -> Option<AxTextSurfaces> {
        panic!("aggregate sources cannot call a legacy source hook")
    }
    fn accessibility_actions(&self, target: AxActionTarget) -> AxActionTable<'_> {
        self.base.accessibility_actions(target)
    }
    fn accessibility_snapshot(&self) -> Option<openapp_widget::WidgetAccessibilitySnapshot> {
        let revision = self.revision.get();
        let call = self.calls.get() + 1;
        self.calls.set(call);
        let label = format!("capture {call}");
        let body = format!("body {revision}");
        let region = format!("region {revision}");
        Some({
            let mut sync_snapshot = openapp_widget::WidgetAccessibilitySnapshot::default();
            sync_snapshot.items = None;
            sync_snapshot.source_order = Vec::new();
            sync_snapshot.node = Some(semantic(
                AxRole::MultilineTextField,
                &label,
                Some(body.clone()),
            ));
            sync_snapshot.text = Some(content(&body, 101.0, revision as u64));
            sync_snapshot.headings = vec![AxTextHeading::new(1, 2, 0..1)];
            sync_snapshot.grids = vec![(
                1,
                openapp_a11y::AxGrid::new(
                    semantic(AxRole::Grid, &format!("{label} grid"), None),
                    vec![openapp_a11y::AxGridRow::new(
                        2,
                        semantic(AxRole::Row, "row", None),
                        openapp_a11y::AxItemCollection::new(
                            1,
                            vec![openapp_a11y::AxItem::new(
                                3,
                                0,
                                semantic(AxRole::Cell, &format!("{label} cell"), None),
                            )
                            .with_rect(Some([11.0, 21.0, 40.0, 18.0]))],
                        ),
                    )],
                ),
            )];
            sync_snapshot.surfaces = Some({
                let mut sync_fixture = AxTextSurfaces::new(
                    semantic(AxRole::Group, "aggregate", None),
                    vec![{
                        let mut sync_fixture = AxTextSurface::new(
                            0,
                            semantic(
                                AxRole::MultilineTextField,
                                &format!("{label} source"),
                                Some(region.clone()),
                            ),
                            content(&region, 31.0, revision as u64),
                        );
                        sync_fixture.rect = Some([11.0, 31.0, 140.0, 18.0]);
                        sync_fixture.headings = vec![AxTextHeading::new(9, 3, 0..1)];
                        sync_fixture
                    }],
                );
                sync_fixture.focus = Some(AxTextSurfaceTarget::Primary);
                sync_fixture
            });
            sync_snapshot
        })
    }
}
fn aggregate() -> (Harness, Controls, Rc<Cell<usize>>, Signal<usize>) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let controls = Controls {
        mode: Signal::new(1),
        geometry: Signal::new(true),
        focus: Signal::new(0),
        source: Signal::new("region".into()),
        described: Signal::new(false),
        reason: Signal::new(None),
        preedit: Signal::new(None),
        deliveries: Rc::default(),
        settle_mode: Rc::new(Cell::new(None)),
        committed: Rc::new(Cell::new(0)),
        scroll: openapp_widgets::ScrollController::new(),
        adversarial_node_binding: Rc::new(Cell::new(false)),
    };
    let calls = Rc::new(Cell::new(0));
    let revision = Signal::new(0);
    // Box forwarding is exercised by the actual arena-stored widget.
    let source = Box::new(Aggregate {
        base: Sources {
            controls: controls.clone(),
        },
        calls: calls.clone(),
        revision: revision.clone(),
    }) as Box<dyn Widget>;
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 360.0,
        height: 240.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(source)))
    .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
    for _ in 0..3 {
        h.tick();
    }
    (h, controls, calls, revision)
}
fn assert_capture(update: &TreeUpdate, call: usize, revision: usize) {
    let label = format!("capture {call}");
    let primary = node(update, &label);
    let source = node(update, &format!("{label} source"));
    node(update, &format!("{label} cell"));
    node(update, &format!("{label} grid"));
    for (id, text) in [
        (primary, format!("body {revision}")),
        (source, format!("region {revision}")),
    ] {
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(key, _)| *key == id)
                .unwrap()
                .1
                .value(),
            Some(text.as_str())
        );
    }
    assert!(update
        .nodes
        .iter()
        .any(|(_, node)| node.role() == Role::Heading));
}
#[test]
fn full_native_publication_reads_one_aggregate_for_node_primary_headings_grid_and_sources() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, _, calls, _) = aggregate();
        let before = calls.get();
        let update = full(&h);
        assert_eq!(
            calls.get(),
            before + 1,
            "the actual full publisher must consume one disposable capture"
        );
        assert_capture(&update, before + 1, 0);
        let _consumer = accesskit_consumer::Tree::new(update, true);
        openapp_widgets_testkit::dump(&mut h, "f9c-native-full-aggregate-ax").unwrap();
    });
}
#[test]
fn incremental_native_publication_reads_one_aggregate_and_preserves_common_source_allocators() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, _, calls, revision) = aggregate();
        let first = full(&h);
        let group = node(&first, "aggregate");
        let mut consumer = accesskit_consumer::Tree::new(first, true);
        let before = calls.get();
        revision.set(1);
        let update = incremental(&mut h);
        assert_eq!(
            calls.get(),
            before + 1,
            "one native incremental publication uses one capture"
        );
        assert_capture(&update, before + 1, 1);
        assert_eq!(node(&update, "aggregate"), group);
        consumer.update_and_process_changes(update, &mut Changes);
        openapp_widgets_testkit::dump(&mut h, "f9c-native-incremental-aggregate-ax").unwrap();
    });
}
#[test]
fn real_at_live_source_consumes_aggregate_primary_and_additional_text_without_legacy_hook_probes() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, controls, calls, _) = aggregate();
        let update = full(&h);
        let label = format!("capture {}", calls.get());
        let primary = node(&update, &label);
        let source = node(&update, &format!("{label} source"));
        let a = runs(&update, primary)[0];
        let b = runs(&update, source)[0];
        send(&mut h, wire(source, b, b, 0, 3));
        assert_eq!(
            controls.deliveries.borrow().last().unwrap().0,
            AxActionTarget::TextSurface(0)
        );
        send(&mut h, wire(primary, a, a, 1, 4));
        assert_eq!(
            controls.deliveries.borrow().last().unwrap().0,
            AxActionTarget::PrimaryText
        );
        openapp_widgets_testkit::dump(&mut h, "f9c-native-live-source-aggregate-ax").unwrap();
    });
}

fn fresh_controls() -> Controls {
    Controls {
        mode: Signal::new(1),
        geometry: Signal::new(true),
        focus: Signal::new(0),
        source: Signal::new("region".into()),
        described: Signal::new(false),
        reason: Signal::new(None),
        preedit: Signal::new(None),
        deliveries: Rc::default(),
        settle_mode: Rc::new(Cell::new(None)),
        committed: Rc::new(Cell::new(0)),
        scroll: openapp_widgets::ScrollController::new(),
        adversarial_node_binding: Rc::new(Cell::new(false)),
    }
}
struct Nested {
    inner: Aggregate,
    legacy_node: bool,
    shown: Signal<bool>,
}
impl Renderable for Nested {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.inner.paint(ctx, bounds);
    }
}
impl Widget for Nested {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.inner.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.inner.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.legacy_node
            .then(|| semantic(AxRole::MultilineTextField, "legacy eligibility probe", None))
    }
    fn accessibility_snapshot(&self) -> Option<openapp_widget::WidgetAccessibilitySnapshot> {
        let mut snapshot = self.inner.accessibility_snapshot()?;
        if !self.shown.get() {
            snapshot.node = None;
        }
        Some(snapshot)
    }
}
#[test]
fn nested_native_incremental_parent_uses_snapshot_node_for_optin_only_and_inverse_eligibility() {
    openapp_widgets_testkit::on_main(|| {
        for legacy_node in [false, true] {
            let calls = Rc::new(Cell::new(0));
            let revision = Signal::new(0);
            let shown = Signal::new(true);
            let parent_name = Signal::new("aggregate parent".to_owned());
            let child = Nested {
                inner: Aggregate {
                    base: Sources {
                        controls: fresh_controls(),
                    },
                    calls: calls.clone(),
                    revision: revision.clone(),
                },
                legacy_node,
                shown: shown.clone(),
            };
            let name = parent_name.clone();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 360.0,
                height: 240.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || {
                WidgetApp::root(
                    openapp_widgets::column()
                        .child(openapp_widgets::column().child(Box::new(child) as Box<dyn Widget>))
                        .accessibility_role(AxRole::Group)
                        .accessibility_label(name),
                )
            }))
            .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
            for _ in 0..3 {
                h.tick();
            }
            let first = full(&h);
            let parent = node(&first, "aggregate parent");
            let child = node(&first, "aggregate");
            assert!(first
                .nodes
                .iter()
                .find(|(id, _)| *id == parent)
                .unwrap()
                .1
                .children()
                .contains(&child));
            let mut consumer = accesskit_consumer::Tree::new(first, true);
            let before = calls.get();
            parent_name.set("aggregate parent updated".into());
            revision.set(1);
            if legacy_node {
                shown.set(false);
            }
            let update = incremental(&mut h);
            assert_eq!(
                calls.get(),
                before + 1,
                "eligibility and emitted legs share this actual publication capture"
            );
            assert_eq!(node(&update, "aggregate parent updated"), parent);
            let children = update
                .nodes
                .iter()
                .find(|(id, _)| *id == parent)
                .unwrap()
                .1
                .children();
            assert_eq!(children.contains(&child),!legacy_node,
                "snapshot node controls incremental parent topology independently of its legacy hook");
            if !legacy_node {
                assert_capture(&update, before + 1, 1);
            }
            consumer.update_and_process_changes(update, &mut Changes);
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f9c-native-nested-aggregate-legacy{legacy_node}"),
            )
            .unwrap();
        }
    });
}
struct NoneFirst {
    base: Sources,
    calls: Rc<Cell<usize>>,
}
impl Renderable for NoneFirst {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.base.paint(ctx, bounds);
    }
}
impl Widget for NoneFirst {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.base.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.base.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.base.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.base.accessibility()
    }
    fn accessibility_text(&self) -> Option<AxTextContent> {
        self.base.accessibility_text()
    }
    fn accessibility_text_surfaces(&self) -> Option<AxTextSurfaces> {
        self.base.accessibility_text_surfaces()
    }
    fn accessibility_snapshot(&self) -> Option<openapp_widget::WidgetAccessibilitySnapshot> {
        let call = self.calls.get() + 1;
        self.calls.set(call);
        if call == 1 {
            return None;
        }
        Some({
            let mut sync_snapshot = openapp_widget::WidgetAccessibilitySnapshot::default();
            sync_snapshot.items = None;
            sync_snapshot.source_order = Vec::new();
            sync_snapshot.node = Some(semantic(
                AxRole::MultilineTextField,
                "unexpected mid-publication optin",
                Some("wrong".into()),
            ));
            sync_snapshot.text = Some(content("wrong", 11.0, 0));
            sync_snapshot.headings = vec![];
            sync_snapshot.grids = vec![];
            sync_snapshot.surfaces = None;
            sync_snapshot
        })
    }
}
#[test]
fn native_full_and_incremental_publication_remember_none_aggregate_decision_once() {
    openapp_widgets_testkit::on_main(|| {
        let controls = fresh_controls();
        let calls = Rc::new(Cell::new(0));
        let source = NoneFirst {
            base: Sources {
                controls: controls.clone(),
            },
            calls: calls.clone(),
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 360.0,
            height: 240.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(source)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        for _ in 0..3 {
            h.tick();
        }
        calls.set(0);
        let first = full(&h);
        assert_eq!(
            calls.get(),
            1,
            "None decision is part of the full publication"
        );
        assert_sources(first);
        calls.set(0);
        controls.source.set("fresh region".into());
        let update = incremental(&mut h);
        assert_eq!(
            calls.get(),
            1,
            "None decision is part of the incremental publication"
        );
        let header = node(&update, "header");
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == header)
                .unwrap()
                .1
                .value(),
            Some("fresh region")
        );
        assert!(!update
            .nodes
            .iter()
            .any(|(_, node)| node.value() == Some("wrong")));
        openapp_widgets_testkit::dump(&mut h, "f9c-native-none-aggregate-decision-once").unwrap();
    });
}
