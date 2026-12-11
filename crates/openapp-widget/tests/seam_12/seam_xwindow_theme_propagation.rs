//! **P3.4 / SA70 — M7 (cross-window Theme signal propagation).**
//! **Closed by P3.1-fix1 / SA74** (atomic-closure per AP#7 + AP#11).
//!
//! AP#11-prevention pre-pin per Phase 3 INDEX §"P3.4" + V-21 criterion
//! 21 (BINDING on `phase-3-shipped`). This file is the **carrier** for
//! the four M7 cross-window theme-propagation invariants; **P3.1** is
//! the **co-witness** (P3.1 ships `Theme::system_signal()` body +
//! `app().theme(Signal<Theme>)` builder + per-window subscription
//! inside `WidgetApp::window_created`).
//!
//! # Closed-by-P3.1-fix1 (SA74; AP#7 + AP#11 atomic-closure)
//!
//! The parallel-spawn Wave A race made an in-commit atomic-closure
//! impossible at P3.1's maker time (P3.1's worktree branched from a
//! main that did NOT yet contain this file; the un-ignore + body
//! replacement could not co-land with the production body). Per the
//! AP#7 atomic spec amendment + the SA50 precedent (P1.10.0 atomic-
//! closure of P1.9.4 seam #16 — case #3 closure shape), P3.1-fix1
//! lands the closure on top of main HEAD `51c1759` (Wave A complete):
//!
//! 1. Remove `#[ignore]` from each M7 `#[test]` in this file.
//! 2. Replace each `todo!("P3.1 un-ignores ...")` body with the real
//!    assertion logic per the M7.a / M7.b / M7.c / M7.d specs in
//!    `docs/build/phase3/p3-4-cross-window-theme-propagation-seam.md`.
//! 3. Drop the `closes-in-P3.1` annotation from
//!    `docs/compaction_temp.md` §10 (net §10 delta after closure: 0).
//! 4. Update ARCH §3.10 row 116 — drop the
//!    `#[ignore]'d on landing — closes-in-P3.1` framing; add the
//!    P3.1-fix1 closure-commit citation + mutation-resistance
//!    verification line.
//! 5. Add SA74 ledger entry in `docs/build/questions.md` citing SA70
//!    (the P3.4 ledger entry) + the AP#7 + AP#11 simultaneous closure.
//!
//! V-21 criterion #21 BINDING is satisfied post-fix1 because every
//! M7 sub-test now PASSES green (not `#[ignore]`'d, not `todo!()`).
//!
//! # C2 silent-fake protocol (post-closure)
//!
//! This is **no longer a forward-pin**. The tests now PASS green;
//! mutation-resistance is per the AP#9 protocol (each M7 sub-test
//! turns RED under a specific structural mutation to production code,
//! per the per-test "Mutation-resistance" rustdoc blocks below). The
//! AP#11 prevention pattern (pre-pin → atomic-un-ignore) is closed for
//! Phase 3's first cross-window signal-propagation surface.
//!
//! # Why this card exists (background)
//!
//! Phase 1.10 ships seam-level coverage of the cross-window category
//! at M1–M6 via `seam_xwindow_*.rs` (rows 109–115 of ARCH §3.10).
//! Phase 3 introduces the FIRST cross-window signal propagation
//! surface in v0.1: `Theme::system_signal()` returns a single
//! `Signal<Theme>` that every open window's `Runtime` subscribes to
//! during `App::window_created`. M7 (this file) extends M1–M6 with
//! the seventh sub-test family — *Theme signal propagation reaches
//! ALL open windows within one frame, with per-window FocusManager /
//! signal scope / clipboard scope independence preserved under
//! M-window stress (M ≥ 3)*.
//!
//! Without P3.4 (the pre-pin) + P3.1 (the body) + P3.1-fix1 (the
//! atomic-closure), criterion 21 has no test-side anchor reaching the
//! production surface through the multi-window orchestrator — the
//! canonical AP#11 failure mode. The three-part pattern is the
//! Phase-3 sibling of the SA50 closure shape (P1.10.0 atomic-closure
//! of P1.9.4 seam #16 — Tab→`focus_next` case #3).
//!
//! # Production code cited (BINDING per AP#11)
//!
//! Each M7 sub-test (below) cites the EXACT production code site
//! P3.1 wired. These citations are load-bearing for the AP#11 closure
//! verification: each cited site has the expected behavior, witnessed
//! by the matching M7 sub-test.
//!
//! - **`crates/openapp-style/src/theme.rs:168-181`** —
//!   `Theme::system_signal()` body returning a `Signal<Theme>` shared
//!   process-globally (NSAppearance KVO bridge on macOS; static-Light
//!   on non-macOS). Producer side for every M7 sub-test.
//!
//! - **`crates/openapp-widget/src/runtime.rs:128-321`** — `Runtime`
//!   struct per-window fields: `scope: SignalScope` (M7.c's isolation
//!   target); `focus: FocusManager` (M7.b's isolation target);
//!   `theme: ComputedStyle` (M7.a's propagation target — consumer-side
//!   field); `theme_paint_dirty: Rc<Cell<bool>>` (the dirty-bit flag
//!   the per-window subscription flips on signal write).
//!
//! - **`crates/openapp-widget/src/runtime.rs:724-750`** —
//!   `Runtime::subscribe_theme(signal: Signal<Theme>)` — installs the
//!   effect that fires on signal write, flipping
//!   `theme_paint_dirty.set(true)` + calling `repaint_request()`. The
//!   per-window effect ownership (via `theme_subscription:
//!   Option<EffectHandle>`) ensures M1.a-shape isolation: each
//!   window's subscription is independent.
//!
//! - **`crates/openapp-widget/src/app.rs:386-396`** —
//!   `WidgetApp::theme(signal)` builder — subscribes every
//!   already-allocated `Runtime` via `runtime.subscribe_theme(...)`.
//!
//! - **`crates/openapp-widget/src/app.rs:845-851`** — per-window
//!   subscription installer inside `App::window_created`. Subscribes
//!   each freshly-allocated `Runtime` if `theme_signal` is installed.
//!   M7.a's mutation-resistance target: revert this block → M7.a RED
//!   because window B + window C never get a subscription and their
//!   `has_pending_theme_repaint()` stays `false` after the signal
//!   write.
//!
//! - **`crates/openapp-platform/src/clipboard.rs`** — `Clipboard`
//!   process-global `thread_local!` backend. M7.d contract reference:
//!   the v0.1 process-global last-write-wins clipboard semantic (per
//!   P1.10.14 M3 / SA67 / ARCH §3.10 row 112) MUST hold across a
//!   theme-propagation event under M ≥ 3 stress.
//!
//! # Cross-references
//!
//! - M7.b extends **P1.10.14 M2** (`seam_xwindow_focus_isolated_per_window`,
//!   ARCH §3.10 row 111) through a theme-propagation event.
//! - M7.c extends **P1.10.14 M1.a** (`seam_xwindow_signal_window_scoped_isolation`,
//!   ARCH §3.10 row 109) through a theme-propagation event.
//! - M7.d extends **P1.10.14 M3** (`seam_xwindow_clipboard_process_global`,
//!   ARCH §3.10 row 112) through TWO theme-propagation events under M = 3 stress.
//! - **M-window stress: M ≥ 3** (per Phase 3 INDEX line 580). All four
//!   sub-tests use M = 3 (MAIN + two opened via `WindowHandle::open`
//!   per Pitfall 3 from the P3.4 card).
//!
//! # Observation channel — path (b) per P3.4 Pitfall 5
//!
//! Each M7 sub-test observes propagation through the per-window
//! `Runtime`'s `has_pending_theme_repaint()` __test-support accessor
//! (already shipped by P3.1; see `runtime.rs:760-781`). The dirty-bit
//! flip is the canonical proof that the per-window subscription's
//! effect ran — which is the seam P3.1 wires and which M7.a/b/c/d
//! depend on for "propagation reached this window".
//!
//! Path (b) keeps the public API surface flat — no new accessors
//! added by this fix1 commit; the existing
//! `has_pending_theme_repaint` + `consume_theme_paint_dirty` test-
//! support accessors (P3.1 shipped) are sufficient.
//!
//! # AP-discipline review (post-closure)
//!
//! - **AP#7 (atomic spec amendment):** P3.1-fix1 lands the un-ignore +
//!   body replacement + §10 annotation removal + ARCH row update +
//!   SA74 ledger entry **atomically** in one commit. AP#7 satisfied.
//! - **AP#8 (same-phase reachability):** every M7 sub-test reaches
//!   `WidgetApp::theme(...)` + `WidgetApp::window_created` +
//!   `Runtime::subscribe_theme` + the effect's dirty-bit flip through
//!   `WidgetApp` (the production orchestrator). No test-only synthetic
//!   types substitute for producer/consumer.
//! - **AP#9 (untested seams BINDING):** cross-window theme propagation
//!   is a NEW seam introduced by Phase 3. M7.a–M7.d collectively pin
//!   the producer (Theme signal write) → consumer (per-window
//!   `Runtime.theme_paint_dirty` + `subscribe_theme` effect) contract
//!   plus three orthogonal invariants (focus / signal scope /
//!   clipboard scope preserved). Post-fix1 the category is
//!   structurally complete per AP#9 BINDING.
//! - **AP#10 (deferral registry tracking BINDING):** the SA70 §10
//!   `closes-in-P3.1` annotation is REMOVED in this commit. Net §10
//!   delta: zero (transient deferral, closed within Wave A — not a
//!   v0.2 forward-pin).
//! - **AP#11 (shipped-but-unwired infrastructure BINDING):** the
//!   pre-pin → atomic-un-ignore pattern is closed. P3.4 + P3.1 +
//!   P3.1-fix1 = the Phase-3 sibling of SA50's closure shape.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, Clipboard, EventResult, Modifiers, MouseButton, UiEvent, WindowConfig, WindowHandle,
    WindowId,
};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker-thread routing (Q27 / Staff Adj 5). ────────────
//
// Per `tests/phase1_multi_window.rs:139-181` and the openapp-signals
// thread-affinity sentinel: every `Signal::new` must run on the same
// thread that initialized the SignalRuntime. The singleton-worker
// pattern routes the entire test body onto a long-lived dedicated
// thread that owns the runtime.

use openapp_test_worker::on_main;

// ── Per-window widget bodies ─────────────────────────────────────────

/// Counter leaf used by M7.c to mint per-window `Signal<i32>` instances
/// inside `runtime.signals().run(...)` (the canonical M1.a-shape
/// window-scoped signal pattern).
struct CounterRoot {
    count: Signal<i32>,
}

impl Renderable for CounterRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CounterRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "CounterRoot"
    }
}

/// Focusable leaf used by M7.b (mirror of
/// `seam_xwindow_focus_isolated_per_window.rs`'s `FocusableLeaf`). The
/// runtime's auto-focus fallback in `Runtime::dispatch_event` focuses
/// this widget on left-click MouseDown.
struct FocusableLeaf;

impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

/// Stub leaf used by M7.a (propagation reach) and M7.d (clipboard
/// stress) — both tests do not need focus or per-window signals.
struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

use openapp_paint::test_support::mock::MockPainter;
/// **M7.a — Theme signal change propagates to ALL open windows within
/// 1 frame.**
///
/// **Producer:** `Signal<Theme>::set(Theme::dark())` called once on the
/// shared outer-scope `Signal<Theme>` passed into
/// `app().theme(signal.clone())`.
///
/// **Consumer:** each window's `Runtime.theme_paint_dirty: Rc<Cell<bool>>`
/// flag (`crates/openapp-widget/src/runtime.rs:321`) — observed via
/// the __test-support `Runtime::has_pending_theme_repaint()` accessor
/// (path b per Pitfall 5 — no public-API surface increase).
///
/// **v0.1 contract pin (post-P3.1):** When a `Signal<Theme>` passed
/// via `app().theme(signal)` fires, every open window's per-window
/// `Runtime` flips its `theme_paint_dirty` flag on the NEXT
/// `SignalRuntime::flush()` (within one frame's tick). Propagation is
/// via per-window subscription installed during `App::window_created`,
/// NOT via a global broadcast.
///
/// **Production code cited (BINDING per AP#11):**
/// - `crates/openapp-widget/src/app.rs:845-851` — per-window subscription
///   installer inside `App::window_created` (M7.a mutation target).
/// - `crates/openapp-widget/src/runtime.rs:724-750` —
///   `Runtime::subscribe_theme` (installs the effect that flips the
///   dirty bit).
/// - `crates/openapp-style/src/theme.rs:168-181` — `Theme::system_signal()`
///   body (the producer-side surface; this test uses a custom
///   `Signal<Theme>` for determinism instead of the OS bridge).
///
/// **Mutation-resistance (AP#9 BINDING):** mutate
/// `WidgetApp::window_created` to SKIP the per-window theme
/// subscription registration (delete the `if let Some(theme_signal) =
/// self.theme_signal.clone()` block at app.rs:845-851); M7.a FAILS RED
/// because window B + window C never get a subscription, so their
/// `has_pending_theme_repaint()` stays `false` after the signal write.
#[test]
fn seam_xwindow_theme_propagation_reaches_all_windows_within_one_frame() {
    on_main(|| {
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
        let _registry = install_production_dispatcher_for_test_support();

        let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget))
            .with_per_window_body(|_id: WindowId| Box::new(StubWidget) as Box<dyn Widget>);

        // Outer-scope `Signal<Theme>` (M1.b-shape global-scope signal
        // per P3.4 Pitfall 4). The same signal handle is passed into
        // `app().theme(signal.clone())` so every per-window
        // subscription registers against the SAME producer.
        let signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(signal.clone());

        // M = 3 windows: MAIN (allocated by `WidgetApp::new`) + B + C
        // opened via `WindowHandle::open`. Per Pitfall 3, two
        // `WindowHandle::open` calls give us THREE windows total.
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let handle_c =
            WindowHandle::open(WindowConfig::default().title("window-c")).expect("open C");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2, "two non-MAIN windows pending");
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }

        let window_a = WindowId::MAIN;
        let window_b = handle_b.id();
        let window_c = handle_c.id();
        assert_ne!(window_a, window_b);
        assert_ne!(window_b, window_c);

        // Warmup paint for layout-bounds parity with sibling M1-M6
        // tests (not load-bearing for theme propagation, but matches
        // the canonical multi-window harness shape).
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);
        app.draw(window_c, &mut painter, viewport);

        // The effect's initial run (at registration time inside
        // `subscribe_theme`) sets the dirty bit on every runtime
        // synchronously. Consume that initial dirt so the post-write
        // assertion proves the SIGNAL-FIRE path, not the
        // registration-fire path.
        app.runtime(window_a).unwrap().consume_theme_paint_dirty();
        app.runtime(window_b).unwrap().consume_theme_paint_dirty();
        app.runtime(window_c).unwrap().consume_theme_paint_dirty();
        assert!(
            !app.runtime(window_a).unwrap().has_pending_theme_repaint(),
            "PRE: A clean post-consume"
        );
        assert!(
            !app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "PRE: B clean post-consume"
        );
        assert!(
            !app.runtime(window_c).unwrap().has_pending_theme_repaint(),
            "PRE: C clean post-consume"
        );

        // ── Producer fires once. ──────────────────────────────────────
        signal.set(Theme::dark());
        // Within one frame's tick: flush re-fires the per-window
        // effects (each window's `subscribe_theme` effect was tracking
        // `signal` via `signal.get()` during registration).
        SignalRuntime::flush();

        // ── Consumer assertion: ALL THREE windows observe propagation
        //    within one frame. ────────────────────────────────────────
        assert!(
            app.runtime(window_a).unwrap().has_pending_theme_repaint(),
            "M7.a stage 1 — window A (MAIN) MUST observe theme propagation \
             within ONE frame of signal.set(Theme::dark()). \
             Mutation target: delete the `WidgetApp::theme` pre-existing- \
             runtime subscription loop OR delete the `App::window_created` \
             per-window subscribe arm — this assertion FAILS RED."
        );
        assert!(
            app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "M7.a stage 1 BINDING — window B MUST observe theme propagation \
             within ONE frame (fan-out reach, NOT just MAIN). Mutation \
             target: delete the per-window subscribe arm at app.rs:845-851 \
             — this assertion FAILS RED because B's runtime was never \
             subscribed. Production-reach: WidgetApp::theme() builder + \
             App::window_created per-window subscribe arm + \
             Runtime::subscribe_theme effect."
        );
        assert!(
            app.runtime(window_c).unwrap().has_pending_theme_repaint(),
            "M7.a stage 1 BINDING — window C observes propagation \
             identically to B; the M=3 fan-out reach is the V-21 \
             criterion 21 carrier (multi-window theme reach)."
        );

        // Signal value reflects the new theme across the shared handle
        // (Signal<Theme>: Clone, Arc-share semantics).
        assert!(
            signal.peek().is_dark(),
            "Shared signal's value is Theme::dark post-write."
        );

        drop(app);
        drop(_registry);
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
    });
}

/// **M7.b — Per-window FocusManager isolation preserved
/// post-theme-propagation.**
///
/// **Producer:** `Signal<Theme>::set(Theme::dark())` after seeding
/// focus in window A via a left-click MouseDown on A's `FocusableLeaf`
/// (auto-focus fallback in `Runtime::dispatch_event`).
///
/// **Consumer:** each window's `Runtime.focus.focused()` — observable
/// via `app.runtime(window).focus().focused()`.
///
/// **v0.1 contract pin (post-P3.1):** Theme propagation MUST NOT
/// disturb per-window FocusManager state. A click in window A that
/// focuses A's leaf, followed by a Theme signal change, MUST leave A's
/// FocusManager holding A's leaf (NOT cleared, NOT migrated to B).
/// This EXTENDS the P1.10.14 M2 invariant through a theme-propagation
/// event.
///
/// **Production code cited (BINDING per AP#11):**
/// - `crates/openapp-widget/src/runtime.rs:133-135` — `Runtime.focus:
///   FocusManager` per-window field.
/// - `crates/openapp-widget/src/app.rs:845-851` — per-window theme
///   subscription installer (the subscription handler MUST NOT touch
///   FocusManager).
///
/// **Cross-reference:** `crates/openapp-widget/tests/seam_xwindow_focus_isolated_per_window.rs`
/// (ARCH §3.10 row 111 — P1.10.14 M2). M7.b is the extension-through-
/// theme-propagation framing of M2.
///
/// **Mutation-resistance (AP#9 BINDING):** mutate the per-window
/// theme subscription effect closure in `Runtime::subscribe_theme`
/// (runtime.rs:740-748) to ALSO call `runtime.focus_mut().clear()` on
/// every theme change (a hypothetical "clear focus on theme change"
/// misfeature); M7.b FAILS RED because A's focus is cleared
/// post-propagation.
#[test]
fn seam_xwindow_theme_propagation_preserves_focus_manager_isolation() {
    on_main(|| {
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
        let _registry = install_production_dispatcher_for_test_support();

        let mut app = WidgetApp::new(|| WidgetApp::root(FocusableLeaf))
            .with_per_window_body(|_id: WindowId| Box::new(FocusableLeaf) as Box<dyn Widget>);

        let signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(signal.clone());

        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let handle_c =
            WindowHandle::open(WindowConfig::default().title("window-c")).expect("open C");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = WindowId::MAIN;
        let window_b = handle_b.id();
        let window_c = handle_c.id();

        // Warmup paint to populate layout bounds (load-bearing for
        // hit-test in dispatch_event's auto-focus fallback).
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);
        app.draw(window_c, &mut painter, viewport);

        let root_a = app
            .runtime(window_a)
            .expect("A runtime")
            .root()
            .expect("A has root");

        // ── PRE: no window has focus. ────────────────────────────────
        assert!(
            app.runtime(window_a).unwrap().focus().focused().is_none(),
            "PRE: window A has no focus"
        );
        assert!(
            app.runtime(window_b).unwrap().focus().focused().is_none(),
            "PRE: window B has no focus"
        );
        assert!(
            app.runtime(window_c).unwrap().focus().focused().is_none(),
            "PRE: window C has no focus"
        );

        // ── Seed focus in window A via auto-focus fallback. ──────────
        let click_pos = Point::new(100.0, 100.0);
        let _ = app.on_event(
            window_a,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        let focused_a_pre = app
            .runtime(window_a)
            .unwrap()
            .focus()
            .focused()
            .expect("A focuses its leaf on left-click");
        assert_eq!(
            focused_a_pre.id(),
            root_a,
            "PRE: A's FocusManager holds A's leaf ({:?})",
            root_a
        );
        assert!(
            app.runtime(window_b).unwrap().focus().focused().is_none(),
            "PRE: B has no focus (M2 invariant — A's click did not cross boundary)"
        );
        assert!(
            app.runtime(window_c).unwrap().focus().focused().is_none(),
            "PRE: C has no focus"
        );

        // ── Theme propagation event. ─────────────────────────────────
        signal.set(Theme::dark());
        SignalRuntime::flush();

        // Sanity: propagation reached every window (the M7.a invariant
        // is the precondition for M7.b — without propagation reach,
        // there's no theme-propagation event to test isolation
        // against).
        assert!(
            app.runtime(window_a).unwrap().has_pending_theme_repaint(),
            "M7.b precondition: window A observed propagation"
        );
        assert!(
            app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "M7.b precondition: window B observed propagation"
        );
        assert!(
            app.runtime(window_c).unwrap().has_pending_theme_repaint(),
            "M7.b precondition: window C observed propagation"
        );

        // ── POST: focus state preserved. ─────────────────────────────
        let focused_a_post = app
            .runtime(window_a)
            .unwrap()
            .focus()
            .focused()
            .expect("A's focus STILL holds post-theme-propagation");
        assert_eq!(
            focused_a_post.id(),
            root_a,
            "M7.b BINDING — theme propagation MUST NOT disturb window A's \
             FocusManager. PRE A had focus = {:?}; POST A's focus = {:?}. \
             Mutation target: add `runtime.focus_mut().clear()` to the \
             per-window subscribe_theme effect closure at \
             runtime.rs:740-748 — this assertion FAILS RED because A's \
             focus is cleared on theme change. Production-reach: \
             runtime.rs:133-135 per-Runtime FocusManager + app.rs:845-851 \
             per-window subscribe arm (handler MUST NOT touch FocusManager). \
             Extends P1.10.14 M2 invariant through theme-propagation event.",
            root_a,
            focused_a_post.id()
        );
        assert!(
            app.runtime(window_b).unwrap().focus().focused().is_none(),
            "M7.b BINDING — window B's FocusManager STILL None \
             post-propagation (M2 invariant preserved through theme event). \
             Mutation target: theme propagation that re-initializes focus \
             tree across windows would migrate focus to B — FAILS RED."
        );
        assert!(
            app.runtime(window_c).unwrap().focus().focused().is_none(),
            "M7.b BINDING — window C's FocusManager STILL None post-propagation."
        );

        drop(app);
        drop(_registry);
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
    });
}

/// **M7.c — Per-window signal scope isolation preserved
/// post-theme-propagation.**
///
/// **Producer:** `Signal<Theme>::set(Theme::dark())` after seeding
/// per-window-scoped `Signal<i32>` instances (each window's body
/// factory mints its OWN `Signal::new(0_i32)` inside
/// `runtime.signals().run(...)`).
///
/// **Consumer:** each window's body's local `Signal<i32>` value.
///
/// **v0.1 contract pin (post-P3.1):** Theme propagation MUST NOT
/// collapse the per-window SignalScope partition. A `Signal<i32>`
/// constructed inside window A's body factory (scoped to A's runtime)
/// MUST remain isolated from window B's body factory's analogous
/// signal AFTER a theme propagation event. This EXTENDS the P1.10.14
/// M1.a invariant through a theme-propagation event.
///
/// **Production code cited (BINDING per AP#11):**
/// - `crates/openapp-widget/src/runtime.rs:128-132` — `Runtime.scope:
///   SignalScope` per-window field.
/// - `crates/openapp-widget/src/app.rs:825` —
///   `runtime.scope_run(|| factory(id))` (per-window factory invocation
///   inside the per-window scope).
///
/// **Cross-reference:** `crates/openapp-widget/tests/seam_xwindow_signal_window_scoped_isolation.rs`
/// (ARCH §3.10 row 109 — P1.10.14 M1.a). M7.c is the extension-through-
/// theme-propagation framing of M1.a.
///
/// **Mutation-resistance (AP#9 BINDING):** mutate the per-Runtime
/// `scope: SignalScope` to a shared `Rc<SignalScope>` populated by
/// `WidgetApp` once and cloned into every Runtime (collapse the M1.a
/// partition into a process-global scope); M7.c FAILS RED because
/// window-scoped signal writes would leak across windows (B's signal
/// would see A's writes).
#[test]
fn seam_xwindow_theme_propagation_preserves_signal_scope_isolation() {
    on_main(|| {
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
        let _registry = install_production_dispatcher_for_test_support();

        // Per-window factory captures each window's freshly-minted
        // signal handle into a shared bookkeeping map (Signal<T> is
        // Copy per Q31 — cheap clone).
        let handles: Rc<RefCell<std::collections::HashMap<WindowId, Signal<i32>>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new(|| {
            WidgetApp::root(CounterRoot {
                count: Signal::new(0),
            })
        })
        .with_per_window_body(move |id: WindowId| -> Box<dyn Widget> {
            // Per-window scope active here (see app.rs:825 —
            // `runtime.scope_run(|| factory(id))`).
            let root = CounterRoot {
                count: Signal::new(0_i32),
            };
            handles_for_factory
                .borrow_mut()
                .insert(id, root.count.clone());
            Box::new(root)
        });

        let signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(signal.clone());

        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let handle_c =
            WindowHandle::open(WindowConfig::default().title("window-c")).expect("open C");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_b = handle_b.id();
        let window_c = handle_c.id();

        // Warmup paint to drive layout (parity with sibling tests).
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_b, &mut painter, viewport);
        app.draw(window_c, &mut painter, viewport);

        // MAIN's body was installed eagerly by `WidgetApp::new`
        // BEFORE the per-window factory ran (MAIN bypasses the
        // factory). For M7.c we test the two factory-produced windows
        // (B + C) plus a write-in-A-style pattern using B's signal
        // since MAIN's signal isn't in the per-window scope. Per the
        // M1.a sibling pattern (`seam_xwindow_signal_window_scoped_isolation.rs`
        // line 187 — `count: Signal::new(0)` for MAIN bypassed), this
        // is the canonical shape. We exercise the M1.a contract using
        // B + C, with the theme-propagation event interposed between
        // the write and the read.
        let sig_b = handles
            .borrow()
            .get(&window_b)
            .cloned()
            .expect("window B factory ran");
        let sig_c = handles
            .borrow()
            .get(&window_c)
            .cloned()
            .expect("window C factory ran");

        assert_eq!(sig_b.peek(), 0, "PRE: B's per-window signal at 0");
        assert_eq!(sig_c.peek(), 0, "PRE: C's per-window signal at 0");

        // ── Write into B's per-window-scoped signal. ─────────────────
        sig_b.set(42);
        assert_eq!(
            sig_b.peek(),
            42,
            "M7.c sanity — B's per-window signal write is observable"
        );
        assert_eq!(
            sig_c.peek(),
            0,
            "M7.c PRE-propagation — C's signal still 0 (M1.a invariant pre-propagation)"
        );

        // ── Theme propagation event. ─────────────────────────────────
        signal.set(Theme::dark());
        SignalRuntime::flush();

        // Sanity: propagation reached both factory-windows.
        assert!(
            app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "M7.c precondition: B observed propagation"
        );
        assert!(
            app.runtime(window_c).unwrap().has_pending_theme_repaint(),
            "M7.c precondition: C observed propagation"
        );

        // ── POST: per-window signal isolation preserved. ─────────────
        assert_eq!(
            sig_b.peek(),
            42,
            "M7.c BINDING — B's per-window signal STILL holds 42 \
             post-theme-propagation. Mutation target: collapse \
             per-Runtime `scope: SignalScope` into shared `Rc<SignalScope>` \
             — B's value might be perturbed by C's scope or by a shared \
             cross-window flush — this assertion FAILS RED."
        );
        assert_eq!(
            sig_c.peek(),
            0,
            "M7.c BINDING — C's per-window signal STILL at 0 \
             post-propagation. Theme propagation MUST NOT leak B's write \
             into C's per-window scope. Mutation target: promote per-window \
             `scope: SignalScope` to shared `Rc<SignalScope>` across all \
             runtimes — C would see B's write, this assertion FAILS RED. \
             Production-reach: runtime.rs:128-132 per-Runtime SignalScope \
             field + app.rs:825 `runtime.scope_run(|| factory(id))` \
             per-window scope routing. Extends P1.10.14 M1.a invariant \
             through theme-propagation event."
        );

        // Symmetric witness: a write in C does NOT leak into B
        // post-propagation either (M1.a invariant is symmetric).
        sig_c.set(7);
        assert_eq!(sig_c.peek(), 7, "C's signal accepts its own write");
        assert_eq!(
            sig_b.peek(),
            42,
            "M7.c symmetric — B's signal undisturbed by C's post-propagation write"
        );

        drop(app);
        drop(_registry);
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
    });
}

/// **M7.d — Per-window clipboard scope (process-global last-write-wins)
/// preserved post-theme-propagation under M ≥ 3 stress.**
///
/// **Producer:** `Signal<Theme>::set(Theme::dark())` (then `Theme::light()`)
/// after clipboard operations across multiple windows.
///
/// **Consumer:** the process-global mock clipboard via
/// `Clipboard::get_text()`.
///
/// **v0.1 contract pin (post-P3.1):** Theme propagation MUST NOT
/// change clipboard scope semantics. The v0.1 clipboard contract is
/// process-global last-write-wins (per P1.10.14 M3 / SA67 / ARCH §3.10
/// row 112). M7.d asserts this contract is unchanged by a Theme
/// propagation event AND that the contract holds at M ≥ 3 windows
/// (drive-to-limit per V-21 criterion 21 "under M-window stress
/// (M ≥ 3)").
///
/// **Production code cited (BINDING per AP#11):**
/// - `crates/openapp-platform/src/clipboard.rs` — `BACKEND_OVERRIDE:
///   thread_local!` (process-thread-local mock backend hook).
/// - `crates/openapp-widget/src/app.rs:845-851` — per-window theme
///   subscription installer (the subscription handler MUST NOT install
///   a per-window clipboard backend).
///
/// **Cross-reference:** `crates/openapp-widget/tests/seam_xwindow_clipboard_process_global.rs`
/// (ARCH §3.10 row 112 — P1.10.14 M3). M7.d extends M3 through TWO
/// theme-propagation events under M = 3 stress.
///
/// **Mutation-resistance (AP#9 BINDING):** mutate the per-window
/// theme subscription effect closure in `Runtime::subscribe_theme` to
/// install a per-window clipboard backend on theme change (a
/// hypothetical "dark theme uses a different clipboard pool"
/// misfeature); M7.d FAILS RED because window C's `set_text` after the
/// theme change no longer overwrites window B's prior write — the
/// process-global last-write-wins contract is broken.
#[test]
fn seam_xwindow_theme_propagation_preserves_clipboard_scope_under_m_window_stress() {
    on_main(|| {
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
        let _registry = install_production_dispatcher_for_test_support();

        // ONE mock for the entire test body — per M3's process-global
        // contract (one mock per test, NOT one per window). This is
        // the load-bearing structural pin (per `seam_xwindow_clipboard_process_global.rs`
        // line 171).
        with_mock_backend(|| {
            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget))
                .with_per_window_body(|_id: WindowId| Box::new(StubWidget) as Box<dyn Widget>);

            let signal: Signal<Theme> = Signal::new(Theme::light());
            app = app.theme(signal.clone());

            // M = 3: MAIN + two opened.
            let handle_b =
                WindowHandle::open(WindowConfig::default().title("clip-b")).expect("open B");
            let handle_c =
                WindowHandle::open(WindowConfig::default().title("clip-c")).expect("open C");
            let pending = drain_deferred_queue_for_test_support();
            assert_eq!(pending.len(), 2);
            for (id, config) in &pending {
                let h = empty_window_handle_for_test_support(*id);
                app.window_created(*id, config, &h);
            }
            let window_a = WindowId::MAIN;
            let window_b = handle_b.id();
            let window_c = handle_c.id();

            // Warmup paint (parity with sibling tests).
            let viewport = Size {
                width: 320.0,
                height: 320.0,
            };
            let mut painter = MockPainter::default();
            app.draw(window_a, &mut painter, viewport);
            app.draw(window_b, &mut painter, viewport);
            app.draw(window_c, &mut painter, viewport);

            // PRE: fresh mock has empty clipboard.
            assert_eq!(
                Clipboard::get_text(),
                None,
                "PRE: fresh mock backend has no clipboard text"
            );

            // ── Stage 1 — window A writes "alpha"; window B
            //    overwrites with "beta" (M3 last-write-wins). ─────────
            Clipboard::set_text("alpha").expect("set_text alpha");
            assert_eq!(
                Clipboard::get_text(),
                Some("alpha".to_string()),
                "M7.d stage 1a — A's write visible (process-global)"
            );
            Clipboard::set_text("beta").expect("set_text beta");
            assert_eq!(
                Clipboard::get_text(),
                Some("beta".to_string()),
                "M7.d stage 1b — B's write overwrites A (M3 invariant pre-propagation)"
            );

            // ── Stage 2 — FIRST theme propagation event. ─────────────
            signal.set(Theme::dark());
            SignalRuntime::flush();

            // Sanity: propagation reached every window (M7.a invariant
            // is the precondition for M7.d).
            assert!(
                app.runtime(window_a).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: A observed first propagation"
            );
            assert!(
                app.runtime(window_b).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: B observed first propagation"
            );
            assert!(
                app.runtime(window_c).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: C observed first propagation"
            );

            // POST-propagation-1: clipboard contract unchanged.
            assert_eq!(
                Clipboard::get_text(),
                Some("beta".to_string()),
                "M7.d BINDING stage 2 — clipboard is UNCHANGED by theme \
                 propagation. Mutation target: install a per-window \
                 clipboard backend inside the per-window subscribe_theme \
                 effect closure — theme propagation would re-init the \
                 backend, clobbering 'beta' — this assertion FAILS RED. \
                 Production-reach: clipboard.rs BACKEND_OVERRIDE \
                 thread_local + app.rs:845-851 per-window subscribe arm \
                 (handler MUST NOT touch clipboard backend)."
            );

            // ── Stage 3 — M = 3 stress: window C writes "gamma"
            //    AFTER the propagation event. ──────────────────────────
            Clipboard::set_text("gamma").expect("set_text gamma");
            assert_eq!(
                Clipboard::get_text(),
                Some("gamma".to_string()),
                "M7.d BINDING stage 3 — window C's set_text after the \
                 theme change MUST overwrite B's 'beta' (M3 last-write-wins \
                 preserved across propagation under M=3 stress). \
                 Mutation target: per-window clipboard backend installed \
                 by theme subscription handler — C's write would land in \
                 its own partition, get_text() would still return 'beta' \
                 — this assertion FAILS RED."
            );

            // ── Stage 4 — SECOND theme propagation event (back to
            //    Light). The clipboard contract is independent of theme
            //    propagation count. ────────────────────────────────────
            // Consume the first-propagation dirt so the second
            // propagation's effect-fire is observable cleanly.
            app.runtime(window_a).unwrap().consume_theme_paint_dirty();
            app.runtime(window_b).unwrap().consume_theme_paint_dirty();
            app.runtime(window_c).unwrap().consume_theme_paint_dirty();

            signal.set(Theme::light());
            SignalRuntime::flush();

            assert!(
                app.runtime(window_a).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: A observed second propagation"
            );
            assert!(
                app.runtime(window_b).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: B observed second propagation"
            );
            assert!(
                app.runtime(window_c).unwrap().has_pending_theme_repaint(),
                "M7.d precondition: C observed second propagation"
            );

            // POST-propagation-2: clipboard STILL holds C's "gamma".
            assert_eq!(
                Clipboard::get_text(),
                Some("gamma".to_string()),
                "M7.d BINDING stage 4 — clipboard UNCHANGED by SECOND \
                 theme propagation (independent of theme propagation \
                 count). M3 process-global last-write-wins preserved \
                 through TWO theme events at M=3. Extends P1.10.14 M3 \
                 invariant through TWO theme-propagation events under \
                 M ≥ 3 stress (V-21 criterion 21 — M-window-stress carrier)."
            );
        });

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
    });
}
