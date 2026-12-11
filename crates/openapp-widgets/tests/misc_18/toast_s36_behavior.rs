//! WIDGETS.md §36 v0.1 completion — behavioral witnesses for the newly
//! wired Toast surface:
//!
//! - action button fires the stored `on_click` THEN dismisses (§36
//!   "Action button fires `on_action` then dismisses the toast");
//! - Esc dismisses the most recent toast (§36 "Esc dismisses the most
//!   recent");
//! - the per-toast bound `visible` Signal falls on every dismissal path (owner
//!   ruling #1: no `on_dismiss`), observed borrow-free at the flush (re-entrant
//!   pushes from the observer are legal);
//! - `ToastPosition` generalizes the anchor (slide endpoints per
//!   position + top-anchor slot stacking observable through the hover
//!   hit-test);
//! - `Toast::message` / `Toast::severity` builder surface;
//! - `ToastQueue::for_window` + `Toast::show_in` per-window dispatch
//!   (registry hit + thread-local fallback).
//!
//! The companion SPEC-RED source-presence guards live in
//! `spec_red_widgets-catalog-overlays-data_{2,3,6,7}.rs`; these tests
//! pin the BEHAVIOR those guards can only assert the existence of.

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::{count_falling_edges, count_falling_edges_with, on_main};
use openapp_signals::{Signal, SignalRuntime};

use crate::toast_fixture::ToastFixture;
use openapp_geo::{Point, Size};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::EventResult;

use openapp_widgets::{Severity, Toast, ToastPosition, ToastQueue};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn window_id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

/// Boot a runtime + queue with the viewport captured and (optionally)
/// the slide-in animation advanced to rest so hit-test geometry matches
/// the resting rects.
fn queue_at_rest(position: ToastPosition, toasts: Vec<Toast>) -> ToastFixture {
    set_reduce_motion_for_test(false);
    let q = ToastQueue::new().position(position);
    q.set_viewport_size(VIEWPORT);
    for toast in toasts {
        q.push_at(toast, Instant::now());
    }
    let mut mounted = ToastFixture::new(
        q,
        openapp_geo::Rect {
            origin: Point::ZERO,
            size: VIEWPORT,
        },
        &openapp_style::Theme::light(),
    );
    mounted.advance_animation(Duration::from_millis(300));
    mounted.frame(); // establish the resting input/AX baseline BEFORE each operation
    mounted
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-action-press-fires-on-click-then-dismisses
#[test]
fn s36_action_press_fires_on_click_then_dismisses() {
    on_main(|| {
        let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let log_click = log.clone();
        let log_dismiss = log.clone();
        // Owner ruling #1: the dismiss notification is the bound `visible`
        // Signal's falling edge (the queue writes `true` on slot entry, `false`
        // on dismissal); no `on_dismiss` closure.
        let visible = Signal::new(false);
        let toast = Toast::message("3 items deleted")
            .action("Undo")
            .visible(visible.clone());
        toast
            .action_activated()
            .listen(move |_| log_click.borrow_mut().push("on_click"));
        let mut q = queue_at_rest(ToastPosition::BottomTrailing, vec![toast]);
        SignalRuntime::flush(); // commit the slot-entry `visible := true`
        assert!(
            visible.peek(),
            "a toast in a visible slot has visible == true"
        );
        let edges = count_falling_edges_with(&visible, move || {
            log_dismiss.borrow_mut().push("visible_false")
        });

        // Resting rect: x ∈ [464, 784), y ∈ [528, 584). The action is a
        // measured part a gutter from the trailing edge ("Undo" + padding),
        // which x = 750 lies inside.
        let consumed = q.press(Point::new(750.0, 556.0));
        assert!(consumed, "a press in the action region must be consumed");
        assert_eq!(
            q.visible_count(),
            0,
            "the action press must dismiss the toast"
        );
        assert_eq!(edges.get(), 1, "exactly one dismissal edge"); // flushes
        assert_eq!(
            *log.borrow(),
            vec!["on_click", "visible_false"],
            "§36: the action fires `on_action` THEN the dismissal \
             (the bound `visible` falling edge) — observed order {:?}",
            log.borrow()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-pill-press-consumed-without-dismiss
#[test]
fn s36_pill_press_consumed_without_dismiss_and_outside_flows() {
    on_main(|| {
        let toast = Toast::message("saved").action("Undo");
        let mut q = queue_at_rest(ToastPosition::BottomTrailing, vec![toast]);

        // Inside the pill but LEFT of the action region (x < 704):
        // consumed (toasts paint on top of the widget tree) but NOT
        // dismissed and the action does not fire.
        let consumed = q.press(Point::new(500.0, 556.0));
        assert!(consumed, "an in-pill press must not fall through");
        assert_eq!(q.visible_count(), 1, "an in-pill press must not dismiss");

        // Outside every toast rect: not consumed (flows to widgets).
        let consumed = q.press(Point::new(100.0, 100.0));
        assert!(!consumed, "a press outside the toasts must flow onward");
        assert_eq!(q.visible_count(), 1);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-escape-dismisses-most-recent
#[test]
fn s36_escape_dismisses_most_recent_via_overlay_key_path() {
    on_main(|| {
        let mut q = queue_at_rest(
            ToastPosition::BottomTrailing,
            vec![Toast::message("older"), Toast::message("newer")],
        );
        assert_eq!(q.visible_count(), 2);

        // Route through the Overlay seam the runtime dispatches to.
        // A non-Escape key flows onward.
        assert!(!q.key(Key::Enter, Modifiers::NONE, false));
        // A MODIFIED Escape (Cmd+Esc) belongs to other consumers.
        assert!(!q.key(Key::Escape, Modifiers::CMD, false));
        // An auto-REPEAT Escape must not machine-gun the stack.
        assert!(!q.key(Key::Escape, Modifiers::NONE, true));
        assert_eq!(q.visible_count(), 2);
        // Escape dismisses the MOST RECENT (last-pushed) toast.
        assert!(q.key(Key::Escape, Modifiers::NONE, false));
        assert_eq!(q.visible_count(), 1);
        assert_eq!(
            q.message_at(0).as_deref(),
            Some("older"),
            "Esc must dismiss the most recent toast (\"newer\"), \
             leaving the older one visible"
        );
        // Second Escape clears the remaining toast; a third finds the
        // queue empty and must NOT consume the key.
        assert!(q.key(Key::Escape, Modifiers::NONE, false));
        assert_eq!(q.visible_count(), 0);
        assert!(
            !q.key(Key::Escape, Modifiers::NONE, false),
            "with no visible toast the Escape must flow onward"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-runtime-dispatch-routes-esc-and-press-to-installed-overlay
#[test]
fn s36_runtime_dispatch_event_routes_esc_and_press_to_toast_overlay() {
    on_main(|| {
        let fired: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
        let fired_click = fired.clone();
        let undoable = Toast::message("undoable").action("Undo");
        undoable
            .action_activated()
            .listen(move |_| *fired_click.borrow_mut() += 1);
        let mut q = queue_at_rest(ToastPosition::BottomTrailing, vec![undoable]);
        // Install the queue as a runtime overlay — the seam production
        // apps use (`WidgetApp::with_overlay`).

        // A press in the action region of the resting toast
        // (x ∈ [704, 784), y ∈ [528, 584)) must be consumed by the
        // overlay routing arm and fire-then-dismiss.
        let press = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(750.0, 556.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        assert_eq!(q.dispatch(&press), EventResult::Handled);
        SignalRuntime::flush();
        assert_eq!(*fired.borrow(), 1, "the action event must fire");
        assert_eq!(q.visible_count(), 0, "the action press must dismiss");

        // Esc with a visible toast: consumed + dismisses.
        q.runtime()
            .scope_run(|| q.push_at(Toast::message("esc me"), Instant::now()));
        let esc = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build();
        assert_eq!(q.dispatch(&esc), EventResult::Handled);
        assert_eq!(q.visible_count(), 0, "Esc must dismiss the toast");
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-visible-falls-on-auto-expire
#[test]
fn s36_visible_falls_on_auto_expire_and_programmatic_dismiss() {
    on_main(|| {
        // Owner ruling #1: one bound `visible` Signal per toast; the dismiss
        // notification is its falling edge (no `on_dismiss` closure).
        let vis_expire = Signal::new(false);
        let vis_prog = Signal::new(false);
        let t0 = Instant::now();
        let q = queue_at_rest(
            ToastPosition::BottomTrailing,
            vec![
                Toast::message("expires")
                    .duration(Duration::from_millis(100))
                    .visible(vis_expire.clone()),
                Toast::message("dismissed").visible(vis_prog.clone()),
            ],
        );
        SignalRuntime::flush(); // commit both slot-entry `visible := true` writes
        assert!(
            vis_expire.peek() && vis_prog.peek(),
            "both toasts occupy visible slots"
        );
        let fired_expire = count_falling_edges(&vis_expire);
        let fired_prog = count_falling_edges(&vis_prog);
        // Auto-expire path: tick past the 100ms duration.
        q.tick_at(t0 + Duration::from_millis(250));
        assert_eq!(q.visible_count(), 1, "the 100ms toast must auto-expire");
        assert_eq!(fired_expire.get(), 1, "auto-expire must drop `visible`");
        assert_eq!(fired_prog.get(), 0, "the other toast is untouched");
        // Programmatic path.
        q.dismiss(0);
        assert_eq!(q.visible_count(), 0);
        assert_eq!(
            fired_prog.get(),
            1,
            "programmatic dismiss must drop `visible`"
        );
        assert_eq!(fired_expire.get(), 1, "no second edge on the expired toast");
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=mechanism-witness; mechanism=s36-visible-edge-reentrant-push-borrow-free
#[test]
fn s36_visible_edge_observer_may_push_reentrantly() {
    on_main(|| {
        let q = queue_at_rest(ToastPosition::BottomTrailing, Vec::new());
        let q_for_handler = q.clone();
        let t0 = Instant::now();
        let visible = Signal::new(false);
        q.runtime().scope_run(|| {
            q.push_at(
                Toast::message("first")
                    .duration(Duration::from_millis(50))
                    .visible(visible.clone()),
                t0,
            );
        });
        SignalRuntime::flush(); // commit the slot-entry `visible := true`
                                // Owner ruling #1: the falling-edge observer pushes the replacement.
        let edges = count_falling_edges_with(&visible, move || {
            // The observer runs at the flush, with the queue's internal
            // borrow long released — pushing here is re-entrancy-safe.
            q_for_handler.push_at(Toast::message("replacement"), Instant::now());
        });
        q.tick_at(t0 + Duration::from_millis(100));
        assert_eq!(edges.get(), 1, "the expiry is one falling edge");
        assert_eq!(
            q.message_at(0).as_deref(),
            Some("replacement"),
            "the falling-edge observer's re-entrant push must land"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-position-slide-endpoints-per-anchor
#[test]
fn s36_position_slide_endpoints_honor_the_anchor() {
    on_main(|| {
        // Trailing (default): left-edge X from off-screen-right to
        // vw - width - margin. Numerically the pre-§36 behavior.
        let q = queue_at_rest(ToastPosition::BottomTrailing, vec![Toast::message("t")]);
        assert_eq!(q.slide_in_endpoints(0), Some((800.0, 464.0)));
        drop(q);

        // Leading: mirrored — off-screen-left to the margin.
        let q = queue_at_rest(ToastPosition::TopLeading, vec![Toast::message("l")]);
        assert_eq!(q.slide_in_endpoints(0), Some((-320.0, 16.0)));
        drop(q);

        // Center: vertical entry — offset-from-rest from
        // height + margin down to 0, and SLOT-AWARE (a stacked slot
        // rests farther from the anchor edge, so its off-screen start
        // offset grows by the slot pitch — 56 + 8 = 64px per slot —
        // keeping every entry genuinely off the anchor edge).
        let q = queue_at_rest(
            ToastPosition::BottomCenter,
            vec![Toast::message("c0"), Toast::message("c1")],
        );
        assert_eq!(q.slide_in_endpoints(0), Some((72.0, 0.0)));
        assert_eq!(q.slide_in_endpoints(1), Some((136.0, 0.0)));
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-top-leading-rest-rect-hover-hit-test
#[test]
fn s36_top_leading_resting_rect_drives_hover_pause() {
    on_main(|| {
        let mut q = queue_at_rest(ToastPosition::TopLeading, vec![Toast::message("top-left")]);
        // TopLeading resting rect: x ∈ [16, 336), y ∈ [16, 72).
        q.hover(Point::new(20.0, 20.0));
        assert!(
            q.is_paused(0),
            "hovering the TOP-LEADING resting rect must pause the \
             dismiss timer (the hit-test honors the anchor)"
        );
        // The pre-§36 hardcoded bottom-right rect must NOT hit.
        q.hover(Point::new(624.0, 556.0));
        assert!(
            !q.is_paused(0),
            "the old bottom-right rect must no longer hit a \
             top-leading toast"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=s36-message-severity-builder-surface
#[test]
fn s36_message_constructor_and_severity_builder() {
    on_main(|| {
        let q = ToastQueue::new();
        q.push(Toast::message("hello"));
        assert_eq!(
            q.severity_at(0),
            Some(Severity::Info),
            "Toast::message defaults to Info"
        );
        q.push(Toast::message("Connection lost").severity(Severity::Error));
        assert_eq!(
            q.severity_at(1),
            Some(Severity::Error),
            "severity() overrides the default"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-show-in-per-window-registry-dispatch
#[test]
fn s36_show_in_dispatches_to_the_registered_window_queue() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        let win_a = empty_window_handle_for_test_support(window_id(100));
        let win_b = empty_window_handle_for_test_support(window_id(101));
        let qa = ToastQueue::for_window(&win_a);
        let qb = ToastQueue::for_window(&win_b);

        Toast::message("for A").show_in(&win_a);
        assert_eq!(
            qa.visible_count(),
            1,
            "show_in must target window A's queue"
        );
        assert_eq!(qb.visible_count(), 0, "window B's queue must stay empty");

        // Fallback: a window with no registered queue falls back to
        // the thread-local current-window default.
        let tls = ToastQueue::new();
        openapp_widgets::install_thread_local_queue(tls.clone());
        let win_c = empty_window_handle_for_test_support(window_id(102));
        Toast::message("for C").show_in(&win_c);
        assert_eq!(
            tls.visible_count(),
            1,
            "an unregistered window falls back to the thread-local queue"
        );
        assert_eq!(qa.visible_count(), 1);
        assert_eq!(qb.visible_count(), 0);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=ship-gate; mechanism=s36-show-resolves-the-focused-windows-queue-before-the-tls-default
#[test]
fn s36_show_routes_to_the_focused_windows_queue() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        openapp_platform::window::set_focused_window_for_test_support(None);

        let win_a = empty_window_handle_for_test_support(window_id(300));
        let win_b = empty_window_handle_for_test_support(window_id(301));
        let qa = ToastQueue::for_window(&win_a);
        let qb = ToastQueue::for_window(&win_b);
        let tls = ToastQueue::new();
        openapp_widgets::install_thread_local_queue(tls.clone());

        // Focused window A: show() must land in A's queue — the §36
        // "current window" — not the thread-local default.
        openapp_platform::window::set_focused_window_for_test_support(Some(win_a.id()));
        Toast::message("for the focused window").show().unwrap();
        assert_eq!(qa.visible_count(), 1, "focused window A's queue wins");
        assert_eq!(qb.visible_count(), 0);
        assert_eq!(tls.visible_count(), 0, "TLS must not receive");

        // Focused window with NO registered queue: fall back to TLS.
        let win_c = empty_window_handle_for_test_support(window_id(302));
        openapp_platform::window::set_focused_window_for_test_support(Some(win_c.id()));
        Toast::message("unregistered focus").show().unwrap();
        assert_eq!(tls.visible_count(), 1, "unregistered focus → TLS");

        // No focused window (app deactivated): TLS again.
        openapp_platform::window::set_focused_window_for_test_support(None);
        Toast::message("no focus").show().unwrap();
        assert_eq!(tls.visible_count(), 2, "no focus → TLS");
        assert_eq!(qa.visible_count(), 1);
        assert_eq!(qb.visible_count(), 0);

        // show_in for an UNREGISTERED window must fall back to TLS only
        // — never to the FOCUSED window's queue (window-targeted
        // dispatch must not be rerouted by focus).
        openapp_platform::window::set_focused_window_for_test_support(Some(win_a.id()));
        Toast::message("targeted at unregistered C").show_in(&win_c);
        assert_eq!(
            tls.visible_count(),
            3,
            "show_in's fallback is the thread-local default"
        );
        assert_eq!(
            qa.visible_count(),
            1,
            "a window-TARGETED toast must never land in the focused \
             window's queue"
        );

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        openapp_platform::window::set_focused_window_for_test_support(None);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=mechanism-witness; mechanism=window-close-evicts-toast-registry-entry
#[test]
fn window_close_evicts_the_registered_toast_queue() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        let win = empty_window_handle_for_test_support(window_id(200));
        let q = ToastQueue::for_window(&win);
        Toast::message("before close").show_in(&win);
        assert_eq!(q.visible_count(), 1, "registered queue receives show_in");

        // The platform tears the window down — the SAME observer
        // fan-out `OpenAppHandler::teardown_window` runs on both the
        // OS close and the programmatic close drain.
        openapp_platform::window::notify_window_close_observers_for_test_support(win.id());

        // The registration is evicted: a later show_in for that id
        // falls back to the thread-local current-window default instead
        // of feeding a queue nothing will ever paint or tick again.
        let tls = ToastQueue::new();
        openapp_widgets::install_thread_local_queue(tls.clone());
        Toast::message("after close").show_in(&win);
        assert_eq!(
            q.visible_count(),
            1,
            "the closed window's queue must NOT receive post-close toasts \
             (its registry entry was evicted on teardown)"
        );
        assert_eq!(
            tls.visible_count(),
            1,
            "post-close show_in falls back to the thread-local default"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=s36-toast-free-fn-dispatches-info-default
#[test]
fn s36_toast_free_function_dispatches_info_with_default_duration() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        let q = ToastQueue::new();
        openapp_widgets::install_thread_local_queue(q.clone());
        openapp_widgets::toast("Saved.");
        assert_eq!(q.visible_count(), 1);
        assert_eq!(q.message_at(0).as_deref(), Some("Saved."));
        assert_eq!(q.severity_at(0), Some(Severity::Info));
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=s36-install-consuming-builder-terminal
#[test]
fn s36_queue_install_is_the_consuming_builder_terminal() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
        let q = ToastQueue::new().position(ToastPosition::TopCenter);
        let handle = q.clone();
        q.install();
        openapp_widgets::toast("via install()");
        assert_eq!(
            handle.visible_count(),
            1,
            "install(self) must make the queue the thread-local default"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::thread_queue"])
                .expect("reset toast after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_widgets::toast::window_queues"])
                .expect("reset toast after teardown")
        };
    });
}
