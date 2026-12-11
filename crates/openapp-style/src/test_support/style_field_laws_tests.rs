//! Independent fixed expectations for the style-field laws. Private unit tests
//! deliberately use sentinel colors and never derive expectations from the schema.
use crate::style_props::Read;
use crate::*;
use openapp_geo::{Insets, MemoEq, Point};
use openapp_paint::{Color, Image, ImagePaint, Paint};
use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use std::{cell::Cell, rc::Rc, time::Duration};

fn ink(r: u8) -> ThemeColor {
    Color::rgb(r, r + 1, r + 2).into()
}
fn parent() -> ComputedStyle {
    ComputedStyle {
        color: ink(10),
        background: Color::rgb(40, 41, 42).into(),
        font_family: "w404 parent".into(),
        font_size: 23.0,
        type_scale: TypeScale {
            caption: 11.0,
            small: 13.0,
            body: 17.0,
            title: 29.0,
            heading: 71.0,
        },
        spacing: SpacingScale {
            xs: 3.0,
            sm: 5.0,
            md: 11.0,
            lg: 19.0,
            xl: 31.0,
        },
        radius: crate::RadiusScale::baseline().with_sm(1.5),
        // w3-24: the row density, a fourth theme companion.
        density: crate::Density { row: 1.7 },
        // w3-25 (merged with sniff): the motion scale, a third theme companion.
        motion: MotionScale {
            quick: Duration::from_millis(151),
            standard: Duration::from_millis(202),
            emphasized: Duration::from_millis(253),
            slow: Duration::from_millis(304),
            easing: MotionEasing::Linear,
        },
        // api-tuning-consts: the dwell scale, a fifth theme companion.
        dwell: DwellScale {
            submenu_grace: Duration::from_millis(307),
        },
        font_weight: FontWeight::Regular,
        font_style: FontStyle::Normal,
        text_align: TextAlign::Start,
        line_height: 1.7,
        line_height_declared: false,
        letter_spacing: 0.25,
        word_spacing: 0.5,
        text_decoration: TextDecoration::Underline,
        text_transform: TextTransform::Lowercase,
        text_kind: openapp_paint::TextKind::Label,
        padding: Insets::uniform(5.0),
        border: Border {
            color: ink(50),
            width: 2.0,
            style: BorderStyle::Solid,
        },
        corner_radius: 4.0,
        shadow: ShadowStyle {
            color: ink(60),
            offset: Point::new(1.0, 2.0),
            blur: 3.0,
            spread: 4.0,
        },
        outline: Outline {
            color: ink(70),
            width: 2.0,
            offset: 1.0,
        },
        wash: ink(80),
        opacity: 0.75,
        backdrop_material: BackdropMaterial::new(
            2.,
            1.,
            Color::rgba(1, 2, 3, 4),
            Color::rgb(5, 6, 7),
        ),
        composition_isolation: CompositionIsolation::Isolate,
    }
}
fn declared_parent() -> Style {
    let p = parent();
    Style {
        color: Some(p.color),
        background: Some(p.background),
        font_family: Some(p.font_family),
        font_size: Some(FontSize::Px(p.font_size)),
        font_weight: Some(p.font_weight),
        font_style: Some(p.font_style),
        text_align: Some(p.text_align),
        line_height: Some(p.line_height),
        letter_spacing: Some(p.letter_spacing),
        word_spacing: Some(p.word_spacing),
        text_decoration: Some(p.text_decoration),
        text_transform: Some(p.text_transform),
        text_kind: Some(p.text_kind),
        padding: Some(p.padding.into()),
        border: Some(p.border),
        corner_radius: Some(p.corner_radius.into()),
        shadow: Some(p.shadow),
        outline: Some(p.outline),
        wash: Some(p.wash),
        opacity: Some(p.opacity),
        backdrop_material: Some(p.backdrop_material),
        composition_isolation: Some(p.composition_isolation),
    }
}
fn reset_box(out: &mut ComputedStyle) {
    out.background = Background::TRANSPARENT;
    out.padding = Insets::ZERO;
    out.border = Border::NONE;
    out.corner_radius = 0.0;
    out.shadow = ShadowStyle::NONE;
    out.outline = Outline::NONE;
    out.wash = ThemeColor::TRANSPARENT;
    out.opacity = 1.0;
    out.backdrop_material = BackdropMaterial::NONE;
    out.composition_isolation = CompositionIsolation::Auto;
}
fn assert_fields(actual: &ComputedStyle, expected: &ComputedStyle, context: &str) {
    // Independent full observation: do not trust ComputedStyle::eq while
    // testing the generated equality projection itself.
    macro_rules! compare { ($($field:ident),+ $(,)?) => { $(assert_eq!(actual.$field, expected.$field,
        "{context}: {}", stringify!($field));)+ }; }
    compare!(
        color,
        background,
        font_family,
        font_size,
        font_weight,
        font_style,
        text_align,
        line_height,
        letter_spacing,
        word_spacing,
        text_decoration,
        text_transform,
        text_kind,
        padding,
        border,
        corner_radius,
        shadow,
        outline,
        wash,
        opacity,
        backdrop_material,
        composition_isolation,
        type_scale,
        spacing,
        motion,
        dwell,
        line_height_declared
    );
}
fn assert_style_fields(actual: &Style, expected: &Style) {
    macro_rules! compare { ($($field:ident),+ $(,)?) => { $(assert_eq!(actual.$field, expected.$field,
        "style projection: {}", stringify!($field));)+ }; }
    compare!(
        color,
        background,
        font_family,
        font_size,
        font_weight,
        font_style,
        text_align,
        line_height,
        letter_spacing,
        word_spacing,
        text_decoration,
        text_transform,
        text_kind,
        padding,
        border,
        corner_radius,
        shadow,
        outline,
        wash,
        opacity,
        backdrop_material,
        composition_isolation
    );
}
macro_rules! fixed_fields {
    ($case:ident) => {
        // name, declared value, independently expected resolved value,
        // inherited?, layout-affecting?, widget-painted?
        $case!(color, ink(12), ink(12), true, false, true);
        $case!(
            background,
            Background::from(Color::rgb(44, 45, 46)),
            Background::from(Color::rgb(44, 45, 46)),
            false,
            false,
            true
        );
        $case!(
            font_family,
            "w404 override".to_owned(),
            "w404 override".to_owned(),
            true,
            true,
            true
        );
        $case!(
            font_size,
            FontSize::Step(TypeStep::Heading),
            71.0,
            true,
            true,
            true
        );
        $case!(
            font_weight,
            FontWeight::Bold,
            FontWeight::Bold,
            true,
            true,
            true
        );
        $case!(
            font_style,
            FontStyle::Italic,
            FontStyle::Italic,
            true,
            true,
            true
        );
        $case!(text_align, TextAlign::End, TextAlign::End, true, true, true);
        $case!(line_height, 2.3, 2.3, true, true, true);
        $case!(letter_spacing, 1.25, 1.25, true, true, true);
        $case!(word_spacing, 2.5, 2.5, true, true, true);
        $case!(
            text_decoration,
            TextDecoration::Strikethrough,
            TextDecoration::Strikethrough,
            true,
            false,
            true
        );
        $case!(
            text_transform,
            TextTransform::Uppercase,
            TextTransform::Uppercase,
            true,
            true,
            true
        );
        $case!(
            text_kind,
            openapp_paint::TextKind::Content,
            openapp_paint::TextKind::Content,
            true,
            true,
            true
        );
        $case!(
            padding,
            SpacingInsets::uniform(SpacingStep::Lg),
            Insets::uniform(19.0),
            false,
            true,
            true
        );
        $case!(
            border,
            Border {
                color: ink(52),
                width: 3.0,
                style: BorderStyle::Dashed
            },
            Border {
                color: ink(52),
                width: 3.0,
                style: BorderStyle::Dashed
            },
            false,
            true,
            true
        );
        $case!(
            corner_radius,
            crate::Radius::Px(7.0),
            7.0,
            false,
            false,
            true
        );
        $case!(
            shadow,
            ShadowStyle {
                color: ink(62),
                offset: Point::new(3.0, 4.0),
                blur: 5.0,
                spread: 6.0
            },
            ShadowStyle {
                color: ink(62),
                offset: Point::new(3.0, 4.0),
                blur: 5.0,
                spread: 6.0
            },
            false,
            false,
            true
        );
        $case!(
            outline,
            Outline {
                color: ink(72),
                width: 3.0,
                offset: 2.0
            },
            Outline {
                color: ink(72),
                width: 3.0,
                offset: 2.0
            },
            false,
            false,
            true
        );
        $case!(wash, ink(82), ink(82), false, false, true);
        $case!(opacity, 0.5, 0.5, false, false, false);
        $case!(
            backdrop_material,
            BackdropMaterial::new(4., 0.5, Color::rgb(1, 2, 3), Color::rgb(4, 5, 6)),
            BackdropMaterial::new(4., 0.5, Color::rgb(1, 2, 3), Color::rgb(4, 5, 6)),
            false,
            false,
            false
        );
        $case!(
            composition_isolation,
            CompositionIsolation::Auto,
            CompositionIsolation::Auto,
            false,
            false,
            false
        );
    };
}

#[test]
fn all_twenty_two_fields_follow_fixed_projection_and_cascade_laws() {
    openapp_test_worker::on_main(|| {
        let mut cases = 0;
        macro_rules! case {
            ($field:ident, $decl:expr, $resolved:expr, $inherited:expr, $layout:expr, $painted:expr) => {{
                cases += 1;
                let p = parent();
                let local = Style {
                    $field: Some($decl),
                    ..Style::default()
                };
                let props = StyleProps::from(local.clone());
                assert!(!props.is_empty());
                assert_style_fields(&props.get(), &local);
                assert_style_fields(&props.peek(), &local);
                assert_eq!(props.declares_inherited(), $inherited, stringify!($field));
                assert_eq!(
                    props.declares_layout_affecting(),
                    $layout,
                    stringify!($field)
                );
                assert_eq!(props.declares_painted_style(), $painted, stringify!($field));
                assert!(props.cursor.is_none());
                assert_eq!(
                    props.inherited(false).$field,
                    if $inherited {
                        local.$field.clone()
                    } else {
                        None
                    }
                );
                let mut overlaid = StyleProps::from(declared_parent());
                overlaid.overlay(StyleProps::from(local.clone()));
                let mut expected_props = declared_parent();
                expected_props.$field = local.$field.clone();
                assert_style_fields(&overlaid.peek(), &expected_props);
                overlaid.overlay(StyleProps::default());
                assert_style_fields(&overlaid.peek(), &expected_props);
                let mut expected = p.clone();
                reset_box(&mut expected);
                expected.$field = $resolved;
                if stringify!($field) == "line_height" {
                    expected.line_height_declared = true;
                }
                assert_fields(&cascade(&p, &local), &expected, stringify!($field));
                let mut inherited_expected = p.clone();
                if $inherited {
                    inherited_expected.$field = $resolved;
                    if stringify!($field) == "line_height" {
                        inherited_expected.line_height_declared = true;
                    }
                }
                assert_fields(
                    &cascade_inherited(&p, &local),
                    &inherited_expected,
                    stringify!($field),
                );
                let mut overlay_expected = p.clone();
                overlay_expected.$field = $resolved;
                if stringify!($field) == "line_height" {
                    overlay_expected.line_height_declared = true;
                }
                let overlay = apply_pseudo_states(
                    &p,
                    Some(&local),
                    None,
                    None,
                    None,
                    None,
                    PseudoStates {
                        hover: true,
                        ..Default::default()
                    },
                );
                assert_fields(&overlay, &overlay_expected, stringify!($field));
                // One changed field must remain visible to both equality policies.
                assert_ne!(Style::default(), local);
                assert!(!Style::default().memo_eq(&local));
                let mut changed = p.clone();
                changed.$field = $resolved;
                assert_ne!(
                    p,
                    changed,
                    "computed equality includes {}",
                    stringify!($field)
                );
            }};
        }
        fixed_fields!(case);
        assert_eq!(
            cases, 22,
            "the independent contract is not an empty or partial roster"
        );
    });
}

#[test]
fn every_reactive_field_obeys_paint_layout_peek_and_inherited_read_modes() {
    openapp_test_worker::on_main(|| {
        let mut cases = 0;
        macro_rules! case { ($field:ident, $decl:expr, $resolved:expr, $inherited:expr, $layout:expr, $painted:expr) => {{
            cases += 1;
            // Modes: full Paint, full Layout, Peek, inherited Paint, inherited Layout.
            for (mode, tracked) in [(0, true), (1, $layout), (2, false), (3, $inherited), (4, $inherited && $layout)] {
                let source = Signal::new(declared_parent().$field.unwrap());
                let mut props = StyleProps::default(); props.$field = Some(source.clone().into());
                let count = Rc::new(Cell::new(0)); let observed = count.clone();
                let handle = guarded_effect(move || {
                    observed.set(observed.get() + 1);
                    // PEEK-IN-SCOPE-OK: mode 2 is the negative control proving peek creates no subscription.
                    let _ = match mode { 0 => props.get(), 1 => props.read(Read::Layout), 2 => props.peek(),
                        3 => props.inherited(false), _ => props.inherited(true) };
                });
                SignalRuntime::flush(); let before = count.get(); assert!(before > 0);
                source.set($decl); SignalRuntime::flush();
                assert_eq!(count.get(), before + usize::from(tracked), "{} mode {mode}", stringify!($field));
                drop(handle);
            }
        }}; }
        fixed_fields!(case);
        assert_eq!(cases, 22);
    });
}

#[test]
fn cursor_is_declaration_only_and_never_subscribed_by_style_projections() {
    openapp_test_worker::on_main(|| {
        let cursor = Signal::new(CursorIcon::Pointer);
        let mut props = StyleProps {
            cursor: Some(cursor.clone().into()),
            ..Default::default()
        };
        assert!(!props.is_empty());
        assert!(!props.declares_inherited());
        assert!(!props.declares_layout_affecting());
        assert!(!props.declares_painted_style());
        assert_eq!(props.get(), Style::default());
        assert_eq!(props.peek(), Style::default());
        props.overlay(StyleProps::default());
        assert_eq!(props.cursor.as_ref().unwrap().peek(), CursorIcon::Pointer);
        props.overlay(StyleProps {
            cursor: Some(CursorIcon::Crosshair.into()),
            ..Default::default()
        });
        assert_eq!(props.cursor.as_ref().unwrap().peek(), CursorIcon::Crosshair);
        let observed = Rc::new(Cell::new(0));
        let count = observed.clone();
        let read = StyleProps {
            cursor: Some(cursor.clone().into()),
            ..Default::default()
        };
        let handle = guarded_effect(move || {
            count.set(count.get() + 1);
            let _ = read.get();
            // PEEK-IN-SCOPE-OK: this test proves cursor stays absent from every style read projection, including peek.
            let _ = read.peek();
            let _ = read.read(Read::Layout);
            let _ = read.inherited(false);
            let _ = read.inherited(true);
        });
        SignalRuntime::flush();
        let before = observed.get();
        assert!(before > 0);
        cursor.set(CursorIcon::Crosshair);
        SignalRuntime::flush();
        assert_eq!(observed.get(), before);
        drop(handle);
    });
}

#[test]
fn computed_companions_are_preserved_and_participate_in_equality() {
    let p = parent();
    for changed in [
        {
            let mut v = p.clone();
            v.type_scale.heading = 72.0;
            v
        },
        {
            let mut v = p.clone();
            v.spacing.xl = 32.0;
            v
        },
        {
            let mut v = p.clone();
            v.motion.quick = Duration::from_millis(152);
            v
        },
        {
            let mut v = p.clone();
            v.line_height_declared = true;
            v
        },
    ] {
        assert_ne!(p, changed);
    }
    let empty = Style::default();
    let mut reset = p.clone();
    reset_box(&mut reset);
    assert_fields(&cascade(&p, &empty), &reset, "empty cascade");
    assert_fields(
        &cascade_inherited(&p, &empty),
        &p,
        "empty inherited cascade",
    );
    assert_fields(
        &apply_pseudo_states(
            &p,
            Some(&empty),
            None,
            None,
            None,
            None,
            PseudoStates {
                hover: true,
                ..Default::default()
            },
        ),
        &p,
        "empty overlay",
    );
    for inherited_flag in [false, true] {
        for value in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1.2] {
            let mut p = p.clone();
            p.line_height_declared = inherited_flag;
            let local = Style {
                line_height: Some(value),
                ..Default::default()
            };
            let expected = inherited_flag || (value.is_finite() && value > 0.0);
            assert_eq!(cascade(&p, &local).line_height_declared, expected);
            assert_eq!(cascade_inherited(&p, &local).line_height_declared, expected);
            assert_eq!(
                apply_pseudo_states(
                    &p,
                    Some(&local),
                    None,
                    None,
                    None,
                    None,
                    PseudoStates {
                        hover: true,
                        ..Default::default()
                    }
                )
                .line_height_declared,
                expected
            );
        }
    }
}

#[test]
fn equality_policies_keep_nan_and_image_exceptions_distinct() {
    let style = Style {
        corner_radius: Some(f32::NAN.into()),
        ..Default::default()
    };
    assert_ne!(
        style,
        style.clone(),
        "ordinary PartialEq is not replaced by MemoEq"
    );
    assert!(style.memo_eq(&style.clone()));
    let mut changed = style.clone();
    changed.opacity = Some(0.5);
    assert!(!style.memo_eq(&changed));
    let mut computed = parent();
    computed.corner_radius = f32::NAN;
    assert_eq!(
        computed,
        computed.clone(),
        "computed equality remains NaN-reflexive"
    );
    let mut changed = computed.clone();
    changed.opacity = 0.5;
    assert_ne!(computed, changed);
    let image = Background::Paint(Paint::Image(ImagePaint::new(Image::new_empty())));
    let style = Style {
        background: Some(image.clone()),
        ..Default::default()
    };
    // The existing integration test already covers ordinary Style image !=.
    // This adds the two memoized/geometry projection policies it does not pin.
    assert!(!style.memo_eq(&style.clone()));
    let mut computed = parent();
    computed.background = image;
    assert_ne!(computed, computed.clone());
}

#[test]
fn invalid_read_filtering_does_not_erase_declaration_presence_or_other_scalars() {
    openapp_test_worker::on_main(|| {
        let props = StyleProps {
            font_size: Some(FontSize::Px(f32::NAN).into()),
            letter_spacing: Some(f32::INFINITY.into()),
            word_spacing: Some(f32::NEG_INFINITY.into()),
            line_height: Some(f32::NAN.into()),
            corner_radius: Some(crate::Radius::Px(f32::NAN).into()),
            ..Default::default()
        };
        assert!(!props.is_empty());
        assert!(props.declares_layout_affecting());
        assert!(props.declares_inherited());
        assert!(props.declares_painted_style());
        for style in [
            props.get(),
            props.peek(),
            props.read(Read::Layout),
            props.inherited(false),
            props.inherited(true),
        ] {
            assert_eq!(style.font_size, None);
            assert_eq!(style.letter_spacing, None);
            assert_eq!(style.word_spacing, None);
            assert!(
                style.line_height.unwrap().is_nan(),
                "line-height validity belongs to cascade finitize"
            );
        }
        assert!(
            matches!(props.get().corner_radius.unwrap(), crate::Radius::Px(v) if v.is_nan()),
            "read filtering is field-specific"
        );
    });
}

#[test]
fn composition_fields_follow_slot_precedence_and_explicit_reset() {
    openapp_test_worker::on_main(|| {
        let material =
            BackdropMaterial::new(4., 1., Color::rgba(5, 6, 7, 8), Color::rgb(10, 20, 30));
        let slots = StyleSlots {
            base: Some(
                StyleProps::default()
                    .with_backdrop_material(material)
                    .with_composition_isolation(CompositionIsolation::Isolate),
            ),
            hover: Some(
                StyleProps::default()
                    .with_backdrop_material(BackdropMaterial::NONE)
                    .with_composition_isolation(CompositionIsolation::Auto),
            ),
            ..Default::default()
        };
        let parent = ComputedStyle::root_default();
        let normal = resolve_style_slots(
            &parent,
            &slots,
            &StyleSlots::default(),
            Default::default(),
            Default::default(),
        );
        assert_eq!(normal.backdrop_material, material);
        assert_eq!(normal.composition_isolation, CompositionIsolation::Isolate);
        let hover = resolve_style_slots(
            &parent,
            &slots,
            &StyleSlots::default(),
            Default::default(),
            PseudoStates {
                hover: true,
                ..Default::default()
            },
        );
        assert_eq!(hover.backdrop_material, BackdropMaterial::NONE);
        assert_eq!(hover.composition_isolation, CompositionIsolation::Auto);
        let child = cascade(&normal, &Style::default());
        assert_eq!(child.backdrop_material, BackdropMaterial::NONE);
        assert_eq!(child.composition_isolation, CompositionIsolation::Auto);
        assert_eq!(normal.opacity, 1.); // resolver still leaves opacity to the existing runtime group bracket
    });
}
