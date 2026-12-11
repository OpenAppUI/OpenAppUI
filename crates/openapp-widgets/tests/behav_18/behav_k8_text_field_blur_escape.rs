//! K8 (G56) — behavioral witnesses for the `TextField` blur seam + Escape
//! policy, and the `Container::on_key` doc correction.
//!
//! # What is pinned
//!
//! 1. **on_blur fires once on focus loss with the final text.** A `FocusLost`
//!    delivered to the field (the event BOTH a click-away and a Tab-away
//!    produce at the widget contract) fires `on_blur` exactly once, carrying
//!    the field's current text.
//! 2. **on_blur does NOT fire while typing.** Typing gestures (TextInput /
//!    character KeyDown) never fire `on_blur`; only the subsequent focus loss
//!    does — the handler is gated on focus, not on edits (band-aid-immune: a
//!    naive "fire on any edit" implementation REDs this).
//! 3. **Enter → on_submit, THEN focus loss → on_blur, in that order, no
//!    double-fire.** Enter fires `on_submit` and keeps focus; the eventual
//!    `FocusLost` fires `on_blur` once. Submitting never fires `on_blur`.
//! 4. **on_blur fires once PER focus loss** (not latched-once-forever): two
//!    focus/blur cycles fire it twice.
//! 5. **Escape is Ignored by a lone focused field** (the deliberate policy).
//! 6. **Escape bubbles from a focused `TextField` to an ancestor
//!    `Container::on_key`** — the behavioral pin for both the Escape policy AND
//!    the corrected `Container::on_key` rustdoc (which used to claim on_key
//!    "never fires while typing in a TextField"; it fires for every key the
//!    field ignores, Escape chief among them).
//!
//! Witnesses 1–4 drive `UiEvent::FocusGained` / `FocusLost` / `KeyDown`
//! THROUGH the widget's public `Widget::handle` (the same idiom as the
//! in-crate `has_focus_signal` focus-event test) — the widget's `FocusLost`
//! arm is the load-bearing new code. Witnesses 5–6 route a real `KeyDown`
//! through `Runtime::dispatch_event` (the production entry, three-phase
//! focus→bubble walk) with real focus, as the sibling `behav_container_on_key`
//! file does.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::WidgetId;
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Runtime, Widget, WidgetHandle};
use openapp_widgets::{container, text_field, KeyClaim, TextField};

/// Install the registry factories the real-arena tests need (the text-model
/// factory backs the `TextField` caret + model registration; the findable
/// factory backs `register_findable`). Once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

// ─── Widget-handle driving (witnesses 1–4) ───────────────────────────────

/// Drive one `UiEvent` through a widget's public `Widget::handle`, inside a
/// fresh signal scope + throwaway `EventCtx` — the exact shape the in-crate
/// `text_field_handle_has_focus_signal_flips_on_focus_events` test uses.
fn drive(
    field: &TextField<EditHistory<openapp_text::GapBuffer>>,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        field.handle(&mut ctx, event)
    })
}

fn focus_gained() -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::FocusGained
}
fn focus_lost() -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::FocusLost
}

// ─── 1. on_blur fires once on focus loss, with the final text ─────────────

#[test]
fn on_blur_fires_once_on_focus_loss_with_final_text() {
    on_main(|| {
        let blurs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let blurs_c = Rc::clone(&blurs);

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let _sub_blurred = builder.blurred().subscribe(move |s| {
            blurs_c.borrow_mut().push(s.to_string());
        });
        let handle = builder.handle();
        let field = builder.build();

        // The user "edits" the field to its final content.
        handle.set_text("final value");
        SignalRuntime::flush();

        // Focus, then lose focus (a click-away / Tab-away both deliver FocusLost).
        let _ = drive(&field, &focus_gained());
        assert!(
            blurs.borrow().is_empty(),
            "on_blur must NOT fire on focus GAIN"
        );

        let _ = drive(&field, &focus_lost());
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            blurs.borrow().as_slice(),
            &["final value".to_string()],
            "on_blur must fire exactly once on focus loss, carrying the field's \
             current text"
        );
    });
}

// ─── 2. on_blur does NOT fire while typing ────────────────────────────────

#[test]
fn on_blur_does_not_fire_while_typing() {
    on_main(|| {
        let blurs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let blurs_c = Rc::clone(&blurs);

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let _sub_blurred = builder.blurred().subscribe(move |s| {
            blurs_c.borrow_mut().push(s.to_string());
        });
        let handle = builder.handle();
        let field = builder.build();

        let _ = drive(&field, &focus_gained());

        // A whole editing session: typed characters + committed edits. NONE of
        // these may fire on_blur — it is gated on focus loss, not on edits.
        for step in ["a", "b", "c"] {
            handle.set_text(&format!("typed-{step}"));
            SignalRuntime::flush();
            let _ = drive(&field, &{
                let __w606_input_0 = step;
                let t: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: t.to_string(),
                }
                .build()
            });
            let _ = drive(&field, &{
                let __w606_input_0 = step;
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert!(
                blurs.borrow().is_empty(),
                "on_blur must NOT fire during typing (step {step:?})"
            );
        }

        // Only now, on focus loss, does it fire — once, with the field's live
        // text (read back through the public handle, so the assertion is robust
        // to caret-insert semantics).
        let _ = drive(&field, &focus_lost());
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            blurs.borrow().len(),
            1,
            "on_blur fires exactly once on the focus loss AFTER typing"
        );
        assert_eq!(
            blurs.borrow()[0],
            handle.text(),
            "the single on_blur snapshot carries the field's final live text"
        );
    });
}

// ─── 3. Enter → on_submit, then focus loss → on_blur, ordered, no double ──

#[test]
fn enter_fires_submit_then_focus_loss_fires_blur_in_order() {
    on_main(|| {
        // One shared ordered log, tagged by which handler ran.
        let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let log_submit = Rc::clone(&log);
        let log_blur = Rc::clone(&log);

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let _sub_builder_blurred = builder
            .blurred()
            .subscribe(move |s| log_blur.borrow_mut().push(format!("blur:{s}")));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |s| log_submit.borrow_mut().push(format!("submit:{s}")));
        let handle = builder.handle();
        let field = builder.build();

        handle.set_text("done");
        SignalRuntime::flush();

        let _ = drive(&field, &focus_gained());

        // Enter submits — and KEEPS focus, so on_blur must NOT fire here.
        let res = drive(&field, &{
            // Owner ruling 2026-09-13: Shift+Enter is the default submit key; a plain
            // Enter is left unhandled by a single-line field.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build()
        });
        assert_eq!(res, EventResult::Handled, "Enter is handled (submit)");
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            log.borrow().as_slice(),
            &["submit:done".to_string()],
            "Enter fires on_submit ONLY — pressing Enter must not blur the field"
        );

        // The subsequent genuine focus loss fires on_blur — exactly once.
        let _ = drive(&field, &focus_lost());
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            log.borrow().as_slice(),
            &["submit:done".to_string(), "blur:done".to_string()],
            "focus loss after a submit fires on_blur once, AFTER on_submit — no \
             submit-triggered blur, no double on_blur"
        );
    });
}

// ─── 4. on_blur fires once PER focus loss (not latched-once) ──────────────

#[test]
fn on_blur_fires_once_per_focus_loss() {
    on_main(|| {
        let count: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
        let count_c = Rc::clone(&count);

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("x")));
        let _sub_blurred = builder
            .blurred()
            .subscribe(move |_| *count_c.borrow_mut() += 1);
        let field = builder.build();

        // Two focus/blur cycles.
        let _ = drive(&field, &focus_gained());
        let _ = drive(&field, &focus_lost());
        let _ = drive(&field, &focus_gained());
        let _ = drive(&field, &focus_lost());

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *count.borrow(),
            2,
            "on_blur must fire once for EACH focus loss (not latch after the first)"
        );
    });
}

// ─── Runtime routing (witnesses 5–6) ──────────────────────────────────────

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed.max(1)).unwrap()))
}

/// Programmatically seed keyboard focus on `id`.
fn focus(rt: &mut Runtime, id: WidgetId) {
    rt.focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
}

/// The single registered child id of `parent`.
fn only_child(rt: &Runtime, parent: WidgetId) -> WidgetId {
    let mut kids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(parent)
        .expect("parent registered after set_root")
        .children(&mut kids);
    assert_eq!(kids.len(), 1, "expected exactly one registered child");
    kids[0]
}

// ─── 5. Escape is Ignored by a lone focused TextField ─────────────────────

#[test]
fn escape_is_ignored_by_a_lone_focused_text_field() {
    on_main(|| {
        install_defaults();
        let field: TextField<EditHistory<openapp_text::GapBuffer>> =
            text_field(EditHistory::new(openapp_text::GapBuffer::from("hello"))).build();
        let mut rt = runtime(9201);
        let (fid, _h) = rt.insert_dyn_scoped(Box::new(field));
        rt.set_root(fid);
        focus(&mut rt, fid);

        // Escape reaches the focused field and is reported Ignored (the field
        // has no intrinsic cancel) — nothing consumes it, so it is free to
        // bubble to ancestors / framework defaults.
        let res = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            res,
            EventResult::Ignored,
            "a focused TextField must report Escape as Ignored (deliberate policy) \
             so it bubbles to ancestors — the consumer's revert-on-Escape depends \
             on this"
        );
    });
}

// ─── 6. Escape bubbles from a focused TextField to ancestor on_key ────────

#[test]
fn escape_from_focused_text_field_reaches_ancestor_container_on_key() {
    on_main(|| {
        install_defaults();
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9202);
        // Session-only construction (phase7.3): build the tree inside scope_run.
        let node = rt.scope_run(|| {
            // Owner ruling #1: the pane CLAIMS Escape (data) and observes the
            // bubbled key through the `key_pressed` one-shot.
            let pane = container().keys(KeyClaim::Only(vec![Key::Escape])).body(
                text_field(EditHistory::new(openapp_text::GapBuffer::from("editing"))).build(),
            );
            pane.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            pane
        });
        let (cid, _h) = rt.insert_dyn_scoped(Box::new(node));
        rt.set_root(cid);

        // Focus the TextField itself (the inline editor).
        let field_id = only_child(&rt, cid);
        focus(&mut rt, field_id);

        // No find bar, no popup, no dialog: Escape reaches the focused field,
        // which Ignores it, so it bubbles to the ancestor container's on_key.
        let res = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            seen.borrow().as_slice(),
            &[format!("{:?}", Key::Escape)],
            "Escape the focused TextField ignored MUST bubble up to the ancestor \
             Container::on_key — this is the revert-on-Escape seam the corrected \
             on_key rustdoc documents (a focused field does NOT swallow every key: \
             it swallows only the keys it acts on)"
        );
        assert_eq!(
            res,
            EventResult::Handled,
            "the ancestor on_key consumed the bubbled Escape (returned true)"
        );
    });
}

/// **`has_focus_signal` follows the runtime's FOCUS bit** (card `w5-42`).
///
/// The handle's focus signal is derived from the node's FOCUS bit (the one
/// focus producer), bound at mount: it reads `false` before the field is
/// focused, flips with a real focus transition through the runtime's choke
/// point, and never with anything else. TextField and TextArea both.
#[test]
fn has_focus_signal_follows_the_runtime_focus_bit() {
    on_main(|| {
        install_defaults();
        let seed = [(0x5F0C_0542u64, true), (0x5F0C_0543u64, false)];
        for (raw, field_not_area) in seed {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
            let (id, sig) = rt.scope_run(|| {
                if field_not_area {
                    let b = openapp_widgets::text_field(EditHistory::new(
                        openapp_text::GapBuffer::from("x"),
                    ));
                    let sig = b.handle().has_focus_signal();
                    (Box::new(b.build()) as Box<dyn Widget>, sig)
                } else {
                    let b = openapp_widgets::text_area(EditHistory::new(
                        openapp_text::GapBuffer::from("x"),
                    ));
                    let sig = b.handle().has_focus_signal();
                    (Box::new(b.build()) as Box<dyn Widget>, sig)
                }
            });
            let (id, _h) = rt.insert_dyn_scoped(id);
            rt.set_root(id);
            let what = if field_not_area {
                "TextField"
            } else {
                "TextArea"
            };
            assert!(!sig.get(), "{what}: unfocused before any transition");
            rt.set_focus(Some(id));
            SignalRuntime::flush();
            assert!(
                sig.get(),
                "{what}: a focus transition onto it sets has_focus_signal"
            );
            rt.set_focus(None);
            SignalRuntime::flush();
            assert!(!sig.get(), "{what}: a focus transition away clears it");
        }
    });
}
