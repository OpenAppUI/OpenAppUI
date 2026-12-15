//! **Phase 4.6 (P4.6.6) — `ProgressBar` + `ProgressSpinner` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c48_progress_bar_struct_exists` /
//! `c48b_progress_spinner_struct_exists`
//! (`spec_red_widgets-catalog-controls_4.rs`) pin *that the §9 surface was
//! built* — they string-match `pub struct ProgressBar` / `fn indeterminate
//! (self)` and `pub struct ProgressSpinner` / `fn size (self , size : f32)`
//! in source. They go GREEN the moment the symbols exist with the right
//! shapes; they do NOT pin behavior.
//!
//! This file is the **behavioral** half of the P4.6.6 acceptance gate (card
//! ACs #2-#7 + the AP#18 revert-replay arm). Each test asserts the REAL
//! mechanism per `docs/WIDGETS.md` §9:
//!
//! - **AC#2 / AC#11** — both surfaces compile with exactly the documented
//!   four / three builder signatures and coerce to `&dyn Widget`.
//! - **AC#3** — the determinate fill fraction is `clamp(progress, 0.0, 1.0)`
//!   driven through `-0.5 / 0.0 / 0.5 / 1.0 / 1.5` (clamp witnessed via the
//!   painted fill width).
//! - **AC#4** — writing the bound `Signal<f32>` reaches the next-frame paint
//!   (the fill width tracks the new fraction — the `progress.get()` read is
//!   live).
//! - **AC#5** — `Progress::Indeterminate` rides the P3.5 `Animated<T>` tick driver:
//!   `Runtime::advance_animations(delta)` advances the sweep offset (NOT a
//!   custom paint-time clock — frozen while occluded).
//! - **AC#6** — `.color(c)` / `.height(h)` override the defaults (fill color
//!   + track height witnessed in the painted geometry).
//! - **AC#7** — `ProgressSpinner` rotation rides the same P3.5 driver:
//!   `advance_animations(delta)` advances the rotation phase; `.size(s)`
//!   overrides the diameter.
//!
//! # AP#18 revert-replay arm
//!
//! - Reverting the `progress.get()` read in `ProgressBar::paint` (the
//!   `let frac = self.progress.get().clamp(0.0, 1.0);` line) drives
//!   `determinate_fill_clamps_to_unit_interval` +
//!   `progress_signal_write_reaches_next_paint` RED (the fill no longer
//!   tracks the signal).
//! - Reverting the `self.ensure_sweep()` / `self.ensure_rotation()`
//!   advance-on-paint or the `Animated<T>` phase read drives the
//!   indeterminate-tick / spinner-rotation-tick tests RED (the offset never
//!   advances under `advance_animations`).
//! - Deleting `pub enum Progress {` (card `w7-11`: the bar's ONE value)
//!   drives the c48 guard RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{ProgressBar, ProgressSpinner};

use common::on_main;
use common::PaintCall;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// A comfortable surface for a horizontal bar / a spinner square.
const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 24.0;

fn standard_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// Prime the process-global `AccessibilityPreferences::signal()`
/// Reset + re-prime the process-global
/// `AccessibilityPreferences::signal()` so its cached thread-local
/// handle is bound to the never-disposed default scope, THEN run `f`.
///
/// Both progress paint bodies read
/// `AccessibilityPreferences::signal().get()`. That signal caches its
/// handle on first construction, binding it to whatever scope is active at
/// that moment. Every test funnels onto the single `on_main` worker thread,
/// so the cache is SHARED across tests; a prior test that first constructed
/// it inside a per-test scope (e.g. a `Runtime`'s owned `SignalScope`, which
/// is disposed when that test ends) leaves the cache pointing at a dropped
/// scope — and the next paint panics
/// (`signal.rs` "owning scope was already dropped").
///
/// The canonical fix (mirrors `disclosure_group_reduce_motion.rs`'s
/// `__test_support_reset()` at each test head): reset the cache, then
/// reconstruct it HERE with **no active scope on the stack** so `Signal::new`
/// homes it into `current_or_default_scope_key()`'s thread-local DEFAULT
/// scope — which `runtime.rs` documents is "never disposed: it lives for the
/// thread's lifetime." Order-independent across the shared worker thread.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    // Drop any cache a prior test left bound to its (now-dropped) scope, then
    // reconstruct outside any `SignalScope::run` → never-disposed default scope.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
    f()
}

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Paint a leaf widget into a fresh `MockPainter` at `bounds`. Mirrors the
/// `common::paint_into_mock` shape but lives here so it can be called from
/// inside a `Runtime::scope_run` closure (the animated progress widgets
/// lazily construct their `Animated<f32>` phase at paint, which must happen
/// inside the runtime's animation scope to register with
/// `advance_animations`).
fn paint_once<W: Renderable + ?Sized>(w: &W, bounds: Rect) -> MockPainter {
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        w.paint(&mut ctx, bounds);
    }
    painter
}

/// The width of the determinate fill rect painted over the track.
///
/// `ProgressBar::paint` always paints the full-width unfilled TRACK first
/// (one `fill_rrect` at `track_w == bounds.width`), then — for a determinate
/// bar with `progress > 0` — paints the FILL rect on top
/// (`clamp(progress,0,1) * track_w`). The fill rect is therefore every
/// rect-fill call AFTER the first (the track). We return the max width over
/// those trailing fills (there is exactly one for a determinate bar), or
/// `0.0` when only the track was painted (`progress <= 0`).
fn fill_width(mock: &MockPainter) -> f32 {
    mock.calls
        .iter()
        .filter_map(|c| c.rect())
        .skip(1) // the first rect is the full-width track
        .map(|r| r.size.width)
        .fold(0.0_f32, f32::max)
}

/// The set of fill-call geometries (origin + size, quantized) recorded by a
/// paint pass. Used to witness that two paints differ (the signal write /
/// the animation tick reached the visual).
fn fill_geom(mock: &MockPainter) -> Vec<(i32, i32, i32, i32)> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            // The spinner's arcs (2026-07-18 redesign) are stroked paths;
            // their geometry box is the observable (the ring diameter).
            PaintCall::StrokePath { path, .. } => path.bounds(),
            _ => c.rect(),
        })
        .map(|r| {
            (
                (r.origin.x * 100.0).round() as i32,
                (r.origin.y * 100.0).round() as i32,
                (r.size.width * 100.0).round() as i32,
                (r.size.height * 100.0).round() as i32,
            )
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────
// AC#2 / AC#11 — both surfaces construct with exactly the documented builders
//   and coerce to `&dyn Widget` (the runtime can own + dispatch them).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ProgressBar + ProgressSpinner build with exactly the documented §9 builders and coerce to &dyn Widget (observed type_name)
#[test]
fn progress_surfaces_construct_and_coerce_to_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ProgressBar — the four §9 builders, no more.
            let pct = Signal::new(openapp_widgets::Progress::Indeterminate);
            let bar = ProgressBar::new(pct)
                .fill_style(
                    openapp_widget::SurfaceStyle::new()
                        .background(openapp_paint::Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32))),
                )
                .bar_height(6.0);
            let dynbar: &dyn Widget = &bar;
            assert_eq!(
                dynbar.type_name(),
                "ProgressBar",
                "P4.6.6 AC#2 — ProgressBar coerces to &dyn Widget and reports \
                 its type name"
            );

            // ProgressSpinner — the three §9 builders, no more.
            let spinner = ProgressSpinner::new()
                .size(28.0)
                .arc_style(openapp_widget::RingStyle::new().color(Color::rgb(0x2E, 0x7D, 0x32)));
            let dynspin: &dyn Widget = &spinner;
            assert_eq!(
                dynspin.type_name(),
                "ProgressSpinner",
                "P4.6.6 AC#11 — ProgressSpinner coerces to &dyn Widget and \
                 reports its type name"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3 — the determinate fill fraction is clamp(progress, 0.0, 1.0). Driving
//   the bound signal through -0.5 / 0.0 / 0.5 / 1.0 / 1.5 produces fill
//   fractions 0.0 / 0.0 / 0.5 / 1.0 / 1.0 (saturating, never overflowing).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ProgressBar::paint reads progress.get().clamp(0,1) — the painted fill width saturates (never overflows the track) across -0.5/0/0.5/1/1.5 (MockPainter fill width); AP#18: drop the clamp/read → width wrong → RED
#[test]
fn determinate_fill_clamps_to_unit_interval() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = standard_bounds();
                // (input progress, expected clamped fraction)
                // RTP-2 (phase6.6 airtight): NaN/±Inf saturate to 0.0 (the bare
                // `.clamp(0.0, 1.0)` is a NO-OP on NaN, so the paint read
                // finitizes first — symmetric with the accessibility read).
                let cases = [
                    (-0.5_f32, 0.0_f32),
                    (0.0, 0.0),
                    (0.5, 0.5),
                    (1.0, 1.0),
                    (1.5, 1.0),
                    (f32::NAN, 0.0),
                    (f32::INFINITY, 0.0),
                    (f32::NEG_INFINITY, 0.0),
                ];
                for (input, expected_frac) in cases {
                    let sig = Signal::<f32>::new(input);
                    let bar = ProgressBar::new(sig);
                    let mock = paint_once(&bar, bounds);
                    let fill_w = fill_width(&mock);
                    let expected_w = expected_frac * SURFACE_W;
                    // The fill width must never exceed the track width (clamp
                    // saturates rather than overflowing) and must equal the
                    // clamped fraction × track width.
                    assert!(
                        fill_w <= SURFACE_W + 0.01,
                        "P4.6.6 AC#3 — fill width ({fill_w}) must never exceed \
                         the track width ({SURFACE_W}); progress={input} \
                         overflowed the track instead of clamping to 1.0"
                    );
                    assert!(
                        (fill_w - expected_w).abs() < 1.0,
                        "P4.6.6 AC#3 — progress={input} must paint a fill of \
                         clamp(progress,0,1)={expected_frac} × {SURFACE_W} = \
                         {expected_w}px; got {fill_w}px"
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 — writing the bound Signal<f32> reaches the next paint: a fresh paint
//   reads `progress.get()` so the fill width tracks the new value. (The
//   paint-dirty subscription edge is the P3.6 mechanism; here we witness the
//   live read — the value reaches the visual.)
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=writing the bound progress signal (0.2→0.8) reaches the next paint — the painted fill width tracks the new value (MockPainter); AP#18: peek instead of get in paint → stale fill → RED
#[test]
fn progress_signal_write_reaches_next_paint() {
    on_main(|| {
        with_primed_prefs(|| {
            // Mount through a `Runtime` (its own animation+signal scope) so the
            // bound signal + the two paints all live inside one stable scope —
            // robust to test-ordering on the shared worker thread (mirrors the
            // animated-tick tests in this file rather than a bare SignalScope).
            let runtime = make_runtime(7604);
            let bounds = standard_bounds();

            // Construct, write, and BOTH paints inside one runtime scope so the
            // bound signal's owning scope is unambiguously live for every read.
            let (lo_geom, hi_geom, hi_mock) = runtime.scope_run(|| {
                let sig = Signal::<f32>::new(0.2);
                let bar = ProgressBar::new(sig.clone());

                // First paint at 0.2.
                let lo_geom = fill_geom(&paint_once(&bar, bounds));

                // Write the bound signal and re-paint: the fill must grow.
                sig.set(0.8);
                let hi_mock = paint_once(&bar, bounds);
                let hi_geom = fill_geom(&hi_mock);
                (lo_geom, hi_geom, hi_mock)
            });

            assert_ne!(
                lo_geom, hi_geom,
                "P4.6.6 AC#4 — writing the bound signal (0.2 → 0.8) must change \
                 the painted fill: the next paint reads progress.get(). If \
                 equal, paint() ignored the signal.\n  lo={lo_geom:?}\n  \
                 hi={hi_geom:?}"
            );
            // And concretely: the 0.8 fill is wider than the 0.2 fill.
            let lo_w = 0.2 * SURFACE_W;
            let hi_w = fill_width(&hi_mock);
            assert!(
                hi_w > lo_w,
                "P4.6.6 AC#4 — the post-write fill ({hi_w}px @ 0.8) must be wider \
                 than the pre-write fill (~{lo_w}px @ 0.2)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 — Progress::Indeterminate rides the P3.5 `Animated<T>` tick driver: the sweep
//   offset advances under `Runtime::advance_animations(delta)` and FREEZES
//   while occluded (the proof it is NOT a custom paint-time clock).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=Progress::Indeterminate rides the P3.5 Animated<T> driver — advance_animations(300ms) advances the sweep offset and it FREEZES while occluded (observed sweep_offset_for_test); AP#18: drop the ensure_sweep/phase read → offset never advances → RED
#[test]
fn indeterminate_sweep_advances_on_advance_animations() {
    on_main(|| {
        with_primed_prefs(|| {
            set_reduce_motion_for_test(false);
            let mut runtime = make_runtime(7601);
            let bounds = standard_bounds();

            // Construct + first-paint the indeterminate bar INSIDE the
            // runtime animation scope so its lazy `Animated<f32>` phase
            // registers with `advance_animations`.
            let bar = runtime.scope_run(|| {
                let bar = ProgressBar::new(Signal::new(openapp_widgets::Progress::Indeterminate));
                let _ = paint_once(&bar, bounds);
                bar
            });
            assert!(
                bar.is_indeterminate_for_test(),
                "P4.6.6 AC#5 — Progress::Indeterminate puts the bar into indeterminate \
                 mode"
            );
            assert!(
                bar.is_animating_for_test(),
                "P4.6.6 AC#5 — after the first indeterminate paint the sweep \
                 phase is animating (kicked via animate_to on the P3.5 driver)"
            );
            let start = bar.sweep_offset_for_test();

            // Tick the runtime forward — the sweep offset must advance.
            let _ = runtime.advance_animations(Duration::from_millis(300));
            runtime.scope_run(|| {
                let _ = paint_once(&bar, bounds);
            });
            let mid = bar.sweep_offset_for_test();
            assert!(
                mid > start,
                "P4.6.6 AC#5 — advance_animations(300ms) must advance the \
                 indeterminate sweep offset; was {start} → got {mid}. If \
                 unchanged, the sweep is not riding the P3.5 Animated<T> driver."
            );

            // Pause-on-occluded inheritance: while occluded, advance_animations
            // is a no-op (returns false) and the offset must FREEZE — the proof
            // it is the shared tick driver, not a paint-time Instant::now()
            // clock (which would keep moving).
            runtime.set_occluded(true);
            let frozen = bar.sweep_offset_for_test();
            assert!(
                !runtime.advance_animations(Duration::from_millis(300)),
                "P4.6.6 AC#5 — advance_animations is a no-op (false) while occluded"
            );
            runtime.scope_run(|| {
                let _ = paint_once(&bar, bounds);
            });
            let after_occluded = bar.sweep_offset_for_test();
            assert!(
                (after_occluded - frozen).abs() < 1e-3,
                "P4.6.6 AC#5 — the sweep offset must FREEZE while occluded \
                 (was {frozen} → got {after_occluded}); a paint-driven ad-hoc \
                 clock would keep moving. This pins the P3.5 shared tick driver."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 — .color(c) / .height(h) override the defaults. The painted fill uses
//   the override color and the track measures `h` px tall.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=.color(c) / .height(h) overrides reach the painted fill color + track height (observed MockPainter fill paint + rect height); AP#18: ignore the overrides → default color/height → RED
#[test]
fn color_and_height_overrides_reach_the_paint() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = standard_bounds();
                let accent = Color::rgb(0x2E, 0x7D, 0x32);

                // A half-full bar with an explicit fill color + a tall track.
                let bar = ProgressBar::new(Signal::<f32>::new(0.5))
                    .fill_style(
                        openapp_widget::SurfaceStyle::new()
                            .background(openapp_paint::Paint::Solid(accent)),
                    )
                    .bar_height(12.0);
                let mock = paint_once(&bar, bounds);

                // .color() override: some solid-fill call uses the override
                // color (the determinate fill). NEVER an inlined literal — the
                // override is the explicit param.
                let used_accent = mock.calls.iter().any(|c| {
                    matches!(
                        c.fill_paint(),
                        Some(openapp_paint::Paint::Solid(col))
                            if col.r() == accent.r()
                                && col.g() == accent.g()
                                && col.b() == accent.b()
                    )
                });
                assert!(
                    used_accent,
                    "P4.6.6 AC#6 — the .color() override (#2E7D32) must reach \
                     the painted fill; no fill call used the override color. \
                     Calls: {:?}",
                    mock.calls
                );

                // .height() override: the track height equals 12px (clamped to
                // the surface height of 24 — fits). The track is the widest
                // rect (full width); its height witnesses the override.
                let track_h = mock
                    .calls
                    .iter()
                    .filter_map(|c| c.rect())
                    .filter(|r| (r.size.width - SURFACE_W).abs() < 0.5)
                    .map(|r| r.size.height)
                    .fold(0.0_f32, f32::max);
                assert!(
                    (track_h - 12.0).abs() < 0.5,
                    "P4.6.6 AC#6 — the .height(12.0) override must set the track \
                     height to 12px; got {track_h}px"
                );

                // Contrast witness: the default-height bar paints a SHORTER
                // track, proving .height() actually changed it.
                let default_bar = ProgressBar::new(Signal::<f32>::new(0.5));
                let default_mock = paint_once(&default_bar, bounds);
                let default_h = default_mock
                    .calls
                    .iter()
                    .filter_map(|c| c.rect())
                    .filter(|r| (r.size.width - SURFACE_W).abs() < 0.5)
                    .map(|r| r.size.height)
                    .fold(0.0_f32, f32::max);
                assert!(
                    track_h > default_h,
                    "P4.6.6 AC#6 — the .height(12.0) track ({track_h}px) must be \
                     taller than the default-height track ({default_h}px)"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#7 — ProgressSpinner rotation rides the SAME P3.5 tick driver:
//   advance_animations(delta) advances the rotation phase (and freezes while
//   occluded). .size(s) overrides the diameter (the painted blade geometry
//   grows).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=ProgressSpinner rotation rides the SAME P3.5 driver — advance_animations(300ms) advances the rotation phase and it FREEZES while occluded (observed rotation_for_test); AP#18: drop the ensure_rotation/phase read → phase never advances → RED
#[test]
fn spinner_rotation_advances_on_advance_animations() {
    on_main(|| {
        with_primed_prefs(|| {
            set_reduce_motion_for_test(false);
            let mut runtime = make_runtime(7602);
            let bounds = standard_bounds();

            let spinner = runtime.scope_run(|| {
                let s = ProgressSpinner::new();
                let _ = paint_once(&s, bounds);
                s
            });
            assert!(
                spinner.is_animating_for_test(),
                "P4.6.6 AC#7 — after the first paint the spinner rotation phase \
                 is animating on the P3.5 driver"
            );
            let start = spinner.rotation_for_test();

            let _ = runtime.advance_animations(Duration::from_millis(300));
            runtime.scope_run(|| {
                let _ = paint_once(&spinner, bounds);
            });
            let mid = spinner.rotation_for_test();
            assert!(
                mid > start,
                "P4.6.6 AC#7 — advance_animations(300ms) must advance the \
                 spinner rotation phase; was {start} → got {mid}. If unchanged, \
                 the rotation is not riding the P3.5 Animated<T> driver."
            );

            // Pause-on-occluded inheritance — the rotation freezes (shared
            // driver, not a paint-time clock).
            runtime.set_occluded(true);
            let frozen = spinner.rotation_for_test();
            let _ = runtime.advance_animations(Duration::from_millis(300));
            runtime.scope_run(|| {
                let _ = paint_once(&spinner, bounds);
            });
            let after_occluded = spinner.rotation_for_test();
            assert!(
                (after_occluded - frozen).abs() < 1e-3,
                "P4.6.6 AC#7 — the rotation phase must FREEZE while occluded \
                 (was {frozen} → got {after_occluded}); pins the shared P3.5 \
                 tick driver."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#7 (size override) — .size(s) sets the spinner diameter; a larger size
//   paints blades spread over a larger ring (the layout square grows too).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=.size(s) overrides the spinner diameter — a 64px spinner paints a measurably larger blade ring than a 16px one (observed MockPainter blade geometry max-x); AP#18: ignore the size field → rings equal → RED
#[test]
fn spinner_size_override_grows_the_geometry() {
    on_main(|| {
        with_primed_prefs(|| {
            set_reduce_motion_for_test(false);
            let runtime = make_runtime(7603);
            // A big surface so neither spinner is clamped by the bounds.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 120.0,
                    height: 120.0,
                },
            };

            let (small_geom, big_geom) = runtime.scope_run(|| {
                let small = ProgressSpinner::new().size(16.0);
                let big = ProgressSpinner::new().size(64.0);
                assert!(
                    (small.size_for_test() - 16.0).abs() < f32::EPSILON,
                    "P4.6.6 AC#7 — .size(16.0) stores the diameter"
                );
                assert!(
                    (big.size_for_test() - 64.0).abs() < f32::EPSILON,
                    "P4.6.6 AC#7 — .size(64.0) stores the diameter"
                );
                let small_geom = fill_geom(&paint_once(&small, bounds));
                let big_geom = fill_geom(&paint_once(&big, bounds));
                (small_geom, big_geom)
            });

            // The bigger spinner paints a measurably different (larger-ring)
            // blade set — the size override reaches the visual.
            assert_ne!(
                small_geom, big_geom,
                "P4.6.6 AC#7 — a 64px spinner must paint different (larger) \
                 blade geometry than a 16px spinner; the .size() override must \
                 reach the visual.\n  small={small_geom:?}\n  big={big_geom:?}"
            );
            // Concretely: the biggest blade x-extent is larger for the 64px
            // spinner (blades sit on a larger ring).
            let max_x =
                |g: &Vec<(i32, i32, i32, i32)>| g.iter().map(|t| t.0 + t.2).max().unwrap_or(0);
            assert!(
                max_x(&big_geom) > max_x(&small_geom),
                "P4.6.6 AC#7 — the 64px spinner's blade ring must extend further \
                 than the 16px spinner's; small max-x={}, big max-x={}",
                max_x(&small_geom),
                max_x(&big_geom)
            );
        });
    });
}

#[test]
fn spinner_head_clip_preserves_thick_track_geometry_and_outside_ink() {
    on_main(|| {
        with_primed_prefs(|| {
            use openapp_widget::{RingStyle, Styled};
            let runtime = make_runtime(7609);
            runtime.scope_run(|| {
                let bounds = Rect::new(30.0, 40.0, 20.0, 20.0);
                let record = |thickness| {
                    paint_once(
                        &ProgressSpinner::new()
                            .size(20.0)
                            .arc_style(RingStyle::new().thickness(2.0))
                            .track_style(RingStyle::new().thickness(thickness)),
                        bounds,
                    )
                };
                let stock = record(2.0);
                let thick = record(10.0);
                let strokes = |mock: &MockPainter| {
                    mock.calls
                        .iter()
                        .enumerate()
                        .filter_map(|(index, call)| {
                            if let PaintCall::StrokePath { path, stroke, .. } = call {
                                Some((index, path.bounds(), stroke.width))
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                let a = strokes(&stock);
                let b = strokes(&thick);
                assert_eq!(a.len(), 2);
                assert_eq!(b.len(), 2);
                assert_eq!(a[0].1, b[0].1, "track centerline remains unchanged");
                assert_eq!(a[1].1, b[1].1, "head geometry remains unchanged");
                assert_eq!((b[0].2, b[1].2), (10.0, 2.0));
                assert_eq!(
                    (b[0].0, b[1].0),
                    (0, 3),
                    "track is painted before the head-only save/clip bracket"
                );
                assert_eq!(thick.calls.len(), 5, "head bracket is balanced by restore");
            });
            drop(runtime);
            // Native initial frames prove the wider supported track is not clipped
            // away by the new head-only bracket. These harness owners are sequential.
            for (thickness, expected) in [(2.0, [255, 255, 255]), (10.0, [225, 32, 160])] {
                // A continuous spinner never becomes idle; inspect its first native frame.
                openapp_text::install_default_text_model_registry_factory();
                let app = openapp_widget::WidgetApp::new(move || {
                    openapp_widget::WidgetApp::root(
                        openapp_widgets::container()
                            .padding(openapp_geo::Insets::uniform(40.0))
                            .background(openapp_paint::Paint::Solid(Color::rgb(255, 255, 255)))
                            .body(
                                ProgressSpinner::new()
                                    .size(20.0)
                                    .arc_style(
                                        RingStyle::new()
                                            .color(Color::rgb(30, 70, 170))
                                            .thickness(2.0),
                                    )
                                    .track_style(
                                        RingStyle::new()
                                            .color(Color::rgb(225, 32, 160))
                                            .thickness(thickness),
                                    ),
                            ),
                    )
                });
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 120.0,
                        height: 120.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let id = {
                    let rt = h.app().runtime(h.app().primary_window()).unwrap();
                    rt.bounds_snapshot_for_test()
                        .into_iter()
                        .find_map(|(id, _)| {
                            (rt.arena().get(id).unwrap().type_name() == "ProgressSpinner")
                                .then_some(id)
                        })
                        .unwrap()
                };
                let bounds = h.widget_bounds(id).unwrap();
                assert_eq!(
                    bounds.size,
                    Size {
                        width: 20.0,
                        height: 20.0
                    }
                );
                let (width, height) = h.physical_size();
                let x = (bounds.origin.x - 3.0) as usize;
                let y = (bounds.origin.y + 10.0) as usize;
                assert!(bounds.origin.x >= 3.0 && x < width as usize && y < height as usize);
                let rgba = h.framebuffer_rgba();
                let at = (y * width as usize + x) * 4;
                assert_eq!(
                    &rgba[at..at + 3],
                    &expected,
                    "track thickness={thickness} outside-square ink"
                );
            }
        })
    });
}
