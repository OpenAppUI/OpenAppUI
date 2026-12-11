// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! **G12 event-space re-contract — CONTROL + COMPOSITION witnesses.**
//!
//! These are the `Slider`-side (pos-consuming control) half of the
//! `DESIGN_EVENT_SPACE.md` witness plan (W3/W4/W5 + the G1 zero-delta parity
//! guard). They pin the re-contract that `Widget::handle` must receive a
//! spatial `pos` in the RECIPIENT's committed-bounds coordinate space:
//!
//! ```text
//! off   = accumulated_scroll_offset_for(arena, id)
//! pin_y = accumulated_sticky_pin_for(arena, bounds, id)
//! pos'  = (pos.x + off.x, pos.y + off.y − pin_y)
//! ```
//!
//! # Why these are RED at HEAD, for the RIGHT reason (not a harness error)
//!
//! `Slider::drag_to` maps the pointer against `cached_bounds`, which is the
//! widget's COMMITTED (offset-free, content-space) rect — the same rect
//! `Runtime::bounds_snapshot_for_test()` reports (`shadow.rs::absolute_rects`).
//! The hit-test descent ALREADY folds `+off` (and `−pin_y` for sticky) — that
//! machinery is landed, so a window-space click over a scrolled/pinned slider
//! correctly ROUTES to the slider's `handle`. The one remaining window-space
//! leak is the `pos` payload `dispatch::dispatch` hands to `handle`
//! untranslated. So at HEAD the slider's `MouseDown` arm receives the raw
//! WINDOW pos, its `cached_bounds.contains(pos)` gate (slider.rs) rejects it
//! (the window point sits OUTSIDE the offset-free committed band), the press is
//! dropped, and the bound value stays at its seed. After the re-contract
//! `dispatch` delivers `pos'` (content-space), the gate passes and the value
//! lands on the CLICKED SCREEN POINT.
//!
//! Each RED test contains a POSITIVE CONTROL first: the identical
//! slider-relative click on the UNSCROLLED tree lands frac 0.5. That control
//! passes at HEAD, proving routing + geometry + the `dispatch_event` path all
//! work — so the scrolled/pinned RED that follows isolates the scroll/sticky
//! delta as the sole cause (never a dead fixture).
//!
//! # Discriminator
//!
//! Every witness uses a VERTICAL slider (value ← `pos.y`) inside a VERTICALLY
//! scrolled viewport, and clicks the on-screen track CENTRE. A centre click
//! maps to frac 0.5 EXACTLY for any track height (the `TRACK_PAD` insets cancel
//! at the midpoint), so the post-fix expected value is a clean `0.5` with
//! `range(0.0, 1.0)` — decisively distinct from the seed `0.0` an offset-blind
//! HEAD leaves behind.
//!
//! - **G1** (GREEN guard, PASSES at HEAD, stays green): zero-offset centre
//!   click → 0.5 (zero-delta parity pin; the unscrolled math is unchanged).
//! - **W3** (RED): a single ScrollArea scrolled by `off.y` → value maps through
//!   `+off`.
//! - **W4** (RED): NESTED ScrollAreas → the delta is `outer.off + inner.off`.
//! - **W5** (RED): a `sticky(...)`-pinned slider scrolled past its pin
//!   threshold → value maps through `−pin_y` as well as `+off`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test redx_g12_scrolled_controls
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{
    column, container, scroll_area, sticky, Container, Dimension, Orientation, ScrollController,
    Slider,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
const W: i32 = 200;
const H: i32 = 300;

/// The post-fix expected value for a centre click, and its tolerance.
const CENTER_FRAC: f32 = 0.5;
const TOL: f32 = 0.02;

/// A fixed-height, full-width filler (a real `Container`). It only needs to
/// occupy layout space so the content column exceeds the viewport (scrollable)
/// — no pixels are inspected in this file; the witness reads the bound value
/// signal.
fn filler(h: f32) -> Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(h))
}

/// A VERTICAL slider over the default `0.0..=1.0` domain, no `.step()` (so the
/// mapping is continuous and a centre click resolves to exactly frac 0.5).
fn vslider(value: Signal<f32>) -> Slider {
    Slider::new(value)
        .range(0.0, 1.0)
        .orientation(Orientation::Vertical)
}

/// Mount `root` as the runtime root.
fn mount(root: Box<dyn Widget>, seed: u64) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt
}

/// One layout + paint pass. Commits the offset-free content-space bounds AND
/// the ScrollArea viewport/content sizes (so the offset clamp + hit-test folds
/// are live). Uses a throwaway raster surface (the proven scrolled-commit path
/// from `behav_sticky_scrollarea_pinning.rs`).
fn pump(rt: &mut Runtime) {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    rt.layout(VIEWPORT);
    rt.paint(&mut painter);
}

/// The slider's COMMITTED (offset-free, content-space) rect — the exact rect
/// `Slider::cached_bounds` holds and `drag_to` maps against. Located by
/// `type_name()` so identification never depends on geometry guesses; asserts
/// there is exactly one slider in the tree.
fn slider_rect(rt: &Runtime) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let mut found: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> = None;
    for (id, r) in rt.bounds_snapshot_for_test() {
        if rt.arena().get(id).map(|w| w.type_name()) == Some("Slider") {
            assert!(
                found.is_none(),
                "fixture: expected exactly one Slider in the tree; found a second at {r:?}"
            );
            found = Some(r);
        }
    }
    found.expect("fixture: the Slider's committed bounds must be present in the snapshot")
}

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` (mirrors `slider_behavior.rs`) —
/// `Slider::paint` reads it, and the cached handle must outlive every per-test
/// scope under the shared worker thread.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

// ─────────────────────────────────────────────────────────────────────────
// G1 — GREEN GUARD (must PASS at HEAD and stay green): zero scroll offset.
//
// A vertical slider in a scrollable (but UN-scrolled) ScrollArea. The click at
// the on-screen track centre == the content-space centre (delta = 0), so the
// window-space `pos` the handler receives today is already correct. This is
// the zero-delta parity pin: the re-contract must leave the unscrolled math
// byte-identical (`pos' == pos` when `off == 0` and `pin_y == 0`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn g1_zero_offset_center_click_maps_to_frac_half() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let controller = ScrollController::new();
                let observer = controller.clone();
                // phase7.3 session-only construction (ADR §3.1): the tree is
                // inserted into the test's own runtime arena, so build it
                // under a pending-mode detached session.
                let root: Box<dyn Widget> = openapp_widget::build_arena::paint_build(|| {
                    let content = column()
                        .gap(0.0)
                        .child(filler(100.0))
                        .child(vslider(value.clone()))
                        .child(filler(400.0));
                    Box::new(scroll_area(content).with_controller(controller))
                });
                let mut rt = mount(root, 0x671_201);
                pump(&mut rt);

                // Vacuity: the fixture IS scrollable (content exceeds viewport)
                // but is NOT scrolled — the delta is genuinely zero.
                let vp = observer.viewport_size_signal().get();
                let cs = observer.content_size_signal().get();
                assert!(
                    cs.height > vp.height + 1.0,
                    "G1 fixture: content ({cs:?}) must exceed the viewport ({vp:?}) so the \
                     zero-offset case is a real (not vacuous) parity pin"
                );
                assert_eq!(
                    observer.offset_signal().get(),
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0),
                    "G1 fixture: the ScrollArea must be un-scrolled (offset == 0)"
                );

                let sr = slider_rect(&rt);
                let cx = sr.origin.x + sr.size.width * 0.5;
                let cy = sr.origin.y + sr.size.height * 0.5;

                // At zero offset the on-screen centre IS the content centre.
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let got = value.peek();
                assert!(
                    (got - CENTER_FRAC).abs() < TOL,
                    "G1 (zero-delta parity): an unscrolled MouseDown at the slider centre \
                     {:?} must map to frac {CENTER_FRAC}; got {got}. This must hold at HEAD \
                     and stay green after the re-contract (pos' == pos when off == pin == 0).",
                    Point::new(cx, cy)
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3 — RED: Slider inside a VERTICALLY SCROLLED ScrollArea.
//
// A MouseDown at the on-screen track centre must set the bound value to the
// CLICKED SCREEN POINT — content point = window point + off. Offset-blind
// delivery hands the widget the raw window pos (which sits above the committed
// content band → dropped), so the value stays at its seed. RED at HEAD.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn w3_slider_in_scrolled_scrollarea_maps_through_offset() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let controller = ScrollController::new();
                let observer = controller.clone();
                // phase7.3 session-only construction (ADR §3.1): the tree is
                // inserted into the test's own runtime arena, so build it
                // under a pending-mode detached session.
                let root: Box<dyn Widget> = openapp_widget::build_arena::paint_build(|| {
                    let content = column()
                        .gap(0.0)
                        .child(filler(100.0))
                        .child(vslider(value.clone()))
                        .child(filler(400.0));
                    Box::new(scroll_area(content).with_controller(controller))
                });
                let mut rt = mount(root, 0x671_203);
                pump(&mut rt);

                let sr = slider_rect(&rt);
                let cx = sr.origin.x + sr.size.width * 0.5;
                let cy = sr.origin.y + sr.size.height * 0.5;

                // POSITIVE CONTROL (off == 0): the identical centre click lands
                // frac 0.5 — proves routing + geometry + the dispatch path work
                // before the scrolled probe.
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let control = value.peek();
                assert!(
                    (control - CENTER_FRAC).abs() < TOL,
                    "W3 positive control: an UNSCROLLED centre click must map to frac \
                     {CENTER_FRAC} (fixture/routing sanity); got {control}"
                );

                // Scroll down; the slider's on-screen position now differs from
                // its content position by off.y.
                value.set(0.0);
                observer.scroll_to(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 100.0),
                );
                let off = observer.offset_signal().get();
                assert!(
                    (off.y - 100.0).abs() < 0.5,
                    "W3 vacuity: scroll_to(y=100) must land; got {off:?}"
                );
                pump(&mut rt);

                // Window point over the ON-SCREEN slider centre.
                let win = openapp_geo::space::Point::new(cx, cy - off.y);
                // The on-screen click sits ABOVE the offset-free committed band,
                // so an offset-blind handler drops it (value stays at seed).
                assert!(
                    win.y < sr.origin.y,
                    "W3 fixture: the on-screen click ({}) must be offset from the committed \
                     content band (top {}) so the discriminator is real",
                    win.y,
                    sr.origin.y
                );

                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let got = value.peek();
                assert!(
                    (got - CENTER_FRAC).abs() < TOL,
                    "W3 (RED@HEAD): a MouseDown at the on-screen slider centre {win:?}, inside \
                     a ScrollArea scrolled by off.y={}, must set the bound value to the CONTENT \
                     point (win.y + off.y = {}) → frac {CENTER_FRAC}; got {got}. Offset-blind \
                     delivery hands the slider the raw window pos {win:?}, which misses the \
                     committed content band {sr:?}, so the press is dropped and the value stays \
                     at its seed.",
                    off.y,
                    win.y + off.y
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W4 — RED: NESTED ScrollAreas — the offsets ACCUMULATE.
//
// A vertical slider inside the INNER ScrollArea, with BOTH the outer and inner
// viewports scrolled by different amounts. The delivered content point must be
// `window + (outer.off + inner.off)`. RED at HEAD (offset-blind).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn w4_nested_scrollareas_accumulate_offsets() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let outer_ctrl = ScrollController::new();
                let inner_ctrl = ScrollController::new();
                let outer_obs = outer_ctrl.clone();
                let inner_obs = inner_ctrl.clone();

                // Inner viewport 200×250; inner content 80 + 160 + 200 = 440
                // (> 250, scrollable). The slider centre is visible at inner
                // off 0 (for the control) AND at inner off 80 (for the probe).
                // phase7.3 session-only construction (ADR §3.1): the tree is
                // inserted into the test's own runtime arena, so build it
                // under a pending-mode detached session.
                let root: Box<dyn Widget> = openapp_widget::build_arena::paint_build(|| {
                    let inner_content = column()
                        .gap(0.0)
                        .child(filler(80.0))
                        .child(vslider(value.clone()))
                        .child(filler(200.0));
                    let inner_area = scroll_area(inner_content)
                        .width(Dimension::Px(VIEWPORT.width))
                        .height(Dimension::Px(250.0))
                        .with_controller(inner_ctrl);

                    // Outer content 60 + 250 + 200 = 510 (> 300, scrollable).
                    let outer_content = column()
                        .gap(0.0)
                        .child(filler(60.0))
                        .child(inner_area)
                        .child(filler(200.0));
                    Box::new(scroll_area(outer_content).with_controller(outer_ctrl))
                });
                let mut rt = mount(root, 0x671_204);
                pump(&mut rt);

                let sr = slider_rect(&rt);
                let cx = sr.origin.x + sr.size.width * 0.5;
                let cy = sr.origin.y + sr.size.height * 0.5;

                // POSITIVE CONTROL (both offsets 0): the centre is visible and
                // maps to frac 0.5.
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let control = value.peek();
                assert!(
                    (control - CENTER_FRAC).abs() < TOL,
                    "W4 positive control: an unscrolled centre click must map to frac \
                     {CENTER_FRAC} (fixture/routing sanity); got {control}"
                );

                // Scroll BOTH viewports by different amounts.
                value.set(0.0);
                outer_obs.scroll_to(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 50.0),
                );
                inner_obs.scroll_to(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 80.0),
                );
                let outer_off = outer_obs.offset_signal().get();
                let inner_off = inner_obs.offset_signal().get();
                assert!(
                    (outer_off.y - 50.0).abs() < 0.5 && (inner_off.y - 80.0).abs() < 0.5,
                    "W4 vacuity: both scroll_to writes must land; outer {outer_off:?}, \
                     inner {inner_off:?}"
                );
                pump(&mut rt);

                let delta_y = outer_off.y + inner_off.y;
                let win = openapp_geo::space::Point::new(cx, cy - delta_y);
                assert!(
                    win.y < sr.origin.y,
                    "W4 fixture: the on-screen click ({}) must be offset from the committed \
                     content band (top {}) by the accumulated delta {delta_y}",
                    win.y,
                    sr.origin.y
                );

                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let got = value.peek();
                assert!(
                    (got - CENTER_FRAC).abs() < TOL,
                    "W4 (RED@HEAD): a MouseDown at the on-screen slider centre {win:?} inside \
                     NESTED ScrollAreas (outer.off.y={}, inner.off.y={}) must map through the \
                     ACCUMULATED delta {delta_y} (content y = {}) → frac {CENTER_FRAC}; got \
                     {got}. If the delta folds only one viewport (or none), the window pos \
                     misses the committed band {sr:?} and the value stays at its seed.",
                    outer_off.y,
                    inner_off.y,
                    win.y + delta_y
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W5 — RED: STICKY-PINNED slider in a scrolled viewport.
//
// A vertical slider wrapped in `sticky(...)`; the viewport is scrolled far
// enough that the sticky child is PINNED at the top. A click at the on-screen
// (pinned) track centre must map through `−pin_y` as well as `+off`: the
// delivered content point is `window + off − pin_y`. RED at HEAD.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn w5_sticky_pinned_slider_maps_through_pin_and_offset() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let controller = ScrollController::new();
                let observer = controller.clone();
                // A (100) + sticky(slider 160) + B (400): the slider's committed
                // content-top is 100; scrolling past it pins the slider at the
                // viewport top.
                // phase7.3 session-only construction (ADR §3.1): the tree is
                // inserted into the test's own runtime arena, so build it
                // under a pending-mode detached session.
                let root: Box<dyn Widget> = openapp_widget::build_arena::paint_build(|| {
                    let content = column()
                        .gap(0.0)
                        .child(filler(100.0))
                        .child(sticky(vslider(value.clone())))
                        .child(filler(400.0));
                    Box::new(scroll_area(content).with_controller(controller))
                });
                let mut rt = mount(root, 0x671_205);
                pump(&mut rt);

                let sr = slider_rect(&rt);
                let cx = sr.origin.x + sr.size.width * 0.5;
                let cy = sr.origin.y + sr.size.height * 0.5;

                // POSITIVE CONTROL (off == 0, NOT yet pinned): in-flow centre
                // click maps to frac 0.5.
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = openapp_geo::space::Point::new(cx, cy);
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let control = value.peek();
                assert!(
                    (control - CENTER_FRAC).abs() < TOL,
                    "W5 positive control: an un-pinned (off=0) in-flow centre click must map \
                     to frac {CENTER_FRAC} (fixture/routing sanity); got {control}"
                );

                // Scroll PAST the slider's content-top (100) so it pins.
                value.set(0.0);
                observer.scroll_to(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 130.0),
                );
                let off = observer.offset_signal().get();
                assert!(
                    (off.y - 130.0).abs() < 0.5,
                    "W5 vacuity: scroll_to(y=130) must land; got {off:?}"
                );
                assert!(
                    off.y > sr.origin.y,
                    "W5 vacuity: the offset ({}) must exceed the slider's committed content-top \
                     ({}) so the sticky child is genuinely PINNED",
                    off.y,
                    sr.origin.y
                );
                pump(&mut rt);

                // pin_y = off − committed_top; the pinned ink sits at screen
                // y = committed − off + pin_y = committed − committed_top. So the
                // pinned centre is on screen at y = committed_centre − committed_top
                // = height/2, independent of off.
                let pin_y = off.y - sr.origin.y;
                let win = openapp_geo::space::Point::new(cx, cy - off.y + pin_y);
                assert!(
                    (win.y - sr.size.height * 0.5).abs() < 0.5,
                    "W5 fixture: the pinned on-screen centre must be at height/2 ({}); got {}",
                    sr.size.height * 0.5,
                    win.y
                );
                // The pinned on-screen point sits ABOVE the committed content
                // band — offset-blind (and pin-blind) delivery drops it.
                assert!(
                    win.y < sr.origin.y,
                    "W5 fixture: the pinned on-screen click ({}) must be offset from the \
                     committed content band (top {})",
                    win.y,
                    sr.origin.y
                );

                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                });
                let _ = rt.dispatch_event(&{
                    let __w606_input_0 = win;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                });
                let got = value.peek();
                assert!(
                    (got - CENTER_FRAC).abs() < TOL,
                    "W5 (RED@HEAD): a MouseDown at the PINNED on-screen slider centre {win:?} \
                     (off.y={}, pin_y={pin_y}) must map through −pin_y as well as +off (content \
                     y = win.y + off.y − pin_y = {}) → frac {CENTER_FRAC}; got {got}. The \
                     pin-aware hit-test routes the click to the slider, but offset/pin-blind \
                     delivery hands it the raw window pos, which misses the committed band \
                     {sr:?}, so the value stays at its seed.",
                    off.y,
                    win.y + off.y - pin_y
                );
            });
        });
    });
}
