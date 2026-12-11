//! **Card `w3-33` — paint a widget MOUNTED, not detached.**
//!
//! A widget whose visible text is a CHILD — the Combobox's trigger is its own
//! `TextField` — is only whole through the runtime's paint walk: its own paint
//! body draws the frame, the child draws the text. This mounts `build` in a
//! real `Runtime` (with the text-model registry every app installs), in a
//! definite `size` frame at `origin`, and paints ONE frame into a real Skia
//! raster of `surface` px at 1×, pre-cleared to `clear`.

use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable as _, Widget};
use openapp_widgets::{column, container, row, spacer_of};

pub(crate) fn mounted_surface(
    theme: &Theme,
    surface: (i32, i32),
    origin: Point,
    size: Size,
    clear: Color,
    build: impl FnOnce() -> Box<dyn Widget>,
) -> skia_safe::Surface {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme.clone()));
    rt.bind_window_sink(std::rc::Rc::new(
        openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(|| 1.0)),
    ));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        Box::new(
            column().child(spacer_of(origin.y)).child(
                row().child(spacer_of(origin.x)).child(
                    container()
                        .width(size.width)
                        .height(size.height)
                        .body(build()),
                ),
            ),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let _ = rt.advance_animations(Duration::from_millis(800));
    SignalRuntime::flush();
    let info = skia_safe::ImageInfo::new_n32_premul(surface, None);
    let mut raster = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    raster.canvas().clear(skia_safe::Color::from_argb(
        clear.a(),
        clear.r(),
        clear.g(),
        clear.b(),
    ));
    let mut painter = build_test_painter(raster);
    let view = Size {
        width: surface.0 as f32,
        height: surface.1 as f32,
    };
    rt.tick(&[], view, &mut painter as &mut dyn Painter);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}
