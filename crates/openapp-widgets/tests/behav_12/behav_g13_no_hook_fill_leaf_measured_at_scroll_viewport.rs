//! **G13 / Card B — a no-hook fill-to-viewport content-root LEAF is measured at
//! the ScrollArea's VIEWPORT width, not the WINDOW width (no phantom
//! scrollbar).**
//!
//! AP#15 behavioral witness for the CoWriter document-editor shape:
//! `row(sidebar | scroll_area(page).horizontal(true))`. A no-hook custom
//! `Renderable` LEAF (no `taffy_style_contribution`, no `measure_context`, no
//! children) that FILLS to its constraint (`c.max.width.max(PAGE_W)`) is frozen
//! ONCE at reconcile by `no_hook_leaf_measure` — but at reconcile the measuring
//! `viewport` is the WHOLE WINDOW, not the ScrollArea's post-sidebar viewport.
//! Under `horizontal(true)` that frozen WINDOW-width `min_size` then wins in the
//! detached `MaxContent` content-root solve, so the committed content width =
//! the WINDOW width > the (narrower) viewport → a spurious horizontal scrollbar
//! even when the real content fits with room to spare.
//!
//! # Fixture
//!
//! `FillLeaf` — a no-hook leaf: `Renderable::layout` returns `width =
//! c.max.width.max(PAGE_W)` (PAGE_W = 300), fixed height 100; NO
//! `taffy_style_contribution` / `measure_context` / children. `Sidebar` — a
//! fixed 200-wide leaf. Tree: `row(sidebar, scroll_area(FillLeaf).fill()
//! .horizontal(true))`. Window 800×300 ⇒ scroll viewport ≈ 600.
//!
//! # Arms (band-aid-immune)
//!
//! - **ASSERT-1** — committed `content_size.width ≈ PAGE_W`, the page's door
//!   width (heat 3 / U5-1: was ≈ 600, the no-hook leaf re-measured at the
//!   viewport — that path is deleted; the leaf answers its size door).
//! - **ASSERT-2 (no phantom X range)** — `content.width − viewport.width ≤ 1.0`
//!   (`axis_overflows` false → no scrollbar).
//! - **ASSERT-3 (genuine overflow preserved + gate re-fires)** — re-layout at
//!   400×300 ⇒ viewport ≈ 200 < PAGE_W ⇒ content ≈ 300, `max_x ≈ 100 > 0`, and
//!   `scroll_to(x=1e5)` clamps to ≈ max_x.
//! - **ASSERT-5 (resize down-then-up)** — re-layout back at 800×300 ⇒ content
//!   stays ≈ PAGE_W with no horizontal range (no stale stamp).
//!
//! The anti-trap TEXT control (ASSERT-4) lives in the SECOND test below.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_g13_no_hook_fill_leaf_measured_at_scroll_viewport
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Dimension, LayoutStyle, PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{column, row, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const PAGE_W: f32 = 300.0;
const SIDEBAR_W: f32 = 200.0;

const MAIN: Color = Color::rgba(0x20, 0x60, 0xD0, 0xFF);
const SIDE: Color = Color::rgba(0xC0, 0x30, 0x30, 0xFF);

/// Diagnostic frame-dump path (`OPENAPP_DUMP_DIR` or the OS temp dir; Windows-port Wave 0, dev-09).
fn dump_path() -> std::path::PathBuf {
    openapp_platform::headless::dump_dir("behav_g13_no_hook_fill_leaf_measured_at_scroll_viewport")
        .join("g13_b_no_phantom.png")
}

/// The CoWriter "page": a no-hook custom `Renderable` LEAF that FILLS to its
/// constraint (`c.max.width.max(PAGE_W)`), fixed height 100. NO
/// `taffy_style_contribution`, NO `measure_context`, NO children — so it reaches
/// the reconcile no-hook fallback and is frozen `Length×Length` at the measuring
/// viewport (the bug: that viewport is the WINDOW, not the ScrollArea's).
struct FillLeaf;

impl Renderable for FillLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(MAIN));
    }
}

impl Widget for FillLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillLeaf"
    }
    // Heat 3 / U5-1 — the no-hook fallback this card fixed is gone with
    // `Renderable::layout`; the page declares its PAGE_W × 100 natural size
    // through the one door, and the arms keep pinning the user-visible
    // behaviour: no phantom horizontal range, genuine overflow preserved.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: PAGE_W,
            height: 100.0,
        }))
    }
}

/// A fixed 200-wide sidebar leaf (declares its width via `layout_style`).
struct Sidebar;

impl Renderable for Sidebar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(SIDE));
    }
}

impl Widget for Sidebar {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Sidebar"
    }
    // SIDEBAR_W × the row's height: a stretching intrinsic (the row's cross
    // axis fills it).
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SIDEBAR_W,
            height: 0.0,
        }))
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default().with_width(Dimension::Px(SIDEBAR_W))
    }
}

fn painter_for(w: i32, h: i32) -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

/// One layout + paint pass at `size`; the paint commits `content_size` /
/// `viewport_size` on the controller. Returns the drained surface (for the
/// framedump).
fn layout_and_paint(rt: &mut Runtime, size: Size) -> skia_safe::Surface {
    let mut painter = painter_for(size.width as i32, size.height as i32);
    rt.layout(size);
    rt.paint(&mut painter);
    openapp_paint::test_support::drain_test_painter(painter).expect("drain painter")
}

#[test]
fn no_hook_fill_leaf_measured_at_scroll_viewport_not_window() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // phase7.3 06c §1 idiom — the runtime is minted FIRST; composite
            // construction runs inside `scope_run` (the build-arena session).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6130002).unwrap()));
            let root = runtime.scope_run(|| {
                let area = scroll_area(FillLeaf)
                    .with_controller(controller)
                    .horizontal(true)
                    .fill();
                row().child(Sidebar).child(area)
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // ── Pass 1 — window 800×300, scroll viewport ≈ 600. ──
            let win1 = Size {
                width: 800.0,
                height: 300.0,
            };
            let mut surf1 = layout_and_paint(&mut runtime, win1);
            {
                let __w606_input_0 = &mut surf1;
                let __w606_input_1 = &dump_path().display().to_string();
                let surface: &mut skia_safe::Surface = __w606_input_0;
                let path: &str = __w606_input_1;
                let _ = openapp_paint::test_support::golden::write_surface_png(
                    surface,
                    std::path::Path::new(path),
                );
            };

            let vp = observer.viewport_size_signal().get();
            assert!(
                (vp.width - 600.0).abs() < 4.0,
                "fixture/vacuity: the scroll viewport must solve to ≈600 (window \
                 800 − sidebar {SIDEBAR_W}); got {}. If this is ≈800 the sidebar \
                 fill idiom did not narrow the viewport and the test would not \
                 exercise the bug.",
                vp.width,
            );

            let content = observer.content_size_signal().get();

            // ── ASSERT-1 — the page's content extent is its door size. ──
            // The page answers its size door, which the `MaxContent` content
            // root reads as PAGE_W; no window width can leak into it.
            assert!(
                (content.width - PAGE_W).abs() < 2.0,
                "G13 Card B (ASSERT-1): the page's committed content_size.width must \
                 be its door width {PAGE_W} — never the window's 800. Got \
                 content_size {:?} (viewport width {}).",
                content,
                vp.width,
            );

            // ── ASSERT-2 — no phantom X range (axis_overflows false). ──
            assert!(
                content.width - vp.width <= 1.0,
                "G13 Card B (ASSERT-2): with the page fitting the viewport, \
                 content.width − viewport.width must be ≤ 1.0 (no overflow, no \
                 scrollbar). Got content {:?}, viewport width {} → overflow {}.",
                content,
                vp.width,
                content.width - vp.width,
            );

            // ── ASSERT-3 — genuine overflow preserved + gate re-fires. ──
            // Re-layout at 400×300 ⇒ viewport ≈ 200 < PAGE_W (300) ⇒ the leaf's
            // `c.max.width.max(300)` floors at 300 ⇒ content ≈ 300, max_x ≈ 100.
            let win2 = Size {
                width: 400.0,
                height: 300.0,
            };
            let _ = layout_and_paint(&mut runtime, win2);

            let vp2 = observer.viewport_size_signal().get();
            assert!(
                (vp2.width - 200.0).abs() < 4.0,
                "fixture (ASSERT-3): at window 400 the scroll viewport must be \
                 ≈200; got {}.",
                vp2.width,
            );
            let content2 = observer.content_size_signal().get();
            assert!(
                (content2.width - PAGE_W).abs() < 2.0,
                "G13 Card B (ASSERT-3): at viewport ≈200 (< PAGE_W {PAGE_W}) the \
                 leaf floors at PAGE_W, so content.width ≈ {PAGE_W} (genuine \
                 overflow). The re-measure change-gate must RE-FIRE on the \
                 viewport-width change (600→200). Got content {:?}.",
                content2,
            );
            let max_x = (content2.width - vp2.width).max(0.0);
            assert!(
                max_x > 50.0,
                "G13 Card B (ASSERT-3): a real horizontal range must survive — \
                 max_x = content {} − viewport {} = {} > 0.",
                content2.width,
                vp2.width,
                max_x,
            );
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(100_000.0, 0.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                landed.x > 0.0 && (landed.x - max_x).abs() < 2.0,
                "G13 Card B (ASSERT-3): scroll_to(x=1e5) must clamp to max_x = {} \
                 (> 0). Got offset {:?}.",
                max_x,
                landed,
            );

            // ── ASSERT-5 — resize back up; the range goes away again. ──
            let _ = layout_and_paint(&mut runtime, win1);
            let vp3 = observer.viewport_size_signal().get();
            let content3 = observer.content_size_signal().get();
            assert!(
                (content3.width - PAGE_W).abs() < 2.0 && content3.width - vp3.width <= 1.0,
                "G13 Card B (ASSERT-5): re-layout back at 800×300 must leave \
                 content.width at {PAGE_W} with no horizontal range (a stale or \
                 window-width stamp fails). Got content {:?}, viewport \
                 width {}.",
                content3,
                vp3.width,
            );
        });
    });
}

/// **ASSERT-4 — anti-trap TEXT control.** A `column(text(long_word))` content
/// root under `horizontal(true)` is NOT a no-hook leaf (it has children), so the
/// re-measure never touches it and the `MaxContent` cross-axis semantics
/// survive: the unbreakable word reports its full natural width ≫ the viewport →
/// `content.width > viewport.width + 1`. This kills the tempting
/// `MaxContent → Definite(vp_w)` one-liner (which would wrap the text at the
/// viewport, silently restoring `horizontal(false)` semantics).
#[test]
fn text_content_root_maxcontent_survives_anti_trap() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            let long_word = "W".repeat(400);
            // phase7.3 06c §1 idiom — the runtime is minted FIRST; composite
            // construction runs inside `scope_run` (the build-arena session).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6130003).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(column().child(text(long_word)))
                    .with_controller(controller)
                    .horizontal(true)
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let win = Size {
                width: 200.0,
                height: 200.0,
            };
            let mut painter = painter_for(win.width as i32, win.height as i32);
            runtime.layout(win);
            runtime.paint(&mut painter);

            let vp = observer.viewport_size_signal().get();
            let content = observer.content_size_signal().get();
            assert!(
                content.width > vp.width + 1.0,
                "G13 Card B (ASSERT-4 anti-trap): a `column(text(...))` content \
                 root is NOT a no-hook leaf (it has children), so the leaf \
                 re-measure must NOT touch it and the MaxContent cross-axis \
                 semantics survive — the unbreakable word overflows \
                 (content.width {} > viewport.width {} + 1). A \
                 MaxContent→Definite(vp_w) one-liner would wrap it to the \
                 viewport and fail here. Got content {:?}, viewport {:?}.",
                content.width,
                vp.width,
                content,
                vp,
            );
        });
    });
}
