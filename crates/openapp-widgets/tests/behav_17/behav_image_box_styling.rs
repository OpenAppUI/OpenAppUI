//! ImageWidget box styling through the real raster and reactive runtime.
use crate::common;
use openapp_geo::{BoxConstraints, Insets, Point, Size};
use openapp_paint::{Color, ImageSource, Paint, Shadow};
use openapp_signals::Signal;
use openapp_style::{Border, BorderStyle};
use openapp_widget::{Sizable, Styled};
use openapp_widgets::Accessible as _;
use openapp_widgets::{container, ImageWidget};

const RED_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0,
    5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
fn image() -> ImageWidget {
    ImageWidget::new(ImageSource::Bytes(RED_PNG.into())).accessibility_label("Picture")
}
fn blue_border() -> Border {
    Border::new(4.0, BorderStyle::Solid, Color::rgba(0, 0, 255, 255))
}
fn shadow() -> Shadow {
    Shadow::new(Point::new(0.0, 10.0), 2.0, Color::rgba(0, 0, 0, 220))
}

// SEAM-TEST-TAXONOMY: cell=ImageWidget × L8; kind=mechanism-witness; mechanism=reactive box properties reach raster pixels and old shadow damage is erased
#[test]
fn reactive_image_box_paints_and_erases_its_shadow() {
    common::on_main(|| {
        let bg = Signal::new(Paint::Solid(Color::rgba(0, 255, 0, 255)));
        let border = Signal::new(blue_border());
        let halo = Signal::new(shadow());
        let padding = Signal::new(Insets::uniform(12.0));
        let picture = image()
            .width(64.0)
            .height(64.0)
            .background(bg.clone())
            .border(border.clone())
            .shadow(halo.clone())
            .padding(padding.clone());
        let mut h = common::mount(
            Size {
                width: 144.0,
                height: 144.0,
            },
            move || {
                container()
                    .background(Paint::Solid(Color::rgba(255, 255, 255, 255)))
                    .padding(Insets::uniform(32.0))
                    .body(picture)
            },
        );
        let b = h
            .find(openapp_platform::query::Query::label("Picture"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let x = b.origin.x;
        let y = b.origin.y;
        assert_eq!(
            h.pixel_at_logical(x + 2.0, y + 30.0),
            [0, 0, 255, 255],
            "4px border paints over bitmap"
        );
        assert_eq!(
            h.pixel_at_logical(x + 7.0, y + 30.0),
            [0, 255, 0, 255],
            "padding reveals background"
        );
        assert_eq!(
            h.pixel_at_logical(x + 30.0, y + 30.0),
            [255, 0, 0, 255],
            "content contains the bitmap"
        );
        let below = h.pixel_at_logical(x + 30.0, y + b.size.height + 5.0);
        assert!(
            below[0] < 230 && below[1] < 230 && below[2] < 230,
            "shadow casts outside the box: {below:?}"
        );

        bg.set(Paint::Solid(Color::rgba(255, 255, 0, 255)));
        border.set(Border::NONE);
        halo.set(Shadow::NONE);
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(x + 2.0, y + 30.0),
            [255, 255, 0, 255],
            "old border erased and background updated"
        );
        assert_eq!(
            h.pixel_at_logical(x + 30.0, y + b.size.height + 5.0),
            [255, 255, 255, 255],
            "removing shadow erases the old outside pixels"
        );
        // A forced full clear must match the incremental update byte for byte.
        let incremental = h.framebuffer_rgba();
        // The full-clear fault controls the painter, not runtime dirtiness;
        // request both so this reference actually redraws the whole tree.
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        h.faults().force_full_clear_next();
        h.tick();
        let reference = h.framebuffer_rgba();
        let first_difference = incremental.iter().zip(&reference).position(|(a, b)| a != b);
        assert!(
            first_difference.is_none(),
            "partial repaint differs from full repaint at byte {first_difference:?}"
        );

        padding.set(Insets::ZERO);
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(x + 7.0, y + 30.0),
            [255, 0, 0, 255],
            "reactive padding expands bitmap into former inset"
        );
        padding.set(Insets::uniform(100.0));
        h.tick_until_idle();
        assert_eq!(
            h.find(openapp_platform::query::Query::label("Picture"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap(),
            b,
            "padding never expands an explicitly sized outer box"
        );
        assert_eq!(
            h.pixel_at_logical(x + 30.0, y + 30.0),
            [255, 255, 0, 255],
            "padding that exhausts the content box draws only the background"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ImageWidget × L8; kind=mechanism-witness; mechanism=padding participates in intrinsic measurement and clamps inside fixed constraints
#[test]
fn image_padding_contributes_to_intrinsic_measurement() {
    common::on_main(|| {
        let w = || {
            ImageWidget::new(ImageSource::Bytes(
                openapp_paint::test_support::fixtures::sample_png_bytes(40, 20, [255, 0, 0, 255])
                    .into(),
            ))
            .padding(Insets {
                left: 3.0,
                right: 7.0,
                top: 2.0,
                bottom: 4.0,
            })
        };
        assert_eq!(
            common::solved_size(
                BoxConstraints::loose(Size {
                    width: 100.0,
                    height: 100.0
                }),
                w
            ),
            Size {
                width: 50.0,
                height: 26.0
            }
        );
        assert_eq!(
            common::solved_size(
                BoxConstraints::tight(Size {
                    width: 8.0,
                    height: 5.0
                }),
                w
            ),
            Size {
                width: 8.0,
                height: 5.0
            }
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ImageWidget × L8; kind=mechanism-witness; mechanism=reactive border patterns produce actual gaps and round dots at both device scales
#[test]
fn border_patterns_paint_gaps_and_repaint_to_solid() {
    common::on_main(|| {
        for scale in [1.0, 2.0] {
            let border = Signal::new(blue_border());
            let b = border.clone();
            let mut h = common::mount(
                Size {
                    width: 160.0,
                    height: 100.0,
                },
                move || {
                    container()
                        .padding(Insets::uniform(12.0))
                        .body(image().width(128.0).height(64.0).border(b))
                },
            );
            h.env().set_scale_factor(scale);
            let bounds = h
                .find(openapp_platform::query::Query::label("Picture"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            let scan = |h: &mut openapp_platform::headless::HeadlessHarness<
                openapp_widget::WidgetApp,
            >| {
                (10..110)
                    .map(|x| {
                        let pixel =
                            h.pixel_at_logical(bounds.origin.x + x as f32, bounds.origin.y + 2.0);
                        pixel[2] > 200 && pixel[0] < 80
                    })
                    .collect::<Vec<_>>()
            };
            let solid = scan(&mut h);
            assert!(solid.iter().all(|p| *p));
            let mut patterns = Vec::new();
            for style in [BorderStyle::Dashed, BorderStyle::Dotted] {
                border.set(blue_border().with_style(style));
                h.tick_until_idle();
                let pixels = scan(&mut h);
                assert!(pixels.iter().any(|p| *p), "pattern must paint");
                assert!(
                    pixels.iter().any(|p| !*p),
                    "pattern must have gaps: {style:?}"
                );
                patterns.push(pixels);
            }
            assert_ne!(patterns[0], patterns[1], "dashes and dots must differ");
            border.set(blue_border());
            h.tick_until_idle();
            assert_eq!(scan(&mut h), solid, "pattern changes must clear old gaps");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=Container × L8; kind=mechanism-witness; mechanism=Container forwards reactive border width and pattern into real shared-painter pixels
#[test]
fn container_border_patterns_reach_raster() {
    common::on_main(|| {
        let border = Signal::new(blue_border());
        let b = border.clone();
        let mut h = common::mount(
            Size {
                width: 160.0,
                height: 100.0,
            },
            move || {
                container()
                    .padding(Insets::uniform(12.0))
                    .body(container().width(128.0).height(64.0).border(b))
            },
        );
        for style in [BorderStyle::Dashed, BorderStyle::Dotted, BorderStyle::Solid] {
            border.set(blue_border().with_style(style));
            h.tick_until_idle();
            let pixels = (20..120)
                .map(|x| {
                    let p = h.pixel_at_logical(x as f32, 12.0);
                    p[2] > 200 && p[0] < 100
                })
                .collect::<Vec<_>>();
            assert!(pixels.iter().any(|p| *p));
            assert_eq!(pixels.iter().all(|p| *p), style == BorderStyle::Solid);
        }
    });
}
