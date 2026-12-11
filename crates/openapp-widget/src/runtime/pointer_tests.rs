//! Private lifecycle gates for per-window presentation and its native sink.
use super::{tests_support::on_main, Runtime};
use crate::{PaintCtx, Renderable, StyleProps, Widget};
use openapp_geo::{CursorIcon, Point, Size, WidgetId};
use openapp_platform::{Modifiers, PointerFacts, UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct CursorLeaf {
    props: StyleProps,
}
impl Renderable for CursorLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CursorLeaf {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn is_focusable(&self) -> bool {
        true
    }
}
fn fixture() -> (Runtime, WidgetId, Signal<CursorIcon>) {
    fixture_window(WindowId::MAIN)
}
fn fixture_window(window: WindowId) -> (Runtime, WidgetId, Signal<CursorIcon>) {
    let mut runtime = Runtime::new(window);
    let (widget, source) = runtime.scope_run(|| {
        let source = Signal::new(CursorIcon::IBeam);
        let widget = CursorLeaf {
            props: StyleProps::default().with_cursor(source.clone()),
        };
        (widget, source)
    });
    let (root, _) = runtime.arena_mut().insert_dyn(Box::new(widget));
    runtime.set_root(root);
    runtime.layout(Size {
        width: 200.0,
        height: 100.0,
    });
    (runtime, root, source)
}
fn facts(position: Option<Point>, authority: bool, generation: u64) -> PointerFacts {
    PointerFacts::default()
        .with_position(position)
        .with_present(position.is_some())
        .with_authority(authority)
        .with_generation(generation)
}
fn sink(runtime: &mut Runtime) -> Rc<RefCell<Vec<CursorIcon>>> {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let output = calls.clone();
    runtime.bind_window_sink(std::rc::Rc::new(
        crate::test_support::RecordingWindowSink::with_observer({
            let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon) -> bool> =
                Rc::new(move |icon| {
                    output.borrow_mut().push(icon);
                    true
                });
            std::rc::Rc::new(move |event| match event {
                crate::test_support::WindowSinkEvent::CursorIcon(value) => callback(value),
                _ => true,
            })
        }),
    ));
    calls
}

#[test]
fn rejected_native_application_retries_same_icon_without_new_input() {
    on_main(|| {
        let (mut runtime, _, _) = fixture();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let output = calls.clone();
        runtime.bind_window_sink(std::rc::Rc::new(
            crate::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon) -> bool> =
                    Rc::new(move |icon| {
                        let mut calls = output.borrow_mut();
                        calls.push(icon);
                        calls.len() > 1
                    });
                std::rc::Rc::new(move |event| match event {
                    crate::test_support::WindowSinkEvent::CursorIcon(value) => callback(value),
                    _ => true,
                })
            }),
        ));
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().as_slice(), &[CursorIcon::IBeam]);
        assert!(
            runtime.pointer.applied.get().is_none(),
            "rejected application cannot populate dedup cache"
        );
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().as_slice(),
            &[CursorIcon::IBeam, CursorIcon::IBeam]
        );
        assert_eq!(runtime.pointer.applied.get(), Some((CursorIcon::IBeam, 1)));
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().len(),
            2,
            "successful retry restores deduplication"
        );
    });
}

#[test]
fn native_authority_is_independent_of_keyboard_focus() {
    on_main(|| {
        let (mut runtime, root, source) = fixture();
        let calls = sink(&mut runtime);
        runtime.set_focus(Some(root));
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        runtime.dispatch_event(&UiEvent::FocusLost);
        source.set(CursorIcon::Wait);
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().last(),
            Some(&CursorIcon::Wait),
            "keyboard blur cannot veto native authority"
        );
        let count = calls.borrow().len();
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), false, 2));
        runtime.set_focus(Some(root));
        source.set(CursorIcon::Pointer);
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().len(),
            count,
            "keyboard focus cannot confer native authority"
        );
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 3));
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::Pointer));
    });
}

#[test]
fn absent_position_suspends_dependencies_without_pending_observer_spin() {
    on_main(|| {
        let (mut runtime, _, source) = fixture();
        let calls = sink(&mut runtime);
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        runtime.pointer_facts_changed(facts(None, false, 2));
        runtime.reconcile_pointer();
        assert!(!runtime.pointer.observer.is_dirty());
        SignalRuntime::flush();
        let count = calls.borrow().len();
        source.set(CursorIcon::Wait);
        runtime.reconcile_pointer();
        SignalRuntime::drain_orphan_signals();
        assert!(
            !runtime.pointer.observer.is_dirty(),
            "suspended observer detached from source"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "no observer-only work may keep the idle loop runnable"
        );
        assert_eq!(
            calls.borrow().len(),
            count,
            "unknown coordinates cannot apply a cursor"
        );
    });
}

#[test]
fn real_origin_is_valid_but_mousemove_cannot_override_native_facts() {
    on_main(|| {
        let (mut runtime, root, _) = fixture();
        let calls = sink(&mut runtime);
        runtime.pointer_facts_changed(facts(Some(Point::default()), true, 1));
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().as_slice(), &[CursorIcon::IBeam]);
        assert_eq!(runtime.hovered_widget.get(), Some(root));
        runtime.pointer_facts_changed(facts(None, false, 2));
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::default(),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(runtime.pointer.position.get(), None);
        assert!(!runtime.pointer.authority.get());
        assert_eq!(
            calls.borrow().len(),
            1,
            "event coordinates cannot overwrite a native absence observation"
        );
    });
}

struct BlockingOverlay {
    visible: Signal<bool>,
}
impl Renderable for BlockingOverlay {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BlockingOverlay {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new().visible(self.visible.clone())
    }
    fn cursor_icon(
        &self,
        _: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::Default)
    }
}

#[test]
fn overlay_occlusion_clears_underlying_physical_hover_without_mousemove() {
    on_main(|| {
        let (mut runtime, root, _) = fixture();
        let calls = sink(&mut runtime);
        let visible = runtime.scope_run(|| Signal::new(false));
        let source = visible.clone();
        runtime.install_detached(crate::OverlayOrigin::Window, move || BlockingOverlay {
            visible: source,
        });
        let surface = runtime
            .detached_mounts
            .last()
            .expect("ordinary detached root")
            .root;
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        assert_eq!(runtime.hovered_widget.get(), Some(root));
        visible.set(true);
        runtime.reconcile_pointer();
        assert_eq!(runtime.hovered_widget.get(), Some(surface));
        assert_eq!(
            runtime.arena().pseudo_state_bits(root) & super::pseudo::HOVER,
            0
        );
        assert_ne!(
            runtime.arena().pseudo_state_bits(surface) & super::pseudo::HOVER,
            0
        );
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::Default));
        visible.set(false);
        runtime.reconcile_pointer();
        assert_eq!(runtime.hovered_widget.get(), Some(root));
        assert_eq!(
            runtime.arena().pseudo_state_bits(surface) & super::pseudo::HOVER,
            0
        );
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::IBeam));
    });
}

#[test]
fn equal_results_deduplicate_within_authority_epoch_and_reapply_after_reentry() {
    on_main(|| {
        let (mut runtime, _, source) = fixture();
        let calls = sink(&mut runtime);
        let position = Some(Point::new(10.0, 10.0));
        runtime.pointer_facts_changed(facts(position, true, 1));
        runtime.reconcile_pointer();
        source.set(CursorIcon::IBeam);
        runtime.reconcile_pointer();
        runtime.pointer.invalidate();
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().as_slice(), &[CursorIcon::IBeam]);
        runtime.pointer_facts_changed(facts(None, false, 2));
        runtime.pointer_facts_changed(facts(position, true, 3));
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().as_slice(),
            &[CursorIcon::IBeam, CursorIcon::IBeam],
            "native reentry invalidates the application cache"
        );
    });
}

#[test]
fn rejected_cursor_change_retries_despite_previous_successful_application() {
    on_main(|| {
        let (mut runtime, _, source) = fixture();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let output = calls.clone();
        let rejected_wait = Cell::new(false);
        runtime.bind_window_sink(std::rc::Rc::new(
            crate::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon) -> bool> =
                    Rc::new(move |icon| {
                        output.borrow_mut().push(icon);
                        icon != CursorIcon::Wait || rejected_wait.replace(true)
                    });
                std::rc::Rc::new(move |event| match event {
                    crate::test_support::WindowSinkEvent::CursorIcon(value) => callback(value),
                    _ => true,
                })
            }),
        ));
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        source.set(CursorIcon::Wait);
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().as_slice(),
            &[CursorIcon::IBeam, CursorIcon::Wait]
        );
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().as_slice(),
            &[CursorIcon::IBeam, CursorIcon::Wait, CursorIcon::Wait]
        );
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().len(), 3);
    });
}

struct GestureLeaf {
    active: Rc<Cell<bool>>,
    cancellations: Rc<Cell<usize>>,
    releases: Rc<Cell<usize>>,
}
impl Renderable for GestureLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GestureLeaf {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn handle(
        &self,
        ctx: &mut crate::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> crate::EventResult {
        match event {
            UiEvent::MouseDown {
                button: openapp_platform::MouseButton::Left,
                ..
            } => {
                self.active.set(true);
                ctx.hold_cursor_until_release(CursorIcon::EwResize);
                crate::EventResult::Handled
            }
            UiEvent::MouseUp {
                button: openapp_platform::MouseButton::Left,
                ..
            } => {
                self.active.set(false);
                self.releases.set(self.releases.get() + 1);
                crate::EventResult::Handled
            }
            _ => crate::EventResult::Ignored,
        }
    }
    fn cancel_pointer_gesture(&self) {
        self.active.set(false);
        self.cancellations.set(self.cancellations.get() + 1);
    }
}

#[test]
fn unknown_matching_release_cancels_accepted_gesture_exactly_once() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let active = Rc::new(Cell::new(false));
        let cancellations = Rc::new(Cell::new(0));
        let releases = Rc::new(Cell::new(0));
        let (root, _) = runtime.arena_mut().insert_dyn(Box::new(GestureLeaf {
            active: active.clone(),
            cancellations: cancellations.clone(),
            releases: releases.clone(),
        }));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        let calls = sink(&mut runtime);
        let position = Point::new(10.0, 10.0);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: position,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: position,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert!(active.get(), "real dispatched press starts the gesture");
        assert_eq!(runtime.mouse_down_target.get(), Some(root));
        assert_eq!(
            runtime.pointer.hold.get().map(|hold| hold.owner),
            Some(root)
        );
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::EwResize));

        runtime.pointer_released_without_position(openapp_platform::MouseButton::Right);
        assert!(
            active.get(),
            "nonmatching release cannot cancel the held left gesture"
        );
        assert_eq!(cancellations.get(), 0);
        assert_eq!(runtime.mouse_down_target.get(), Some(root));
        assert_eq!(
            runtime.pointer.hold.get().map(|hold| hold.owner),
            Some(root)
        );

        runtime.pointer_released_without_position(openapp_platform::MouseButton::Left);
        assert!(!active.get());
        assert_eq!(cancellations.get(), 1);
        assert_eq!(
            releases.get(),
            0,
            "unknown location must not invent a spatial MouseUp action"
        );
        assert!(runtime.mouse_down_target.get().is_none());
        assert!(runtime.pointer.hold.get().is_none());
        assert_eq!(
            runtime.arena().pseudo_state_bits(root) & super::pseudo::ACTIVE,
            0
        );
        runtime.pointer_released_without_position(openapp_platform::MouseButton::Left);
        runtime.reconcile_pointer();
        assert_eq!(cancellations.get(), 1, "duplicate release is idempotent");
        assert_eq!(releases.get(), 0);
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::Default));
    });
}

#[test]
fn unocclusion_resubscribes_after_changes_while_suspended() {
    on_main(|| {
        let (mut runtime, _, source) = fixture();
        let calls = sink(&mut runtime);
        runtime.pointer_facts_changed(facts(Some(Point::ZERO), true, 1));
        runtime.reconcile_pointer();
        runtime.set_occluded(true);
        source.set(CursorIcon::Wait);
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().as_slice(), &[CursorIcon::IBeam]);
        assert!(!runtime.pointer.observer.is_dirty());
        runtime.set_occluded(false);
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::Wait));
        source.set(CursorIcon::Pointer);
        runtime.reconcile_pointer();
        assert_eq!(calls.borrow().last(), Some(&CursorIcon::Pointer));
    });
}

#[test]
fn runtime_observer_outlives_temporary_construction_scope() {
    on_main(|| {
        let temporary = openapp_signals::SignalScope::new();
        let (mut runtime, _, source) = temporary.run(fixture);
        drop(temporary);
        let calls = sink(&mut runtime);
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        source.set(CursorIcon::Wait);
        runtime.reconcile_pointer();
        assert_eq!(
            calls.borrow().as_slice(),
            &[CursorIcon::IBeam, CursorIcon::Wait]
        );
        assert_eq!(
            openapp_signals::ReadObserver::source_subscriber_count_for_test(&source),
            1
        );
    });
}

#[test]
fn repeated_root_replacement_retires_old_dependencies_with_pending_writes() {
    on_main(|| {
        let (mut runtime, _, mut source) = fixture();
        let calls = sink(&mut runtime);
        runtime.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        runtime.reconcile_pointer();
        let observer_count = openapp_signals::ReadObserver::live_count_for_test();
        for cycle in 0..24 {
            source.set(CursorIcon::Wait);
            assert!(runtime.pointer.observer.is_dirty());
            let next = runtime.scope_run(|| Signal::new(CursorIcon::Pointer));
            let (root, _) = runtime.arena_mut().insert_dyn(Box::new(CursorLeaf {
                props: StyleProps::default().with_cursor(next.clone()),
            }));
            runtime.set_root(root);
            runtime.drain_drop_queue_for_test_support();
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });
            runtime.reconcile_pointer();
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "replacement {cycle}"
            );
            assert_eq!(
                openapp_signals::ReadObserver::source_subscriber_count_for_test(&source),
                0
            );
            assert_eq!(
                openapp_signals::ReadObserver::source_subscriber_count_for_test(&next),
                1
            );
            assert_eq!(
                openapp_signals::ReadObserver::live_count_for_test(),
                observer_count
            );
            let count = calls.borrow().len();
            source.set(CursorIcon::Crosshair);
            assert!(
                !runtime.pointer.observer.is_dirty(),
                "retired root cannot invalidate the window observer"
            );
            runtime.reconcile_pointer();
            assert_eq!(calls.borrow().len(), count);
            source = next;
        }
    });
}

#[test]
fn repeated_window_close_releases_observers_and_sinks_preserving_live_window() {
    on_main(|| {
        let observer_baseline = openapp_signals::ReadObserver::live_count_for_test();
        let other_id = WindowId::from_raw(std::num::NonZeroU64::new(0x5602).unwrap());
        let (mut other, _, live_source) = fixture_window(other_id);
        let live_calls = sink(&mut other);
        other.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
        other.reconcile_pointer();
        for _ in 0..24 {
            let (mut closing, _, retired_source) = fixture();
            let callback_owner = Rc::new(Cell::new(0));
            let weak_callback_owner = Rc::downgrade(&callback_owner);
            closing.bind_window_sink(std::rc::Rc::new(
                crate::test_support::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon) -> bool> =
                        Rc::new(move |_| {
                            callback_owner.set(callback_owner.get() + 1);
                            true
                        });
                    std::rc::Rc::new(move |event| match event {
                        crate::test_support::WindowSinkEvent::CursorIcon(value) => callback(value),
                        _ => true,
                    })
                }),
            ));
            closing.pointer_facts_changed(facts(Some(Point::new(10.0, 10.0)), true, 1));
            closing.reconcile_pointer();
            retired_source.set(CursorIcon::Wait);
            live_source.set(CursorIcon::Crosshair);
            assert!(closing.pointer.observer.is_dirty());
            assert!(other.pointer.observer.is_dirty());
            drop(closing);
            assert!(
                weak_callback_owner.upgrade().is_none(),
                "closed runtime releases native callback capture"
            );
            assert_eq!(
                openapp_signals::ReadObserver::live_count_for_test(),
                observer_baseline + 1
            );
            assert_eq!(
                openapp_signals::ReadObserver::source_subscriber_count_for_test(&retired_source),
                0
            );
            assert_eq!(
                openapp_signals::ReadObserver::source_subscriber_count_for_test(&live_source),
                1
            );
            assert!(
                other.pointer.observer.is_dirty(),
                "closing another window cannot acknowledge surviving work"
            );
            other.reconcile_pointer();
            assert_eq!(live_calls.borrow().last(), Some(&CursorIcon::Crosshair));
            retired_source.set(CursorIcon::Pointer);
            assert!(!other.pointer.observer.is_dirty());
        }
        drop(other);
        assert_eq!(
            openapp_signals::ReadObserver::live_count_for_test(),
            observer_baseline
        );
        assert_eq!(
            openapp_signals::ReadObserver::source_subscriber_count_for_test(&live_source),
            0
        );
    });
}

#[test]
fn native_drag_authority_holds_cursor_outside_without_sibling_overwrite() {
    on_main(|| {
        use openapp_platform::MouseButton;
        let mut a = Runtime::new(WindowId::MAIN);
        let active = Rc::new(Cell::new(false));
        let (root, _) = a.arena_mut().insert_dyn(Box::new(GestureLeaf {
            active: active.clone(),
            cancellations: Rc::new(Cell::new(0)),
            releases: Rc::new(Cell::new(0)),
        }));
        a.set_root(root);
        a.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        let calls_a = sink(&mut a);
        a.pointer_facts_changed(
            (facts(Some(Point::new(10.0, 10.0)), true, 1)).with_gesture_authority(true),
        );
        a.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(calls_a.borrow().last(), Some(&CursorIcon::EwResize));
        let mut b = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(42).unwrap()));
        let (root_b, _) = b.arena_mut().insert_dyn(Box::new(CursorLeaf {
            props: StyleProps::default().with_cursor(CursorIcon::IBeam),
        }));
        b.set_root(root_b);
        b.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        let calls_b = sink(&mut b);
        a.pointer_facts_changed(
            PointerFacts::default()
                .with_position(Some(Point::new(250.0, 20.0)))
                .with_authority(true)
                .with_gesture_authority(true)
                .with_generation(2),
        );
        b.pointer_facts_changed(facts(Some(Point::new(20.0, 20.0)), false, 2));
        a.dispatch_event(&UiEvent::MouseLeave);
        a.reconcile_pointer();
        b.reconcile_pointer();
        assert!(active.get());
        assert_eq!(calls_a.borrow().last(), Some(&CursorIcon::EwResize));
        assert!(
            calls_b.borrow().is_empty(),
            "sibling cannot overwrite a native drag owner's cursor"
        );
        assert!(
            a.hovered_widget.get().is_none(),
            "capture does not fabricate physical hover outside"
        );
        a.pointer_released_without_position(MouseButton::Left);
        a.pointer_facts_changed(facts(None, false, 3));
        b.pointer_facts_changed(facts(Some(Point::new(20.0, 20.0)), true, 3));
        a.reconcile_pointer();
        b.reconcile_pointer();
        assert!(!active.get());
        assert_eq!(calls_b.borrow().last(), Some(&CursorIcon::IBeam));
    });
}

#[test]
fn closing_runtime_cancels_live_gesture_without_release_action() {
    on_main(|| {
        use openapp_platform::MouseButton;
        let mut runtime = Runtime::new(WindowId::MAIN);
        let active = Rc::new(Cell::new(false));
        let cancelled = Rc::new(Cell::new(0));
        let released = Rc::new(Cell::new(0));
        let (root, _) = runtime.arena_mut().insert_dyn(Box::new(GestureLeaf {
            active: active.clone(),
            cancellations: cancelled.clone(),
            releases: released.clone(),
        }));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert!(active.get());
        drop(runtime);
        assert!(!active.get());
        assert_eq!(cancelled.get(), 1);
        assert_eq!(released.get(), 0);
    });
}

struct ReactiveHeldCursor {
    props: StyleProps,
    source: Signal<CursorIcon>,
}
impl Renderable for ReactiveHeldCursor {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ReactiveHeldCursor {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn pointer_gesture_cursor(&self) -> Option<CursorIcon> {
        Some(self.source.get())
    }
    fn handle(
        &self,
        ctx: &mut crate::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> crate::EventResult {
        match event {
            UiEvent::MouseDown {
                button: openapp_platform::MouseButton::Left,
                ..
            } => {
                ctx.hold_cursor_until_release(CursorIcon::Move);
                crate::EventResult::Handled
            }
            UiEvent::MouseUp {
                button: openapp_platform::MouseButton::Left,
                ..
            } => crate::EventResult::Handled,
            _ => crate::EventResult::Ignored,
        }
    }
}
#[test]
fn held_owner_cursor_reacts_without_input_and_explicit_declarations_keep_precedence() {
    on_main(|| {
        for explicit in [false, true] {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let source = runtime.scope_run(|| Signal::new(CursorIcon::Move));
            let widget = ReactiveHeldCursor {
                source: source.clone(),
                props: {
                    let mut props = StyleProps::default();
                    props.cursor = explicit.then(|| CursorIcon::Crosshair.into());
                    props
                },
            };
            let (root, _) = runtime.arena_mut().insert_dyn(Box::new(widget));
            runtime.set_root(root);
            runtime.layout(Size {
                width: 200.,
                height: 100.,
            });
            let calls = sink(&mut runtime);
            let pos = Point::new(10., 10.);
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    modifiers: Modifiers::NONE,
                    button: openapp_platform::MouseButton::Left,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(runtime.pointer.hold.get().map(|h| h.owner), Some(root));
            source.set(CursorIcon::Copy);
            SignalRuntime::flush();
            runtime.reconcile_pointer();
            assert_eq!(
                calls.borrow().last(),
                Some(&if explicit {
                    CursorIcon::Crosshair
                } else {
                    CursorIcon::Copy
                })
            );
            source.set(CursorIcon::Move);
            SignalRuntime::flush();
            runtime.reconcile_pointer();
            assert_eq!(
                calls.borrow().last(),
                Some(&if explicit {
                    CursorIcon::Crosshair
                } else {
                    CursorIcon::Move
                })
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    modifiers: Modifiers::NONE,
                    button: openapp_platform::MouseButton::Left,
                }
                .build(),
            );
            assert!(runtime.pointer.hold.get().is_none());
        }
    });
}

struct G296CancelLeaf {
    inner: GestureLeaf,
    request_on_escape: bool,
}
impl Renderable for G296CancelLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for G296CancelLeaf {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        ctx: &mut crate::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> crate::EventResult {
        match event {
            UiEvent::KeyDown { key, .. }
                if self.request_on_escape
                    && (key == &openapp_platform::Key::Escape
                        || key == &openapp_platform::Key::Character("cancel".into())) =>
            {
                ctx.cancel_pointer_gesture();
                ctx.cancel_pointer_gesture();
                crate::EventResult::Handled
            }
            UiEvent::MouseUp { .. } if !self.inner.active.get() => crate::EventResult::Ignored,
            _ => self.inner.handle(ctx, event),
        }
    }
    fn cancel_pointer_gesture(&self) {
        self.inner.cancel_pointer_gesture();
    }
}
#[test]
fn g296_owner_dispatch_cancel_ends_hold_cursor_and_active_press_without_release() {
    on_main(|| {
        for key in [
            openapp_platform::Key::Escape,
            openapp_platform::Key::Character("cancel".into()),
        ] {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let active = Rc::new(Cell::new(false));
            let cancels = Rc::new(Cell::new(0));
            let releases = Rc::new(Cell::new(0));
            let (root, _) = runtime.arena_mut().insert_dyn(Box::new(G296CancelLeaf {
                inner: GestureLeaf {
                    active: active.clone(),
                    cancellations: cancels.clone(),
                    releases: releases.clone(),
                },
                request_on_escape: true,
            }));
            runtime.set_root(root);
            runtime.layout(Size {
                width: 200.,
                height: 100.,
            });
            let calls = sink(&mut runtime);
            let point = Point::new(10., 10.);
            runtime.pointer_facts_changed(facts(Some(point), true, 1));
            runtime.reconcile_pointer();
            let down = openapp_platform::input_recipe::MouseDown::new(point).build();
            let up = openapp_platform::input_recipe::MouseUp::new(point).build();
            runtime.dispatch_event(&down);
            assert!(active.get());
            assert_eq!(runtime.pointer.hold.get().unwrap().owner, root);
            assert_eq!(runtime.mouse_down_target.get(), Some(root));
            assert_eq!(calls.borrow().last(), Some(&CursorIcon::EwResize));
            // A request from another recipient cannot terminate this owner.
            let (other, _) = runtime.arena_mut().insert_dyn(Box::new(CursorLeaf {
                props: StyleProps::default(),
            }));
            runtime.complete_dispatch(
                crate::DispatchEffects {
                    pointer_gesture_cancel: Some(other),
                    ..Default::default()
                },
                super::DispatchCompletion::Explicit,
            );
            assert!(active.get());
            assert_eq!(cancels.get(), 0);
            assert_eq!(runtime.pointer.hold.get().unwrap().owner, root);
            let cancel = openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build();
            runtime.dispatch_event(&cancel);
            assert!(!active.get());
            assert_eq!(cancels.get(), 1);
            assert_eq!(releases.get(), 0);
            assert!(runtime.pointer.hold.get().is_none());
            assert!(runtime.mouse_down_target.get().is_none());
            assert_eq!(
                runtime.arena.borrow().pseudo_state_bits(root) & crate::arena::pseudo::ACTIVE,
                0
            );
            assert_eq!(calls.borrow().last(), Some(&CursorIcon::Default));
            assert_eq!(
                runtime.focus.focused().map(|handle| handle.id()),
                Some(root)
            );
            runtime.dispatch_event(&cancel);
            runtime.dispatch_event(&up);
            assert_eq!(cancels.get(), 1);
            assert_eq!(releases.get(), 0);
            runtime.dispatch_event(&down);
            assert!(active.get());
            runtime.dispatch_event(&up);
            assert!(!active.get());
            assert_eq!(releases.get(), 1);
            assert_eq!(cancels.get(), 1);
        }
    });
}
#[test]
fn g296_escape_without_owner_request_keeps_existing_pointer_policy() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let active = Rc::new(Cell::new(false));
        let cancels = Rc::new(Cell::new(0));
        let releases = Rc::new(Cell::new(0));
        let (root, _) = runtime.arena_mut().insert_dyn(Box::new(G296CancelLeaf {
            inner: GestureLeaf {
                active: active.clone(),
                cancellations: cancels.clone(),
                releases: releases.clone(),
            },
            request_on_escape: false,
        }));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 200.,
            height: 100.,
        });
        let point = Point::new(10., 10.);
        runtime.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(point).build());
        runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        assert!(active.get());
        assert!(runtime.pointer.hold.get().is_some());
        assert_eq!(cancels.get(), 0);
        runtime.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        assert_eq!(releases.get(), 1);
        assert_eq!(cancels.get(), 0);
    });
}
