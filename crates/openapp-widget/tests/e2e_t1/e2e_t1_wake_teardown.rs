//! **Card T1 — multi-window WAKE + TEARDOWN seam, driven in the platform's own
//! frame order.** Pins audit findings **A1-02** (cross-window peek-apply leaves
//! a window's arena dirty with no wake → the window stays stale until an
//! unrelated repaint) and **A1-01** (window close never scrubs the closed
//! owner's widget-subscription rows → an orphaned dirty signal pins
//! `has_pending()` → `Soon` busy-spin, and the rows leak per open/close). Also
//! closes the **A1-10** coverage gap: no prior test drove `draw(B)` →
//! `about_to_wait` with a signal write owed to A, nor the subscription state
//! after `on_window_close`.
//!
//! # The global invariant (auditor 1 — the wake ⇔ owing-window biconditional)
//!
//! [`crate::harness::audit_wake_biconditional`] runs after every scripted step:
//!   - `about_to_wait() == Idle`  ⇒  `!SignalRuntime::has_pending()` AND no live
//!     window's arena carries a dirty bit (nobody is owed a frame);
//!   - `about_to_wait() != Idle`  ⇒  at least one live window reports
//!     `window_needs_redraw == true` (no wake without an owing window).
//!
//! A1-02 breaks the first half (`Idle` while A's arena is dirty); A1-01 breaks
//! the second (`Soon` while NO window owes a redraw). Both are RED at
//! `bd20dafc7` and STAY RED — this branch is the gate the fix waves green.
//!
//! # Auditor 2 — teardown scrub
//!
//! After a window that subscribed a signal is closed, that signal's
//! widget-subscriber row count must return to what the still-live windows hold.
//! At HEAD the closed owner's rows leak, so the count never drops.

#![forbid(unsafe_code)]

use openapp_platform::{App, NextWake, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{Signal, SignalRuntime, WakeWindowScope};
use openapp_widget::{Widget, WidgetApp};

use crate::harness::{build_two_window, make_painter, on_main, reactive_body, scaled, VIEWPORT};

// ════════════════════════════════════════════════════════════════════════
//  Auditor 1 — the wake ⇔ owing-window biconditional (global invariant).
// ════════════════════════════════════════════════════════════════════════

/// Snapshot the biconditional. Returns `Ok(())` when it holds, `Err(msg)` with
/// the exact violation otherwise. `live` is every window still registered.
///
/// Order matters: arena-dirty and `has_pending` are read BEFORE
/// `about_to_wait` (which is `&mut` and drains async/hot-reload work but does
/// NOT run a per-window tick, so it cannot clean an arena); `window_needs_redraw`
/// is read after.
fn audit_wake_biconditional(app: &mut WidgetApp, live: &[WindowId]) -> Result<(), String> {
    let has_pending_before = SignalRuntime::has_pending();
    let mut dirty_windows: Vec<WindowId> = Vec::new();
    for w in live {
        let is_dirty = app
            .runtime_mut(*w)
            .map(|rt| rt.arena().has_dirty_widgets())
            .unwrap_or(false);
        if is_dirty {
            dirty_windows.push(*w);
        }
    }

    let wake = app.about_to_wait();

    let owing: Vec<WindowId> = live
        .iter()
        .copied()
        .filter(|w| app.window_needs_redraw(*w))
        .collect();

    eprintln!(
        "AUDIT wake={wake:?} has_pending={has_pending_before} dirty={dirty_windows:?} owing={owing:?}"
    );

    match wake {
        NextWake::Idle => {
            if has_pending_before {
                return Err(
                    "A1-01 BINDING: about_to_wait()==Idle but SignalRuntime::has_pending()==true \
                     — an orphaned dirty signal pins the pending channel while the wake decision \
                     parks the app at Idle (no flush, no drain: the signal is never serviced)."
                        .to_string(),
                );
            }
            if !dirty_windows.is_empty() {
                return Err(format!(
                    "A1-02 BINDING: about_to_wait()==Idle but live window(s) {dirty_windows:?} \
                     carry arena dirty bits. The cross-window peek-apply in WidgetApp::draw set a \
                     paint-dirty bit on another window's arena WITHOUT an owed-paint attribution \
                     (no mark_pending_paint_for), and owed_paint deliberately excludes \
                     arena.has_dirty_widgets(), so the owing window is never woken — it renders its \
                     stale copy until an unrelated repaint."
                ));
            }
        }
        other => {
            if owing.is_empty() {
                return Err(format!(
                    "A1-01 BINDING: about_to_wait()=={other:?} (a non-Idle wake schedules \
                     ControlFlow::Poll/WaitUntil) but NOT ONE live window reports \
                     window_needs_redraw==true. A wake with no owing window is a busy-spin: the \
                     platform polls, no window paints, nothing drains the pending channel. Root \
                     cause: a closed window's leaked widget-subscription rows keep has_pending() \
                     true for a signal no live widget subscribes."
                ));
            }
        }
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════
//  A1-02 — cross-window write serviced during window B's frame leaves A
//  stale: A's arena is dirty yet the wake decision is Idle.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn a1_02_cross_window_write_during_b_frame_leaves_a_unwoken() {
    on_main(|| {
        let sig: Signal<u32> = Signal::new(0);
        let tw = build_two_window(sig.clone());
        let (a, b) = (tw.a, tw.b);
        let mut app = tw.app;

        // Quiesce both windows.
        crate::harness::quiesce(&mut app, &[a, b]);

        // GREEN CONTROL: from a quiesced topology the biconditional holds.
        audit_wake_biconditional(&mut app, &[a, b])
            .expect("control: a quiesced 2-window topology must satisfy the wake biconditional");
        assert!(
            !app.runtime_mut(a).unwrap().arena().has_dirty_widgets(),
            "control: window A quiescent (no dirty bits) before the cross-window write"
        );

        // Fire the shared-signal write WHILE window B is the ambient dispatch
        // scope — exactly the condition when an event handler in B mutates a
        // model the app also renders in A.
        {
            let _scope = WakeWindowScope::enter(b.raw().get());
            sig.set(1);
        }

        // Now service window B's frame in the platform's order: clear_color(B)
        // (drains B's owed paint) then draw(B). w5-140: the pending queue is
        // keyed by owner, so B's frame takes only B's bucket; A's entry stays in
        // A's bucket for A's own frame.
        let _clear = app.clear_color(b);
        let mut p = make_painter();
        app.draw(b, &mut p, VIEWPORT);

        // A still owes the write: its bucket holds the entry.
        let a_owes = SignalRuntime::owner_has_pending_widget_dirty(a.raw().get());
        eprintln!("A1-02 post-draw(B): A owes its pending entry = {a_owes}");
        assert!(
            a_owes,
            "harness premise: after draw(B) window A's pending bucket must still hold the write \
             (A subscribes the same signal). If this is false the topology did not wire the \
             shared subscription and the A1-02 assertion below would be vacuous."
        );

        // RED at HEAD: the biconditional's Idle⇒clean half is violated — A is
        // dirty (owes a paint) but the wake decision is Idle and A is never
        // woken.
        audit_wake_biconditional(&mut app, &[a, b]).expect(
            "A1-02: window A owes a paint (arena dirty from the cross-window peek-apply) but \
             about_to_wait() returned Idle — A is never scheduled to repaint its stale copy",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  A1-01 — window close leaks the closed owner's subscription rows: an
//  orphaned dirty signal pins has_pending() (Soon spin with no owing window)
//  and the rows grow per open/close cycle.
// ════════════════════════════════════════════════════════════════════════

/// Build MAIN (reads `main_sig`) plus a per-window factory whose created
/// windows each subscribe `orphan_sig` and stash their leaf's `widget_id` into
/// `id_sink` — so a test can make owner-precise subscription-row assertions
/// after the window closes. `orphan_sig` is a signal NO live window subscribes
/// once its window is gone.
fn build_main_plus_orphan_factory(
    main_sig: Signal<u32>,
    orphan_sig: Signal<u32>,
    id_sink: crate::harness::IdSink,
) -> WidgetApp {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _d = openapp_platform::window::install_production_dispatcher_for_test_support();
    WidgetApp::new_once(move || WidgetApp::root(reactive_body(main_sig))).with_per_window_body(
        move |_id: WindowId| -> Box<dyn Widget> {
            Box::new(crate::harness::SubscribingLeaf::with_id_sink(
                orphan_sig.clone(),
                id_sink.clone(),
            ))
        },
    )
}

fn open_window(app: &mut WidgetApp, title: &str) -> WindowId {
    let handle = WindowHandle::open(WindowConfig::default().title(title)).expect("open");
    let pending = openapp_platform::window::drain_deferred_queue_for_test_support();
    for (id, config) in &pending {
        let h = openapp_platform::window::empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }
    let id = handle.id();
    let mut p = make_painter();
    app.draw(id, &mut p, VIEWPORT); // mount + subscribe the created window's leaf
    id
}

#[test]
fn a1_01_close_reopen_session_scrubs_rows_and_no_orphan_spin() {
    on_main(|| {
        let main_sig: Signal<u32> = Signal::new(0);
        let orphan_sig: Signal<u32> = Signal::new(0);
        let id_sink: crate::harness::IdSink = std::rc::Rc::new(std::cell::Cell::new(None));
        let mut app =
            build_main_plus_orphan_factory(main_sig.clone(), orphan_sig.clone(), id_sink.clone());
        let a = WindowId::MAIN;

        // Warmup MAIN.
        {
            let mut p = make_painter();
            app.draw(a, &mut p, VIEWPORT);
        }
        crate::harness::quiesce(&mut app, &[a]);
        audit_wake_biconditional(&mut app, &[a])
            .expect("control: MAIN-only quiesced topology satisfies the biconditional");

        // §7 --full = 50 cycles; scaled by the divisor.
        let cycles = scaled(50);
        let mut max_leak = 0usize;

        for c in 0..cycles {
            // Open a created window that subscribes orphan_sig; capture the
            // leaf's (owner, widget_id).
            let w = open_window(&mut app, "orphan-win");
            let owner = w.raw().get();
            let leaf_id = id_sink
                .get()
                .expect("harness premise: the created window's leaf painted and recorded its id");

            // GREEN CONTROL: the created window's owner-scoped subscription row
            // for orphan_sig exists while it is live.
            let subs_open = SignalRuntime::widget_subscription_count_for(Some(owner), leaf_id);
            assert!(
                subs_open >= 1,
                "harness premise (cycle {c}): the live created window must hold an owner-scoped                  (owner={owner}, widget={leaf_id:?}) subscription row for orphan_sig (got                  {subs_open}); without it the scrub assertion would be vacuous"
            );

            // Close it — the platform teardown path (Runtime drop).
            let closed = app.on_window_close(w);
            assert!(closed, "default on_window_close returns true (cycle {c})");

            // AUDITOR 2 (teardown scrub): the closed owner's orphan_sig
            // (owner, widget) row must be gone.
            let subs_after_close =
                SignalRuntime::widget_subscription_count_for(Some(owner), leaf_id);
            max_leak = max_leak.max(subs_after_close);
            eprintln!(
                "cycle {c}: closed owner={owner} widget={leaf_id:?} subscription rows after close = {subs_after_close}"
            );

            // AUDITOR 1: write the orphan signal now that no LIVE widget
            // subscribes it, then flush and check the wake biconditional. At
            // HEAD the leaked row keeps has_pending() true / forces a non-Idle
            // wake with no owing window (the busy-spin).
            {
                let _scope = WakeWindowScope::enter(a.raw().get());
                orphan_sig.set((c + 1) as u32);
            }
            SignalRuntime::flush(); // drain what CAN be drained
            audit_wake_biconditional(&mut app, &[a]).unwrap_or_else(|e| {
                panic!("cycle {c}: {e}");
            });

            assert_eq!(
                subs_after_close, 0,
                "A1-01 BINDING (cycle {c}): after on_window_close, the closed owner's owner-scoped                  subscription row for orphan_sig (owner={owner}, widget={leaf_id:?}) must be gone,                  but it is {subs_after_close} — the closed window's (owner, widget) subscription                  rows leaked. Runtime::drop deregisters only the three window facades; WidgetArena                  has no Drop and remove_widget_now never runs for a dropped window, so every                  widget_to_signals / widget_subscribers / SUBSCRIBER_OWNERS row for the dead owner                  survives."
            );
        }

        eprintln!(
            "max observed closed-owner subscription-row leak over {cycles} cycles = {max_leak}"
        );
        assert_eq!(
            max_leak, 0,
            "A1-01: subscription rows for closed windows must never survive teardown (max leak \
             {max_leak} over {cycles} open/close cycles)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  A1-01 (edge — the OTHER axis: `forget_owner` OWNER SCOPING). Two live
//  windows subscribe the SAME app-level signal. Live arenas mint
//  process-unique `WidgetId`s, so the two subscribing widgets never share an
//  id. Closing one window must scrub ONLY the closed owner's row and leave
//  the surviving window's row intact — the one-pass owner scrub keys on the
//  owner, so a live sibling window keeps its reactivity.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn a1_01_close_preserves_other_live_window_row() {
    on_main(|| {
        let sig: Signal<u32> = Signal::new(0);
        let sink_a: crate::harness::IdSink = std::rc::Rc::new(std::cell::Cell::new(None));
        let sink_b: crate::harness::IdSink = std::rc::Rc::new(std::cell::Cell::new(None));

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _d = openapp_platform::window::install_production_dispatcher_for_test_support();

        let (sig_main, sink_main) = (sig.clone(), sink_a.clone());
        let (sig_b, sink_bb) = (sig.clone(), sink_b.clone());
        let mut app = WidgetApp::new_once(move || {
            WidgetApp::root(crate::harness::SubscribingLeaf::with_id_sink(
                sig_main.clone(),
                sink_main.clone(),
            ))
        })
        .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
            Box::new(crate::harness::SubscribingLeaf::with_id_sink(
                sig_b.clone(),
                sink_bb.clone(),
            ))
        });

        let handle_b =
            WindowHandle::open(WindowConfig::default().title("collide-b")).expect("open B");
        let pending = openapp_platform::window::drain_deferred_queue_for_test_support();
        for (id, config) in &pending {
            let h = openapp_platform::window::empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let a = WindowId::MAIN;
        let b = handle_b.id();

        // Mount + subscribe both leaves under their own window owner scope.
        let mut p = make_painter();
        app.draw(a, &mut p, VIEWPORT);
        app.draw(b, &mut p, VIEWPORT);

        let a_id = sink_a.get().expect("MAIN leaf painted + recorded its id");
        let b_id = sink_b.get().expect("B leaf painted + recorded its id");
        assert_ne!(
            a_id.raw(),
            b_id.raw(),
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&sig),
            2,
            "premise: both windows hold a widget-subscriber row for the shared signal"
        );
        assert!(
            SignalRuntime::widget_subscription_count_for(Some(a.raw().get()), a_id) >= 1,
            "premise: MAIN's owner-scoped row exists"
        );

        // Close B. `forget_owner(B)` runs from Runtime::drop.
        assert!(app.on_window_close(b), "on_window_close(B) returns true");

        // B's row is gone; MAIN's row survives untouched.
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(b.raw().get()), b_id),
            0,
            "closed owner B's row must be scrubbed"
        );
        assert!(
            SignalRuntime::widget_subscription_count_for(Some(a.raw().get()), a_id) >= 1,
            "A1-01 OWNER SCOPING: closing B must NOT evict MAIN's row — the one-pass owner scrub \
             keys on the owner-qualified WidgetKey, so a live sibling window keeps its reactivity"
        );
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&sig),
            1,
            "the shared signal keeps exactly MAIN's surviving subscriber row after B closes"
        );

        // And a write to the shared signal still marks MAIN (reactivity intact).
        {
            let _scope = WakeWindowScope::enter(a.raw().get());
            sig.set(1);
        }
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(a.raw().get()),
            "MAIN still owes a frame for the shared signal after B closed — its row was preserved"
        );
    });
}
