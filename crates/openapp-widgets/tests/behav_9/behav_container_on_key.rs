//! Behavioral coverage for `Container::keys` + `key_pressed` — the focus-scoped keyboard hook
//! (the keyboard sibling of `Container::on_click`).
//!
//! Every witness drives a real `KeyDown` THROUGH `Runtime::dispatch_event` (the
//! production entry) with real focus state, and reads the observable result: did
//! the container's `on_key` handler fire, and did dispatch return
//! `Handled`/`Ignored`. No `Widget::handle()` is called directly.
//!
//! # What is pinned
//!
//! 1. **Target path** — a container that carries an `on_key` handler is
//!    `is_focusable()`, so it can BE the focus target; a key routed to the
//!    focused container fires the handler.
//! 2. **Bubble path** — a key a focused DESCENDANT leaves unhandled bubbles up
//!    the ancestor chain to the container's `on_key`.
//! 3. **No capture-phase hijack (the Option-B witness)** — because `KeyDown`
//!    skips the CAPTURE phase (`dispatch.rs`, target→bubble only), a focused
//!    descendant that CONSUMES the key types it FIRST; the ancestor container's
//!    `on_key` never fires. Reverting the `dispatch.rs` skip-capture change REDs
//!    this test (the container would eat the key in capture before the leaf).
//! 4. **Return contract** — `true` ⇒ `Handled` (consumed); `false` ⇒ `Ignored`
//!    (keeps bubbling / falls through).
//! 5. **Focusability** — a plain container stays non-focusable; only an
//!    `on_key`-carrying one becomes a focus target.
//! 6. **Panic isolation** — a panicking handler is caught (not consumed, no
//!    unwind into the dispatch stack).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalRuntime;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};
use openapp_widgets::{container, KeyClaim};

// ─── Test scaffolding ────────────────────────────────────────────────────

/// Fresh per-test `Runtime` bound to a distinct non-zero window id.
fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed.max(1)).unwrap()))
}

/// Programmatically seed keyboard focus on `id` (no spatial event needed).
fn focus(rt: &mut Runtime, id: WidgetId) {
    rt.focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
}

/// The container's single registered child id (post-`register_children`).
fn only_child(rt: &Runtime, parent: WidgetId) -> WidgetId {
    let mut kids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(parent)
        .expect("parent must be registered after set_root")
        .children(&mut kids);
    assert_eq!(kids.len(), 1, "expected exactly one registered child");
    kids[0]
}

/// Focusable leaf that IGNORES every key (the default `handle`) — the
/// §5.6 bubble precondition: the focused widget declined the key.
struct IgnoringLeaf;
impl Renderable for IgnoringLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for IgnoringLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "IgnoringLeaf"
    }
}

/// Focusable leaf that CONSUMES a `KeyDown` (returns `Handled`) and records the
/// key it saw — stands in for a focused editable field that types its own
/// keystroke. Used by the no-hijack witness.
struct ConsumingLeaf {
    saw: Rc<RefCell<Vec<String>>>,
}
impl Renderable for ConsumingLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ConsumingLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, .. } = e {
            self.saw.borrow_mut().push(format!("{key:?}"));
            // A focused editor consumes its own keystroke.
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "ConsumingLeaf"
    }
}

// ─── 1. Target path — the container is the focus target ──────────────────

#[test]
fn on_key_fires_when_container_is_the_focus_target() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9101);
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            // Owner ruling #1: the claim is DATA ("j" is consumed), the
            // observation a `key_pressed` subscriber.
            let c = container().keys(KeyClaim::Only(vec![Key::Character("j".into())]));
            c.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            c
        }));
        rt.set_root(cid);

        // A container with a key claim IS a focus target.
        focus(&mut rt, cid);
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(cid),
            "an on_key container must be focusable so it can be a nav root"
        );

        let res = rt.dispatch_event(&{
            let __w606_input_0 = Key::Character("j".into());
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().len(),
            1,
            "key_pressed must fire for a key routed to the focused container"
        );
        assert_eq!(res, EventResult::Handled, "a claimed key is consumed");
    });
}

// ─── 2. Bubble path — key ignored by a focused descendant reaches on_key ──

#[test]
fn on_key_fires_via_bubble_from_a_focused_descendant() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9102);
        // Construction is session-only (phase7.3): `.child()` adopts into the
        // runtime's ambient build arena, so build the tree inside `scope_run`.
        let node = rt.scope_run(|| {
            let c = container().keys(KeyClaim::All).body(IgnoringLeaf);
            c.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            c
        });
        let (cid, _h) = rt.insert_dyn_scoped(Box::new(node));
        rt.set_root(cid);

        // Focus the DESCENDANT; the key it ignores must bubble to the container.
        let leaf = only_child(&rt, cid);
        focus(&mut rt, leaf);

        // ArrowDown is not framework-reserved (unlike Tab/Esc), so it exercises
        // the generic focus→bubble walk.
        let res = rt.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().len(),
            1,
            "a key the focused descendant ignored must bubble up to the \
             ancestor container's key_pressed"
        );
        assert_eq!(res, EventResult::Handled);
    });
}

// ─── 3. No capture-phase hijack — THE Option-B witness ───────────────────

#[test]
fn on_key_does_not_hijack_a_focused_descendant_that_consumes_the_key() {
    on_main(|| {
        let container_seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let container_seen_c = Rc::clone(&container_seen);
        let leaf_seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

        let mut rt = runtime(9103);
        // Session-only construction (phase7.3) — build inside `scope_run`.
        let node = rt.scope_run(|| {
            // The container WOULD consume "j" if it ever saw it first.
            let c = container().keys(KeyClaim::All).body(ConsumingLeaf {
                saw: Rc::clone(&leaf_seen),
            });
            c.key_pressed()
                .listen(move |ev| container_seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            c
        });
        let (cid, _h) = rt.insert_dyn_scoped(Box::new(node));
        rt.set_root(cid);

        let leaf = only_child(&rt, cid);
        focus(&mut rt, leaf);

        let res = rt.dispatch_event(&{
            let __w606_input_0 = Key::Character("j".into());
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();

        // The focused descendant received + consumed the key in the TARGET
        // phase, BEFORE any ancestor.
        assert_eq!(
            leaf_seen.borrow().len(),
            1,
            "the focused descendant must receive the key first (target phase)"
        );
        // The ancestor container's on_key MUST NOT have fired: KeyDown skips the
        // capture phase, so the focused descendant's Handled short-circuits the
        // bubble. AP#18: reverting the `dispatch.rs` KeyDown skip-capture change
        // REDs this — the container would eat "j" in capture, before the leaf.
        assert!(
            container_seen.borrow().is_empty(),
            "the ancestor container's on_key MUST NOT fire when a focused \
             descendant consumes the key — no capture-phase hijack of typing"
        );
        assert_eq!(res, EventResult::Handled, "the descendant consumed the key");
    });
}

// ─── 4. Return contract — false does not consume ─────────────────────────

#[test]
fn on_key_returning_false_leaves_the_key_ignored() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9104);
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            let c = container().keys(KeyClaim::Observe); // observe but do not claim
            c.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        let res = rt.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(seen.borrow().len(), 1, "the subscriber still runs");
        assert_eq!(
            res,
            EventResult::Ignored,
            "an unclaimed key must NOT be consumed (it keeps bubbling / falls \
             through to framework defaults)"
        );
    });
}

// ─── 5. Focusability tracks on_key ───────────────────────────────────────

#[test]
fn container_focusability_tracks_on_key() {
    // Pure construction — no runtime / signal touch.
    let plain = container();
    assert!(
        !Widget::is_focusable(&plain),
        "a plain structural container is NOT a focus target (unchanged)"
    );
    let nav = container().keys(KeyClaim::Observe);
    assert!(
        Widget::is_focusable(&nav),
        "a container with a key claim IS focusable so an app can focus the nav \
         root directly"
    );
}

// ─── 6. Panic isolation ──────────────────────────────────────────────────

#[test]
fn on_key_panic_is_isolated_and_not_consumed() {
    on_main(|| {
        let mut rt = runtime(9105);
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            let c = container().keys(KeyClaim::Observe);
            c.key_pressed()
                .listen(|_| panic!("boom in user key_pressed subscriber"));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        // Owner ruling #1: NO user code runs inside Container::handle — the
        // claim decides from data, so dispatch returns normally and the
        // (unclaimed) key is NOT consumed, whatever the subscriber does.
        let res = rt.dispatch_event(&{
            let __w606_input_0 = Key::Character("j".into());
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            res,
            EventResult::Ignored,
            "an unclaimed key is not-handled (key not consumed) and a panicking \
             subscriber cannot unwind the framework dispatch stack"
        );
        // The subscriber panic surfaces at the FLUSH (the effect panic policy,
        // ARCH §14.2) — and the runtime stays usable on the next flush.
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
        assert!(
            unwound.is_err(),
            "the panicking subscriber must surface at the delivering flush, not \
             be swallowed"
        );
        SignalRuntime::flush();
    });
}

// ─── 7. KeyEvent carries the modifiers + repeat flag ─────────────────────

#[test]
fn on_key_payload_carries_modifiers_and_repeat() {
    on_main(|| {
        // Record (shift-held, is-repeat) as the handler observed them.
        let seen: Rc<RefCell<Vec<(bool, bool)>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9106);
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            let c = container().keys(KeyClaim::All);
            c.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push((ev.modifiers.shift, ev.repeat)));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        // A Shift-held auto-repeat KeyDown — both flags must reach the handler.
        let res = rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("j".into()),
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: true,
            }
            .build(),
        );
        SignalRuntime::flush();
        // `All` claims unmodified keys only: the Shift chord is observed but
        // keeps bubbling (one claim rule, `KeyClaim::claims`).
        assert_eq!(res, EventResult::Ignored);
        assert_eq!(
            seen.borrow().as_slice(),
            &[(true, true)],
            "the KeyEvent must carry the held modifiers AND the OS repeat flag \
             through to the handler (all other tests use NONE/false)"
        );
    });
}

// ─── 8. Framework-reserved keys (Tab) never reach on_key ─────────────────

#[test]
fn on_key_does_not_receive_framework_reserved_tab() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_c = Rc::clone(&seen);

        let mut rt = runtime(9107);
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            let c = container().keys(KeyClaim::All);
            c.key_pressed()
                .listen(move |ev| seen_c.borrow_mut().push(format!("{:?}", ev.key)));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        // Tab is intercepted by the runtime's focus-cycle chrome BEFORE the
        // three-phase walk (Container does not opt into `wants_tab`), so it must
        // never reach `on_key`. (Esc/Cmd-chords are reserved the same way; bind
        // a Cmd/Ctrl command with `Button::shortcut` instead.)
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert!(
            seen.borrow().is_empty(),
            "framework-reserved Tab (focus cycling) must be intercepted before the \
             three-phase walk and never reach a container's on_key"
        );
    });
}
