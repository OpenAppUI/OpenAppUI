//! ONE-STATE repaint seam — a DevTools shell state-flip, via EITHER input
//! axis, MUST write through a real `Signal` so the framework's OWN
//! dirty-signals queue (`SignalRuntime::has_pending()`) — not a side flag — is
//! what schedules the repaint.
//!
//! # History + du-03 re-home
//!
//! This began as the Phase-4.2 P4.2.1 INTENTIONAL-RED diagnostic that pinned
//! the `DevToolsRoot::active_tab` `Cell<usize> -> Signal<usize>` conversion.
//! That conversion LANDED — `active_tab` is now
//! `openapp_signals::Signal<usize>` (`window_widget.rs` field ~L507, ctor
//! ~L618) — so the seam is GREEN through the real signal path.
//!
//! du-03 (Graphite Rail shell) then removed the tab-strip MouseDown affordance:
//! a mouse click no longer flips `active_tab`. The DevTools shell now carries
//! TWO keyboard-driven state Signals — `active_tab` (Performance core emphasis,
//! Cmd+1..4) and `active_group` (workspace selector, Cmd+Alt+1..5,
//! `window_widget.rs` ~L505). Both witnesses are re-homed onto those two
//! Signals via the KEYBOARD axis:
//!   * `cmd_n_keydown_enqueues_a_signal_write_so_has_pending_is_true`
//!     — the Cmd+1..4 `KeyDown` accelerator arm writes the `active_tab`
//!     `Signal` via `set_active_tab`.
//!   * `cmd_alt_group_switch_enqueues_a_signal_write_so_has_pending_is_true`
//!     — the Cmd+Alt+1..5 `KeyDown` accelerator arm writes the `active_group`
//!     `Signal` via `set_active_group`.
//! Both funnel a real `Signal::set` -> `enqueue_write` -> `dirty_signals.push`,
//! so `SignalRuntime::has_pending()` reads TRUE immediately after the keystroke
//! — the one-state contract for each shell-state Signal.
//!
//! ## Why keyboard, not the mouse rail-click, for the one-state witness
//!
//! The rail-row MOUSE click DOES schedule a repaint (the workspace visibly
//! swaps), and its genuine downstream effect — the workspace swap — is pinned
//! structurally by `seam_devtools_tab_click_switches_active_pane`. But it is
//! NOT a valid ONE-STATE (`has_pending`) witness: a mouse gesture makes the
//! runtime write incidental focus/hover signals REGARDLESS of the group flip,
//! so `has_pending()` after a rail click stays TRUE even if `set_active_group`
//! is no-op'd (empirically confirmed — an AP#18 revert of the group write does
//! NOT flip a mouse-click `has_pending` witness, so such a witness would be a
//! band-aid). The `KeyDown` accelerators are non-spatial and produce NO hover
//! churn, so the ONLY signal write they cause is the state set — a genuinely
//! isolating, band-aid-immune one-state witness.
//!
//! AP#18 revert-replay: revert `set_active_group`'s `self.active_group.set(idx)`
//! (or `set_active_tab`'s `self.active_tab.set(idx)`) to a no-op and the
//! matching keyboard witness's post-keystroke `has_pending()` goes FALSE (RED);
//! restore it and the `dirty_signals.push` on set greens it. (Both verified in
//! the du-03 fixer round.) So the seam binds the real signal wiring, not a
//! constant.
//!
//! # Why a side flag cannot satisfy it
//!
//! The historical P4.2.0 band-aid repaints via a SEPARATE per-runtime
//! `needs_redraw` flag (`Rc<Cell<bool>>`) folded into `about_to_wait`
//! (`openapp-widget/src/app.rs`) — that path NEVER writes `SignalRuntime`'s
//! `dirty_signals` queue, so `has_pending()` is untouched by it. These tests
//! assert on `has_pending()` DIRECTLY (the signal dirty-queue), NOT on the
//! `NextWake::Soon` decision, so only a real `Signal::set` on the flipped
//! state greens them.
//!
//! # P4.28 BINDING (compositional-widget-through-runtime test pattern)
//!
//! Both tests drive the production `Runtime::dispatch_event` path via
//! `HeadlessHarness::dispatch_event` and read `SignalRuntime::has_pending()`.
//! Direct-paint / direct `widget.handle(...)` would not exercise the dispatch
//! arm at all — the anti-pattern P4.28's doctrine closes.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::Point;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::SignalRuntime;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Y-coordinate inside the workspace body (right of the rail, below the status
/// bar). Used to focus `DevToolsRoot` (via the runtime's auto-focus-on-click
/// fallback) so the subsequent Cmd+N KeyDown routes here — the body click is
/// not on a rail row / chip, so it does not itself flip a workspace.
const PANE_BODY_Y: f32 = 6.0 + 24.0 + 100.0; // 130.0 — below the status bar

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=one-state-witness;
// mechanism=a Cmd+Alt+2 KeyDown accelerator flips the workspace `active_group`
// Signal via `DevToolsRoot::handle_key` -> `set_active_group` -> `Signal::set`;
// the one-state contract requires that flip to go through a real `Signal::set`
// so it enqueues onto the signals runtime's `dirty_signals` queue and
// `SignalRuntime::has_pending()` reads TRUE. du-03 re-home of the removed
// tab-strip MouseDown axis onto the workspace-group keyboard axis (the mouse
// rail-click cannot isolate the group write via has_pending — see the banner).
/// **ONE-STATE WITNESS (workspace-group axis) — a Cmd+Alt+N group-switch
/// KeyDown MUST enqueue a signal write so `SignalRuntime::has_pending()` reads
/// TRUE immediately after the keystroke.**
///
/// GREEN through the real signal path: `active_group` is
/// `openapp_signals::Signal<usize>`, so `set_active_group` funnels
/// `Signal::set -> enqueue_write -> dirty_signals.push`. Band-aid-immune
/// (verified in the du-03 fixer round): revert `set_active_group`'s
/// `self.active_group.set(idx)` to a no-op and `has_pending()` stays false —
/// a KeyDown is non-spatial, so the group write is the ONLY signal it causes.
#[test]
fn cmd_alt_group_switch_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Construct DevToolsRoot inside on_main so its scope-local Signals
        // (DirtyDiff / RepaintChain panes) attach to the signals runtime
        // correctly. WidgetApp::new pins it as the MAIN runtime's root and
        // recursively registers the pane children.
        let root = || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new(root));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // First tick — populates WidgetBounds for the root + active pane AND
        // DevToolsRoot::last_painted_bounds.
        let _ = harness.tick();

        // Focus DevToolsRoot via a BODY-region MouseDown (below the status bar,
        // right of the rail — not a rail row / chip). KeyDown is non-spatial:
        // it routes to the focused widget. DevToolsRoot::is_focusable() == true;
        // the runtime auto-focuses it on the FIRST MouseDown into the window.
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(DEFAULT_SIZE.width / 2.0, PANE_BODY_Y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.tick();

        // Clear residual dirty state from the warmup tick + focusing click (its
        // incidental focus/hover writes). After flush, the queue is drained —
        // the precondition that isolates the keystroke's effect.
        SignalRuntime::flush();
        // w6-05b2-i — the warmup CONVERGES within a bounded number of frames:
        // the self-inspecting shell's Signal Backtrace list mints its first
        // rows in the warmup and its viewport (whose content is the mounted
        // list) resolves in the NEXT frames (measured: `has_pending()` true for
        // two more ticks, then false). A non-converging warmup still fails the
        // precondition below. (The window never idles here — self-inspection —
        // so `tick_until_idle` is not this door.)
        for _ in 0..4 {
            if !SignalRuntime::has_pending() {
                break;
            }
            let _ = harness.tick();
            SignalRuntime::flush();
        }
        assert!(
            !SignalRuntime::has_pending(),
            "[precondition] After the warmup tick + focusing click + \
             SignalRuntime::flush(), the dirty-signals queue MUST be drained so \
             has_pending() == false. If this fails, residual dirty state is \
             masking the keystroke's effect and the test premise is invalid."
        );

        // Cmd+Alt+2 -> active_group = Signals (index 1). Character("2") with
        // cmd + alt + accelerator, the shape DevToolsRoot::handle_key's
        // Cmd+Alt+1..5 arm drives to set_active_group.
        let keydown = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("2".to_string()),
            modifiers: Modifiers::NONE
                .with_alt(true)
                .with_cmd(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build();
        let result = harness.dispatch_event(&keydown);
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[premise] DevToolsRoot::handle_key must return Handled for \
             Cmd+Alt+2 (workspace-group switch). If this fails the keystroke \
             did not flip active_group at all (focus not landed, or the guard \
             rejected it), so the one-state assertion below is meaningless. Got \
             result={result:?}"
        );

        // ── ONE-STATE ASSERTION. ───────────────────────────────────────
        //
        // The Cmd+Alt+2 keystroke flipped active_group via set_active_group,
        // which writes a real Signal, so Signal::set -> enqueue_write ->
        // dirty_signals.push, making has_pending() == true. A per-runtime
        // needs_redraw side flag never touches SignalRuntime's dirty_signals
        // queue, so it cannot satisfy this — we assert on has_pending()
        // directly, not on the NextWake decision.
        let post_key_has_pending = SignalRuntime::has_pending();
        assert!(
            post_key_has_pending,
            "ONE-STATE WITNESS (workspace-group axis): after a Cmd+Alt+2 that \
             flipped active_group to Signals, SignalRuntime::has_pending() MUST \
             be TRUE — the keystroke must enqueue a signal write so the \
             framework's OWN dirty-signals queue schedules the repaint. \
             active_group is openapp_signals::Signal<usize> (window_widget.rs \
             ~L505); set_active_group(idx) -> self.active_group.set(idx) -> \
             enqueue_write -> dirty_signals.push -> has_pending()==true. Revert \
             that set to a no-op and this goes false. Got \
             has_pending()={post_key_has_pending}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=RED-diagnostic-one-state-witness;
// mechanism=a Cmd+1..8 KeyDown accelerator flips `active_tab` via the SAME
// `set_active_tab` (window_widget.rs:740 -> :421-423) that the tab-click arm
// uses; the P4.2.1 one-state contract requires that flip to go through a real
// `Signal::set` so it enqueues onto the signals runtime's `dirty_signals`
// queue and `SignalRuntime::has_pending()` reads TRUE — RED today because
// `active_tab` is a plain `Cell<usize>` whose `Cell::set` writes no signal,
// and the P4.2.0 needs_redraw band-aid never touches `has_pending()`. Sibling
// of the MouseDown witness above, on the keyboard input axis.
/// **ONE-STATE WITNESS (Cmd+N keyboard axis) — a Cmd+1..8 KeyDown MUST
/// enqueue a signal write so `SignalRuntime::has_pending()` reads TRUE
/// immediately after the keystroke.**
///
/// RED today: `DevToolsRoot::active_tab` is `std::cell::Cell<usize>`
/// (`window_widget.rs:325`), so the Cmd+N arm's `set_active_tab` ->
/// `Cell::set` (`:740` -> `:421-423`) writes no signal; `has_pending()` stays
/// false. GREEN under P4.2.1 once `active_tab` becomes a `Signal<usize>`
/// whose `.set()` enqueues onto `dirty_signals`. Identical mechanism to the
/// MouseDown witness above, exercising the second handler arm.
#[test]
fn cmd_n_keydown_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Construct DevToolsRoot inside on_main so its scope-local Signals
        // (DirtyDiff / RepaintChain panes) attach to the signals runtime
        // correctly. WidgetApp::new pins it as the MAIN runtime's root and
        // recursively registers the 8 pane children.
        let root = || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new(root));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // First tick — populates WidgetBounds for the root + active pane
        // AND populates DevToolsRoot::last_painted_bounds so the focusing
        // click has geometry to hit-test against (P4.30 contract).
        let _ = harness.tick();

        // Focus DevToolsRoot via a BODY-region MouseDown (PANE_BODY_Y, below
        // the tab strip). KeyDown is non-spatial in the runtime's
        // `event_target_point` resolver — it routes to the currently-focused
        // widget. Per P4.30 DevToolsRoot::is_focusable() == true; the
        // runtime's auto-focus-on-click fallback focuses it on the FIRST
        // MouseDown into the window. We click in the body region (NOT the tab
        // strip) so the focusing click does NOT itself switch a tab — it
        // fails the header y-bounds check at window_widget.rs:700 and returns
        // Ignored without calling set_active_tab. This mirrors the canonical
        // focus flow from seam_devtools_tab_click_switches_active_pane.rs.
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(
                    DEFAULT_SIZE.width / 2.0,
                    PANE_BODY_Y, // body region — does NOT trigger tab switch
                ),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Tick to commit any focus-side-effect repaint before the baseline.
        let _ = harness.tick();

        // Clear any residual dirty state from the warmup ticks + focusing
        // click (pane Signals constructed in DevToolsRoot::new may have
        // enqueued initial writes; the paint/layout cycle may have touched
        // the graph). After flush, the dirty-signals queue is drained — this
        // is the precondition that isolates the keystroke's effect.
        SignalRuntime::flush();
        // w6-05b2-i — the warmup CONVERGES within a bounded number of frames:
        // the self-inspecting shell's Signal Backtrace list mints its first
        // rows in the warmup and its viewport (whose content is the mounted
        // list) resolves in the NEXT frames (measured: `has_pending()` true for
        // two more ticks, then false). A non-converging warmup still fails the
        // precondition below. (The window never idles here — self-inspection —
        // so `tick_until_idle` is not this door.)
        for _ in 0..4 {
            if !SignalRuntime::has_pending() {
                break;
            }
            let _ = harness.tick();
            SignalRuntime::flush();
        }
        assert!(
            !SignalRuntime::has_pending(),
            "[P4.2.1 precondition] After the warmup ticks + focusing click + \
             SignalRuntime::flush(), the signals runtime's dirty-signals \
             queue MUST be drained so has_pending() == false. If this fails, \
             residual dirty state is masking the keystroke's effect and the \
             test premise is invalid — investigate before trusting the \
             post-keystroke assertion."
        );

        // Cmd+2 -> active_tab = 1 (DirtyDiff emphasis). Key::Character("2")
        // with modifiers.accelerator + cmd, the EXACT shape P4.30's
        // seam_devtools_tab_click_switches_active_pane.rs proved drives the
        // Cmd+N arm to Handled.
        //
        // BAND_FIX (digit corrected 5 -> 2): the core 2D `Splitter` has FOUR
        // §15.5 panes (`TAB_LABELS: [&str; 4]`, the Phase-5.4 4-core reconcile),
        // so the core-emphasis accelerators are Cmd+1..4 and `set_active_tab`
        // clamps to `idx < 4`. The old Cmd+5 named a non-existent 5th core tab —
        // `set_active_tab(4)` is a no-op — and only "passed" by coincidentally
        // hitting the EXTRA-select arm (the pre-fix `len()+1` math made Cmd+5 ->
        // EventLog, whose own `active_extra` Signal write satisfied
        // has_pending). Under the corrected mapping the extras are anchored at
        // Cmd+6/7/8 and Cmd+5 is an unbound gap, so this witness now uses a real
        // core digit (Cmd+2) to drive the `set_active_tab` Signal write it
        // documents.
        let digit = 2usize;
        let target_idx = digit - 1; // 1
        let keydown = openapp_platform::input_recipe::KeyDown {
            key: Key::Character(digit.to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build();

        // Dispatch the synthetic KeyDown through the PRODUCTION runtime path:
        // App::on_event -> WidgetApp::on_event -> Runtime::dispatch_event ->
        // event_target_point == None -> focused-widget route ->
        // DevToolsRoot::Widget::handle's KeyDown arm, which calls
        // self.set_active_tab(idx) (window_widget.rs:740).
        let result = harness.dispatch_event(&keydown);
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[P4.2.1 premise] DevToolsRoot::Widget::handle must return \
             Handled for Cmd+{digit} (Character(\"{digit}\") with \
             accelerator+cmd) — the P4.30 keyboard-navigation contract. If \
             this fails the keystroke did not flip active_tab at all (focus \
             not landed, or the accel/digit guard rejected it), so the \
             one-state assertion below would be meaningless. Got \
             result={result:?}"
        );

        // ── ONE-STATE ASSERTION (RED today). ───────────────────────────
        //
        // The Cmd+N keystroke flipped active_tab via the SAME set_active_tab
        // the click uses. Under the P4.2.1 one-state contract that flip
        // writes through a real Signal, so Signal::set -> enqueue_write ->
        // dirty_signals.push, making has_pending() == true. RED today:
        // active_tab is Cell<usize> (window_widget.rs:325) and set_active_tab
        // -> Cell::set (window_widget.rs:421-423) writes NO signal, so the
        // dirty-signals queue is still empty and this returns false.
        //
        // The P4.2.0 needs_redraw band-aid (Rc<Cell<bool>> folded into
        // about_to_wait at app.rs:1426) CANNOT satisfy this: it never touches
        // SignalRuntime's dirty_signals queue. PROVEN by AP#15 T7
        // (ap15_repaint_trigger_production_path_audit.rs:1132): post-input
        // has_pending() == false YET about_to_wait() == Soon. We assert on
        // has_pending() directly, NOT on the NextWake decision.
        let post_keydown_has_pending = SignalRuntime::has_pending();
        assert!(
            post_keydown_has_pending,
            "ONE-STATE WITNESS (Cmd+N axis): after a Cmd+{digit} KeyDown that \
             flipped active_tab to idx={target_idx}, \
             SignalRuntime::has_pending() MUST be TRUE — the keystroke must \
             enqueue a signal write so the framework's OWN dirty-signals \
             queue schedules the repaint. RED today: DevToolsRoot::active_tab \
             is std::cell::Cell<usize> \
             (crates/openapp-devtools/src/inner/window_widget.rs:325, ctor \
             :383). The Cmd+1..8 KeyDown arm at window_widget.rs:740 calls \
             the SAME self.set_active_tab(idx) -> self.active_tab.set(idx) \
             (:421-423) the click arm uses — a plain Cell::set that touches \
             NEITHER enqueue_write NOR dirty_signals (signal.rs:283), so \
             has_pending() stays FALSE. The P4.2.0 band-aid repaints this via \
             a SEPARATE per-runtime needs_redraw flag (Rc<Cell<bool>> folded \
             into about_to_wait at app.rs:1426) — that path never touches \
             has_pending(), so it cannot green this assertion (PROVEN by \
             AP#15 T7: post-input has_pending()==false yet \
             about_to_wait()==Soon). GREEN under P4.2.1: convert active_tab \
             to openapp_signals::Signal<usize> so set_active_tab -> \
             Signal::set -> enqueue_write -> dirty_signals.push -> \
             has_pending()==true. Got has_pending()={post_keydown_has_pending}."
        );
    });
}
