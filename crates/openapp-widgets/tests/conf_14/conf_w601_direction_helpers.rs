//! Non-geometric direction helpers retain exact behavior when moved to their owners.
use openapp_geo::LayoutDirection;
use openapp_platform::Key;
use std::{fs, path::PathBuf};

#[test]
fn scalar_direction_preserves_the_existing_float_contract() {
    // Independent expected values pin the retired behavior, including RTL
    // delta(+0.0) staying positive rather than becoming unary-minus -0.0.
    let cases = [
        (0.0, 1.0, 0.0),
        (-0.0, 1.0, 0.0),
        (0.25, 0.75, -0.25),
        (-0.25, 1.25, 0.25),
        (1.0, 0.0, -1.0),
        (2.0, -1.0, -2.0),
        (f32::MIN_POSITIVE, 1.0, -f32::MIN_POSITIVE),
        (f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
        (f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY),
        (f32::NAN, f32::NAN, f32::NAN),
    ];
    for direction in [
        LayoutDirection::Ltr,
        LayoutDirection::Rtl,
        LayoutDirection::Auto,
    ] {
        for (value, fraction, delta) in cases {
            let expected_fraction = if direction == LayoutDirection::Rtl {
                fraction
            } else {
                value
            };
            let expected_delta = if direction == LayoutDirection::Rtl {
                delta
            } else {
                value
            };
            for (actual, expected) in [
                (direction.fraction(value), expected_fraction),
                (direction.delta(value), expected_delta),
            ] {
                if expected.is_nan() {
                    assert!(actual.is_nan());
                } else {
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "{direction:?}: input bits {:08x}",
                        value.to_bits()
                    );
                }
            }
        }
        for count in [0, 1, 2, 7, 31] {
            for index in 0..count.max(1) {
                let expected = if direction == LayoutDirection::Rtl && count != 0 {
                    count - 1 - index
                } else {
                    index
                };
                assert_eq!(direction.index(index, count), expected);
            }
        }
    }
}
#[test]
fn horizontal_keys_change_only_left_and_right_in_rtl() {
    let cases = [
        (Key::ArrowLeft, Key::ArrowRight),
        (Key::ArrowRight, Key::ArrowLeft),
        (Key::ArrowUp, Key::ArrowUp),
        (Key::Home, Key::Home),
        (Key::Character("ß".into()), Key::Character("ß".into())),
    ];
    for (key, reversed) in cases {
        assert_eq!(LayoutDirection::Rtl.horizontal_key(&key), reversed);
        for direction in [LayoutDirection::Ltr, LayoutDirection::Auto] {
            assert_eq!(direction.horizontal_key(&key), key);
        }
    }
}
#[test]
fn directional_image_reflects_its_pixels_in_place_and_restores_the_canvas() {
    openapp_widgets_testkit::on_main(|| {
        let mut source = skia_safe::surfaces::raster_n32_premul((8, 4)).unwrap();
        source.canvas().clear(skia_safe::Color::RED);
        let mut blue = skia_safe::Paint::default();
        blue.set_color(skia_safe::Color::BLUE);
        source
            .canvas()
            .draw_rect(skia_safe::Rect::from_xywh(4.0, 0.0, 4.0, 4.0), &blue);
        let image = openapp_paint::Image::from_skia_image(source.image_snapshot());
        for mirrored in [false, true] {
            let mut target = skia_safe::surfaces::raster_n32_premul((16, 12)).unwrap();
            target.canvas().clear(skia_safe::Color::WHITE);
            let mut painter = openapp_paint::test_support::build_test_painter(target);
            openapp_paint::draw_image_maybe_mirrored(
                &mut painter,
                &image,
                openapp_geo::space::Rect::new(4.0, 3.0, 8.0, 4.0),
                mirrored,
            );
            use openapp_paint::Painter;
            painter.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, 2.0, 2.0),
                &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(0, 255, 0, 255)),
            );
            let mut target = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let info = skia_safe::ImageInfo::new(
                (16, 12),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut pixels = vec![0; 16 * 12 * 4];
            assert!(target.read_pixels(&info, &mut pixels, 16 * 4, (0, 0)));
            let at = |x: usize, y: usize| -> [u8; 4] {
                pixels[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4]
                    .try_into()
                    .unwrap()
            };
            assert_eq!(at(0, 0), [0, 255, 0, 255], "helper must restore the canvas");
            assert_eq!(
                at(5, 4),
                if mirrored {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            );
            assert_eq!(
                at(10, 4),
                if mirrored {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            );
            for (x, y) in [(3, 4), (12, 4), (6, 2), (6, 7)] {
                assert_eq!(at(x, y), [255; 4], "artwork box stays fixed");
            }
        }
    });
}
#[test]
fn helper_declarations_belong_to_geo_platform_and_paint() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let geo =
        syn::parse_file(&fs::read_to_string(crates.join("openapp-geo/src/locale.rs")).unwrap())
            .unwrap();
    assert!(
        geo.items
            .iter()
            .any(|item| matches!(item, syn::Item::Trait(item) if item.ident == "HorizontalKey")),
        "geo needs its own key abstraction; depending on platform would cycle"
    );
    let methods: Vec<_> = geo
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(item)
                if matches!(item.self_ty.as_ref(), syn::Type::Path(ty)
            if ty.path.is_ident("LayoutDirection")) =>
            {
                Some(item)
            }
            _ => None,
        })
        .flat_map(|item| &item.items)
        .filter_map(|item| match item {
            syn::ImplItem::Fn(method) => Some(method.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    for name in ["fraction", "delta", "index", "horizontal_key"] {
        assert!(
            methods.iter().any(|method| method == name),
            "missing LayoutDirection::{name}"
        );
    }
    let platform =
        syn::parse_file(&fs::read_to_string(crates.join("openapp-platform/src/event.rs")).unwrap())
            .unwrap();
    assert!(platform.items.iter().any(|item| matches!(item, syn::Item::Impl(item)
        if item.trait_.as_ref().is_some_and(|(_, path, _)| path.segments.last().is_some_and(|part| part.ident == "HorizontalKey"))
        && matches!(item.self_ty.as_ref(), syn::Type::Path(ty) if ty.path.is_ident("Key")))), "platform owns the concrete key implementation");
    let image_path = crates.join("openapp-paint/src/directional_image.rs");
    assert!(
        image_path.is_file(),
        "the image helper belongs beside Painter"
    );
    let image = syn::parse_file(&fs::read_to_string(image_path).unwrap()).unwrap();
    assert!(image.items.iter().any(|item| matches!(item, syn::Item::Fn(item)
        if item.sig.ident == "draw_image_maybe_mirrored" && matches!(item.vis, syn::Visibility::Public(_)))));
}
