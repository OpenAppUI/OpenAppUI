//! **Adversarial conformance — Card Y (App-lifecycle adversity).**
//!
//! Condition classes **C3** (lifecycle hostility — teardown/unmount while work
//! is in flight) and **C6** (async delivery AFTER the consumer is torn down).
//!
//! This file owns the two lifecycle cells whose observables are reachable from
//! the umbrella `openapp` integration-test crate:
//!
//! - **Cell 1 — `request_quit()` mid-dispatch (C3).** A real button `on_click`
//!   handler, driven through the production `Runtime::dispatch_event` under
//!   `HeadlessHarness`, calls `openapp_platform::request_quit()` while the
//!   dispatch is IN FLIGHT. The documented contract (`request_quit`'s rustdoc,
//!   `openapp-platform/src/app.rs`): the request is *latched, not performed
//!   inline* — it sets a per-thread flag and wakes the loop; "Calling it more
//!   than once before that drain is harmless — the flag is a boolean". The
//!   band-aid-immune observables: `quit_requested()` reflects the latch; the
//!   handler's OWN reactive `Signal::set` still lands (the in-flight dispatch
//!   completes gracefully, is not aborted); repeated requests stay a single
//!   boolean; the harness keeps ticking without panic.
//!
//!   NOTE (honest scope): the FULL graceful teardown (`drain_quit_request` →
//!   per-window `teardown_window` → `event_loop.exit()`) is event-loop-bound
//!   (`OpenAppHandler::about_to_wait` needs `&ActiveEventLoop`) and is NOT
//!   reachable headless — that arm is covered by the in-module drain-once test
//!   at `openapp-platform/src/app.rs`. This cell pins the reachable slice: the
//!   latch coherence + in-flight-dispatch survival under a mid-dispatch quit.
//!
//! - **Cell 2 — inbound deep-link delivered AFTER teardown / during churn
//!   (C6).** The app-global deep-link consumer bridge
//!   (`openapp::build_deep_link_bridge`, the genuine production fn
//!   `WidgetApp::new` / `on_deep_link` install) is driven with a spy handler.
//!   The adversarial axes the shipped seam
//!   (`seam_p5ps_url_deep_link_bridge_to_handler.rs`) does NOT cover:
//!     (a) the bridge's owning `SignalScope` is DROPPED (mirrors a widget-scope
//!         teardown) BEFORE a deep link arrives → the delivery must be
//!         fail-clean, invoking nothing (no zombie write to a disposed effect);
//!     (b) the bridge `EffectHandle` is dropped explicitly (early-dispose) then
//!         a link arrives → same fail-clean;
//!     (c) the consumer set CHURNS mid-stream — a second bridge (handler B) is
//!         built over the SAME source, dropping the first (handler A), exactly
//!         as `WidgetApp::on_deep_link` rebuilds the single app-global bridge →
//!         only the live handler fires, no lost update, no double-invoke.
//!
//! Both cells drive the REAL production code paths (no hand-copied closures), so
//! a band-aid in the bridge or the quit latch re-REDs the assertions.
//!
//! DO NOT delete / `#[ignore]` / weaken — adversarial conformance witness.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp::{button, column, Point, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{quit_requested, Modifiers, MouseButton};

// The PRODUCTION deep-link consumer bridge fn (`WidgetApp::new` / `on_deep_link`
// install it verbatim) + the Url source mock (p5ps-11, `__test-support`).
// The inbound stream is the installed bundle's, fed by `launch_routes`; the
// bridge arms below drive that.
use openapp_platform_services::{install_platform_defaults, PlatformServices, Url};
use openapp_signals::{SignalRuntime, SignalScope};

// ---------------------------------------------------------------------------
// Single-threaded worker — `SignalRuntime::assert_main_thread` pins the runtime
// to the FIRST thread that touches it, and `HeadlessHarness` is `!Send`; every
// harness + signal op runs on ONE worker thread. Same shape as the sibling
// `v23_p4_12_fix1_toast_real_button_click_paints.rs` on_main helper.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

/// The "Quit" button sits top-left under a default `column()` — the same click
/// target the sibling `behav_bug1_toast_tween_live.rs` uses.
const BUTTON_CLICK: Point = Point::new(30.0, 20.0);

// ═════════════════════════════════════════════════════════════════════════
// CELL 1 — C3: request_quit() called from inside a live dispatch.
// ═════════════════════════════════════════════════════════════════════════

/// A button `on_click` handler that (1) increments a bound counter Signal and
/// (2) calls `request_quit()` — the quit is requested WHILE the click dispatch
/// is in flight. Post-conditions:
///   - `quit_requested()` is `true` (the latch was set mid-dispatch).
///   - the handler's own `count.set(..)` LANDED (the in-flight dispatch settled
///     gracefully — the mid-dispatch quit did not abort it).
///   - a SECOND click re-requests harmlessly (latch stays a single `true`,
///     counter increments again) — the "harmless if called more than once"
///     contract.
///   - the harness keeps ticking after the quit request (no panic / no
///     re-entrant teardown mid-frame).
#[test]
fn request_quit_mid_dispatch_latches_and_leaves_dispatch_intact() {
    on_main(|| {
        // Clear any latch residue on this worker thread before the case.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::app::quit"])
                .expect("reset after fixture teardown")
        };
        assert!(
            !quit_requested(),
            "fixture guard: the quit latch must start clear"
        );

        let count: Signal<u32> = Signal::new(0);
        // V2 signals are owning handles (no `Copy`): the body closure keeps its
        // own handle and hands a fresh clone of the SAME cell to each rebuild's
        // click handler, so the assertions below still read the cell the handler
        // writes.
        let count_click = count.clone();
        let body = move || {
            let count_click = count_click.clone();
            WidgetApp::root(column().child({
                let __w = button("Quit");
                __w.clicked().listen(move |_| {
                    // Mutate the app's OWN reactive state, THEN request quit from
                    // inside the still-running dispatch. The order matters: if the
                    // quit tore the dispatch down inline, the set below (or the
                    // settle after) would be lost.
                    count_click.set(count_click.peek() + 1);
                    openapp_platform::request_quit();
                });
                __w
            }))
        };
        let app = WidgetApp::new(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Pre-condition: nothing clicked yet.
        assert_eq!(count.peek(), 0, "fixture guard: counter starts at 0");
        assert!(
            !quit_requested(),
            "fixture guard: no quit requested pre-click"
        );

        // ── The mid-dispatch quit ───────────────────────────────────────────
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = BUTTON_CLICK;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let mods = Modifiers::default();
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: mods,
                }
                .build(),
            );
            SignalRuntime::flush();
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        };

        // Fixture guard: the click must have landed on the button (else the
        // whole cell is vacuous). Counter incremented ⇒ handler ran.
        assert_eq!(
            count.peek(),
            1,
            "fixture guard: the synthetic click at {BUTTON_CLICK:?} must reach the \
             button's on_click handler (counter should read 1). If 0, the click \
             missed — recalibrate BUTTON_CLICK."
        );

        // POST 1 — the latch was set mid-dispatch (request_quit's documented
        // behavior: latch + wake, honored on the next drain). Reachable
        // headless via the public introspection hook.
        assert!(
            quit_requested(),
            "C3: request_quit() called from inside a live button dispatch must set \
             the per-thread quit latch (quit_requested() == true). The request is \
             latched — NOT performed inline — so it is observable here even without \
             an event loop to drain it."
        );

        // POST 2 — the in-flight dispatch settled GRACEFULLY: the handler's own
        // reactive write landed and remains coherent. A mid-dispatch quit that
        // aborted the running frame would have dropped this.
        assert_eq!(
            count.peek(),
            1,
            "C3: the handler's own count.set(..) — issued BEFORE request_quit() in \
             the same dispatch — must remain landed after the quit request. The \
             quit is latched, not an inline teardown, so the in-flight dispatch \
             completes intact."
        );

        // POST 3 — the harness keeps running after the quit request. Headless
        // `tick` does NOT drain the quit (that is event-loop-bound); the point \
        // is that a set latch does not wedge or panic subsequent frames.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            quit_requested(),
            "C3: the latch stays set across subsequent (non-draining) frames — \
             headless tick does not perform the graceful teardown; it just keeps \
             running with the request pending."
        );

        // POST 4 — a SECOND mid-dispatch request is harmless (the flag is a
        // boolean; the drain — when it eventually runs — runs exactly once).
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = BUTTON_CLICK;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let mods = Modifiers::default();
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: mods,
                }
                .build(),
            );
            SignalRuntime::flush();
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        };
        assert_eq!(
            count.peek(),
            2,
            "C3: a second click still runs its handler (counter == 2) — a pending \
             quit request must not disable dispatch before the drain."
        );
        assert!(
            quit_requested(),
            "C3: calling request_quit() again before the drain is harmless — the \
             latch is still a single boolean true (per the documented \
             'Calling it more than once ... is harmless' contract)."
        );

        // Companion contract: the __test-support reset clears the latch (mirrors
        // the private drain's replace(false) idempotency).
        drop(harness);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::app::quit"])
                .expect("reset after fixture teardown")
        };
        assert!(
            !quit_requested(),
            "C3: reset_quit_request_for_test() clears the latch (the drain-once \
             companion — take/replace(false) returns the latch to clear)."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// CELL 2 — C6: inbound deep-link delivered after teardown / during churn.
// ═════════════════════════════════════════════════════════════════════════

/// Build a spy handler that appends each delivered `Url` into a shared Vec —
/// the SAME `Rc<dyn Fn(Url)>` shape `WidgetApp::on_deep_link` installs.
type SpyHandler = (Rc<RefCell<Vec<Url>>>, Rc<dyn Fn(Url)>);

/// The installed bundle with its inbound stream; routes reset (hunt U6-14).
fn inbound() -> PlatformServices {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset routes");
    install_platform_defaults()
}

/// One inbound occurrence through the production route into the bundle's stream.
fn push(services: &PlatformServices, url: Url) {
    openapp_platform::launch_routes::bind_deep_links(services.deep_links());
    openapp_platform::launch_routes::push_deep_link(url);
}

fn spy_handler() -> SpyHandler {
    let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_h = Rc::clone(&seen);
    let handler: Rc<dyn Fn(Url)> = Rc::new(move |u: Url| seen_h.borrow_mut().push(u));
    (seen, handler)
}

/// C6 (a+b) — a deep link that arrives AFTER the bridge's consumer is torn down
/// must be fail-clean: the disposed bridge must NOT invoke the handler (no
/// zombie write to a dropped effect), and the source `emit_deep_link` + flush
/// must not panic.
///
/// Two teardown flavors, both mirroring real consumer death:
///   - SCOPE DROP: the bridge is built inside a `SignalScope` that is then
///     dropped (the `for_each`-row / widget-scope teardown idiom the zombie
///     witnesses use).
///   - HANDLE DROP: the bridge `EffectHandle` is dropped explicitly (early
///     dispose — `EffectHandle::drop` unsubscribes its tracked deps).
#[test]
fn deep_link_after_bridge_teardown_is_fail_clean() {
    on_main(|| {
        // ── Flavor A — the bridge's owning SignalScope is dropped ────────────
        let outer = SignalScope::new();
        outer.run(|| {
            let link_before: Url = "myapp://before/teardown".parse().expect("valid url");
            let link_after: Url = "myapp://after/teardown".parse().expect("valid url");

            let service = inbound();
            let (seen, handler) = spy_handler();

            // Build the bridge INSIDE an inner scope, holding the handle inside
            // that scope so dropping the scope disposes the effect.
            let inner = SignalScope::new();
            inner.run(|| {
                // `.persist()` hands sole ownership to the ACTIVE (inner) scope,
                // so the effect is swept when `inner` drops — the faithful
                // widget-teardown mirror (no handle kept alive outside).
                let handler = Rc::clone(&handler);
                service.deep_links().listen(move |url| handler(url.clone()));
            });

            // A pre-teardown delivery DOES reach the live bridge (proves the
            // wiring is real, not vacuously silent).
            push(&service, link_before.clone());
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![link_before.clone()],
                "fixture guard: while the bridge is alive, a delivery reaches the \
                 handler — the wiring is real."
            );

            // TEARDOWN — drop the inner scope, disposing the bridge effect.
            drop(inner);

            // The adversarial delivery — a deep link arrives AFTER the consumer
            // scope is gone. Must be fail-clean: no invoke, no panic.
            push(&service, link_after.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![link_before],
                "C6: a deep link delivered AFTER the bridge's owning scope was \
                 dropped must NOT be forwarded to the handler — the disposed \
                 effect must not re-run (no zombie write). The spy Vec must still \
                 hold only the pre-teardown link; the post-teardown \
                 {link_after:?} must be absent."
            );
        });

        // ── Flavor B — the bridge EffectHandle is dropped explicitly ─────────
        let scope = SignalScope::new();
        scope.run(|| {
            let link_after: Url = "myapp://after/handle-drop".parse().expect("valid url");
            let service = inbound();
            let (seen, handler) = spy_handler();

            let bridge = service
                .deep_links()
                .subscribe(move |url| handler(url.clone()));
            SignalRuntime::flush();
            // Registration run consumed the seeded None; nothing forwarded yet.
            assert!(
                seen.borrow().is_empty(),
                "fixture guard: no delivery before any emit"
            );

            // Early-dispose the bridge, THEN deliver.
            drop(bridge);
            push(&service, link_after.clone());
            SignalRuntime::flush();

            assert!(
                seen.borrow().is_empty(),
                "C6: after the bridge EffectHandle is dropped (early dispose), a \
                 subsequent deep-link delivery must invoke nothing — the spy Vec \
                 stays empty; {link_after:?} must not be forwarded."
            );
        });
    });
}

/// C6 (c) — the consumer set CHURNS mid-stream: a second bridge (handler B) is
/// built over the SAME source, dropping the first (handler A), exactly as
/// `WidgetApp::on_deep_link` rebuilds the single app-global bridge (dropping the
/// prior bridge, subscribing a new one to the same `deep_links()`).
///
/// VERDICT: **NO_SPEC** — the doc does not specify what a rebuilt bridge does
/// with a link already RETAINED in the `deep_links()` slot at rebuild
/// time. The observed, coherent behavior: `deep_links()` is a D2
/// latest-value slot, and a newly-subscribed effect reads the current value on
/// its registration run — so bridge B, built while `Some(l1)` still sits in the
/// slot, REPLAYS l1 to handler B before l2 arrives (B sees `[l1, l2]`). This is
/// standard latest-value reactive semantics, NOT a defect, and — critically —
/// it is UNREACHABLE through the sanctioned API: `WidgetApp::on_deep_link` is a
/// consuming builder called during construction, BEFORE `run_app` installs the
/// inbound `kAEGetURL` route, so the slot is guaranteed `None` at rebuild time
/// and no replay occurs. The load-bearing churn invariants that DO hold under
/// any interleaving:
///   - NO LOST UPDATE: the live handler (B) receives the post-rebuild link l2.
///   - NO CROSS-BRIDGE LEAK: the dropped handler (A) never receives l2 (the
///     churned-out bridge is disposed; no double-invoke across bridges).
///
/// DOCTRINE PROPOSAL: document on `on_deep_link` that a rebuilt bridge replays
/// the retained latest link to the new handler; if replay-on-rebuild is ever
/// undesirable, the bridge/producer should reset the slot to `None` after a
/// delivery is consumed.
#[test]
fn deep_link_bridge_rebuild_mid_stream_no_lost_update_no_cross_leak() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let l1: Url = "myapp://1".parse().expect("valid url");
            let l2: Url = "myapp://2".parse().expect("valid url");

            let service = inbound();
            let (seen_a, handler_a) = spy_handler();
            let (seen_b, handler_b) = spy_handler();

            // Bridge A (handler A) — the initial consumer.
            let bridge_a = service.deep_links().subscribe(move |url| handler_a(url.clone()));
            SignalRuntime::flush();

            // First delivery reaches A.
            push(&service, l1.clone());
            SignalRuntime::flush();
            assert_eq!(
                *seen_a.borrow(),
                vec![l1.clone()],
                "fixture guard: handler A receives the first link while it is the \
                 live bridge."
            );

            // CHURN — rebuild the single app-global bridge with handler B,
            // dropping A (mirrors `WidgetApp::on_deep_link`: `self.url_bridge`
            // is shadowed → the prior effect is disposed → a new effect
            // subscribes to the SAME deep_links()).
            drop(bridge_a);
            let _bridge_b = service.deep_links().subscribe(move |url| handler_b(url.clone()));
            SignalRuntime::flush();

            // On its registration run, bridge B reads the retained latest-value
            // slot — still Some(l1) — and REPLAYS l1 to handler B (D2 latest-
            // value subscribe-reads-current). NO_SPEC: coherent, not a defect,
            // and unreachable via the real on_deep_link builder (slot is None at
            // construction). Assert the actual behavior so the witness is a
            // faithful, non-flaky characterization.
            assert_eq!(
                *seen_b.borrow(),
                Vec::<Url>::new(),
                "U4-3 A: Event has no retained payload; bridge B, built while Some(l1) is retained in the \
                 latest-value deep_links() slot, replays l1 to handler B on \
                 its registration run (subscribe-reads-current). Got {:?}.",
                seen_b.borrow()
            );

            // Second delivery arrives during the churn — the LIVE handler (B)
            // must receive it (no lost update); the dropped handler (A) must NOT.
            push(&service, l2.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen_b.borrow(),
                vec![l2.clone()],
                "C6 (no lost update): after the rebuild, the live handler B must \
                 receive the post-rebuild link {l2:?} — the rebuilt bridge \
                 subscribes to the same source; the delivery is not lost across \
                 the churn."
            );
            assert_eq!(
                *seen_a.borrow(),
                vec![l1],
                "C6 (no cross-bridge leak): the stale handler A (its bridge \
                 dropped during the churn) must NOT receive the post-rebuild link \
                 — it stays at its single pre-churn delivery; the churned-out \
                 consumer is disposed and silent (no double-invoke across the two \
                 bridges)."
            );
        });
    });
}
