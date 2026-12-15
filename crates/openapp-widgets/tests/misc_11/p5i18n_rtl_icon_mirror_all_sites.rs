//! DisclosureGroup and Tree directional glyph contract through mounted Runtime.
//! The actual painter image op must move to its reflected rectangle. Its local
//! transform flips by default and stays unchanged with `flip_in_rtl(false)`.
//! The resource bytes and nonempty operation count stay identical in all three
//! cases. This keeps the original mirror/opt-out pin after w3-08 moved the icon
//! from a fixed left-side band to the RTL leading edge.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{LayoutDirection, Size};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, DisclosureGroup, Tree};

const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 200.0,
};

// w3-08: placement and artwork are independent. The original fixed left-band
// probe compared empty RTL space after the glyph moved to the right. Record the
// actual image op and its transform; never guess an icon rectangle in a frame.
use openapp_geo::Rect;

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

#[derive(Debug)]
struct Glyph {
    rect: Rect,
    quad: [(f32, f32); 4],
    bytes: Vec<u8>,
}
struct Glyphs {
    matrix: skia_safe::Matrix,
    stack: Vec<skia_safe::Matrix>,
    glyphs: Vec<Glyph>,
}
fn image_bytes(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width() as i32, image.height() as i32);
    assert!(w > 0 && h > 0, "a missing glyph must fail");
    let mut surface = skia_safe::surfaces::raster(
        &skia_safe::ImageInfo::new_n32_premul((w, h), None),
        None,
        None,
    )
    .unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    painter.draw_image(
        image,
        openapp_geo::space::Rect::new(0.0, 0.0, w as f32, h as f32),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; (w * h * 4) as usize];
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut bytes, w as usize * 4, (0, 0)));
    assert!(
        bytes.chunks_exact(4).any(|px| px[3] != 0),
        "a blank glyph must fail"
    );
    bytes
}
impl openapp_paint::PainterSealForTest for Glyphs {}
impl Painter for Glyphs {
    fn save(&mut self) {
        self.stack.push(self.matrix);
    }
    fn restore(&mut self) {
        self.matrix = self.stack.pop().unwrap();
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.matrix.pre_translate((x, y));
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.matrix.pre_scale((x, y), None);
    }
    fn rotate(&mut self, r: f32) {
        self.matrix.pre_rotate(r.to_degrees(), None);
    }
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn push_layer(&mut self, _: f32) {
        self.save();
    }
    fn pop_layer(&mut self) {
        self.restore();
    }
    fn draw_image(
        &mut self,
        image: &Image,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let source = skia_safe::Rect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        let (r, _) = self.matrix.map_rect(source);
        self.glyphs.push(Glyph {
            rect: openapp_geo::space::Rect::new(r.left, r.top, r.width(), r.height()),
            quad: self
                .matrix
                .map_rect_to_quad(source)
                .map(|p| (p.x - r.left, p.y - r.top)),
            bytes: image_bytes(image),
        });
    }
}
fn render_under(root: impl FnOnce() -> Box<dyn Widget>, direction: LayoutDirection) -> Glyph {
    let app = WidgetApp::new_once(|| WidgetApp::root(root()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    runtime.layout(WINDOW_SIZE);
    assert!(runtime.mark_root_paint_dirty_window_scoped());
    let mut p = Glyphs {
        matrix: skia_safe::Matrix::new_identity(),
        stack: vec![],
        glyphs: vec![],
    };
    runtime.paint(&mut p);
    assert_eq!(
        p.glyphs.len(),
        1,
        "exactly one nonempty disclosure glyph must paint"
    );
    p.glyphs.pop().unwrap()
}
fn assert_mirror_and_opt_out(ltr: Glyph, rtl: Glyph, noflip: Glyph) {
    let reflected = reflected_rect_oracle(
        LayoutDirection::Rtl,
        openapp_geo::space::Rect::new(0.0, 0.0, WINDOW_SIZE.width, WINDOW_SIZE.height),
        ltr.rect,
    );
    assert_eq!(rtl.rect, reflected, "glyph placement must reflect");
    assert_eq!(
        noflip.rect, reflected,
        "opting out affects artwork, never placement"
    );
    assert_eq!(ltr.bytes, rtl.bytes, "the same glyph resource must paint");
    assert_eq!(
        ltr.bytes, noflip.bytes,
        "opt-out cannot replace or drop artwork"
    );
    assert_eq!(
        ltr.quad, noflip.quad,
        "opt-out preserves local artwork orientation"
    );
    assert_eq!(
        rtl.quad,
        ltr.quad.map(|(x, y)| (ltr.rect.size.width - x, y)),
        "default RTL flips the glyph inside its own box"
    );
    assert_ne!(ltr.quad, rtl.quad, "the mirror must actually execute");
}

#[test]
fn disclosure_triangle_mirrors_under_rtl_and_respects_opt_out() {
    common::on_main(|| {
        let build = |flip| -> Box<dyn Widget> {
            Box::new(
                column()
                    .child(DisclosureGroup::new("Section", Signal::new(true)).flip_in_rtl(flip)),
            )
        };
        assert_mirror_and_opt_out(
            render_under(|| build(true), LayoutDirection::Ltr),
            render_under(|| build(true), LayoutDirection::Rtl),
            render_under(|| build(false), LayoutDirection::Rtl),
        );
    });
}

// ─── Tree `▸`/`▾` triangle ───────────────────────────────────────────────

#[derive(Clone)]
struct N {
    label: String,
    expandable: bool,
}
impl N {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for N {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct M {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<N>,
}
impl M {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                N {
                    label: "Root".into(),
                    expandable: true,
                },
                N {
                    label: "Leaf".into(),
                    expandable: false,
                },
            ],
        }
    }
}
impl openapp_model::TreeNavigation for M {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 { vec![1] } else { vec![] })
    }
}

impl openapp_model::ModelPublisher for M {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for M {
    type Item = N;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<N> {
        let node: &N = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &N = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

#[test]
fn tree_triangle_mirrors_under_rtl_and_respects_opt_out() {
    common::on_main(|| {
        let build = |flip| -> Box<dyn Widget> {
            Box::new(Tree::new(M::new(), openapp_widgets::TreeCell::display).flip_in_rtl(flip))
        };
        assert_mirror_and_opt_out(
            render_under(|| build(true), LayoutDirection::Ltr),
            render_under(|| build(true), LayoutDirection::Rtl),
            render_under(|| build(false), LayoutDirection::Rtl),
        );
    });
}

// Independent test oracle: keep expected reflection separate from production
// geometry consumers so a faulty production direction implementation cannot
// make both sides of the assertion agree. This helper never crosses spaces.
fn reflected_rect_oracle<S>(
    direction: LayoutDirection,
    region: openapp_geo::space::Rect<S>,
    mut rect: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    if direction == LayoutDirection::Rtl {
        rect.origin.x = region.origin.x
            + (region.size.width - rect.size.width - (rect.origin.x - region.origin.x));
    }
    rect
}
