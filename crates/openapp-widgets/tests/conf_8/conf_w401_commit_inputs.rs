//! A measured zero-slot widget can stage a new value without moving its rect.
//!
//! Heat 3 / U5-1: the probe stages what its size door is handed (the window's
//! device scale, through `MeasureCtx`). It staged the viewport its no-hook
//! `Renderable::layout` saw until that fallback was deleted; the invariant is
//! the same: a rect-invariant input change crosses the commit boundary.
use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::column;
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};

struct ViewportStageProbe {
    id: openapp_widget::IdPublication,
    staged: Cell<f32>,
    published: Rc<Cell<f32>>,
    commits: Rc<Cell<usize>>,
}
impl Renderable for ViewportStageProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ViewportStageProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.staged.set(ctx.scale_factor());
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(0.0))
            .with_height(openapp_widget::Dimension::Px(0.0))
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn commit_layout_side_effect(
        &self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.published.set(self.staged.get());
        self.commits.set(self.commits.get() + 1);
    }
}
#[test]
fn scale_change_commits_new_staged_inputs_even_when_the_leaf_rect_stays_zero() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let id = openapp_widget::IdPublication::new();
        let published = Rc::new(Cell::new(0.0_f32));
        let commits = Rc::new(Cell::new(0));
        let probe = ViewportStageProbe {
            id: id.clone(),
            staged: Cell::new(0.0),
            published: published.clone(),
            commits: commits.clone(),
        };
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(probe)));
        let initial = Size {
            width: 800.0,
            height: 600.0,
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = initial;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            published.get(),
            1.0,
            "the fixture really stages and commits its inputs"
        );
        let id = id.read_only().peek().expect("real mounted probe");
        let initial_rect = harness.widget_bounds(id).unwrap();
        assert_eq!(initial_rect.size, Size::default());
        harness.env().set_scale_factor(2.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            harness.widget_bounds(id),
            Some(initial_rect),
            "this is a rect-invariant input change"
        );
        assert_eq!(
            published.get(),
            2.0,
            "new measured inputs must cross the commit boundary"
        );
        let settled_commits = commits.get();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            commits.get(),
            settled_commits,
            "unchanged idle frames retain commit pruning"
        );
    });
}
