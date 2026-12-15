//! **hscroll-D1 acceptance witness — PARTIAL-REPAINT / NO-BLACK-FRAME
//! COMPOSITION GATE.**
//!
//! RED-FIRST real-framebuffer witness that the reshaped-D1 §3.9 scroll
//! `clip_rect + translate` scope COMPOSES with the partial-repaint
//! begin-frame clear WITHOUT a black-frame regression (the ruling-#24 class:
//! a fresh / just-reallocated surface under the engaged partial-repaint
//! default must still full-clear its off-damage backdrop to the OPAQUE theme
//! background — it must NOT be left transparent-black, which the
//! alpha-dropping present swizzle turns into opaque black on screen).
//!
//! # The dual property pinned (one assertion region, two contracts)
//!
//! A `Root` places a single `ScrollArea` at the top-left 200×200 sub-rect of
//! a 400×400 surface. The ScrollArea's content (`BigFill`) is a 600×600 solid
//! CYAN fill that OVERFLOWS the viewport. Offset is 0. The runtime carries an
//! OPAQUE, distinctive theme background (TEAL, never confusable with black).
//! The frame is driven over a FRESH, NEVER-pre-cleared raster surface (the
//! production fresh / Resized-realloc state — `surfaces::raster` zero-inits
//! to (0,0,0,0)), with the shipping engaged partial-repaint default in force
//! (env var unset).
//!
//! The OFF-VIEWPORT / OFF-DAMAGE probe at (300, 100) (RIGHT of the 200-wide
//! viewport, well clear of the scroll content's clipped region) must read the
//! OPAQUE TEAL theme background — which simultaneously asserts:
//!   - CLIP COMPOSES: the 600×600 CYAN content is clipped at the viewport
//!     x-edge, so it does NOT leak CYAN into this region.
//!   - NO BLACK FRAME: the begin-frame clear filled this off-damage region
//!     with the opaque theme bg; it is NOT transparent-black (alpha 0) → so it
//!     does NOT present as opaque black. We also assert the raw surface alpha
//!     is opaque (0xFF) — the unambiguous fresh-surface-cleared contract.
//!
//! # Why RED at the pre-change HEAD (right reason)
//!
//! At HEAD the registered scroll content is painted by `paint_subtree` with
//! NO `clip_rect` (the bare child loop; the ScrollArea paint body no-ops
//! clip/translate for a registered child — brief ground truth #5). So the
//! 600×600 CYAN fill LEAKS past the viewport x-edge and paints CYAN at
//! (300,100) → the off-viewport probe reads CYAN, not TEAL → RED (the CLIP-
//! COMPOSES leg). The witness GREENS only when `paint_subtree` clips the
//! child to the viewport AND the begin-frame clear still establishes the
//! opaque teal backdrop in the now-vacated region (the NO-BLACK-FRAME leg,
//! which the merged ruling-#24 fix already guarantees — this gate ensures the
//! new scroll scope does not DEFEAT it).
//!
//! # Mutation resistance
//!
//! - Clip composes but the clear regresses (scroll scope leaves the off-clip
//!   region transparent-black) → the alpha / non-black assertion RED.
//! - Clip to the content rect instead of the viewport → CYAN leaks → RED.
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_partial_repaint_no_black_frame
//! ```

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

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

/// File-local env critical-section lock (mirrors the sibling
/// seam_partial_repaint_background_opaque test).
static ENV_LOCK: Mutex<()> = Mutex::new(());

const SURF: i32 = 400;
const SURFACE: Size = Size {
    width: SURF as f32,
    height: SURF as f32,
};
const VP: f32 = 200.0;
const CONTENT: f32 = 600.0;

const CYAN: Color = Color::rgba(0x10, 0xC0, 0xC0, 0xFF);
// Opaque, distinctive theme bg — never confusable with black or with CYAN.
const TEAL_BG: Color = Color::rgba(0x0E, 0x5A, 0x5A, 0xFF);

/// Content leaf: 600×600 solid CYAN — overflows the 200×200 viewport.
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

/// Root placing the ScrollArea at a FIXED sub-rect. Paints NOTHING itself —
/// the backdrop is the runtime theme clear (exactly as production), which is
/// the surface region the ruling-#24 bug class fails to fill.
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

/// Fresh, zero-initialised Skia raster surface — DELIBERATELY NOT cleared
/// (the production fresh / just-reallocated state). The runtime's own theme
/// clear is the only thing that should establish the backdrop.
fn fresh_uncleared_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURF, SURF), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    // NO surface.canvas().clear(...) — that is the whole point.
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

/// The production present swizzle (`blit.rs`): RGBA8 → `0x00RRGGBB`, ALPHA
/// DROPPED. A transparent-black off-damage pixel becomes opaque black.
fn present_swizzle(p: [u8; 4]) -> u32 {
    ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | (p[2] as u32)
}

#[test]
#[allow(unsafe_code)]
fn scroll_clip_composes_with_fresh_surface_clear_no_black_frame() {
    on_main(|| {
        // Hold the env lock across the whole window; restore precisely (UNSET
        // is the shipping engaged default we want).
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT") };

        let result = std::panic::catch_unwind(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let controller = ScrollController::new();
                let _obs = controller.clone();
                // scroll opt-in flip (§3.9): exercise the horizontal
                // partial-repaint path via opt-in 2D.
                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_06).unwrap()));
                let area = runtime.scope_run(|| {
                    scroll_area(BigFill)
                        .with_controller(controller)
                        .horizontal(true)
                });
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
                    &openapp_style::Style::default().with_background(TEAL_BG),
                );
                runtime.set_theme(theme);
                let (root_id, _h) = runtime
                    .arena_mut()
                    .insert_dyn(Box::new(root) as Box<dyn Widget>);
                runtime.set_root(root_id);

                // Observed frame over a FRESH, never-cleared surface.
                let mut painter = fresh_uncleared_painter();
                runtime.layout(SURFACE);
                runtime.paint(&mut painter);
                let frame = snapshot(painter);

                // Vacuity-1: the content actually painted inside the viewport.
                let p_in = px(&frame, 100, 100);
                assert!(
                    is_color(p_in, CYAN),
                    "fixture/vacuity: a pixel INSIDE the viewport (100,100) must \
                     be the CYAN content. Got RGBA {:?}.",
                    p_in
                );
                // Vacuity-2: TEAL_BG is not black, so the assertions discriminate.
                assert_ne!(
                    present_swizzle([TEAL_BG.r(), TEAL_BG.g(), TEAL_BG.b(), TEAL_BG.a()]),
                    0x000000,
                    "fixture invariant: TEAL_BG must not swizzle to opaque black."
                );

                // ── THE WITNESS — off-viewport / off-damage probe at (300,100).
                let probe = px(&frame, 300, 100);

                // Leg A — CLIP COMPOSES: the CYAN content must NOT leak here.
                // At HEAD paint_subtree applies no clip → CYAN leaks → RED.
                assert!(
                    !is_color(probe, CYAN),
                    "hscroll-D1 NO-BLACK-FRAME (Leg A — clip composes): the \
                     600×600 CYAN scroll content must be clipped at the viewport \
                     x-edge (x=200) and must NOT leak into the off-viewport \
                     region at (300,100). At HEAD paint_subtree applies no clip, \
                     so the content leaks CYAN here. Got RGBA {:?}.",
                    probe
                );

                // Leg B — NO BLACK FRAME: the off-damage backdrop must be the
                // OPAQUE theme bg (TEAL), not transparent-black. The scroll
                // clip/translate scope must not defeat the fresh-surface clear.
                assert!(
                    is_color(probe, TEAL_BG),
                    "hscroll-D1 NO-BLACK-FRAME (Leg B — clear composes): the \
                     off-viewport backdrop at (300,100) must be the OPAQUE theme \
                     bg (TEAL) — the begin-frame fresh-surface clear (ruling-#24 \
                     fix) must still establish it once the scroll clip trims the \
                     content. Got RGBA {:?}; expected ~TEAL {:?}.",
                    probe,
                    [TEAL_BG.r(), TEAL_BG.g(), TEAL_BG.b(), TEAL_BG.a()],
                );
                assert_eq!(
                    probe[3], 0xFF,
                    "hscroll-D1 NO-BLACK-FRAME (alpha): the off-viewport backdrop \
                     surface pixel must be OPAQUE (alpha 0xFF) — a transparent \
                     (alpha 0) backdrop combined with the alpha-dropping present \
                     swizzle renders as opaque black on screen. Got alpha 0x{:02X}.",
                    probe[3]
                );
            });
        });

        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe {
                openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", v)
            },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe {
                openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
            },
        }
        if let Err(p) = result {
            std::panic::resume_unwind(p);
        }
    });
}
