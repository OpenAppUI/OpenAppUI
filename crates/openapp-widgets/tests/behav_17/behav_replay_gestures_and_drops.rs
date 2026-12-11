use crate::common;
use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{
    input_trace::{InputTrace, Recorder},
    EventResult, Modifiers, MouseButton, UiEvent,
};
use openapp_signals::Signal;
use openapp_widget::{DroppedFiles, EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use std::rc::Rc;

const SIZE: Size = Size {
    width: 240.0,
    height: 100.0,
};
#[derive(Clone)]
struct Model {
    zoom: Signal<f32>,
    angle: Signal<f32>,
    hover: Signal<bool>,
    file_leaves: Signal<u32>,
    drag_hover: Signal<bool>,
    drag_leaves: Signal<u32>,
    drag_cancelled: Signal<u32>,
    document: Signal<String>,
    source: Signal<Vec<String>>,
    target: Signal<Vec<String>>,
}
impl Model {
    fn new() -> Self {
        Self {
            zoom: Signal::new(1.0),
            angle: Signal::new(0.0),
            hover: Signal::new(false),
            file_leaves: Signal::new(0),
            drag_hover: Signal::new(false),
            drag_leaves: Signal::new(0),
            drag_cancelled: Signal::new(0),
            document: Signal::new(String::new()),
            source: Signal::new(vec!["note-42".into()]),
            target: Signal::new(Vec::new()),
        }
    }
}
struct Canvas(Model);
impl Renderable for Canvas {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(Color::rgb(
                (self.0.zoom.get() * 40.0) as u8,
                (self.0.angle.get().abs() * 100.0) as u8,
                self.0.document.get().len() as u8,
            )),
        );
    }
}
impl Widget for Canvas {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::Magnify {
                delta, modifiers, ..
            } => {
                assert!(modifiers.shift);
                self.0.zoom.set(self.0.zoom.peek() * (1.0 + delta));
            }
            UiEvent::Rotate {
                delta, modifiers, ..
            } => {
                assert!(modifiers.alt);
                self.0.angle.set(self.0.angle.peek() + delta);
            }
            UiEvent::InternalDragCancelled => {
                self.0.drag_cancelled.set(self.0.drag_cancelled.peek() + 1)
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        {
            let model = self.0.clone();
            let enter = self.0.clone();
            let leave = self.0.clone();
            mount.drop_target({ let handler=Rc::new(move |payload, _| {
                    model.source.update(|s| s.retain(|v| *v != payload));
                    model.target.update(|t| t.push(payload));
                }); let accept=Rc::new(|any: &dyn std::any::Any, pos:openapp_geo::space::Point<openapp_geo::space::Local>| any.is::<String>() && pos.x > 100.0);let enter=Rc::new(move |_: &dyn std::any::Any| enter.drag_hover.set(true)); let leave=Rc::new(move || {
                    leave.drag_hover.set(false);
                    leave.drag_leaves.set(leave.drag_leaves.peek() + 1);
                }); openapp_widget::DropDecl::new(move |value: String, pos| handler(value,pos)).resolve(move |value, pos| accept(value as &dyn std::any::Any,pos).then_some(openapp_widget::DropPlacement::Accept)).enter_probe_for_test(move |value| enter(value as &dyn std::any::Any)).leave_probe_for_test(move || leave()) });
        }
        {
            let source = self.0.source.clone();
            mount.drag_source(
                openapp_widget::DragSourceDecl::<String>::new(move |_| source.peek()[0].clone())
                    .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
            );
        }
        {
            // U5-10 — OS file drops: a one-path payload only; the commit loads the file.
            let (model, enter, leave) = (self.0.clone(), self.0.clone(), self.0.clone());
            mount.drop_target(
                openapp_widget::DropDecl::new(move |files: DroppedFiles, _| {
                    model
                        .document
                        .set(std::fs::read_to_string(&files.paths[0]).unwrap())
                })
                .resolve(|files: &DroppedFiles, _| {
                    (files.paths.len() == 1).then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |_| enter.hover.set(true))
                .leave_probe_for_test(move || {
                    leave.hover.set(false);
                    leave.file_leaves.set(leave.file_leaves.peek() + 1);
                }),
            );
        }
    }
}
fn mount(model: Model) -> openapp_platform::headless::HeadlessHarness<WidgetApp> {
    common::mount(SIZE, move || Canvas(model))
}
fn record_live(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    events: &[UiEvent],
) -> InputTrace {
    let mut bytes = Vec::new();
    {
        let mut recorder = Recorder::new(&mut bytes, SIZE, 1.0).unwrap();
        for event in events {
            recorder.record(event).expect("input must be recordable");
            h.dispatch_event(event);
            recorder.record_prepare_frame().unwrap();
            recorder.record_frame().unwrap();
            recorder.record_update().unwrap();
            h.tick();
        }
    }
    InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap()
}
// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=recorded pinch/rotation reach widget state and pixels through runtime dispatch
#[test]
fn gestures_replay_zoom_rotation_and_pixels() {
    common::on_main(|| {
        let model = Model::new();
        let mut live = mount(model.clone());
        let trace = record_live(
            &mut live,
            &[
                UiEvent::Magnify {
                    pos: Point::new(40.0, 30.0),
                    delta: 0.5,
                    modifiers: Modifiers::SHIFT,
                },
                UiEvent::Rotate {
                    pos: Point::new(40.0, 30.0),
                    delta: 0.25,
                    modifiers: Modifiers::ALT,
                    phase: openapp_platform::ScrollPhase::Moved,
                },
            ],
        );
        assert_eq!(model.zoom.peek(), 1.5);
        assert_eq!(model.angle.peek(), 0.25);
        let pixel = live.pixel_at(20, 20);
        drop(live);
        let model = Model::new();
        let mut replay = mount(model.clone());
        replay.replay(&trace);
        assert_eq!(model.zoom.peek(), 1.5);
        assert_eq!(model.angle.peek(), 0.25);
        assert_eq!(replay.pixel_at(20, 20), pixel);
    });
}
// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=file hover cancellation and drop replay actual document loading from a controlled fixture
#[test]
fn file_drop_replays_document_load_and_hover_cancel() {
    common::on_main(|| {
        let path =
            std::env::temp_dir().join(format!("openapp-replay-{}-ü space.txt", std::process::id()));
        std::fs::write(&path, "fixture document").unwrap();
        let model = Model::new();
        let mut live = mount(model.clone());
        let pos = Point::new(40.0, 30.0);
        let trace = record_live(
            &mut live,
            &[
                UiEvent::FileHovered {
                    paths: vec![path.clone()],
                    pos,
                },
                UiEvent::FileHoveredCancelled,
                UiEvent::FileHovered {
                    paths: vec![path.clone()],
                    pos,
                },
                UiEvent::FileDrop {
                    paths: vec![path.clone()],
                    pos,
                },
            ],
        );
        assert_eq!(model.document.peek(), "fixture document");
        assert!(!model.hover.peek());
        assert_eq!(
            model.file_leaves.peek(),
            2,
            "one leave per file hover: the cancel and the drop"
        );
        drop(live);
        let model = Model::new();
        let mut replay = mount(model.clone());
        replay.replay(&trace);
        assert_eq!(model.document.peek(), "fixture document");
        assert!(!model.hover.peek());
        assert_eq!(
            model.file_leaves.peek(),
            2,
            "one leave per file hover: the cancel and the drop"
        );
        std::fs::remove_file(path).unwrap();
    });
}
// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=pointer replay regenerates typed drag payload from the source and moves it to the accepting target
#[test]
fn internal_drag_replays_typed_model_transfer() {
    common::on_main(|| {
        let model = Model::new();
        let mut live = mount(model.clone());
        let trace = record_live(
            &mut live,
            &[
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(20.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(40.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(180.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(180.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ],
        );
        assert!(model.source.peek().is_empty());
        assert_eq!(model.target.peek(), vec!["note-42"]);
        drop(live);
        let model = Model::new();
        let mut replay = mount(model.clone());
        replay.replay(&trace);
        assert!(model.source.peek().is_empty());
        assert_eq!(model.target.peek(), vec!["note-42"]);
    });
}

// SEAM-TEST-TAXONOMY: cell=InputSession × L8; kind=mechanism-witness; mechanism=two real WidgetApp runtimes share reactive state while retaining independent frame history
#[test]
fn session_replay_updates_shared_widgets_in_two_windows() {
    use openapp_platform::{
        headless_session::SessionHarness,
        input_session::{InputSession, SessionRecorder},
        WindowConfig, WindowId,
    };
    common::on_main(|| {
        let a = WindowId::MAIN;
        let b = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        let model = Model::new();
        let main = model.clone();
        let other = model.clone();
        let app = WidgetApp::new_once(move || WidgetApp::root(Canvas(main)))
            .with_per_window_body(move |_| Box::new(Canvas(other.clone())));
        let mut bytes = Vec::new();
        {
            let mut r = SessionRecorder::new(&mut bytes).unwrap();
            r.window(a, SIZE, 1.0).unwrap();
            r.window(b, SIZE, 2.0).unwrap();
            r.update().unwrap();
            for id in [a, b] {
                r.prepare_frame(id).unwrap();
                r.frame(id).unwrap();
            }
            r.record(
                a,
                &UiEvent::Magnify {
                    pos: Point::new(40.0, 30.0),
                    delta: 0.5,
                    modifiers: Modifiers::SHIFT,
                },
            )
            .unwrap();
            r.record(
                b,
                &UiEvent::Rotate {
                    pos: Point::new(40.0, 30.0),
                    delta: 0.25,
                    modifiers: Modifiers::ALT,
                    phase: openapp_platform::ScrollPhase::Moved,
                },
            )
            .unwrap();
            r.update().unwrap();
            r.prepare_frame(b).unwrap();
            r.frame(b).unwrap();
        }
        let trace = InputSession::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        let mut h = SessionHarness::new(app);
        h.replay(&trace, |_| WindowConfig::default()).unwrap();
        assert_eq!(model.zoom.peek(), 1.5);
        assert_eq!(model.angle.peek(), 0.25);
        assert_eq!(
            h.pixel_at(a, 20, 20),
            Some([40, 0, 0, 255]),
            "window A retains its earlier frame"
        );
        assert_eq!(
            h.pixel_at(b, 40, 40),
            Some([60, 25, 0, 255]),
            "window B paints shared changes from both windows"
        );
        assert!(h.app().runtime(a).is_some());
        assert!(h.app().runtime(b).is_some());
    });
}
// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=recorded drag rejection and focus-loss cancellation cannot transfer a typed payload
#[test]
fn internal_drag_cancel_and_rejection_replay_without_transfer() {
    common::on_main(|| {
        for cancel in [false, true] {
            let mut events = vec![
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(20.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(40.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ];
            if cancel {
                events.push(UiEvent::FocusLost);
            }
            events.push(
                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(if cancel { 180.0 } else { 40.0 }, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let model = Model::new();
            let mut live = mount(model.clone());
            let trace = record_live(&mut live, &events);
            assert_eq!(model.source.peek(), vec!["note-42"], "cancel={cancel}");
            assert!(model.target.peek().is_empty());
            drop(live);
            let model = Model::new();
            let mut replay = mount(model.clone());
            replay.replay(&trace);
            assert_eq!(model.source.peek(), vec!["note-42"], "cancel={cancel}");
            assert!(model.target.peek().is_empty());
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=Escape cancels active/pending typed drags, clears hover once and cannot restart without a new press, in live dispatch and replay
#[test]
fn escape_cancels_typed_drag_and_allows_a_fresh_drag() {
    common::on_main(|| {
        let down = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(20.0, 30.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let over = openapp_platform::input_recipe::MouseMove {
            pos: Point::new(180.0, 30.0),
            modifiers: Modifiers::NONE,
        }
        .build();
        let up = openapp_platform::input_recipe::MouseUp {
            pos: Point::new(180.0, 30.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build();
        let escape = openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Escape,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        for active in [false, true] {
            let model = Model::new();
            let mut live = mount(model.clone());
            let mut events = vec![down.clone()];
            if active {
                events.push(over.clone());
            }
            events.extend([escape.clone(), over.clone(), up.clone()]);
            let trace = record_live(&mut live, &events);
            assert_eq!(
                model.source.peek(),
                vec!["note-42"],
                "Escape cancels before release; active={active}"
            );
            assert!(model.target.peek().is_empty());
            assert!(!model.drag_hover.peek());
            assert_eq!(model.drag_cancelled.peek(), u32::from(active));
            assert_eq!(model.drag_leaves.peek(), u32::from(active));
            let next = record_live(&mut live, &[down.clone(), over.clone(), up.clone()]);
            assert!(model.source.peek().is_empty());
            assert_eq!(model.target.peek(), vec!["note-42"]);
            drop(live);
            let model = Model::new();
            let mut replay = mount(model.clone());
            replay.replay(&trace);
            assert_eq!(model.source.peek(), vec!["note-42"]);
            assert!(model.target.peek().is_empty());
            assert!(!model.drag_hover.peek());
            assert_eq!(model.drag_cancelled.peek(), u32::from(active));
            assert_eq!(model.drag_leaves.peek(), u32::from(active));
            replay.replay(&next);
            assert!(model.source.peek().is_empty());
            assert_eq!(model.target.peek(), vec!["note-42"]);
        }
    });
}
