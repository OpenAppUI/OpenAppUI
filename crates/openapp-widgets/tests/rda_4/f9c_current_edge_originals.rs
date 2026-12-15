//! Native ink, selected-cell IME and tiny positive-paper originals.
//! Outside/unregistered/uncompiled/unexecuted; child of current_native::objects.
use super::*;

#[test]
fn current_native_object_ink_occupies_its_later_fixed_destination() {
    on_main(|| {
        let (mut scene, _, _, object_byte) = object_scene();
        scene.h.resize(Size {
            width: 700.0,
            height: 900.0,
        });
        scene.h.tick_until_idle();
        let fixed = destinations(&scene);
        let version = scene.model.revision();
        let marked = "WWWW ".repeat(6);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        let native = current(&scene);
        let byte = object_byte + marked.len();
        let line = (0..native.line_count())
            .find(|line| native.line_range(*line).contains(&byte))
            .unwrap();
        let height = native.line_box(0).1;
        assert!(
            (0..native.line_count()).all(|line| (native.line_box(line).1 - height).abs() < 0.01)
        );
        for destination in fixed.iter().take(fixed.len() - 1) {
            assert!(
                (destination.height - 2.0 * TABLE_CELL_PADDING - destination.count as f32 * height)
                    .abs()
                    < 0.01
            );
        }
        let destination = fixed
            .iter()
            .rev()
            .find(|destination| destination.first <= line)
            .unwrap();
        assert!(destination.page > 0 && destination.page + 1 < fixed.len());
        let page = card(&scene, destination.page);
        let slot = native.placeholder_rects()[0];
        assert_eq!(
            slot.size,
            Size {
                width: 40.0,
                height: 10.0
            }
        );
        let x = page.origin.x + destination.x + slot.origin.x + 20.0;
        let y = page.origin.y + destination.y + slot.origin.y
            - native.line_box(destination.first).0
            + 5.0;
        let frame = scene.h.snapshot();
        let width = frame.width() as usize;
        assert!((0.0..700.0).contains(&x) && (0.0..900.0).contains(&y));
        let at = 4 * (y.floor() as usize * width + x.floor() as usize);
        let actual: [u8; 4] = frame.rgba()[at..at + 4].try_into().unwrap();
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-current-object-native-ink-original")
            .unwrap();
        assert_eq!(
            actual,
            [170, 31, 223, 255],
            "current native object ink must occupy its later fixed destination"
        );
        assert_eq!(scene.model.revision(), version);
    });
}

#[test]
fn selected_composing_cell_publishes_true_ime_caret_while_selection_hides_caret_ink() {
    on_main(|| {
        let mut scene = scene();
        let fixed = destinations(&scene);
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        let runtime = scene.h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let root = runtime.root().unwrap();
        queue_ax_selection(
            runtime,
            root,
            openapp_a11y::AxTextPosition::new(0, 1),
            openapp_a11y::AxTextPosition::new(0, 3),
        );
        scene.h.tick_until_idle();
        let selection = scene.handle.edit_state().selection;
        assert!(selection.anchor.is_some());
        assert_eq!(
            scene.handle.caret_rect_signal().peek(),
            None,
            "ordinary selected-cell caret ink is hidden before composition"
        );
        scene.ime.borrow_mut().clear();
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "WW".into(),
            cursor: Some((2, 2)),
        });
        scene.h.tick_until_idle();
        let native = current(&scene);
        assert_eq!(
            native.text_byte_len(),
            scene.source.len(),
            "two selected original ASCII bytes are replaced by two current bytes"
        );
        let openapp_text::ResolvedDocAddress::Cell { caret, .. } = scene
            .model
            .borrow_untracked()
            .resolve_address(selection.caret)
            .unwrap()
        else {
            panic!("selected original cell")
        };
        let expected = expected_current_caret(&scene, &native, caret.pos.0, &fixed);
        let actual = scene.handle.caret_rect_signal().peek();
        openapp_widgets_testkit::dump(
            &mut scene.h,
            "f9c-selected-current-native-ime-caret-original",
        )
        .unwrap();
        assert!(actual.is_some_and(|rect|(rect.origin.x-expected.0).abs()<0.5&&(rect.origin.y-expected.1).abs()<0.5),
            "a valid composing cell must publish its native IME caret even when selection hides caret ink; actual={actual:?},expected={expected:?}");
        let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
        let lifted = runtime.focused_caret_window_rect_for_test().unwrap();
        assert_eq!(scene.ime.borrow().last(), Some(&lifted));
        assert_eq!(scene.handle.edit_state().selection, selection);
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        scene.h.tick_until_idle();
        assert_eq!(scene.handle.caret_rect_signal().peek(), None);
        assert!(!scene.handle.undo());
    });
}

fn tiny_scene() -> Scene {
    openapp_text::install_default_text_model_registry_factory();
    let source = "X".to_owned();
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 1);
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text(source.clone(), RichStyle::plain())
    ));
    assert!(model.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(10.0)
            .with_margin_top(0.0)
            .with_margin_bottom(0.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    model.push_paragraph("parked", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    let controller = area.controller().clone();
    handle.set_spellcheck(false);
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 100.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    let mut scene = Scene {
        h,
        model,
        handle,
        controller,
        table,
        source,
        ime: Rc::new(RefCell::new(Vec::new())),
    };
    let first = card(&scene, 0);
    let point = Point::new(
        first.origin.x + 20.0 + TABLE_CELL_PADDING + 4.0,
        first.origin.y + 8.0,
    );
    assert!(
        WindowRect::new(0.0, 0.0, 700.0, 100.0).contains(point),
        "real tiny-paper input must be inside the root viewport"
    );
    scene.h.click_at(point);
    scene.h.tick_until_idle();
    assert_eq!(
        scene.handle.active_cell(),
        Some((scene.handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    seat(&mut scene, 0);
    super::max_native::observe_ime(&mut scene);
    scene.h.tick_until_idle();
    scene
}
#[test]
fn tiny_positive_paper_clips_caret_ink_but_keeps_its_true_native_ime_rect() {
    on_main(|| {
        let mut scene = tiny_scene();
        let fixed = destinations(&scene);
        assert_eq!(fixed.len(), 1);
        let version = scene.model.revision();
        let offset = scene.controller.offset_signal().peek();
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "Q".into(),
            cursor: Some((1, 1)),
        });
        scene.h.tick_until_idle();
        let native = current(&scene);
        assert_eq!(native.line_count(), 1);
        assert!(native.line_box(0).1 > 10.0);
        assert!(fixed[0].height>=native.line_box(0).1+2.0*TABLE_CELL_PADDING,
            "current story fits its physical row: paper clipping cannot be inferred only from OverflowOnce");
        let expected = expected_current_caret(&scene, &native, 1, &fixed);
        let actual = scene
            .handle
            .caret_rect_signal()
            .peek()
            .expect("valid true native caret survives its actual paper clip");
        assert!(
            (actual.origin.x - expected.0).abs() < 0.5
                && (actual.origin.y - expected.1).abs() < 0.5
                && actual.size.height > 10.0
        );
        let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
        let lifted = runtime.focused_caret_window_rect_for_test().unwrap();
        assert_eq!(scene.ime.borrow().last(), Some(&lifted));
        assert!(lifted.origin.x > 20.0, "no widget-origin IME fallback");
        let paper = card(&scene, 0);
        let x = actual.origin.x.floor() as usize;
        let inside = (paper.origin.y + 9.0).floor() as usize;
        let outside = (paper.origin.y + 18.0).floor() as usize;
        let frame = scene.h.snapshot();
        assert!(inside < frame.height() as usize && outside < frame.height() as usize);
        let width = frame.width() as usize;
        // The reference is beyond the actual native EOF, rather than eight
        // pixels past the caret where the following X glyph may paint.
        let eof = native.caret_rect_at(
            BytePos(native.text_byte_len()),
            openapp_text::Affinity::Downstream,
        );
        let blank = (paper.origin.x + fixed[0].x + eof.origin.x + 8.0).ceil() as usize;
        assert!(
            blank > x + 4 && blank < width && (blank as f32) < paper.origin.x + paper.size.width,
            "native EOF reference must be blank and remain inside the actual paper and root"
        );
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = 4 * (y * width + x);
            frame.rgba()[at..at + 4].try_into().unwrap()
        };
        assert_ne!(
            pixel(x, inside),
            pixel(blank, inside),
            "actual native caret visibly paints inside its admitted paper band"
        );
        let actual = pixel(x, outside);
        let workspace = pixel(blank, outside);
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-tiny-paper-current-native-caret-original")
            .unwrap();
        assert_eq!(actual,workspace,"native caret ink must respect tiny positive paper clipping while its true IME rect survives");
        assert_eq!(scene.controller.offset_signal().peek(),offset,"unrevealable native caret preserves the pre-composition offset even when the row itself completed");
        assert_eq!(scene.model.revision(), version);
    });
}
