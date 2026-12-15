//! Test-common helpers for `openapp-scene` integration tests.
//!
//! - `on_main`: singleton-worker thread router for signal-runtime
//!   touches per `docs/build/test-template.md` §6a.

//! - `RectNode`: a minimal `SceneNode` impl for the PLAN §8.5 tests.

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_paint::{Color, Paint};
use openapp_scene::{SceneNode, SceneView};
use openapp_widget::{PaintCtx, Renderable, Widget};

/// Run `f` on the singleton main-thread worker. See
/// `docs/build/test-template.md` §6a for the discipline.
pub use openapp_test_worker::on_main;

/// A minimal rectangular `SceneNode` used by the PLAN §8.5 integration
/// tests. Each `RectNode` is a colored axis-aligned rectangle with an
/// optional per-node transform and z-index.
pub struct RectNode {
    pub bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    pub color: Color,
    pub z: i32,
    pub transform: Affine,
}

impl RectNode {
    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            bounds: openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
                size: Size {
                    width: w,
                    height: h,
                },
            },
            color: Color::rgba(0xFF, 0x00, 0x00, 0xFF),
            z: 0,
            transform: Affine::IDENTITY,
        }
    }
    pub fn with_z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }
    pub fn with_color(mut self, c: Color) -> Self {
        self.color = c;
        self
    }
    pub fn with_transform(mut self, t: Affine) -> Self {
        self.transform = t;
        self
    }
}

impl Renderable for RectNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RectNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

thread_local! {
    /// Card `w5-67`: every `RectNode::z_index` / `RectNode::scene_bounds` call
    /// on this thread. `z_index` is read only by `SceneView`'s z-sort, so its
    /// count is the sort's key work; `scene_bounds` is read once per node the
    /// paint walk culls and per node the hit walk tests.
    static NODE_CALLS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}

/// Read AND reset `(z_index calls, scene_bounds calls)` on this thread.
#[allow(dead_code)]
pub fn take_node_calls() -> (u64, u64) {
    NODE_CALLS.with(|c| c.replace((0, 0)))
}

impl SceneNode for RectNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter
            .fill_rect(self.bounds, &Paint::Solid(self.color));
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        NODE_CALLS.with(|c| {
            let (z, b) = c.get();
            c.set((z, b + 1));
        });
        self.bounds
    }
    fn z_index(&self) -> i32 {
        NODE_CALLS.with(|c| {
            let (z, b) = c.get();
            c.set((z + 1, b));
        });
        self.z
    }
    fn scene_transform(&self) -> Affine {
        self.transform
    }
}

// ─────────────────────────────────────────────────────────────────────
// P4.9.10 — scene-paint pixel probe (a SCENE-SPECIFIC test helper, NOT
// the shared through-runtime probe; the card permits a node-factory /
// golden-name-scheme helper that is not the D7 probe).
//
// # Why a direct-paint probe (and NOT the full Runtime arena walk)
//
// The card's GROUNDING NOTE binds sz-3 / sv-10 to REAL-Skia readback
// (the `MockPainter` no-op-transform recorders at `mock.rs:176-200`
// cannot witness the composed viewport×node transform). The z-order
// paint walk + the forward viewport×scene_transform compose live in
// `SceneView::paint`. That walk reads `self.nodes.borrow()` and
// z-sorts the SAME `z_sort_cache` shared with hit-test. Under the
// canvas contract (leaf at the arena layer — `register_children` is a
// no-op, the inline buffer is the sole node store) this walk is THE
// production paint path in every lifecycle state; the runtime's
// `paint_subtree` never touches scene nodes. This probe drives it
// directly over a real `SkiaPainter` (`build_test_painter`) and reads
// back real pixels — the EXACT workload the z-sort iteration and the
// compose execute. This is NOT the runtime path being false-witnessed:
// it is the one path on which scene content ever paints, and it is the
// path the card's named mutations (rev-iterate paint / drop-`scale`)
// target.
//
// Built here following P4.9.9's HeadlessHarness *approach* (own probe
// instance per compilation unit); it does NOT import 9.9's
// openapp-widgets test helper (each crate's tests are a separate
// compilation unit).

/// Physical-pixel framebuffer produced by painting `view` once through
/// `SceneView::paint` over a real Skia raster surface of size `w × h`
/// (pre-cleared to opaque white). Returns `(w, h, rgba)` row-major
/// RGBA8.
pub fn paint_scene_to_rgba<N: SceneNode + 'static>(
    view: &SceneFixture<N>,
    w: u32,
    h: u32,
) -> (u32, u32, Vec<u8>) {
    // Real Skia raster surface, pre-cleared to opaque white so the
    // "background pixel" assertions have a deterministic backdrop.
    let info = skia_safe::ImageInfo::new_n32_premul((w as i32, h as i32), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("alloc scene-probe raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));

    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    paint_scene_into(&mut painter, view, w, h);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter)
        .expect("test-mode painter must yield its surface on drain");

    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (w as i32, h as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "scene-probe read_pixels failed for {w}x{h}");
    (w, h, rgba)
}

/// Paint `view` over an opaque white `w`×`h` backdrop: the paint calls of
/// [`paint_scene_to_rgba`], for any painter (the golden harness renders them
/// once per renderer).
pub fn paint_scene_into<N: SceneNode + 'static>(
    painter: &mut dyn openapp_paint::Painter,
    view: &SceneFixture<N>,
    w: u32,
    h: u32,
) {
    use openapp_widget::WidgetArena;

    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: w as f32,
            height: h as f32,
        },
    };
    painter.fill_rect(bounds, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    // A fresh arena + root id solely to satisfy `PaintCtx::new`'s
    // signature; the SceneView's pre-registration paint walk never
    // consults the arena (it reads its inline `nodes` buffer).
    let arena = WidgetArena::new();
    let theme = openapp_style::ComputedStyle::root_default();
    let mut ctx = PaintCtx::new(
        painter,
        theme,
        1.0,
        openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap()),
        &arena,
    );
    view.paint(&mut ctx, bounds);
}

/// Sample `[R, G, B, A]` at physical pixel `(x, y)` from a `(w, h, rgba)`
/// buffer produced by [`paint_scene_to_rgba`].
pub fn sample(rgba_buf: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let (w, h, rgba) = rgba_buf;
    assert!(x < *w && y < *h, "sample ({x},{y}) out of bounds {w}x{h}");
    let o = (y as usize) * (*w as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

/// Per-channel within-tolerance equality (RGB only; alpha ignored — the
/// premultiplied readback keeps opaque fills at A=0xFF but AA edges can
/// vary).
pub fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

use RectNode as FixtureProbeNode;
mod scene_fixture;
pub use scene_fixture::SceneFixture;
