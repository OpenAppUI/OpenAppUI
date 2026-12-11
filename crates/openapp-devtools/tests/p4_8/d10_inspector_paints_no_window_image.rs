//! D-10 — the "miniature window image in the bottom-right corner of the Node
//! inspector" (owner, Ledger run) is not OpenApp's.
//!
//! Verified-not-a-bug pin, not a RED witness: nothing in the DevTools window
//! paints an image. The only way to put a picture of a window on a pane is an
//! image draw (or a backdrop-sampling effect), and the whole DevTools frame —
//! the Accessibility workspace with a node selected, the inspector's actions
//! laid out — issues none. A thumbnail over the bottom-right of the screen is
//! where macOS shows a just-taken screenshot (Cmd+Shift+3/4/5, "Show Floating
//! Thumbnail"); with the DevTools window at the right of the screen it sits
//! over the inspector.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{
    BackdropMaterial, EffectParams, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column};

use super::ax_workspace_fixture::{devtools_window, AxWorkspace};
use crate::common::on_main;

#[derive(Default)]
struct ImageCounter {
    images: usize,
    effects: usize,
    paints: usize,
}

impl openapp_paint::PainterSealForTest for ImageCounter {
    fn record_material(
        &mut self,
        _: openapp_paint::__private::CompositionPermit,
        _: Rect<Committed>,
        _: f32,
        material: BackdropMaterial,
        _: Option<f32>,
    ) -> bool {
        self.effects += usize::from(material.is_enabled());
        false
    }
}
impl Painter for ImageCounter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: Rect<Committed>) {}
    fn clip_rrect(&mut self, _: Rect<Committed>, _: f32) {}
    fn fill_rect(&mut self, _: Rect<Committed>, _: &Paint) {
        self.paints += 1;
    }
    fn fill_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint) {
        self.paints += 1;
    }
    fn stroke_rect(&mut self, _: Rect<Committed>, _: &Paint, _: &Stroke) {}
    fn stroke_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint, _: &Stroke) {}
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(&mut self, _: Point<Committed>, _: f32, _: &Paint) {}
    fn draw_paragraph(&mut self, _: &dyn Paragraph, _: Point<Committed>) {
        self.paints += 1;
    }
    fn draw_image(&mut self, _: &Image, _: Rect<Committed>) {
        self.images += 1;
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn fill_rect_effect(&mut self, _: Rect<Committed>, _: &EffectParams) {
        self.effects += 1;
    }
}

#[test]
fn the_devtools_window_paints_no_window_image() {
    on_main(|| {
        let inspected = WidgetApp::new(|| {
            WidgetApp::root(column().child(button("Data")).child(button("Save")))
        });
        let mut ws = AxWorkspace::new(
            inspected,
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        ws.select("Data");
        let rgba = ws.hd.framebuffer_rgba();
        let (w, h) = ws.hd.physical_size();
        let path =
            openapp_env::dump_dir("devtools/d-10").join("accessibility_selected_1000x650.png");
        openapp_paint::test_support::golden::write_png(&path, w, h, &rgba).expect("dump png");

        let mut counter = ImageCounter::default();
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let runtime = ws
                .hd
                .app_mut()
                .runtime_mut(devtools_window())
                .expect("DevTools runtime");
            runtime.mark_root_paint_dirty_window_scoped();
            runtime.paint(&mut counter);
        }
        assert!(
            counter.paints > 0,
            "the DevTools frame painted (a vacuous count proves nothing)"
        );
        assert_eq!(counter.images, 0,
            "D-10: the DevTools window draws no image — a window thumbnail over the inspector cannot come from it");
        assert_eq!(
            counter.effects, 0,
            "D-10: the DevTools window draws no backdrop effect that could mirror window content"
        );
    });
}
