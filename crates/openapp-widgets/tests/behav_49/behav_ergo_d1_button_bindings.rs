//! A button states its click effect — `.sets`, `.toggles`, `.submits`,
//! `.refreshes` — and the button owns the subscription: it ends when the
//! button leaves the tree, never later, with no `.persist()` at the call site.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::{Event, Signal, SignalRuntime, SignalScope};
use openapp_widget::{dynamic, scoped_mutation, scoped_resource, Runtime, WidgetApp};
use openapp_widgets::{button, container, Button, ClickEvent};

use crate::common::on_main;
use crate::common::runtime_input::press;

thread_local! {
    static SPAWNED: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}
/// Keeps spawned work without polling it: an accepted submit/refresh is one
/// spawn (held, so the run stays pending instead of being interrupted).
struct Count;
impl Spawner for Count {
    fn spawn_local(&self, future: LocalBoxFuture<'static, ()>) {
        SPAWNED.with(|n| n.borrow_mut().push(future));
    }
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send>) {
        unreachable!("no blocking work here")
    }
}
fn spawned() -> usize {
    SPAWNED.with(|n| n.borrow().len())
}
/// Poll every held future once: a submitted operation runs its synchronous
/// part (it receives its input) on the first poll.
fn poll_held() {
    let futures: Vec<LocalBoxFuture<'static, ()>> =
        SPAWNED.with(|n| n.borrow_mut().drain(..).collect());
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut pending = Vec::new();
    for mut future in futures {
        if future.as_mut().poll(&mut cx).is_pending() {
            pending.push(future);
        }
    }
    SPAWNED.with(|n| n.borrow_mut().extend(pending));
}

const SURFACE: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// Mount `btn` as the root of a fresh runtime and click it once.
fn click_once(rt: &mut Runtime) {
    let _ = press(rt, Point::new(SURFACE.width / 2.0, SURFACE.height / 2.0));
    SignalRuntime::flush();
}
fn runtime_for(btn: Button, seed: u64) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = rt.arena_mut().insert(Box::new(btn));
    rt.set_root(id);
    rt.layout(SURFACE);
    rt
}

#[test]
fn each_binding_states_its_effect_on_a_click() {
    on_main(|| {
        install_spawner(Arc::new(Count));
        let scope = SignalScope::new();
        scope.run(|| {
            // sets: a Signal (or any SignalBinding) receives the value.
            let pane = Signal::new(0);
            let mut rt = runtime_for(button("Second").sets(pane.clone(), 7), 4101);
            click_once(&mut rt);
            assert_eq!(pane.peek(), 7, "`.sets` writes its value on a click");

            // toggles: every click flips the binding.
            let flag = Signal::new(false);
            let mut rt = runtime_for(button("Flip").toggles(flag.clone()), 4102);
            click_once(&mut rt);
            assert!(flag.peek(), "the first click flips false → true");
            click_once(&mut rt);
            assert!(!flag.peek(), "the second click flips it back");

            // submits: the task accepts the input (pending, one spawned run).
            let task = scoped_mutation(|n: u32| async move { Ok::<u32, ()>(n) });
            let before = spawned();
            let mut rt = runtime_for(button("Save").submits(&task, 3), 4103);
            assert!(
                !task.pending_signal().peek(),
                "nothing submitted before the click"
            );
            click_once(&mut rt);
            assert!(
                task.pending_signal().peek(),
                "`.submits` hands the input to the task"
            );
            assert_eq!(spawned(), before + 1, "one accepted run");

            // refreshes: a scoped resource starts another load.
            let resource = scoped_resource(|| (), |()| async { Ok::<u32, ()>(1) });
            let before = spawned();
            // The holding spawner never completes the initial read, so the
            // busy look would block the press; the door alone is pinned here
            // (the busy state in `a_bound_button_takes_no_second_press…`).
            let mut rt = runtime_for(
                button("Refresh")
                    .refreshes(&resource)
                    .while_busy(openapp_widgets::WhileBusy::Clickable),
                4104,
            );
            click_once(&mut rt);
            assert!(spawned() > before, "`.refreshes` restarts the read");
        });
    });
}

#[test]
fn a_binding_lives_exactly_as_long_as_its_button() {
    on_main(|| {
        // Built and dropped without ever mounting: nothing outlives the button.
        let scope = SignalScope::new();
        scope.run(|| {
            let target = Signal::new(0);
            let flag = Signal::new(false);
            let b = button("x");
            let clicked: Event<ClickEvent> = b.clicked();
            let b = b.sets(target.clone(), 1).toggles(flag.clone());
            assert_eq!(clicked.subscriber_count(), 2, "two bindings, two listeners");
            drop(b);
            SignalRuntime::flush();
            assert_eq!(
                clicked.subscriber_count(),
                0,
                "dropping the button ends its bindings although the scope lives on"
            );
        });

        // Mounted, then removed by a rebuild: the bindings leave with it.
        let show = Signal::new(true);
        let target = Signal::new(0);
        let events: Rc<RefCell<Vec<Event<ClickEvent>>>> = Rc::new(RefCell::new(Vec::new()));
        let app = {
            let show = show.clone();
            let events = events.clone();
            WidgetApp::new(move || {
                let events = events.clone();
                let target = target.clone();
                WidgetApp::root(dynamic(show.clone(), (), move |visible: &bool, _| {
                    if *visible {
                        let b = button("Bound");
                        events.borrow_mut().push(b.clicked());
                        container().body(b.sets(target.clone(), 5))
                    } else {
                        container()
                    }
                }))
            })
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 300.0,
            height: 120.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let clicked = events.borrow()[0].clone();
        assert_eq!(
            clicked.subscriber_count(),
            1,
            "precondition: mounted and bound"
        );
        show.set(false);
        for _ in 0..3 {
            let _ = h.tick();
        }
        SignalRuntime::flush();
        assert_eq!(
            clicked.subscriber_count(),
            0,
            "the binding ends when its button leaves the tree"
        );
    });
}

/// Mount `build()` alone in a 200×60 window (it fills it) and return the
/// harness; a press at the window centre presses it.
fn mounted(
    build: impl Fn() -> Button + 'static,
) -> openapp_platform::headless::HeadlessHarness<WidgetApp> {
    let build = Rc::new(build);
    let app = WidgetApp::new(move || WidgetApp::root(build()));
    let mut h = openapp_widgets_testkit::MountSpec::new(SURFACE)
        .unpainted()
        .install(app);
    let _ = h.tick();
    h
}
fn press_centre(h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>) {
    let _ = h.click_at(Point::new(SURFACE.width / 2.0, SURFACE.height / 2.0));
    SignalRuntime::flush();
    let _ = h.tick();
    SignalRuntime::flush();
}
/// Count the button's activations (a press that reaches `clicked`).
fn counted(button: Button, fires: &Rc<RefCell<u32>>) -> Button {
    let fires = fires.clone();
    button.clicked().listen(move |_| *fires.borrow_mut() += 1);
    button
}

/// A bound target's busy state is the button's: no second activation while
/// a submitted run or a re-read is pending (submits: disabled by default,
/// refreshes: loading), `.while_busy(WhileBusy::Clickable)` opts out, and a
/// caller's own `.disabled(..)` composes in either builder order.
#[test]
fn a_bound_button_takes_no_second_press_while_its_target_is_busy() {
    on_main(|| {
        install_spawner(Arc::new(Count));
        let scope = SignalScope::new();
        scope.run(|| {
            // submits: the second press during the run does not activate.
            let task = scoped_mutation(|n: u32| async move { Ok::<u32, ()>(n) });
            let fires = Rc::new(RefCell::new(0));
            let mut h = {
                let (task, fires) = (task.clone(), fires.clone());
                mounted(move || counted(button("Save").submits(&task, 1), &fires))
            };
            press_centre(&mut h);
            assert!(
                task.pending_signal().peek(),
                "precondition: the run is pending"
            );
            press_centre(&mut h);
            assert_eq!(
                *fires.borrow(),
                1,
                "submits: no second activation while pending"
            );

            // refreshes: the same, through the loading look.
            let resource = scoped_resource(|| (), |()| async { Ok::<u32, ()>(1) });
            let fires = Rc::new(RefCell::new(0));
            let mut h = {
                let (resource, fires) = (resource.clone(), fires.clone());
                mounted(move || counted(button("Reload").refreshes(&resource), &fires))
            };
            assert!(
                resource.pending_signal().peek(),
                "precondition: the read is pending"
            );
            press_centre(&mut h);
            assert_eq!(
                *fires.borrow(),
                0,
                "refreshes: no activation while re-reading"
            );

            // Opt-out: presses reach the target.
            let task = scoped_mutation(|n: u32| async move { Ok::<u32, ()>(n) });
            let fires = Rc::new(RefCell::new(0));
            let mut h = {
                let (task, fires) = (task.clone(), fires.clone());
                mounted(move || {
                    counted(
                        button("Save")
                            .submits(&task, 1)
                            .while_busy(openapp_widgets::WhileBusy::Clickable),
                        &fires,
                    )
                })
            };
            press_centre(&mut h);
            press_centre(&mut h);
            assert_eq!(
                *fires.borrow(),
                2,
                "Clickable: the press reaches the target"
            );

            // Composition: the caller's own disabled input holds in both orders.
            for disabled_first in [true, false] {
                let task = scoped_mutation(|n: u32| async move { Ok::<u32, ()>(n) });
                let off = Signal::new(true);
                let fires = Rc::new(RefCell::new(0));
                let mut h = {
                    let (task, off, fires) = (task.clone(), off.clone(), fires.clone());
                    mounted(move || {
                        let b = if disabled_first {
                            button("Save").disabled(off.clone()).submits(&task, 1)
                        } else {
                            button("Save").submits(&task, 1).disabled(off.clone())
                        };
                        counted(b, &fires)
                    })
                };
                press_centre(&mut h);
                assert_eq!(
                    *fires.borrow(),
                    0,
                    "the caller's disabled input still applies"
                );
                off.set(false);
                SignalRuntime::flush();
                let _ = h.tick();
                press_centre(&mut h);
                assert_eq!(*fires.borrow(), 1, "enabled and idle: the press activates");
                press_centre(&mut h);
                assert_eq!(*fires.borrow(), 1, "then busy: no second activation");
            }
        });
    });
}

/// `.submits(&task, signal)` submits the signal's value at the press, and
/// `.submits_from(&task, source)` runs its source once per press: `None`
/// submits nothing, `Some(input)` submits it.
#[test]
fn submit_input_is_read_at_the_press() {
    on_main(|| {
        install_spawner(Arc::new(Count));
        let scope = SignalScope::new();
        let seen: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
        let task = scope.run(|| {
            let seen = seen.clone();
            scoped_mutation(move |n: u32| {
                seen.borrow_mut().push(n);
                async move { Ok::<u32, ()>(n) }
            })
        });
        // A signal input: its value at the press, not at build.
        let choice = Signal::new(1u32);
        let mut h = {
            let (task, choice) = (task.clone(), choice.clone());
            mounted(move || button("Submit choice").submits(&task, choice.clone()))
        };
        choice.set(7);
        SignalRuntime::flush();
        press_centre(&mut h);
        poll_held();
        assert_eq!(*seen.borrow(), vec![7], "the value at the press");

        // An input source: called at the press only.
        seen.borrow_mut().clear();
        let ready = Signal::new(None::<u32>);
        let calls = Rc::new(RefCell::new(0u32));
        let mut h = {
            let (task, ready, calls) = (task.clone(), ready.clone(), calls.clone());
            mounted(move || {
                let (ready, calls) = (ready.clone(), calls.clone());
                button("Submit draft").submits_from(&task, move || {
                    *calls.borrow_mut() += 1;
                    ready.peek()
                })
            })
        };
        press_centre(&mut h);
        poll_held();
        assert!(seen.borrow().is_empty(), "None submits nothing");
        ready.set(Some(9));
        ready.set(Some(10));
        SignalRuntime::flush();
        poll_held();
        assert_eq!(
            *calls.borrow(),
            1,
            "the source runs per press, not per change"
        );
        press_centre(&mut h);
        poll_held();
        assert_eq!(*seen.borrow(), vec![10], "Some(input) is submitted");
        assert_eq!(*calls.borrow(), 2);
    });
}
