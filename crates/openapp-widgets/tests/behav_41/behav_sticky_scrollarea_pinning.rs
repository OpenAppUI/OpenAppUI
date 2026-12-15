//! **STICKY-ON-SCROLL (v1) CONSUMER-LEVEL behavioral witnesses — the
//! `sticky(child)` wrapper + `Toolbar::sticky(true)` pin a section header to the
//! viewport top inside a REAL [`openapp_widgets::ScrollArea`] driven by its REAL
//! [`openapp_widgets::ScrollController`].**
//!
//! These are the ScrollArea-level mirror of card 1's runtime unit witnesses
//! (`openapp-widget/tests/behav_sticky_edge_pins_paints_and_hit_tests.rs`, which
//! drive stub `Placer`/`Leaf` fixtures). Here the outer viewport is a genuine
//! `scroll_area(...)` and the offset is advanced through the public
//! `ScrollController::scroll_to` API — the exact consumer path an app uses. The
//! wrapper (`sticky(child)`) and `Toolbar::sticky(bool)` are the NEW surface
//! card 2 ships; the pin mechanism itself is card 1's committed runtime path,
//! keyed off `Widget::sticky_edge()`.
//!
//! # RED-FIRST (AP#15, new surface)
//!
//! Authored against a tree WITHOUT `openapp_widgets::sticky` / `Sticky` /
//! `Toolbar::sticky` — the file fails to COMPILE (surface-absent) at that HEAD,
//! the source-presence RED for a net-new public surface. Once the wrapper +
//! builder + `sticky_edge()` wiring land, the arms GREEN. The mechanism is
//! card 1's; this file proves the consumer surface reaches it.
//!
//! # AP#18 revert-replay (per arm)
//!
//! - Neuter `Sticky::sticky_edge()` to `None` → the `sticky(header)` PIN arms
//!   RED (top-of-viewport pixel reverts to the scrolled-under content color)
//!   while the NON-STICKY control stays GREEN (it was byte-identical already).
//! - Neuter `Toolbar::sticky_edge()` to `None` → the `toolbar_sticky_true` PIN
//!   arm RED; the `toolbar_sticky_false` control stays GREEN.
//! - Neuter the hit-test `−pin_y` map (card 1's mechanism) → the hit-test arm
//!   RED (the click misses the pinned header, landing on the ghost content).
//!
//! # Scene geometry (window == viewport 200×300; ScrollArea is the root, so it
//! fills the window)
//!
//! Content column (width 200, gap 0), three fixed-height colored boxes:
//!   FILLER_A  height 100  GREEN   (content y   0..100)
//!   HEADER    height  40  BLUE    (content y 100..140)  ← sticky
//!   FILLER_B  height 400  RED     (content y 140..540)
//! Total content height 540 > 300 viewport → max_y = 240 (genuine Y range).
//!
//! At `scroll_to(y = 150)` (past the header's content-top of 100):
//!   - NON-STICKY control: header top → screen y = 100 − 150 = −10 (scrolled
//!     above the viewport); the viewport TOP (screen y 0) shows content y 150 =
//!     RED (FILLER_B). Top band = RED.
//!   - STICKY: the header PINS at screen y 0..40 = BLUE. Top band = BLUE.
//! The BLUE-vs-RED top band is the band-aid-immune discriminator.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/private/tmp/card2-target \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_sticky_scrollarea_pinning
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{App, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, Sizable, Widget, WidgetApp,
};
use openapp_widgets::{
    button, column, container, scroll_area, sticky, toolbar, Container, Dimension, ScrollController,
};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// ── Geometry + colors ─────────────────────────────────────────────────
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
const W: i32 = 200;
const H: i32 = 300;

const A_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // green (FILLER_A)
const S_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // blue  (sticky HEADER)
const B_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // red   (FILLER_B)
const T_COLOR: Color = Color::rgba(0xF0, 0xA0, 0x10, 0xFF); // amber (toolbar backdrop probe)

/// A fixed-height full-width solid-colored box (a real `Container`).
fn box_of(color: Color, h: f32) -> Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(h))
        .background(Paint::Solid(color))
}

/// A MouseDown-recording leaf (card 1's hit-test idiom) — logs its `name` when
/// the hit-test resolves TO it. Reports a fixed size so the ScrollArea content
/// column places it deterministically.
struct ClickRec {
    name: &'static str,
    w: f32,
    h: f32,
    log: Rc<RefCell<Vec<&'static str>>>,
}
impl Renderable for ClickRec {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ClickRec {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.log.borrow_mut().push(self.name);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "ClickRec"
    }
}

/// Drive one `App::draw` frame onto a throwaway raster surface (commits layout
/// bounds; no pixels inspected here).
fn draw_frame(app: &mut WidgetApp) {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    app.draw(WindowId::MAIN, &mut painter as &mut dyn Painter, VIEWPORT);
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

fn rgb(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), 0xFF]
}

/// Read back a full RGBA snapshot from the painter (consumes it).
fn snapshot(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    rgba
}

/// Mount `root` as the ScrollArea root, warm it up (commit viewport/content
/// size so the offset clamp is live), advance the offset to `scroll_y` through
/// the REAL controller, then render ONE all-dirty frame to a raster surface and
/// return the framebuffer.
fn render_scrolled(
    make_area: impl FnOnce(ScrollController) -> Box<dyn Widget>,
    scroll_y: f32,
) -> Vec<u8> {
    let controller = ScrollController::new();
    let observer = controller.clone();
    let root = openapp_widget::build_arena::paint_build(|| make_area(controller));

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x57_1c_02).unwrap()));
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    // Warmup: layout + paint commit viewport_size / content_size so the offset
    // clamp is live for the scroll_to below.
    {
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut warm = openapp_paint::test_support::build_test_painter(surface);
        runtime.layout(VIEWPORT);
        runtime.paint(&mut warm);
    }

    // Advance the offset through the REAL public controller API.
    observer
        .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, scroll_y));

    // Vacuity: the fixture is genuinely scrollable and the write landed.
    let content = observer.content_size_signal().get();
    let vp = observer.viewport_size_signal().get();
    let max_y = (content.height - vp.height).max(0.0);
    assert!(
        content.height > vp.height + 1.0 && max_y >= scroll_y - 0.5,
        "fixture/vacuity: content must exceed viewport and admit scroll_y={scroll_y}; \
         content {content:?}, vp {vp:?}, max_y {max_y}",
    );
    let landed = observer.offset_signal().get();
    assert!(
        (landed.y - scroll_y).abs() < 0.5,
        "vacuity: scroll_to(y={scroll_y}) must land offset.y≈{scroll_y}; got {landed:?}",
    );

    // Render the scrolled all-dirty frame.
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    runtime.layout(VIEWPORT);
    // This surface is new: it holds none of what the warm frame painted, so
    // the whole tree is owed, whether or not the offset moved.
    runtime.mark_window_paint_dirty_for_test();
    runtime.paint(&mut painter);
    snapshot(painter)
}

/// Build the A/HEADER/B content column; the header is wrapped in `sticky(...)`
/// iff `is_sticky`.
fn asb_scroll_area(controller: ScrollController, is_sticky: bool) -> Box<dyn Widget> {
    openapp_widget::build_arena::paint_build(|| {
        let header = box_of(S_COLOR, 40.0);
        let header_child: Box<dyn Widget> = if is_sticky {
            Box::new(sticky(header))
        } else {
            Box::new(header)
        };
        let content = column()
            .gap(0.0)
            .child(box_of(A_COLOR, 100.0))
            .child_boxed(header_child)
            .child(box_of(B_COLOR, 400.0));
        Box::new(scroll_area(content).with_controller(controller))
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 1 — INTEGRATION PIN: `sticky(header)` pins at the viewport top after a
// controller scroll past it; the NON-STICKY control shows scrolled-under
// content there instead.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sticky_header_pins_at_viewport_top_after_scroll() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // STICKY: after scrolling to y=150, the header pins at screen y 0..40.
            let sticky_fb = render_scrolled(|c| asb_scroll_area(c, true), 150.0);
            // Sample a point solidly inside the pinned band (y≈20, mid-width).
            let top = px(&sticky_fb, 100, 20);
            assert!(
                rgb_within(top, rgb(S_COLOR), 8),
                "STICKY: after scroll_to(y=150) the `sticky(header)` must PIN at the \
                 viewport top — pixel (100,20) must be the header BLUE {:?}; got {top:?}. \
                 (If RED, the wrapper's sticky_edge() is not reaching the runtime pin.)",
                rgb(S_COLOR),
            );

            // CONTROL (non-sticky): the SAME scroll shows FILLER_B (red) at the top —
            // the header scrolled above the viewport. This is the byte-identical
            // in-flow arm the pin arm is measured against.
            let control_fb = render_scrolled(|c| asb_scroll_area(c, false), 150.0);
            let top_ctrl = px(&control_fb, 100, 20);
            assert!(
                rgb_within(top_ctrl, rgb(B_COLOR), 8),
                "CONTROL (non-sticky): after the same scroll_to(y=150) the header must \
                 scroll AWAY — pixel (100,20) shows FILLER_B red {:?}; got {top_ctrl:?}. \
                 (This is the in-flow baseline the pin is discriminated against.)",
                rgb(B_COLOR),
            );

            // Discriminator: the two frames MUST differ at the top band.
            assert!(
                !rgb_within(top, top_ctrl, 8),
                "the sticky and non-sticky top-band pixels must DIFFER (BLUE vs RED) — \
                 if they match, sticky is a no-op. sticky {top:?}, control {top_ctrl:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 2 — BEFORE-THRESHOLD IN-FLOW: below the pin threshold, `sticky(header)`
// paints byte-identically to the non-sticky control (the sticky declaration is
// a no-op until the content scrolls past the header's top).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sticky_header_in_flow_before_threshold_matches_control() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // At scroll_y = 0 the header sits at content y 100..140 = screen y
            // 100..140 in BOTH trees (not yet reached its pin) — same pixels.
            let sticky_fb = openapp_widget::build_arena::paint_build(|| {
                render_scrolled(|c| asb_scroll_area(c, true), 0.0)
            });
            let control_fb = render_scrolled(|c| asb_scroll_area(c, false), 0.0);
            assert_eq!(
                sticky_fb, control_fb,
                "before the pin threshold (scroll_y=0), `sticky(header)` must be a \
                 NO-OP — the framebuffer must be byte-identical to the non-sticky \
                 control (the header paints in flow at screen y 100..140 in both).",
            );

            // Vacuity: the header IS visible in flow at screen y≈120 in both.
            let in_flow = px(&sticky_fb, 100, 120);
            assert!(
                rgb_within(in_flow, rgb(S_COLOR), 8),
                "vacuity: at scroll_y=0 the header paints in flow at screen y≈120 \
                 (content y 100..140) — pixel (100,120) must be header BLUE; got {in_flow:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 3 — PUSH-OUT (parent-clamp): two sections, each `column(sticky(header),
// items)`; scrolling deep into section 2 pushes header 1 out (its parent's
// bottom arrives → the pin is clamped and the header scrolls away). Header 2
// is now the pinned one.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn second_section_scroll_pushes_first_sticky_header_out() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Section 1 (parent height 200): sticky HEADER1 (blue, 40) + body A
            // (green, 160). Section 2 (parent height 400): sticky HEADER2 (red,
            // 40) + body (amber, 360). Total 600 > 300 viewport.
            const H2_COLOR: Color = B_COLOR; // reuse red for header 2
            let make = |c: ScrollController| -> Box<dyn Widget> {
                let sec1 = column()
                    .gap(0.0)
                    .child_boxed(Box::new(sticky(box_of(S_COLOR, 40.0))))
                    .child(box_of(A_COLOR, 160.0));
                let sec2 = column()
                    .gap(0.0)
                    .child_boxed(Box::new(sticky(box_of(H2_COLOR, 40.0))))
                    .child(box_of(T_COLOR, 360.0));
                let outer = column().gap(0.0).child(sec1).child(sec2);
                Box::new(scroll_area(outer).with_controller(c))
            };

            // Scroll to y=300 (== max_y): section 1 (content y 0..200) is entirely
            // above the viewport top (200 < 300), so header 1's parent bottom (200)
            // has passed — header 1 is PUSHED OUT, not pinned at the top. Header 2
            // (content-top 200) is now within its parent (200..600) and pins at
            // the top.
            let fb = render_scrolled(make, 300.0);
            let top = px(&fb, 100, 20);
            assert!(
                rgb_within(top, rgb(H2_COLOR), 8),
                "PUSH-OUT: scrolled deep into section 2 (y=380), header 1's parent \
                 bottom has passed so it is pushed out; header 2 (red) is the pinned \
                 one at the viewport top — pixel (100,20) must be red {:?}; got {top:?}. \
                 (A blue top would mean header 1 wrongly stayed pinned past its parent.)",
                rgb(H2_COLOR),
            );
            assert!(
                !rgb_within(top, rgb(S_COLOR), 8),
                "PUSH-OUT: header 1 (blue) must NOT be pinned at the top after its \
                 parent scrolled out; got {top:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 4 — HIT-TEST: a Button inside the pinned header; a click at the PINNED
// screen position fires ITS handler, not the content ghosting beneath (the
// `−pin_y` hit-test map, card 1's mechanism, reached through the wrapper).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn click_at_pinned_position_hits_the_sticky_header_button() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A MouseDown-recording leaf (card 1's hit-test idiom) inside the
            // sticky header — logs "S" when the hit-test resolves TO it. Below the
            // header is a MouseDown-recording FILLER_B leaf ("B") — the content the
            // header pins OVER. A pin-BLIND hit-test at the pinned position would
            // resolve B (the offset-mapped point lands in B's committed bounds); the
            // −pin_y map must resolve S instead.
            let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
            let s_leaf = ClickRec {
                name: "S",
                w: VIEWPORT.width,
                h: 40.0,
                log: Rc::clone(&log),
            };
            let b_leaf = ClickRec {
                name: "B",
                w: VIEWPORT.width,
                h: 400.0,
                log: Rc::clone(&log),
            };
            let controller = ScrollController::new();
            let observer = controller.clone();
            let area = || {
                let content = column()
                    .gap(0.0)
                    .child(box_of(A_COLOR, 100.0))
                    .child_boxed(Box::new(sticky(s_leaf)))
                    .child(b_leaf);
                WidgetApp::root(scroll_area(content).with_controller(controller))
            };

            let mut app = WidgetApp::new_once(area);

            // Draw once to commit bounds, scroll past the header's content-top
            // (100) so it pins, draw again so the scrolled offset commits into the
            // hit-test path. We scroll to y=130 (past 100, within the committed
            // max_y for this content) so the header pins at screen y 0..40 and the
            // offset lands exactly.
            draw_frame(&mut app);
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 130.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                (landed.y - 130.0).abs() < 0.5,
                "vacuity: scroll_to(y=130) must land (header pins past its content-top \
                 of 100); got {landed:?}",
            );
            draw_frame(&mut app);

            // Click at the PINNED band (screen y 20) — visually the sticky header,
            // but in content coords (y + off = 150) this is FILLER_B. Dispatch a
            // bare MouseDown through the REAL production path (`App::on_event`).
            let pinned_click = Point::new(100.0, 20.0);
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos: pinned_click,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );

            let fired = log.borrow().clone();
            assert_eq!(
                fired,
                vec!["S"],
                "HIT-TEST: a click at the PINNED header position {pinned_click:?} must \
                 resolve to S (the sticky header painted there) via the −pin_y hit-test \
                 map — NOT pass through to B (FILLER_B, whose OFFSET-mapped bounds the \
                 un-pinned point lands in). Got {fired:?}. (If [\"B\"] or [], the sticky \
                 −pin_y map is not reaching the wrapper.)",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 5 — Toolbar::sticky: a toolbar inside a scroll area with `.sticky(true)`
// pins at the viewport top after scroll; `.sticky(false)` scrolls away. This is
// the c75 BEHAVIORAL pair (the band-aid-immune half of the c75 presence guard).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn toolbar_sticky_true_pins_and_false_scrolls_away() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The toolbar paints its OWN opaque chrome (a #F5F5F7 backdrop under a
            // blue Primary button) at content y 100..~130. Because a v0.1 Toolbar
            // shrink-wraps to its content width, its pinned chrome lands at the
            // TOP-LEFT of the viewport (x≈0..44), so we probe there (x=5, y=8): the
            // toolbar's button/backdrop is decidedly NOT the FILLER_B red. Below the
            // toolbar is FILLER_B (red), the color the toolbar pins OVER after
            // scroll — the unambiguous discriminator.
            let make = |is_sticky: bool| {
                move |c: ScrollController| -> Box<dyn Widget> {
                    let bar = toolbar().sticky(is_sticky).child(button("Act"));
                    let content = column()
                        .gap(0.0)
                        .child(box_of(A_COLOR, 100.0))
                        .child_boxed(Box::new(bar))
                        .child(box_of(B_COLOR, 400.0));
                    Box::new(scroll_area(content).with_controller(c))
                }
            };

            // STICKY toolbar: after scroll_to(y=150) the toolbar pins at the top-left
            // — the (5,8) probe is the toolbar's own chrome (NOT the FILLER_B red the
            // toolbar pins over).
            let sticky_fb = render_scrolled(make(true), 150.0);
            let top = px(&sticky_fb, 5, 8);
            assert!(
                !rgb_within(top, rgb(B_COLOR), 8),
                "Toolbar::sticky(true): after scroll_to(y=150) the toolbar must PIN at \
                 the viewport top — the top-left chrome probe (5,8) must NOT be the \
                 scrolled-under FILLER_B red {:?}; got {top:?}. (If RED here, \
                 `.sticky(true)` did not wire sticky_edge() — the c75 real-path guard's \
                 behavioral half.)",
                rgb(B_COLOR),
            );

            // NON-STICKY toolbar: the SAME scroll shows FILLER_B red at (5,8) — the
            // toolbar scrolled away, so its chrome is no longer at the top.
            let control_fb = render_scrolled(make(false), 150.0);
            let top_ctrl = px(&control_fb, 5, 8);
            assert!(
                rgb_within(top_ctrl, rgb(B_COLOR), 8),
                "Toolbar::sticky(false): after the same scroll the toolbar must scroll \
                 AWAY — the (5,8) probe shows FILLER_B red {:?}; got {top_ctrl:?}.",
                rgb(B_COLOR),
            );

            // Discriminator: the sticky-true and sticky-false top-left probes MUST
            // differ (toolbar chrome vs red content) — if they match, the flag is inert.
            assert!(
                !rgb_within(top, top_ctrl, 8),
                "Toolbar::sticky true-vs-false top-left probes must DIFFER — if they \
                 match, the flag is inert. sticky {top:?}, control {top_ctrl:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 6 — GHOST-CLICK GATE vs PINNED INK: a stationary press+release on a
// PINNED sticky widget's ink must NOT be flagged `press_released_outside`.
//
// The gate (runtime.rs, pointer-capture ghost-click fix 933149e41) maps the
// release to content space as `pos + off` and tests the captured target's
// committed (offset-free) bounds. A PINNED widget's ink lands at
// `rect − off + pin_y` — so the content-space mapping must ALSO fold `−pin_y`
// (the same accumulated pin the paint/hit-test/damage mirrors consume). Pin-
// blind, a press+release at the pinned band maps to `committed + pin_y` →
// OUTSIDE the committed bounds → the flag is spuriously true → every
// click-firing widget (Button, Checkbox, Switch, Container) CANCELS its
// activation. Hover/active still work (hit-test is pin-aware), so the
// flagship consumer — a sticky toolbar's buttons — looks alive but never
// clicks once pinned.
//
// RED at HEAD: the recorded flag is `true` for a stationary pinned-band
// press+release. GREENS when the gate folds `accumulated_sticky_pin_for`
// into its content-space mapping. The drag-out clause is the anti-band-aid
// half: a release genuinely off the pinned ink must STILL flag true (so
// deleting the gate, or hardcoding `false`, fails this arm).
// ─────────────────────────────────────────────────────────────────────────

/// A press-recording leaf: on every left `MouseUp` it logs the
/// `EventCtx::press_released_outside` verdict the runtime handed it.
struct PressRec {
    w: f32,
    h: f32,
    flags: Rc<RefCell<Vec<bool>>>,
}
impl Renderable for PressRec {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PressRec {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } => EventResult::Handled,
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                self.flags.borrow_mut().push(ctx.press_released_outside());
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "PressRec"
    }
}

#[test]
fn press_release_on_pinned_sticky_is_not_flagged_released_outside() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Content: A (100) + sticky(PressRec 40) + B (400); the PressRec's
            // committed (offset-free) rect is content y 100..140. At
            // scroll_to(130): pin_y = 130 − 100 = 30; its ink lands at screen
            // y 0..40 (pinned).
            let flags: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(Vec::new()));
            let rec = PressRec {
                w: VIEWPORT.width,
                h: 40.0,
                flags: Rc::clone(&flags),
            };
            let controller = ScrollController::new();
            let observer = controller.clone();
            let content = openapp_widget::build_arena::paint_build(|| {
                column()
                    .gap(0.0)
                    .child(box_of(A_COLOR, 100.0))
                    .child_boxed(Box::new(sticky(rec)))
                    .child(box_of(B_COLOR, 400.0))
            });
            let area = || WidgetApp::root(scroll_area(content).with_controller(controller));
            let mut app = WidgetApp::new_once(area);

            draw_frame(&mut app);
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 130.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                (landed.y - 130.0).abs() < 0.5,
                "vacuity: scroll_to(y=130) must land (the sticky leaf pins past its \
                 content-top of 100); got {landed:?}",
            );
            draw_frame(&mut app);

            // STATIONARY press+release at the PINNED band (screen y 20 — inside
            // the leaf's pinned ink 0..40, OUTSIDE its committed band 100..140).
            let pinned = Point::new(100.0, 20.0);
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = pinned;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = pinned;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(
                flags.borrow().as_slice(),
                &[false],
                "GHOST-CLICK GATE vs PINNED INK (the bug): a STATIONARY press+release \
                 at {pinned:?} — squarely on the sticky leaf's PINNED ink (screen y \
                 0..40) — must record press_released_outside == false. A `true` means \
                 the gate mapped the release with `pos + off` but NO −pin_y fold: \
                 content y = 20 + 130 = 150, outside the committed band 100..140, so \
                 every click-firing widget cancels its activation while pinned.",
            );

            // ANTI-BAND-AID: a press on the pinned ink whose release lands OFF the
            // pinned ink (dragged down into the content) must STILL flag true —
            // the gate stays live under the pin fold (release content y =
            // 250 + 130 − 30 = 350, genuinely outside 100..140).
            flags.borrow_mut().clear();
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = pinned;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let outside = Point::new(100.0, 250.0);
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = outside;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(
                flags.borrow().as_slice(),
                &[true],
                "ANTI-BAND-AID: press at the pinned band {pinned:?} then release at \
                 {outside:?} (off the pinned ink) must STILL record \
                 press_released_outside == true — the −pin_y fold must not disable \
                 the drag-out cancellation the gate exists for.",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Arm 7 — FLAGSHIP CONSUMER: a Button inside `sticky(...)` fires `on_click`
// for a stationary press+release at its PINNED position. In-flow click first
// (positive control at scroll 0), then the pinned click — so a RED here is
// unambiguously the pinned case, never a dead button.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn button_on_click_fires_at_pinned_sticky_position() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let clicks: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let clicks_in = Rc::clone(&clicks);
            let btn = button("Act")
                .width(Dimension::Px(VIEWPORT.width))
                .height(Dimension::Px(40.0));
            let _sub_btn_clicked = btn
                .clicked()
                .subscribe(move |_| clicks_in.set(clicks_in.get() + 1));
            let controller = ScrollController::new();
            let observer = controller.clone();
            let content = openapp_widget::build_arena::paint_build(|| {
                column()
                    .gap(0.0)
                    .child(box_of(A_COLOR, 100.0))
                    .child_boxed(Box::new(sticky(btn)))
                    .child(box_of(B_COLOR, 400.0))
            });
            let area = || WidgetApp::root(scroll_area(content).with_controller(controller));
            let mut app = WidgetApp::new_once(area);

            draw_frame(&mut app);

            // POSITIVE CONTROL — in-flow click (scroll 0): the button sits at
            // screen y 100..140; a stationary press+release there must click.
            // Proves the button + geometry are live before the pinned probe.
            let in_flow = Point::new(100.0, 120.0);
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = in_flow;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = in_flow;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                clicks.get(),
                1,
                "POSITIVE CONTROL: an in-flow (unscrolled) press+release at \
                 {in_flow:?} must fire on_click once — if this fails the fixture \
                 geometry is wrong, not the pin fold.",
            );

            // Pin the button (scroll past its content-top of 100 → pin_y = 30;
            // ink at screen y 0..40) and click its PINNED ink.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 130.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                (landed.y - 130.0).abs() < 0.5,
                "vacuity: scroll_to(y=130) must land; got {landed:?}",
            );
            draw_frame(&mut app);

            let pinned = Point::new(100.0, 20.0);
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = pinned;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = pinned;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                clicks.get(),
                2,
                "FLAGSHIP CONSUMER (the bug): a stationary press+release at the \
                 button's PINNED ink {pinned:?} must fire on_click (count 1 → 2). \
                 Hover/active work (pin-aware hit-test) but the ghost-click gate \
                 maps the release pin-BLIND (`pos + off`, no −pin_y), flags \
                 press_released_outside, and Button cancels the activation — a \
                 sticky toolbar's buttons never click once pinned.",
            );
        });
    });
}
