//! Existing-API cell-object probes, before any F9f production edit.
#![forbid(unsafe_code)]
use crate::common::{self, on_main};
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint, RecordedParagraph};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{
    Affinity, BlockLayoutKind, BytePos, CellCaret, DocCaret, DocLayoutIndex, DocObjectRenderer,
    DocSelection, ObjectMeasureCtx, ResolvedDocAddress, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, TextLayoutEngine, TextStyle, TABLE_CELL_PADDING,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
use std::{any::Any, cell::RefCell, rc::Rc};
const INK: Color = Color::rgb(170, 31, 223);
struct Formula {
    shaped: RecordedParagraph,
}
#[derive(Clone, Default)]
struct Probe {
    measures: Rc<RefCell<Vec<(f32, f32)>>>,
    paints: Rc<RefCell<usize>>,
}
impl DocObjectRenderer for Probe {
    fn measure(&self, _: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
        self.measures
            .borrow_mut()
            .push((ctx.avail_width, ctx.style.font_size));
        Size {
            width: 80.0,
            height: 64.0,
        }
    }
    fn describe(&self, _: &dyn Any) -> String {
        "equation x² + y²".into()
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let formula = payload
            .downcast_ref::<Formula>()
            .expect("original typed equation payload");
        *self.paints.borrow_mut() += 1;
        ctx.painter.fill_rect(bounds, &Paint::Solid(INK));
        ctx.painter
            .draw_paragraph(&formula.shaped, openapp_geo::space::Point::new(2.0, 2.0));
    }
}
fn formula() -> Rc<dyn Any> {
    Rc::new(Formula {
        shaped: TextLayoutEngine::new()
            .layout(
                "x² + y²",
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                76.0,
                openapp_geo::LayoutDirection::Ltr,
            )
            .recorded(),
    })
}
fn seed() -> (RichDocModel, Probe, Rc<dyn Any>) {
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    let payload = formula();
    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
    cell.paras[0].props.font_size = Some(26.0);
    cell.paras[0]
        .text
        .insert_object(BytePos(0), Rc::clone(&payload));
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    (model, Probe::default(), payload)
}
fn layout(model: &RichDocModel, index: &mut DocLayoutIndex, probe: &Probe) {
    index.relayout_with_renderers(
        model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        300.0,
        None,
        Some(probe),
    );
}
#[test]
fn cell_object_measure_uses_its_effective_style_wrap_and_real_placeholder() {
    let (model, probe, _) = seed();
    let mut index = DocLayoutIndex::new();
    layout(&model, &mut index, &probe);
    assert_eq!(
        *probe.measures.borrow(),
        vec![(150.0 - 2.0 * TABLE_CELL_PADDING, 26.0)],
        "actual cell object renderer must receive the cell context"
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("table")
    };
    let boxes = rows[0].cells[0].paras[0].shaped.placeholder_rects();
    assert_eq!(boxes.len(), 1);
    assert_eq!(
        boxes[0].size,
        Size {
            width: 80.0,
            height: 64.0
        }
    );
    assert!(rows[0].height >= 64.0 + 2.0 * TABLE_CELL_PADDING);
}
#[test]
fn live_cell_object_survives_body_edit_gc_and_table_reshape_in_one_cache() {
    let (mut model, probe, _) = seed();
    let mut index = DocLayoutIndex::new();
    layout(&model, &mut index, &probe);
    layout(&model, &mut index, &probe);
    model.push_paragraph("body addition", RichStyle::plain());
    layout(&model, &mut index, &probe);
    assert!(model.resize_row(0, 0, 100.0));
    layout(&model, &mut index, &probe);
    assert_eq!(
        probe.measures.borrow().len(),
        1,
        "a still-live cell object must not be evicted by the body-only GC walk"
    );
}
fn native() -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    Probe,
) {
    openapp_text::install_default_text_model_registry_factory();
    let (model, probe, _) = seed();
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .object_renderer(probe.clone());
    let handle = area.handle();
    let h = common::MountSpec::new(Size {
        width: 600.0,
        height: 240.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, model, handle, probe)
}
#[test]
fn actual_cell_equation_payload_paints_formula_glyphs_and_colored_ink() {
    on_main(|| {
        let (mut h, _, _, probe) = native();
        common::dump(&mut h, "f9f-original-cell-equation").unwrap();
        assert!(
            *probe.paints.borrow() > 0,
            "the common table painter must invoke the actual typed cell equation renderer"
        );
        let frame = h.snapshot();
        let colored = frame
            .rgba()
            .chunks_exact(4)
            .filter(|p| p[0] == 170 && p[1] == 31 && p[2] == 223 && p[3] == 255)
            .count();
        assert!(
            colored > 100,
            "actual object payload ink must exist in the native cell frame"
        );
    });
}
#[test]
fn handle_inserts_into_live_original_cell_and_undo_keeps_that_story() {
    on_main(|| {
        let (mut h, model, handle, _) = native();
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let rect = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(1)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap();
        h.click_at(Point::new(
            (rect.x0 + rect.width() / 2.0) as f32,
            (rect.y0 + rect.height() / 2.0) as f32,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 1))),
            "the real empty cell was entered before testing insertion"
        );
        let parked = handle.caret();
        let inserted = handle.insert_object(formula());
        h.tick_until_idle();
        common::dump(&mut h, "f9f-original-live-cell-insert").unwrap();
        assert!(
            inserted.is_some(),
            "object insertion must address the live cell instead of refusing it"
        );
        let cell = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 1);
        assert_eq!(cell.paras[0].text.objects().count(), 1);
        assert_eq!(handle.caret(), parked);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 1)))
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 1)
                .flat_text(),
            ""
        );
        assert_eq!(handle.caret(), parked);
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 1)))
        );
        let restored = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 1);
        assert_eq!(
            restored.paras[0].text.objects().next().unwrap().0,
            inserted.unwrap()
        );
        assert_eq!(handle.caret(), parked);
    });
}
#[test]
fn actual_cell_accessibility_describes_the_equation_payload() {
    on_main(|| {
        let (mut h, _, _, _) = native();
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = &tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1;
        let label = cell.label().map(str::to_owned);
        common::dump(&mut h, "f9f-original-cell-equation-ax").unwrap();
        assert_eq!(
            label.as_deref(),
            Some("equation x² + y²"),
            "the real published cell must substitute the object description"
        );
    });
}
fn cell_address(model: &RichDocModel, col: u32, byte: usize) -> openapp_text::DocAddress {
    model
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(0, 0, col, BytePos(byte)),
            affinity: Affinity::Downstream,
        })
        .unwrap()
}
#[test]
fn cell_body_cell_clipboard_preserves_payload_rc_with_fresh_insertion_ids() {
    let (mut model, _, payload) = seed();
    let source = model.block(0).as_table().unwrap().cell_or_default(0, 0);
    let original = source.paras[0].text.objects().next().unwrap().0;
    let slice = model
        .slice_selection(
            DocSelection::new(cell_address(&model, 0, 3))
                .with_anchor(Some(cell_address(&model, 0, 0))),
        )
        .unwrap();
    let body = model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert!(model
        .paste_selection(DocSelection::new(body), &slice)
        .is_some());
    let body_object = model.paragraph(1).text().objects().next().unwrap();
    assert_ne!(body_object.0, original);
    assert!(Rc::ptr_eq(&body_object.2, &payload));
    let target = cell_address(&model, 1, 0);
    assert!(model
        .paste_selection(DocSelection::new(target), &slice)
        .is_some());
    let target = model.block(0).as_table().unwrap().cell_or_default(0, 1);
    let copied = target.paras[0].text.objects().next().unwrap();
    assert_ne!(copied.0, original);
    assert_ne!(copied.0, body_object.0);
    assert!(Rc::ptr_eq(&copied.2, &payload));
}

// New producer API witnesses; join the single whole-F9f proof campaign.
#[test]
fn f9f_producer_addressed_object_replacement_uses_the_same_body_and_cell_story_primitive() {
    let (mut model, _, payload) = seed();
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text("abcd", RichStyle::plain())
    ));
    let selected =
        DocSelection::new(cell_address(&model, 1, 3)).with_anchor(Some(cell_address(&model, 1, 1)));
    let (after, cell_id) = model
        .insert_object_selection(selected, Rc::clone(&payload))
        .unwrap();
    assert!(after.anchor.is_none());
    assert_eq!(
        model
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 1)
            .flat_text(),
        "a\u{fffc}d"
    );
    let at = cell_address(&model, 1, 1);
    let (id, actual) = model.object_at_address(at).unwrap();
    assert_eq!(id, cell_id);
    assert!(Rc::ptr_eq(&actual, &payload));
    model.insert_text(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        "body",
    );
    let body = |byte| {
        model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 1,
                    pos: BytePos(byte),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap()
    };
    let selected = DocSelection::new(body(3)).with_anchor(Some(body(1)));
    let (after, body_id) = model
        .insert_object_selection(selected, Rc::clone(&payload))
        .unwrap();
    assert_ne!(body_id, cell_id);
    assert_eq!(model.paragraph(1).text().as_str(), "b\u{fffc}y");
    assert!(after.anchor.is_none());
}
#[test]
fn f9f_producer_invalid_cross_story_object_insertion_refuses_without_revision_or_payload_change() {
    let (mut model, _, payload) = seed();
    let body = model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let selection = DocSelection::new(body).with_anchor(Some(cell_address(&model, 0, 0)));
    let version = model.version();
    let before = model.full_text();
    assert!(model.insert_object_selection(selection, payload).is_none());
    assert_eq!(model.version(), version);
    assert_eq!(model.full_text(), before);
}
#[test]
fn f9f_producer_cell_object_lookup_and_touch_follow_original_ids_and_refuse_clamped_or_deleted_addresses(
) {
    let (mut model, _, payload) = seed();
    let at = cell_address(&model, 0, 0);
    let (id, actual) = model.object_at_address(at).unwrap();
    assert!(Rc::ptr_eq(&actual, &payload));
    assert!(model.insert_row(0, 0));
    assert_eq!(
        model.object_at_address(at).unwrap().0,
        id,
        "the original row is now ordinal1"
    );
    let body_version = model.block(1).version();
    let row0 = model.block(0).as_table().unwrap().row_version(0);
    let before = model.version();
    assert!(model.touch_object_at_address(at, id));
    assert!(model.version() > before);
    assert_eq!(model.block(1).version(), body_version);
    assert_eq!(model.block(0).as_table().unwrap().row_version(0), row0);
    let live = model.block(0).as_table().unwrap().cell_or_default(1, 0);
    assert_eq!(live.paras[0].text.object_version(id), Some(1));
    let mut clamped = at;
    match &mut clamped {
        openapp_text::DocAddress::Cell { pos, .. } => pos.0 = 1,
        _ => unreachable!(),
    }
    let version = model.version();
    assert!(model.object_at_address(clamped).is_none());
    assert!(!model.touch_object_at_address(clamped, id));
    assert!(!model.touch_object_at_address(at, openapp_text::ObjectId::new(id.raw() + 10000)));
    assert_eq!(model.version(), version);
    assert!(model.delete_row(0, 1));
    let version = model.version();
    assert!(model.object_at_address(at).is_none());
    assert!(!model.touch_object_at_address(at, id));
    assert_eq!(model.version(), version);
}

#[test]
fn f9f_producer_native_body_wrapper_keeps_payload_and_one_undo() {
    on_main(|| {
        let (mut h, model, handle, probe) = native();
        let parked = handle.caret();
        let payload = formula();
        let id = handle
            .insert_object(Rc::clone(&payload))
            .expect("ordinary body insertion stays accepted");
        h.tick_until_idle();
        let object = model
            .borrow_untracked()
            .paragraph(1)
            .text()
            .objects()
            .next()
            .unwrap();
        assert_eq!(object.0, id);
        assert!(Rc::ptr_eq(&object.2, &payload));
        assert!(
            *probe.paints.borrow() > 0,
            "existing body renderer still paints the real formula"
        );
        common::dump(&mut h, "f9f-producer-body-insert").unwrap();
        assert_eq!(handle.active_cell(), None);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(model.borrow_untracked().paragraph(1).text().as_str(), "");
        assert_eq!(handle.caret(), parked);
        assert!(!handle.undo());
    });
}

// Post-shaping F9f regressions, included in the one F9f proof plan.
#[test]
fn cell_gc_does_not_confuse_shared_live_occurrences_with_unique_cache_slots() {
    let (mut model, probe, _) = seed();
    let shared = model.block(0).as_table().unwrap().cell_or_default(0, 0);
    // Build eight live occurrences of one stored ObjectId (public cell cloning
    // preserves StyledString identity, as it must for native history).
    for _ in 2..8 {
        assert!(model.insert_col(0, model.block(0).as_table().unwrap().cols()));
    }
    for col in 1..8 {
        assert!(model.set_table_cell(0, CellAddr::new(0, col), shared.clone()));
    }
    for _ in 0..4 {
        model.insert_object(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            formula(),
        );
    }
    let mut index = DocLayoutIndex::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    index.relayout_with_renderers(&model, &style, 800.0, None, Some(&probe));
    assert_eq!(
        index.object_measure_count(),
        5,
        "one shared cell ID and four body IDs"
    );
    assert_eq!(
        probe.measures.borrow().len(),
        5,
        "equal cell contexts share the one native measure cache"
    );
    model.delete_range(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        DocCaret {
            block: 1,
            pos: BytePos(12),
        },
    );
    index.relayout_with_renderers(&model, &style, 800.0, None, Some(&probe));
    assert_eq!(
        index.object_measure_count(),
        1,
        "eight live occurrences cannot mask four retired cache slots"
    );
    assert!(model.resize_row(0, 0, 100.0));
    index.relayout_with_renderers(&model, &style, 800.0, None, Some(&probe));
    assert_eq!(
        probe.measures.borrow().len(),
        5,
        "the retained live object remains a real cache hit"
    );
}
#[test]
fn cell_object_width_and_paragraph_style_change_remeasure_the_real_context() {
    let (mut model, probe, _) = seed();
    let mut index = DocLayoutIndex::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    index.relayout_with_renderers(&model, &style, 300.0, None, Some(&probe));
    index.relayout_with_renderers(&model, &style, 400.0, None, Some(&probe));
    let mut cell = model.block(0).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].props.font_size = Some(32.0);
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    index.relayout_with_renderers(&model, &style, 400.0, None, Some(&probe));
    assert_eq!(
        *probe.measures.borrow(),
        vec![(138.0, 26.0), (188.0, 26.0), (188.0, 32.0)]
    );
}

// Unapplied F9f additional existing-API oracles, before shared shape activation.
#[test]
fn cell_object_own_character_run_style_overrides_paragraph_style() {
    use openapp_text::StyledTextModel as _;
    let (mut model, probe, _) = seed();
    let mut cell = model.block(0).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].text.set_style(
        BytePos(0)..BytePos(3),
        RichStyle::plain().with_font_size(Some(40.0)),
    );
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    let mut index = DocLayoutIndex::new();
    layout(&model, &mut index, &probe);
    assert_eq!(
        *probe.measures.borrow(),
        vec![(138.0, 40.0)],
        "measure receives the object's own40px run, above paragraph26px and base14px"
    );
    let before = model
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .paras[0]
        .text
        .objects()
        .next()
        .unwrap()
        .0;
    let mut cell = model.block(0).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].props.font_size = Some(32.0);
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    layout(&model, &mut index, &probe);
    assert_eq!(
        probe.measures.borrow().len(),
        1,
        "resolved object context is unchanged by an overridden paragraph size"
    );
    assert_eq!(
        model
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .text
            .objects()
            .next()
            .unwrap()
            .0,
        before
    );
}
struct CellBaselinePayload(Option<f32>);
struct CellBaselineRenderer;
impl DocObjectRenderer for CellBaselineRenderer {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 30.0,
            height: 20.0,
        }
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        payload.downcast_ref::<CellBaselinePayload>().unwrap().0
    }
    fn paint(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}
#[test]
fn cell_object_internal_baselines_share_the_surrounding_text_baseline() {
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
    cell.paras[0]
        .text
        .insert_object(BytePos(0), Rc::new(CellBaselinePayload(None)));
    cell.paras[0]
        .text
        .insert_object(BytePos(3), Rc::new(CellBaselinePayload(Some(8.0))));
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(
        &model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        300.0,
        None,
        Some(&CellBaselineRenderer),
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("table")
    };
    let boxes = rows[0].cells[0].paras[0].shaped.placeholder_rects();
    assert_eq!(boxes.len(), 2);
    assert!(
        (boxes[1].origin.y - boxes[0].origin.y - 8.0).abs() < 0.01,
        "co-located actual native boxes differ by the reported internal baseline"
    );
}

#[test]
fn composing_after_a_real_cell_object_preserves_its_placeholder_and_one_story() {
    on_main(|| {
        let (mut h, model, handle, probe) = native();
        assert_eq!(
            probe.measures.borrow().len(),
            1,
            "precondition: committed cell object really measured before testing provisional shape"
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
            (bounds.x0 + 100.0) as f32,
            (bounds.y0 + 15.0) as f32,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::End,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        let parked = handle.caret();
        let version = model.borrow_untracked().version();
        let original = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .text
            .objects()
            .next()
            .unwrap()
            .0;
        let before = handle
            .caret_rect_signal()
            .peek()
            .expect("committed caret after measured original object");
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((0, 0)),
        });
        h.tick_until_idle();
        let during = handle
            .caret_rect_signal()
            .peek()
            .expect("actual provisional caret after same object");
        common::dump(&mut h, "f9f-cell-object-preedit-at-original-end").unwrap();
        assert_eq!(model.borrow_untracked().version(), version);
        assert_eq!(handle.caret(), parked);
        assert_eq!(
            probe.measures.borrow().len(),
            1,
            "unchanged object context hits the single committed measure cache during composition"
        );
        assert!((before.origin.x-during.origin.x).abs()<1.0,
        "preedit starts after the same real80px placeholder, not a raw replacement glyph: committed={before:?}, provisional={during:?}");
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick_until_idle();
        assert_eq!(handle.caret_rect_signal().peek(), Some(before));
        assert_eq!(model.borrow_untracked().version(), version);
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "n".into() });
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "\u{fffc}n"
        );
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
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
        assert_eq!(cell.paras[0].text.objects().next().unwrap().0, original);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(handle.caret(), parked);
    });
}

#[path = "f9f_ax.rs"]
mod object_ax;
