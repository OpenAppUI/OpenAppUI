//! One runtime gesture protocol over all six editor document representations.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_platform::{
    headless::HeadlessHarness, input_recipe, Key, Modifiers, MouseButton, WindowId,
};
use openapp_text::{
    BytePos, CaretPos, DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel,
    StyledString,
};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::{
    code_area, column, rich_doc_area_shared, rich_text_area, rich_text_field, text, text_area,
    text_field, Text,
};
use openapp_widgets_testkit::{on_main, EditorProbeExt, MountSpec};
use std::ops::Range;
const SIZE: Size = Size {
    width: 600.0,
    height: 180.0,
};
const SEED: &str = "hello world again";
#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
    Label,
}
type TextSwap = Box<dyn Fn(&str)>;
struct Case {
    widget: Box<dyn Widget>,
    position: Box<dyn Fn(usize)>,
    selection: Box<dyn Fn() -> Option<Range<usize>>>,
    swap: Option<TextSwap>,
}
fn case(kind: Kind, seed: &str) -> Case {
    macro_rules! pull {
        ($builder:expr) => {{
            let builder = $builder.accessibility_label("Gesture editor");
            let handle = builder.handle();
            let position = handle.clone();
            let selection = handle.clone();
            let swap = handle.clone();
            Case {
                widget: Box::new(builder.build()),
                position: Box::new(move |byte| {
                    position.caret().unwrap().set_position(CaretPos(byte))
                }),
                selection: Box::new(move || selection.caret().unwrap().peek_selection()),
                swap: Some(Box::new(move |text| swap.set_text(text))),
            }
        }};
    }
    match kind {
        Kind::Label => {
            let value = openapp_signals::Signal::new(seed.to_owned());
            // Hunt U6-7: the binding is the editors' normalized model-USV range
            // (ASCII seeds: USV == byte).
            let selection = openapp_signals::Signal::new(None::<std::ops::Range<usize>>);
            let position = selection.clone();
            let observed = selection.clone();
            let swap = value.clone();
            Case {
                widget: Box::new(
                    text(value)
                        .selectable(true)
                        .selection(selection)
                        .accessibility_label("Gesture editor"),
                ),
                position: Box::new(move |byte| position.set(Some(byte..byte))),
                selection: Box::new(move || {
                    observed.peek().filter(|range| range.start < range.end)
                }),
                swap: Some(Box::new(move |text| swap.set(text.to_owned()))),
            }
        }
        Kind::Field => pull!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))),
        Kind::Area => pull!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))),
        Kind::RichField => pull!(rich_text_field(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::RichArea => pull!(rich_text_area(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                seed.to_owned(),
            )))
            .gutter(false)
            .accessibility_label("Gesture editor");
            let handle = widget.handle();
            let position = handle.clone();
            Case {
                widget: Box::new(widget),
                position: Box::new(move |byte| position.set_caret(byte)),
                selection: Box::new(move || handle.selection()),
                swap: None,
            }
        }
        Kind::Doc => {
            let mut doc = RichDocModel::new();
            doc.insert_text(DocCaret::start(), seed);
            let widget = rich_doc_area_shared(SharedRichDocModel::new(doc))
                .accessibility_label("Gesture editor");
            let handle = widget.handle();
            let position = handle.clone();
            Case {
                widget: Box::new(widget),
                position: Box::new(move |byte| {
                    position.set_caret(DocCaret {
                        block: 0,
                        pos: BytePos(byte),
                    })
                }),
                selection: Box::new(move || {
                    handle.selection().map(|r| {
                        assert_eq!(r.start.block, 0);
                        assert_eq!(r.end.block, 0);
                        r.start.pos.0..r.end.pos.0
                    })
                }),
                swap: None,
            }
        }
    }
}
fn mount(widget: Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
    let mut h = MountSpec::new(SIZE).unpainted().install(app);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(h.ax_focus("Gesture editor"));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn point(h: &mut HeadlessHarness<WidgetApp>, position: &dyn Fn(usize), byte: usize) -> Point {
    position(byte);
    h.tick();
    let point = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        if let Some(rect) = runtime.focused_caret_window_rect_for_test() {
            Point::new(rect.origin.x, rect.origin.y + rect.size.height / 2.0)
        } else {
            let id = h
                .find(openapp_platform::query::Query::label("Gesture editor"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let arena = runtime.arena();
            let label = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<Text>()
                .expect("only selectable Text lacks an editing caret");
            let para = label.probe().paragraph().unwrap();
            let rect = para.caret_rect(BytePos(byte));
            let origin = label.prepared_ink_origin_for_test();
            Point::new(
                origin.x + rect.origin.x,
                origin.y + rect.origin.y + rect.size.height / 2.0,
            )
        }
    };
    position(0);
    h.tick();
    point
}
fn protocol(kind: Kind) {
    on_main(move || {
        let Case {
            widget,
            position,
            selection,
            ..
        } = case(kind, SEED);
        let mut h = mount(widget);
        let at2 = point(&mut h, &*position, 2);
        let at8 = point(&mut h, &*position, 8);
        let at14 = point(&mut h, &*position, 14);
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(selection(), None, "{kind:?}: click is collapsed");
        openapp_text::shape_work::reset();
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at8,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::SHIFT,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at8,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            openapp_text::shape_work::paragraphs_built(),
            0,
            "{kind:?}: shift-click shapes no unchanged paragraph"
        );
        assert_eq!(
            selection(),
            Some(2..8),
            "{kind:?}: shift-click preserves anchor"
        );
        h.tick();
        let damage = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .last_damage_rects_for_test();
        println!("W604B1_SHIFT_DAMAGE {kind:?} {damage:?}");

        // Complete press/release cadence before the double-click's held press.
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 2,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(selection(), Some(0..5), "{kind:?}: exact origin word");
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos: at8,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos: at14,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection(),
            Some(0..17),
            "{kind:?}: word drag includes complete words"
        );
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos: at2,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection(),
            Some(0..5),
            "{kind:?}: return to origin never shrinks it"
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 2,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 3,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection(),
            Some(0..17),
            "{kind:?}: triple click includes whole logical line"
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at14,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection(),
            Some(2..14),
            "{kind:?}: release-only drag extends through the same tolerance"
        );
        position(8);
        h.tick();
        h.raw_key(Key::Home, true, Modifiers::SHIFT, None);
        assert_eq!(selection(), Some(0..8), "{kind:?}: shift-Home");
        h.raw_key(Key::End, true, Modifiers::SHIFT, None);
        assert_eq!(
            selection(),
            Some(8..17),
            "{kind:?}: shift-End keeps the original anchor"
        );
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: at2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();
        openapp_text::shape_work::reset();
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos: at14,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();
        let damage = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .last_damage_rects_for_test();
        assert_eq!(damage.len(), 1, "{kind:?}: one changed selection row");
        assert!(
            damage[0].size.height <= 24.0,
            "{kind:?}: only the stock 14px text row plus its damage halo is painted: {damage:?}"
        );
        assert!(
            damage[0].contains(openapp_geo::Point::new(at2.x, at2.y)),
            "{kind:?}: row damage covers the selection anchor"
        );
        println!("W604B1_DRAG_DAMAGE {kind:?} {damage:?}");
        assert_eq!(
            openapp_text::shape_work::paragraphs_built(),
            0,
            "{kind:?}: drag shapes no unchanged paragraph"
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: at14,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    });
}
fn stale_swap(kind: Kind) {
    on_main(move || {
        let Case {
            widget,
            position,
            selection,
            swap,
        } = case(kind, "WWWWWWWW");
        let mut h = mount(widget);
        let old2 = point(&mut h, &*position, 2);
        let old7 = point(&mut h, &*position, 7);
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: old2,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        swap.as_ref().unwrap()("iiiiiiii");
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos: old7,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: old7,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection().map(|range| range.end),
            Some(8),
            "{kind:?}: held drag after same-frame swap uses the current paragraph"
        );
        swap.as_ref().unwrap()("WWWWWWWW");
        h.tick();
        // No frame between model replacement and pointer dispatch. The old wide
        // paragraph would resolve byte 7; the current narrow text ends before x.
        swap.unwrap()("iiiiiiii");
        h.dispatch_event(
            &input_recipe::MouseDown {
                pos: old7,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::SHIFT,
            }
            .build(),
        );
        h.dispatch_event(
            &input_recipe::MouseUp {
                pos: old7,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            selection().map(|range| range.end),
            Some(8),
            "{kind:?}: pointer must hit current narrow text, never the prior wide paragraph"
        );
    });
}
macro_rules! gesture {
    ($name:ident, $kind:ident) => {
        #[test]
        fn $name() {
            protocol(Kind::$kind);
        }
    };
}
gesture!(field_gesture_protocol, Field);
gesture!(area_gesture_protocol, Area);
gesture!(rich_field_gesture_protocol, RichField);
gesture!(rich_area_gesture_protocol, RichArea);
gesture!(code_gesture_protocol, Code);
gesture!(document_gesture_protocol, Doc);
macro_rules! stale {
    ($name:ident, $kind:ident) => {
        #[test]
        fn $name() {
            stale_swap(Kind::$kind);
        }
    };
}
stale!(field_stale_swap, Field);
stale!(area_stale_swap, Area);
stale!(rich_field_stale_swap, RichField);
stale!(rich_area_stale_swap, RichArea);

gesture!(selectable_text_gesture_protocol, Label);

#[test]
fn selection_frames_light_dark_ltr_rtl_at_4x() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_geo::LayoutDirection;
        use openapp_style::Theme;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch6/w6-04b1/frames");
        for (mode, theme, direction) in [
            ("light-ltr", Theme::light(), LayoutDirection::Ltr),
            ("light-rtl", Theme::light(), LayoutDirection::Rtl),
            ("dark-ltr", Theme::dark(), LayoutDirection::Ltr),
            ("dark-rtl", Theme::dark(), LayoutDirection::Rtl),
        ] {
            for kind in [
                Kind::Field,
                Kind::Area,
                Kind::RichField,
                Kind::RichArea,
                Kind::Code,
                Kind::Doc,
                Kind::Label,
            ] {
                let trace = openapp_trace::TestSubscriber::install();
                let Case {
                    widget,
                    position,
                    selection,
                    ..
                } = case(kind, SEED);
                let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)))
                    .theme(openapp_signals::Signal::new(theme.clone()));
                let mut h = MountSpec::new(SIZE)
                    .scale_factor(4.0)
                    .unpainted()
                    .configure(move |app: &mut WidgetApp| {
                        app.set_layout_direction(WindowId::MAIN, direction)
                    })
                    .install(app);
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert!(h.ax_focus("Gesture editor"));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let at2 = point(&mut h, &*position, 2);
                let at14 = point(&mut h, &*position, 14);
                let case_dir = root.join(format!("{mode}-{kind:?}"));
                let resting = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &case_dir.join("rest"),
                    Some(trace.subscriber()),
                )
                .unwrap();
                h.dispatch_event(
                    &input_recipe::MouseDown {
                        pos: at2,
                        button: MouseButton::Left,
                        click_count: 1,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &input_recipe::MouseUp {
                        pos: at2,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick();
                h.dispatch_event(
                    &input_recipe::MouseDown {
                        pos: at2,
                        button: MouseButton::Left,
                        click_count: 2,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick();
                assert_eq!(
                    selection(),
                    Some(0..5),
                    "{mode}/{kind:?}: word frame is exact"
                );
                let word = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &case_dir.join("word"),
                    Some(trace.subscriber()),
                )
                .unwrap();
                assert_ne!(
                    word.hashes["frame.png"], resting.hashes["frame.png"],
                    "word selection moves real pixels"
                );
                h.dispatch_event(
                    &input_recipe::MouseUp {
                        pos: at2,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &input_recipe::MouseDown {
                        pos: at2,
                        button: MouseButton::Left,
                        click_count: 1,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &input_recipe::MouseMove {
                        pos: at14,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick();
                assert_eq!(
                    selection(),
                    Some(2..14),
                    "{mode}/{kind:?}: drag frame is exact"
                );
                let drag = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &case_dir.join("drag"),
                    Some(trace.subscriber()),
                )
                .unwrap();
                assert_ne!(
                    drag.hashes["frame.png"], resting.hashes["frame.png"],
                    "drag selection moves real pixels"
                );
                println!("W604B1_LOOK {}", case_dir.display());
                h.dispatch_event(
                    &input_recipe::MouseUp {
                        pos: at14,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            }
        }
    });
}
