//! WIDGETS.md §34 — NumberField TextField-substrate END-TO-END through
//! the REAL runtime dispatch chain (`HeadlessHarness<WidgetApp>`: real
//! registry, connected solve, three-phase dispatch, focus, caret).
//!
//! The seam/engine witnesses (`widget_number_field_parse_revert.rs`)
//! drive the hooks directly; THESE witnesses drive the full chain the
//! way a user does — click, type (`UiEvent::TextInput`), Enter, blur —
//! and caught a real bug the seam tests could not: the three-phase
//! walk delivers keys to ANCESTORS in the CAPTURE phase
//! (`dispatch.rs` — a `Handled` ancestor short-circuits, TARGET
//! skipped), so NumberField's own unguarded `KeyDown(Enter)` arm
//! SWALLOWED the focused child's Enter and downgraded the commit to
//! the value-side re-clamp (typed text silently ignored). The arm is
//! now leaf-mode-gated (`field_id.is_none()`); the Enter leg here is
//! the regression pin — it REDs if the guard is removed.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, number_field};

use common::on_main;

const WINDOW_SIZE: Size = Size {
    width: 420.0,
    height: 220.0,
};

fn select_all_and_type(h: &mut HeadlessHarness<WidgetApp>, s: &str) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("a".to_string()),
            modifiers: Modifiers::ACCELERATOR,
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = s;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        // TextField ingests printable input via the production `TextInput`
        // path (text_field.rs `UiEvent::TextInput` arm), matching live
        // platform delivery.
        for ch in s.chars() {
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }
    };
}

/// Two stacked fields: field 1 (under test, [0,10] precision 2) at
/// y≈0..28, field 2 (the blur-commit focus target) at y≈48..76.
/// Returns (harness, value1, text1, value2).
#[allow(clippy::type_complexity)]
fn harness() -> (
    HeadlessHarness<WidgetApp>,
    Signal<Option<f32>>,
    openapp_signals::ReadSignal<String>,
    Signal<Option<f32>>,
) {
    install_default_text_model_registry_factory();
    let value: Signal<Option<f32>> = Signal::new(Some(2.5));
    let nf = number_field(value.clone())
        .min(0.0)
        .max(10.0)
        .step(0.25)
        .precision(2);
    let text_sig = nf.text_signal_for_test();
    let value2: Signal<Option<f32>> = Signal::new(Some(1.0));
    let nf2 = number_field(value2.clone()).min(0.0).max(100.0).step(1.0);
    let well =
        openapp_widget::build_arena::paint_build(|| container().width(160.0).height(48.0).body(nf));
    let well2 = container().width(160.0).height(48.0).body(nf2);
    let root = || WidgetApp::root(column().child(well).child(well2));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value, text_sig, value2)
}

const FIELD1_TEXT: Point = Point::new(40.0, 14.0);
const FIELD2_TEXT: Point = Point::new(40.0, 62.0);

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-dispatch-enter-parse-commits-typed-text
#[test]
fn click_type_enter_commits_through_real_dispatch() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) = openapp_widget::build_arena::paint_build(harness);
        assert_eq!(text_sig.peek(), "2.50", "substrate seeds the derived text");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        select_all_and_type(&mut h, "7.25");
        assert_eq!(
            text_sig.peek(),
            "7.25",
            "typed TextInput reaches the derived text signal via the binding"
        );
        assert_eq!(value.peek().unwrap(), 2.5, "no commit before Enter");

        // THE CAPTURE-PHASE REGRESSION PIN: Enter must reach the
        // focused CHILD (whose on_submit runs the parse-commit), not
        // be swallowed by the parent's leaf-mode Enter arm during the
        // capture walk.
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            7.25,
            "Enter must parse-commit the TYPED text (a 2.5 here means the \
             parent NumberField swallowed Enter in the capture phase and \
             re-clamped the old value instead)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-dispatch-garbage-enter-reverts
#[test]
fn garbage_enter_reverts_through_real_dispatch() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) = openapp_widget::build_arena::paint_build(harness);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        select_all_and_type(&mut h, "7.25");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(value.peek().unwrap(), 7.25);

        select_all_and_type(&mut h, "abc");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            text_sig.peek(),
            "7.25",
            "garbage + Enter must revert to the last valid string"
        );
        assert_eq!(
            value.peek().unwrap(),
            7.25,
            "and must not move the bound value"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-dispatch-out-of-range-clamps-and-shakes
#[test]
fn out_of_range_enter_clamps_and_shakes_through_real_dispatch() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) = openapp_widget::build_arena::paint_build(harness);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        select_all_and_type(&mut h, "999");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(value.peek().unwrap(), 10.0, "999 clamps to max on commit");
        assert_eq!(
            text_sig.peek(),
            "10.00",
            "the clamped value re-formats canonically (precision 2)"
        );
        // The shake track ticks under the harness's real animation
        // registry: mid-shake it is in flight; past SHAKE_DURATION it
        // settles.
        let _ = h.advance(Duration::from_millis(400));
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-dispatch-focus-move-blur-commits
#[test]
fn focus_move_blur_commits_through_real_dispatch() {
    on_main(|| {
        let (mut h, value, text_sig, value2) = openapp_widget::build_arena::paint_build(harness);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        // A frame between focus-gain and blur (as in live operation —
        // the runtime flushes each event cycle): without it the
        // true→false has_focus writes coalesce into one flush and the
        // watcher sees no edge.
        let _ = h.advance(Duration::from_millis(16));
        select_all_and_type(&mut h, "3.5");
        assert_eq!(value.peek().unwrap(), 2.5, "no commit while still editing");

        // Clicking into FIELD 2 moves focus; field 1's has_focus flag
        // drops and the blur watcher commits the in-flight text.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD2_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek().unwrap(),
            3.5,
            "focus move must blur-commit 3.5"
        );
        assert_eq!(
            text_sig.peek(),
            "3.50",
            "blur commit re-formats canonically"
        );
        assert_eq!(
            value2.peek().unwrap(),
            1.0,
            "field 2 is merely focused, not edited"
        );
    });
}

#[test]
fn g197_enter_intent_is_distinct_from_blur_and_programmatic_commit() {
    on_main(|| {
        let (mut h, value, enters, commits, _enter, _commit) =
            openapp_widget::build_arena::paint_build(|| {
                install_default_text_model_registry_factory();
                let value = Signal::new(Some(2.5f32));
                let field = number_field(value.clone()).precision(2);
                let enters = Signal::new(Vec::<Option<f32>>::new());
                let commits = Signal::new(Vec::<Option<f32>>::new());
                let e = enters.clone();
                let c = commits.clone();
                let _enter = field
                    .enter_submitted()
                    .subscribe(move |v| e.update(|values| values.push(*v)));
                let _commit = field
                    .submitted()
                    .subscribe(move |v| c.update(|values| values.push(*v)));
                field.commit_for_test();
                openapp_signals::SignalRuntime::flush();
                assert!(enters.peek().is_empty());
                assert_eq!(commits.peek().len(), 1);
                let second = number_field(Signal::new(Some(1.0f32)));
                let well = openapp_widget::build_arena::paint_build(|| {
                    container().width(160.0).height(48.0).body(field)
                });
                let well2 = container().width(160.0).height(48.0).body(second);
                let mut h =
                    common::MountSpec::new(WINDOW_SIZE)
                        .unpainted()
                        .install(WidgetApp::new_once(|| {
                            WidgetApp::root(column().child(well).child(well2))
                        }));
                let _ = h.tick();
                (h, value, enters, commits, _enter, _commit)
            });
        h.click_at(FIELD1_TEXT);
        select_all_and_type(&mut h, "7.25");
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(value.peek(), Some(7.25));
        assert_eq!(enters.peek(), vec![Some(7.25)]);
        h.click_at(FIELD2_TEXT);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(enters.peek().len(), 1);
        assert_eq!(commits.peek().len(), 3);
        h.click_at(FIELD1_TEXT);
        select_all_and_type(&mut h, "abc");
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(enters.peek().len(), 1);
        assert_eq!(value.peek(), Some(7.25));
        select_all_and_type(&mut h, "");
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(enters.peek(), vec![Some(7.25), None]);
        assert_eq!(value.peek(), None);
    });
}
