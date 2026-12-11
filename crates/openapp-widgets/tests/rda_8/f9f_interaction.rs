//! Existing native object interactions after committed cell shaping, before routing.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{
    BytePos, DocEmbedEvent, DocObjectRenderer, ObjectId, ObjectMeasureCtx, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::{any::Any, cell::Cell, rc::Rc};
struct Payload {
    size: Cell<Size>,
}
#[derive(Clone, Default)]
struct Recorder {
    measures: Rc<Cell<usize>>,
    handles: Rc<Cell<usize>>,
    bounds: Rc<Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
    hover: openapp_widgets::DocHoverReporter,
}
impl DocObjectRenderer for Recorder {
    fn measure(&self, payload: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        payload.downcast_ref::<Payload>().unwrap().size.get()
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn handle(
        &self,
        payload: &dyn Any,
        _: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> DocEmbedEvent {
        if !matches!(event, openapp_platform::UiEvent::MouseDown { .. }) {
            return DocEmbedEvent::Ignored;
        }
        self.handles.set(self.handles.get() + 1);
        self.bounds.set(Some(bounds));
        payload.downcast_ref::<Payload>().unwrap().size.set(Size {
            width: 100.0,
            height: 64.0,
        });
        DocEmbedEvent::Changed
    }
}
fn key(h: &mut HeadlessHarness<WidgetApp>, key: openapp_platform::Key) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: openapp_platform::Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
}
fn press(h: &mut HeadlessHarness<WidgetApp>, point: Point, count: u8) {
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: openapp_platform::MouseButton::Left,
            modifiers: openapp_platform::Modifiers::NONE,
            click_count: count,
        }
        .build(),
    );
    h.tick_until_idle();
    h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
    h.tick_until_idle();
}
fn fixture(
    active: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    Recorder,
    ObjectId,
    Point,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(2, 2);
    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
    cell.paras[0].props.font_size = Some(26.0);
    let id = cell.paras[0].text.insert_object(
        BytePos(0),
        Rc::new(Payload {
            size: Cell::new(Size {
                width: 80.0,
                height: 64.0,
            }),
        }),
    );
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    let model = SharedRichDocModel::new(model);
    let recorder = Recorder::default();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .object_renderer(recorder.clone())
        .with_hover_reporter(recorder.hover.clone());
    let controller = area.controller().clone();
    let handle = area.handle();
    let mut h = crate::common::MountSpec::new(Size {
        width: 600.0,
        height: 320.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    assert_eq!(
        recorder.measures.get(),
        1,
        "committed original object actually measured before testing events"
    );
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let bounds = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(0)
                && n.column_index() == Some(0)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap();
    h.click_at(Point::new(
        (bounds.x0 + 120.0) as f32,
        (bounds.y0 + 15.0) as f32,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    key(&mut h, openapp_platform::Key::Home);
    let before = handle.caret_rect_signal().peek().unwrap();
    key(&mut h, openapp_platform::Key::ArrowRight);
    let after = handle.caret_rect_signal().peek().unwrap();
    assert!(
        (after.origin.x - before.origin.x - 80.0).abs() < 1.0,
        "actual native carets bracket the measured80px original placeholder"
    );
    assert_eq!(
        controller.offset_signal().peek().y,
        0.0,
        "the entire target band is in the actual unscrolled viewport"
    );
    let point = Point::new(
        (before.origin.x + after.origin.x) * 0.5,
        before.origin.y + before.size.height * 0.5,
    );
    assert!(
        point.x > bounds.x0 as f32
            && point.x < bounds.x1 as f32
            && point.y > bounds.y0 as f32
            && point.y < bounds.y1 as f32
    );
    if !active {
        assert!(handle.commit_cell_edit());
        h.tick_until_idle();
        assert_eq!(handle.active_cell(), None);
        assert_eq!(controller.offset_signal().peek().y, 0.0);
    }
    (h, model, handle, recorder, id, point)
}
fn select_and_replace(active: bool) {
    let (mut h, model, handle, recorder, id, point) = fixture(active);
    let parked = handle.caret();
    let body = model
        .borrow_untracked()
        .paragraph(1)
        .text()
        .as_str()
        .to_owned();
    let version = model.borrow_untracked().version();
    press(&mut h, point, 1);
    crate::common::dump(&mut h, &format!("f9f-object-single-active{active}")).unwrap();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    assert_eq!(handle.caret(), parked);
    assert_eq!(model.borrow_untracked().version(), version);
    assert_eq!(
        recorder.handles.get(),
        0,
        "single click selects the object without invoking its double-press handler"
    );
    let selected = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
            .downcast_ref::<RichDocArea>()
            .unwrap()
            .cell_text_selection_for_test()
    };
    assert!(selected.is_some(),"native click on the actual original cell placeholder must select one object, not seat a collapsed text caret");
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
    h.tick_until_idle();
    let cell = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(cell.flat_text(), "Z");
    assert_eq!(cell.paras[0].text.objects().count(), 0);
    assert_eq!(handle.caret(), parked);
    assert!(handle.undo());
    h.tick_until_idle();
    let cell = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(cell.flat_text(), "\u{fffc}");
    assert_eq!(cell.paras[0].text.objects().next().unwrap().0, id);
    assert_eq!(model.borrow_untracked().paragraph(1).text().as_str(), body);
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    assert_eq!(handle.caret(), parked);
    assert!(
        !handle.undo(),
        "the one text replacement uses exactly one native Undo"
    );
}
fn forward_changed(active: bool) {
    let (mut h, model, handle, recorder, id, point) = fixture(active);
    let parked = handle.caret();
    let version = model.borrow_untracked().version();
    let body = model.borrow_untracked().block(1).version();
    let other_row = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .row_version(1);
    press(&mut h, point, 2);
    crate::common::dump(&mut h, &format!("f9f-object-double-active{active}")).unwrap();
    assert_eq!(
        recorder.handles.get(),
        1,
        "a real double press must reach the original cell object's renderer"
    );
    assert_eq!(
        recorder.measures.get(),
        2,
        "Changed must remeasure the addressed object exactly once"
    );
    assert!(model.borrow_untracked().version() > version);
    assert_eq!(model.borrow_untracked().block(1).version(), body);
    let cell = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(cell.paras[0].text.object_version(id), Some(1));
    assert_eq!(
        model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .row_version(1),
        other_row
    );
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    assert_eq!(handle.caret(), parked);
    let payload = cell.paras[0].text.object_payload(id).unwrap();
    assert_eq!(
        payload.downcast_ref::<Payload>().unwrap().size.get(),
        Size {
            width: 100.0,
            height: 64.0
        }
    );
}
#[test]
fn cell_object_single_press_from_body_selects_one_character_and_undoes_once() {
    on_main(|| select_and_replace(false));
}
#[test]
fn cell_object_single_press_while_editing_selects_one_character_and_undoes_once() {
    on_main(|| select_and_replace(true));
}
#[test]
fn cell_object_double_press_from_body_forwards_changed_without_moving_body() {
    on_main(|| forward_changed(false));
}
#[test]
fn cell_object_double_press_while_editing_forwards_changed_without_moving_body() {
    on_main(|| forward_changed(true));
}

// Native one-character selection, history and payload lifetime.
fn selected_cell_range(h: &HeadlessHarness<WidgetApp>) -> Option<(usize, usize)> {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .unwrap()
        .cell_text_selection_for_test()
}
fn remove_selected_object(keycode: openapp_platform::Key) {
    let (mut h, model, handle, recorder, id, point) = fixture(true);
    let parked = handle.caret();
    let payload = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .paras[0]
        .text
        .object_payload(id)
        .unwrap();
    let weak = Rc::downgrade(&payload);
    drop(payload);
    let body = model
        .borrow_untracked()
        .paragraph(1)
        .text()
        .as_str()
        .to_owned();
    press(&mut h, point, 1);
    assert_eq!(
        selected_cell_range(&h),
        Some((0, 1)),
        "one original U+FFFC is one native grapheme; canonical story uses three model bytes"
    );
    key(&mut h, keycode);
    let cell = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(cell.flat_text(), "");
    assert_eq!(cell.paras[0].text.objects().count(), 0);
    drop(cell);
    assert!(
        weak.upgrade().is_some(),
        "the ordinary native history retains the removed payload"
    );
    assert_eq!(handle.caret(), parked);
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    assert_eq!(recorder.handles.get(), 0);
    assert!(handle.undo());
    h.tick_until_idle();
    let restored = model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(restored.flat_text(), "\u{fffc}");
    assert_eq!(restored.paras[0].text.objects().next().unwrap().0, id);
    drop(restored);
    assert!(
        !handle.undo(),
        "native deletion creates exactly one undo item"
    );
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(
        model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        ""
    );
    assert_eq!(model.borrow_untracked().paragraph(1).text().as_str(), body);
    assert_eq!(handle.caret(), parked);
    drop(h);
    drop(handle);
    drop(model);
    drop(recorder);
    // ReadSignal owners reclaim their captured model/history at the native V2
    // boundary, not synchronously inside Drop (derived.rs lifetime contract).
    openapp_signals::SignalRuntime::drain_graveyard();
    assert!(
        weak.upgrade().is_none(),
        "payload retires after all native owners and their canonical signal reclaim"
    );
}
#[test]
fn selected_cell_object_delete_is_one_character_with_one_native_undo() {
    on_main(|| remove_selected_object(openapp_platform::Key::Delete));
}
#[test]
fn selected_cell_object_backspace_is_one_character_with_one_native_undo() {
    on_main(|| remove_selected_object(openapp_platform::Key::Backspace));
}
#[test]
fn object_selection_arrow_collapses_to_the_native_character_boundary() {
    on_main(|| {
        let (mut h, model, handle, _, _, point) = fixture(true);
        let parked = handle.caret();
        let version = model.borrow_untracked().version();
        press(&mut h, point, 1);
        assert_eq!(selected_cell_range(&h), Some((0, 1)));
        key(&mut h, openapp_platform::Key::ArrowLeft);
        assert_eq!(selected_cell_range(&h), None);
        let before = handle.caret_rect_signal().peek().unwrap();
        press(&mut h, point, 1);
        assert_eq!(selected_cell_range(&h), Some((0, 1)));
        key(&mut h, openapp_platform::Key::ArrowRight);
        assert_eq!(selected_cell_range(&h), None);
        let after = handle.caret_rect_signal().peek().unwrap();
        assert!((after.origin.x - before.origin.x - 80.0).abs() < 1.0);
        assert_eq!(model.borrow_untracked().version(), version);
        assert_eq!(handle.caret(), parked);
        assert!(!handle.undo());
    });
}

// Native hit companions reuse the existing real cached provisional shape.
fn press_composing_object(requested: usize) {
    let (mut h, model, handle, recorder, id, _) = fixture(true);
    let parked = handle.caret();
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let cell_bounds = |row| {
        tree.nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(row)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap()
    };
    let original_bottom = cell_bounds(0).y1 as f32;
    let table_bottom = cell_bounds(1).y1 as f32;
    key(&mut h, openapp_platform::Key::Home);
    let committed = handle.caret_rect_signal().peek().unwrap();
    let version = model.borrow_untracked().version();
    let candidates: Vec<usize> = if requested == 4 {
        vec![4]
    } else {
        (4..=40).step_by(2).collect()
    };
    let mut chosen = None;
    for prefix in candidates {
        let marked = if requested == 4 {
            "W".repeat(prefix)
        } else {
            "W ".repeat(prefix)
        };
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        let caret = handle.caret_rect_signal().peek().unwrap();
        let point = Point::new(
            caret.origin.x + 40.0,
            caret.origin.y + caret.size.height * 0.5,
        );
        if requested == 4 || (point.y > original_bottom && point.y < table_bottom) {
            chosen = Some((prefix, marked, caret, point));
            break;
        }
    }
    let(prefix,marked,before_object,point)=chosen.expect("actual native provisional object midpoint crosses row0 into the existing next-row table band");
    eprintln!("F9F_PREEDIT_HIT_GEOMETRY words={prefix} modelbytes={} point={point:?} originalbottom={original_bottom} tablebottom={table_bottom}",marked.len());
    assert_eq!(
        recorder.measures.get(),
        1,
        "actual provisional object uses the real shared80px measure cache"
    );
    if requested == 4 {
        assert!(before_object.origin.x > committed.origin.x + 30.0);
    } else {
        assert!(point.y > original_bottom && point.y < table_bottom);
    }
    assert!(point.x >= 0.0 && point.x < 600.0 && point.y >= 0.0 && point.y < 320.0);
    // MouseMove keeps composition provisional: its real hover hit must use
    // the cached preview, before the runtime's MouseDown commit barrier.
    h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(point).build());
    h.tick_until_idle();
    let hit = recorder
        .hover
        .target()
        .expect("actual root hovered at the provisional placeholder");
    assert_eq!(hit.object, Some(id));
    assert_eq!(
        hit.cell,
        Some(CellAddr::new(0, 0)),
        "original owner wins even over the neighboring committed row band"
    );
    assert_eq!(model.borrow_untracked().version(), version);
    assert_eq!(
        model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "\u{fffc}"
    );
    crate::common::dump(&mut h, &format!("f9f-object-provisional-prefix-{prefix}")).unwrap();
    press(&mut h, point, 2);
    assert_eq!(recorder.handles.get(),1,"real doublepress reaches the original object after the existing runtime commit-then-focus boundary");
    let bounds = recorder.bounds.get().unwrap();
    assert!((bounds.origin.x - before_object.origin.x).abs() < 1.0 && bounds.size.width == 80.0);
    assert_eq!(
        model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        format!("{marked}\u{fffc}")
    );
    assert_eq!(
        model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .text
            .object_version(id),
        Some(1)
    );
    assert!(model.borrow_untracked().version() > version);
    assert_eq!(handle.caret(), parked);
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
}
#[test]
fn composing_before_original_object_hits_its_actual_shifted_box() {
    on_main(|| press_composing_object(4));
}
#[test]
fn wrapped_composition_hits_original_object_across_the_committed_row_band() {
    on_main(|| press_composing_object(24));
}

#[path = "f9f_decorated_occlusion_native_originals.rs"]
mod decorated_occlusion;
