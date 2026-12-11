//! plat-12 automated emoji protocol through the raw-winit replay boundary.
//! Candidate evidence is the production Runtime WindowSink output, not native IMM/TSF UI.
//! Existing scroll/transform/multiline and pixel-anchor witnesses remain intact.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::ime_trace::{to_ui_events, ImeTraceEvent};
use openapp_platform::{ImeState, Modifiers, MouseButton, WindowId};
use openapp_text::{install_default_text_model_registry_factory, EditHistory, GapBuffer};
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;
use openapp_widgets_testkit::{on_main, MountSpec, RecordingWindowSink, WindowSinkEvent};

fn feed(h: &mut HeadlessHarness<WidgetApp>, event: ImeTraceEvent) {
    for ui in to_ui_events(&event) {
        h.dispatch_event(&ui);
    }
    for _ in 0..3 {
        let _ = h.tick();
    }
}

fn same_rect(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.05
        && (a.origin.y - b.origin.y).abs() < 0.05
        && (a.size.width - b.size.width).abs() < 0.05
        && (a.size.height - b.size.height).abs() < 0.05
}

// SEAM-TEST-TAXONOMY: cell=plat-12 × emoji-protocol; kind=mechanism-witness; mechanism=raw byte4/byte8 preedit cursors become scalar1/scalar2 caret positions and the production candidate-area publisher agrees with caret geometry; commit/cancel preserve the actual model
#[test]
fn raw_two_emoji_preedit_commit_cancel_and_candidate_area_follow_byte_cursor() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 160.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let id = handle.widget_id().expect("field laid out");
        let bounds = h.widget_bounds(id).expect("field native bounds");
        let point = Point::new(
            bounds.origin.x + 5.0,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        for _ in 0..2 {
            let _ = h.tick();
        }
        assert_eq!(handle.caret().expect("focused caret").peek_position().0, 0);

        let published = Rc::new(RecordingWindowSink::default());
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .bind_window_sink(published.clone());

        let mut anchors = Vec::new();
        for (bytes, scalar) in [(4, 1), (8, 2)] {
            let _ = published.take_events();
            feed(
                &mut h,
                ImeTraceEvent::Preedit {
                    text: "😀😀".into(),
                    cursor: Some((bytes, bytes)),
                },
            );
            assert_eq!(
                handle.caret().expect("composing caret").peek_position().0,
                scalar,
                "UTF-8 byte{bytes} must be scalar{scalar} in the model caret"
            );
            let runtime = h.app().runtime(WindowId::MAIN).expect("main runtime");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { cursor_range, .. }
                if cursor_range == (bytes, bytes))
            );
            let anchor = published
                .take_events()
                .into_iter()
                .rev()
                .find_map(|event| {
                    if let WindowSinkEvent::ImeCursorArea(rect) = event {
                        Some(rect)
                    } else {
                        None
                    }
                })
                .expect("real caret move publishes candidate area");
            let caret = runtime
                .focused_caret_window_rect_for_test()
                .expect("painted caret geometry");
            assert!(
                same_rect(anchor, caret),
                "published {anchor:?}, caret {caret:?}"
            );
            assert!(anchor.size.width > 0.0 && anchor.size.height > 0.0);
            anchors.push(anchor);
        }
        assert!(
            anchors[1].origin.x > anchors[0].origin.x,
            "the second-emoji anchor must advance beyond the first"
        );

        feed(
            &mut h,
            ImeTraceEvent::Commit {
                text: "😀😀".into(),
            },
        );
        assert_eq!(
            handle.text(),
            "😀😀",
            "commit replaces provisional preedit once"
        );
        assert_eq!(
            handle.caret().expect("committed caret").peek_position().0,
            2
        );
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            ImeState::Idle
        );

        feed(
            &mut h,
            ImeTraceEvent::Preedit {
                text: "😀😀".into(),
                cursor: Some((4, 4)),
            },
        );
        assert!(
            matches!(
                h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                ImeState::Composing {
                    cursor_range: (4, 4),
                    ..
                }
            ),
            "second composition must exist before cancellation"
        );
        assert_eq!(
            handle
                .caret()
                .expect("second composing caret")
                .peek_position()
                .0,
            3,
            "two committed scalars plus the first provisional emoji"
        );
        feed(
            &mut h,
            ImeTraceEvent::Preedit {
                text: String::new(),
                cursor: None,
            },
        );
        assert_eq!(
            handle.text(),
            "😀😀",
            "empty-preedit cancellation restores committed model"
        );
        assert_eq!(
            handle.caret().expect("restored caret").peek_position().0,
            2,
            "cancellation restores the committed scalar caret"
        );
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
            ImeState::Idle
        );
    });
}
