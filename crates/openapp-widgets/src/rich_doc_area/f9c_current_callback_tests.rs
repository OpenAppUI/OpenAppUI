//! Real mounted native callback/currentness controls; no synthetic layout rows.
use super::*;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{DocObjectRenderer, ObjectMeasureCtx, StyledTextModel};
use openapp_widget::{Accessible as _, Styled as _, WidgetApp};
use std::any::Any;

type Action = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;
type Probe = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
fn invoke(action: &Action) {
    let next = action.borrow_mut().take();
    if let Some(next) = next {
        next();
    }
}
#[derive(Clone, Default)]
struct Object {
    metadata: Action,
    description: Action,
    probe: Probe,
    measures: Rc<Cell<usize>>,
    descriptions: Rc<Cell<usize>>,
}
impl DocObjectRenderer for Object {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        let probe = self.probe.borrow().clone();
        if let Some(probe) = probe {
            probe();
        }
        invoke(&self.metadata);
        (std::any::TypeId::of::<Self>(), 0)
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 40.0,
            height: 10.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn describe(&self, _: &dyn Any) -> String {
        self.descriptions.set(self.descriptions.get() + 1);
        invoke(&self.description);
        "native object".into()
    }
}
struct UnusedEmbed;
impl DocEmbedRenderer for UnusedEmbed {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), 0)
    }
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        panic!("unused registry binding cannot measure")
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {
        panic!("unused registry binding cannot paint")
    }
}
struct Fixture {
    h: HeadlessHarness<WidgetApp>,
    model: openapp_text::SharedRichDocModel,
    handle: RichDocAreaHandle,
    object: Object,
    label: Signal<String>,
    registry: std::rc::Weak<RefCell<EmbedRendererRegistry>>,
    ime: Rc<RefCell<Vec<openapp_geo::Rect>>>,
}
fn read<T>(fixture: &Fixture, f: impl FnOnce(&RichDocArea) -> T) -> T {
    let runtime = fixture.h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    f((arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref()
        .unwrap())
}
fn snapshot(fixture: &Fixture) -> openapp_widget::WidgetAccessibilitySnapshot {
    read(fixture, |area| area.accessibility_snapshot().unwrap())
}
fn fixture() -> Fixture {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_paragraph("parked source", RichStyle::plain());
    model.push_table(1, 1);
    let mut text = StyledString::with_text("MMMM ".repeat(16), RichStyle::plain());
    let end = text.as_str().len();
    text.insert_object(BytePos(end), Rc::new(7_u64));
    let end = text.as_str().len();
    text.replace_styled(
        BytePos(end)..BytePos(end),
        &" MMMM".repeat(40),
        RichStyle::plain(),
    );
    let mut cell = openapp_text::StyledParagraphCell::default();
    cell.paras[0].text = text;
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(160.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    let model = openapp_text::SharedRichDocModel::new(model);
    let object = Object::default();
    let label = Signal::new("native current editor".to_owned());
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true)
        .object_renderer(object.clone())
        .embed_renderer(UnusedEmbed)
        .accessibility_label(label.clone());
    let registry = Rc::downgrade(&area.embeds);
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 900.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    let cell = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let tree = runtime.publish_full_ax_tree();
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Cell)
            .unwrap()
            .1
            .bounds()
            .unwrap()
    };
    h.click_at(Point::new(
        cell.x0 as f32 + TABLE_CELL_PADDING + 0.1,
        cell.y0 as f32 + TABLE_CELL_PADDING + 8.0,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
    );
    h.dispatch_event(&UiEvent::ImeComposition {
        preedit: "WWWW WWWW ".into(),
        cursor: Some((10, 10)),
    });
    h.tick_until_idle();
    let ime = Rc::new(RefCell::new(Vec::new()));
    let events = ime.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .bind_window_sink(Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer(Rc::new(move |event| {
                if let openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(rect) = event {
                    events.borrow_mut().push(rect);
                }
                true
            })),
        ));
    h.tick_until_idle();
    let fixture = Fixture {
        h,
        model,
        handle,
        object,
        label,
        registry,
        ime,
    };
    assert!(
        snapshot(&fixture)
            .text
            .unwrap()
            .runs
            .iter()
            .any(|run| run.bounds.is_some()),
        "accepted native geometry must be reached before callback refusal"
    );
    assert!(
        read(&fixture, |area| area
            .preedit_paragraph_for_test()
            .unwrap()
            .line_count())
            > 2
    );
    assert!(fixture.handle.caret_rect_signal().peek().is_some());
    assert!(!fixture.ime.borrow().is_empty());
    fixture
}
fn assert_refused(
    fixture: &Fixture,
    before: usize,
    caret: Option<Rect<Content>>,
    native: &Rc<LaidOutParagraph>,
    events: usize,
) {
    let result = snapshot(fixture);
    let text = result.text.unwrap();
    assert!(
        text.runs.iter().any(|run| run.text.contains("WWWW")),
        "logical current text survives native refusal"
    );
    assert!(text.runs.iter().all(|run| run.bounds.is_none()
        && run.character_positions.is_none()
        && run.character_widths.is_none()));
    assert!(result
        .grids
        .iter()
        .flat_map(|(_, grid)| &grid.rows)
        .flat_map(|row| &row.cells.items)
        .all(|cell| cell.rect.is_none()));
    assert_eq!(
        fixture.object.measures.get(),
        before,
        "pure callbacks/refusal cannot prepare replacement native geometry"
    );
    assert_eq!(
        fixture.handle.caret_rect_signal().peek(),
        caret,
        "last genuine IME stamp survives refusal"
    );
    assert_eq!(
        fixture.ime.borrow().len(),
        events,
        "pure refusal cannot emit a widget-origin IME event"
    );
    assert!(read(fixture, |area| Rc::ptr_eq(
        native,
        &area.preedit_paragraph_for_test().unwrap()
    )));
}
#[test]
fn metadata_source_mutation_refuses_current_native_geometry_without_borrow_panic_or_measure() {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let source = fixture.model.clone();
        let before = fixture.object.measures.get();
        let caret = fixture.handle.caret_rect_signal().peek();
        let native = read(&fixture, |area| area.preedit_paragraph_for_test().unwrap());
        let events = fixture.ime.borrow().len();
        let version = fixture.model.revision();
        *fixture.object.metadata.borrow_mut() = Some(Box::new(move || {
            source
                .borrow_mut()
                .insert_text(DocCaret::start(), "external ");
        }));
        assert_refused(&fixture, before, caret, &native, events);
        assert_ne!(fixture.model.revision(), version);
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-current-metadata-source-refusal")
            .unwrap();
    });
}
#[test]
fn metadata_equal_key_binding_replacement_refuses_current_native_geometry_without_registry_borrow_panic(
) {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let registry = fixture.registry.clone();
        let before = fixture.object.measures.get();
        let caret = fixture.handle.caret_rect_signal().peek();
        let native = read(&fixture, |area| area.preedit_paragraph_for_test().unwrap());
        let events = fixture.ime.borrow().len();
        *fixture.object.metadata.borrow_mut() = Some(Box::new(move || {
            registry
                .upgrade()
                .unwrap()
                .borrow_mut()
                .set_fallback(UnusedEmbed)
        }));
        assert_refused(&fixture, before, caret, &native, events);
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-current-metadata-binding-refusal")
            .unwrap();
    });
}
#[test]
fn reentrant_current_read_refuses_busy_context_while_outer_unchanged_native_publication_remains_valid(
) {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let handle = fixture.handle.clone();
        assert!(
            handle.cached_preedit_prepared(700.0).is_some(),
            "same actual cell consumer inputs are admitted before reentry"
        );
        let refused = Rc::new(Cell::new(false));
        let observed = refused.clone();
        let before = fixture.object.measures.get();
        let native = read(&fixture, |area| area.preedit_paragraph_for_test().unwrap());
        *fixture.object.metadata.borrow_mut() = Some(Box::new(move || {
            observed.set(matches!(
                handle.current_preedit_read(700.0),
                super::preedit_cache::PreeditPublication::Unavailable
            ))
        }));
        let result = snapshot(&fixture);
        assert!(
            refused.get(),
            "real metadata callback reached the Busy consumer door"
        );
        assert!(result
            .text
            .unwrap()
            .runs
            .iter()
            .any(|run| run.bounds.is_some()));
        assert_eq!(fixture.object.measures.get(), before);
        assert!(read(&fixture, |area| Rc::ptr_eq(
            &native,
            &area.preedit_paragraph_for_test().unwrap()
        )));
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-current-reentrant-native-publication")
            .unwrap();
    });
}
#[test]
fn description_source_mutation_strips_text_and_grid_geometry_together_after_disposable_native_capture(
) {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let source = fixture.model.clone();
        let before = fixture.object.measures.get();
        let caret = fixture.handle.caret_rect_signal().peek();
        let native = read(&fixture, |area| area.preedit_paragraph_for_test().unwrap());
        let events = fixture.ime.borrow().len();
        let version = fixture.model.revision();
        *fixture.object.description.borrow_mut() = Some(Box::new(move || {
            source
                .borrow_mut()
                .insert_text(DocCaret::start(), "described ");
        }));
        assert_refused(&fixture, before, caret, &native, events);
        assert_ne!(fixture.model.revision(), version);
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-current-description-compound-refusal")
            .unwrap();
    });
}

#[test]
fn pure_current_pointer_metadata_can_borrow_model_mutably_at_every_nested_geometry_door() {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let source = fixture.model.clone();
        let probes = Rc::new(Cell::new(0));
        let observed = probes.clone();
        let version = fixture.model.revision();
        let before = fixture.object.measures.get();
        let caret = fixture.handle.caret_rect_signal().peek().unwrap();
        let events = fixture.ime.borrow().len();
        let native = read(&fixture, |area| area.preedit_paragraph_for_test().unwrap());
        *fixture.object.probe.borrow_mut() = Some(Rc::new(move || {
            // Borrow only: no authored edit, revision change or native repair.
            let _source = source.borrow_mut();
            observed.set(observed.get() + 1);
        }));
        let hit = read(&fixture, |area| {
            let bounds = area.layout_bounds.get().unwrap();
            let point = Point::<Committed>::new(
                bounds.origin.x + caret.origin.x + caret.size.width / 2.0,
                bounds.origin.y + caret.origin.y - area.query_core().scroll_offset_y()
                    + caret.size.height / 2.0,
            );
            assert!(
                bounds.contains(point),
                "real current native caret lies inside the root pointer surface"
            );
            area.pointer_hit(
                point,
                super::editing::PressCtx {
                    modifiers: Modifiers::default(),
                    cell_edit: true,
                },
            )
            .is_some()
        });
        fixture.object.probe.borrow_mut().take();
        assert!(
            hit,
            "pure current pointer classification reaches its original table/cell"
        );
        assert!(
            probes.get() > 2,
            "metadata probe reaches nested pointer helpers beyond the initial admission"
        );
        assert_eq!(fixture.model.revision(), version);
        assert_eq!(fixture.object.measures.get(), before);
        assert_eq!(fixture.ime.borrow().len(), events);
        assert!(read(&fixture, |area| Rc::ptr_eq(
            &native,
            &area.preedit_paragraph_for_test().unwrap()
        )));
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-current-pointer-metadata-loans")
            .unwrap();
    });
}

fn callback_counts(fixture: &Fixture, metadata: &Cell<usize>) -> (usize, usize, usize) {
    (
        metadata.get(),
        fixture.object.descriptions.get(),
        fixture.object.measures.get(),
    )
}
fn count_metadata(fixture: &Fixture) -> Rc<Cell<usize>> {
    let count = Rc::new(Cell::new(0));
    let observed = count.clone();
    *fixture.object.probe.borrow_mut() = Some(Rc::new(move || observed.set(observed.get() + 1)));
    count
}
#[test]
fn native_editor_action_declarations_do_not_requery_current_text_or_application_callbacks() {
    openapp_widgets_testkit::on_main(|| {
        let mut fixture = fixture();
        let metadata = count_metadata(&fixture);
        let before = callback_counts(&fixture, &metadata);
        let actions = read(&fixture, |area| {
            area.accessibility_actions(openapp_widget::AxActionTarget::Node)
                .actions()
                .collect::<Vec<_>>()
        });
        let after = callback_counts(&fixture, &metadata);
        assert!(
            actions.contains(&openapp_widget::AxAction::Click)
                && actions.contains(&openapp_widget::AxAction::SetTextSelection)
        );
        fixture.object.probe.borrow_mut().take();
        openapp_widgets_testkit::dump(&mut fixture.h, "f9c-native-action-declaration-callbacks")
            .unwrap();
        assert_eq!(after,before,"native editor action declarations must not requery application metadata, descriptions or native measures");
    });
}
fn publication_callbacks(incremental: bool) {
    let mut fixture = fixture();
    // Establish the native incremental subscription before changing its label.
    fixture.h = fixture
        .h
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
    for _ in 0..3 {
        fixture.h.tick();
    }
    let first = fixture
        .h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    assert!(first
        .nodes
        .iter()
        .any(|(_, node)| node.role() == accesskit::Role::TextRun));
    let metadata = count_metadata(&fixture);
    let before = callback_counts(&fixture, &metadata);
    let direct = snapshot(&fixture);
    assert!(direct
        .text
        .unwrap()
        .runs
        .iter()
        .any(|run| run.bounds.is_some()));
    let after = callback_counts(&fixture, &metadata);
    let baseline = (after.0 - before.0, after.1 - before.1, after.2 - before.2);
    assert!(
        baseline.0 > 0 && baseline.1 > 0 && baseline.2 == 0,
        "baseline is a real accepted native publication with application callbacks and no measure"
    );
    if incremental {
        fixture.label.set("native current editor updated".into());
    }
    let before = callback_counts(&fixture, &metadata);
    let update = if incremental {
        let runtime = fixture.h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        runtime.drain_pending_signal_dirty();
        runtime.publish_ax()
    } else {
        fixture
            .h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
    };
    let after = callback_counts(&fixture, &metadata);
    fixture.object.probe.borrow_mut().take();
    assert!(update
        .nodes
        .iter()
        .any(|(_, node)| node.role() == accesskit::Role::MultilineTextInput));
    openapp_widgets_testkit::dump(
        &mut fixture.h,
        if incremental {
            "f9c-native-incremental-current-callbacks"
        } else {
            "f9c-native-full-current-callbacks"
        },
    )
    .unwrap();
    assert_eq!((after.0-before.0,after.1-before.1,after.2-before.2),baseline,
        "actual runtime current publication must invoke the same application callbacks as one aggregate capture");
}
#[test]
fn actual_full_current_publication_has_one_aggregate_application_callback_budget() {
    openapp_widgets_testkit::on_main(|| publication_callbacks(false));
}
#[test]
fn actual_incremental_current_publication_has_one_aggregate_application_callback_budget() {
    openapp_widgets_testkit::on_main(|| publication_callbacks(true));
}
