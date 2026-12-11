//! §3.2 — coverage + edge-case tests for the interception-consult arm of
//! the three-phase dispatcher and the [`EventCtx`] focus/interceptor
//! mutation surface (ARCHITECTURE.md §5.5 / §5.2).
//!
//! The example-based `dispatch_three_phase.rs` exercises the
//! capture/target/bubble walk with an EMPTY interception stack. This file
//! complements it by driving the LIVE interception consult
//! (`dispatch.rs:193-206`) that runs BEFORE the three-phase walk, plus the
//! `request_focus` last-write-wins contract and the push/pop interceptor
//! lifecycle through `EventCtx`.
//!
//! Robustness scope:
//!   - A matching interceptor that returns `Handled` consumes the event;
//!     the three-phase walk is SKIPPED entirely.
//!   - A matching interceptor that returns `Ignored` falls through to the
//!     normal three-phase dispatch.
//!   - Top-of-stack-first precedence: the most-recently-pushed
//!     interceptor gets first crack.
//!   - `EventFilter` discrimination: `KeyChord` (Exact vs Superset),
//!     `MouseButtonOnly`, `MouseOnly`, `KeyboardOnly`, `All`.
//!   - `request_focus` last-write-wins within one dispatch (bubble outer
//!     overrides inner).
//!   - `pop_interceptor` lifecycle + stale-handle no-op through EventCtx.

// The `let observed = log.borrow().clone(); observed` shape used below is a
// deliberate borrow-lifetime fix (the `Ref` temporary must drop before the
// owning `log` at block end); clippy reads it as `let_and_return`.
#![allow(clippy::let_and_return)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, EventFilter, InterceptionStack, ModifierMatch, PaintCtx,
    Renderable, Widget, WidgetArena, WidgetHandle,
};

// ─── singleton worker thread ────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── logging widget fixture ─────────────────────────────────────────────────
type Log = Rc<RefCell<Vec<&'static str>>>;

struct LoggingNode {
    name: &'static str,
    log: Log,
    result: Cell<EventResult>,
}
impl Renderable for LoggingNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LoggingNode {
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
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.log.borrow_mut().push(self.name);
        self.result.get()
    }
}

/// A matching interceptor that returns `Handled` consumes the event and
/// the three-phase walk does NOT run (no target/ancestor logs appear).
#[test]
fn matching_handled_interceptor_skips_three_phase() {
    let log = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let target = LoggingNode {
            name: "target",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let interceptor = LoggingNode {
            name: "interceptor",
            log: log.clone(),
            result: Cell::new(EventResult::Handled),
        };
        let (target_id, _) = arena.insert(Box::new(target));
        let (intercept_id, _) = arena.insert(Box::new(interceptor));

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        interception.push(intercept_id, EventFilter::All);
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let ret = dispatch(
            &arena,
            &[target_id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        assert_eq!(ret, EventResult::Handled, "interceptor claimed the event");
        let observed = log.borrow().clone();
        observed
    });
    // Only the interceptor ran; the target never saw the event.
    assert_eq!(log, vec!["interceptor"]);
    assert!(!log.contains(&"target"), "three-phase walk must be skipped");
}

/// A matching interceptor that returns `Ignored` falls through to the
/// normal three-phase dispatch — the target still gets the event.
#[test]
fn matching_ignored_interceptor_falls_through() {
    let log = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let target = LoggingNode {
            name: "target",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let interceptor = LoggingNode {
            name: "interceptor",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored), // declines
        };
        let (target_id, _) = arena.insert(Box::new(target));
        let (intercept_id, _) = arena.insert(Box::new(interceptor));

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        interception.push(intercept_id, EventFilter::All);
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let ret = dispatch(
            &arena,
            &[target_id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        assert_eq!(ret, EventResult::Ignored, "nobody claimed the event");
        let observed = log.borrow().clone();
        observed
    });
    // Interceptor ran first (declined), then the three-phase walk ran the
    // target once (single-node path = target only).
    assert_eq!(log, vec!["interceptor", "target"]);
}

/// Top-of-stack-first precedence: with two interceptors both matching and
/// the topmost returning `Handled`, the topmost runs and consumes; the
/// older interceptor never runs.
#[test]
fn top_of_stack_interceptor_gets_first_crack() {
    let log = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let target = LoggingNode {
            name: "target",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let older = LoggingNode {
            name: "older",
            log: log.clone(),
            result: Cell::new(EventResult::Handled),
        };
        let newer = LoggingNode {
            name: "newer",
            log: log.clone(),
            result: Cell::new(EventResult::Handled),
        };
        let (target_id, _) = arena.insert(Box::new(target));
        let (older_id, _) = arena.insert(Box::new(older));
        let (newer_id, _) = arena.insert(Box::new(newer));

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        interception.push(older_id, EventFilter::All); // pushed first
        interception.push(newer_id, EventFilter::All); // top of stack
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let _ = dispatch(
            &arena,
            &[target_id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        let observed = log.borrow().clone();
        observed
    });
    assert_eq!(
        log,
        vec!["newer"],
        "top-of-stack interceptor wins; older never runs"
    );
}

/// `EventFilter::KeyboardOnly` does NOT match a mouse event, so the
/// interceptor is bypassed and the three-phase walk runs.
#[test]
fn keyboard_only_filter_ignores_mouse_event() {
    let log = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let target = LoggingNode {
            name: "target",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let interceptor = LoggingNode {
            name: "interceptor",
            log: log.clone(),
            result: Cell::new(EventResult::Handled),
        };
        let (target_id, _) = arena.insert(Box::new(target));
        let (intercept_id, _) = arena.insert(Box::new(interceptor));

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        interception.push(intercept_id, EventFilter::KeyboardOnly);
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let _ = dispatch(
            &arena,
            &[target_id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        let observed = log.borrow().clone();
        observed
    });
    assert_eq!(
        log,
        vec!["target"],
        "keyboard filter must not match a mouse event"
    );
}

/// `EventFilter::KeyChord` with `ModifierMatch::Exact` matches the exact
/// chord but NOT a superset chord.
#[test]
fn keychord_exact_discriminates_superset() {
    // Exact Cmd-K must fire on Cmd-K and NOT on Cmd-Shift-K.
    let (hit_exact, hit_superset) = on_main(|| {
        let chord = || {
            EventFilter::key_chord(
                Key::Character("k".to_string()),
                Modifiers::CMD,
                openapp_platform::ModifierMatch::Exact,
            )
        };

        let run = |event: UiEvent| -> bool {
            let mut arena = WidgetArena::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));
            let target = LoggingNode {
                name: "target",
                log: log.clone(),
                result: Cell::new(EventResult::Ignored),
            };
            let interceptor = LoggingNode {
                name: "interceptor",
                log: log.clone(),
                result: Cell::new(EventResult::Handled),
            };
            let (target_id, _) = arena.insert(Box::new(target));
            let (intercept_id, _) = arena.insert(Box::new(interceptor));
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            interception.push(intercept_id, chord());
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(&arena, &[target_id], &event, &mut ctx);
            let hit = log.borrow().contains(&"interceptor");
            hit
        };

        let cmd_k = {
            let __w606_input_0 = Key::Character("k".to_string());
            let __w606_input_1 = Modifiers::CMD;
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        };
        let cmd_shift_k = {
            let __w606_input_0 = Key::Character("k".to_string());
            let __w606_input_1 = Modifiers::CMD.with_shift(true);
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        };
        (run(cmd_k), run(cmd_shift_k))
    });
    assert!(hit_exact, "Exact Cmd-K must match Cmd-K");
    assert!(!hit_superset, "Exact Cmd-K must NOT match Cmd-Shift-K");
}

/// `EventFilter::KeyChord` with `ModifierMatch::Superset` matches both the
/// exact chord and a superset chord.
#[test]
fn keychord_superset_matches_extra_modifiers() {
    let hit_superset = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let target = LoggingNode {
            name: "target",
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let interceptor = LoggingNode {
            name: "interceptor",
            log: log.clone(),
            result: Cell::new(EventResult::Handled),
        };
        let (target_id, _) = arena.insert(Box::new(target));
        let (intercept_id, _) = arena.insert(Box::new(interceptor));
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        interception.push(
            intercept_id,
            EventFilter::key_chord(
                Key::Character("k".to_string()),
                Modifiers::CMD,
                ModifierMatch::Superset,
            ),
        );
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let event = {
            let __w606_input_0 = Key::Character("k".to_string());
            let __w606_input_1 = Modifiers::CMD.with_shift(true);
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        };
        let _ = dispatch(&arena, &[target_id], &event, &mut ctx);
        let hit = log.borrow().contains(&"interceptor");
        hit
    });
    assert!(hit_superset, "Superset Cmd-K must fire on Cmd-Shift-K");
}

/// `EventFilter::MouseButtonOnly(Right)` matches a right-click but NOT a
/// left-click.
#[test]
fn mouse_button_only_filter_discriminates_button() {
    let (hit_right, hit_left) = on_main(|| {
        let run = |button: MouseButton| -> bool {
            let mut arena = WidgetArena::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));
            let target = LoggingNode {
                name: "target",
                log: log.clone(),
                result: Cell::new(EventResult::Ignored),
            };
            let interceptor = LoggingNode {
                name: "interceptor",
                log: log.clone(),
                result: Cell::new(EventResult::Handled),
            };
            let (target_id, _) = arena.insert(Box::new(target));
            let (intercept_id, _) = arena.insert(Box::new(interceptor));
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            interception.push(
                intercept_id,
                EventFilter::MouseButtonOnly(MouseButton::Right),
            );
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(
                &arena,
                &[target_id],
                &{
                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(5.0, 5.0),
                        button,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                },
                &mut ctx,
            );
            let hit = log.borrow().contains(&"interceptor");
            hit
        };
        (run(MouseButton::Right), run(MouseButton::Left))
    });
    assert!(hit_right, "right-button filter must match a right-click");
    assert!(!hit_left, "right-button filter must NOT match a left-click");
}

// ─── request_focus: last-write-wins within a dispatch ───────────────────────

/// Two ancestors both call `request_focus` during dispatch. Per the
/// last-write-wins contract, the FINAL writer (the outer ancestor in the
/// bubble phase) wins. We build a 2-node path where the leaf requests
/// focus to itself during target, and the root requests focus to itself
/// during bubble — the root (last writer) must win.
#[test]
fn request_focus_last_write_wins_bubble_overrides() {
    /// A node that calls `request_focus(self_handle)` on every handle().
    struct FocusGrabber {
        handle: Cell<Option<WidgetHandle<FocusGrabber>>>,
        name: &'static str,
        log: Log,
    }
    impl Renderable for FocusGrabber {
        fn paint(
            &self,
            _c: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for FocusGrabber {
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
            ctx: &mut EventCtx<'_>,
            _e: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            self.log.borrow_mut().push(self.name);
            if let Some(h) = self.handle.get() {
                ctx.request_focus(h);
            }
            EventResult::Ignored // keep dispatching so both run
        }
    }

    let (focused, log) = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let root = FocusGrabber {
            handle: Cell::new(None),
            name: "root",
            log: log.clone(),
        };
        let leaf = FocusGrabber {
            handle: Cell::new(None),
            name: "leaf",
            log: log.clone(),
        };
        let (root_id, root_handle) = arena.insert(Box::new(root));
        let (leaf_id, leaf_handle) = arena.insert(Box::new(leaf));
        // Wire each node's self-handle so it can request focus to itself.
        if let Some(w) = arena
            .get(root_id)
            .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<FocusGrabber>())
        {
            w.handle.set(Some(root_handle));
        }
        if let Some(w) = arena
            .get(leaf_id)
            .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<FocusGrabber>())
        {
            w.handle.set(Some(leaf_handle));
        }

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let _ = dispatch(
            &arena,
            &[root_id, leaf_id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        // root is the LAST to run (bubble phase) → last-write-wins.
        let order = log.borrow().clone();
        (focus_request.focus_request, (order, root_id, leaf_id))
    });

    let (order, root_id, _leaf_id) = log;
    // Capture defaults to Ignored; target leaf then bubble root. root writes last.
    assert_eq!(order, vec!["leaf", "root"]);
    assert_eq!(
        focused,
        Some(root_id),
        "the LAST request_focus writer (root, in bubble) must win"
    );
}

/// `request_focus` is a no-op observable surface when no widget calls it:
/// the focus_request stays `None` after a dispatch where every handler
/// ignores.
#[test]
fn no_request_focus_leaves_request_none() {
    let focused = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let node = LoggingNode {
            name: "n",
            log,
            result: Cell::new(EventResult::Ignored),
        };
        let (id, _) = arena.insert(Box::new(node));
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let _ = dispatch(
            &arena,
            &[id],
            &{
                let __w606_input_0 = MouseButton::Left;
                let button: MouseButton = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            },
            &mut ctx,
        );
        focus_request.focus_request
    });
    assert_eq!(focused, None);
}

/// Pushing then popping an interceptor through `EventCtx` (the in-handler
/// door) round-trips: after the pop, the stack no longer routes events to
/// it. Also exercises stale-handle pop = no-op via a double-pop.
#[test]
fn eventctx_push_pop_interceptor_lifecycle() {
    struct Registrar {
        child: WidgetHandle<LoggingNode>,
        // None until we push; Some after; we pop on the SECOND handle().
        state: RefCell<Option<openapp_widget::InterceptorHandle>>,
        pop_now: Cell<bool>,
    }
    impl Renderable for Registrar {
        fn paint(
            &self,
            _c: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Registrar {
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
            ctx: &mut EventCtx<'_>,
            _e: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            if self.pop_now.get() {
                if let Some(h) = self.state.borrow_mut().take() {
                    ctx.pop_interceptor(h);
                    // Double-pop the same handle — must be a no-op.
                    ctx.pop_interceptor(h);
                }
            } else if self.state.borrow().is_none() {
                let h = ctx.push_interceptor(self.child, EventFilter::All);
                *self.state.borrow_mut() = Some(h);
            }
            EventResult::Ignored
        }
    }

    let (len_after_push, len_after_pop) = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let child = LoggingNode {
            name: "child",
            log,
            result: Cell::new(EventResult::Ignored),
        };
        let (_child_id, child_handle) = arena.insert(Box::new(child));
        let registrar = Registrar {
            child: child_handle,
            state: RefCell::new(None),
            pop_now: Cell::new(false),
        };
        let (reg_id, _) = arena.insert(Box::new(registrar));

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();

        // Dispatch #1 — registrar pushes the interceptor.
        {
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(
                &arena,
                &[reg_id],
                &{
                    let __w606_input_0 = MouseButton::Left;
                    let button: MouseButton = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(5.0, 5.0),
                        button,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                },
                &mut ctx,
            );
        }
        let after_push = interception.len();

        // Flip the registrar to pop on the next dispatch.
        if let Some(r) = arena
            .get(reg_id)
            .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Registrar>())
        {
            r.pop_now.set(true);
        }

        // Dispatch #2 — registrar pops (and double-pops; must not panic).
        {
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(
                &arena,
                &[reg_id],
                &{
                    let __w606_input_0 = MouseButton::Left;
                    let button: MouseButton = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(5.0, 5.0),
                        button,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                },
                &mut ctx,
            );
        }
        let after_pop = interception.len();
        (after_push, after_pop)
    });
    assert_eq!(len_after_push, 1, "push registers one interceptor");
    assert_eq!(len_after_pop, 0, "pop removes it; double-pop is a no-op");
}
