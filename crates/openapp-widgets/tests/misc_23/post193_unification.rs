//! Public-API regressions for the post-193 state ownership changes.
use openapp_text::{BytePos, UndoableTextModel};

fn history_policy<M: UndoableTextModel>(mut model: M) {
    model.replace(BytePos(3)..BytePos(3), "d").unwrap();
    model.set_composition(4..4, "X");
    assert!(model.undo().is_some());
    assert_eq!(model.text_slice(BytePos(0)..model.len()), "abc");
    assert_eq!(model.composition_range(), None);
    model.commit_composition();
    assert!(model.undo().is_none());
    model.set_composition(1..2, "YYY");
    assert!(model.redo().is_some());
    assert_eq!(model.text_slice(BytePos(0)..model.len()), "abcd");
    assert_eq!(model.composition_range(), None);
    model.commit_composition();
    model.undo();
    assert_eq!(model.text_slice(BytePos(0)..model.len()), "abc");
}
#[test]
fn history_restore_cancels_composition_in_plain_and_styled_models() {
    history_policy(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("abc"),
    ));
    history_policy(openapp_text::StyledString::with_text(
        "abc",
        openapp_text::RichStyle::plain(),
    ));
}

use openapp_geo::space::{Committed, Rect};
use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetInternals};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Target {
    text: Rc<RefCell<String>>,
    revision: Rc<Cell<u64>>,
    tracked: bool,
}
impl Renderable for Target {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Target {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn as_findable(&self) -> Option<&dyn Findable> {
        Some(self)
    }
}
impl Findable for Target {
    fn find(&self, query: &str, _: FindOptions) -> Vec<FindMatch> {
        self.text
            .borrow()
            .match_indices(query)
            .map(|(i, _)| FindMatch::bytes(i..i + query.len()))
            .collect()
    }
    fn find_revision(&self) -> Option<u64> {
        self.tracked.then_some(self.revision.get())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.text.borrow().len())
    }
    fn replace(&self, m: FindMatch, with: &str) -> bool {
        self.text
            .borrow_mut()
            .replace_range(m.byte_range().unwrap(), with);
        self.revision.set(self.revision.get() + 1);
        true
    }
}
#[test]
fn live_find_refreshes_targets_and_advances_beyond_replacement() {
    openapp_text::install_default_text_model_registry_factory();
    openapp_test_worker::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            for tracked in [false, true] {
                let text = Rc::new(RefCell::new("foo foo".to_owned()));
                let revision = Rc::new(Cell::new(0));
                let mut arena = WidgetArena::new();
                let (id, _) = arena.insert(Box::new(Target {
                    text: text.clone(),
                    revision: revision.clone(),
                    tracked,
                }));
                let mut owner = openapp_widgets::find_bar_surface(&arena, Some(id));
                owner.as_mut().register_children(&mut arena);
                let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                    owner.as_find_bar_overlay_mut().unwrap(),
                );
                bar.set_search_query(&arena, "foo");
                let replacement = bar.overlay_replace_field_id().unwrap();
                let mut stack = openapp_widget::InterceptionStack::new();
                let mut effects = openapp_widget::DispatchEffects::default();
                let mut ctx = openapp_widget::EventCtx::new(&scope, &mut stack, &mut effects);
                arena.get(replacement).unwrap().handle(
                    &mut ctx,
                    &openapp_platform::input_recipe::TextInput {
                        text: "foo!".into(),
                    }
                    .build(),
                );
                assert!(bar.replace_one(&arena));
                assert!(bar.replace_one(&arena));
                assert_eq!(&*text.borrow(), "foo! foo!");
                *text.borrow_mut() = "bar bar".into();
                revision.set(99);
                assert!(!bar.replace_one(&arena));
                assert_eq!(&*text.borrow(), "bar bar");
                *text.borrow_mut() = "foo".into();
                revision.set(100);
                assert!(bar.recompute_if_query_changed(&arena));
                assert_eq!(bar.match_count_for_test(), 1);
            }
        });
    });
}

#[test]
fn rotation_phases_survive_recording_and_legacy_traces() {
    use openapp_platform::{
        input_trace::{InputTrace, Recorder},
        Modifiers, ScrollPhase, UiEvent,
    };
    let phases = [ScrollPhase::Started, ScrollPhase::Moved, ScrollPhase::Ended];
    let mut bytes = Vec::new();
    {
        let mut recorder = Recorder::new(
            &mut bytes,
            openapp_geo::Size {
                width: 100.0,
                height: 100.0,
            },
            1.0,
        )
        .unwrap();
        for phase in phases {
            recorder
                .record(&UiEvent::Rotate {
                    pos: openapp_geo::space::Point::new(1.0, 2.0),
                    delta: 0.25,
                    modifiers: Modifiers::NONE,
                    phase,
                })
                .unwrap();
        }
    }
    let trace = InputTrace::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    for (step, expected) in trace.steps.iter().zip(phases) {
        assert!(
            matches!(step.event.to_ui_event(), Some(UiEvent::Rotate {phase,..}) if phase == expected)
        );
    }
    let legacy =
        InputTrace::parse("input-trace 3\nwindow 100 100 scale 1\n+0 rotate 1 2 0.25 mods=none\n")
            .unwrap();
    assert!(matches!(
        legacy.steps[0].event.to_ui_event(),
        Some(UiEvent::Rotate {
            phase: ScrollPhase::Moved,
            ..
        })
    ));
}
