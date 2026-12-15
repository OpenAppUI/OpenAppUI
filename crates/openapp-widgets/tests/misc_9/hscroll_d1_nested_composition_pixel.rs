//! **hscroll-D1 acceptance witness — NESTED-SCROLLAREA COMPOSITION (arena
//! paint path).**
//!
//! RED-FIRST real-framebuffer witness for the reshaped-D1 §3.9 nested
//! composition clause: "nested `ScrollArea`s compose correctly (balanced
//! scopes; clip stack INTERSECTS, transforms ACCUMULATE)." An outer
//! `ScrollArea` contains an inner `ScrollArea`; the inner content's ink must
//! (a) be displaced by the SUM of the two offsets, and (b) be clipped to the
//! INTERSECTION of both viewports.
//!
//! # Fixture geometry
//!
//! Surface 400×400 (opaque WHITE background). A `Root` places the OUTER
//! ScrollArea at the top-left 200×200 sub-rect (the outer clip box). The
//! outer content is the INNER ScrollArea. The inner content is a `Marker`
//! leaf: 600×600, WHITE except for TWO MAGENTA squares stamped (relative to
//! the bounds origin the recursion hands it) at inner-content coordinates:
//!   - SQ_IN  at (I_OFF + O_OFF, I_OFF + O_OFF)         → "lands inside"
//!   - SQ_OUT at (I_OFF + O_OFF + 300, I_OFF + O_OFF)   → "lands right of the
//!                                                          outer viewport"
//!
//! The controllers' scroll STATE is seeded directly (this witness pins the
//! PAINT composition, not the layout producer — the layout X-range unblock is
//! pinned by `hscroll_d1_layout_range`; the single-axis clip by
//! `hscroll_d1_clip_to_viewport_pixel`). With outer.offset = (O_OFF, O_OFF)
//! and inner.offset = (I_OFF, I_OFF), the SUMMED displacement is
//! (I_OFF+O_OFF, I_OFF+O_OFF). So:
//!   - SQ_IN's content coord (I_OFF+O_OFF, …) maps to outer-viewport (0, 0) →
//!     visible at the outer top-left (transforms accumulated across BOTH
//!     scopes).
//!   - SQ_OUT's content coord (I_OFF+O_OFF+300, …) maps to outer-viewport
//!     (300, 0) → x=300 is OUTSIDE the 200-wide outer viewport → CLIPPED
//!     (the outer clip is the binding intersection).
//!
//! # The probes (generous thresholds)
//!
//!  - P_corner (20, 20): the SQ_IN square arrived at the outer viewport
//!    top-left → MAGENTA (summed translate composed).
//!  - P_outside (340, 20): where SQ_OUT would land WITHOUT the outer clip
//!    (surface x ≈ 300 in outer-viewport coords = surface x 300; probe a
//!    point that is RIGHT of the outer viewport x-edge) → must be WHITE (the
//!    inner ink is clipped to the outer viewport intersection).
//!
//! # Why RED at the pre-change HEAD (right reason)
//!
//! At HEAD the arena `paint_subtree` applies NO clip and NO translate for
//! EITHER ScrollArea (the registered-child paint body no-ops; the bare child
//! loop neither clips nor translates — brief ground truth #5). So the offsets
//! never translate the inner ink: both magenta squares stay at their content
//! coordinates and paint (un-clipped) directly onto the surface at
//! (I_OFF+O_OFF, …) ≈ (260,260) and (560,260). P_corner (20,20) reads WHITE
//! (no translate) → RED. GREENS only when `paint_subtree` wraps EACH scroll
//! viewport's child recursion in `save → clip_rect(viewport) →
//! translate(−offset) → … → restore` so the two clips intersect (nested
//! save/restore) and the two translates accumulate.
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_nested_composition_pixel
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
const CONTENT: f32 = 800.0;
/// The inner viewport (and the outer's content box around it): wide enough
/// that SQ_OUT stays inside the INNER clip, so the OUTER clip is the binding
/// intersection (w5-14b: the runtime commits the real extents — inner range
/// 800 − 500 = 300 ≥ I_OFF, outer range 500 − 200 = 300 ≥ O_OFF).
const INNER_VP: f32 = 500.0;
const MARK_SZ: f32 = 60.0;
const O_OFF: f32 = 120.0;
const I_OFF: f32 = 140.0;
const SUM: f32 = O_OFF + I_OFF; // 260
const SQ_IN: f32 = SUM; // content coord that maps to outer-viewport (0,0)
const SQ_OUT: f32 = SUM + 300.0; // maps to outer-viewport (300,0) → clipped

const MAGENTA: Color = Color::rgba(0xD0, 0x20, 0xC0, 0xFF);
const WHITE: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// Inner content: 600×600, WHITE except two MAGENTA squares (SQ_IN, SQ_OUT)
/// painted relative to the recursion-provided `bounds.origin` (which the
/// accumulated translate shifts).
struct Marker;

impl Marker {
    fn stamp(ctx: &mut PaintCtx<'_>, x0: f32, y0: f32, cx: f32, cy: f32) {
        ctx.painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(x0 + cx, y0 + cy),
                size: Size {
                    width: MARK_SZ,
                    height: MARK_SZ,
                },
            },
            &Paint::Solid(MAGENTA),
        );
    }
}

impl Renderable for Marker {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let x0 = bounds.origin.x;
        let y0 = bounds.origin.y;
        ctx.painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(x0, y0),
                size: Size {
                    width: CONTENT,
                    height: CONTENT,
                },
            },
            &Paint::Solid(WHITE),
        );
        Marker::stamp(ctx, x0, y0, SQ_IN, SQ_IN);
        Marker::stamp(ctx, x0, y0, SQ_OUT, SQ_IN);
    }
}

impl Widget for Marker {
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
        "Marker"
    }

    /// The content's real extent — the layout solves it, the declared
    /// viewport commits it.
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(Dimension::Px(CONTENT))
            .with_height(Dimension::Px(CONTENT))
    }
}

/// Root that places the OUTER ScrollArea at a FIXED sub-rect via
/// `structural_placement`.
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

/// Seed a controller's scroll offset. w5-14b: the extents are the runtime's
/// (the declaration commits the solved content and the viewport), and the
/// fixture's real geometry gives each area a range (300 per axis) ≫ the seeded
/// offsets. This witness pins the PAINT composition; the layout producer is
/// pinned by the sibling layout/clip witnesses.
fn seed(ctrl: &ScrollController, off: f32) {
    ctrl.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(off, off));
}

#[test]
fn nested_scrollareas_compose_clip_intersection_and_summed_offset() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let outer_ctrl = ScrollController::new();
            let inner_ctrl = ScrollController::new();
            let outer_obs = outer_ctrl.clone();
            let inner_obs = inner_ctrl.clone();

            // scroll opt-in flip (§3.9): the X-composition assertion drives
            // BOTH areas' X offsets, so both must opt into horizontal scroll
            // (else `scroll_offset` pins offset.x = 0 and no X translate
            // composes).
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_05).unwrap()));
            let inner_area = runtime.scope_run(|| {
                use openapp_widget::Sizable as _;
                scroll_area(Marker)
                    .with_controller(inner_ctrl)
                    .horizontal(true)
                    .width(Dimension::Px(INNER_VP))
                    .height(Dimension::Px(INNER_VP))
            });
            // The outer's content is a box around the inner viewport (a
            // ScrollArea directly inside a ScrollArea fills its outer and gives
            // it no range).
            let outer_area = runtime.scope_run(|| {
                use openapp_widget::Sizable as _;
                scroll_area(
                    openapp_widgets::container()
                        .width(Dimension::Px(INNER_VP))
                        .height(Dimension::Px(INNER_VP))
                        .body(inner_area),
                )
                .with_controller(outer_ctrl)
                .horizontal(true)
            });

            let root = Root::new(
                Box::new(outer_area) as Box<dyn Widget>,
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

            // Warmup so the arena tree is laid out + painted once.
            {
                let mut warm = fresh_white_painter();
                runtime.layout(SURFACE);
                runtime.paint(&mut warm);
            }

            // Seed the scroll offsets (after the warmup, so the extents are
            // committed: outer 200 over 500, inner 500 over 800). The seeded
            // offsets (120 / 140) are well within each per-axis range.
            seed(&outer_obs, O_OFF);
            seed(&inner_obs, I_OFF);

            let mut painter = fresh_white_painter();
            runtime.layout(SURFACE);
            runtime.paint(&mut painter);
            let frame = snapshot(painter);

            // ── Vacuity — the inner Marker actually PAINTS the magenta ink. ──
            // At HEAD the un-translated SQ_IN square paints onto the surface at
            // its content coordinate ({SQ_IN},{SQ_IN}); a sample +30 into it
            // (290,290) must be MAGENTA. This proves the inner content reaches
            // the arena paint path, so the P_corner RED below is genuinely "the
            // ink did not translate" — NOT "the inner content never painted".
            // Post-fix the translate moves the ink, so this exact pixel may no
            // longer be magenta; we therefore assert it only as the HEAD
            // vacuity floor by sampling the union: SOMEWHERE on the surface the
            // magenta marker is present (it cannot vanish). We check the count
            // of magenta pixels is non-zero rather than a fixed location so the
            // assertion survives the post-fix translate.
            let magenta_pixels = (0..SURF as u32)
                .flat_map(|y| (0..SURF as u32).map(move |x| (x, y)))
                .filter(|&(x, y)| is_color(px(&frame, x, y), MAGENTA))
                .count();
            assert!(
                magenta_pixels > 0,
                "fixture/vacuity: the inner Marker's MAGENTA square must be \
                 present SOMEWHERE on the surface (it cannot vanish). 0 magenta \
                 pixels means the inner nested content never reached paint — the \
                 P_corner check below would then be vacuously RED. (At HEAD the \
                 un-translated square paints at surface ({SQ_IN},{SQ_IN}).)"
            );

            // ── P_corner — SQ_IN arrived at the outer viewport top-left
            //    (SUMMED translate composed across both scopes). ──
            // At HEAD nothing translates → SQ_IN stays at content (260,260) →
            // paints at surface (260,260) → P_corner (20,20) is WHITE → RED.
            let p_corner = px(&frame, 20, 20);
            assert!(
                is_color(p_corner, MAGENTA),
                "hscroll-D1 NESTED (P_corner — transforms accumulate): with \
                 outer.offset=({O_OFF},{O_OFF}) + inner.offset=({I_OFF},{I_OFF}) \
                 the SUMMED displacement ({SUM},{SUM}) slides SQ_IN (inner \
                 content coord ({SQ_IN},{SQ_IN})) to the OUTER viewport's \
                 top-left, so viewport (20,20) must be MAGENTA. At HEAD the \
                 arena paint path applies no translate for EITHER ScrollArea, so \
                 the square never moves (stays at surface ({SQ_IN},{SQ_IN})) and \
                 (20,20) reads WHITE. Got RGBA {:?}; expected ~MAGENTA. (A fix \
                 that translates only ONE of the two nested areas lands the \
                 square elsewhere — also not MAGENTA here.)",
                p_corner,
            );

            // ── P_outside — SQ_OUT must be clipped at the OUTER viewport edge
            //    (clip stack INTERSECTS). ──
            // SQ_OUT would map to outer-viewport (300, 0) — RIGHT of the
            // 200-wide outer viewport. The OUTER clip must trim it: surface
            // x≈300 (right of the outer viewport, x-edge at 200) must be WHITE.
            // At HEAD (no clip) SQ_OUT paints un-translated at surface
            // (560,260) — off the 400px surface — so this probe alone wouldn't
            // distinguish; the headline RED is P_corner above. Post-fix the
            // accumulated translate WOULD place SQ_OUT at surface (300,0) and
            // the outer clip must trim it. This leg pins the intersection: a
            // fix that translates but FORGETS the outer clip would paint
            // MAGENTA at (300,20).
            let p_outside = px(&frame, 300, 20);
            assert!(
                !is_color(p_outside, MAGENTA),
                "hscroll-D1 NESTED (P_outside — clip intersects): SQ_OUT, after \
                 the summed translate, maps to outer-viewport (300,0) — RIGHT of \
                 the 200-wide OUTER viewport. The OUTER clip is the binding \
                 intersection and must trim it; surface (300,20) must NOT be \
                 MAGENTA. Got RGBA {:?} — the inner marker leaked past the outer \
                 clip (a translate-without-outer-clip composition).",
                p_outside,
            );
        });
    });
}
