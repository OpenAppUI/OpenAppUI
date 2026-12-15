//! **phase5.8-StyleCascade GROUP-OPACITY COMPOSITE acceptance witness
//! (real Skia framebuffer, arena paint path).**
//!
//! Re-pointed by card `container-opacity`: the fixture declares its group
//! opacity as `StyleProps.opacity` (the `Styled::opacity` property), the one
//! channel the runtime reads; the `Widget::style_override` overlay is retired.
//!
//! ┌──────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED — EXPECTED TO FAIL until phase5.8-StyleCascade │
//! │ card p58-opacity-composite (group-opacity bracket in              │
//! │ `paint_subtree`).                                                  │
//! │                                                                    │
//! │ Gap: crates/openapp-widget/src/runtime.rs:9305 (`paint_subtree`). │
//! │   The recursion reads ONE root `ComputedStyle` (runtime.rs:197)   │
//! │   threaded unchanged into every frame and NEVER consults a node's │
//! │   resolved `computed.opacity`. There is no `push_layer(alpha)` /  │
//! │   `pop_layer()` bracket anywhere in `paint_subtree` — the ONLY    │
//! │   opacity layer in the tree is `Image`'s self-paint LEAF bracket  │
//! │   (image.rs:372-397), which wraps image content only, never a     │
//! │   subtree. So a parent node with resolved opacity 0.5 does NOT    │
//! │   flatten its children into one layer; at HEAD the children just  │
//! │   paint FULLY OPAQUE (no alpha applied at all).                   │
//! │                                                                    │
//! │ Why RED (right reason): with opacity unwired, the single-child    │
//! │   sample reads the child's FULL color (≈ {C}), not the            │
//! │   group-composite expectation 0.5·C + 0.5·white. The headline     │
//! │   assertion (P_single == group-composite-once) fails at the       │
//! │   genuine downstream observable — a real pixel off                │
//! │   `save_layer_alpha_f` — not a compile/setup/proxy error.         │
//! │                                                                    │
//! │ Greens on: `paint_subtree` reads the node's resolved              │
//! │   `computed.opacity` (cascaded from `widget.style_override()`, clamped to  │
//! │   [0,1]) and, when < 1.0, brackets `widget.paint(..)` + the child │
//! │   recursion in `ctx.painter.push_layer(opacity)` /                │
//! │   `ctx.painter.pop_layer()` — mapping to Skia                     │
//! │   `save_layer_alpha_f(None, alpha)` (skia/painter.rs:1638),       │
//! │   NESTED strictly OUTSIDE the scroll bracket                      │
//! │   (runtime.rs:9436-9466). The bracket flattens body + children    │
//! │   into ONE layer, then composites that layer ONCE at 0.5: the     │
//! │   overlap of two opaque children composites identically to a      │
//! │   single child (no per-child double-blend).                       │
//! │                                                                    │
//! │ AP#18 revert-replay: reverting the `push_layer`/`pop_layer`       │
//! │   bracket (or the `computed.opacity` read) MUST re-RED this       │
//! │   witness — the children fall back to full-opaque (or             │
//! │   per-element double-blend) and both legs fail.                   │
//! │                                                                    │
//! │ DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or  │
//! │   invert its assertions. It is a falsifiable, executable          │
//! │   acceptance gate that flips GREEN only when the real production  │
//! │   wiring lands (see WORKFLOW_PLANNING_GUIDE.md "RED tests on      │
//! │   main are the point").                                           │
//! │                                                                    │
//! │ Registry: docs/build/phase5.8-StyleCascade/INDEX.md               │
//! └──────────────────────────────────────────────────────────────────┘
//!
//! # What this witness asserts (band-aid-immune)
//!
//! A parent `Group` node with **resolved opacity 0.5** (it overrides
//! `Widget::style_override()` to return `opacity: Some(0.5)`) contains TWO opaque,
//! partially OVERLAPPING colored child rects (each a leaf widget painting one
//! solid `Paint::Solid(C)` fill). We drive the real arena paint path
//! (`runtime.paint()`) into a fresh white Skia raster surface and sample two
//! pixels:
//!
//!   - **P_single** — a single-child-only pixel. Group-composite expectation:
//!     `0.5·C + 0.5·white` (the child, opaque inside the layer, composited
//!     once at the group alpha).
//!   - **P_overlap** — the two-child overlap pixel. The **group-composite
//!     invariant**: the children FLATTEN inside one layer (the top child just
//!     overwrites the bottom — both opaque), then the *layer* composites once
//!     at 0.5. So the overlap pixel **equals** the single-child pixel.
//!
//! The band-aid-immunity is the contrast against the **per-child fold**: if
//! each child blended at 0.5 INDEPENDENTLY (the legacy `paint_with_opacity`
//! fold, no group layer), the overlap would darken TWICE —
//! `0.5·C + 0.5·(0.5·C + 0.5·white) = 0.75·C + 0.25·white` — strictly more
//! saturated than the single-child value. This witness asserts the overlap is
//! within tolerance of the **group-composite** expectation and is NOT the
//! **double-blend** expectation. A real pixel off `save_layer_alpha_f`; no
//! proxy, no return value, no trace.
//!
//! # Channel arithmetic (C = (220, 30, 30) over white = (255, 255, 255))
//!
//! Using the GREEN channel (strongest discriminator: child green = 30):
//!   - group-composite (P_single == P_overlap): 0.5·30 + 0.5·255 = 142.5
//!   - per-child double-blend (wrong fix at overlap): 0.75·30 + 0.25·255 = 86.25
//!   - HEAD (no opacity applied → fully opaque child): 30
//! The three bands (≈142 / ≈86 / ≈30) are separated by ≥56, so the ±{TOL}
//! per-channel tolerance distinguishes them cleanly. The final surface is
//! fully opaque (opaque white base), so premultiplied read-back RGB equals the
//! straight value.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test p58_group_opacity_composite_pixel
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

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURF: i32 = 200;
const SURFACE: Size = Size {
    width: SURF as f32,
    height: SURF as f32,
};

/// Opaque child fill color. GREEN channel (30) is the discriminator vs white.
const CHILD: Color = Color::rgba(0xDC, 0x1E, 0x1E, 0xFF); // (220, 30, 30)
const WHITE: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// Resolved group opacity the parent declares as its own `StyleProps.opacity`.
const GROUP_ALPHA: f32 = 0.5;

/// Per-channel tolerance. The three bands (≈142 group / ≈86 double-blend /
/// ≈30 HEAD-opaque) are ≥56 apart, so 25 separates them with margin while
/// absorbing rounding/premul slop.
const TOL: i32 = 25;

// Two 100×100 children, overlapping in a 40×40 square.
//   A: (20,20)–(120,120)
//   B: (80,80)–(180,180)
//   overlap: (80,80)–(120,120)
const A_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(20.0, 20.0);
const B_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(80.0, 80.0);
const CHILD_SZ: Size = Size {
    width: 100.0,
    height: 100.0,
};

// Probe points.
const P_SINGLE: (u32, u32) = (40, 40); // inside A only
const P_OVERLAP: (u32, u32) = (100, 100); // inside A and B

/// Expected per-channel value when `C` is composited ONCE at `alpha` over
/// white (the group-composite expectation, shared by P_single and P_overlap).
fn composite_once(c: u8, alpha: f32) -> i32 {
    (alpha * c as f32 + (1.0 - alpha) * 255.0).round() as i32
}

/// Expected per-channel value when `C` double-blends at `alpha` (the per-child
/// fold the group layer must AVOID at the overlap):
/// `alpha·C + (1-alpha)·(alpha·C + (1-alpha)·white)`.
fn composite_twice(c: u8, alpha: f32) -> i32 {
    let once = alpha * c as f32 + (1.0 - alpha) * 255.0;
    (alpha * c as f32 + (1.0 - alpha) * once).round() as i32
}

// ─── A leaf child: paints one opaque solid rect at its committed bounds. ───
struct Fill;

impl Renderable for Fill {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Paint the FULL committed rect with the opaque child color.
        ctx.painter.fill_rect(bounds, &Paint::Solid(CHILD));
    }
}

impl Widget for Fill {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(CHILD_SZ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Fill"
    }
}

// ─── The opacity GROUP node: resolved opacity 0.5, two overlapping children,
//     own paint body draws nothing (the children are the ink). ───
struct Group {
    props: openapp_widget::StyleProps,
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    ids: Vec<WidgetId>,
}

impl Group {
    fn new() -> Self {
        Self {
            // The node-opacity channel: the parent declares its group opacity
            // as its own `StyleProps.opacity` (the `Styled::opacity` property,
            // card `container-opacity`); `paint_subtree` reads it to bracket
            // the layer.
            props: openapp_widget::StyleProps::default().with_opacity(GROUP_ALPHA),
            // Box-sizing lives on `LayoutStyle` (returned by `layout_style()`);
            // the definiteness gate reads the fixed-Px fence from here.
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(SURFACE.width))
                .with_height(Dimension::Px(SURFACE.height)),
            inline: vec![
                Box::new(Fill) as Box<dyn Widget>,
                Box::new(Fill) as Box<dyn Widget>,
            ],
            child_rects: vec![
                openapp_geo::space::Rect {
                    origin: A_ORIGIN,
                    size: CHILD_SZ,
                },
                openapp_geo::space::Rect {
                    origin: B_ORIGIN,
                    size: CHILD_SZ,
                },
            ],
            ids: Vec::new(),
        }
    }
}

impl Renderable for Group {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The group body paints nothing — the children carry the ink, and the
        // group LAYER (post-fix) composites body + children as one unit.
    }
}

impl Widget for Group {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "Group"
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
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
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

/// Per-channel closeness to an expected RGB within `TOL`.
fn near(p: [u8; 4], r: i32, g: i32, b: i32) -> bool {
    (p[0] as i32 - r).abs() <= TOL
        && (p[1] as i32 - g).abs() <= TOL
        && (p[2] as i32 - b).abs() <= TOL
}

#[test]
fn group_opacity_flattens_subtree_into_one_layer_no_double_blend() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let group = Group::new();

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x58_00_01).unwrap()));
            // `background` rides the cascade UNRESOLVED and is crate-private, so
            // the root is seeded through a `Style` overlay — the door an app uses.
            let theme = openapp_style::cascade(
                &ComputedStyle::root_default(),
                &openapp_style::Style::default().with_background(WHITE),
            );
            runtime.set_theme(theme);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(group) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let mut painter = fresh_white_painter();
            runtime.layout(SURFACE);
            runtime.paint(&mut painter);
            let frame = snapshot(painter);

            // The group-composite expectation (P_single == P_overlap): the
            // child color C composited ONCE at the group alpha over white.
            let once_r = composite_once(CHILD.r(), GROUP_ALPHA);
            let once_g = composite_once(CHILD.g(), GROUP_ALPHA);
            let once_b = composite_once(CHILD.b(), GROUP_ALPHA);

            // The per-child double-blend expectation the group layer must
            // AVOID at the overlap.
            let twice_g = composite_twice(CHILD.g(), GROUP_ALPHA);

            let p_single = px(&frame, P_SINGLE.0, P_SINGLE.1);
            let p_overlap = px(&frame, P_OVERLAP.0, P_OVERLAP.1);

            // ── Vacuity — the children actually reached the arena paint path. ──
            // At HEAD (no opacity applied) the child paints FULLY OPAQUE, so
            // both probes read ≈ C (green ≈ 30) — distinctly non-white. This
            // proves the ink reaches paint, so the group-composite RED below is
            // genuinely "no layer composited at 0.5", NOT "the children never
            // painted". (A green channel well below white confirms ink present.)
            assert!(
                (p_single[1] as i32) < 255 - TOL,
                "fixture/vacuity: P_single ({},{}) must contain CHILD ink \
                 (green ≪ white). Got RGBA {:?}. 0-ink means the leaf children \
                 never reached the arena paint path — the composite checks \
                 below would be vacuous.",
                P_SINGLE.0,
                P_SINGLE.1,
                p_single,
            );
            assert!(
                (p_overlap[1] as i32) < 255 - TOL,
                "fixture/vacuity: P_overlap ({},{}) must contain CHILD ink \
                 (green ≪ white). Got RGBA {:?}.",
                P_OVERLAP.0,
                P_OVERLAP.1,
                p_overlap,
            );

            // ── HEADLINE RED — P_single is the child composited ONCE at the
            //    group alpha (0.5·C + 0.5·white). ──
            // At HEAD `paint_subtree` never reads `computed.opacity` and never
            // brackets a layer, so the child paints FULLY OPAQUE → P_single
            // reads ≈ C (green ≈ 30), NOT the group-composite green ≈ 142.5 →
            // RED at the genuine pixel. GREENS only when `paint_subtree`
            // brackets the subtree in `push_layer(0.5)`/`pop_layer()` so the
            // single child composites once at 0.5 over white.
            assert!(
                near(p_single, once_r, once_g, once_b),
                "group-opacity (P_single — subtree composites at group alpha): \
                 a single opaque child under a resolved-opacity-{GROUP_ALPHA} \
                 parent must read 0.5·C + 0.5·white ≈ RGB({once_r},{once_g},\
                 {once_b}). Got RGBA {:?}. At HEAD `paint_subtree` \
                 (runtime.rs:9305) never reads `computed.opacity` and applies \
                 NO layer, so the child paints fully opaque (green ≈ {}). Greens \
                 when the subtree is bracketed in push_layer({GROUP_ALPHA})/\
                 pop_layer() (Skia save_layer_alpha_f).",
                p_single,
                CHILD.g(),
            );

            // ── GROUP-COMPOSITE INVARIANT — P_overlap == P_single. ──
            // The two opaque children FLATTEN inside one layer (top overwrites
            // bottom — both opaque), then the layer composites ONCE at 0.5. So
            // the overlap equals the single-child value. Asserts the overlap is
            // within tolerance of the SAME composite-once expectation.
            assert!(
                near(p_overlap, once_r, once_g, once_b),
                "group-opacity (P_overlap — flatten-then-composite-ONCE): the \
                 overlap of two opaque children inside a resolved-opacity-\
                 {GROUP_ALPHA} group must equal the single-child value \
                 ≈ RGB({once_r},{once_g},{once_b}) — the children flatten in one \
                 layer (top overwrites bottom, both opaque) and the LAYER \
                 composites once at 0.5. Got RGBA {:?}. (P_single = {:?}.)",
                p_overlap,
                p_single,
            );

            // ── BAND-AID-IMMUNITY — P_overlap is NOT the per-child double-blend. ──
            // A wrong fix that folds opacity per-child (the legacy
            // `paint_with_opacity` fold, no group layer) darkens the overlap
            // TWICE → green ≈ 86.25, strictly more saturated than the group
            // composite. This leg fails any per-child-fold "fix" while passing
            // the true group layer.
            assert!(
                (p_overlap[1] as i32 - twice_g).abs() > TOL,
                "group-opacity (P_overlap — NOT double-blended): the overlap \
                 green ({}) must NOT match the per-child double-blend green \
                 ({twice_g}). A per-child fold blends each child at \
                 {GROUP_ALPHA} independently so the overlap darkens twice \
                 (0.75·C + 0.25·white) — which is the bug a real group layer \
                 (push_layer/pop_layer flattening the subtree) prevents. \
                 Got RGBA {:?}.",
                p_overlap[1],
                p_overlap,
            );
        });
    });
}
