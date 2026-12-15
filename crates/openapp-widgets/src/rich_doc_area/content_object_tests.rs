#[cfg(test)]
mod tests {
    //! Existing native object interactions after committed cell shaping, before routing.
    #![forbid(unsafe_code)]
    use crate::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
    use openapp_geo::{Point, Size};
    use openapp_model::CellAddr;
    use openapp_paint::{Color, Paint};
    use openapp_platform::{headless::HeadlessHarness, WindowId};
    use openapp_text::{
        BytePos, DocEmbedEvent, DocObjectRenderer, ObjectId, ObjectMeasureCtx, RichDocModel,
        RichStyle, SharedRichDocModel, StyledParagraphCell,
    };
    use openapp_widget::{Styled as _, WidgetApp};
    use openapp_widgets_testkit::on_main;
    use std::{any::Any, cell::Cell, rc::Rc};
    struct Payload {
        size: Cell<Size>,
    }
    #[derive(Clone)]
    struct Recorder {
        paints: Rc<Cell<usize>>,
        read_only: openapp_signals::Signal<bool>,
        measures: Rc<Cell<usize>>,
        handles: Rc<Cell<usize>>,
        bounds: Rc<Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
        hover: crate::DocHoverReporter,
    }
    impl Default for Recorder {
        fn default() -> Self {
            Self {
                paints: Rc::new(Cell::new(0)),
                read_only: openapp_signals::Signal::new(false),
                measures: Rc::new(Cell::new(0)),
                handles: Rc::new(Cell::new(0)),
                bounds: Rc::new(Cell::new(None)),
                hover: crate::DocHoverReporter::new(),
            }
        }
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
            self.paints.set(self.paints.get() + 1);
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
        fixture_with_following(active, 0)
    }
    fn fixture_with_following(
        active: bool,
        following: usize,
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
        for index in 0..following {
            model.push_paragraph(&format!("following paragraph {index}"), RichStyle::plain());
        }
        let model = SharedRichDocModel::new(model);
        let recorder = Recorder::default();
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .object_renderer(recorder.clone())
            .with_hover_reporter(recorder.hover.clone())
            .read_only(recorder.read_only.clone());
        let controller = area.controller().clone();
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 320.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        assert_eq!(
            recorder.measures.get(),
            1,
            "committed original object actually measured before testing events"
        );
        assert!(
            recorder.paints.get() > 0,
            "actual original typed cell payload callback must paint before testing native routing"
        );
        assert!(
            h.framebuffer_rgba()
                .chunks_exact(4)
                .filter(|p| *p == [170, 31, 223, 255])
                .count()
                > 100,
            "actual native payload ink before event controls"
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
        openapp_widgets_testkit::dump::dump(&mut h, &format!("f9f-object-single-active{active}"))
            .unwrap();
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
        openapp_widgets_testkit::dump::dump(&mut h, &format!("f9f-object-double-active{active}"))
            .unwrap();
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
        openapp_widgets_testkit::dump::dump(
            &mut h,
            &format!("f9f-object-provisional-prefix-{prefix}"),
        )
        .unwrap();
        press(&mut h, point, 2);
        assert_eq!(recorder.handles.get(),1,"real doublepress reaches the original object after the existing runtime commit-then-focus boundary");
        let bounds = recorder.bounds.get().unwrap();
        assert!(
            (bounds.origin.x - before_object.origin.x).abs() < 1.0 && bounds.size.width == 80.0
        );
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

    #[test]
    fn readonly_blocks_original_handler_and_mutation_then_unlocked_control_dispatches() {
        on_main(|| {
            let (mut h, model, handle, recorder, id, point) = fixture(false);
            let version = model.borrow_untracked().version();
            let text = model.borrow_untracked().full_text();
            recorder.read_only.set(true);
            h.tick_until_idle();
            press(&mut h, point, 2);
            assert_eq!(recorder.handles.get(), 0);
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), text);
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
                Some(0)
            );
            assert!(
                !handle.undo(),
                "readonly press creates no native undo mutation"
            );
            recorder.read_only.set(false);
            h.tick_until_idle();
            press(&mut h, point, 2);
            assert_eq!(
                recorder.handles.get(),
                1,
                "the same real target dispatches after the existing gate is unlocked"
            );
            assert!(model.borrow_untracked().version() > version);
        });
    }
    #[test]
    fn shift_press_extends_native_cell_selection_without_object_handler() {
        on_main(|| {
            let (mut h, model, handle, recorder, _, point) = fixture(true);
            let parked = handle.caret();
            let version = model.borrow_untracked().version();
            let point = Point::new(point.x - 35.0, point.y);
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: point,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE.with_shift(true),
                    click_count: 2,
                }
                .build(),
            );
            h.tick_until_idle();
            h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
            h.tick_until_idle();
            assert_eq!(selected_cell_range(&h),Some((1,0)),"native Shift retains its after-object anchor and before-object focus through the existing text extension path");
            assert_eq!(recorder.handles.get(), 0);
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(handle.caret(), parked);
        });
    }
    fn actual_purple(h: &mut HeadlessHarness<WidgetApp>, point: Point) -> bool {
        let frame = h.snapshot();
        let scale = frame.scale_factor();
        let x = (point.x * scale).floor() as usize;
        let y = (point.y * scale).floor() as usize;
        x < (frame.width() as usize)
            && y < (frame.height() as usize)
            && frame.rgba()[(y * frame.width() as usize + x) * 4..][..4] == [170, 31, 223, 255]
    }
    fn spill_case(paged_rtl: bool, active: bool) {
        on_main(move || {
            openapp_text::install_default_text_model_registry_factory();
            let mut model = RichDocModel::new();
            model.push_table(2, 2);
            let row = if paged_rtl { 1 } else { 0 };
            let column = if paged_rtl { 0 } else { 1 };
            if paged_rtl {
                assert!(model.set_page_setup(
                    (openapp_text::PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(360.0)
                        .with_page_height(180.0)
                        .with_margin_top(24.0)
                        .with_margin_bottom(24.0)
                        .with_margin_left(24.0)
                        .with_margin_right(24.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                for row in 0..2 {
                    assert!(model.resize_row(0, row, 90.0));
                }
            }
            let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
            cell.paras[0].props.font_size = Some(26.0);
            cell.paras[0].props.indents =
                openapp_text::ParagraphIndents::default().with_left(-40.0);
            cell.paras[0].props.align = if paged_rtl {
                openapp_text::TextAlign::End
            } else {
                openapp_text::TextAlign::Start
            };
            let id = cell.paras[0].text.insert_object(
                BytePos(0),
                Rc::new(Payload {
                    size: Cell::new(Size {
                        width: 80.0,
                        height: 64.0,
                    }),
                }),
            );
            assert!(model.set_table_cell(0, CellAddr::new(row, column), cell));
            let model = SharedRichDocModel::new(model);
            let recorder = Recorder::default();
            let zoom = if paged_rtl { 1.5 } else { 1.0 };
            let area = rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .paged(paged_rtl)
                .page_zoom(zoom)
                .object_renderer(recorder.clone())
                .with_hover_reporter(recorder.hover.clone());
            let handle = area.handle();
            let app = WidgetApp::new_once(move || WidgetApp::root(area));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: if paged_rtl { 640.0 } else { 420.0 },
                height: if paged_rtl { 760.0 } else { 320.0 },
            })
            .unpainted()
            .install(app);
            h.app_mut().set_layout_direction(
                WindowId::MAIN,
                if paged_rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                },
            );
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            h.tick_until_idle();
            if paged_rtl {
                assert_eq!(
                    handle.page_count(),
                    Some(2),
                    "actual table continuation fits two real pages"
                );
            }
            let rect = fills
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(170, 31, 223))
                .unwrap()
                .rect;
            assert!(
                (rect.size.width - 80.0 * zoom).abs() < 0.01
                    && (rect.size.height - 64.0 * zoom).abs() < 0.01,
                "actual full native box allows only affine f32 roundoff"
            );
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let bounds = |column| {
                tree.nodes
                    .iter()
                    .find(|(_, n)| {
                        n.role() == accesskit::Role::Cell
                            && n.row_index() == Some(row as usize)
                            && n.column_index() == Some(column as usize)
                    })
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap()
            };
            let owner = bounds(column);
            let neighbor = bounds(1 - column);
            let point = Point::new(
                rect.origin.x + 5.0 * zoom,
                rect.origin.y + rect.size.height * 0.5,
            );
            assert!(point.x<owner.x0 as f32-1.0&&point.x>neighbor.x0 as f32&&point.x<neighbor.x1 as f32&&point.y>neighbor.y0 as f32&&point.y<neighbor.y1 as f32,
        "actual reserved box must visibly spill into the neighboring original cell: {rect:?}, {owner:?}, {neighbor:?}, {point:?}");
            assert!(
                actual_purple(&mut h, point),
                "real native typed-object pixels at the neighbor-side test point"
            );
            let parked = handle.caret();
            let version = model.borrow_untracked().version();
            if active {
                press(&mut h, point, 1);
                assert_eq!(
                    handle.active_cell(),
                    Some((handle.block_id_for_test(0), CellAddr::new(row, column)))
                );
            }
            h.mouse_move(point);
            h.tick_until_idle();
            let target = recorder.hover.target().unwrap();
            assert_eq!(target.object, Some(id));
            assert_eq!(target.cell, Some(CellAddr::new(row, column)));
            assert_eq!(model.borrow_untracked().version(), version);
            openapp_widgets_testkit::dump::dump(
                &mut h,
                &format!("f9f-spill-pagedrtl{paged_rtl}-active{active}"),
            )
            .unwrap();
            press(&mut h, point, 2);
            assert_eq!(recorder.handles.get(), 1);
            let received = recorder.bounds.get().unwrap();
            assert!(
                (received.origin.x - rect.origin.x).abs() < 0.01
                    && (received.origin.y - rect.origin.y).abs() < 0.01
                    && (received.size.width - rect.size.width).abs() < 0.01
                    && (received.size.height - rect.size.height).abs() < 0.01,
                "native callback receives FULL original reserved box"
            );
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(row, column)))
            );
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(row, column)
                    .paras[0]
                    .text
                    .object_version(id),
                Some(1)
            );
        });
    }
    #[test]
    fn continuous_visible_cell_spill_preserves_original_inactive_owner() {
        spill_case(false, false);
    }
    #[test]
    fn continuous_visible_cell_spill_preserves_original_active_owner() {
        spill_case(false, true);
    }
    #[test]
    fn rtl_zoomed_continuation_spill_preserves_original_inactive_owner() {
        spill_case(true, false);
    }
    #[test]
    fn rtl_zoomed_continuation_spill_preserves_original_active_owner() {
        spill_case(true, true);
    }
    #[test]
    fn active_preview_object_below_committed_table_keeps_actual_visible_owner() {
        on_main(|| {
            let (mut h, model, handle, recorder, id, _) = fixture(true);
            let parked = handle.caret();
            key(&mut h, openapp_platform::Key::Home);
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let bottom = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == accesskit::Role::Cell
                        && n.row_index() == Some(1)
                        && n.column_index() == Some(0)
                })
                .unwrap()
                .1
                .bounds()
                .unwrap()
                .y1 as f32;
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            let version = model.borrow_untracked().version();
            let mut chosen = None;
            for count in (4..=40).step_by(2) {
                let text = "W ".repeat(count);
                let start = fills.records().len();
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: text.clone(),
                    cursor: Some((text.len(), text.len())),
                });
                h.tick_until_idle();
                let rect = fills.records()[start..]
                    .iter()
                    .rev()
                    .find(|fill| fill.color == Color::rgb(170, 31, 223))
                    .map(|fill| fill.rect);
                if let Some(rect) = rect {
                    let point = Point::new(
                        rect.origin.x + rect.size.width - 5.0,
                        rect.origin.y + rect.size.height - 3.0,
                    );
                    if point.y > bottom + 2.0 && point.y < 320.0 && actual_purple(&mut h, point) {
                        chosen = Some((rect, point));
                        break;
                    }
                }
            }
            let(rect,point)=chosen.expect("actual native cached preview paints visible payload below the complete committed table band");
            h.mouse_move(point);
            h.tick_until_idle();
            let target = recorder.hover.target().unwrap();
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-preview-below-table").unwrap();
            assert_eq!(target.object,Some(id),"actual visible lower preview point must retain original object owner: {rect:?}, {point:?}, tablebottom={bottom}");
            assert_eq!(target.cell, Some(CellAddr::new(0, 0)));
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(handle.caret(), parked);
        });
    }

    #[test]
    fn native_escape_grid_object_insert_refuses_without_changing_parked_body() {
        on_main(|| {
            let (mut h, model, handle, _, _, _) = fixture(true);
            let parked = handle.caret();
            key(&mut h, openapp_platform::Key::Escape);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
            {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap();
                assert_eq!(
                    area.editing_cell_for_test().peek(),
                    None,
                    "real Escape leaves TEXT mode"
                );
                assert!(
                    !area.cell_selection_for_test().rects().is_empty(),
                    "real Escape retains original CELL grid selection"
                );
            }
            let version = model.borrow_untracked().version();
            let text = model.borrow_untracked().full_text();
            let state = handle.edit_state();
            let result = handle.insert_object(Rc::new(Payload {
                size: Cell::new(Size {
                    width: 80.0,
                    height: 64.0,
                }),
            }));
            let actual = model.borrow_untracked().full_text();
            assert!(result.is_none(),"unsupported native CELL insertion must refuse before touching the parked body: result={result:?}, before={text:?}, actual={actual:?}");
            assert_eq!(actual, text);
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(handle.caret(), parked);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
            assert!(
                !handle.undo(),
                "refused native CELL insertion must create no Undo"
            );
            assert!(handle.commit_cell_edit());
            assert_eq!(handle.active_cell(), None);
            assert!(handle.select_block(handle.block_id_for_test(0)));
            let selected_state = handle.edit_state();
            assert!(
                handle
                    .insert_object(Rc::new(Payload {
                        size: Cell::new(Size {
                            width: 80.0,
                            height: 64.0
                        })
                    }))
                    .is_none(),
                "whole atomic selection is not the parked body text story"
            );
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), text);
            assert_eq!(handle.edit_state(), selected_state);
            assert_eq!(handle.selected_block(), Some(0));
            assert!(!handle.undo());
            handle.set_caret(parked);
            h.tick_until_idle();
            let payload: Rc<dyn Any> = Rc::new(Payload {
                size: Cell::new(Size {
                    width: 80.0,
                    height: 64.0,
                }),
            });
            let inserted = handle.insert_object(Rc::clone(&payload)).expect(
                "ordinary body insertion remains accepted after explicit cell/block dismissal",
            );
            h.tick_until_idle();
            let (found, actual) = model
                .borrow_untracked()
                .paragraph(parked.block)
                .text()
                .object_at(parked.pos)
                .unwrap();
            assert_eq!(found, inserted);
            assert!(Rc::ptr_eq(&actual, &payload));
            drop(actual);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(model.borrow_untracked().full_text(), text);
            assert_eq!(handle.caret(), parked);
            assert!(
                !handle.undo(),
                "positive native body insertion is exactly one Undo after both refusals"
            );
        });
    }
    #[test]
    fn wrapped_cell_preview_survives_lower_native_blink_damage() {
        on_main(|| {
            let (mut h, model, handle, recorder, id, _) = fixture(true);
            let parked = handle.caret();
            key(&mut h, openapp_platform::Key::Home);
            let bottom = {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap();
                let probe = area.view_transform_probe_for_test(0).unwrap();
                probe.window_origin.y + probe.entry_height
            };
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            let version = model.borrow_untracked().version();
            let text = model.borrow_untracked().full_text();
            let mut chosen = None;
            for count in (18..=44).step_by(2) {
                let preedit = "W ".repeat(count);
                let first = fills.records().len();
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: preedit.clone(),
                    cursor: Some((preedit.len(), preedit.len())),
                });
                h.tick_until_idle();
                let rect = fills.records()[first..]
                    .iter()
                    .rev()
                    .find(|fill| fill.color == Color::rgb(170, 31, 223))
                    .map(|fill| fill.rect);
                if let Some(rect) = rect {
                    let point = Point::new(
                        rect.origin.x + rect.size.width - 5.0,
                        rect.origin.y + rect.size.height - 3.0,
                    );
                    if rect.origin.y > bottom + 16.0
                        && rect.origin.y + rect.size.height < 316.0
                        && rect.origin.x.fract().abs() < 0.001
                        && actual_purple(&mut h, point)
                    {
                        chosen = Some((count, rect, point));
                        break;
                    }
                }
            }
            let(count,rect,point)=chosen.expect("real cached cell preview paints its full object below committed table plus damage overscan");
            h.mouse_move(point);
            h.tick_until_idle();
            let hit = recorder.hover.target().unwrap();
            assert_eq!(hit.object, Some(id));
            assert_eq!(hit.cell, Some(CellAddr::new(0, 0)));
            for _ in 0..3 {
                h.tick();
            }
            assert!(h.partial_repaint_engaged());
            assert_eq!(h.snapshot().scale_factor(), 1.0);
            let caret = handle.caret_rect_signal().peek().unwrap();
            assert!(caret.origin.y>bottom+12.0&&(caret.origin.x-rect.origin.x).abs()<0.01,"actual native caret starts at the lower original object: {caret:?}, {rect:?}, bottom={bottom}");
            let before_pixels = h.framebuffer_rgba();
            let before = h.focused_caret_visible().expect("focused real cell caret");
            assert!(
                before,
                "actual focused cell caret starts visible after composition"
            );
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-cell-preview-blink-before").unwrap();
            let mut toggle_calls = recorder.paints.get();
            for _ in 0..5 {
                toggle_calls = recorder.paints.get();
                h.advance(std::time::Duration::from_millis(300));
                if h.focused_caret_visible() != Some(before) {
                    break;
                }
            }
            assert_ne!(
                h.focused_caret_visible()
                    .expect("cell retains caret focus during composition"),
                before,
                "real cell caret timer must toggle"
            );
            let damage = h.last_damage_rects();
            assert!(!damage.is_empty());
            assert!(!h.last_frame_was_full_clear());
            assert!(damage.iter().all(|r|r.origin.y>bottom+8.0&&r.origin.x>=0.0&&r.origin.y>=0.0&&r.origin.x+r.size.width<=600.0&&r.origin.y+r.size.height<=320.0),"actual lower-only native cell damage must exclude committed table: {damage:?}, bottom={bottom}");
            let ink = |pixels: &[u8]| {
                damage
                    .iter()
                    .flat_map(|r| {
                        (r.origin.y.ceil() as usize..(r.origin.y + r.size.height).floor() as usize)
                            .flat_map(move |y| {
                                (r.origin.x.ceil() as usize
                                    ..(r.origin.x + r.size.width).floor() as usize)
                                    .map(move |x| (y * 600 + x) * 4)
                            })
                    })
                    .filter(|&i| pixels[i..i + 4] == [170, 31, 223, 255])
                    .count()
            };
            let before_inside = ink(&before_pixels);
            let pixels = h.framebuffer_rgba();
            let after_inside = ink(&pixels);
            let after_calls = recorder.paints.get();
            assert!(
                before_inside > 4,
                "real original purple interiors initially occupy eventual ACTUAL native damage"
            );
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), text);
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
            let composing = {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap();
                area.preedit_for_test().is_some()
            };
            assert!(composing);
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-cell-preview-blink-after").unwrap();
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                std::fs::write(std::path::PathBuf::from(out).join("f9f-cell-preview-blink-damage.txt"),format!("words={count}\ncommitted_table_bottom={bottom}\nactual_object={rect:?}\nactual_caret={caret:?}\nactual_damage={damage:?}\nexact_toggle_calls_before={toggle_calls}\nexact_toggle_calls_after={after_calls}\npurple_before_inside_damage={before_inside}\npurple_after_inside_damage={after_inside}\nfull_clear=false\nmodel_unchanged=true\ncomposition_retained=true\n")).unwrap();
            }
            assert!(
                after_inside > 4,
                "wrapped cell preview blink must retain real purple interiors INSIDE actual damage"
            );
        });
    }
    // Unregistered/uncompiled follow-up positive guard, pending current body closure.
    fn scrolling_cell_area<R>(
        h: &HeadlessHarness<WidgetApp>,
        handle: &RichDocAreaHandle,
        read: impl FnOnce(&RichDocArea) -> R,
    ) -> R {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        read(
            (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap(),
        )
    }
    fn scrolling_cell_cached_box(
        h: &HeadlessHarness<WidgetApp>,
        handle: &RichDocAreaHandle,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        scrolling_cell_area(h, handle, |area| {
            let shape = area
                .preedit_paragraph_for_test()
                .expect("existing cached cell preview");
            let slots = shape.placeholder_rects();
            assert_eq!(slots.len(), 1);
            assert!(
                (slots[0].size.width - 80.0).abs() < 0.01
                    && (slots[0].size.height - 64.0).abs() < 0.01
            );
            let probe = area.view_transform_probe_for_test(0).unwrap();
            let index = area.index.borrow();
            let entry = &index.entries()[0];
            let openapp_text::BlockLayoutKind::Table(rows) = &entry.kind else {
                panic!("original prepared table")
            };
            let row = &rows[0];
            let cell = &row.cells[0];
            let paragraph = &cell.paras[0];
            let padded = super::super::cell_padded_origin(probe.window_origin, row.top, cell);
            let origin = super::super::cell_paragraph_origin(padded, paragraph, 0.0);
            let slot = slots[0];
            openapp_geo::space::Rect::new(
                origin.x + slot.origin.x,
                origin.y + slot.origin.y,
                slot.size.width,
                slot.size.height,
            )
        })
    }
    #[test]
    fn active_cell_preview_stays_visible_and_original_after_committed_table_scrolls_above_viewport()
    {
        on_main(|| {
            // Proposed fixture_with_following(active,count) is the existing fixture body
            // plus count authored body paragraphs BEFORE mount; fixture(active) delegates
            // with0 so every existing caller/source scenario is unchanged.
            let (mut h, model, handle, recorder, id, _) = fixture_with_following(true, 24);
            let parked = handle.caret();
            key(&mut h, openapp_platform::Key::Home);
            let initial = scrolling_cell_area(&h, &handle, |area| {
                area.view_transform_probe_for_test(0).unwrap()
            });
            let initial_bottom = initial.window_origin.y + initial.entry_height;
            assert_eq!(initial.scroll_y, 0.0);
            let version = model.borrow_untracked().version();
            let source = model.borrow_untracked().full_text();
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            let mut chosen = None;
            for count in (38..=64).step_by(2) {
                let preedit = "W ".repeat(count);
                let first = fills.records().len();
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: preedit.clone(),
                    cursor: Some((preedit.len(), preedit.len())),
                });
                h.tick_until_idle();
                if let Some(fill) = fills.records()[first..]
                    .iter()
                    .rev()
                    .find(|fill| fill.color == Color::rgb(170, 31, 223))
                {
                    let rect = fill.rect;
                    if rect.origin.y > 162.0 && rect.origin.y + rect.size.height < 316.0 {
                        chosen = Some((count, rect));
                        break;
                    }
                }
            }
            let (words, native_before) = chosen
                .expect("actual original cell preview object can remain visible after scroll150");
            let before = scrolling_cell_cached_box(&h, &handle);
            assert!(
                (before.origin.x - native_before.origin.x).abs() < 0.01
                    && (before.origin.y - native_before.origin.y).abs() < 0.01
                    && (before.size.width - native_before.size.width).abs() < 0.01
                    && (before.size.height - native_before.size.height).abs() < 0.01
            );
            assert_eq!(h.snapshot().scale_factor(), 1.0);
            let purple_in =
                |pixels: &[u8], rect: openapp_geo::space::Rect<openapp_geo::space::Committed>| {
                    let left = (rect.origin.x + 2.0).ceil() as usize;
                    let right = (rect.origin.x + rect.size.width - 2.0).floor() as usize;
                    let top = (rect.origin.y + 2.0).ceil() as usize;
                    let bottom = (rect.origin.y + rect.size.height - 2.0).floor() as usize;
                    (top..bottom)
                        .flat_map(|y| (left..right).map(move |x| (y * 600 + x) * 4))
                        .filter(|&i| pixels[i..i + 4] == [170, 31, 223, 255])
                        .count()
                };
            assert!(
                purple_in(&h.framebuffer_rgba(), before) > 100,
                "original native purple preview before wheel"
            );
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-cell-offscreen-before").unwrap();
            let calls_before = recorder.paints.get();
            h.scroll_at(Point::new(580.0, 300.0), 0.0, 150.0);
            h.tick_until_idle();
            let probe = scrolling_cell_area(&h, &handle, |area| {
                area.view_transform_probe_for_test(0).unwrap()
            });
            assert!(
                probe.window_origin.y + probe.entry_height < -8.0,
                "original committed table wholly above actual viewport"
            );
            let expected = scrolling_cell_cached_box(&h, &handle);
            assert!(
                expected.origin.x >= 0.0
                    && expected.origin.x + expected.size.width < 600.0
                    && expected.origin.y > 8.0
                    && expected.origin.y + expected.size.height < 312.0
            );
            let current = h.framebuffer_rgba();
            let left = (expected.origin.x + 2.0).ceil() as usize;
            let right = (expected.origin.x + expected.size.width - 2.0).floor() as usize;
            let top = (expected.origin.y + 2.0).ceil() as usize;
            let bottom = (expected.origin.y + expected.size.height - 2.0).floor() as usize;
            let actual = (top..bottom).rev().find_map(|y| {
                (left..right).rev().find_map(|x| {
                    let offset = (y * 600 + x) * 4;
                    (current[offset..offset + 4] == [170, 31, 223, 255])
                        .then_some(Point::new(x as f32 + 0.5, y as f32 + 0.5))
                })
            });
            let point_was_purple = actual.is_some();
            let point = actual.unwrap_or(Point::new(
                expected.origin.x + 77.0,
                expected.origin.y + 32.0,
            ));
            h.mouse_move(point);
            h.tick_until_idle();
            let hit = recorder.hover.target();
            let purple = purple_in(&h.framebuffer_rgba(), expected);
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), source);
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
            assert!(scrolling_cell_area(&h, &handle, |area| area.preedit_for_test()).is_some());
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-cell-offscreen-after").unwrap();
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                std::fs::write(std::path::PathBuf::from(out).join("f9f-cell-offscreen-geometry.txt"),format!("words={words}\noriginal_id={id:?}\ninitial_committed_bottom={initial_bottom}\nactual_before={before:?}\nactual_after={expected:?}\ncurrent_owner={probe:?}\npoint={point:?}\npoint_was_native_purple={point_was_purple}\npurple_inside_preview={purple}\ncallbacks_before={calls_before}\ncallbacks_after={}\nhover={hit:?}\nmodel_body_IME_unchanged=true\n",recorder.paints.get())).unwrap();
            }
            assert!(
                purple > 100,
                "actual cell preview remains painted after committed table scrolls above viewport"
            );
            assert!(
                point_was_purple,
                "actual native purple hover point required"
            );
            assert_eq!(
                hit.map(|target| (target.object, target.cell)),
                Some((Some(id), Some(CellAddr::new(0, 0)))),
                "visible scrolled cell preview keeps original object and cell hover owner"
            );
        });
    }
}
