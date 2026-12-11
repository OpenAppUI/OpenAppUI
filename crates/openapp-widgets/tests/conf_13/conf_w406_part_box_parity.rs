//! Old/new-compatible laws for the five box fields of the two public part kinds.
//! Expected values are literal declarations, never another resolver's output.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Insets, Point};
use openapp_paint::{Color, Paint, Shadow};
use openapp_signals::{MaybeSignal, ReadObserver, Signal};
use openapp_style::{
    Border, BorderStyle, ColorRole, ShadowStyle, SpacingInsets, SpacingStep, Theme, ThemeColor,
};
use openapp_widget::{InkSurfaceStyle, SurfaceStyle};

const FALLBACK_RADIUS: u32 = 0x7fc0_1234;
#[derive(Debug, PartialEq)]
struct Resolved {
    fill: Color,
    border: Border,
    radius: u32,
    shadow: Shadow,
    padding: Insets,
}
fn fallback_border() -> Border {
    Border::new(2.5, BorderStyle::Dashed, ColorRole::Error)
}
fn fallback_shadow() -> ShadowStyle {
    ShadowStyle::new(Point::new(1.0, 2.0), 3.0, 4.0, ColorRole::Error)
}
fn solid(paint: Paint) -> Color {
    let Paint::Solid(color) = paint else {
        panic!("these explicit role declarations must resolve to solid ink")
    };
    color
}
macro_rules! resolved {
    ($part:expr, $theme:expr) => {{
        let part = $part;
        let theme = $theme;
        Resolved {
            fill: solid(part.resolve_background(ThemeColor::Role(ColorRole::Error), theme)),
            border: part.resolve_border(fallback_border()),
            radius: part
                .resolve_corner_radius(f32::from_bits(FALLBACK_RADIUS), &theme.radius)
                .to_bits(),
            shadow: part.resolve_shadow(fallback_shadow(), theme),
            padding: part.resolve_padding(Insets::uniform(7.0), &theme.spacing),
        }
    }};
}
macro_rules! read_field {
    ($part:expr, $theme:expr, $field:expr) => {{
        let part = $part;
        let theme = $theme;
        match $field {
            0 => {
                let _ = part.resolve_background(ThemeColor::Role(ColorRole::Error), theme);
            }
            1 => {
                let _ = part.resolve_border(fallback_border());
            }
            2 => {
                let _ = part.resolve_corner_radius(f32::from_bits(FALLBACK_RADIUS), &theme.radius);
            }
            3 => {
                let _ = part.resolve_shadow(fallback_shadow(), theme);
            }
            4 => {
                let _ = part.resolve_padding(Insets::uniform(7.0), &theme.spacing);
            }
            _ => unreachable!("five declared box fields"),
        }
    }};
}
fn check(surface: &SurfaceStyle, ink: &InkSurfaceStyle, theme: &Theme, expected: &Resolved) {
    assert_eq!(
        &resolved!(surface, theme),
        expected,
        "surface independent expectation"
    );
    assert_eq!(
        &resolved!(ink, theme),
        expected,
        "ink-surface independent expectation"
    );
}
fn themes() -> [Theme; 2] {
    let mut first = Theme::light();
    let mut second = Theme::dark();
    first.surface = Color::rgb(11, 22, 33);
    second.surface = Color::rgb(44, 55, 66);
    first.primary = Color::rgb(77, 88, 99);
    second.primary = Color::rgb(111, 122, 133);
    first.error = Color::rgb(144, 155, 166);
    second.error = Color::rgb(177, 188, 199);
    second.spacing.sm *= 1.5;
    second.spacing.md *= 1.5;
    second.spacing.lg *= 1.5;
    [first, second]
}
fn mixed_padding() -> SpacingInsets {
    SpacingInsets::new(
        3.0,
        SpacingStep::Md,
        SpacingStep::Sm.half(),
        SpacingStep::Lg.double(),
    )
}
fn expected(theme: &Theme, changed: u8) -> Resolved {
    Resolved {
        fill: if changed & 1 != 0 {
            theme.primary
        } else {
            theme.surface
        },
        border: if changed & 2 != 0 {
            Border::new(9.0, BorderStyle::Dashed, ColorRole::Primary)
        } else {
            Border::new(3.0, BorderStyle::Dotted, ColorRole::Surface)
        },
        radius: (if changed & 4 != 0 { 13.5_f32 } else { 6.5_f32 }).to_bits(),
        shadow: if changed & 8 != 0 {
            Shadow::new(Point::new(5.0, 6.0), 7.0, theme.error).with_spread(8.0)
        } else {
            Shadow::new(Point::new(2.0, 3.0), 4.0, theme.primary).with_spread(5.0)
        },
        padding: if changed & 16 != 0 {
            Insets {
                top: 3.0,
                right: theme.spacing.md,
                bottom: theme.spacing.sm * 0.5,
                left: theme.spacing.lg * 2.0,
            }
        } else {
            Insets {
                top: 1.0,
                right: 2.0,
                bottom: 3.0,
                left: 4.0,
            }
        },
    }
}
#[test]
fn all_five_unset_fallbacks_and_static_overrides_preserve_identity_and_ink() {
    on_main(|| {
        for theme in themes() {
            check(
                &SurfaceStyle::new(),
                &InkSurfaceStyle::new(),
                &theme,
                &Resolved {
                    fill: theme.error,
                    border: fallback_border(),
                    radius: FALLBACK_RADIUS,
                    shadow: Shadow::new(Point::new(1.0, 2.0), 3.0, theme.error).with_spread(4.0),
                    padding: Insets::uniform(7.0),
                },
            );
            let surface = SurfaceStyle::new()
                .background(ColorRole::Primary)
                .border(Border::new(9.0, BorderStyle::Dashed, ColorRole::Primary))
                .corner_radius(13.5)
                .shadow(ShadowStyle::new(
                    Point::new(5.0, 6.0),
                    7.0,
                    8.0,
                    ColorRole::Error,
                ))
                .padding(mixed_padding());
            let ink = InkSurfaceStyle::new()
                .color(ColorRole::Surface)
                .font_size(19.0)
                .background(ColorRole::Primary)
                .border(Border::new(9.0, BorderStyle::Dashed, ColorRole::Primary))
                .corner_radius(13.5)
                .shadow(ShadowStyle::new(
                    Point::new(5.0, 6.0),
                    7.0,
                    8.0,
                    ColorRole::Error,
                ))
                .padding(mixed_padding());
            check(&surface, &ink, &theme, &expected(&theme, 31));
            assert_eq!(ink.resolve_color(ColorRole::Error, &theme), theme.surface);
            assert_eq!(ink.resolve_font_size(99.0, &theme.type_scale), 19.0);
        }
    });
}
struct Sources {
    fill: Signal<ThemeColor>,
    border: Signal<Border>,
    radius: Signal<f32>,
    shadow: Signal<ShadowStyle>,
    padding: Signal<SpacingInsets>,
}
impl Sources {
    fn new() -> Self {
        Self {
            fill: Signal::new(ColorRole::Surface.into()),
            border: Signal::new(Border::new(3.0, BorderStyle::Dotted, ColorRole::Surface)),
            radius: Signal::new(6.5),
            shadow: Signal::new(ShadowStyle::new(
                Point::new(2.0, 3.0),
                4.0,
                5.0,
                ColorRole::Primary,
            )),
            padding: Signal::new(SpacingInsets::new(1.0, 2.0, 3.0, 4.0)),
        }
    }
    fn write_one(&self, field: usize) {
        match field {
            0 => self.fill.set(ColorRole::Primary.into()),
            1 => self
                .border
                .set(Border::new(9.0, BorderStyle::Dashed, ColorRole::Primary)),
            2 => self.radius.set(13.5),
            3 => self.shadow.set(ShadowStyle::new(
                Point::new(5.0, 6.0),
                7.0,
                8.0,
                ColorRole::Error,
            )),
            4 => self.padding.set(mixed_padding()),
            _ => unreachable!("five sources"),
        }
    }
}
fn input<T: Clone + 'static>(source: &Signal<T>, derived: bool) -> MaybeSignal<T> {
    let source = source.clone();
    if derived {
        MaybeSignal::computed(move || source.get())
    } else {
        source.into()
    }
}
fn reactive_law(derived: bool) {
    let sources = Sources::new();
    let surface = SurfaceStyle::new()
        .background(input(&sources.fill, derived))
        .border(input(&sources.border, derived))
        .corner_radius(input(&sources.radius, derived))
        .shadow(input(&sources.shadow, derived))
        .padding(input(&sources.padding, derived));
    let ink = InkSurfaceStyle::new()
        .background(input(&sources.fill, derived))
        .border(input(&sources.border, derived))
        .corner_radius(input(&sources.radius, derived))
        .shadow(input(&sources.shadow, derived))
        .padding(input(&sources.padding, derived));
    let surface_clone = surface.clone();
    let ink_clone = ink.clone();
    drop(surface);
    drop(ink);
    let [first, second] = themes();
    check(&surface_clone, &ink_clone, &first, &expected(&first, 0));
    let observers: [[ReadObserver; 5]; 2] =
        std::array::from_fn(|_| std::array::from_fn(|_| ReadObserver::new()));
    let mut changed = 0_u8;
    for field in 0..5 {
        for (kind, group) in observers.iter().enumerate() {
            for (index, observer) in group.iter().enumerate() {
                let revision = observer.revision();
                observer.track(|| {
                    if kind == 0 {
                        read_field!(&surface_clone, &first, index)
                    } else {
                        read_field!(&ink_clone, &first, index)
                    }
                });
                observer.acknowledge(revision);
                assert!(!observer.is_dirty());
            }
        }
        sources.write_one(field);
        changed |= 1 << field;
        for (kind, group) in observers.iter().enumerate() {
            for (index, observer) in group.iter().enumerate() {
                assert_eq!(observer.is_dirty(), index == field,
                    "derived={derived} kind={kind}: writing field {field} must invalidate only its actual reader {index}");
            }
        }
        check(
            &surface_clone,
            &ink_clone,
            &first,
            &expected(&first, changed),
        );
    }
    // No source writes: role inks and step insets must meet the reading theme.
    check(
        &surface_clone,
        &ink_clone,
        &second,
        &expected(&second, changed),
    );
}
#[test]
fn all_five_signal_fields_remain_live_and_subscribe_only_their_own_reader() {
    on_main(|| reactive_law(false));
}
#[test]
fn all_five_derived_fields_remain_live_and_follow_the_reading_theme_and_spacing() {
    on_main(|| reactive_law(true));
}
