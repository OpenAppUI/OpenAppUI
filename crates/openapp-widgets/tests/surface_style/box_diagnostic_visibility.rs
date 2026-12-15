//! Warnings use published visibility, including recovery without paint.
use openapp_geo::{Insets, Size};
use openapp_paint::Shadow;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Border;
use openapp_widget::{GeometryCtx, PaintCtx, Renderable, Runtime, SurfaceChrome, Widget};
use openapp_widgets_testkit::on_main;
struct Probe {
    chrome: SurfaceChrome,
    visible: Signal<bool>,
    clip_children: bool,
}
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        let mapping = openapp_widget::Mapping::new().visible(self.visible.clone());
        if self.clip_children {
            mapping.clip(Some(openapp_widget::ChildClip::square(
                openapp_geo::space::Rect::default(),
            )))
        } else {
            mapping
        }
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.chrome.prepare_box(
            ctx,
            bounds,
            self.chrome
                .box_insets(Insets::uniform(20.0), Border::NONE, &ctx.theme.spacing),
            Shadow::NONE,
        );
    }
}
#[test]
fn hidden_visible_hidden_visible_rearms_without_paint() {
    on_main(|| {
        let mut trace = openapp_trace::TestSubscriber::install();
        trace.subscriber_mut().drain();
        let visible = Signal::new(false);
        let mut rt = Runtime::new(WindowId::MAIN);
        let (id, _) = rt.arena_mut().insert(Box::new(Probe {
            chrome: SurfaceChrome::default(),
            visible: visible.clone(),
            clip_children: false,
        }));
        rt.set_root(id);
        rt.layout(Size {
            width: 18.0,
            height: 18.0,
        });
        assert_eq!(
            trace
                .subscriber()
                .find("layout::insufficient_box_space", &[])
                .len(),
            0
        );
        for (on, expected) in [(true, 1), (true, 1), (false, 1), (true, 2)] {
            visible.set(on);
            SignalRuntime::flush();
            rt.prepare_geometry();
            assert_eq!(
                trace
                    .subscriber()
                    .find("layout::insufficient_box_space", &[])
                    .len(),
                expected
            );
        }
    });
}
#[test]
fn empty_child_clip_does_not_hide_the_own_surface_warning() {
    on_main(|| {
        let mut trace = openapp_trace::TestSubscriber::install();
        trace.subscriber_mut().drain();
        let mut rt = Runtime::new(WindowId::MAIN);
        let (id, _) = rt.arena_mut().insert(Box::new(Probe {
            chrome: SurfaceChrome::default(),
            visible: Signal::new(true),
            clip_children: true,
        }));
        rt.set_root(id);
        rt.layout(Size {
            width: 18.0,
            height: 18.0,
        });
        assert_eq!(
            trace
                .subscriber()
                .find("layout::insufficient_box_space", &[])
                .len(),
            1
        );
    });
}

struct Parent {
    child: Option<Probe>,
    id: Option<openapp_geo::WidgetId>,
    clip: Signal<Option<openapp_widget::ChildClip>>,
    transform: Signal<openapp_geo::Affine>,
}
impl Renderable for Parent {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Parent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        out.extend(self.id);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if let Some(child) = self.child.take() {
            self.id = Some(arena.insert(Box::new(child)).0);
        }
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new()
            .clip(self.clip.clone())
            .transform(self.transform.clone())
    }
}
#[test]
fn ancestor_clip_and_translation_rearm_child_warning_without_extra_preparation() {
    on_main(|| {
        let mut trace = openapp_trace::TestSubscriber::install();
        trace.subscriber_mut().drain();
        let clip = Signal::new(Some(openapp_widget::ChildClip::square(
            openapp_geo::space::Rect::default(),
        )));
        let transform = Signal::new(openapp_geo::Affine::IDENTITY);
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.arena_mut().insert(Box::new(Parent {
            child: Some(Probe {
                chrome: SurfaceChrome::default(),
                visible: Signal::new(true),
                clip_children: false,
            }),
            id: None,
            clip: clip.clone(),
            transform: transform.clone(),
        }));
        rt.set_root(root);
        rt.layout(Size {
            width: 18.0,
            height: 18.0,
        });
        let count = |t: &openapp_trace::InstalledTestSubscriber| {
            t.subscriber()
                .find("layout::insufficient_box_space", &[])
                .len()
        };
        assert_eq!(count(&trace), 0);
        clip.set(Some(openapp_widget::ChildClip::square(
            openapp_geo::space::Rect::new(0.0, 0.0, 18.0, 18.0),
        )));
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(count(&trace), 1);
        transform.set(openapp_geo::Affine::translate(100.0, 0.0));
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(count(&trace), 1, "translated beyond ancestor clip");
        transform.set(openapp_geo::Affine::IDENTITY);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(count(&trace), 2, "visible again after translation");
    });
}
