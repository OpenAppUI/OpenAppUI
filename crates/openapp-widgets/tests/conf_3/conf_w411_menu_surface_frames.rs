//! w4-11 premise controls and unchanged menu-panel frames. This module runs
//! on either production version. G1/G2 capture never updates committed goldens.
use openapp_geo::{LayoutDirection, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter, Shadow};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Border, BorderStyle, ResolvedBorder, Theme};
use openapp_widget::{paint_resolved_surface, ResolvedSurface, Sizable, Styled};
use openapp_widgets::{menu, Menu};
use openapp_widgets_testkit::{
    detached_arena, new_skia_surface, on_main, paint_prepared_fixture, PaintFixture,
};

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(24.0, 24.0),
    size: Size {
        width: 272.0,
        height: 104.0,
    },
};
const FILL: Color = Color::rgba(33, 83, 137, 220);
const EDGE: Color = Color::rgb(227, 131, 43);
fn shadow() -> Shadow {
    Shadow::new(
        openapp_geo::space::Point::new(3.0, 4.0),
        8.0,
        Color::rgba(91, 27, 153, 110),
    )
    .with_spread(1.0)
}

fn shared_surface_ops(border: ResolvedBorder, shadow: Shadow) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    let widget = menu(Vec::new());
    let (arena, id) = detached_arena(&widget);
    let fixture = PaintFixture::new(&Theme::light());
    let mut ctx = fixture.context(&mut painter, id, &arena);
    let surface =
        ResolvedSurface::new(Paint::Solid(FILL), ResolvedSurface::NO_WASH, border, shadow);
    paint_resolved_surface(&mut ctx, BOUNDS, 13.0, &surface);
    painter.calls
}

/// Only the previous predicate is reproduced here. Compare the actual border
/// painter with the shared door's border contribution, after proving/removing
/// its one distinct fill op; no local shadow/fill/border compositor remains.
fn border_ops(border: ResolvedBorder, shared: bool) -> Vec<String> {
    let calls = if shared {
        let mut calls = shared_surface_ops(border, Shadow::NONE);
        let fills: Vec<_> = calls
            .iter()
            .enumerate()
            .filter_map(|(i, op)| match op {
                PaintCall::FillRrect {
                    rect,
                    radius,
                    paint: Paint::Solid(color),
                } if *rect == BOUNDS && *radius == 13.0 && *color == FILL => Some(i),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills.len(),
            1,
            "the shared door must emit exactly one identifiable surface fill"
        );
        calls.remove(fills[0]);
        calls
    } else {
        let mut painter = MockPainter::new();
        if border.width > 0.0 && border.color.a() != 0 {
            openapp_paint::paint_box_border(
                &mut painter,
                BOUNDS,
                13.0,
                &Paint::Solid(border.color),
                &border.stroke(),
            );
        }
        painter.calls
    };
    calls.iter().map(|op| format!("{op:?}")).collect()
}

#[test]
fn border_predicates_differ_only_at_positive_infinity_but_painter_ops_agree() {
    on_main(|| {
        let widths = [
            0.0,
            -0.0,
            -1.0,
            f32::NAN,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::from_bits(1),
            2.0,
            60.0,
            f32::MAX,
        ];
        let mut disagreements = 0;
        for width in widths {
            for alpha in [0, 1, 255] {
                for style in [BorderStyle::Solid, BorderStyle::Dashed, BorderStyle::Dotted] {
                    let border = ResolvedBorder::new(width, style, EDGE.with_alpha(alpha));
                    let old = width > 0.0 && alpha != 0;
                    let visible = border.is_visible();
                    assert_eq!(
                        visible,
                        width.is_finite() && width > 0.0 && alpha != 0,
                        "resolved visibility for width={width:?}, alpha={alpha}"
                    );
                    let differs = width == f32::INFINITY && alpha != 0;
                    assert_eq!(old != visible, differs, "unexpected predicate difference");
                    disagreements += usize::from(differs);
                    let before = border_ops(border.clone(), false);
                    let after = border_ops(border, true);
                    assert_eq!(
                        before, after,
                        "width={width:?}, alpha={alpha}, style={style:?}"
                    );
                    assert_eq!(
                        !before.is_empty(),
                        visible,
                        "a visible border must contribute an operation"
                    );
                }
            }
        }
        assert_eq!(
            disagreements, 6,
            "+infinity × nonzero alpha × three patterns must exercise the difference"
        );
    });
}

#[test]
fn declared_menu_panel_preserves_the_shared_surface_operation_order() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let _ = openapp_style::AccessibilityPreferences::signal();
        let border = Border::solid(2.0, EDGE);
        let widget = menu(Vec::new())
            .background(Paint::Solid(FILL))
            .border(border.clone())
            .corner_radius(13.0)
            .shadow(shadow())
            .width(BOUNDS.size.width);
        let fixture = PaintFixture::new(&Theme::light());
        let mut painter = MockPainter::new();
        paint_prepared_fixture((&widget, BOUNDS, &fixture), &mut painter);
        // Preparation and the empty row loop have their own save/clip markers;
        // compare every visible panel op, including order and exact arguments.
        let actual: Vec<_> = painter
            .calls
            .iter()
            .filter(|op| !matches!(op, PaintCall::Other))
            .map(|op| format!("{op:?}"))
            .collect();
        let expected: Vec<_> = shared_surface_ops(border.resolve(&Theme::light()), shadow())
            .iter()
            .filter(|op| !matches!(op, PaintCall::Other))
            .map(|op| format!("{op:?}"))
            .collect();
        assert_eq!(
            actual.len(),
            3,
            "one shadow, one fill, one border; no invented wash"
        );
        assert!(actual[0].starts_with("DrawShadow"));
        assert!(actual[1].starts_with("FillRrect"));
        assert!(actual[2].starts_with("StrokeRrect"));
        assert_eq!(
            actual, expected,
            "the Menu's resolved fields must reach the existing surface door"
        );
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Stock,
    StockRows,
    Square,
    Rounded,
    TransparentFill,
    NoBorder,
    NoShadow,
    DashedBorder,
    DottedBorder,
    ThickBorder,
    ZeroWidth,
    NegativeWidth,
    NaNWidth,
    InfiniteWidth,
    NegInfiniteWidth,
    AlphaZero,
    InvalidShadow,
}
const CASES: [Case; 17] = [
    Case::Stock,
    Case::StockRows,
    Case::Square,
    Case::Rounded,
    Case::TransparentFill,
    Case::NoBorder,
    Case::NoShadow,
    Case::DashedBorder,
    Case::DottedBorder,
    Case::ThickBorder,
    Case::ZeroWidth,
    Case::NegativeWidth,
    Case::NaNWidth,
    Case::InfiniteWidth,
    Case::NegInfiniteWidth,
    Case::AlphaZero,
    Case::InvalidShadow,
];
fn build(case: Case) -> Menu {
    let rows = if case == Case::StockRows {
        vec![MenuItem::item("Checked", None, "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w411_menu_surface_frames.rs:119", openapp_signals::Event::new()).checked(Signal::new(true)),
            MenuItem::separator(), MenuItem::submenu(MenuDef::new("More", Vec::new()))]
    } else {
        Vec::new()
    };
    let widget = menu(rows);
    if matches!(case, Case::Stock | Case::StockRows) {
        return widget;
    }
    let mut border = Border::solid(2.0, EDGE);
    match case {
        Case::NoBorder => border = Border::NONE,
        Case::DashedBorder => border.style = BorderStyle::Dashed,
        Case::DottedBorder => border.style = BorderStyle::Dotted,
        Case::ThickBorder => border.width = 60.0,
        Case::ZeroWidth => border.width = 0.0,
        Case::NegativeWidth => border.width = -2.0,
        Case::NaNWidth => border.width = f32::NAN,
        Case::InfiniteWidth => border.width = f32::INFINITY,
        Case::NegInfiniteWidth => border.width = f32::NEG_INFINITY,
        Case::AlphaZero => border.color = EDGE.with_alpha(0).into(),
        _ => {}
    }
    let fill = if case == Case::TransparentFill {
        Paint::TRANSPARENT
    } else {
        Paint::Solid(FILL)
    };
    // The approved area recipe supports rectangular patterns and
    // explicitly refuses rounded ones; both domains are asserted below.
    let radius = if matches!(case, Case::Square | Case::DashedBorder | Case::DottedBorder) {
        0.0
    } else {
        13.0
    };
    let shadow = match case {
        Case::NoShadow => Shadow::NONE,
        Case::InvalidShadow => shadow().with_blur(f32::NAN),
        _ => shadow(),
    };
    widget
        .background(fill)
        .border(border)
        .corner_radius(radius)
        .shadow(shadow)
}
struct Frame {
    name: String,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    background: Color,
}
fn render(case: Case, dark: bool, scale: u32, direction: LayoutDirection) -> Frame {
    let theme = if dark { Theme::dark() } else { Theme::light() };
    let fixture = PaintFixture::new(&theme)
        .scale_factor(scale as f32)
        .direction(direction);
    let (width, height) = (320 * scale, 160 * scale);
    let mut surface = new_skia_surface(width, height);
    let background = theme.background;
    surface.canvas().clear(skia_safe::Color::from_argb(
        background.a(),
        background.r(),
        background.g(),
        background.b(),
    ));
    let mut painter = build_test_painter(surface);
    painter.scale(scale as f32, scale as f32);
    let widget = build(case);
    paint_prepared_fixture((&widget, BOUNDS, &fixture), &mut painter);
    let mut surface = drain_test_painter(painter).expect("raster surface");
    let mut rgba = vec![0; (width * height * 4) as usize];
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, width as usize * 4, (0, 0)));
    Frame {
        name: format!(
            "{case:?}-{}-{scale}x-{direction:?}",
            if dark { "dark" } else { "light" }
        ),
        width,
        height,
        rgba,
        background,
    }
}
fn capture_request() -> Option<(std::path::PathBuf, String)> {
    let root = std::env::var_os("OPENAPP_W411_CAPTURE_DIR")?;
    let leg =
        std::env::var("OPENAPP_W411_CAPTURE_LEG").expect("capture requires explicit G1 or G2");
    assert!(
        matches!(leg.as_str(), "G1" | "G2"),
        "capture leg must be G1 or G2"
    );
    Some((std::path::PathBuf::from(root), leg))
}
fn export(frame: &Frame, root: &std::path::Path, leg: &str) {
    let dir = root.join(leg);
    std::fs::create_dir_all(&dir).expect("capture directory");
    std::fs::write(dir.join(format!("{}.rgba", frame.name)), &frame.rgba).expect("capture bytes");
    let metadata = serde_json::json!({"name": frame.name, "width": frame.width, "height": frame.height,
        "format": "RGBA8888 Unpremul", "logical_bounds": [24, 24, 272, 104]});
    std::fs::write(
        dir.join(format!("{}.json", frame.name)),
        serde_json::to_vec_pretty(&metadata).expect("capture metadata"),
    )
    .expect("write metadata");
}

#[test]
fn menu_panel_frames_are_deterministic_and_g2_is_byte_identical_to_g1() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::test_font::install_test_font();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let _ = openapp_style::AccessibilityPreferences::signal();
        for style in [BorderStyle::Dashed, BorderStyle::Dotted] {
            let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let widget = menu(Vec::new())
                    .border(Border::solid(2.0, EDGE).with_style(style))
                    .corner_radius(13.0);
                let fixture = PaintFixture::new(&Theme::light());
                let mut painter = build_test_painter(new_skia_surface(320, 160));
                paint_prepared_fixture((&widget, BOUNDS, &fixture), &mut painter);
            }));
            let error = refused
                .expect_err("rounded patterns must explicitly refuse, never delegate natively");
            let message = error
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| error.downcast_ref::<&str>().copied())
                .unwrap_or("");
            assert!(
                message.contains("unsupported dash/dot recipe; no native delegation"),
                "wrong refusal: {message}"
            );
        }
        let request = capture_request();
        let mut frames = Vec::new();
        for dark in [false, true] {
            for scale in [1, 2] {
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    for case in CASES {
                        frames.push((
                            case,
                            dark,
                            scale,
                            direction,
                            render(case, dark, scale, direction),
                        ));
                    }
                }
            }
        }
        // Export the whole matrix before a mismatch can stop later frames.
        if let Some((root, leg)) = &request {
            for (_, _, _, _, frame) in &frames {
                export(frame, root, leg);
            }
        }
        assert_eq!(
            frames.len(),
            136,
            "all panel cases and stock row content must render"
        );
        let mut errors = Vec::new();
        for (case, dark, scale, direction, frame) in &frames {
            let background = [
                frame.background.r(),
                frame.background.g(),
                frame.background.b(),
                frame.background.a(),
            ];
            assert!(
                frame.rgba.chunks_exact(4).any(|px| px != background),
                "{}: empty fixture",
                frame.name
            );
            let repeat = render(*case, *dark, *scale, *direction);
            assert_eq!(
                frame.rgba, repeat.rgba,
                "{}: repeated fixture must be byte-identical",
                frame.name
            );
            if let Some((root, leg)) = &request {
                if leg == "G2" {
                    let baseline = root.join("G1").join(format!("{}.rgba", frame.name));
                    match std::fs::read(&baseline) {
                        Ok(before) if before == frame.rgba => {}
                        Ok(before) => errors.push(format!(
                            "{}: G1/G2 bytes differ ({} / {} bytes)",
                            frame.name,
                            before.len(),
                            frame.rgba.len()
                        )),
                        Err(error) => errors.push(format!(
                            "{}: missing/unreadable G1: {error}",
                            baseline.display()
                        )),
                    }
                }
            }
        }
        assert!(
            errors.is_empty(),
            "panel route must preserve exact bytes:\n{}",
            errors.join("\n")
        );
    });
}
