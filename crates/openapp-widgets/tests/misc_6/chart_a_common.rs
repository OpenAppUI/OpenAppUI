//! Chart heat, lane A — the mount rig the `chart_a_*` witnesses share: a chart
//! as the window's root, in light or dark, left-to-right or right-to-left,
//! ticked through the production frame; its last built model and its pixels.

use std::any::Any;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::chart_model::{ChartModel, Mark, MarkShape};
use openapp_widgets::Chart;

/// The witnesses' window.
pub const WIN: Size = Size {
    width: 480.0,
    height: 300.0,
};

/// A mounted chart.
pub struct Rig {
    pub h: HeadlessHarness<WidgetApp>,
    root: WidgetId,
    size: Size,
}

/// Mount `build()` as the root of a `WIN` window and tick it three frames.
pub fn mount<W: Widget + 'static>(
    build: impl FnOnce() -> W + 'static,
    dark: bool,
    rtl: bool,
) -> Rig {
    mount_sized(build, WIN, dark, rtl)
}

/// [`mount`] in a window of `size`.
pub fn mount_sized<W: Widget + 'static>(
    build: impl FnOnce() -> W + 'static,
    size: Size,
    dark: bool,
    rtl: bool,
) -> Rig {
    let theme = Signal::new(if dark { Theme::dark() } else { Theme::light() });
    let app = WidgetApp::new_once(move || WidgetApp::root(build())).theme(theme);
    let mut h = openapp_widgets_testkit::MountSpec::new(size)
        .unpainted()
        .install(app);
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
    );
    for _ in 0..3 {
        h.tick();
    }
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    Rig { h, root, size }
}

impl Rig {
    /// The mounted chart.
    pub fn with_chart<R>(&self, f: impl FnOnce(&Chart) -> R) -> R {
        let runtime = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let chart = (arena.get(self.root).expect("root present") as &dyn Any)
            .downcast_ref::<Chart>()
            .expect("root is a Chart");
        f(chart)
    }

    /// The mounted chart `id`.
    pub fn with_chart_at<R>(&self, id: WidgetId, f: impl FnOnce(&Chart) -> R) -> R {
        let runtime = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        f((arena.get(id).expect("chart present") as &dyn Any)
            .downcast_ref::<Chart>()
            .expect("a Chart"))
    }

    /// The model the chart's last paint built.
    pub fn model(&self) -> Rc<ChartModel> {
        self.with_chart(|c| c.model_for_test())
            .expect("the chart painted and built a model")
    }

    /// Tick `n` frames.
    pub fn tick(&mut self, n: usize) {
        for _ in 0..n {
            self.h.tick();
        }
    }

    /// The pixel at a logical point.
    pub fn px(&mut self, x: f32, y: f32) -> [u8; 4] {
        self.h.pixel_at_logical(x, y)
    }

    /// The window's ground: the bottom-left pixel, below the x labels, where
    /// a chart paints nothing (the top corners hold the legend and the title).
    pub fn ground(&mut self) -> [u8; 4] {
        self.px(0.5, self.size.height - 1.5)
    }

    /// Dump the frame (and its layout / AX evidence) under `chart_a/<tag>`.
    pub fn dump(&mut self, tag: &str) -> std::path::PathBuf {
        openapp_widgets_testkit::dump(&mut self.h, &format!("chart_a/{tag}"))
            .expect("frame dump")
            .directory
    }
}

/// Whether two pixels differ by more than `tol` in any channel.
pub fn differs(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > tol)
}

/// The centre of a mark's geometry (a vertex is its own centre).
pub fn centre(mark: &Mark) -> (f32, f32) {
    match mark.shape {
        MarkShape::Rect(r) => (
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        ),
        MarkShape::Circle { center, .. } => (center.x, center.y),
        MarkShape::Vertex(p) => (p.x, p.y),
        MarkShape::Wedge { center, .. } => (center.x, center.y),
        _ => panic!("unknown mark shape {:?}", mark.shape),
    }
}
