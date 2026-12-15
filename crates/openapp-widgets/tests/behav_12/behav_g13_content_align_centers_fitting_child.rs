// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! **G13 / Card A — `ScrollArea::content_align(Alignment)` places a child
//! that FITS the viewport.**
//!
//! AP#15 behavioral witness for the new `content_align` builder (ARCH §3.9).
//! The document-editor pattern centers a fixed-size page in a wide workspace:
//! `scroll_area(page).horizontal(true).content_align(Alignment::Center)`. When
//! the child is SMALLER than the viewport on an axis there is positive slack;
//! the alignment pad places it, flowing through the ONE `Widget::scroll_offset`
//! reader so paint AND events (the G12 re-contract folds the same offset) honor
//! it together.
//!
//! # Fixture
//!
//! A `FixedLeaf` custom leaf (no hooks — measured once, frozen Length×Length):
//!  - reports a FIXED `w × h` via `Renderable::layout` (constraint-ignoring),
//!  - paints a saturated MAIN fill over its whole bounds + a distinct MARKER
//!    stripe over its LOCAL left edge (`[0, MARK_W)`), so a horizontal shift is
//!    pixel-observable,
//!  - records the pos of the last `MouseDown` it receives (recipient space).
//!
//! Viewport 800×200 throughout.
//!
//! # Arms (band-aid-immune)
//!
//! - **ARM-1 placement pixels** — a 300×100 leaf under `content_align(Center)`
//!   is horizontally centered: the band's left edge ≈ (800−300)/2 = 250 (first
//!   non-background column), x≈400 is MAIN fill, x≈50 and x≈750 are background.
//! - **ARM-2 event space** — a `MouseDown` at window (400,100) driven through
//!   `Runtime::dispatch_event` (the `invoke_handle` choke point) reaches the
//!   leaf with recipient x ≈ 150 (= 400 − 250 pad). A paint-only centering
//!   leaves this RED — the band-aid killer.
//! - **ARM-3 overflow control** — a 1200-wide leaf OVERFLOWS X: the band
//!   left-anchors (alignment ignored), and `scroll_to(x=1e5)` clamps to ≈400
//!   and shifts the MARKER stripe off-screen (pixel proof).
//! - **ARM-4 default unchanged** — no `content_align()` call: the 300-wide leaf
//!   anchors LEFT (byte-identical to pre-Card-A behavior).
//! - **ARM-5 vertical** — `content_align(Center)` with a 300×50 leaf also
//!   centers on Y (top margin ≈ (200−50)/2 = 75).
//!
//! Pre-fix the file is RED via E0599 (`content_align` absent). The fix commit
//! flips it green.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_g13_content_align_centers_fitting_child
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Alignment, Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Geometry ────────────────────────────────────────────────────────────────
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 200.0,
};
const W: i32 = 800;
const H: i32 = 200;

/// Local-left marker stripe width (proves horizontal shift in ARM-3).
const MARK_W: f32 = 40.0;

const BG: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF); // surface clear
const MAIN: Color = Color::rgba(0xE0, 0x18, 0x18, 0xFF); // saturated red body
const MARKER: Color = Color::rgba(0x18, 0xC0, 0x30, 0xFF); // green left stripe

/// A fixed-size, hook-free leaf. `layout` ignores its constraints and reports
/// `w × h`; `paint` fills MAIN over its bounds + a MARKER stripe over the LOCAL
/// left edge; `handle` records the recipient-space pos of the last `MouseDown`.
struct FixedLeaf {
    w: f32,
    h: f32,
    last_down: Rc<Cell<Option<openapp_geo::space::Point<openapp_geo::space::Committed>>>>,
}

impl FixedLeaf {
    fn new(
        w: f32,
        h: f32,
    ) -> (
        Self,
        Rc<Cell<Option<openapp_geo::space::Point<openapp_geo::space::Committed>>>>,
    ) {
        let cell = Rc::new(Cell::new(None));
        (
            FixedLeaf {
                w,
                h,
                last_down: cell.clone(),
            },
            cell,
        )
    }
}

impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            openapp_geo::space::Rect {
                origin: bounds.origin,
                size: Size {
                    width: self.w,
                    height: self.h,
                },
            },
            &Paint::Solid(MAIN),
        );
        ctx.painter.fill_rect(
            openapp_geo::space::Rect {
                origin: bounds.origin,
                size: Size {
                    width: MARK_W,
                    height: self.h,
                },
            },
            &Paint::Solid(MARKER),
        );
    }
}

impl Widget for FixedLeaf {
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

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { pos, .. } = event {
            self.last_down.set(Some(*pos));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

/// A fresh white raster surface + painter (mirrors the pixel-witness idiom).
fn fresh_white_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

/// One layout + paint pass onto a fresh white surface; returns the RGBA frame.
fn paint_frame(rt: &mut Runtime) -> Vec<u8> {
    let mut painter = fresh_white_painter();
    rt.layout(VIEWPORT);
    rt.paint(&mut painter);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).expect("drain");
    read_rgba(&mut surface)
}

fn read_rgba(surface: &mut skia_safe::Surface) -> Vec<u8> {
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

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn is_color(p: [u8; 4], c: Color) -> bool {
    p[0].abs_diff(c.r()) <= 40 && p[1].abs_diff(c.g()) <= 40 && p[2].abs_diff(c.b()) <= 40
}

fn is_background(p: [u8; 4]) -> bool {
    is_color(p, BG)
}

// phase7.3 06c §1 idiom — the helper is closure-ified: the runtime is minted
// FIRST and the builder expression runs inside `rt.scope_run` (the ambient
// build-arena session), then the id-bearing parent goes through the funnel.
fn mount<W: Widget + 'static>(area: impl FnOnce() -> W, seed: u64) -> (Runtime, u64) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let area = rt.scope_run(area);
    let (id, _h) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    (rt, seed)
}

/// Diagnostic frame-dump path (`OPENAPP_DUMP_DIR` or the OS temp dir; Windows-port Wave 0, dev-09).
fn dump_path() -> std::path::PathBuf {
    openapp_platform::headless::dump_dir("behav_g13_content_align_centers_fitting_child")
        .join("g13_a_centered.png")
}

// ─────────────────────────────────────────────────────────────────────────
// ARM-1 — placement pixels: a fitting child is horizontally centered.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arm1_center_places_fitting_child_pixels() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            let (leaf, _cell) = FixedLeaf::new(300.0, 100.0);
            let area = move || {
                scroll_area(leaf)
                    .with_controller(controller)
                    .horizontal(true)
                    .content_align(Alignment::Center)
            };
            let (mut rt, _) = mount(area, 0x671_3A1);

            // Render + framedump.
            let mut painter = fresh_white_painter();
            rt.layout(VIEWPORT);
            rt.paint(&mut painter);
            let mut surface =
                openapp_paint::test_support::drain_test_painter(painter).expect("drain");
            {
                let __w606_input_0 = &mut surface;
                let __w606_input_1 = &dump_path().display().to_string();
                let surface: &mut skia_safe::Surface = __w606_input_0;
                let path: &str = __w606_input_1;
                let _ = openapp_paint::test_support::golden::write_surface_png(
                    surface,
                    std::path::Path::new(path),
                );
            };
            let frame = read_rgba(&mut surface);

            // Vacuity: the child FITS (content < viewport on X).
            let content = observer.content_size_signal().get();
            let vp = observer.viewport_size_signal().get();
            assert!(
                content.width + 1.0 < vp.width,
                "ARM-1 vacuity: the 300-wide leaf must FIT the {}-wide viewport \
                 (content {content:?}); else there is no centering slack",
                vp.width,
            );

            // The band spans the vertically-centered rows [50,150]; probe y=100.
            let y = 100;

            // Left edge ≈ (800-300)/2 = 250: first non-background column.
            let mut left = None;
            for x in 0..W as u32 {
                if !is_background(px(&frame, x, y)) {
                    left = Some(x);
                    break;
                }
            }
            let left = left.expect("ARM-1: a non-background band must be present at y=100");
            assert!(
                (left as i32 - 250).abs() <= 2,
                "ARM-1 (center left edge): the centered 300-wide band's left edge \
                 must be ≈250 (= (800−300)/2); got {left}. A missing/incorrect \
                 content_align pad leaves the band at the LEFT (edge 0).",
            );

            // Center column is MAIN fill (past the 40px marker stripe).
            assert!(
                is_color(px(&frame, 400, y), MAIN),
                "ARM-1 (center fill): the band center (x=400,y=100) must be the \
                 MAIN body color; got {:?}",
                px(&frame, 400, y),
            );

            // Both wide margins are background.
            assert!(
                is_background(px(&frame, 50, y)),
                "ARM-1 (left margin): x=50 must be background; got {:?}",
                px(&frame, 50, y),
            );
            assert!(
                is_background(px(&frame, 750, y)),
                "ARM-1 (right margin): x=750 must be background; got {:?}",
                px(&frame, 750, y),
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ARM-2 — event space: the visual center maps to the content center.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arm2_center_maps_click_into_content_space() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let (leaf, cell) = FixedLeaf::new(300.0, 100.0);
            let area = move || {
                scroll_area(leaf)
                    .with_controller(controller)
                    .horizontal(true)
                    .content_align(Alignment::Center)
            };
            let (mut rt, _) = mount(area, 0x671_3A2);
            let _ = paint_frame(&mut rt);

            // Drive a MouseDown through the runtime dispatch path (invoke_handle
            // choke point runs — NOT a direct widget.handle call).
            let _ = rt.dispatch_event(&{
                let __w606_input_0 = openapp_geo::space::Point::new(400.0, 100.0);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });

            let got = cell.get().expect(
                "ARM-2: the leaf must receive the MouseDown (window (400,100) is \
                 over the centered band [250,550]×[50,150])",
            );
            assert!(
                (got.x - 150.0).abs() <= 2.0,
                "ARM-2 (event space): a MouseDown at the visual center (window \
                 x=400) must reach the leaf at recipient x ≈ 150 (= 400 − 250 \
                 pad — the content center); got {got:?}. A paint-only centering \
                 that does NOT flow the pad through scroll_offset leaves the \
                 delivered pos at the raw window x (≈400) → RED.",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ARM-3 — overflow control: alignment ignored + normal scroll on X.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arm3_overflowing_child_left_anchors_and_scrolls() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            let (leaf, _cell) = FixedLeaf::new(1200.0, 100.0);
            let area = move || {
                scroll_area(leaf)
                    .with_controller(controller)
                    .horizontal(true)
                    .content_align(Alignment::Center)
            };
            let (mut rt, _) = mount(area, 0x671_3A3);
            let before = paint_frame(&mut rt);

            let content = observer.content_size_signal().get();
            let vp = observer.viewport_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);
            assert!(
                max_x > 1.0,
                "ARM-3 vacuity: the 1200-wide leaf must OVERFLOW the {}-wide \
                 viewport (content {content:?}); max_x={max_x}",
                vp.width,
            );

            // The band's Y is centered (100<200): probe y=100. At offset 0 the
            // MARKER stripe sits at the LEFT edge — alignment ignored on X.
            let y = 100;
            assert!(
                is_color(px(&before, 10, y), MARKER),
                "ARM-3 (left-anchored): an OVERFLOWING child must ignore \
                 content_align on X and paint from the LEFT edge, so the MARKER \
                 stripe is at x=10; got {:?}",
                px(&before, 10, y),
            );

            // scroll_to(x=1e5) clamps to max_x and shifts the marker off-screen.
            observer.scroll_to(openapp_geo::space::Point::new(100_000.0, 0.0));
            let landed = observer.offset_signal().get();
            assert!(
                (landed.x - max_x).abs() < 1.0,
                "ARM-3 vacuity: scroll_to(x=1e5) must clamp to max_x={max_x}; \
                 got {landed:?}",
            );
            let after = paint_frame(&mut rt);
            assert!(
                is_color(px(&after, 10, y), MAIN) && !is_color(px(&after, 10, y), MARKER),
                "ARM-3 (scroll shifts): after scrolling to max_x the MARKER \
                 stripe has moved off the left edge, so x=10 is now the MAIN \
                 body (not MARKER); got {:?}",
                px(&after, 10, y),
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ARM-4 — default (no content_align) is byte-identical: LEFT anchor.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arm4_default_left_anchors() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let (leaf, _cell) = FixedLeaf::new(300.0, 100.0);
            // NO .content_align() — default TopLeft.
            let area = move || {
                scroll_area(leaf)
                    .with_controller(controller)
                    .horizontal(true)
            };
            let (mut rt, _) = mount(area, 0x671_3A4);
            let frame = paint_frame(&mut rt);

            // Default TopLeft: band at top-left [0,300]×[0,100]; probe y=50.
            let y = 50;
            assert!(
                !is_background(px(&frame, 10, y)),
                "ARM-4 (left anchor): with no content_align the 300-wide band \
                 must sit at the LEFT (x=10 is band); got {:?}",
                px(&frame, 10, y),
            );
            assert!(
                is_background(px(&frame, 400, y)),
                "ARM-4 (right is empty): x=400 must be background (the band ends \
                 at x=300); got {:?}. A stray centering pad on the DEFAULT would \
                 push ink here.",
                px(&frame, 400, y),
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ARM-5 — vertical centering: a short child centers on Y too.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arm5_center_places_short_child_on_y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let (leaf, _cell) = FixedLeaf::new(300.0, 50.0);
            let area = move || {
                scroll_area(leaf)
                    .with_controller(controller)
                    .horizontal(true)
                    .content_align(Alignment::Center)
            };
            let (mut rt, _) = mount(area, 0x671_3A5);
            let frame = paint_frame(&mut rt);

            // Center column of the centered band (x=400 → local 150 → MAIN).
            // Scan down for the first non-background row = top margin ≈ 75.
            let x = 400;
            let mut top = None;
            for y in 0..H as u32 {
                if !is_background(px(&frame, x, y)) {
                    top = Some(y);
                    break;
                }
            }
            let top = top.expect("ARM-5: a non-background band must be present at x=400");
            assert!(
                (top as i32 - 75).abs() <= 2,
                "ARM-5 (vertical center): a 50-tall band in a 200-tall viewport \
                 under content_align(Center) must have a top margin ≈ 75 \
                 (= (200−50)/2); got {top}.",
            );
        });
    });
}
