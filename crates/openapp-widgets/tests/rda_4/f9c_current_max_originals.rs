//! Existing-API MAX preparation versus pure reader/currentness originals.
//! Outside/unregistered/uncompiled/unexecuted; child of current_native::objects.
use super::*;

pub(super) fn observe_ime(scene: &mut Scene) {
    let events = scene.ime.clone();
    scene
        .h
        .app_mut()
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
}
fn visible_prefix_ax_y(
    scene: &Scene,
    native: &LaidOutParagraph,
    fixed: &[Destination],
    cards: &[Rect<Committed>],
    object_byte: usize,
    inserted: usize,
) -> (usize, f32) {
    let object_line = (0..native.line_count())
        .find(|line| native.line_range(*line).contains(&(object_byte + inserted)))
        .unwrap();
    let line = object_line - 1;
    let range = native.line_range(line);
    let byte = range.start + 1;
    assert!(
        byte < range.end && range.end <= object_byte + inserted,
        "target precedes the described object"
    );
    let destination = fixed
        .iter()
        .rev()
        .find(|destination| destination.first <= line)
        .unwrap();
    assert!(destination.page > 0 && destination.page + 1 < fixed.len());
    let height = native.line_box(0).1;
    assert!((0..native.line_count()).all(|line| (native.line_box(line).1 - height).abs() < 0.01));
    for destination in fixed.iter().take(fixed.len() - 1) {
        assert!(
            (destination.height - 2.0 * TABLE_CELL_PADDING - destination.count as f32 * height)
                .abs()
                < 0.01
        );
    }
    let y = cards[destination.page].origin.y + destination.y + native.line_box(line).0
        - native.line_box(destination.first).0
        - scene.controller.offset_signal().peek().y;
    assert!(y >= 0.0 && y + height < 900.0);
    (byte, y)
}
fn ax_bounds_before_object(surface: &openapp_a11y::AxTextContent, byte: usize) -> Option<[f32; 4]> {
    let mut rest = byte;
    for run in &surface.runs {
        if rest < run.text.len() {
            assert!(run
                .character_lengths
                .iter()
                .take(rest + 1)
                .all(|length| *length == 1));
            return run.bounds;
        }
        rest -= run.text.len();
    }
    panic!("actual current ASCII prefix remains on the logical AX text surface")
}

#[test]
fn max_provider_prepares_fresh_but_current_ax_query_borrows_the_accepted_native_window() {
    on_main(|| {
        let (mut scene, recorder, _, object_byte) = object_scene();
        scene.h.resize(Size {
            width: 700.0,
            height: 900.0,
        });
        scene.h.tick_until_idle();
        assert_eq!(scene.controller.offset_signal().peek().y, 0.0);
        observe_ime(&mut scene);
        scene.h.tick_until_idle();
        let fixed = destinations(&scene);
        let cards: Vec<_> = (0..scene.handle.page_count().unwrap())
            .map(|page| card(&scene, page))
            .collect();
        let before = committed(&scene);
        let version = scene.model.revision();
        let before_prepare = recorder.measures.get();
        recorder.configuration.set(u64::MAX);
        let marked = "WWWW ".repeat(6);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        let native = current(&scene);
        assert!(
            recorder.measures.get() > before_prepare,
            "real MAX native preparation cannot reuse the old renderer measures"
        );
        let (byte, y) =
            visible_prefix_ax_y(&scene, &native, &fixed, &cards, object_byte, marked.len());
        let before_query = recorder.measures.get();
        let surface = text(&scene);
        let after_query = recorder.measures.get();
        let actual = ax_bounds_before_object(&surface, byte);
        eprintln!("MAX_CURRENT_QUERY_NATIVE_MEASURES before={before_query},after={after_query}");
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-max-current-native-ax-reader-original")
            .unwrap();
        assert!(actual.is_some_and(|bounds|(bounds[1]-y).abs()<0.5),
            "MAX current AX reader must preserve its accepted later native destination; actual={actual:?},expected_y={y}");
        assert_eq!(
            after_query, before_query,
            "a pure current AX query cannot shape or call renderer measure"
        );
        assert!(
            Rc::ptr_eq(&native, &current(&scene)),
            "pure reader cannot replace the accepted provisional native paragraph"
        );
        assert_eq!(scene.model.revision(), version);
        assert_eq!(committed(&scene), before);
        let before_next = recorder.measures.get();
        scene.h.resize(Size {
            width: 700.0,
            height: 901.0,
        });
        scene.h.tick_until_idle();
        assert!(
            !Rc::ptr_eq(&native, &current(&scene)),
            "the next actual producer preparation remains fresh under identical MAX"
        );
        assert!(recorder.measures.get() > before_next);
        let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
        let lifted = runtime
            .focused_caret_window_rect_for_test()
            .expect("MAX accepted native IME caret remains real");
        assert_eq!(scene.ime.borrow().last(), Some(&lifted));
    });
}

#[test]
fn unadmitted_provider_change_refuses_ax_geometry_without_replacing_live_ime_caret() {
    on_main(|| {
        let (mut scene, recorder, _, _) = object_scene();
        scene.h.resize(Size {
            width: 700.0,
            height: 900.0,
        });
        scene.h.tick_until_idle();
        let version = scene.model.revision();
        let marked = "WWWW ".repeat(6);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        observe_ime(&mut scene);
        scene.h.tick_until_idle();
        let native = current(&scene);
        let caret = scene
            .handle
            .caret_rect_signal()
            .peek()
            .expect("actual accepted current CaretView");
        let events = scene.ime.borrow().len();
        assert!(events > 0, "actual sink replayed its native IME rectangle");
        let before_query = recorder.measures.get();
        recorder.configuration.set(1);
        // No input/frame is pumped: this is a pure reader after external
        // provider identity changed, before the existing preparation owner runs.
        let surface = text(&scene);
        let after_query = recorder.measures.get();
        assert_eq!(
            scene.handle.caret_rect_signal().peek(),
            Some(caret),
            "reader cannot erase the last genuine native caret stamp"
        );
        assert_eq!(
            scene.ime.borrow().len(),
            events,
            "pure refusal must not emit widget-origin IME fallback"
        );
        assert!(
            Rc::ptr_eq(&native, &current(&scene)),
            "source admission refusal cannot drop/cancel the live composition owner"
        );
        assert_eq!(scene.model.revision(), version);
        eprintln!("UNADMITTED_QUERY_NATIVE_MEASURES before={before_query},after={after_query}");
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-unadmitted-current-native-ax-original")
            .unwrap();
        assert!(
            surface.runs.iter().all(|run| run.bounds.is_none()
                && run.character_positions.is_none()
                && run.character_widths.is_none()),
            "unadmitted current provider must not manufacture committed AX geometry"
        );
        assert_eq!(
            after_query, before_query,
            "unadmitted pure reader cannot measure a replacement"
        );
        scene.h.resize(Size {
            width: 700.0,
            height: 901.0,
        });
        scene.h.tick_until_idle();
        let accepted = current(&scene);
        assert!(
            !Rc::ptr_eq(&native, &accepted),
            "ordinary native owner re-prepares the changed provider"
        );
        assert_eq!(accepted.text_byte_len(), scene.source.len() + marked.len());
        let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
        let lifted = runtime
            .focused_caret_window_rect_for_test()
            .expect("fresh owner publishes the true native CaretView");
        assert_eq!(scene.ime.borrow().last(), Some(&lifted));
        assert_eq!(scene.model.revision(), version);
    });
}
