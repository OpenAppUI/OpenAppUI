//! # INTENTIONAL RED — phase6.6 stream E-path-builder (card E2 `CustomPaint`)
//!
//! **EXPECTED TO FAIL until phase6.6 E2 lands `CustomPaint` in `openapp-widgets`.**
//!
//! This is the BEHAVIORAL band-aid-immune witness for the `CustomPaint`
//! closure-painting leaf widget — the COMPOSITION half of the path-builder
//! stream (E1 ships the geometry primitive `PathBuilder`/`PathSegment` in
//! `openapp-paint`; E2 ships the widget that lets app code draw via a
//! `|painter, size|` closure). It pins TWO genuine downstream observables:
//!
//!   * **(A) the closure is INVOKED and the resolved `size` THREADS THROUGH.**
//!     A `CustomPaint::new(Size{w,h}, draw)` whose `draw` closure fills the
//!     rect `Rect{origin: ZERO, size}` with an OPAQUE solid is painted through
//!     the REAL `SkiaPainter` (the production `Renderable::paint` body) into a
//!     transparent raster surface. We read the surface back pixel-by-pixel and
//!     assert: the closure-driven box is NON-TRANSPARENT at its interior (the
//!     closure ran AND its draw call reached the canvas), the painted footprint
//!     covers EXACTLY the laid-out box (the closure received the resolved
//!     `size` — a stub that fed a wrong/zero size would mis-cover), and an
//!     out-of-band capture cell records the EXACT `Size` the closure received
//!     (== the requested size, proving the size is THREADED, not re-derived).
//!
//!   * **(B) sizing surfaces through the EXISTING `Widget::layout_style()`
//!     hook** — phase-6.6 cross-cutting constraint (a): ZERO new per-frame
//!     runtime-dispatched trait methods. `CustomPaint::new(size, _)` routes its
//!     requested `size` through the already-shipped `Widget::layout_style()`
//!     reader (`crates/openapp-widget/src/widget.rs:451`); the returned
//!     [`LayoutStyle`] carries the requested width/height as a fixed clamp
//!     (`min_* == max_* == Dimension::Px(size)`), so the connected-tree
//!     reconciler resolves the box WITHOUT a new trait method.
//!
//! ## Why RED today (the gap)
//!
//! `CustomPaint` DOES NOT EXIST in `openapp-widgets` — there is no
//! `openapp_widgets::CustomPaint` and no `src/custom_paint.rs`. The widget is
//! authored at E2 storing a `Box<dyn Fn(&mut dyn Painter, Size)>` field
//! (the same boxed-closure storage idiom as `Container`'s `ClickHandler` at
//! `crates/openapp-widgets/src/container.rs:54`) invoked in its
//! `Renderable::paint` body, with sizing routed through `layout_style()`.
//! Until E2 lands, THIS FILE DOES NOT COMPILE (the `openapp_widgets::CustomPaint`
//! import is unresolved). The on-`main` RED GATE for this stream is the E2
//! source-presence companion witness (which reads the crate source and so
//! fails-when-run without a compile dependency on the absent type); THIS file
//! is the behavioral acceptance gate confirmed RED-for-the-right-reason at
//! execution-start (once `CustomPaint` exists, it compiles and its assertions
//! drive the real pixels).
//!
//! Gap (the missing production wiring this witness greens on):
//!   * `crates/openapp-widgets/src/custom_paint.rs` — ABSENT (the widget).
//!   * `crates/openapp-widgets/src/lib.rs` — no `pub use custom_paint::CustomPaint`.
//!   * `crates/openapp-widget/src/widget.rs:451` — the EXISTING `layout_style()`
//!     hook `CustomPaint` overrides (no new method is added here; constraint a).
//!
//! ## Greens on (the planned wiring)
//!
//! E2 adds `CustomPaint` to `openapp-widgets` with a
//! `Box<dyn Fn(&mut dyn Painter, Size)>` field invoked as
//! `(self.draw)(ctx.painter, bounds.size)` in `Renderable::paint`, and an
//! override of the EXISTING `Widget::layout_style()` returning a
//! [`LayoutStyle`] whose `min_*`/`max_*` carry the requested size. No
//! new runtime-dispatched `Widget`/`Renderable` method is introduced.
//!
//! ## AP#18 revert-replay (verified by the execution maker)
//!
//!   * Stub the `Renderable::paint` body to IGNORE the closure (drop the
//!     `(self.draw)(...)` call) → the surface stays fully transparent →
//!     `closure_is_invoked_and_fills_the_resolved_box`'s opaque-interior
//!     assertion re-REDs.
//!   * Pass a WRONG/zero `Size` to the closure (e.g. `Size::default()` instead
//!     of `bounds.size`) → the captured size mismatches AND the painted
//!     footprint no longer covers the box → the size-threading assertions re-RED.
//!   * Make `layout_style()` return `LayoutStyle::default()` (drop the size
//!     routing) → `sizing_surfaces_through_existing_layout_style_hook` re-REDs,
//!     proving constraint (a) is satisfied by ROUTING through the existing hook
//!     (not a no-op override).
//!   * Revert the `custom_paint.rs` module / `lib.rs` re-export entirely → this
//!     file does not compile against `openapp_widgets::CustomPaint` → all re-RED.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//!
//! This witness is committed to `main` UN-`#[ignore]`'d and STAYS RED until E2
//! wires the production code that greens it (the entire mechanism — see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests on main are the point").
//! Do NOT add `#[ignore]`, delete it, comment it out, or weaken/invert its
//! assertions. Flip it GREEN only by landing the E2 production wiring.
//!
//! Registry: `docs/build/phase6.6/INDEX.md` (RED-test registry, stream
//! E-path-builder, card E2).
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! cd $WORKTREE
//! cargo test -p openapp-widgets --test behav_p66_custompaint_invokes_closure_and_sizes_via_layout_style
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::Color;
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, Widget, WidgetArena};

// RED today: this import is UNRESOLVED until E2 adds `CustomPaint` to
// `openapp-widgets` (the gap). It compiles only once the widget exists.
use openapp_widgets::CustomPaint;

// ── Fixture geometry ─────────────────────────────────────────────────────────

/// The widget's requested logical size.
const PAINT_W: f32 = 50.0;
const PAINT_H: f32 = 30.0;
/// The widget's resolved bounds ORIGIN inside the surface (the runtime hands
/// this from the layout solve; here we paint at a non-zero origin so the
/// "covers exactly the box" assertion proves the closure painted at the box,
/// not at the surface origin).
const BOUNDS_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Committed> =
    openapp_geo::space::Point::new(20.0, 24.0);
/// Surface big enough to hold the resolved box with margin on every side.
const SURF_W: i32 = 120;
const SURF_H: i32 = 100;

// ── Skia readback harness (mirrors crates/openapp-widgets/tests/
//     behav_p61_icon_widget_paint.rs — the closest precedent: a widget's REAL
//     production `Renderable::paint` driven into a transparent raster surface,
//     read back pixel-by-pixel; NOT MockPainter, which records fills as
//     `PaintCall::Other` with no geometry — see the plan's WITNESS SUBSTRATE
//     decision). ───────────────────────────────────────────────────────────────

/// Canonical platform-independent RGBA8888/Unpremul `ImageInfo` so the alpha
/// byte is the literal coverage value regardless of the surface's native kN32
/// byte order.
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Read a single pixel back as canonical RGBA `(R, G, B, A)`.
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = canonical_rgba_info(1, 1);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

/// Whole-surface non-transparent bounding box `(min_x, min_y, max_x, max_y)` in
/// device pixels, or `None` when nothing was painted.
fn covered_bbox(surface: &mut skia_safe::Surface) -> Option<(i32, i32, i32, i32)> {
    let info = canonical_rgba_info(SURF_W, SURF_H);
    let row_bytes = (SURF_W as usize) * 4;
    let mut buf = vec![0u8; (SURF_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = -1;
    let mut max_y = -1;
    let mut any = false;
    for y in 0..SURF_H {
        for x in 0..SURF_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            if buf[i + 3] != 0 {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    any.then_some((min_x, min_y, max_x, max_y))
}

/// Paint `widget` through its REAL production `Renderable::paint` at
/// `scale_factor = 1.0` into a transparent surface, at the fixture bounds, and
/// return the drained Skia surface.
fn render_custom_paint(widget: &CustomPaint) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURF_W, SURF_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear transparent so any non-zero alpha is exactly a pixel the closure
    // painted — an unambiguous "painted vs not" readback.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

    let mut painter = build_test_painter(surface);

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    // The widget's RESOLVED logical bounds (the runtime hands this from the
    // layout solve; a CustomPaint with an explicit size resolves to this box).
    let bounds = openapp_geo::space::Rect::<openapp_geo::space::Committed> {
        origin: BOUNDS_ORIGIN,
        size: Size {
            width: PAINT_W,
            height: PAINT_H,
        },
    };
    let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
    geometry.publish(widget, bounds);
    geometry.paint(&mut ctx, widget);

    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// ── (A) The closure is INVOKED and the resolved `size` THREADS THROUGH. ───────

#[test]
fn closure_is_invoked_and_fills_the_resolved_box() {
    // The closure captures the EXACT `Size` it was handed (band-aid-immune
    // out-of-band capture: a stub that fed a wrong size would mismatch here),
    // then fills `Rect{origin: ZERO, size}` with an OPAQUE solid. The fill is
    // at the closure's LOCAL origin (ZERO); the production paint body offsets it
    // to `bounds.origin`, so the painted footprint lands at the resolved box.
    let seen_size: Rc<Cell<Option<Size>>> = Rc::new(Cell::new(None));
    let seen = seen_size.clone();
    // A fully-opaque, RGB-distinctive fill so every covered pixel reads
    // alpha == 0xFF and a non-blank readback is unambiguous.
    let fill = Color::rgba(0x20, 0x80, 0xF0, 0xFF);

    let widget = CustomPaint::new(
        Size {
            width: PAINT_W,
            height: PAINT_H,
        },
        move |painter: &mut openapp_paint::LocalPaintScope<'_>, size: Size| {
            seen.set(Some(size));
            painter.fill_rect(
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size,
                },
                &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(fill),
            );
        },
    );

    let mut surface = render_custom_paint(&widget);

    // 1. The closure RAN (it recorded the size it received). A stubbed paint
    //    body that ignored `self.draw` would leave this `None`.
    let received = seen_size.get().expect(
        "the CustomPaint closure was NEVER invoked by Renderable::paint — \
         the production paint body must call `(self.draw)(ctx.painter, bounds.size)`",
    );

    // 2. The closure received the RESOLVED size (threaded from `bounds.size`),
    //    not a default/zero/re-derived value.
    assert_eq!(
        received,
        Size {
            width: PAINT_W,
            height: PAINT_H,
        },
        "the CustomPaint closure must receive the RESOLVED bounds size \
         ({PAINT_W}x{PAINT_H}); got {received:?} — the size did not thread through \
         `Renderable::paint`."
    );

    // 3. The closure's draw call REACHED the canvas: the box interior is opaque.
    let cx = (BOUNDS_ORIGIN.x + PAINT_W / 2.0) as i32;
    let cy = (BOUNDS_ORIGIN.y + PAINT_H / 2.0) as i32;
    let (r, g, b, a) = read_pixel(&mut surface, cx, cy);
    assert!(
        a == 0xFF && r == 0x20 && g == 0x80 && b == 0xF0,
        "the closure's fill must reach the canvas: the box centre ({cx},{cy}) \
         must read the opaque fill (0x2080F0FF); got rgba=({r},{g},{b},{a}). \
         A paint body that ignored the closure leaves this fully transparent."
    );

    // 4. The painted footprint covers EXACTLY the laid-out box — the closure
    //    filled `Rect{origin: ZERO, size}` and the paint body offset it to
    //    `bounds.origin`. A wrong size handed to the closure would mis-cover.
    let (lx, ty, rx, by) = covered_bbox(&mut surface).expect(
        "the CustomPaint closure painted NOTHING — Renderable::paint must invoke \
         the closure so its fill reaches the surface",
    );
    let exp_left = BOUNDS_ORIGIN.x as i32;
    let exp_top = BOUNDS_ORIGIN.y as i32;
    let exp_right = (BOUNDS_ORIGIN.x + PAINT_W) as i32;
    let exp_bottom = (BOUNDS_ORIGIN.y + PAINT_H) as i32;
    // 1px slack on each edge for fill-rule / AA boundary handling.
    assert!(
        (lx - exp_left).abs() <= 1
            && (ty - exp_top).abs() <= 1
            && (rx - (exp_right - 1)).abs() <= 1
            && (by - (exp_bottom - 1)).abs() <= 1,
        "the closure-driven fill must cover EXACTLY the resolved box \
         ({exp_left},{exp_top})..({exp_right},{exp_bottom}); painted bbox was \
         ({lx},{ty})..({rx},{by}). The closure filled `Rect{{origin: ZERO, size}}` \
         and the paint body must offset it to `bounds.origin` at the resolved size."
    );
}

// ── (B) Sizing surfaces through the EXISTING `Widget::layout_style()` hook. ───
//
// Constraint (a): ZERO new per-frame runtime-dispatched trait methods. The
// requested size MUST route through the already-shipped `Widget::layout_style()`
// reader (crates/openapp-widget/src/widget.rs:451), NOT a freshly added method.

#[test]
fn sizing_surfaces_through_existing_layout_style_hook() {
    let widget = CustomPaint::new(
        Size {
            width: PAINT_W,
            height: PAINT_H,
        },
        |_painter: &mut openapp_paint::LocalPaintScope<'_>, _size: Size| {},
    );

    // Call the EXISTING hook directly (the connected-tree reconciler reads this
    // same method to stamp the node's sizing clamps).
    let ls: LayoutStyle = Widget::layout_style(&widget);

    // The requested width/height surface as a FIXED clamp (min == max == the
    // requested px) so the layout solve resolves the box to exactly that size,
    // WITHOUT any new trait method. A `LayoutStyle::default()` (every field
    // `None`) — i.e. the size never routed through the hook — re-REDs this.
    assert_eq!(
        ls.min_width,
        Some(Dimension::Px(PAINT_W)),
        "CustomPaint must route its requested width through the EXISTING \
         Widget::layout_style() hook (min_width clamp); got {:?}. Returning \
         LayoutStyle::default() means the size never surfaced through the hook.",
        ls.min_width
    );
    assert_eq!(
        ls.max_width,
        Some(Dimension::Px(PAINT_W)),
        "CustomPaint must clamp its width as a FIXED size via layout_style() \
         (max_width == requested px); got {:?}.",
        ls.max_width
    );
    assert_eq!(
        ls.min_height,
        Some(Dimension::Px(PAINT_H)),
        "CustomPaint must route its requested height through the EXISTING \
         Widget::layout_style() hook (min_height clamp); got {:?}.",
        ls.min_height
    );
    assert_eq!(
        ls.max_height,
        Some(Dimension::Px(PAINT_H)),
        "CustomPaint must clamp its height as a FIXED size via layout_style() \
         (max_height == requested px); got {:?}.",
        ls.max_height
    );
}

#[test]
fn local_callback_refuses_unprepared_and_unrelated_fixture_authority() {
    crate::common::on_main(|| {
        let first = CustomPaint::new(
            Size {
                width: 20.0,
                height: 20.0,
            },
            |p, size| {
                p.fill_rect(
                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                        0.0,
                        0.0,
                        size.width,
                        size.height,
                    ),
                    &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(
                        openapp_paint::Color::rgb(10, 20, 30),
                    ),
                );
            },
        );
        let second = CustomPaint::new(
            Size {
                width: 20.0,
                height: 20.0,
            },
            |_, _| {},
        );
        let mut a = openapp_widgets_testkit::FixtureGeometry::default();
        let mut b = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds =
            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(7.0, 9.0, 20.0, 20.0);
        a.publish(&first, bounds);
        b.publish(&second, bounds);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        let arena = WidgetArena::new();
        let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        let theme = openapp_style::Theme::light();
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.paint(&mut ctx, &second)))
                .is_err(),
            "another fixture's live geometry cannot borrow this authority"
        );
        let unprepared = openapp_widgets_testkit::FixtureGeometry::default();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || unprepared.paint(&mut ctx, &first)
            ))
            .is_err(),
            "an unpublished fixture cannot draw by inventing an owner"
        );
        a.paint(&mut ctx, &first);
    });
}
