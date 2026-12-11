//! ===========================================================================
//! **An ordinary edit ENDS the IME composition it lands in.**
//! ===========================================================================
//!
//! w3-01 item 6 — openapp-65's "burst typing lands at a stale caret": typing
//! `FIX` with a composed `Y` produced `FYIX`, the `X` landing before the `I`.
//! It is not a clock or frame race (it reproduces identically with no tick
//! and with one tick between every event) and not the `text_field_bound`
//! sync effect — it reproduces in a bare `TextField`.
//!
//! The runtime intercepts `ImeComposition` / `ImeCommit` for a framework
//! `TextModel` target and drives them through the `ImeStateMachine`; a plain
//! `UiEvent::TextInput` is NOT intercepted — it reaches the widget and
//! inserts at the caret while the composition stays marked. The OS's trailing
//! `ImeCommit` then replaces the still-marked range and reseats the caret to
//! the END of the committed text — behind everything typed since. The next
//! keystroke lands there.
//!
//! The rule (coordinator ruling, AppKit convention — never lose text the user
//! has already seen): a caret-moving or text-mutating event arriving at a
//! COMPOSING target first ends the composition by committing the preedit IN
//! PLACE (text kept, caret after it, marker cleared); the event then applies
//! normally. Two consequences this module pins with it:
//!
//! * the platform is told, and a commit belonging to a composition the
//!   framework already ended is DROPPED — otherwise the OS's trailing commit
//!   is indistinguishable from a direct one and inserts the preedit twice
//!   (`FYIY`);
//! * a commit carrying NO composition (an emoji picker, dictation) still
//!   inserts — the drop rule must not swallow it.
//!
//! # Scope
//!
//! TextField, TextArea, RichTextField and RichTextArea register framework
//! IME models. Widgets embedding a TextField share that dispatch site too.
//! The w3-14 extension below also covers CodeArea and RichDocArea, which
//! currently own inline composition state in their widget handlers.
//!
//! RED before the card: every arm below.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[path = "../support/editor_delegation.rs"]
mod editor_delegation;
#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use openapp_geo::{Point, Size};
use openapp_platform::event::{Modifiers, MouseButton, UiEvent};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    column, command_palette, number_field, text_area, text_field_bound, Combobox,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// One input event, in the shape the platform delivers it.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Layout-translated text from a keystroke (`UiEvent::TextInput`).
    Type(&'static str),
    /// An IME pre-edit update (`UiEvent::ImeComposition`), caret at its end.
    Compose(&'static str),
    /// An IME commit (`UiEvent::ImeCommit`).
    Commit(&'static str),
}

impl Step {
    fn event(self) -> UiEvent {
        match self {
            Step::Type(t) => openapp_platform::input_recipe::TextInput {
                text: t.to_string(),
            }
            .build(),
            Step::Compose(t) => UiEvent::ImeComposition {
                preedit: t.to_string(),
                cursor: Some((t.len(), t.len())),
            },
            Step::Commit(t) => UiEvent::ImeCommit {
                text: t.to_string(),
            },
        }
    }
}

/// **The canonical interleave.** Type `F`, start composing `Y`, type `I`
/// (this is the edit that must end the composition), take the OS's trailing
/// commit of the composition we ended, then type `X`.
const INTERLEAVE: &[Step] = &[
    Step::Type("F"),
    Step::Compose("Y"),
    Step::Type("I"),
    Step::Commit("Y"),
    Step::Type("X"),
];

/// What a user who typed `F`, `I`, `X` around a composed `Y` must read back.
const EXPECTED: &str = "FYIX";

fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let build = std::cell::RefCell::new(Some(build));
    let app = WidgetApp::new(move || {
        let child = (build.borrow_mut().take().expect("built once"))();
        WidgetApp::root(column().child(child))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// A widget under test: how to build it, how to focus its text entry, and how
/// to read back the text the user sees.
struct Case {
    name: &'static str,
    /// Builds the widget AND returns the signal its text lands in.
    build: fn() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>),
    /// Text the entry already holds when it takes focus (a `NumberField`
    /// shows its bound value); the burst appends after it.
    seed: &'static str,
    /// `true` when the widget's entry needs a press to take focus. A
    /// `CommandPalette` opens already focused (it IS the overlay), so a press
    /// into its body would land on a result row instead.
    press_to_focus: bool,
}

fn bare_text_field() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>) {
    let sig = Signal::new(String::new());
    (
        Box::new(text_field_bound(sig.clone()).build()),
        sig.read_only(),
    )
}

fn bare_text_area() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>) {
    let sig = Signal::new(String::new());
    let model = openapp_text::EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_area(model);
    // The handle comes off the BUILDER (`TextArea::handle` would resolve to
    // `Widget::handle` on the built widget).
    let handle = builder.handle();
    let sink = sig.clone();
    // The area is not `*_bound`; mirror its text signal into `sink`.
    openapp_signals::root_effect(move || {
        sink.set(handle.text_signal().get().with(str::to_owned));
    });
    (Box::new(builder.build()), sig.read_only())
}

fn combobox_case() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>) {
    let sig = Signal::new(String::new());
    (
        Box::new(
            Combobox::new(sig.clone())
                .options(Signal::new(vec!["apple".to_string()]))
                .option_label(|s: &String| s.clone()),
        ),
        sig.read_only(),
    )
}

fn command_palette_case() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>) {
    let p = command_palette::<String>(Signal::new(true)).items(Signal::new(Vec::<String>::new()));
    let query = p.query_signal();
    (Box::new(p), query)
}

fn number_field_case() -> (Box<dyn Widget>, openapp_signals::ReadSignal<String>) {
    let value = Signal::new(Some(0.0_f64));
    let field = number_field(value);
    // The field's own shown-text SSOT — what the user reads back.
    let sig = field.text_signal_for_test();
    (Box::new(field), sig)
}

fn roster() -> Vec<Case> {
    vec![
        Case {
            name: "TextField",
            seed: "",
            build: bare_text_field,
            press_to_focus: true,
        },
        Case {
            name: "TextArea",
            seed: "",
            build: bare_text_area,
            press_to_focus: true,
        },
        Case {
            name: "Combobox",
            seed: "",
            build: combobox_case,
            press_to_focus: true,
        },
        Case {
            name: "CommandPalette",
            seed: "",
            build: command_palette_case,
            press_to_focus: false,
        },
        Case {
            name: "NumberField",
            seed: "0",
            build: number_field_case,
            press_to_focus: true,
        },
    ]
}

/// Mount `case`, focus its text entry, dispatch `steps` with `ticks` frames
/// between each, and return the text the user can read back.
fn run(case: &Case, steps: &[Step], ticks: u64) -> String {
    let slot: std::rc::Rc<std::cell::RefCell<Option<openapp_signals::ReadSignal<String>>>> =
        Default::default();
    let sink = std::rc::Rc::clone(&slot);
    let build = case.build;
    let mut h = mount(move || {
        let (w, sig) = build();
        *sink.borrow_mut() = Some(sig);
        w
    });
    // A press in the entry band focuses it (a combobox opens and auto-focuses
    // its search field); a palette is already focused when it opens.
    if case.press_to_focus {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(30.0, 14.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
    } else {
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    assert!(
        h.focused_widget().is_some(),
        "setup: {} has a focused text entry before the burst",
        case.name
    );
    for step in steps {
        let _ = h.dispatch_event(&step.event());
        if ticks > 0 {
            {
                let __w606_frame_count: u64 = ticks;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
    }
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let sig = slot.borrow().clone().expect("text signal");
    sig.peek()
}

#[test]
fn a_plain_insertion_ends_the_composition_it_lands_in() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let sig = Signal::new(String::new());
        let handle_slot: std::rc::Rc<std::cell::RefCell<Option<_>>> = Default::default();
        let sink = std::rc::Rc::clone(&handle_slot);
        let s = sig.clone();
        let mut h = mount(move || {
            let b = text_field_bound(s);
            *sink.borrow_mut() = Some(b.handle());
            Box::new(b.build())
        });
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(30.0, 14.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let handle = handle_slot.borrow().clone().expect("handle");

        let _ = h.dispatch_event(&Step::Type("F").event());
        let _ = h.dispatch_event(&Step::Compose("Y").event());
        assert!(
            handle.composition_range().is_some(),
            "precondition: the preedit is marked while composing"
        );

        let _ = h.dispatch_event(&Step::Type("I").event());
        assert_eq!(
            handle.text().with(str::to_owned),
            "FYI",
            "the typed character lands after the preedit the user saw"
        );
        assert_eq!(
            handle.composition_range(),
            None,
            "an ordinary insertion ENDS the composition it lands in — the \
             preedit is committed in place, not left marked with the caret \
             running past it (w3-01 item 6)"
        );
        assert_eq!(
            handle.caret().map(|c| c.peek_position().0),
            Some(3),
            "the caret stays where the user typed"
        );
    });
}

#[test]
fn the_trailing_commit_of_an_ended_composition_is_dropped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let case = Case {
            name: "TextField",
            seed: "",
            build: bare_text_field,
            press_to_focus: true,
        };
        let got = run(&case, INTERLEAVE, 0);
        assert_eq!(
            got, EXPECTED,
            "after the framework ended the composition, the OS's trailing \
             `ImeCommit` belongs to a composition that no longer exists and \
             must be dropped — inserting it again gives `FYIY`, and replacing \
             the stale marked range reseats the caret behind the typed text \
             and gives `FYXI` (w3-01 item 6)"
        );
    });
}

#[test]
fn a_commit_that_belongs_to_no_composition_still_inserts() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let case = Case {
            name: "TextField",
            seed: "",
            build: bare_text_field,
            press_to_focus: true,
        };
        // The emoji picker / dictation shape: a bare commit, no preedit ever.
        // The drop rule above must not swallow it.
        let got = run(
            &case,
            &[Step::Type("h"), Step::Type("i"), Step::Commit("!")],
            0,
        );
        assert_eq!(
            got, "hi!",
            "a commit carrying no composition is a direct insertion (emoji \
             picker, dictation) and must still land"
        );
    });
}

#[test]
fn a_burst_in_one_frame_equals_the_same_events_one_per_frame() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders: Vec<String> = Vec::new();
        for case in roster() {
            let burst = run(&case, INTERLEAVE, 0);
            let paced = run(&case, INTERLEAVE, 1);
            if burst != paced {
                offenders.push(format!(
                    "{}: one frame gave {burst:?}, one event per frame gave \
                     {paced:?} — the result must not depend on where the \
                     frame boundaries fall",
                    case.name
                ));
            }
            let want = format!("{}{EXPECTED}", case.seed);
            if burst != want {
                offenders.push(format!(
                    "{}: typing F, I, X around a composed Y gave {burst:?}, \
                     not {want:?}",
                    case.name
                ));
            }
        }
        assert!(
            offenders.is_empty(),
            "{} widget(s) disagree with the rule that an edit ends the \
             composition it lands in:\n  {}",
            offenders.len(),
            offenders.join("\n  ")
        );
    });
}

#[test]
fn ending_a_composition_tells_the_platform_it_is_over() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let sig = Signal::new(String::new());
        let s = sig.clone();
        let mut h = mount(move || Box::new(text_field_bound(s).build()));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(30.0, 14.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // The seam production wires to `WindowHandle::discard_ime_composition`.
        // Without it the input method keeps delivering for a composition the
        // framework has already committed.
        let fired = std::rc::Rc::new(std::cell::Cell::new(0_u32));
        let sink = std::rc::Rc::clone(&fired);
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime")
            .bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
                        sink.set(sink.get() + 1);
                    });
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::ImeReset => {
                            callback();
                            true
                        }
                        _ => true,
                    })
                }),
            ));

        let _ = h.dispatch_event(&Step::Type("F").event());
        assert_eq!(
            fired.get(),
            0,
            "typing with NO composition in flight tells the platform nothing"
        );

        let _ = h.dispatch_event(&Step::Compose("Y").event());
        let _ = h.dispatch_event(&Step::Type("I").event());
        assert_eq!(
            fired.get(),
            1,
            "ending a live composition asks the input method to discard the \
             marked text it is still showing (w3-01 item 6)"
        );

        let _ = h.dispatch_event(&Step::Type("X").event());
        assert_eq!(
            fired.get(),
            1,
            "once, for the composition that ended — not on every keystroke after"
        );
    });
}

// w3-14 extends the same trace to every widget-owned IME handler.
mod rich_editors {
    use super::*;
    use openapp_widget::Sizable;
    type ReadText = Box<dyn Fn() -> String>;
    pub(super) const LABEL: &str = "w3-14 editor";
    pub(super) const RICH: &[&str] = &["RichTextField", "RichTextArea", "CodeArea", "RichDocArea"];
    pub(super) fn build(name: &str) -> (Box<dyn Widget>, ReadText) {
        match name {
            "RichTextField" => {
                let b = openapp_widgets::rich_text_field_bound(Signal::new(String::new()))
                    .accessibility_label(LABEL);
                let h = b.handle();
                (
                    Box::new(b.build().width(280.0)),
                    Box::new(move || h.text().with(str::to_owned)),
                )
            }
            "RichTextArea" => {
                let b = openapp_widgets::rich_text_area_bound(Signal::new(String::new()))
                    .accessibility_label(LABEL);
                let h = b.handle();
                (
                    Box::new(b.build().width(280.0).height(180.0)),
                    Box::new(move || h.text().with(str::to_owned)),
                )
            }
            "CodeArea" => {
                let w = openapp_widgets::code_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::new(),
                ))
                .accessibility_label(LABEL)
                .width(280.0)
                .height(180.0);
                let h = w.handle();
                (Box::new(w), Box::new(move || h.text().with(str::to_owned)))
            }
            "RichDocArea" => {
                let m = openapp_text::SharedRichDocModel::new(openapp_text::RichDocModel::new());
                let w = openapp_widgets::rich_doc_area_shared(m.clone())
                    .accessibility_label(LABEL)
                    .width(280.0)
                    .height(180.0);
                (
                    Box::new(w),
                    Box::new(move || m.borrow_untracked().full_text()),
                )
            }
            _ => panic!("unlisted editor {name}"),
        }
    }
    fn trace(name: &'static str, steps: &[Step], paced: bool) -> String {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let reader: std::rc::Rc<std::cell::RefCell<Option<ReadText>>> = Default::default();
        let sink = reader.clone();
        let mut h = mount(move || {
            let (w, r) = build(name);
            *sink.borrow_mut() = Some(r);
            w
        });
        assert!(
            h.ax_focus(LABEL),
            "{name}: focus by published accessible label"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for step in steps {
            h.dispatch_event(&step.event());
            if paced {
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
        }
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let result = reader.borrow().as_ref().unwrap()();
        eprintln!("{name} paced={paced}: {result:?}");
        result
    }
    fn check(name: &'static str) {
        on_main(move || {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            // Independent setup control: ordinary input must reach the model.
            assert_eq!(
                trace(name, &[Step::Type("FIX")], false),
                "FIX",
                "focus/input control"
            );
            let burst = trace(name, INTERLEAVE, false);
            let paced = trace(name, INTERLEAVE, true);
            assert_eq!((&*burst,&*paced),(EXPECTED,EXPECTED),"{name}: both traces must retain the visible preedit, end composition before I, and discard its late commit");
        });
    }
    #[test]
    fn rich_text_field_ends_composition_on_plain_edit() {
        check("RichTextField");
    }
    #[test]
    fn rich_text_area_ends_composition_on_plain_edit() {
        check("RichTextArea");
    }
    #[test]
    fn code_area_ends_composition_on_plain_edit() {
        check("CodeArea");
    }
    #[test]
    fn rich_doc_area_ends_composition_on_plain_edit() {
        check("RichDocArea");
    }
    #[test]
    fn burst_and_paced_rich_editor_traces_are_equivalent() {
        on_main(|| {
            for &name in RICH {
                assert_eq!(
                    trace(name, INTERLEAVE, false),
                    trace(name, INTERLEAVE, true),
                    "{name}"
                );
            }
        });
    }
    #[test]
    fn uncomposed_commit_still_inserts_in_every_rich_editor() {
        on_main(|| {
            for &name in RICH {
                assert_eq!(
                    trace(name, &[Step::Commit("Y"), Step::Type("X")], false),
                    "YX",
                    "{name}: direct commit must not be swallowed"
                );
            }
        });
    }
    #[test]
    fn a_new_composition_after_supersession_is_not_swallowed() {
        on_main(|| {
            let steps = [
                Step::Type("F"),
                Step::Compose("Y"),
                Step::Type("I"),
                Step::Commit("Y"),
                Step::Compose("Z"),
                Step::Commit("Z"),
                Step::Type("X"),
            ];
            let mut offenders = Vec::new();
            for &name in RICH {
                let got = trace(name, &steps, false);
                if got != "FYIZX" {
                    offenders.push(format!("{name}: {got:?}"));
                }
            }
            assert!(
                offenders.is_empty(),
                "new composition after supersession: {offenders:#?}"
            );
        });
    }
    #[test]
    fn cancellation_and_replacement_share_the_runtime_lifecycle() {
        on_main(|| {
            for &name in RICH {
                for cancel in [Step::Commit(""), Step::Compose("")] {
                    let steps = [Step::Type("F"), Step::Compose("Y"), cancel, Step::Type("X")];
                    assert_eq!(trace(name, &steps, true), "FX", "{name}: cancellation");
                }
                let steps = [
                    Step::Type("F"),
                    Step::Compose("Y"),
                    Step::Compose("Z"),
                    Step::Commit("Q"),
                    Step::Type("X"),
                ];
                assert_eq!(
                    trace(name, &steps, false),
                    "FQX",
                    "{name}: replacement commit"
                );
            }
        });
    }

    #[test]
    fn blurring_an_inline_editor_settles_its_own_preedit_once() {
        on_main(|| {
            for name in ["CodeArea", "RichDocArea"] {
                openapp_widgets::install_bundled_widget_catalog_if_absent();
                openapp_text::install_default_text_model_registry_factory();
                let reader: std::rc::Rc<std::cell::RefCell<Option<ReadText>>> = Default::default();
                let sink = reader.clone();
                let other_text = Signal::new(String::new());
                let other_build = other_text.clone();
                let mut h = mount(move || {
                    let (editor, read) = build(name);
                    *sink.borrow_mut() = Some(read);
                    Box::new(
                        column().child(editor).child(
                            text_field_bound(other_build)
                                .accessibility_label("other editor")
                                .build(),
                        ),
                    )
                });
                assert!(h.ax_focus(LABEL));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let resets = std::rc::Rc::new(std::cell::Cell::new(0));
                let reset_sink = resets.clone();
                h.app_mut()
                    .runtime_mut(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .bind_window_sink(std::rc::Rc::new(
                        openapp_widgets_testkit::RecordingWindowSink::with_observer({
                            let callback: std::rc::Rc<dyn Fn()> =
                                std::rc::Rc::new(move || reset_sink.set(reset_sink.get() + 1));
                            std::rc::Rc::new(move |event| match event {
                                openapp_widgets_testkit::WindowSinkEvent::ImeReset => {
                                    callback();
                                    true
                                }
                                _ => true,
                            })
                        }),
                    ));
                h.dispatch_event(&Step::Type("F").event());
                h.dispatch_event(&Step::Compose("Y").event());
                assert!(h.ax_focus("other editor"));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    reader.borrow().as_ref().unwrap()(),
                    "FY",
                    "{name}: blur settles"
                );
                assert_eq!(resets.get(), 1, "{name}: blur ends one composition");
                h.dispatch_event(&Step::Commit("Y").event());
                assert_eq!(
                    other_text.peek(),
                    "",
                    "{name}: late commit must not enter the new editor"
                );
                assert!(h.ax_focus(LABEL));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.dispatch_event(&Step::Type("X").event());
                assert_eq!(
                    reader.borrow().as_ref().unwrap()(),
                    "FYX",
                    "{name}: no double settle"
                );
            }
        });
    }

    #[test]
    fn a_late_commit_over_non_text_focus_does_not_poison_the_next_direct_commit() {
        on_main(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for &name in RICH {
                let reader: std::rc::Rc<std::cell::RefCell<Option<ReadText>>> = Default::default();
                let sink = reader.clone();
                let mut h = mount(move || {
                    let (editor, read) = build(name);
                    *sink.borrow_mut() = Some(read);
                    Box::new(
                        column()
                            .child(editor)
                            .child(openapp_widgets::button("other focus")),
                    )
                });
                assert!(h.ax_focus(LABEL));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.dispatch_event(&Step::Type("F").event());
                h.dispatch_event(&Step::Compose("Y").event());
                assert!(h.ax_focus("other focus"));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.dispatch_event(&Step::Commit("Y").event());
                assert!(h.ax_focus(LABEL));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.dispatch_event(&Step::Commit("!").event());
                assert_eq!(
                    reader.borrow().as_ref().unwrap()(),
                    "FY!",
                    "{name}: direct commit after a drained straggler"
                );
            }
        });
    }

    #[test]
    fn inline_editor_composition_frames() {
        on_main(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for name in ["CodeArea", "RichDocArea"] {
                let mut h = mount(move || build(name).0);
                assert!(h.ax_focus(LABEL));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                for (index, step) in INTERLEAVE.iter().enumerate() {
                    h.dispatch_event(&step.event());
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    if index == 1 || index == 4 {
                        if let Ok(dir) = std::env::var("OPENAPP_IME_FRAME_DIR") {
                            std::fs::create_dir_all(&dir).unwrap();
                            let path = openapp_widgets_testkit::dump::dump_with_traces(
                                &mut h,
                                &std::path::Path::new(&dir).join(format!("{name}-{index}")),
                                None,
                            )
                            .expect("evidence dump")
                            .directory
                            .join("frame.png");
                            assert!(path.metadata().unwrap().len() > 0);
                        }
                    }
                }
            }
        });
    }

    use super::editor_delegation::shared_model_ime_mount;

    #[test]
    fn shared_ime_mount_detector_requires_the_actual_widget_and_owner_calls() {
        let host = "impl Widget for Field { fn mount() { crate::editor::construction::mount(a,b,c,d,e); } }";
        let owner = "fn mount() { mount.editor(openapp_widget::EditorMount::ime(binding)); }";
        assert!(shared_model_ime_mount(host, owner));
        for wrong in [
            "impl Other for Field { fn mount() { crate::editor::construction::mount(a,b,c,d,e); } }",
            "impl Widget for Field { fn other() { crate::editor::construction::mount(a,b,c,d,e); } }",
            "impl Widget for Field { fn mount() { other::mount(a,b,c,d,e); } }",
            "impl Widget for Field { fn mount() { /* crate::editor::construction::mount(a,b,c,d,e); */ } }",
            "impl Widget for Field { fn mount() { let _ = \"crate::editor::construction::mount(a,b,c,d,e)\"; } }",
        ] { assert!(!shared_model_ime_mount(wrong, owner)); }
        for wrong in [
            "fn other() { mount.editor(openapp_widget::EditorMount::ime(binding)); }",
            "fn mount() { other.editor(openapp_widget::EditorMount::ime(binding)); }",
            "fn mount() { mount.editor(openapp_widget::EditorMount::other(binding)); }",
            "fn mount() { /* mount.editor(openapp_widget::EditorMount::ime(binding)); */ }",
            "fn mount() { let _ = \"mount.editor(openapp_widget::EditorMount::ime(binding))\"; }",
        ] {
            assert!(!shared_model_ime_mount(host, wrong));
        }
    }

    #[test]
    fn every_widget_owned_ime_handler_is_in_the_roster() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let shared_mount = std::fs::read_to_string(root.join("editor/construction.rs")).unwrap();
        let mut stack = vec![root];
        let mut found = std::collections::BTreeSet::new();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                stack.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs")
                || crate::rda_source::is_inlined_module(&path)
            {
                continue;
            }
            let source = crate::rda_source::read_to_string(&path).unwrap();
            // Look for executable event match arms, excluding line comments.
            let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
            let source = lexed
                .without_comments()
                .lines()
                .collect::<Vec<_>>()
                .join("\n");
            if source.contains("Widget for ")
                && (source.contains("EditorMount::ime(")
                    || shared_model_ime_mount(&source, &shared_mount)
                    || source.contains("editor::caret::declaration(")
                    || (source.contains("UiEvent::ImeComposition {")
                        && source.contains("UiEvent::ImeCommit {")))
            {
                found.insert(path.file_stem().unwrap().to_str().unwrap().to_owned());
            }
        }
        let listed = [
            "text_field",
            "text_area",
            "rich_text_field",
            "rich_text_area",
            "code_area",
            "rich_doc_area",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(found,listed,"every production widget handling both IME events must be exercised by the plain or rich roster; no exemptions");
    }
}

#[test]
fn every_rich_editor_ending_composition_notifies_the_platform() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for &name in rich_editors::RICH {
            let mut h = mount(move || rich_editors::build(name).0);
            assert!(h.ax_focus(rich_editors::LABEL));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let count = std::rc::Rc::new(std::cell::Cell::new(0));
            let sink = count.clone();
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .bind_window_sink(std::rc::Rc::new(
                    openapp_widgets_testkit::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn()> =
                            std::rc::Rc::new(move || sink.set(sink.get() + 1));
                        std::rc::Rc::new(move |event| match event {
                            openapp_widgets_testkit::WindowSinkEvent::ImeReset => {
                                callback();
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
            h.dispatch_event(&Step::Type("F").event());
            assert_eq!(count.get(), 0, "{name}: plain input must not discard IME");
            h.dispatch_event(&Step::Compose("Y").event());
            h.dispatch_event(&Step::Type("I").event());
            if count.get() != 1 {
                offenders.push(format!(
                    "{name}: {} reset requests, expected 1",
                    count.get()
                ));
            }
            h.dispatch_event(&Step::Commit("Y").event());
            h.dispatch_event(&Step::Type("X").event());
            assert_eq!(
                count.get(),
                1,
                "{name}: late commit and ordinary input must not reset again"
            );
            h.dispatch_event(&Step::Compose("Z").event());
            h.dispatch_event(&Step::Type("!").event());
            assert_eq!(
                count.get(),
                2,
                "{name}: exactly one reset for the next composition"
            );
        }
        assert!(
            offenders.is_empty(),
            "platform discard missing: {offenders:#?}"
        );
    });
}
