//! Diagnostic frames use a circle so aspect distortion is visible.
use crate::common::on_main;
use openapp_geo::{Insets, Size};
use openapp_layout::AlignItems;
use openapp_paint::ImageSource;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{column, ImageWidget};
#[test]
fn image_aspect_diagnostic_frames() {
    on_main(|| {
        for mode in 0..5 {
            for pad in [0.0, 12.0] {
                let mut s = skia_safe::surfaces::raster_n32_premul((96, 48)).unwrap();
                s.canvas().clear(skia_safe::Color::from_rgb(30, 150, 220));
                let mut p = skia_safe::Paint::default();
                p.set_color(skia_safe::Color::from_rgb(250, 210, 40));
                p.set_anti_alias(true);
                s.canvas().draw_circle((24.0, 24.0), 18.0, &p);
                let src =
                    ImageSource::Image(openapp_paint::Image::from_skia_image(s.image_snapshot()));
                let app = WidgetApp::new_once(move || {
                    let w = ImageWidget::new(src).padding(Insets::uniform(pad));
                    let w = match mode {
                        1 => w.width(192.0),
                        2 => w.height(96.0),
                        4 => w.width(192.0).height(140.0),
                        _ => w,
                    };
                    WidgetApp::root(
                        column()
                            .width(if mode == 3 { 60.0 } else { 240.0 })
                            .height(220.0)
                            .align(AlignItems::Start)
                            .child(w),
                    )
                })
                .theme(Signal::new(Theme::light()));
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 240.0,
                        height: 220.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if let Ok(dir) = std::env::var("OPENAPP_IMAGE_FRAME_DIR") {
                    std::fs::create_dir_all(&dir).unwrap();
                    let path = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &std::path::Path::new(&dir).join(format!("image-{mode}-pad-{pad}")),
                        None,
                    )
                    .expect("evidence dump")
                    .directory
                    .join("frame.png");
                    assert!(path.metadata().unwrap().len() > 0);
                }
            }
        }
    });
}
