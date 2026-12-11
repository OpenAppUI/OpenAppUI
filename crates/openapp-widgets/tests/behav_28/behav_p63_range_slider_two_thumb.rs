//! INTENTIONAL RED (greenfield, source-presence fallback) — Phase 6.3
//! Pickers & Visual Controls, entry **range-slider** — the BEHAVIORAL half:
//! one slider track carrying TWO thumbs over a SINGLE combined
//! `Signal<(f32, f32)>` low/high source of truth, with a `min_distance` clamp
//! (the thumbs cannot cross), a per-thumb half-tuple write-back (a lower-thumb
//! drag changes `.0` while `.1` is byte-preserved, and vice versa), and a
//! BETWEEN-fill (the accent track fill spans `[frac(lo)..frac(hi)]`, NOT
//! left-anchored at the track start as the single-value `Slider` paints it).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-08 (range-slider-two-thumb)
//! lands the per-thumb half-tuple write + the `min_distance` cross-clamp + the
//! between-fill paint in `crates/openapp-widgets/src/range_slider.rs`.**
//!
//! # The band-aid-immune behavioral observable this gate stands in for
//!
//! The genuine acceptance observable (the one the EXECUTION maker writes as a
//! live behavioral assertion once the `RangeSlider` symbol exists) is a
//! BEHAVIORAL signal-write + a recorded paint op-stream over the PRODUCTION
//! mount path, mirroring `crates/openapp-widgets/tests/slider_behavior.rs:142`
//! (`drag_writes_clamped_quantized_signal_and_fires_on_change`) and its
//! `slider_behavior.rs` `mount_painted` / `drag_to_for_test` harness:
//!
//!   1. Seed `let value = Signal::<(f32, f32)>::new((20.0, 80.0));` and build
//!      `RangeSlider::new(value).range(0.0, 100.0).min_distance(10.0)`; mount it
//!      as the runtime root (`insert_dyn` / `set_root` / `layout` / `paint` —
//!      the self-managing leaf prod-mount path, NO `finalize()` / NO reactive
//!      node), painting once so the per-thumb hit rects cache.
//!   2. **`min_distance` clamp** — drag the LOWER thumb toward/past the upper
//!      (a `MouseDown`/`MouseMove`/`MouseUp` sequence, or `drag_to_for_test`,
//!      onto the upper thumb's position). Read back `value.peek().0`: it pins at
//!      EXACTLY `upper - min_distance` (= `80 - 10 = 70`), NEVER crossing the
//!      upper thumb. The observable is the COMBINED `Signal<(f32, f32)>` value
//!      read via `peek()` — NOT a return value / trace / `NextWake` proxy
//!      (AP#15).
//!   3. **Half-tuple write** — a single LOWER-thumb drag changes `.0` while `.1`
//!      is byte-preserved (`value.peek().1 == 80.0` still), and a single UPPER-
//!      thumb drag changes `.1` while `.0` is byte-preserved. This is the
//!      distinguishing dual-thumb invariant: the composite reads the CURRENT
//!      combined `(lo, hi)`, swaps ONLY the dragged half, and writes the whole
//!      tuple back via `self.value.set(...)` — a scalar write or a write that
//!      clobbers the other half re-REDs this.
//!   4. **Between-fill** — the recorded `MockPainter` op-stream shows the accent
//!      `fill_rrect` SPANNING `[frac(lo)..frac(hi)]` (its x-origin offset by the
//!      LOW fraction, its width `(frac_hi - frac_lo) * track_len`), NOT a
//!      left-anchored fill from the track start; PLUS TWO thumb `fill_circle`
//!      ops (one per thumb).
//!
//! AP#18 revert-replay (the EXECUTION live observable): reverting the
//! `min_distance` cap in the write path lets the lower thumb cross the upper →
//! the clamp assertion re-REDs (`value.peek().0` exceeds 70); reverting the
//! half-tuple compose (writing a scalar, or clobbering the other half) → the
//! half-preservation assertion re-REDs (`value.peek().1` no longer `80.0`);
//! reverting the between-fill to a left-anchored fill → the op-stream geometry
//! assertion re-REDs (the accent rect starts at the track origin, width
//! `frac_hi * track_len`). The live test MUST NOT call `finalize()` / install a
//! reactive queue — it drives the self-managing inline path (the `Slider` /
//! `SegmentedControl` idiom) so it cannot false-green the prod-dead reactive
//! subtree-swap mechanism (react-gap P0).
//!
//! # Why this file is a SOURCE-PRESENCE guard today (coverage-seam)
//!
//! The behavioral assertion above can only be COMPILED once the `RangeSlider` /
//! `range_slider(...)` symbols exist — and those are OWNED BY the range-slider
//! card. On the current tree @ `b6253acc` they do not exist:
//!   - there is NO `crates/openapp-widgets/src/range_slider.rs` module
//!     (`ls crates/openapp-widgets/src/range_slider.rs` → absent);
//!   - there is NO `pub struct RangeSlider` / `pub fn range_slider` anywhere
//!     under `crates/openapp-widgets/src/` (the only slider symbol is the
//!     single-value `Slider`, `crates/openapp-widgets/src/slider.rs`).
//! A live `Signal<(f32, f32)>` behavioral test therefore can not be written yet
//! without naming a type that does not exist: referencing `RangeSlider::new(...)`
//! in test code would be a COMPILE error (E0433 unresolved import), NOT a
//! right-reason runtime RED. Per `docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! § "Coverage allowance" and the Stack-precedent (a behavioral test naming an
//! absent widget is E0433/wrong-reason RED so it cannot land at plan-time —
//! `tests/spec_red_p61_stack_api.rs`'s "Why SOURCE-PRESENCE, not BEHAVIORAL"
//! note), this gate is authored as an HONEST SOURCE-PRESENCE guard (this is the
//! plan note's "source-presence" status). It uses only `std::fs`, so it
//! compiles today with no symbol named; a missing target file reads as `""`
//! (NOT `.expect()`-ed) so each assertion lands at its OWN genuine
//! source-presence claim — NOT a compile/setup/proxy error.
//!
//! It is DISTINCT from the sibling SURFACE witness
//! `tests/spec_red_p63_range_slider_surface.rs`, which pins the public SHAPE
//! (the `pub struct RangeSlider` over `Signal<(f32, f32)>`, the
//! `range`/`step`/`min_distance`/`on_change` builders, the `range_slider(...)`
//! free fn, and the dual crate re-exports). This file pins the load-bearing
//! BEHAVIORAL MECHANISM instead: the per-thumb half-tuple `self.value.set(`
//! write-back that PRESERVES the other half, the `min_distance` cross-clamp in
//! the write path, and the between-fill paint geometry — the exact lines the
//! AP#18 revert-replay deletes. The two guards fail for different reasons and
//! can not both false-green from a shape-only add.
//!
//! ## EXECUTION-MAKER HANDOFF (do this when the symbol exists)
//!
//! The p63-08 (range-slider-two-thumb) card maker SHOULD, in the SAME wave that lands the
//! `RangeSlider` type, REPLACE the source-presence body below with the live
//! behavioral assertion described in "The band-aid-immune behavioral
//! observable" above (seed `Signal<(f32, f32)>` → `mount_painted` →
//! drag the lower thumb past the upper → assert `value.peek().0 == 70.0` AND
//! `value.peek().1 == 80.0` → drag the upper thumb → assert `.0` preserved →
//! assert the recorded op-stream's accent `fill_rrect` spans `[frac(lo)..frac(hi)]`
//! and there are TWO thumb `fill_circle` ops), driving the real self-managing
//! mount path (NO `finalize()`), against the `RangeSlider` type the card
//! defines. If it lands in the same wave, this ships GREEN-on-landing alongside
//! the widget. Keep the `//! INTENTIONAL RED` banner until the wiring lands.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **range-slider** card greens this by landing
//! `crates/openapp-widgets/src/range_slider.rs` with:
//!   - a per-thumb hit-test + drag arm that reads the CURRENT combined
//!     `(lo, hi)` (`self.value.peek(` / `self.value.get(`), swaps ONLY the
//!     dragged half, and writes the WHOLE tuple back via `self.value.set(`
//!     (reusing `Slider`'s `clamp_quantize` geometry, `slider.rs:404`);
//!   - a `min_distance` cross-clamp so the lower thumb pins at
//!     `hi - min_distance` and the upper at `lo + min_distance`;
//!   - a between-fill: the accent `fill_rrect` x-origin is offset by the LOW
//!     fraction (`frac(lo)`) and its width is `(frac(hi) - frac(lo)) * track_len`
//!     — NOT the left-anchored `x: track_start, width: frac * track_len` the
//!     single-value `Slider::paint` draws (`slider.rs:696-705`); PLUS a
//!     `fill_circle` per thumb (two thumbs).
//! The control is SELF-MANAGING: `insert_dyn` / `set_root` / `layout` / `paint`
//! prod-mount leaf, NO arena child registration, NO `dynamic()`/`show` reactive
//! node (the reactive subtree-swap mechanism is DEAD on the prod mount path per
//! react-gap P0), modeled on the single-value `Slider`
//! (`crates/openapp-widgets/src/slider.rs`). Reverting any of the three
//! mechanisms above re-REDs the matching assertion.
//!
//! AxRole note: the control publishes a single `AxRole::Slider`
//! `AccessibilityNode` carrying both halves (no new a11y surface) — asserted by
//! the sibling surface witness / the EXECUTION behavioral witness, not here.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-08 (range-slider-two-thumb) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point"). The EXECUTION maker MAY upgrade the body to the live behavioral
//! assertion at landing time (see the handoff note above) — that is a
//! strengthening, not a weakening.
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry range-slider — BEHAVIORAL two-thumb gate). Behavioral observable
//! precedent: `tests/slider_behavior.rs:142`. Source-presence-fallback shape
//! precedent: `tests/behav_p63_datetime_picker_combines_halves.rs`.

//! ## EXECUTION UPGRADE (p63-08) — LIVE behavioral assertion
//!
//! The source-presence body has been UPGRADED to the live behavioral
//! observable (a strengthening, per the handoff note above): a real
//! `Signal<(f32, f32)>` write read back via `value.peek()` + a recorded
//! `MockPainter` op-stream over the self-managing prod-mount path (`insert_dyn`
//! / `set_root` / `layout` / `paint`, NO `finalize()`). The `//! INTENTIONAL
//! RED` banner remains because this file is a standing anti-drift guard;
//! reverting any of the three production mechanisms (the `self.value.set`
//! half-tuple write-back, the `min_distance` cross-clamp, or the between-fill
//! geometry) re-REDs the matching assertion (AP#18).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{range_slider, RangeSlider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A modest surface that comfortably fits a horizontal range slider.
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle's
/// owning scope never drops — `RangeSlider::paint` reads
/// `AccessibilityPreferences::signal().get()`, mirroring the
/// `slider_behavior.rs` `with_primed_prefs` helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `RangeSlider` as the runtime root, laid out + painted to the
/// standard surface so the widget's `cached_bounds` (the per-thumb hit-test
/// geometry) is populated before any event is dispatched. The self-managing
/// prod-mount path (`insert_dyn` / `set_root` / `layout` / `paint`) — NO
/// `finalize()`, NO reactive node — mirroring `slider_behavior.rs:86`.
fn mount_painted(rt_seed: u64, rs: RangeSlider) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(rs));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL (a) — the min_distance CROSS-CLAMP + the half-tuple WRITE-BACK,
//   driven LIVE over the self-managing prod-mount path (NO finalize). Seed
//   `(20, 80)` / min_distance 10; drag the LOWER thumb PAST the upper. The
//   band-aid-immune observable is the COMBINED `Signal<(f32, f32)>` read back
//   via `value.peek()`:
//     - the lower thumb pins at EXACTLY `upper - min_distance` = 70 (never
//       crosses the upper) — reverting the `min_distance` cap re-REDs this;
//     - the upper half is BYTE-PRESERVED at 80 (the drag reads the current
//       tuple + swaps ONLY the dragged half) — reverting the current-tuple
//       read / writing a scalar re-REDs this;
//     - on_change fired with the recomposed `(70, 80)` tuple — reverting the
//       `self.value.set` write re-REDs all of the above (the signal stays at
//       its seed).
//   A symmetric UPPER-thumb drag then preserves `.0`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn range_slider_min_distance_clamps_and_writes_half_tuple_back() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let (received, _watch) = common::watch_changes(&value);
                let rs = range_slider(value.clone())
                    .range(0.0, 100.0)
                    .min_distance(10.0);

                let mut runtime = mount_painted(8301, rs);

                // Press near the LOWER thumb (frac(20) = 0.2 of the track) so
                // the nearest-thumb hit-test grabs the lower thumb, then drag it
                // toward/past the upper thumb (far right of the track).
                let (track_start, track_len) = horizontal_track();
                let press = openapp_geo::space::Point::new (
                     track_start + 0.2 * track_len,
                     SURFACE_H / 2.0,
                );
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }.build());
                openapp_signals::SignalRuntime::flush();
                // Drag the lower thumb to the far right (past the upper thumb at
                // 80). MouseMove while the drag is owned re-maps + cross-clamps.
                let far_right = openapp_geo::space::Point::new (
                     SURFACE_W,
                     SURFACE_H / 2.0,
                );
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                    pos: far_right,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseUp {
                    pos: far_right,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();

                let (lo, hi) = value.peek();
                // min_distance clamp: the lower thumb pins at `upper -
                // min_distance` = 80 - 10 = 70, NEVER crossing the upper. AP#18:
                // reverting the cross-clamp lets `lo` exceed 70.
                assert!(
                    (lo - 70.0).abs() < 1e-3,
                    "p63-08 BEHAVIORAL (a): dragging the LOWER thumb past the upper must pin it at \
                     `upper - min_distance` (= 80 - 10 = 70), never crossing. value.peek().0 = {lo}."
                );
                // Half-tuple preservation: the UPPER half is byte-preserved at
                // 80 after a LOWER-thumb drag. AP#18: a scalar write / clobber
                // of the other half breaks this.
                assert!(
                    (hi - 80.0).abs() < 1e-3,
                    "p63-08 BEHAVIORAL (a): a LOWER-thumb drag must PRESERVE the upper half \
                     byte-for-byte (80.0). value.peek().1 = {hi}."
                );

                // on_change fired with the recomposed `(70, 80)` tuple.
                openapp_signals::SignalRuntime::flush();
                let observed = received.borrow().clone();
                assert!(
                    !observed.is_empty(),
                    "p63-08 BEHAVIORAL (a): on_change must fire on the drag write-back."
                );
                let last = *observed.last().unwrap();
                assert!(
                    (last.0 - 70.0).abs() < 1e-3 && (last.1 - 80.0).abs() < 1e-3,
                    "p63-08 BEHAVIORAL (a): the last on_change tuple equals the recomposed \
                     `(70, 80)`. on_change observed {observed:?}."
                );

                // Symmetric: an UPPER-thumb drag toward the lower preserves `.0`.
                let value2 = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs2 = range_slider(value2.clone()).range(0.0, 100.0).min_distance(10.0);
                let mut runtime2 = mount_painted(8302, rs2);
                let press_upper = openapp_geo::space::Point::new (
                     track_start + 0.8 * track_len,
                     SURFACE_H / 2.0,
                );
                let _ = runtime2.dispatch_event(&openapp_platform::input_recipe::MouseDown {
                    pos: press_upper,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }.build());
                openapp_signals::SignalRuntime::flush();
                // Drag the upper thumb to the far left (past the lower at 20).
                let far_left = openapp_geo::space::Point::new (
                     0.0,
                     SURFACE_H / 2.0,
                );
                let _ = runtime2.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                    pos: far_left,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let _ = runtime2.dispatch_event(&openapp_platform::input_recipe::MouseUp {
                    pos: far_left,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let (lo2, hi2) = value2.peek();
                assert!(
                    (lo2 - 20.0).abs() < 1e-3,
                    "p63-08 BEHAVIORAL (a): an UPPER-thumb drag must PRESERVE the lower half \
                     byte-for-byte (20.0). value.peek().0 = {lo2}."
                );
                assert!(
                    (hi2 - 30.0).abs() < 1e-3,
                    "p63-08 BEHAVIORAL (a): dragging the UPPER thumb past the lower must pin it at \
                     `lower + min_distance` (= 20 + 10 = 30), never crossing. value.peek().1 = {hi2}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL (b) — the BETWEEN-fill paint, driven LIVE: the recorded
//   `MockPainter` op-stream's accent `fill_rrect` SPANS `[frac(lo)..frac(hi)]`
//   (its x-origin offset by the LOW fraction `frac(lo) * track_len`, its width
//   `(frac(hi) - frac(lo)) * track_len`), NOT a left-anchored fill from the
//   track start. AP#18: reverting the between-fill to a left-anchored
//   single-fraction fill makes the accent rect start at the track origin (its
//   x-origin = track_start, width = frac(hi) * track_len) → both geometry
//   asserts re-RED.
//
//   `MockPainter::fill_circle` records as `PaintCall::Other` (no geometry), so
//   the two-thumb count is pinned by the SIBLING surface witness's source-
//   presence `fill_circle(` floor; here the load-bearing op-stream observable
//   is the between-fill rect geometry (the band-aid the AP#18 revert deletes).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn range_slider_paints_between_fill_and_two_thumbs() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let mut rs = range_slider(value.clone()).range(0.0, 100.0);

                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };
                let _geometry_rs_0 = crate::common::prepare_widget_geometry(&mut rs, bounds);
                let mock = paint_into_mock(&rs, bounds);

                // The fraction span the between-fill must occupy: frac(20) = 0.2
                // .. frac(80) = 0.8 over the [0, 100] domain.
                let (track_start, track_len) = horizontal_track();
                let expect_origin_x = track_start + 0.2 * track_len;
                let expect_width = (0.8 - 0.2) * track_len;

                // The accent between-fill is the recorded `FillRrect` whose
                // x-origin is OFFSET from the track start (a left-anchored fill
                // would sit AT the track start). Find a fill rect matching the
                // between-fill geometry.
                let between = mock
                    .rect_fill_calls()
                    .find(|(r, _)| {
                        (r.origin.x - expect_origin_x).abs() < 1.0
                            && (r.size.width - expect_width).abs() < 1.0
                    });
                assert!(
                    between.is_some(),
                    "p63-08 BEHAVIORAL (b): the accent between-fill `fill_rrect` must span \
                     `[frac(lo)..frac(hi)]` — x-origin {expect_origin_x:.2} (offset by the LOW \
                     fraction, NOT the track start {track_start:.2}), width {expect_width:.2} \
                     (= (frac_hi - frac_lo) * track_len). AP#18: a left-anchored single-fraction \
                     fill starts at the track origin and re-REDs this. Recorded fills: {:?}",
                    mock.rect_fill_calls().map(|(r, _)| r).collect::<Vec<_>>()
                );

                // Anti-band-aid: the between-fill x-origin is STRICTLY past the
                // track start (a left-anchored fill would sit at track_start).
                let (between_rect, _) = between.unwrap();
                assert!(
                    between_rect.origin.x > track_start + 1.0,
                    "p63-08 BEHAVIORAL (b): the between-fill must be OFFSET from the track start \
                     ({track_start:.2}) by the LOW fraction — a left-anchored fill (x = track_start) \
                     is the AP#18 revert. between-fill x-origin = {:.2}.",
                    between_rect.origin.x
                );
            });
        });
    });
}

/// The Horizontal track `(start, len)` for the standard `SURFACE_W` × full
/// bounds, matching `RangeSlider`'s `horizontal_track` geometry: the bounds
/// width inset by `TRACK_PAD` (= half the 16px thumb = 8) at each end.
fn horizontal_track() -> (f32, f32) {
    const TRACK_PAD: f32 = 8.0;
    let start = TRACK_PAD;
    let len = SURFACE_W - 2.0 * TRACK_PAD;
    (start, len)
}
