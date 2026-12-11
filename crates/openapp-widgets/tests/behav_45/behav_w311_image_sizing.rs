//! ImageWidget sizing must be available to layout before paint. Width/height are outer
//! box declarations; native ratio belongs to content inside padding.
use super::behav_w311_image_source::{deliveries, is_real_solve};
use crate::common::on_main;
use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::test_support::MockPainter;
use openapp_paint::{ImageSource, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Dimension, Theme};
use openapp_widget::{Runtime, Sizable, Styled, Widget};
use openapp_widgets::{column, ImageFit, ImageWidget};
const VIEW: Size = Size {
    width: 240.0,
    height: 200.0,
};
// A lossless 48x24, 2:1 translucent bitmap; dimensions are fixture data, not theme pins.
const PNG: &[u8] = include_bytes!("../style_support/image_witness_48x24.png");
fn source() -> ImageSource {
    ImageSource::Bytes(std::sync::Arc::from(PNG))
}
fn mount(src: ImageSource, mode: u8, pad: f32) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        let w = ImageWidget::new(src)
            .fit(ImageFit::Contain)
            .padding(Insets::uniform(pad));
        let w = match mode {
            1 => w.width(96.0),
            2 => w.height(48.0),
            3 => w.width(96.0).height(60.0),
            6 => w.width(96.0).height(60.0).fit(ImageFit::Fill),
            7 => w.height(Dimension::Percent(0.25)),
            4 => w.width(Dimension::Percent(0.5)),
            _ => w,
        };
        Box::new(
            column()
                .width(if mode == 5 { 24.0 } else { 240.0 })
                .height(200.0)
                .align(AlignItems::Start)
                .child(w),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt.layout(VIEW);
    let id = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name() == "Image")
        })
        .expect("mounted image")
        .0;
    (rt, id)
}
fn bounds(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find(|(i, _)| *i == id)
        .unwrap()
        .1
}
fn assert_size(got: Size, w: f32, h: f32) {
    assert!(
        (got.width - w).abs() < 0.1 && (got.height - h).abs() < 0.1,
        "Image first layout: expected {w}x{h}, got {got:?}"
    );
}
macro_rules! size_case {
    ($name:ident,$mode:expr,$w:expr,$h:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let (rt, id) = mount(source(), $mode, 0.0);
                assert_size(bounds(&rt, id).size, $w, $h);
            });
        }
    };
}
size_case!(unsized_is_native_before_any_paint, 0, 48.0, 24.0);
size_case!(width_only_derives_height_before_any_paint, 1, 96.0, 48.0);
size_case!(height_only_derives_width_before_any_paint, 2, 96.0, 48.0);
size_case!(both_declared_axes_keep_the_outer_box, 3, 96.0, 60.0);
size_case!(percent_width_derives_height, 4, 120.0, 60.0);
size_case!(native_image_shrinks_to_a_narrow_parent, 5, 24.0, 12.0);
#[test]
fn natural_padding_expands_native_content() {
    on_main(|| {
        let (rt, id) = mount(source(), 0, 5.0);
        assert_size(bounds(&rt, id).size, 58.0, 34.0);
    });
}
#[test]
fn width_and_padding_derive_the_content_aspect() {
    on_main(|| {
        let (rt, id) = mount(source(), 1, 5.0);
        assert_size(bounds(&rt, id).size, 96.0, (96.0 - 10.0) / 2.0 + 10.0);
    });
}
#[test]
fn definite_padding_insets_the_bitmap() {
    on_main(|| {
        let (mut rt, id) = mount(source(), 3, 5.0);
        let b = bounds(&rt, id);
        assert_size(b.size, 96.0, 60.0);
        let mut p = MockPainter::new();
        rt.paint(&mut p as &mut dyn Painter);
        assert_eq!(
            p.image_rects.len(),
            1,
            "control: decoded bitmap must paint once"
        );
        let image = p.image_rects[0];
        assert_size(image.size, 86.0, 43.0);
        assert!(
            (image.origin.x - (b.origin.x + 5.0)).abs() < 0.1,
            "padding must inset bitmap: {image:?} inside {b:?}"
        );
    });
}
#[test]
fn painting_does_not_change_the_next_measurement() {
    on_main(|| {
        let (mut rt, id) = mount(source(), 0, 0.0);
        let before = bounds(&rt, id);
        let mut p = MockPainter::new();
        rt.paint(&mut p);
        rt.layout(VIEW);
        assert_eq!(
            bounds(&rt, id),
            before,
            "paint must not feed decoded size back into layout"
        );
    });
}
#[test]
fn a_broken_image_has_no_guessed_ratio() {
    on_main(|| {
        let src = ImageSource::Bytes(std::sync::Arc::from(&b"broken image"[..]));
        let (rt, id) = mount(src, 0, 0.0);
        assert_size(bounds(&rt, id).size, 0.0, 0.0);
    });
}
#[test]
fn a_broken_image_preserves_declared_box() {
    on_main(|| {
        let src = ImageSource::Bytes(std::sync::Arc::from(&b"broken image"[..]));
        let (rt, id) = mount(src, 3, 0.0);
        assert_size(bounds(&rt, id).size, 96.0, 60.0);
    });
}
#[test]
fn image_has_only_the_shared_sizing_builders() {
    let text = include_str!("../../src/image.rs");
    let offenders: Vec<_> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            l.trim_start().starts_with("pub fn intrinsic_width")
                || l.trim_start().starts_with("pub fn intrinsic_height")
        })
        .map(|(i, l)| format!("image.rs:{}: {}", i + 1, l.trim()))
        .collect();
    assert!(
        offenders.is_empty(),
        "duplicate sizing API must be removed: {offenders:#?}"
    );
}
#[test]
fn async_dimensions_invalidate_layout_and_then_settle() {
    on_main(|| {
        let trace = openapp_trace::TestSubscriber::install();
        let delivery = deliveries();
        openapp_async::install_spawner(delivery.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.png");
        std::fs::write(&path, PNG).unwrap();
        let src = ImageSource::file_url(&path).unwrap();
        let (mut rt, id) = mount(src, 1, 0.0);
        // End the initial frame so its mount dirtiness cannot masquerade as
        // the dimension-arrival invalidation we are measuring.
        rt.tick(&[], VIEW, &mut MockPainter::new());
        assert!(
            !rt.arena().dirty_bits_for(id).unwrap().layout_dirty(),
            "control: initial frame settled before delivery"
        );
        delivery.deliver(0);
        rt.flush_signals();
        let dirty = rt.arena().dirty_bits_for(id).unwrap();
        assert!(dirty.layout_dirty(),"Image dimension arrival must subscribe in layout and invalidate layout before any paint");
        let before = trace.subscriber().records().len();
        let mut p = MockPainter::new();
        rt.tick(&[], VIEW, &mut p);
        assert_size(bounds(&rt, id).size, 96.0, 48.0);
        let records = trace.subscriber().records();
        let layouts = records[before..]
            .iter()
            .filter(|r| is_real_solve(r))
            .count();
        assert_eq!(
            layouts, 1,
            "one dimension delivery must cause exactly one layout pass"
        );
        let settled = records.len();
        for _ in 0..3 {
            rt.tick(&[], VIEW, &mut MockPainter::new());
        }
        let idle = trace.subscriber().records();
        assert_eq!(
            idle[settled..].iter().filter(|r| is_real_solve(r)).count(),
            0,
            "paint/idle must not schedule another intrinsic-size layout"
        );
        openapp_async::drain_main_thread_queue();
        rt.flush_signals();
        assert!(
            !rt.arena().dirty_bits_for(id).unwrap().layout_dirty(),
            "settled image must not schedule another layout on paint/idle"
        );
    });
}

#[test]
fn explicit_fill_padding_insets_the_bitmap_without_changing_outer_size() {
    on_main(|| {
        let (mut rt, id) = mount(source(), 6, 5.0);
        let b = bounds(&rt, id);
        assert_size(b.size, 96.0, 60.0);
        let mut p = MockPainter::new();
        rt.paint(&mut p);
        assert_eq!(p.image_rects.len(), 1);
        let image = p.image_rects[0];
        assert_size(image.size, 86.0, 50.0);
        assert!(
            (image.origin.x - b.origin.x - 5.0).abs() < 0.1
                && (image.origin.y - b.origin.y - 5.0).abs() < 0.1,
            "padding must offset content from the outer box: {image:?} vs {b:?}"
        );
    });
}
size_case!(percent_height_derives_width, 7, 100.0, 50.0);
#[test]
fn image_fixture_is_a_valid_bitmap_with_the_declared_native_size() {
    on_main(|| {
        let img = source().decode().expect("valid bitmap fixture");
        // The probe control verifies encoded dimensions without relying on ImageWidget widget layout.
        assert_eq!(img.width(), 48);
        assert_eq!(img.height(), 24);
    });
}

#[test]
fn async_source_is_requested_by_layout_before_any_paint() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.png");
        std::fs::write(&path, PNG).unwrap();
        let src = ImageSource::file_url(&path).unwrap();
        let (_rt, _id) = mount(src, 1, 0.0);
        assert_eq!(openapp_widgets::url_image_loader::url_image_registry_len_for_test(),1,"image dimensions must be requested before painting; paint cannot be the trigger for intrinsic metadata");
    });
}

#[test]
fn predecoded_image_has_native_size_before_paint() {
    on_main(|| {
        let native = skia_safe::Image::from_encoded(skia_safe::Data::new_copy(PNG))
            .expect("valid Skia image");
        let (rt, id) = mount(
            ImageSource::Image(openapp_paint::Image::from_skia_image(native)),
            0,
            0.0,
        );
        assert_size(bounds(&rt, id).size, 48.0, 24.0);
    });
}
#[test]
fn file_source_has_native_size_before_paint() {
    on_main(|| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.png");
        std::fs::write(&path, PNG).unwrap();
        let (rt, id) = mount(ImageSource::Path(path), 0, 0.0);
        assert_size(bounds(&rt, id).size, 48.0, 24.0);
    });
}
