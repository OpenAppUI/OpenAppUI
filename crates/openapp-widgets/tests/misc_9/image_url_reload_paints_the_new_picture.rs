//! A URL image whose bytes changed behind its address (a replaced file, a new
//! profile picture) shows the new picture once the app asks for it again with
//! `url_image_loader::invalidate`, in the window that already painted the old
//! one: the window's image cache holds what the loader decoded, not the first
//! thing the address ever gave.

use std::path::Path;

use openapp_geo::Size;
use openapp_paint::ImageSource;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::url_image_loader::invalidate;
use openapp_widgets::{avatar, ImageFit, ImageWidget};

use super::url_widget_support::on_main;

const SIDE: f32 = 64.0;

fn write(path: &Path, rgba: [u8; 4]) {
    let png = openapp_paint::test_support::fixtures::sample_png_bytes(8, 8, rgba);
    std::fs::write(path, png).expect("write the picture");
}

/// Mount `build(source)`, let the picture arrive, replace it and ask for it
/// again: the centre pixel before and after.
fn reloaded<W: Widget + 'static>(
    build: impl FnOnce(ImageSource) -> W + 'static,
) -> ([u8; 4], [u8; 4]) {
    openapp_async::install_spawner(openapp_async::noop_spawner());
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("picture.png");
    write(&path, [255, 0, 255, 255]);
    let source = ImageSource::Url(url::Url::from_file_path(&path).expect("absolute path"));
    let shown = source.clone();
    let app = WidgetApp::new_once(move || WidgetApp::root(build(shown)));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: SIDE,
        height: SIDE,
    })
    .unpainted()
    .install(app);
    let mut settle = || {
        for _ in 0..3 {
            h.tick();
            openapp_async::drain_main_thread_queue();
        }
        h.tick();
        h.pixel_at_logical(SIDE / 2.0, SIDE / 2.0)
    };
    let first = settle();
    write(&path, [0, 160, 0, 255]);
    invalidate(&source);
    (first, settle())
}

#[test]
fn an_image_shows_the_picture_its_address_gives_now() {
    on_main(|| {
        let (first, second) = reloaded(|source| {
            ImageWidget::new(source)
                .fit(ImageFit::Cover)
                .width(SIDE)
                .height(SIDE)
        });
        assert_eq!(first, [255, 0, 255, 255], "the first picture");
        assert_eq!(second, [0, 160, 0, 255], "the picture that replaced it");
    });
}

#[test]
fn an_avatar_shows_the_picture_its_address_gives_now() {
    on_main(|| {
        let (first, second) = reloaded(|source| avatar("Zoe Zephyr").size(SIDE).image(source));
        assert_eq!(first, [255, 0, 255, 255], "the first picture");
        assert_eq!(second, [0, 160, 0, 255], "the picture that replaced it");
    });
}
