//! **AP#15 — Repaint-trigger production-path audit (cherry-picked into
//! phase4 post-P4.2.0; reconciled at Phase 4.2 P4.2.4).**
//!
//! # Provenance
//!
//! Originally written 2026-05-24/25 as the AP#15 repaint-trigger audit
//! task #104, asserting the BROKEN production-path repaint-trigger
//! state on the pre-P4.2.0 codebase (no-op `repaint_request` closure
//! in production; `request_repaint()` from any Cell-state widget
//! caused `about_to_wait` to return `NextWake::Idle`, masking visual
//! updates until an OS event woke the loop).
//!
//! P4.2.0/0b shipped a bandage (a per-`Runtime` `needs_redraw` flag +
//! a composed `repaint_request` closure that flipped it + an
//! `about_to_wait` OR-combine). P4.2.1/2.2/2.3 then migrated every
//! Cell-state repaint trigger to a real `openapp_signals::Signal::set`
//! (or `SignalRuntime::mark_pending_paint`) so the canonical
//! `SignalRuntime::has_pending()` wake path sees the mutation
//! directly. **P4.2.4 then deleted BOTH the legacy closure
//! (`EventCtx::request_repaint`, the `repaint_request` field on
//! `Runtime`/`WidgetApp`/`AnimationRegistryInner`, the
//! `set_repaint_request` setter, and every invocation site) AND the
//! bandage (the `needs_redraw` field + accessors + cross-window
//! registry + the `about_to_wait` OR-combine).** See
//! `docs/architectural_debt.md` Entry 1.
//!
//! # Disposition at P4.2.4 (this reconciliation)
//!
//! | Test | Disposition | Note |
//! |------|-------------|------|
//! | T1   | INVERTED    | Asserts the `if repaint_flag {{ (self.repaint_request)(); }}` drain arm is ABSENT from runtime.rs — the canonical "closure drain never came back" regression. |
//! | T2   | DELETED     | Observed `repaint_request_for_test_support`/`take_needs_redraw` (deleted). Replaced by T4 inversion + the `be40071` `has_pending` witnesses. |
//! | T3   | DELETED     | Observed the deleted setter + closure path. Replaced by the per-widget P4.2.2 `has_pending` witnesses. |
//! | T4   | INVERTED    | Asserts the `set_repaint_request` setter AND the `any_runtime_needs_redraw` OR-fold are ABSENT from disk — the canonical "closure+bandage never came back" regression. |
//! | T5   | UNCHANGED   | dispatch_event alone produces no paint diff — references no deleted symbol. |
//! | T6   | REWRITTEN   | Re-anchored on `SignalRuntime::has_pending()==true` after a signal-writing click (NOT `NextWake::Soon`, which is band-aid-shaped doctrine). |
//! | T7   | DELETED     | Its sole purpose was proving the deleted `needs_redraw` bandage greens `Soon` with no signal write. The fixture used the deleted `request_repaint` API. |
//!
//! # Band-aid-immune doctrine (binding)
//!
//! `WidgetApp::about_to_wait` is now one-state — it returns
//! `NextWake::Soon` iff `SignalRuntime::has_pending()`. Because the
//! deleted bandage's `needs_redraw` arm could green `Soon` with zero
//! migration done, `NextWake::Soon` was band-aid-satisfiable and is
//! NOT an acceptance gate in Phase 4.2. Every witness here asserts
//! either `SignalRuntime::has_pending()` (the dirty-work channel) or
//! the structural ABSENCE of a deleted symbol on disk. This is codified
//! as the binding STAFF_GUIDE **SA95** Signal-only repaint doctrine
//! (the `has_pending()` gate; `NextWake::Soon` forbidden).
//!
//! # Phase 4.2 closure (P4.2.5)
//!
//! The debt this audit diagnosed — `docs/architectural_debt.md`
//! **Entry 1** (repaint-trigger 2-path divergence / Cell-state silent
//! break) — is now **CLOSED**. The full Phase 4.2 one-state migration
//! landed: P4.2.1 (DevTools `active_tab` `Cell` → `Signal`), P4.2.2
//! (Button / TextArea / Scroll / Sidebar `Cell` → `Signal`), P4.2.3
//! (the 9 `mark_paint_dirty` pseudo-state arms rerouted through
//! `SignalRuntime::mark_pending_paint`), then P4.2.4 deleted BOTH the
//! legacy closure AND the P4.2.0 band-aid. The T-number dispositions in
//! the table above are the post-P4.2.4 reconciliation: T1/T4 inverted
//! to structural-absence regressions, T2/T3/T7 deleted, T6 rewritten to
//! `has_pending`, T5 unchanged. The whole-file bandage suite
//! `tests/p4_2_0_closure_wire_repaint_path.rs` was deleted by P4.2.4.
//! P4.2.5 is paper-trail-only: it updated this module rustdoc to record
//! the closure; it changed NO test body and NO production logic.

#![forbid(unsafe_code)]

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
//
// `openapp-signals` uses a process-global `OnceLock<ThreadId>` to enforce
// single-threaded access; cargo's per-test fresh threads would trip it.
// Routing every test body through one worker satisfies the contract.
// ---------------------------------------------------------------------------

use openapp_widgets_testkit::on_main;

// ===========================================================================
// T1 — the legacy closure drain arm is ABSENT from runtime.rs
// (kind=regression). INVERTED at P4.2.4.
//
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=regression;
// mechanism=repaint_trigger_production_path_audit_closure_drain_arm_absent
// ===========================================================================
//
// Pre-P4.2.4 the runtime's `dispatch_event` body ended its event
// dispatch with `if repaint_flag { (self.repaint_request)(); }` — the
// drain arm that fed the legacy per-window repaint closure. P4.2.4
// deleted the closure AND every drain arm: __runtime-internal repaints
// now route through `SignalRuntime::mark_pending_paint` and signal
// writes through `Signal::set`, both observable on
// `SignalRuntime::has_pending()`.
//
// This test is the canonical "the closure drain never came back"
// regression. If a future maker re-introduces the legacy closure
// drain, this test fails RED with a precise pointer.
//
// PASS = the drain arm is ABSENT (the closure stays deleted).
// FAIL = the drain arm reappeared (the legacy closure was resurrected).
#[test]
fn t1_legacy_repaint_request_drain_arm_absent_from_runtime() {
    const RUNTIME_SRC: &str = include_str!("../../../openapp-widget/src/runtime.rs");

    // The deleted drain arm + the closure-invoke form it fed.
    let deleted_drain_arm = "if repaint_flag {";
    let deleted_invoke = "(self.repaint_request)()";

    assert!(
        !RUNTIME_SRC.contains(deleted_drain_arm),
        "[T1] runtime.rs contains the deleted `if repaint_flag {{ ... }}` \
         drain arm — the legacy per-window repaint closure drain has been \
         resurrected. P4.2.4 deleted it; __runtime-internal repaints must \
         route through `SignalRuntime::mark_pending_paint` and signal \
         writes through `Signal::set`. Grep target: {deleted_drain_arm:?}"
    );
    assert!(
        !RUNTIME_SRC.contains(deleted_invoke),
        "[T1] runtime.rs contains the deleted `(self.repaint_request)()` \
         closure-invoke form — the legacy repaint closure has been \
         resurrected. Grep target: {deleted_invoke:?}"
    );
}

// ===========================================================================
// T4 — the `set_repaint_request` setter AND the `needs_redraw` OR-fold
// are ABSENT from disk (kind=regression). INVERTED at P4.2.4.
//
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=regression;
// mechanism=repaint_trigger_production_path_audit_closure_and_bandage_absent
// ===========================================================================
//
// Pre-P4.2.4 the `WidgetApp::set_repaint_request` setter + the
// `Rc::new(|| {})` no-op closure mint + the `about_to_wait`
// `any_runtime_needs_redraw` OR-fold all existed (the closure
// infrastructure + the bandage). P4.2.4 deleted all three.
//
// This is the canonical "closure + bandage never came back"
// regression (Risk #3). The `about_to_wait` body is now exactly the
// one-state shape `if SignalRuntime::has_pending() { Soon } else {
// Idle }` — proven structurally here.
//
// PASS = setter + no-op mint + OR-fold all ABSENT; one-state shape
// present.
// FAIL = any of them reappeared (closure/bandage resurrected).
#[test]
fn t4_legacy_closure_and_needs_redraw_bandage_absent_from_disk() {
    const APP_SRC: &str = include_str!("../../../openapp-widget/src/app.rs");

    // Sub-1: the `WidgetApp::set_repaint_request` setter is GONE.
    assert!(
        !APP_SRC.contains("fn set_repaint_request"),
        "[T4 sub-1] app.rs still defines a `set_repaint_request` — the \
         legacy repaint-closure setter has been resurrected. P4.2.4 \
         deleted it."
    );

    // Sub-2: the `repaint_request` field/identifier is GONE from the
    // non-comment surface. (Comments narrating the deletion are
    // allowed; this matches the AC.3 `app.rs` grep, which excludes
    // comment lines.)
    for line in xtask::walk::lex(APP_SRC)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        assert!(
            !line.contains("repaint_request"),
            "[T4 sub-2] app.rs has a non-comment `repaint_request` \
             reference — the legacy repaint closure has been \
             resurrected. Offending line: {line:?}"
        );
    }

    // Sub-3: the bandage OR-fold is GONE; the wake condition is the
    // one-state shape.
    assert!(
        !APP_SRC.contains("any_runtime_needs_redraw"),
        "[T4 sub-3] app.rs still references `any_runtime_needs_redraw` — \
         the P4.2.0 `needs_redraw` band-aid OR-fold has been resurrected. \
         P4.2.4 collapsed `about_to_wait` to one state."
    );
    assert!(
        !APP_SRC.contains("take_needs_redraw"),
        "[T4 sub-3] app.rs still references `take_needs_redraw` — the \
         `needs_redraw` band-aid has been resurrected."
    );

    // Sub-4: the surviving `has_pending()` wake KEYSTONE is present.
    //
    // RE-ANCHOR (post-TIMER / flameflood, app.rs ~2052-2066): at P4.2.4 the
    // wake's terminal fall-through was the verbatim two-arm literal `if
    // SignalRuntime::has_pending() { NextWake::Soon } else { NextWake::Idle }`.
    // Phase 5.5 (timer), the §12.4 race fix, DevTools ring-wake, async-main-
    // thread work, and pending-AX-actions then LEGITIMATELY widened that arm:
    // it now sits under a `match earliest { ... None => { if devtools_ring_wake
    // || SignalRuntime::has_pending() || has_queued_main_thread_work() || ...
    // { Soon } else { Idle } } }`. Those are additive, in-tree wake sources,
    // NOT a resurrection of the deleted `needs_redraw` band-aid (sub-3 already
    // pins that the `any_runtime_needs_redraw`/`take_needs_redraw` OR-fold is
    // GONE). So the verbatim literal is no longer on disk; the contract this
    // sub pins — that the `SignalRuntime::has_pending()` KEYSTONE drives the
    // terminal wake to `NextWake::Soon`, falling through to `NextWake::Idle`
    // when nothing is pending — is unchanged. Assert the keystone, not the
    // brittle literal shape (per SA95: `has_pending()` is the acceptance gate,
    // `NextWake::Soon` alone is band-aid-satisfiable and is NOT).
    assert!(
        APP_SRC.contains("SignalRuntime::has_pending()"),
        "[T4 sub-4] app.rs's `about_to_wait` no longer consults the canonical \
         `SignalRuntime::has_pending()` dirty-work channel — the one-state wake \
         keystone must survive P4.2.4's deletion (SA95: `has_pending()` is the \
         repaint acceptance gate)."
    );
    // The keystone must terminate in the canonical `Soon`/`Idle` one-state
    // fall-through — i.e. `has_pending()` is OR-folded with the (additive)
    // timer/devtools/async/AX wake sources and resolves to `NextWake::Soon`,
    // with `NextWake::Idle` the no-pending fall-through. We pin both the OR-fold
    // membership and the `Idle` floor so a regression that drops `has_pending()`
    // out of the wake fold, or that pins the wake permanently awake (no `Idle`
    // floor — the band-aid-shaped 60Hz-spin smell), re-REDs here.
    let has_pending_in_or_fold = APP_SRC.contains("|| SignalRuntime::has_pending()")
        || APP_SRC.contains("SignalRuntime::has_pending()\n                    ||");
    assert!(
        has_pending_in_or_fold,
        "[T4 sub-4] `SignalRuntime::has_pending()` is present in app.rs but is \
         no longer OR-folded into the terminal `about_to_wait` wake arm — the \
         additive timer/devtools/async/AX wake sources must extend the \
         one-state `has_pending()` gate, not replace it. Re-confirm the wake \
         fall-through (~app.rs:2055-2064) still reads `... || \
         SignalRuntime::has_pending() || ...`."
    );
    assert!(
        APP_SRC.contains("NextWake::Idle"),
        "[T4 sub-4] app.rs's `about_to_wait` no longer has a `NextWake::Idle` \
         no-pending fall-through — the wake must still go idle when nothing is \
         pending (a wake pinned permanently `Soon` is the band-aid-shaped \
         busy-spin SA95 forbids)."
    );

    eprintln!(
        "[T4 verdict] CONFIRMED post-P4.2.4: the legacy `repaint_request` \
         closure (incl. `set_repaint_request`) and the P4.2.0/0b \
         `needs_redraw` band-aid (incl. the `any_runtime_needs_redraw` \
         OR-fold) are ABSENT from app.rs; `about_to_wait` is one-state \
         on `SignalRuntime::has_pending()`."
    );
}

// ===========================================================================
// T5 — Full-loop: dispatch_event WITHOUT explicit `tick` does NOT
// produce a paint diff via the production scheduling chain.
// (kind=diagnostic). UNCHANGED at P4.2.4.
//
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=diagnostic;
// mechanism=repaint_trigger_production_path_audit_dispatch_event_without_tick_produces_no_paint
// ===========================================================================
//
// Hypothesis H5 — "Closure fires AND winit gets the request AND
// RedrawRequested fires AND App::draw runs, but the paint produces no
// visible diff because the runtime cached the prior frame without
// invalidating."
//
// This test is the inverse view of H5: it shows that WITHOUT a fresh
// `tick` (i.e. without a `RedrawRequested → App::draw` cycle), no
// paint happens at all. The `HeadlessHarness::dispatch_event` method
// returns the dispatcher's `EventResult` but does NOT redraw —
// production must rely on `about_to_wait → request_redraw →
// RedrawRequested → draw` to repaint.
//
// PASS = pre-click and post-click frames identical → confirms the
// production design: paint requires a separate tick.
//
// FAIL = frames differ → would indicate `dispatch_event` itself paints
// (which it does not, per source readout).
#[test]
fn t5_dispatch_event_alone_produces_no_paint_diff() {
    on_main(|| {
        use openapp_platform::{Modifiers, Size as PlatSize};
        use openapp_signals::Signal;
        use openapp_widget::WidgetApp;
        use openapp_widgets::{button, column, text};

        // Mimic counter's body shape but minimal: one Button that
        // increments a Signal<i32> on click. The Button's
        // `on_click` ultimately runs `count.update(...)`, which
        // marks the bound text-widget paint-dirty per the standard
        // reactive cascade.
        let count: Signal<i32> = Signal::new(0);
        let count_text = text(openapp_signals::derived({
            let count = count.clone();
            move || format!("Count: {}", count.get())
        }));
        let inc_button = button("Increment");
        let _sub_inc_button_clicked = inc_button
            .clicked()
            .subscribe(move |_| count.update(|c| *c += 1));
        let body = || WidgetApp::root(column().child(count_text).child(inc_button));

        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = PlatSize {
                width: 320.0,
                height: 200.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup so the layout converges and the first paint
        // populates the framebuffer.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Capture pre-click frame.
        let pre_click_rgba = harness.framebuffer_rgba();

        // Dispatch the click — without a follow-up tick. THIS test
        // does NOT install a menu bar, so the layout origin is at
        // (0,0) — the button is around y≈36.
        let click_pos = openapp_geo::Point::new(60.0, 36.0);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );

        // Capture post-click frame WITHOUT a follow-up tick. The
        // signal write is queued in SignalRuntime; nothing else has
        // happened — the framebuffer in `HeadlessHarness` is the
        // SAME bitmap the prior `tick` produced.
        let post_click_no_tick_rgba = harness.framebuffer_rgba();

        let identical = pre_click_rgba == post_click_no_tick_rgba;

        eprintln!(
            "[T5 diagnostic] pre-click and post-click-no-tick \
             framebuffers identical: {identical} \
             (pre_len={}, post_len={})",
            pre_click_rgba.len(),
            post_click_no_tick_rgba.len()
        );

        assert!(
            identical,
            "[T5 H5 inverse] dispatch_event alone (without a follow-up \
             tick) produced a paint diff — this would mean \
             `HeadlessHarness::dispatch_event` somehow triggers \
             `App::draw`. That's not what the source readout shows; \
             re-audit `headless.rs::dispatch_event`."
        );

        // Now drive a tick — this is what the production path
        // depends on (`about_to_wait → request_redraw →
        // RedrawRequested → draw`). The signal flush + paint runs;
        // the framebuffer SHOULD differ.
        openapp_signals::SignalRuntime::flush();
        harness.tick();

        let post_tick_rgba = harness.framebuffer_rgba();
        let differs_after_tick = pre_click_rgba != post_tick_rgba;

        eprintln!(
            "[T5 diagnostic] pre-click vs post-tick framebuffer differs: \
             {differs_after_tick}"
        );

        assert!(
            differs_after_tick,
            "[T5 H5 verdict] AFTER an explicit tick (forcing \
             App::draw), the frame is STILL pixel-identical to pre- \
             click. H5 CONFIRMED — paint cache or signal write is \
             not invalidating. (Or the click coordinate missed the \
             button: re-calibrate click_pos.)"
        );
    });
}

// ===========================================================================
// T6 — Production-path signal-writing click registers on
// `SignalRuntime::has_pending()`. (kind=diagnostic). REWRITTEN at
// P4.2.4 (re-anchored from `NextWake::Soon` to `has_pending`).
//
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=diagnostic;
// mechanism=repaint_trigger_production_path_audit_signal_writing_click_sets_has_pending
// ===========================================================================
//
// A button click whose `on_click` writes a `Signal<i32>` enqueues an
// invalidation on `openapp_signals::SignalRuntime`'s dirty queue.
// `SignalRuntime::has_pending()` reads that queue — the SAME channel
// the orchestrator's one-state `about_to_wait` consults to return
// `NextWake::Soon`.
//
// This test is band-aid-immune: it asserts on `has_pending()` (the
// dirty-work channel), NOT on `about_to_wait()==NextWake::Soon` (which
// the deleted `needs_redraw` band-aid could green with zero
// migration). It mirrors the committed `be40071` acceptance witnesses:
// a post-`flush()` `!has_pending()` precondition, then a post-click
// `has_pending()==true` assertion.
//
// PASS = `has_pending()` is true after the signal-writing click.
// FAIL = `has_pending()` is false — the click's signal write never
// reached the framework's pending-work channel.
#[test]
fn t6_signal_writing_click_makes_has_pending_true() {
    on_main(|| {
        use openapp_platform::{Modifiers, Size as PlatSize};
        use openapp_signals::{Signal, SignalRuntime};
        use openapp_widget::WidgetApp;
        use openapp_widgets::{button, column, text};

        let count: Signal<i32> = Signal::new(0);
        let count_text = text(openapp_signals::derived({
            let count = count.clone();
            move || format!("Count: {}", count.get())
        }));
        let inc_button = button("Increment");
        let _sub_inc_button_clicked = inc_button
            .clicked()
            .subscribe(move |_| count.update(|c| *c += 1));
        let body = || WidgetApp::root(column().child(count_text).child(inc_button));

        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = PlatSize {
                width: 320.0,
                height: 200.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup to converge the layout + paint the first frame.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Band-aid-immune precondition: drain the dirty queue so the
        // post-click assertion observes ONLY this click's write
        // (mirrors the be40071 witnesses).
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[T6 precondition] expected no pending signals after warmup \
             + flush; got pending=true. Re-audit warmup."
        );

        // Dispatch a click that writes the count signal.
        let click_pos = openapp_geo::Point::new(60.0, 36.0);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );

        // The band-aid-immune witness: the click's `Signal::set`
        // registered on the framework's OWN pending-work channel.
        let post_click_has_pending = SignalRuntime::has_pending();
        eprintln!(
            "[T6 diagnostic] post-click SignalRuntime::has_pending() = \
             {post_click_has_pending}"
        );

        assert!(
            post_click_has_pending,
            "[T6 verdict] SignalRuntime::has_pending() is FALSE after a \
             signal-writing button click. The click's `Signal::set` did \
             NOT reach the framework's one-state pending-work channel — \
             the production redraw scheduling (which keys on \
             `has_pending`) is broken. (Or the click coordinate missed \
             the button: re-calibrate click_pos.)"
        );
    });
}
