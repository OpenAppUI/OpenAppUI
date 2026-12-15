//! Submission is an editing contract, never configured by event observation.
//! Owner ruling 2026-09-13: Shift+Enter submits by default in every tier; the
//! `submit_key(SubmitKey::Enter)` opt-in restores Enter-to-submit (and moves an
//! area's newline to Shift+Enter).
use openapp_geo::WidgetId;
use openapp_platform::{EventResult, Key, Modifiers, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, SubmitFocus, SubmitKey, Widget, WidgetHandle};
use openapp_widgets::{column, rich_text_area, rich_text_field, text_area, text_field};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, num::NonZeroU64, rc::Rc};

#[derive(Clone, Copy)]
enum Kind {
    Field,
    RichField,
    Area,
    RichArea,
}
impl Kind {
    fn multiline(self) -> bool {
        matches!(self, Self::Area | Self::RichArea)
    }
}
struct Fixture {
    rt: Runtime,
    editor: WidgetId,
    target: WidgetId,
    policy: Signal<SubmitFocus>,
    key: Signal<SubmitKey>,
    text: Box<dyn Fn() -> String>,
    submissions: Rc<RefCell<Vec<String>>>,
}
impl Fixture {
    // 0: event never requested, 1: requested but unsubscribed, 2: subscribed.
    fn new(kind: Kind, observation: u8) -> Self {
        Self::with_read_only(kind, observation, false)
    }
    fn with_read_only(kind: Kind, observation: u8, read_only: bool) -> Self {
        openapp_text::caret::install_default_text_model_registry_factory();
        let policy = Signal::new(SubmitFocus::Keep);
        let key = Signal::new(SubmitKey::ShiftEnter);
        let submissions = Rc::new(RefCell::new(Vec::new()));
        macro_rules! build {
            ($builder:expr) => {{
                let builder = $builder
                    .submit_focus(policy.clone())
                    .submit_key(key.clone())
                    .read_only(read_only);
                if observation > 0 {
                    let event = builder.submitted();
                    if observation == 2 {
                        let sink = submissions.clone();
                        event.listen(move |text| sink.borrow_mut().push(text.to_string()));
                    }
                }
                let handle = builder.handle();
                (
                    Box::new(builder.build()) as Box<dyn Widget>,
                    Box::new(move || handle.text().with(str::to_owned)) as Box<dyn Fn() -> String>,
                )
            }};
        }
        let (editor, text) = match kind {
            Kind::Field => build!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "draft".to_string()
            )))),
            Kind::Area => build!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "draft".to_string()
            )))),
            Kind::RichField => build!(rich_text_field(StyledString::with_text(
                "draft",
                RichStyle::plain()
            ))),
            Kind::RichArea => build!(rich_text_area(StyledString::with_text(
                "draft",
                RichStyle::plain()
            ))),
        };
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(88700).unwrap()));
        let root = rt.scope_run(|| {
            column()
                .child_boxed(editor)
                .child(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build())
        });
        let root = rt.insert_dyn_scoped(Box::new(root)).0;
        rt.set_root(root);
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        assert_eq!(children.len(), 2);
        let editor = children[0];
        let target = children[1];
        rt.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(editor));
        Self {
            rt,
            editor,
            target,
            policy,
            key,
            text,
            submissions,
        }
    }
    fn enter(&mut self, shift: bool) -> EventResult {
        let r = {
            let __w606_arg_0 = shift;
            let __w606_receiver = &mut *self;
            let shift: bool = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: if shift {
                        Modifiers::SHIFT
                    } else {
                        Modifiers::NONE
                    },
                    repeat: false,
                }
                .build(),
            )
        };
        SignalRuntime::flush();
        r
    }

    fn focused(&self) -> Option<WidgetId> {
        self.rt.focus().focused().map(|h| h.id())
    }
}
fn submit_contract(kind: Kind, observation: u8) {
    on_main(move || {
        let mut f = Fixture::new(kind, observation);
        f.enter(true);
        assert_eq!((f.text)(), "draft", "submission must not modify the model");
        assert_eq!(
            f.focused(),
            Some(f.editor),
            "default submission keeps focus"
        );
        assert_eq!(
            &*f.submissions.borrow(),
            if observation == 2 {
                vec!["draft".to_string()]
            } else {
                vec![]
            }
            .as_slice()
        );
    });
}
fn newline_contract(kind: Kind, observation: u8) {
    on_main(move || {
        let mut f = Fixture::new(kind, observation);
        f.policy.set(SubmitFocus::Release);
        f.enter(false);
        assert_eq!((f.text)().matches('\n').count(), 1);
        assert_eq!((f.text)().replace('\n', ""), "draft");
        assert!(
            f.submissions.borrow().is_empty(),
            "newline is never submission"
        );
        assert_eq!(
            f.focused(),
            Some(f.editor),
            "newline must not run submission focus policy"
        );
    });
}
fn focus_contract(kind: Kind, transfer: bool) {
    on_main(move || {
        let mut f = Fixture::new(kind, 2);
        // Exercise a live policy change after mounting and a prior submission.
        f.enter(true);
        assert_eq!(f.focused(), Some(f.editor));
        f.policy.set(if transfer {
            SubmitFocus::To(f.target)
        } else {
            SubmitFocus::Release
        });
        f.enter(true);
        assert_eq!(f.focused(), transfer.then_some(f.target));
        assert_eq!((f.text)(), "draft");
        assert_eq!(&*f.submissions.borrow(), &["draft", "draft"]);
    });
}
fn stale_target_contract(kind: Kind, removed: bool) {
    on_main(move || {
        let mut f = Fixture::new(kind, 2);
        let target = if removed {
            drop(f.rt.arena_mut().remove(f.target));
            assert!(f.rt.arena().get(f.target).is_none());
            f.target
        } else {
            WidgetId::from_raw(NonZeroU64::new(u64::MAX).unwrap())
        };
        f.policy.set(SubmitFocus::To(target));
        f.enter(true);
        assert_eq!(
            f.focused(),
            Some(f.editor),
            "invalid targets must not release current focus"
        );
        assert_eq!((f.text)(), "draft");
        assert_eq!(&*f.submissions.borrow(), &["draft"]);
    });
}
fn deferred_submission_contract(kind: Kind) {
    on_main(move || {
        let mut f = Fixture::new(kind, 2);
        {
            let __w606_arg_0 = true;
            let __w606_receiver = &mut f;
            let shift: bool = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: if shift {
                        Modifiers::SHIFT
                    } else {
                        Modifiers::NONE
                    },
                    repeat: false,
                }
                .build(),
            )
        };
        assert!(
            f.submissions.borrow().is_empty(),
            "event subscribers run at the signal boundary, not inside widget dispatch"
        );
        assert_eq!((f.text)(), "draft");
        SignalRuntime::flush();
        assert_eq!(&*f.submissions.borrow(), &["draft"]);
        SignalRuntime::flush();
        assert_eq!(
            f.submissions.borrow().len(),
            1,
            "later flushes do not repeat submission"
        );
    });
}
/// Default contract: a plain Enter is NOT a single-line field's business — no
/// submission, no model change, and the event is returned unhandled so an
/// enclosing default action may take it.
fn plain_enter_field_contract(kind: Kind) {
    on_main(move || {
        let mut f = Fixture::new(kind, 2);
        f.policy.set(SubmitFocus::Release);
        assert_eq!(
            f.enter(false),
            EventResult::Ignored,
            "a default field leaves a plain Enter unhandled"
        );
        assert_eq!((f.text)(), "draft");
        assert!(
            f.submissions.borrow().is_empty(),
            "plain Enter never submits by default"
        );
        assert_eq!(f.focused(), Some(f.editor), "no submission policy ran");
    });
}
/// The `SubmitKey::Enter` opt-in (read LIVE at the keystroke): plain Enter
/// submits in every tier; in an area Shift+Enter then inserts the newline; a
/// field still submits on Shift+Enter. Flipping back restores the default.
fn enter_opt_in_contract(kind: Kind) {
    on_main(move || {
        let mut f = Fixture::new(kind, 2);
        f.key.set(SubmitKey::Enter);
        assert_eq!(f.enter(false), EventResult::Handled);
        assert_eq!(
            (f.text)(),
            "draft",
            "an opted-in Enter submits without editing"
        );
        assert_eq!(&*f.submissions.borrow(), &["draft"]);
        f.enter(true);
        if kind.multiline() {
            assert_eq!(
                (f.text)().matches('\n').count(),
                1,
                "under the opt-in an area's Shift+Enter inserts the newline"
            );
            assert_eq!(
                &*f.submissions.borrow(),
                &["draft"],
                "the newline is not a submission"
            );
        } else {
            assert_eq!((f.text)(), "draft");
            assert_eq!(
                &*f.submissions.borrow(),
                &["draft", "draft"],
                "a field submits on both"
            );
        }
        // Live flip back to the default: plain Enter is a newline (area) or
        // unhandled (field) again.
        f.key.set(SubmitKey::ShiftEnter);
        let before = f.submissions.borrow().len();
        let r = f.enter(false);
        if kind.multiline() {
            assert_eq!((f.text)().matches('\n').count(), 2);
        } else {
            assert_eq!(r, EventResult::Ignored);
            assert_eq!((f.text)(), "draft");
        }
        assert_eq!(
            f.submissions.borrow().len(),
            before,
            "no submission after the flip back"
        );
    });
}
fn read_only_area_contract(kind: Kind) {
    on_main(move || {
        let mut f = Fixture::with_read_only(kind, 2, true);
        f.policy.set(SubmitFocus::Release);
        f.enter(true);
        assert_eq!((f.text)(), "draft");
        assert!(
            f.submissions.borrow().is_empty(),
            "read-only areas do not submit"
        );
        assert_eq!(f.focused(), Some(f.editor));
        f.enter(false);
        assert_eq!(
            (f.text)(),
            "draft",
            "read-only Enter must not insert a newline either"
        );
        assert!(f.submissions.borrow().is_empty());
        assert_eq!(f.focused(), Some(f.editor));
    });
}
macro_rules! editor_cases {
    ($module:ident, $kind:expr) => {
        mod $module {
            use super::*;
            #[test]
            fn unobserved_submit() {
                submit_contract($kind, 0);
            }
            #[test]
            fn armed_submit() {
                submit_contract($kind, 1);
            }
            #[test]
            fn observed_submit_once() {
                submit_contract($kind, 2);
            }
            #[test]
            fn reactive_release() {
                focus_contract($kind, false);
            }
            #[test]
            fn reactive_transfer() {
                focus_contract($kind, true);
            }
            #[test]
            fn unknown_target_preserves_focus() {
                stale_target_contract($kind, false);
            }
            #[test]
            fn removed_target_preserves_focus() {
                stale_target_contract($kind, true);
            }
            #[test]
            fn submission_is_deferred_once() {
                deferred_submission_contract($kind);
            }
            #[test]
            fn enter_opt_in_submits_and_flips_back_live() {
                enter_opt_in_contract($kind);
            }
        }
    };
}
macro_rules! field_cases {
    ($module:ident, $kind:expr) => {
        mod $module {
            use super::*;
            #[test]
            fn plain_enter_is_left_to_the_enclosing_default_action() {
                plain_enter_field_contract($kind);
            }
        }
    };
}
field_cases!(plain_field_enter, Kind::Field);
field_cases!(rich_field_enter, Kind::RichField);
editor_cases!(plain_field, Kind::Field);
editor_cases!(rich_field, Kind::RichField);
editor_cases!(plain_area, Kind::Area);
editor_cases!(rich_area, Kind::RichArea);
macro_rules! newline_cases {
    ($module:ident, $kind:expr) => {
        mod $module {
            use super::*;
            #[test]
            fn unobserved() {
                newline_contract($kind, 0);
            }
            #[test]
            fn armed() {
                newline_contract($kind, 1);
            }
            #[test]
            fn observed() {
                newline_contract($kind, 2);
            }
            #[test]
            fn read_only_neither_edits_nor_submits() {
                read_only_area_contract($kind);
            }
        }
    };
}
newline_cases!(plain_newline, Kind::Area);
newline_cases!(rich_newline, Kind::RichArea);
