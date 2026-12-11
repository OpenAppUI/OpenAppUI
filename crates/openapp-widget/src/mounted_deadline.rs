//! A mount-owned one-shot: the existing timer tick publishes data, and the
//! existing signal flush delivers it after the registry borrow is released.

use crate::timer::{timeout_at_bound, with_timer_scope, TimerHandle, TimerRegistry};
use openapp_platform::clock::Instant;
use openapp_signals::{guarded_effect, EffectHandle, ReadSignal, Signal, SignalScope};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// One piece of scheduled work. Change generation for new work even when its
/// absolute deadline equals the preceding request (for example a zero-TTL toast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeadlineRequest {
    /// Caller-owned identity of the work, retained while only its geometry moves.
    pub generation: u64,
    /// Exact absolute deadline; never reconstructed from a sampled clock delta.
    pub at: Instant,
}

impl DeadlineRequest {
    /// Work `generation` due at the absolute deadline `at`.
    pub const fn new(generation: u64, at: Instant) -> Self {
        Self { generation, at }
    }
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    arm: u64,
    request: DeadlineRequest,
    fired_at: Instant,
}

struct State {
    alive: Cell<bool>,
    arm: Cell<u64>,
    request: Cell<Option<DeadlineRequest>>,
    consumed: Cell<Option<u64>>,
    source: ReadSignal<Option<DeadlineRequest>>,
    pending: Signal<Option<Pending>>,
    timer: RefCell<Option<TimerHandle>>,
    registry: TimerRegistry,
    on_due: Box<dyn Fn(Instant)>,
}

#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
pub(crate) struct MountedDeadline {
    state: Rc<State>,
    effects: Vec<EffectHandle>,
    // Effects are disposed explicitly first; the private scope is the fallback
    // owner if construction or a callback unwinds.
    _scope: SignalScope,
}

impl MountedDeadline {
    pub(crate) fn new(
        registry: TimerRegistry,
        source: ReadSignal<Option<DeadlineRequest>>,
        on_due: impl Fn(Instant) + 'static,
    ) -> Self {
        let scope = SignalScope::new();
        let state = scope.run(|| {
            Rc::new(State {
                alive: Cell::new(true),
                arm: Cell::new(0),
                request: Cell::new(None),
                consumed: Cell::new(None),
                source,
                pending: Signal::new(None),
                timer: RefCell::new(None),
                registry,
                on_due: Box::new(on_due),
            })
        });
        let mut owned = Self {
            state,
            effects: Vec::new(),
            _scope: scope,
        };
        let weak = Rc::downgrade(&owned.state);
        let arm_effect = owned._scope.run(|| {
            guarded_effect(move || {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                if !state.alive.get() {
                    return;
                }
                let next = state.source.get();
                if state.request.get() == next {
                    return;
                }
                state.request.set(next);
                let arm = state
                    .arm
                    .get()
                    .checked_add(1)
                    .expect("mounted deadline arm generation exhausted");
                state.arm.set(arm);
                let retired = state.timer.borrow_mut().take();
                drop(retired);
                let Some(request) = next else {
                    return;
                };
                let weak = Rc::downgrade(&state);
                let timer = timeout_at_bound(&state.registry, request.at, move |fired_at| {
                    let Some(state) = weak.upgrade() else {
                        return;
                    };
                    if state.alive.get() && state.arm.get() == arm
                    // PEEK-IN-SCOPE-OK: deferred timer callback checks freshness; the arm effect already tracks the source.
                    && state.source.peek() == Some(request)
                    {
                        // Delivery queues here so Runtime flushes this request after
                        // the tick.
                        state.pending.set(Some(Pending {
                            arm,
                            request,
                            fired_at,
                        }));
                    }
                });
                *state.timer.borrow_mut() = Some(timer);
            })
        });
        owned.effects.push(arm_effect);
        let weak = Rc::downgrade(&owned.state);
        let delivery_effect = owned._scope.run(|| {
            guarded_effect(move || {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                if !state.alive.get() {
                    return;
                }
                let Some(pending) = state.pending.get() else {
                    return;
                };
                // Peek the LIVE source, not just the arm observer's last value:
                // source and delivery effects may run in either order in this flush.
                if state.arm.get() != pending.arm
                || state.request.get() != Some(pending.request)
                // PEEK-IN-SCOPE-OK: pending drives delivery; this untracked freshness check rejects a retarget before the arm effect settles.
                || state.source.peek() != Some(pending.request)
                || state.consumed.get() == Some(pending.arm)
                {
                    return;
                }
                // Latch before arbitrary client work/reentrant flush. Keep the
                // pending signal unchanged: clearing it would dirty our own effect.
                state.consumed.set(Some(pending.arm));
                let fired = state.timer.borrow_mut().take();
                drop(fired);
                with_timer_scope(&state.registry, || (state.on_due)(pending.fired_at));
            })
        });
        owned.effects.push(delivery_effect);
        owned
    }
}

impl Drop for MountedDeadline {
    fn drop(&mut self) {
        self.state.alive.set(false);
        self.state.arm.set(self.state.arm.get().wrapping_add(1));
        let timer = self.state.timer.borrow_mut().take();
        drop(timer);
        self.effects.clear();
        // Both closures and timer actions capture Weak<State>, so no cycle can
        // keep the source, callback, registry or private scope alive after unbind.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer::{current_timer_registry, timeout, TimerRegistryInner};
    use openapp_signals::{derived, SignalRuntime};
    use openapp_test_worker::on_main;
    use std::time::Duration;

    fn registry() -> TimerRegistry {
        Rc::new(RefCell::new(TimerRegistryInner::new()))
    }
    fn request(generation: u64, at: Instant) -> DeadlineRequest {
        DeadlineRequest { generation, at }
    }
    fn fire(registry: &TimerRegistry, now: Instant) -> bool {
        let fired = crate::timer::tick_all(registry, now).finish().0;
        SignalRuntime::flush();
        fired
    }

    #[test]
    fn exact_absolute_deadline_delivers_actual_late_tick_only_after_borrow() {
        on_main(|| {
            let registry = registry();
            // Deliberately far from the ambient clock: no duration reconstruction.
            let due = Instant::now() + Duration::from_secs(10_000);
            let source = Signal::new(Some(request(1, due)));
            let delivered = Rc::new(RefCell::new(Vec::new()));
            let output = delivered.clone();
            let _mount = MountedDeadline::new(registry.clone(), source.read_only(), move |now| {
                output.borrow_mut().push(now)
            });
            assert_eq!(
                crate::timer::tick_all(&registry, due - Duration::from_nanos(1)).finish(),
                (false, Some(due))
            );
            let late = due + Duration::from_secs(7);
            assert_eq!(
                crate::timer::tick_all(&registry, late).finish(),
                (true, None)
            );
            assert!(
                delivered.borrow().is_empty(),
                "client callback must wait until the registry borrow ended"
            );
            SignalRuntime::flush();
            assert_eq!(*delivered.borrow(), [late]);
            assert!(!fire(&registry, late + Duration::from_secs(1)));
            assert_eq!(*delivered.borrow(), [late]);
        });
    }

    #[test]
    fn same_instant_new_generation_survives_memoization_and_waits_for_next_tick() {
        on_main(|| {
            let registry = registry();
            let due = Instant::now();
            let input = Signal::new(Some(request(1, due)));
            let copy = input.clone();
            let source = derived(move || copy.get());
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let next = input.clone();
            let _mount = MountedDeadline::new(registry.clone(), source.clone(), move |now| {
                assert_eq!(now, due);
                count.set(count.get() + 1);
                if count.get() == 1 {
                    next.set(Some(request(2, due)));
                }
            });
            assert!(fire(&registry, due));
            assert_eq!(
                calls.get(),
                1,
                "promotion is not recursively ticked in this delivery"
            );
            assert!(fire(&registry, due));
            assert_eq!(calls.get(), 2);
            input.set(Some(request(2, due)));
            SignalRuntime::flush();
            assert!(!fire(&registry, due));
            assert_eq!(
                calls.get(),
                2,
                "an unchanged request cannot re-arm its consumed one-shot"
            );
        });
    }

    #[test]
    fn rearm_and_callback_keep_owner_with_foreign_or_absent_ambient_scope() {
        on_main(|| {
            let owner = registry();
            let foreign = registry();
            let due = Instant::now();
            let source = Signal::new(None);
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let expected_owner = owner.clone();
            let _mount = MountedDeadline::new(owner.clone(), source.read_only(), move |_| {
                assert!(Rc::ptr_eq(
                    &current_timer_registry().unwrap(),
                    &expected_owner
                ));
                count.set(count.get() + 1);
            });
            with_timer_scope(&foreign, || {
                source.set(Some(request(1, due)));
                SignalRuntime::flush();
                assert!(!fire(&foreign, due));
                assert!(fire(&owner, due));
                assert!(Rc::ptr_eq(&current_timer_registry().unwrap(), &foreign));
            });
            source.set(Some(request(2, due)));
            SignalRuntime::flush();
            assert!(current_timer_registry().is_none());
            assert!(!fire(&foreign, due));
            assert!(fire(&owner, due));
            assert!(current_timer_registry().is_none());
            assert_eq!(calls.get(), 2);
        });
    }

    #[test]
    fn cancellation_and_retarget_reject_already_pending_delivery() {
        on_main(|| {
            let registry = registry();
            let due = Instant::now();
            let source = Signal::new(Some(request(1, due)));
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let _mount = MountedDeadline::new(registry.clone(), source.read_only(), move |_| {
                count.set(count.get() + 1)
            });
            assert!(crate::timer::tick_all(&registry, due).finish().0);
            source.set(None);
            SignalRuntime::flush();
            assert_eq!(calls.get(), 0);
            source.set(Some(request(2, due)));
            SignalRuntime::flush();
            assert!(crate::timer::tick_all(&registry, due).finish().0);
            source.set(Some(request(3, due + Duration::from_secs(1))));
            SignalRuntime::flush();
            assert_eq!(calls.get(), 0);
            assert!(!fire(&registry, due));
            assert!(fire(&registry, due + Duration::from_secs(1)));
            assert_eq!(calls.get(), 1);
        });
    }

    #[test]
    fn delivery_can_reenter_flush_and_register_a_timer_without_a_borrow_collision() {
        on_main(|| {
            let registry = registry();
            let due = Instant::now();
            let source = Signal::new(Some(request(1, due)));
            let next = source.clone();
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let nested = Rc::new(RefCell::new(Vec::new()));
            let handles = nested.clone();
            let _mount = MountedDeadline::new(registry.clone(), source.read_only(), move |_| {
                count.set(count.get() + 1);
                handles
                    .borrow_mut()
                    .push(timeout(Duration::from_secs(100), || {}));
                if count.get() == 1 {
                    next.set(Some(request(2, due)));
                    SignalRuntime::flush();
                }
            });
            assert!(fire(&registry, due));
            assert_eq!(calls.get(), 1);
            assert!(fire(&registry, due));
            assert_eq!(calls.get(), 2);
            assert_eq!(nested.borrow().len(), 2);
            assert!(registry.borrow().has_armed());
        });
    }

    #[test]
    fn unbind_disposes_pending_delivery_and_releases_weak_captured_state() {
        on_main(|| {
            let registry = registry();
            let due = Instant::now();
            let source = Signal::new(Some(request(1, due)));
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let mount = MountedDeadline::new(registry.clone(), source.read_only(), move |_| {
                count.set(count.get() + 1)
            });
            let weak = Rc::downgrade(&mount.state);
            assert!(crate::timer::tick_all(&registry, due).finish().0);
            drop(mount);
            assert!(
                weak.upgrade().is_none(),
                "effects and timer closures must not own State"
            );
            source.set(Some(request(2, due)));
            SignalRuntime::flush();
            assert!(!fire(&registry, due));
            assert_eq!(calls.get(), 0);
        });
    }

    struct Probe {
        source: ReadSignal<Option<DeadlineRequest>>,
        callback: Rc<dyn Fn(Instant)>,
    }
    impl crate::Renderable for Probe {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for Probe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mount(&self, ctx: &crate::MountCtx<'_>) {
            let callback = self.callback.clone();
            ctx.deadline(self.source.clone(), move |now| callback(now));
        }
    }

    #[test]
    fn real_mount_removal_cancels_deadline_and_remount_receives_a_fresh_arm() {
        on_main(|| {
            let mut runtime = crate::Runtime::new(openapp_platform::WindowId::MAIN);
            let due = Instant::now();
            let source = runtime.scope_run(|| Signal::new(Some(request(1, due))));
            let calls = Rc::new(RefCell::new(Vec::new()));
            let output = calls.clone();
            let callback: Rc<dyn Fn(Instant)> = Rc::new(move |now| output.borrow_mut().push(now));
            let (id, _) = runtime.insert_dyn_scoped(Box::new(Probe {
                source: source.read_only(),
                callback: callback.clone(),
            }));
            assert!(runtime.advance_intervals_at(due).0);
            assert_eq!(*calls.borrow(), [due]);
            source.set(Some(request(2, due + Duration::from_secs(1))));
            runtime.flush_signals();
            runtime.remove_widget(id);
            runtime.drain_drop_queue_for_test_support();
            assert!(!runtime.advance_intervals_at(due + Duration::from_secs(1)).0);
            assert_eq!(*calls.borrow(), [due]);
            let (new_id, _) = runtime.insert_dyn_scoped(Box::new(Probe {
                source: source.read_only(),
                callback,
            }));
            assert_ne!(new_id, id);
            assert!(runtime.advance_intervals_at(due + Duration::from_secs(1)).0);
            assert_eq!(*calls.borrow(), [due, due + Duration::from_secs(1)]);
        });
    }
}
