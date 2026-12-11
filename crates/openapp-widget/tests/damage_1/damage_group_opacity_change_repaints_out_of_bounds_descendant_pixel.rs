//! ===========================================================================
//! **A group-opacity change repaints the WHOLE group — including a descendant
//! that paints outside the node's bounds.**
//! ===========================================================================
//!
//! Card `container-opacity`. A node's group opacity is its own
//! `StyleProps.opacity` (a `Styled` property, reactive). When a bound alpha
//! changes, only that node is paint-dirty — but its ONE layer composites the
//! whole subtree, so a descendant painting OUTSIDE the node's bounds must be in
//! the damage set too, or engaged partial repaint `skip_self`-skips it and
//! leaves it composited at the OLD alpha. The dirty group node therefore
//! contributes its descendants' bounds (the same downward union an inherited
//! override triggers).
//!
//! Observable: real Skia pixels, engaged partial repaint vs a full repaint of
//! the same post-change state (byte-identical), plus the descendant's colour
//! at the NEW alpha. Two arms: 1.0 → 0.5, and 0.0 → 0.5 (the descendant was
//! invisible before the change).
//!
//! RED before the card: the runtime read group opacity only from a
//! `Style` overlay, never from `StyleProps.opacity` — the descendant painted
//! fully opaque in both frames.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, MaybeSignal, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, StyleProps, TaffyStyleContribution, Widget, WidgetArena,
};

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";
static ENV_LOCK: Mutex<()> = Mutex::new(());

use openapp_test_worker::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

/// The group node, and its descendant 300 px to the right — OUTSIDE it.
const NODE_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 60.0),
    size: Size {
        width: 80.0,
        height: 80.0,
    },
};
const DESC_SIZE: Size = Size {
    width: 80.0,
    height: 80.0,
};
const DESC_LOCAL_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(300.0, 0.0);
const DESC_PROBE: (u32, u32) = (360, 100);
const NODE_PROBE: (u32, u32) = (60, 100);

const NODE_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const DESC_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

/// Paints a solid colour over its bounds.
struct Solid(Color, Size);
impl Renderable for Solid {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.0));
    }
}
impl Widget for Solid {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.1))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Solid"
    }
}

/// The group node: its own `StyleProps.opacity` is a bound signal; it places
/// its one child OUTSIDE its own bounds.
struct GroupNode {
    props: StyleProps,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for GroupNode {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(NODE_COLOR));
    }
}
impl Widget for GroupNode {
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn type_name(&self) -> &'static str {
        "GroupNode"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Fixed(NODE_RECT.size),
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| {
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: DESC_LOCAL_ORIGIN,
                            size: DESC_SIZE,
                        },
                    )
                })
                .collect(),
        ))
    }
}

/// Places the group node at `NODE_RECT` in a definite viewport-sized box, and
/// paints the window backdrop (white) — the surface keeps the previous frame's
/// pixels, so a repainted region must be repainted from the backdrop up.
struct PlacingRoot {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for PlacingRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    }
}
impl Widget for PlacingRoot {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "PlacingRoot"
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(Dimension::Px(VIEWPORT.width))
            .with_height(Dimension::Px(VIEWPORT.height))
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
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
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, NODE_RECT))
                .collect(),
        ))
    }
}

fn build(raw: u64, alpha: Signal<f32>) -> Runtime {
    let node = GroupNode {
        props: StyleProps::default().with_opacity(MaybeSignal::from(alpha)),
        inline: vec![Box::new(Solid(DESC_COLOR, DESC_SIZE))],
        ids: Vec::new(),
    };
    let root = PlacingRoot {
        inline: vec![Box::new(node)],
        ids: Vec::new(),
    };
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let theme = openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );
    runtime.set_theme(theme);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime
}

fn snapshot_and_keep(
    painter: openapp_paint::SkiaPainter<'static>,
) -> (Vec<u8>, openapp_paint::SkiaPainter<'static>) {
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
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "read_pixels failed"
    );
    (
        rgba,
        openapp_paint::test_support::build_test_painter(surface),
    )
}

fn px(rgba: &[u8], (x, y): (u32, u32)) -> [u8; 3] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

/// `alpha·c` over white, per channel.
fn over_white(c: Color, alpha: f32) -> [u8; 3] {
    let mix = |t: u8| (alpha * t as f32 + (1.0 - alpha) * 255.0).round() as u8;
    [mix(c.r()), mix(c.g()), mix(c.b())]
}

fn near(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tol)
}

/// Frame 1 at `from` (full repaint), frame 2 after the change to 0.5 —
/// partial repaint when `engaged`, full otherwise. Returns frame 2.
#[allow(unsafe_code)]
fn drive(raw: u64, from: f32, engaged: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let alpha = Signal::new(from);
        let mut runtime = build(raw, alpha.clone());
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_, p) = snapshot_and_keep(painter);
        painter = p;

        alpha.set(0.5);
        let _ = runtime.flush_signals();
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, if engaged { "1" } else { "0" }) };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let (frame, p) = snapshot_and_keep(painter);
        drop(p);
        frame
    })
}

#[allow(unsafe_code)]
fn check(from: f32, raw: u64) {
    let _guard = ENV_LOCK.lock().expect("env lock poisoned");
    let saved = std::env::var(ENV_FLAG).ok();
    let result = std::panic::catch_unwind(|| {
        let partial = drive(raw, from, true);
        let full = drive(raw + 1, from, false);
        let want_desc = over_white(DESC_COLOR, 0.5);
        let want_node = over_white(NODE_COLOR, 0.5);
        assert!(
            near(px(&full, NODE_PROBE), want_node, 3),
            "{from} → 0.5, full repaint: the node itself composites at 0.5 ({want_node:?}), got {:?}",
            px(&full, NODE_PROBE)
        );
        assert!(
            near(px(&full, DESC_PROBE), want_desc, 3),
            "{from} → 0.5, full repaint: the out-of-bounds descendant composites in the node's \
             group at 0.5 ({want_desc:?}), got {:?}",
            px(&full, DESC_PROBE)
        );
        assert!(
            near(px(&partial, DESC_PROBE), want_desc, 3),
            "{from} → 0.5, PARTIAL repaint: the out-of-bounds descendant must be re-composited \
             at the new alpha ({want_desc:?}), got {:?} — its bounds never entered the damage \
             set, so it kept the {from} frame's pixels",
            px(&partial, DESC_PROBE)
        );
        if let Some(i) = partial.iter().zip(&full).position(|(a, b)| a != b) {
            let p = i / 4;
            panic!(
                "{from} → 0.5: PARTIAL != FULL at pixel ({}, {})",
                p % W as usize,
                p / W as usize
            );
        }
    });
    match saved {
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn an_alpha_change_recomposites_an_out_of_bounds_descendant() {
    on_main(|| check(1.0, 101));
}

#[test]
fn an_alpha_change_from_zero_reveals_an_out_of_bounds_descendant() {
    on_main(|| check(0.0, 201));
}
