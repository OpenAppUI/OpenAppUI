//! **phase5.6 RS-5 — Tier-1 behavioral witness for the reactive WINDOW size
//! surface (5 arms).**
//!
//! ## What this file pins
//!
//! The end-to-end behavioral contract of the reactive-window-size feature: a
//! window resize reaches an app-facing reactive `Signal<Size>` **once per real
//! change** (NOT per tick), the `SizeClass` breakpoint helper fires **once per
//! threshold crossing**, two windows carry **independent** size signals, and an
//! occluded → resumed window still publishes its size with **one publish per
//! tick** (no catch-up storm) and no panic.
//!
//! ## Why behavioral + why this file is the AP#15 gate
//!
//! The companion source-presence witness
//! (`crates/openapp-platform/tests/misc_4/spec_red_window_size_signal_api.rs`, owned /
//! greened by RS-3) pins that the symbols *exist*. This file pins that they
//! *behave* — specifically that the producer-side `peek() != vp` dedup at the
//! `Runtime::tick` write site is load-bearing. The **no-spurious-fire** arm
//! (Arm 2) is the band-aid-immune linchpin: it asserts the real `Signal<Size>`
//! **set-count** observed by a live subscriber, not a structural proxy. A
//! band-aid that wrote the signal *unconditionally every tick* would satisfy a
//! "symbol exists" check but fails Arm 2, because the signals layer never
//! equate-skips `Signal::set` — an unguarded write fires the subscriber every
//! tick and the count is non-zero. The only implementation that greens Arm 2 is
//! the genuine producer-side dedup `if peek() != vp { set(vp) }`.
//!
//! ## Observation surface (why the registry facade, not the scope-bound signal)
//!
//! `Runtime::tick` writes TWO change-guarded sinks on a real viewport change:
//!   1. the scope-bound `self.window_size` signal, read by the ambient
//!      `openapp_widget::window_size()` *inside* a `Runtime::scope_run` body;
//!   2. the per-`WindowId` platform facade
//!      (`openapp_platform::window_size_registry`), read by the PUBLIC
//!      `WindowHandle::window_size_signal()` / `window_size_for(id)`.
//! Both are guarded by the SAME `peek() != vp` test, so either observes the
//! producer-side dedup. This file observes the **public facade** for Arms
//! 1/2/3/4/5 (it is the cross-crate, scope-free public surface and is keyed by
//! `WindowId`, which Arm 4's isolation needs) and additionally cross-checks the
//! **ambient** `window_size()` from inside `scope_run` in Arm 1.
//!
//! ## Thread-affinity (`on_main`)
//!
//! Signals are thread-affine — a fresh cargo OS thread touching the runtime
//! panics at `assert_main_thread` (`task_7cb0d392`). Every `#[test]` body
//! funnels through the `on_main` singleton-worker serializer (precedent
//! `tests/seam_wall_clock_long_idle_resumption.rs:104-135` /
//! `openapp_platform::find_bar::tests_support::on_main`). NO assertion logic
//! runs on the cargo thread.
//!
//! ## AP#18 revert-replay (mutation target stated per arm)
//!
//! Each arm's rustdoc names the exact production mutation that turns it RED.
//! The maker verifies RED-for-the-stated-reason then GREEN-against-the-landed-
//! producer.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::window_size_registry::{
    unregister_window, window_size_for, WindowSizeHandle,
};
use openapp_platform::WindowId;
use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal};
use openapp_widget::{window_size, PaintCtx, Renderable, Runtime, SizeClass, Widget};

// ─── Singleton-worker harness (signals are thread-affine — task_7cb0d392) ────

use openapp_test_worker::on_main;

// ─── Minimal probe widget (size observation is via the signal, not the widget)

struct SizeProbe {
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for SizeProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SizeProbe {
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
}

// ─── Null painter ────────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ─── Fixtures ────────────────────────────────────────────────────────────────

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero window id"))
}

fn build_runtime(window_id: WindowId) -> Runtime {
    let mut runtime = Runtime::new(window_id);
    let probe = SizeProbe {
        _children: RefCell::new(Vec::new()),
    };
    let (id, _h) = runtime.arena_mut().insert(Box::new(probe));
    runtime.set_root(id);
    runtime
}

fn sz(width: f32, height: f32) -> Size {
    Size { width, height }
}

/// A live subscriber that increments a shared counter every time the observed
/// `Signal<Size>` fires. `effect()` runs ONCE at registration to capture its
/// dep set, so a fresh subscriber sits at count 1 immediately; the test reads
/// that baseline and asserts the *delta* against subsequent producer writes.
/// The `EffectHandle` MUST be kept alive (effects are scope-owned and otherwise
/// swept) — the caller holds it for the test duration.
fn subscribe_count(size_handle: WindowSizeHandle) -> (Rc<Cell<usize>>, EffectHandle) {
    let count = Rc::new(Cell::new(0_usize));
    let c = Rc::clone(&count);
    let handle = guarded_effect(move || {
        // Subscribing read — `WindowSizeHandle::get` records the backing cell as
        // a dependency (C-9) so a mirror-write re-runs this effect. The handle
        // also keeps its facade cell alive for the effect's lifetime.
        let _ = size_handle.get();
        c.set(c.get() + 1);
    });
    (count, handle)
}

// ─── Arm 1 — resize FIRES ────────────────────────────────────────────────────

/// **Arm 1 — a changed viewport publishes the new size to the reactive
/// `Signal<Size>`.**
///
/// After a tick that carries a *changed* viewport, both the public facade
/// (`window_size_for(id)`) and the ambient `window_size()` (read inside
/// `Runtime::scope_run`) report the new size.
///
/// AP#18 mutation target: drop the `self.window_size.set(vp)` /
/// `write_window_size(self.window_id, vp)` writes inside the `peek() != vp`
/// guard at the `Runtime::tick` producer (`runtime.rs:8379`) → the facade /
/// ambient signal stays at its seed (`Size::default()`) → this arm goes RED.
#[test]
fn seam_window_size_arm1_resize_fires() {
    on_main(|| {
        let id = win(0x5501);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        let new_size = sz(1280.0, 720.0);
        runtime.tick(&[], new_size, &mut painter);

        // PUBLIC facade observes the changed viewport.
        let facade = window_size_for(id);
        assert_eq!(
            facade.peek(),
            new_size,
            "Arm 1: a changed viewport must publish the new size to the public \
             window_size facade; got {:?}, expected {:?}.",
            facade.peek(),
            new_size
        );

        // Ambient window_size() (inside the per-window scope) observes the same
        // change — the scope-bound signal the producer writes alongside the
        // facade.
        let ambient = runtime.scope_run(|| window_size().peek());
        assert_eq!(
            ambient, new_size,
            "Arm 1: the ambient window_size() must report the changed viewport \
             from inside Runtime::scope_run; got {ambient:?}, expected \
             {new_size:?}."
        );

        unregister_window(id);
    });
}

// ─── Arm 2 — NO SPURIOUS FIRE on unchanged size (the load-bearing linchpin) ──

/// **Arm 2 — the producer-side `peek() != vp` dedup means N ticks carrying the
/// SAME size fire the subscriber ZERO additional times.**
///
/// THE band-aid-immune arm. A live `effect` subscriber counts every fire of the
/// per-window `Signal<Size>`. After establishing the size once, we drive many
/// ticks that all carry the *same* viewport and assert the subscriber count is
/// UNCHANGED — i.e. zero spurious fires. The signals layer never equate-skips
/// `Signal::set`, so the ONLY thing preventing a fire every tick (~60×/s) is the
/// producer-side guard.
///
/// AP#18 mutation target: remove the `if self.window_size.peek() != viewport`
/// guard at the `Runtime::tick` producer (`runtime.rs:8379`) so the size is
/// `set` unconditionally every tick → every idle tick re-fires the subscriber →
/// the count climbs by N over N idle ticks → this arm goes RED. (An
/// unconditional-write band-aid that would false-green a source-presence check
/// fails HERE.)
#[test]
fn seam_window_size_arm2_no_spurious_fire_on_unchanged_size() {
    on_main(|| {
        let id = win(0x5502);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        let steady = sz(900.0, 600.0);

        // Establish the size with ONE changed-viewport tick (this legitimately
        // fires the subscriber once — a real change).
        runtime.tick(&[], steady, &mut painter);

        // Subscribe AFTER the size is established so the baseline reflects the
        // steady state. The effect runs once at registration (count → 1).
        let (count, _h) = subscribe_count(window_size_for(id));
        let baseline = count.get();
        assert_eq!(
            baseline, 1,
            "Arm 2 setup: a fresh effect runs once at registration (count → 1); \
             got {baseline}."
        );

        // Drive 30 idle ticks ALL carrying the same `steady` viewport. With the
        // producer-side dedup, none re-`set`s the signal, so the subscriber
        // never re-fires.
        for _ in 0..30 {
            runtime.tick(&[], steady, &mut painter);
        }

        let after = count.get();
        assert_eq!(
            after, baseline,
            "Arm 2 (LINCHPIN): 30 ticks carrying the SAME viewport must fire the \
             window_size subscriber ZERO additional times (producer-side \
             `peek() != vp` dedup). Got {after} fires (baseline {baseline}); a \
             non-zero delta means the producer `set`s unconditionally — the \
             exact spurious-fire this arm pins. Removing the guard (AP#18) \
             climbs this to {baseline} + 30."
        );

        unregister_window(id);
    });
}

// ─── Arm 3 — breakpoint transition (once per crossing + boundary sub-cases) ──

/// **Arm 3 — the breakpoint derivation fires exactly once across a threshold
/// crossing, and reports the correct variant at the `599/600` and `839/840`
/// boundaries.**
///
/// The breakpoint mechanism is `derived(|| SizeClass::classify(size.get()))`;
/// the `derived` `PartialEq` memo collapses every same-class pixel change to NO
/// downstream fire — so dragging a window across many widths that stay in one
/// class fires the class subscriber zero times after entry, and crossing a
/// threshold fires it exactly once. The boundary sub-cases pin the left-closed
/// thresholds (`<600` Compact / `600–840` Medium / `≥840` Expanded).
///
/// **Why `derived` over the facade, not the ambient `size_class()` for the
/// counter.** `size_class()`'s `derived` body re-reads the AMBIENT
/// `window_size()`, which resolves only while a window-size scope is on the TLS
/// stack (`scope_run` / event dispatch). A standalone effect that recomputes
/// during a bare `Runtime::tick`'s `flush_signals` (no event, no scope) would
/// call `window_size()` outside any scope and panic. So the once-per-crossing
/// COUNTER subscribes to a `derived` over the scope-free per-window FACADE
/// (`window_size_for(id)`) — exercising the SAME `SizeClass::classify` +
/// `derived`-memo mechanism the ambient `size_class()` is built from. The
/// ambient `size_class()` is additionally snapshot-asserted inside `scope_run`
/// (a non-recomputing `peek`) so the real ambient accessor is exercised too.
///
/// AP#18 mutation target: flip a `<` to `<=` (or vice versa) at the
/// `SizeClass::classify` boundary ladder (`window_size.rs:112`/`:114`) → the
/// `600` or `840` boundary sub-case below reports the wrong variant → RED.
#[test]
fn seam_window_size_arm3_breakpoint_transition_once_per_crossing() {
    on_main(|| {
        let id = win(0x5503);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        // The class derivation over the scope-free per-window facade — exactly
        // `size_class()`'s composition (`derived` + `SizeClass::classify`) but
        // reading the facade signal so it recomputes safely during a bare tick's
        // flush. A counter effect observes the class signal; the `derived`
        // PartialEq memo means it fires once per breakpoint CROSSING.
        let facade = window_size_for(id);
        let cls_signal: ReadSignal<SizeClass> = derived(move || SizeClass::classify(facade.get()));
        let count = Rc::new(Cell::new(0_usize));
        let c = Rc::clone(&count);
        let cls_for_effect = cls_signal.clone();
        let _eff = guarded_effect(move || {
            let _ = cls_for_effect.get();
            c.set(c.get() + 1);
        });
        let baseline = count.get();
        assert_eq!(
            baseline, 1,
            "Arm 3 setup: effect runs once at registration."
        );

        // Start in Compact (580 < 600).
        runtime.tick(&[], sz(580.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Compact,
            "Arm 3: 580dp is Compact."
        );
        // The ambient window_size() resolves correctly inside the per-window
        // scope; classify it inline (the exact `size_class()` derivation body)
        // to exercise the real ambient accessor as a snapshot — WITHOUT leaving
        // a live `size_class()` derived behind. A persisted ambient `size_class()`
        // derived would be scope-owned and recompute during a LATER bare tick's
        // flush (no scope on the TLS stack) → `window_size()` would panic. The
        // facade-backed `cls_signal` above is the safe long-lived subscriber.
        let ambient_class = runtime.scope_run(|| SizeClass::classify(window_size().peek()));
        assert_eq!(
            ambient_class,
            SizeClass::Compact,
            "Arm 3: ambient window_size() inside scope_run classifies to Compact \
             at 580dp; got {ambient_class:?}."
        );
        let after_compact = count.get();

        // Stay in Compact across several intermediate widths — derived memo
        // collapses these: the class subscriber must NOT fire.
        for w in [560.0, 540.0, 599.0] {
            runtime.tick(&[], sz(w, 400.0), &mut painter);
        }
        assert_eq!(
            count.get(),
            after_compact,
            "Arm 3: widths that all stay in Compact must fire the class \
             subscriber ZERO additional times (derived PartialEq memo collapses \
             same-class pixel churn). Got {} (was {after_compact}).",
            count.get()
        );

        // Cross into Medium (700 ≥ 600). Exactly ONE fire for the crossing.
        runtime.tick(&[], sz(700.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Medium,
            "Arm 3: 700dp is Medium."
        );
        assert_eq!(
            count.get(),
            after_compact + 1,
            "Arm 3: crossing Compact→Medium must fire the class subscriber \
             EXACTLY once. Got {} (expected {} = pre-crossing + 1).",
            count.get(),
            after_compact + 1
        );

        // Boundary sub-cases — assert the classified variant at the four ratified
        // left-closed boundary widths (599/600 Compact→Medium; 839/840
        // Medium→Expanded). A `<`/`>=` boundary flip RED-flags one of these.
        runtime.tick(&[], sz(599.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Compact,
            "Arm 3 boundary: 599dp must be Compact (left-closed <600)."
        );
        runtime.tick(&[], sz(600.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Medium,
            "Arm 3 boundary: 600dp must be Medium (left-closed 600–840)."
        );
        runtime.tick(&[], sz(839.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Medium,
            "Arm 3 boundary: 839dp must be Medium."
        );
        runtime.tick(&[], sz(840.0, 400.0), &mut painter);
        assert_eq!(
            cls_signal.peek(),
            SizeClass::Expanded,
            "Arm 3 boundary: 840dp must be Expanded (left-closed ≥840)."
        );

        unregister_window(id);
    });
}

// ─── Arm 4 — multi-window isolation ──────────────────────────────────────────

/// **Arm 4 — two windows carry independent `window_size` signals; resizing one
/// does not perturb the other's value nor its subscriber count.**
///
/// Two `Runtime`s with DISTINCT `WindowId`s register distinct per-window facades
/// (one `Signal<Size>` per `Runtime` = one per window). Resizing window A leaves
/// window B's `window_size_for(id_b)` value and its `TestSubscriber` count
/// untouched.
///
/// AP#18 mutation target: collapse the per-window facade to a single
/// process-global `Signal<Size>` (e.g. key the registry by a constant instead of
/// `WindowId`, or share one signal across runtimes) → A's resize bleeds into B →
/// B's value changes and/or its subscriber count climbs → this arm goes RED.
#[test]
fn seam_window_size_arm4_multi_window_isolation() {
    on_main(|| {
        let id_a = win(0x5504_0A01);
        let id_b = win(0x5504_0B02);
        let mut rt_a = build_runtime(id_a);
        let mut rt_b = build_runtime(id_b);
        let mut painter = MockPainter::default();

        // Seed both windows at distinct sizes.
        let a0 = sz(500.0, 400.0);
        let b0 = sz(1000.0, 800.0);
        rt_a.tick(&[], a0, &mut painter);
        rt_b.tick(&[], b0, &mut painter);

        // Subscribe to window B AFTER it is seeded.
        let (b_count, _hb) = subscribe_count(window_size_for(id_b));
        let b_baseline = b_count.get();

        // Resize ONLY window A.
        let a1 = sz(700.0, 500.0);
        rt_a.tick(&[], a1, &mut painter);

        // Window A reflects its own resize.
        assert_eq!(
            window_size_for(id_a).peek(),
            a1,
            "Arm 4: window A's signal must reflect A's resize."
        );
        // Window B is untouched — value unchanged.
        assert_eq!(
            window_size_for(id_b).peek(),
            b0,
            "Arm 4 (ISOLATION): resizing window A must NOT change window B's \
             window_size value. Got {:?}, expected {:?} — a non-isolated \
             (process-global) signal would bleed A's size into B.",
            window_size_for(id_b).peek(),
            b0
        );
        // Window B is untouched — subscriber never re-fired.
        assert_eq!(
            b_count.get(),
            b_baseline,
            "Arm 4 (ISOLATION): resizing window A must NOT fire window B's \
             subscriber. Got {} fires (baseline {b_baseline}).",
            b_count.get()
        );

        unregister_window(id_a);
        unregister_window(id_b);
    });
}

// ─── Arm 5 — occlusion ───────────────────────────────────────────────────────

/// **Arm 5 — a runtime taken occluded and resumed still publishes its size on
/// the resume tick, exactly once per real change, with no panic.**
///
/// The producer write sits at the very TOP of `Runtime::tick`, change-guarded,
/// BEFORE any animation/power short-circuit — so it is occlusion-blind. A
/// runtime taken occluded (`set_occluded(true)`), driven across a gap, then
/// resumed to a *new* size publishes once (guard sees a change); resuming to the
/// *same* size publishes zero (guard sees no change). The catch-up-storm
/// contract (one tick = one publish regardless of the occluded gap) is the
/// sibling of the J3 long-idle pin.
///
/// AP#18 mutation target: move the producer write inside the occluded/power
/// short-circuit (so an occluded runtime stops publishing), or make it replay
/// per-missed-frame on resume → the resume-publish assertion (exactly one new
/// fire for the changed size) goes RED.
#[test]
fn seam_window_size_arm5_occlusion_resume_single_publish() {
    on_main(|| {
        let id = win(0x5505);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        // Establish a size while visible.
        let visible = sz(800.0, 600.0);
        runtime.tick(&[], visible, &mut painter);

        let (count, _h) = subscribe_count(window_size_for(id));
        let baseline = count.get();
        assert_eq!(
            baseline, 1,
            "Arm 5 setup: effect runs once at registration."
        );

        // Take the runtime occluded and drive several ticks across the gap with
        // the SAME size — the change-guard means zero publishes (no panic).
        runtime.set_occluded(true);
        for _ in 0..5 {
            runtime.tick(&[], visible, &mut painter);
        }
        assert_eq!(
            count.get(),
            baseline,
            "Arm 5: occluded ticks carrying the same size publish ZERO times \
             (change-guarded). Got {} (baseline {baseline}).",
            count.get()
        );

        // Resume occlusion. Resuming to a NEW size must publish EXACTLY once —
        // one tick = one publish, regardless of the occluded gap (no catch-up
        // storm).
        runtime.set_occluded(false);
        let resumed = sz(1100.0, 700.0);
        runtime.tick(&[], resumed, &mut painter);
        assert_eq!(
            window_size_for(id).peek(),
            resumed,
            "Arm 5: a resumed runtime must publish its current size. Got {:?}, \
             expected {:?}.",
            window_size_for(id).peek(),
            resumed
        );
        assert_eq!(
            count.get(),
            baseline + 1,
            "Arm 5 (no catch-up storm): the resume-to-new-size tick must fire \
             the subscriber EXACTLY once regardless of how many ticks elapsed \
             while occluded. Got {} (expected {} = baseline + 1). A storm that \
             replayed missed frames would inflate this.",
            count.get(),
            baseline + 1
        );

        // Resuming again to the SAME size publishes ZERO additional times.
        runtime.tick(&[], resumed, &mut painter);
        assert_eq!(
            count.get(),
            baseline + 1,
            "Arm 5: a follow-up tick carrying the same resumed size publishes \
             zero additional times (change-guard). Got {} (expected {}).",
            count.get(),
            baseline + 1
        );

        unregister_window(id);
    });
}
