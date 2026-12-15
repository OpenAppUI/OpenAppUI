//! Native visual-line insertion/move consumers over the shared geometry owner.
#![forbid(unsafe_code)]
use openapp_geo::space::{Committed, Point};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{
    Affinity, AnchorGravity, AnchorState, BlockId, BytePos, DocAddress, DocCaret,
    DocTransactionError, ParagraphProps, RichDocModel, RichStyle, SharedRichDocModel,
    StyledTextModel as _, TextModel as _,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, DocLineTarget, DocLineTargetError, RichDocAreaHandle};
use std::rc::Rc;
type Harness = HeadlessHarness<WidgetApp>;
fn at(block: usize, byte: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(byte),
    }
}
fn seed() -> (RichDocModel, BlockId) {
    let mut d = RichDocModel::new();
    d.insert_text(DocCaret::start(), "First line\nSecond line\nThird line");
    let id = d.push_embed(Rc::new(71_u32));
    d.push_paragraph("Third paragraph.", RichStyle::plain());
    (d, id)
}
fn mount(
    d: RichDocModel,
    width: f32,
    paged: bool,
    zoom: f32,
    read_only: bool,
    disabled: bool,
) -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    let m = SharedRichDocModel::new(d);
    let area = rich_doc_area_shared(m.clone())
        .font_size(16.0)
        .paged(paged)
        .page_zoom(zoom)
        .read_only(read_only)
        .disabled(disabled);
    let handle = area.handle();
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width,
        height: 600.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, m, handle)
}
// Read placed native block fragments, then scan occupied bands. This does not
// reshape source text or guess line heights/bytes in an application mapper.
fn target(handle: &RichDocAreaHandle, block: BlockId, byte: usize) -> DocLineTarget {
    for fragment in handle.block_rects(block) {
        let x = fragment.rect.origin.x + fragment.rect.size.width * 0.5;
        let start = fragment.rect.origin.y.max(0.0).floor() as usize;
        let end = (fragment.rect.origin.y + fragment.rect.size.height)
            .min(599.0)
            .ceil() as usize;
        for y in start..end {
            if let Some(t) =
                handle.line_insertion_target_at(Point::<Committed>::new(x, y as f32 + 0.25))
                && t.block() == block
                && t.byte() == BytePos(byte)
            {
                return t;
            }
        }
    }
    panic!("native occupied boundary {block:?}/{byte} missing")
}
fn frame(h: &mut Harness, name: &str) {
    h.tick_until_idle();
    openapp_widgets_testkit::dump(h, name).unwrap();
}

#[test]
fn g138_actual_point_moves_original_image_and_restores_selected_session_in_one_undo() {
    openapp_widgets_testkit::on_main(|| {
        let (d, id) = seed();
        let body = d.block(0).id();
        let payload = d.block(1).as_embed().unwrap().payload().clone();
        let (mut h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        let t = target(&handle, body, 11);
        assert_eq!(t.page_column(), None);
        assert!(t.line_rect().size.height > 0.0);
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let before = handle.edit_state();
        let original = m.borrow_untracked().full_text();
        frame(&mut h, "f8-line-g138-before");
        assert!(handle.move_block_to_line(id, &t).unwrap().changed);
        let after = handle.edit_state();
        {
            let d = m.borrow_untracked();
            assert_eq!(d.block_count(), 4);
            assert_eq!(d.paragraph(0).text().as_str(), "First line\n");
            assert_eq!(d.block(0).id(), body);
            assert_eq!(d.block(1).id(), id);
            assert!(Rc::ptr_eq(
                d.block(1).as_embed().unwrap().payload(),
                &payload
            ));
            assert_eq!(d.paragraph(2).text().as_str(), "Second line\nThird line");
            assert_eq!(d.paragraph(3).text().as_str(), "Third paragraph.");
        }
        assert_eq!(handle.selected_block(), Some(1));
        frame(&mut h, "f8-line-g138-moved");
        assert!(handle.undo());
        assert_eq!(m.borrow_untracked().full_text(), original);
        assert_eq!(handle.edit_state(), before);
        frame(&mut h, "f8-line-g138-undo");
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(handle.edit_state(), after);
        assert_eq!(m.borrow_untracked().block_count(), 4);
    });
}

#[test]
fn split_preserves_native_props_runs_inline_identity_and_anchor_transforms() {
    openapp_widgets_testkit::on_main(|| {
        let (mut d, id) = seed();
        let body = d.block(0).id();
        let props = ParagraphProps::default()
            .with_font_size(Some(22.0))
            .with_line_spacing(1.4);
        d.set_paragraph_props(0, props);
        d.set_run_format(at(0, 11), at(0, 17), openapp_text::RunFormat::Bold, true);
        let payload: Rc<dyn std::any::Any> = Rc::new(94_u32);
        let (_, object) = d.insert_object(at(0, 18), payload.clone());
        let address = DocAddress::Document {
            block: body,
            pos: BytePos(15),
            affinity: Affinity::Downstream,
        };
        let anchor = d.create_anchor(address, AnchorGravity::After).unwrap();
        let (_h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        let t = target(&handle, body, 11);
        assert!(handle.move_block_to_line(id, &t).unwrap().changed);
        {
            let d = m.borrow_untracked();
            let suffix = d.paragraph(2);
            assert_eq!(d.paragraph(0).props(), props);
            assert_eq!(suffix.props(), props);
            assert!(suffix
                .text()
                .runs_in(BytePos(0)..BytePos(6))
                .all(|(_, s)| s.bold));
            let actual = suffix.text().objects().next().unwrap();
            assert_eq!(actual.0, object);
            assert_eq!(actual.1, BytePos(7));
            assert!(Rc::ptr_eq(&actual.2, &payload));
            assert_eq!(
                d.anchor(anchor),
                Some(AnchorState::Attached(DocAddress::Document {
                    block: suffix.id(),
                    pos: BytePos(4),
                    affinity: Affinity::Downstream
                }))
            );
        }
        assert!(handle.undo());
        assert_eq!(
            m.borrow_untracked().anchor(anchor),
            Some(AnchorState::Attached(address))
        );
        assert_eq!(
            m.borrow_untracked()
                .paragraph(0)
                .text()
                .objects()
                .next()
                .unwrap()
                .0,
            object
        );
        assert!(!handle.undo());
    });
}

#[test]
fn edges_reorder_embed_or_table_without_empty_paragraphs_and_adjacent_noops_keep_history() {
    openapp_widgets_testkit::on_main(|| {
        for table in [false, true] {
            for end in [false, true] {
                let (mut d, id) = seed();
                let id = if table {
                    d.push_table(1, 1);
                    d.block(3).id()
                } else {
                    id
                };
                let body = d.block(0).id();
                let count = d.block_count();
                let byte = if end {
                    d.paragraph(0).text().len().0
                } else {
                    0
                };
                let (_h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
                let t = target(&handle, body, byte);
                let first = handle.move_block_to_line(id, &t).unwrap();
                assert_eq!(m.borrow_untracked().block_count(), count);
                assert_eq!(
                    m.borrow_untracked().blocks().position(|b| b.id() == id),
                    Some(usize::from(end)),
                    "first edge command moves the original atomic to its actual destination"
                );
                let next = target(&handle, body, byte);
                let revision = m.revision();
                let state = handle.edit_state();
                assert!(!handle.move_block_to_line(id, &next).unwrap().changed);
                assert_eq!(m.revision(), revision);
                assert_eq!(handle.edit_state(), state);
                if first.changed {
                    assert!(handle.undo());
                    assert!(!handle.undo());
                } else {
                    assert!(!handle.undo());
                }
            }
        }
    });
}

#[test]
fn native_soft_wrap_supplies_utf8_boundary_without_an_app_shaper() {
    openapp_widgets_testkit::on_main(|| {
        let mut d = RichDocModel::new();
        let text = "alpha βeta a\u{301} gamma שלום delta epsilon zeta eta theta";
        d.insert_text(DocCaret::start(), text);
        let body = d.block(0).id();
        let id = d.push_embed(Rc::new(1_u32));
        d.push_paragraph("tail", RichStyle::plain());
        let (_h, m, handle) = mount(d, 170.0, false, 1.0, false, false);
        let mut found = None;
        for y in 16..300 {
            if let Some(t) = handle.line_insertion_target_at(Point::new(40.0, y as f32 + 0.25))
                && t.block() == body
                && t.byte().0 > 0
                && t.byte().0 < text.len()
            {
                found = Some(t);
                break;
            }
        }
        let t = found.expect("real native soft wrap");
        let byte = t.byte().0;
        assert!(text.is_char_boundary(byte));
        assert!(!text.contains('\n'));
        assert!(handle.move_block_to_line(id, &t).unwrap().changed);
        let d = m.borrow_untracked();
        assert_eq!(d.paragraph(0).text().as_str(), &text[..byte]);
        assert_eq!(d.paragraph(2).text().as_str(), &text[byte..]);
    });
}

#[test]
fn stale_revision_and_resize_refuse_without_consuming_prior_redo_or_session() {
    openapp_widgets_testkit::on_main(|| {
        let (d, id) = seed();
        let body = d.block(0).id();
        let (mut h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        let old = target(&handle, body, 11);
        assert!(
            handle
                .transaction(m.revision(), |d, _| {
                    d.insert_text(DocCaret::start(), "x");
                    Ok::<_, ()>(())
                })
                .unwrap()
                .changed
        );
        assert!(handle.undo());
        let version = m.revision();
        let state = handle.edit_state();
        assert!(matches!(
            handle.move_block_to_line(id, &old),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.redo());
        assert!(handle.undo());
        let t = target(&handle, body, 11);
        h.resize(Size {
            width: 500.0,
            height: 600.0,
        });
        h.tick_until_idle();
        let state = handle.edit_state();
        let text = m.borrow_untracked().full_text();
        assert!(matches!(
            handle.move_block_to_line(id, &t),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        assert_eq!(handle.edit_state(), state);
        assert_eq!(m.borrow_untracked().full_text(), text);
        assert!(handle.redo());
    });
}

#[test]
fn foreign_editor_invalid_source_borrow_and_edit_gates_refuse_before_mutation() {
    openapp_widgets_testkit::on_main(|| {
        let (d, id) = seed();
        let body = d.block(0).id();
        let (_h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        let t = target(&handle, body, 11);
        let other = rich_doc_area_shared(m.clone()).handle();
        assert!(matches!(
            other.move_block_to_line(id, &t),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        assert!(matches!(
            handle.move_block_to_line(body, &t),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::InvalidSource
            ))
        ));
        let revision = m.revision();
        let state = handle.edit_state();
        {
            let guard = m.borrow_mut();
            assert!(matches!(
                handle.move_block_to_line(id, &t),
                Err(DocTransactionError::Borrowed)
            ));
            assert_eq!(guard.block(1).id(), id);
        }
        assert_eq!(m.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert!(!handle.undo());
        for disabled in [false, true] {
            let (d, id) = seed();
            let body = d.block(0).id();
            let (_h, m, handle) = mount(d, 640.0, false, 1.0, !disabled, disabled);
            let t = target(&handle, body, 11);
            let revision = m.revision();
            assert!(matches!(
                handle.move_block_to_line(id, &t),
                Err(DocTransactionError::EditDenied)
            ));
            assert_eq!(m.revision(), revision);
            assert!(!handle.undo());
        }
    });
}

#[test]
fn pending_continuous_zoom_keeps_target_but_actual_paged_zoom_invalidates_it() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            let (d, id) = seed();
            let body = d.block(0).id();
            let (_h, m, handle) = mount(d, 640.0, paged, 1.0, false, false);
            let t = target(&handle, body, 11);
            handle.set_page_zoom(1.5);
            let result = handle.move_block_to_line(id, &t);
            if paged {
                assert!(matches!(
                    result,
                    Err(DocTransactionError::Rejected(
                        DocLineTargetError::StaleLayout
                    ))
                ));
                assert!(!handle.undo());
            } else {
                assert!(result.unwrap().changed);
                assert_eq!(m.borrow_untracked().block_count(), 4);
                assert!(handle.undo());
            }
        }
    });
}

#[test]
fn live_cell_body_move_undo_restores_original_table_story_and_grid_mode_refuses() {
    openapp_widgets_testkit::on_main(|| {
        for grid in [false, true] {
            let (mut h, m, handle, root) = super::rda_wave_a_story_session::mounted_cell_with_seed(
                Some(("cell", RichStyle::plain())),
                "",
            );
            if grid {
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Escape,
                        modifiers: openapp_platform::Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick_until_idle();
                let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::RichDocArea>()
                    .unwrap();
                assert!(area.editing_cell_for_test().peek().is_none());
                assert!(!area.cell_selection_for_test().rects().is_empty());
            }
            let body = m.borrow_untracked().block(0).id();
            let table = m.borrow_untracked().block(1).id();
            let t = target(&handle, body, 0);
            let before = handle.edit_state();
            let version = m.revision();
            let result = handle.move_block_to_line(table, &t);
            if grid {
                assert!(matches!(
                    result,
                    Err(DocTransactionError::Rejected(
                        DocLineTargetError::InvalidSelection
                    ))
                ));
                assert_eq!(m.revision(), version);
                assert_eq!(handle.edit_state(), before);
                assert!(!handle.undo());
            } else {
                assert!(result.unwrap().changed);
                assert_eq!(handle.active_cell(), None);
                assert!(handle.undo());
                assert_eq!(handle.edit_state(), before);
                assert_eq!(
                    handle.active_cell(),
                    Some((
                        handle.block_id_for_test(1),
                        openapp_model::CellAddr::new(0, 0)
                    ))
                );
                assert!(!handle.undo());
            }
        }
    });
}

#[test]
fn nonfinite_exterior_atomic_gaps_and_borrowed_pagination_do_not_invent_targets() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            let (d, id) = seed();
            let body = d.block(0).id();
            let (_h, m, handle) = mount(d, 640.0, paged, 1.0, false, false);
            for point in [
                Point::new(f32::NAN, 20.0),
                Point::new(20.0, f32::INFINITY),
                Point::new(-1.0, 20.0),
                Point::new(20.0, -1.0),
                Point::new(641.0, 20.0),
                Point::new(20.0, 601.0),
            ] {
                assert!(handle.line_insertion_target_at(point).is_none());
            }
            let atom = handle.block_rects(id)[0].rect;
            assert!(handle
                .line_insertion_target_at(Point::new(
                    atom.origin.x + atom.size.width * 0.5,
                    atom.origin.y + atom.size.height * 0.5
                ))
                .is_none());
            let t = target(&handle, body, 11);
            let state = handle.edit_state();
            let revision = m.revision();
            if paged {
                handle
                    .with_page_layout(|_| {
                        let point =
                            Point::new(t.line_rect().origin.x + 2.0, t.line_rect().origin.y + 2.0);
                        assert!(handle.line_insertion_target_at(point).is_none());
                        assert!(matches!(
                            handle.move_block_to_line(id, &t),
                            Err(DocTransactionError::Rejected(
                                DocLineTargetError::StaleLayout
                            ))
                        ));
                    })
                    .unwrap();
            }
            assert_eq!(m.revision(), revision);
            assert_eq!(handle.edit_state(), state);
            assert!(!handle.undo());
        }
    });
}

#[test]
fn actual_composition_and_pointer_gesture_refuse_without_cancelling_native_input() {
    openapp_widgets_testkit::on_main(|| {
        for ime in [false, true] {
            let (d, id) = seed();
            let body = d.block(0).id();
            let (mut h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
            let t = target(&handle, body, 11);
            let point = Point::new(t.line_rect().origin.x + 12.0, t.line_rect().origin.y + 2.0);
            h.click_at(point);
            h.tick_until_idle();
            if ime {
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: "native composition".into(),
                    cursor: Some((18, 18)),
                });
            } else {
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: point,
                        button: openapp_platform::MouseButton::Left,
                        modifiers: openapp_platform::Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            }
            h.tick_until_idle();
            let revision = m.revision();
            let state = handle.edit_state();
            let text = m.borrow_untracked().full_text();
            assert!(matches!(
                handle.move_block_to_line(id, &t),
                Err(DocTransactionError::Rejected(DocLineTargetError::InputBusy))
            ));
            assert_eq!(m.revision(), revision);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(m.borrow_untracked().full_text(), text);
            assert!(!handle.undo());
            if ime {
                let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::RichDocArea>()
                    .unwrap();
                assert_eq!(area.preedit_for_test().unwrap().0, "native composition");
            } else {
                h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
                h.tick_until_idle();
                assert!(handle.move_block_to_line(id, &t).unwrap().changed);
                assert!(handle.undo());
            }
        }
    });
}

#[test]
fn real_continuation_page_column_zoom_and_rtl_receipts_resolve_the_original_body() {
    openapp_widgets_testkit::on_main(|| {
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let mut d = RichDocModel::new();
                    let lines: Vec<_> = (0..28).map(|i| format!("א{i:02}\n")).collect();
                    let text = lines.concat();
                    d.insert_text(DocCaret::start(), &text);
                    let body = d.block(0).id();
                    let id = d.push_embed(Rc::new(19_u32));
                    d.push_paragraph("tail", RichStyle::plain());
                    assert!(d.set_page_setup(
                        (openapp_text::PageSetup::default())
                            .with_column_rule(None)
                            .with_columns(Default::default())
                            .with_page_width(250.0)
                            .with_page_height(130.0)
                            .with_margin_top(10.0)
                            .with_margin_bottom(10.0)
                            .with_margin_left(10.0)
                            .with_margin_right(10.0)
                            .with_column_count(columns)
                            .with_column_gap(10.0)
                    ));
                    let (mut h, m, handle) = mount(d, 640.0, true, zoom, false, false);
                    h.app_mut().set_layout_direction(
                        openapp_platform::WindowId::MAIN,
                        if rtl {
                            openapp_geo::LayoutDirection::Rtl
                        } else {
                            openapp_geo::LayoutDirection::Ltr
                        },
                    );
                    h.tick_until_idle();
                    let placed = handle
                        .with_page_layout(|layout| {
                            let mut out = Vec::new();
                            for (page, assignment) in layout.pages().iter().enumerate() {
                                for slice in &assignment.slices {
                                    if slice.block == body {
                                        out.push((page, slice.column, slice.first_line));
                                    }
                                }
                            }
                            out
                        })
                        .unwrap();
                    let fragments = handle.block_rects(body);
                    assert_eq!(fragments.len(), placed.len());
                    let index = placed
                        .iter()
                        .position(|&(p, c, _)| p == 1 && c == columns - 1)
                        .expect("actual second-page/column placement");
                    let (page, column, first) = placed[index];
                    let expected_byte = lines.iter().take(first).map(String::len).sum::<usize>();
                    let rect = fragments[index].rect;
                    let point =
                        Point::new(rect.origin.x + rect.size.width * 0.5, rect.origin.y + 0.5);
                    assert!(point.y < 600.0, "selected actual continuation visible");
                    let t = handle
                        .line_insertion_target_at(point)
                        .expect("occupied actual continuation line");
                    assert_eq!(t.block(), body);
                    assert_eq!(t.byte(), BytePos(expected_byte));
                    assert_eq!(t.page_column(), Some((page, column)));
                    assert!(
                        t.line_rect().origin.y <= point.y
                            && point.y < t.line_rect().origin.y + t.line_rect().size.height
                    );
                    let caption = format!("f8-line-paged-c{columns}-z{zoom}-rtl{rtl}");
                    frame(&mut h, &format!("{caption}-before"));
                    assert!(handle.move_block_to_line(id, &t).unwrap().changed);
                    assert_eq!(
                        m.borrow_untracked().paragraph(0).text().as_str(),
                        &text[..expected_byte]
                    );
                    assert_eq!(
                        m.borrow_untracked().paragraph(2).text().as_str(),
                        &text[expected_byte..]
                    );
                    frame(&mut h, &format!("{caption}-moved"));
                    if columns == 2 && zoom == 1.0 && !rtl {
                        let warm = h.framebuffer_rgba();
                        let state = handle.edit_state();
                        let revision = m.revision();
                        let setup = m.borrow_untracked().page_setup();
                        h.faults().force_full_clear_next();
                        h.tick();
                        assert!(
                            h.last_frame_was_full_clear(),
                            "actual full-clear control painted"
                        );
                        let full = h.framebuffer_rgba();
                        openapp_widgets_testkit::dump(
                            &mut h,
                            "f8-line-matrix-column-after-full-clear",
                        )
                        .unwrap();
                        assert_eq!(m.revision(), revision);
                        assert_eq!(handle.edit_state(), state);
                        let before = native_page_body_ink(&warm, &handle, setup.clone());
                        let after = native_page_body_ink(&full, &handle, setup);
                        assert!(
                            before.len() > 50 && after.len() > 50,
                            "actual native glyph ink before and after full clear"
                        );
                        if let Some(out) = openapp_env::var_os("OPENAPP_DUMP_DIR") {
                            std::fs::write(std::path::PathBuf::from(out).join("f8-line-matrix-full-clear-comparison.json"),format!("{{\"before_dark_pixels\":{},\"after_dark_pixels\":{},\"equal\":{}}}\n",before.len(),after.len(),before==after)).unwrap();
                        }
                        assert!(before==after,"incremental column move ink must match the same native frame after a full clear: before={}, after={}",before.len(),after.len());
                    }
                    assert!(handle.undo());
                    assert_eq!(m.borrow_untracked().paragraph(0).text().as_str(), text);
                    frame(&mut h, &format!("{caption}-undo"));
                    assert!(!handle.undo());
                }
            }
        }
    });
}

#[test]
fn immutable_target_does_not_retain_the_editor_or_original_atomic_payload() {
    openapp_widgets_testkit::on_main(|| {
        let payload: Rc<dyn std::any::Any> = Rc::new(57_u32);
        let weak = Rc::downgrade(&payload);
        let mut d = RichDocModel::new();
        d.insert_text(DocCaret::start(), "First line\nSecond line\nThird line");
        let body = d.block(0).id();
        d.push_embed(payload);
        d.push_paragraph("tail", RichStyle::plain());
        let (h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        let t = target(&handle, body, 11);
        drop(h);
        drop(handle);
        drop(m);
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(
            weak.upgrade().is_none(),
            "target must not own editor/history/model/payload resources"
        );
        assert_eq!(t.block(), body);
        assert_eq!(t.byte(), BytePos(11));
    });
}

struct ChangingLineEmbed {
    height: Rc<std::cell::Cell<f32>>,
    no_reuse: bool,
}
impl openapp_text::DocEmbedRenderer for ChangingLineEmbed {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (
            std::any::TypeId::of::<Self>(),
            if self.no_reuse {
                u64::MAX
            } else {
                self.height.get().to_bits() as u64
            },
        )
    }
    fn measure(&self, _: &dyn std::any::Any, _: f32) -> f32 {
        self.height.get()
    }
    fn paint(
        &self,
        _: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(21, 80, 190)),
        );
    }
}
#[test]
fn actual_renderer_configuration_change_and_no_reuse_key_cannot_validate_old_target() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            for no_reuse in [false, true] {
                let height = Rc::new(std::cell::Cell::new(40.0));
                let mut d = RichDocModel::new();
                let id = d.push_embed(Rc::new(19_u32));
                let body = d.push_paragraph_with_breaks(
                    "First line\nSecond line\nThird line",
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve,
                );
                d.push_paragraph("tail", RichStyle::plain());
                let m = SharedRichDocModel::new(d);
                let area = rich_doc_area_shared(m.clone())
                    .font_size(16.0)
                    .paged(paged)
                    .embed_renderer(ChangingLineEmbed {
                        height: height.clone(),
                        no_reuse,
                    });
                let handle = area.handle();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 640.0,
                    height: 600.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                let old = target(&handle, body, 11);
                let version = m.revision();
                let state = handle.edit_state();
                if !no_reuse {
                    height.set(80.0);
                }
                assert!(matches!(
                    handle.move_block_to_line(id, &old),
                    Err(DocTransactionError::Rejected(
                        DocLineTargetError::StaleLayout
                    ))
                ));
                assert_eq!(m.revision(), version);
                assert_eq!(handle.edit_state(), state);
                assert!(!handle.undo());
                if !no_reuse {
                    let fresh = target(&handle, body, 11);
                    assert!(
                        (fresh.line_rect().origin.y - old.line_rect().origin.y - 40.0).abs() < 0.01
                    );
                    frame(&mut h, &format!("f8-line-resource-paged{paged}"));
                    assert!(handle.move_block_to_line(id, &fresh).unwrap().changed);
                    assert!(handle.undo());
                    assert_eq!(handle.edit_state(), state);
                }
            }
        }
    });
}

fn install_line_target_font(candidates: &[&str]) {
    let bytes = candidates
        .iter()
        .find_map(|name| openapp_paint::test_support::fixtures::host_font_bytes(name))
        .expect("actual host font fixture");
    let font = openapp_text::Font::from_bytes(&bytes).expect("actual decoded native font");
    let mut collection = openapp_text::FontCollection::new();
    collection.register_font(&font, "F8NativeFont");
    assert!(openapp_text::install_font_collection(&collection));
}
#[test]
fn actual_late_font_install_refuses_held_body_target_without_document_edit() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            install_line_target_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
            let (mut d, id) = seed();
            let body = d.block(0).id();
            let length = d.paragraph(0).len().0;
            d.set_run_font_family(at(0, 0), at(0, length), Some("F8NativeFont".into()));
            let (_h, m, handle) = mount(d, 640.0, paged, 1.0, false, false);
            let old = target(&handle, body, 11);
            let version = m.revision();
            let state = handle.edit_state();
            let generation = openapp_text::font_install_generation();
            install_line_target_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
            assert!(openapp_text::font_install_generation() > generation);
            assert!(matches!(
                handle.move_block_to_line(id, &old),
                Err(DocTransactionError::Rejected(
                    DocLineTargetError::StaleLayout
                ))
            ));
            assert_eq!(m.revision(), version);
            assert_eq!(handle.edit_state(), state);
            assert!(!handle.undo());
            let fresh = target(&handle, body, 11);
            assert!(handle.move_block_to_line(id, &fresh).unwrap().changed);
            assert!(handle.undo());
        }
    });
}

#[test]
fn paged_column_move_incremental_body_ink_matches_a_cold_native_document() {
    openapp_widgets_testkit::on_main(|| {
        let mut d = RichDocModel::new();
        let text = (0..28).map(|i| format!("א{i:02}\n")).collect::<String>();
        d.insert_text(DocCaret::start(), &text);
        let body = d.block(0).id();
        let id = d.push_embed(Rc::new(19_u32));
        d.push_paragraph("tail", RichStyle::plain());
        let setup = (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(250.0)
            .with_page_height(130.0)
            .with_margin_top(10.0)
            .with_margin_bottom(10.0)
            .with_margin_left(10.0)
            .with_margin_right(10.0)
            .with_column_count(2)
            .with_column_gap(10.0);
        assert!(d.set_page_setup(setup.clone()));
        let (mut h, m, handle) = mount(d, 640.0, true, 1.0, false, false);
        let byte = (0..15).map(|i| format!("א{i:02}\n").len()).sum::<usize>();
        let placed = handle
            .with_page_layout(|layout| {
                let mut out = Vec::new();
                for (page, assignment) in layout.pages().iter().enumerate() {
                    for slice in &assignment.slices {
                        if slice.block == body {
                            out.push((page, slice.column));
                        }
                    }
                }
                out
            })
            .unwrap();
        let position = placed.iter().position(|&place| place == (1, 1)).unwrap();
        let band = handle.block_rects(body)[position].rect;
        let t = handle
            .line_insertion_target_at(Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + 0.5,
            ))
            .unwrap();
        assert_eq!(t.byte(), BytePos(byte));
        assert_eq!(t.page_column(), Some((1, 1)));
        assert!(handle.move_block_to_line(id, &t).unwrap().changed);
        assert_eq!(
            m.borrow_untracked().paragraph(0).text().as_str(),
            &text[..byte]
        );
        assert_eq!(
            m.borrow_untracked().paragraph(2).text().as_str(),
            &text[byte..]
        );
        frame(&mut h, "f8-line-column-warm-native");
        let warm = h.framebuffer_rgba();
        let state = handle.edit_state();
        let revision = m.revision();
        let document = m.borrow_untracked().clone();
        let (mut cold, copy, cold_handle) = mount(document, 640.0, true, 1.0, false, false);
        let index = copy
            .borrow_untracked()
            .blocks()
            .position(|b| b.id() == id)
            .unwrap();
        assert!(cold_handle.select_block(cold_handle.block_id_for_test(index)));
        frame(&mut cold, "f8-line-column-cold-native");
        assert_eq!(cold_handle.edit_state(), state);
        assert_eq!(
            copy.borrow_untracked().full_text(),
            m.borrow_untracked().full_text()
        );
        assert_eq!(m.revision(), revision);
        let fresh = cold.framebuffer_rgba();
        let pages = handle.page_count().unwrap();
        assert_eq!(cold_handle.page_count(), Some(pages));
        let mut warm_ink = Vec::new();
        let mut cold_ink = Vec::new();
        for page in 0..pages {
            let paper = handle.page_rect(page).unwrap();
            assert_eq!(cold_handle.page_rect(page), Some(paper));
            for column in 0..2 {
                let band = setup.column_rect(column).unwrap();
                let left = (paper.origin.x + band.origin.x).ceil().max(0.0) as usize;
                let right = (paper.origin.x + band.origin.x + band.size.width)
                    .floor()
                    .min(640.0) as usize;
                let top = (paper.origin.y + band.origin.y).ceil().max(0.0) as usize;
                let bottom = (paper.origin.y + band.origin.y + band.size.height)
                    .floor()
                    .clamp(0.0, 600.0) as usize;
                for y in top..bottom {
                    for x in left..right {
                        let i = (y * 640 + x) * 4;
                        let dark = |pixels: &[u8]| {
                            pixels[i..i + 3].iter().all(|&v| v < 80) && pixels[i + 3] == 255
                        };
                        if dark(&warm) {
                            warm_ink.push(i);
                        }
                        if dark(&fresh) {
                            cold_ink.push(i);
                        }
                    }
                }
            }
        }
        assert!(
            warm_ink.len() > 50 && cold_ink.len() > 50,
            "actual native glyph ink in both independent mounted controls"
        );
        if let Some(out) = openapp_env::var_os("OPENAPP_DUMP_DIR") {
            std::fs::write(
                std::path::PathBuf::from(out).join("f8-line-column-native-ink-comparison.json"),
                format!(
                    "{{\"warm_dark_pixels\":{},\"cold_dark_pixels\":{},\"equal\":{}}}\n",
                    warm_ink.len(),
                    cold_ink.len(),
                    warm_ink == cold_ink
                ),
            )
            .unwrap();
        }
        assert!(warm_ink==cold_ink,"paged moved body ink must equal the same source in a cold native document: warm={}, cold={}",warm_ink.len(),cold_ink.len());
    });
}

fn native_page_body_ink(
    pixels: &[u8],
    handle: &RichDocAreaHandle,
    setup: openapp_text::PageSetup,
) -> Vec<usize> {
    let mut ink = Vec::new();
    let band = setup.content_rect();
    for page in 0..handle.page_count().unwrap() {
        let paper = handle.page_rect(page).unwrap();
        let left = (paper.origin.x + band.origin.x).ceil().max(0.0) as usize;
        let right = (paper.origin.x + band.origin.x + band.size.width)
            .floor()
            .min(640.0) as usize;
        let top = (paper.origin.y + band.origin.y).ceil().max(0.0) as usize;
        let bottom = (paper.origin.y + band.origin.y + band.size.height)
            .floor()
            .clamp(0.0, 600.0) as usize;
        for y in top..bottom {
            for x in left..right {
                let i = (y * 640 + x) * 4;
                if pixels[i..i + 3].iter().all(|&v| v < 80) && pixels[i + 3] == 255 {
                    ink.push(i);
                }
            }
        }
    }
    ink
}

// Native raster, placement, scrolling and preview consumers.
struct LineRasterRenderer;
impl openapp_text::TypedDocEmbedRenderer<openapp_paint::Image> for LineRasterRenderer {
    fn measure(&self, _: &openapp_paint::Image, _: f32) -> f32 {
        48.0
    }
    fn paint(
        &self,
        image: &openapp_paint::Image,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.draw_image(image, bounds);
    }
}
#[test]
fn actual_decoded_raster_image_moves_at_the_native_line_and_undo_restores_its_pixels() {
    openapp_widgets_testkit::on_main(|| {
        let decoded = openapp_paint::Image::from_encoded_bytes(include_bytes!(
            "../style_support/image_witness_48x24.png"
        ))
        .unwrap();
        let payload: Rc<dyn std::any::Any> = Rc::new(decoded);
        let mut d = RichDocModel::new();
        d.insert_text(DocCaret::start(), "First line\nSecond line\nThird line");
        let body = d.block(0).id();
        let id = d.push_embed(payload.clone());
        d.push_paragraph("Third paragraph.", RichStyle::plain());
        assert!(d.set_embed_display(
            1,
            Some(Size {
                width: 96.0,
                height: 48.0
            })
        ));
        let m = SharedRichDocModel::new(d);
        let area = rich_doc_area_shared(m.clone())
            .font_size(16.0)
            .embed_renderer_for::<openapp_paint::Image>(LineRasterRenderer);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 640.0,
            height: 600.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let t = target(&handle, body, 11);
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let before = handle.edit_state();
        frame(&mut h, "f8-line-raster-before");
        let original = h.framebuffer_rgba();
        let green = |pixels: &[u8]| {
            pixels
                .chunks_exact(4)
                .filter(|p| p[0] < 180 && p[1] > 200 && p[2] < 200 && p[3] == 255)
                .count()
        };
        let expected = green(&original);
        assert_eq!(
            expected,
            96 * 48,
            "actual decoded half-alpha green image composites over white at native display size"
        );
        assert!(handle.move_block_to_line(id, &t).unwrap().changed);
        frame(&mut h, "f8-line-raster-moved");
        assert_eq!(green(&h.framebuffer_rgba()), expected);
        assert_eq!(
            m.borrow_untracked().paragraph(0).text().as_str(),
            "First line\n"
        );
        assert_eq!(
            m.borrow_untracked().paragraph(2).text().as_str(),
            "Second line\nThird line"
        );
        assert!(Rc::ptr_eq(
            m.borrow_untracked().block(1).as_embed().unwrap().payload(),
            &payload
        ));
        assert!(handle.undo());
        frame(&mut h, "f8-line-raster-undo");
        assert_eq!(h.framebuffer_rgba(), original);
        assert_eq!(handle.edit_state(), before);
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(handle.selected_block(), Some(1));
    });
}

fn translated_target(
    h: &Harness,
    handle: &RichDocAreaHandle,
    body: BlockId,
    byte: usize,
) -> DocLineTarget {
    let bounds = h.widget_bounds(handle.widget_id().unwrap()).unwrap();
    for fragment in handle.block_rects(body) {
        for y in fragment.rect.origin.y.floor() as usize
            ..(fragment.rect.origin.y + fragment.rect.size.height).ceil() as usize
        {
            let point = Point::new(
                bounds.origin.x + fragment.rect.origin.x + fragment.rect.size.width * 0.5,
                bounds.origin.y + y as f32 + 0.25,
            );
            if let Some(t) = handle.line_insertion_target_at(point)
                && t.block() == body
                && t.byte() == BytePos(byte)
            {
                return t;
            }
        }
    }
    panic!("actual translated native boundary missing")
}
#[test]
fn equal_size_parent_translation_typography_and_reading_scale_invalidate_real_view_receipts() {
    openapp_widgets_testkit::on_main(|| {
        let (d, id) = seed();
        let body = d.block(0).id();
        let m = SharedRichDocModel::new(d);
        let padding = openapp_signals::Signal::new(openapp_geo::Insets {
            top: 24.0,
            right: 40.0,
            bottom: 40.0,
            left: 24.0,
        });
        let size = openapp_signals::Signal::new(16.0_f32);
        let area = rich_doc_area_shared(m.clone()).font_size(size.clone());
        let handle = area.handle();
        let root_padding = padding.clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 640.0,
            height: 600.0,
        })
        .install(WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::column()
                    .padding(root_padding.clone())
                    .child(area),
            )
        }));
        let bounds = h.widget_bounds(handle.widget_id().unwrap()).unwrap();
        assert!(bounds.origin.x >= 24.0 && bounds.origin.y >= 24.0);
        let old = translated_target(&h, &handle, body, 11);
        let revision = m.revision();
        let state = handle.edit_state();
        padding.set(openapp_geo::Insets {
            top: 40.0,
            right: 24.0,
            bottom: 24.0,
            left: 40.0,
        });
        h.tick_until_idle();
        let moved = h.widget_bounds(handle.widget_id().unwrap()).unwrap();
        assert_eq!(moved.size, bounds.size);
        assert!(
            (moved.origin.x - bounds.origin.x - 16.0).abs() < 0.01
                && (moved.origin.y - bounds.origin.y - 16.0).abs() < 0.01
        );
        assert!(matches!(
            handle.move_block_to_line(id, &old),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        let fresh = translated_target(&h, &handle, body, 11);
        assert!((fresh.line_rect().origin.y - old.line_rect().origin.y - 16.0).abs() < 0.01);
        size.set(22.0);
        h.tick_until_idle();
        assert!(matches!(
            handle.move_block_to_line(id, &fresh),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        let current = translated_target(&h, &handle, body, 11);
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.text_scale = 1.5;
        h.env().set_accessibility_prefs(prefs);
        h.tick_until_idle();
        assert!(matches!(
            handle.move_block_to_line(id, &current),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        assert_eq!(m.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert!(!handle.undo());
        let final_target = translated_target(&h, &handle, body, 11);
        assert!(
            handle
                .move_block_to_line(id, &final_target)
                .unwrap()
                .changed
        );
        assert!(handle.undo());
    });
}

#[test]
fn paged_scroll_refuses_old_token_without_resolving_another_visible_body_position() {
    openapp_widgets_testkit::on_main(|| {
        let (mut d, id) = seed();
        let body = d.block(0).id();
        d.push_paragraph_with_breaks(
            &"tail line\n".repeat(90),
            RichStyle::plain(),
            openapp_text::DocStoredParagraphBreaks::Preserve,
        );
        assert!(d.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(250.0)
                .with_page_height(130.0)
                .with_margin_top(10.0)
                .with_margin_bottom(10.0)
                .with_margin_left(10.0)
                .with_margin_right(10.0)
                .with_column_count(2)
                .with_column_gap(10.0)
        ));
        let (mut h, m, handle) = mount(d, 640.0, true, 1.0, false, false);
        let t = target(&handle, body, 11);
        let state = handle.edit_state();
        let version = m.revision();
        let text = m.borrow_untracked().full_text();
        assert!(handle.page_count().unwrap() > 4);
        handle.scroll_to_page(1);
        h.tick_until_idle();
        assert!(matches!(
            handle.move_block_to_line(id, &t),
            Err(DocTransactionError::Rejected(
                DocLineTargetError::StaleLayout
            ))
        ));
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(m.borrow_untracked().full_text(), text);
        assert!(!handle.undo());
    });
}

#[test]
fn stale_preview_tokens_and_adjacent_noops_preserve_newer_state_and_prior_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (d, id) = seed();
        let body = d.block(0).id();
        let (_h, m, handle) = mount(d, 640.0, false, 1.0, false, false);
        assert!(
            handle
                .transaction(m.revision(), |d, _| {
                    d.insert_text(DocCaret::start(), "prior ");
                    Ok::<_, ()>(())
                })
                .unwrap()
                .changed
        );
        assert!(handle.undo());
        let length = m.borrow_untracked().paragraph(0).len().0;
        let edge = target(&handle, body, length);
        let version = m.revision();
        let state = handle.edit_state();
        assert!(!handle.move_block_to_line(id, &edge).unwrap().changed);
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.redo());
        assert!(handle.undo());
        let token = target(&handle, body, 11);
        let mut preview = handle.preview(m.revision()).unwrap();
        preview
            .update(|d, _| {
                d.insert_text(DocCaret::start(), "preview ");
                Ok::<_, ()>(())
            })
            .unwrap();
        let visible = m.borrow_untracked().full_text();
        let state = handle.edit_state();
        let revision = m.revision();
        assert!(matches!(
            handle.move_block_to_line(id, &token),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        assert_eq!(m.borrow_untracked().full_text(), visible);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(m.revision(), revision);
        preview.reject().unwrap();
        let token = target(&handle, body, 11);
        let mut preview = handle.preview(m.revision()).unwrap();
        preview
            .update(|d, _| {
                d.insert_text(DocCaret::start(), "preview ");
                Ok::<_, ()>(())
            })
            .unwrap();
        handle
            .transaction(m.revision(), |d, _| {
                d.insert_text(DocCaret::start(), "newer ");
                Ok::<_, ()>(())
            })
            .unwrap();
        let newer = m.borrow_untracked().full_text();
        let state = handle.edit_state();
        let revision = m.revision();
        assert!(matches!(
            handle.move_block_to_line(id, &token),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        drop(preview);
        assert_eq!(m.borrow_untracked().full_text(), newer);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(m.revision(), revision);
    });
}

#[derive(Clone)]
struct LineHeightSwap(Rc<std::cell::Cell<bool>>);
impl openapp_text::DocObjectRenderer for LineHeightSwap {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::from(self.0.get()))
    }
    fn measure(&self, payload: &dyn std::any::Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        let tall = (*payload.downcast_ref::<u32>().unwrap() == 0) == self.0.get();
        Size {
            width: 24.0,
            height: if tall { 80.0 } else { 20.0 },
        }
    }
    fn paint(
        &self,
        _: &dyn std::any::Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}
#[test]
fn equal_total_height_native_resource_reflow_refuses_old_line_target_in_both_views() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            let swapped = Rc::new(std::cell::Cell::new(false));
            let mut d = RichDocModel::new();
            d.insert_text(DocCaret::start(), "\n");
            let body = d.block(0).id();
            d.insert_object(at(0, 0), Rc::new(0_u32));
            d.insert_object(at(0, 4), Rc::new(1_u32));
            let id = d.push_embed(Rc::new(81_u32));
            d.push_paragraph("tail", RichStyle::plain());
            assert!(d.set_page_setup(
                (openapp_text::PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(250.0)
                    .with_page_height(250.0)
                    .with_margin_top(10.0)
                    .with_margin_bottom(10.0)
                    .with_margin_left(10.0)
                    .with_margin_right(10.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            let m = SharedRichDocModel::new(d);
            let area = rich_doc_area_shared(m.clone())
                .font_size(12.0)
                .paged(paged)
                .object_renderer(LineHeightSwap(swapped.clone()));
            let handle = area.handle();
            let _h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 640.0,
                height: 600.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let old = target(&handle, body, 4);
            let height_before = handle
                .block_rects(body)
                .iter()
                .map(|f| f.rect.size.height)
                .sum::<f32>();
            let revision = m.revision();
            let paragraph_version = m.borrow_untracked().paragraph(0).version();
            let before = handle.edit_state();
            swapped.set(true);
            assert!(matches!(
                handle.move_block_to_line(id, &old),
                Err(DocTransactionError::Rejected(
                    DocLineTargetError::StaleLayout
                ))
            ));
            let fresh = target(&handle, body, 4);
            assert_eq!(
                handle
                    .block_rects(body)
                    .iter()
                    .map(|f| f.rect.size.height)
                    .sum::<f32>()
                    .to_bits(),
                height_before.to_bits(),
                "actual original paragraph total height is unchanged"
            );
            assert!(
                (fresh.line_rect().size.height - old.line_rect().size.height).abs() > 50.0,
                "actual native per-line geometry changed despite same total height"
            );
            assert_eq!(m.revision(), revision);
            assert_eq!(
                m.borrow_untracked().paragraph(0).version(),
                paragraph_version
            );
            assert_eq!(handle.edit_state(), before);
            assert!(!handle.undo());
            assert!(handle.move_block_to_line(id, &fresh).unwrap().changed);
            assert!(handle.undo());
            assert_eq!(handle.edit_state(), before);
        }
    });
}
