//! **hscroll-D1 acceptance witness — CLIP-TO-VIEWPORT, BOTH AXES (arena
//! paint path).**
//!
//! RED-FIRST real-framebuffer witness for the reshaped-D1 §3.9 paint clip.
//! Content LARGER than the viewport on EACH axis must be clipped at the
//! viewport edges on the arena (registered) paint path — content must NOT
//! paint outside the viewport.
//!
//! # Fixture
//!
//! The SURFACE is 400×400. A `Root` places a single `ScrollArea` at the
//! top-left 200×200 sub-rect (the viewport / clip box) via the
//! `structural_placement` post-solve hook. The ScrollArea's content is a
//! `BigFill` leaf that reports a fixed 600×600 natural extent and paints a
//! solid CYAN fill across its whole (overflowing) bounds. Offset is left at
//! `(0, 0)` — this witness isolates the CLIP, not the translate (the
//! translate is pinned by the horizontal-overflow + nested witnesses).
//!
//! Because the surface (400×400) is LARGER than the viewport (200×200), the
//! region OUTSIDE the viewport but INSIDE the surface (e.g. (300,300)) is
//! observable: a missing clip lets the 600×600 content fill leak into it; a
//! correct clip trims the content at the 200×200 viewport edge, leaving that
//! region the opaque white surface background.
//!
//! # The probes (generous thresholds)
//!
//!  - P_in    (100, 100): INSIDE the viewport → must be CYAN (the content
//!    fills it; vacuity that the content actually painted).
//!  - P_right (300, 100): RIGHT of the viewport's x-edge (x=200), inside the
//!    viewport's y-band → must be WHITE (content clipped on the X axis).
//!  - P_below (100, 300): BELOW the viewport's y-edge (y=200), inside the
//!    viewport's x-band → must be WHITE (content clipped on the Y axis).
//!  - P_corner(300, 300): outside on BOTH axes → must be WHITE.
//!
//! # Why RED at the pre-change HEAD (right reason)
//!
//! At HEAD the registered content child is painted by `paint_subtree`, whose
//! bare child loop applies NO `clip_rect` (runtime.rs ~8519; the ScrollArea's
//! own paint body no-ops clip/translate for a registered child — brief ground
//! truth #5). So the 600×600 CYAN fill paints across the whole surface region
//! it reaches (clamped only by the 400×400 surface), and P_right / P_below /
//! P_corner all read CYAN instead of WHITE → RED. It GREENS only when
//! `paint_subtree` wraps the child recursion in `clip_rect(viewport_bounds)`
//! (both axes clip from one `Rect`).
//!
//! # Mutation resistance
//!
//! - One-axis clip only (clip X but not Y, or vice-versa) → the un-clipped
//!   axis' probe (P_below or P_right) stays CYAN → RED. Both-axes assertions
//!   are independent, so a single-axis "fix" cannot green the file.
//! - Clip to the CONTENT rect instead of the viewport → all three outside
//!   probes stay CYAN → RED.
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_clip_to_viewport_pixel
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURF: i32 = 400;
const SURFACE: Size = Size {
    width: SURF as f32,
    height: SURF as f32,
};
const VP: f32 = 200.0;
const CONTENT: f32 = 600.0;

const CYAN: Color = Color::rgba(0x10, 0xC0, 0xC0, 0xFF);
const WHITE: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// Content leaf: fixed 600×600 natural extent (overflows the 200×200
/// viewport on BOTH axes), painted solid CYAN across its whole bounds.
struct BigFill;

impl Renderable for BigFill {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(CYAN));
    }
}

impl Widget for BigFill {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: CONTENT,
            height: CONTENT,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BigFill"
    }
}

/// Root that places its single child (the ScrollArea) at a FIXED sub-rect
/// via `structural_placement` (the offset-free post-solve hook). Carries a
/// Px/Px style so the dirty-cascade stops here. Mirrors the `Root` in
/// `seam_partial_repaint_background_opaque_after_partial.rs`.
struct Root {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl Root {
    fn new(
        child: Box<dyn Widget>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(SURFACE.width))
                .with_height(Dimension::Px(SURFACE.height)),
            child_rect: rect,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}

impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, self.child_rect))
                .collect(),
        ))
    }
}

fn fresh_white_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURF, SURF), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

fn snapshot(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (SURF as usize) * 4;
    let mut rgba = vec![0u8; (SURF as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (SURF, SURF),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    rgba
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (SURF as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn is_color(p: [u8; 4], c: Color) -> bool {
    p[0].abs_diff(c.r()) <= 40 && p[1].abs_diff(c.g()) <= 40 && p[2].abs_diff(c.b()) <= 40
}

#[test]
fn content_larger_than_viewport_is_clipped_at_viewport_edges_both_axes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let _observer = controller.clone();
            // scroll opt-in flip (§3.9): X-clip is exercised via opt-in 2D.
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_04).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(BigFill)
                    .with_controller(controller)
                    .horizontal(true)
            });
            // ScrollArea viewport = top-left 200×200 of the 400×400 surface.
            let root = Root::new(
                Box::new(area) as Box<dyn Widget>,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: VP,
                        height: VP,
                    },
                },
            );

            // `background` rides the cascade UNRESOLVED and is crate-private, so
            // the root is seeded through a `Style` overlay — the door an app uses.
            let theme = openapp_style::cascade(
                &ComputedStyle::root_default(),
                &openapp_style::Style::default().with_background(WHITE),
            );
            runtime.set_theme(theme);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let mut painter = fresh_white_painter();
            runtime.layout(SURFACE);
            runtime.paint(&mut painter);
            let frame = snapshot(painter);

            // ── P_in — INSIDE the viewport must be CYAN (content painted). ──
            let p_in = px(&frame, 100, 100);
            assert!(
                is_color(p_in, CYAN),
                "fixture/vacuity: a pixel INSIDE the 200×200 viewport (100,100) \
                 must be the content fill (CYAN). Got RGBA {:?}. (If this is not \
                 CYAN the content never painted — the rest of the witness would \
                 be vacuous.)",
                p_in,
            );

            // ── P_right — RIGHT of the viewport (x=300), in-band y → WHITE. ──
            // At HEAD no clip → the 600px-wide content fills here → CYAN → RED.
            let p_right = px(&frame, 300, 100);
            assert!(
                is_color(p_right, WHITE),
                "hscroll-D1 CLIP (P_right, X axis): viewport spans x∈[0,200); a \
                 pixel at x=300 (RIGHT of the viewport, same y-band) must be the \
                 surface background (WHITE) — the content's 600px width is \
                 clipped at the viewport x-edge. At HEAD paint_subtree applies \
                 no clip, so the CYAN content leaks here. Got RGBA {:?}; expected \
                 ~WHITE.",
                p_right,
            );

            // ── P_below — BELOW the viewport (y=300), in-band x → WHITE. ──
            let p_below = px(&frame, 100, 300);
            assert!(
                is_color(p_below, WHITE),
                "hscroll-D1 CLIP (P_below, Y axis): viewport spans y∈[0,200); a \
                 pixel at y=300 (BELOW the viewport, same x-band) must be WHITE — \
                 the content's 600px height is clipped at the viewport y-edge. \
                 At HEAD the CYAN content leaks here. Got RGBA {:?}; expected \
                 ~WHITE. (A clip that handles only X would leave this RED.)",
                p_below,
            );

            // ── P_corner — outside on BOTH axes → WHITE. ──
            let p_corner = px(&frame, 300, 300);
            assert!(
                is_color(p_corner, WHITE),
                "hscroll-D1 CLIP (P_corner): a pixel outside the viewport on \
                 BOTH axes (300,300) must be WHITE. Got RGBA {:?}.",
                p_corner,
            );
        });
    });
}
