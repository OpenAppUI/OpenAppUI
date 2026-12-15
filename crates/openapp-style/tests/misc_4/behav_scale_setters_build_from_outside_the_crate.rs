//! **The `#[non_exhaustive]` theme scales are buildable from OUTSIDE
//! `openapp-style` through their `with_<field>` setters.**
//!
//! `ChartPalette`, `ElevationScale`, `Density` and `LineScale` are
//! `#[non_exhaustive]` (the `theme_scale!` macro adds it), so an app cannot
//! write a struct literal: it starts from a stock value (`light()` /
//! `baseline()` / `regular()`) and chains one setter per field. That chain is
//! the ONLY door an app has, so each witness below builds the value the way an
//! app would, from this external test crate, and reads every field back. Each
//! value set differs from the stock value it replaces (asserted first), so a
//! setter that drops its argument fails here instead of passing vacuously.
//! The value is then resolved through `ThemeSpec` and read through the
//! framework's own reader (`ChartPalette::categorical` / `status`,
//! `defaults::row_pitch`, `defaults::rule`), so the override is observable
//! where a widget reads it, not only on the field.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Shadow};
use openapp_style::defaults;
use openapp_style::{ChartPalette, ChartStatus, Density, ElevationScale, LineScale, ThemeSpec};

/// A probe colour no stock palette uses (blue channel offset per slot).
fn probe(i: u8) -> Color {
    Color::rgb(3, 5, 100 + i)
}

#[test]
fn chart_palette_setters_build_every_field_from_outside_the_crate() {
    let stock = ChartPalette::light();
    let built = ChartPalette::light()
        .with_categorical_1(probe(0))
        .with_categorical_2(probe(1))
        .with_categorical_3(probe(2))
        .with_categorical_4(probe(3))
        .with_categorical_5(probe(4))
        .with_categorical_6(probe(5))
        .with_categorical_7(probe(6))
        .with_categorical_8(probe(7))
        .with_sequential_1(probe(8))
        .with_sequential_2(probe(9))
        .with_sequential_3(probe(10))
        .with_sequential_4(probe(11))
        .with_sequential_5(probe(12))
        .with_sequential_6(probe(13))
        .with_sequential_7(probe(14))
        .with_diverging_negative(probe(15))
        .with_diverging_midpoint(probe(16))
        .with_diverging_positive(probe(17))
        .with_other(probe(18))
        .with_status_success(probe(19))
        .with_status_warning(probe(20))
        .with_status_serious(probe(21))
        .with_status_error(probe(22))
        .with_texture_spacing(11.0)
        .with_texture_width(2.25)
        .with_texture_shade(0.6);

    let colours = [
        ("categorical_1", stock.categorical_1, built.categorical_1),
        ("categorical_2", stock.categorical_2, built.categorical_2),
        ("categorical_3", stock.categorical_3, built.categorical_3),
        ("categorical_4", stock.categorical_4, built.categorical_4),
        ("categorical_5", stock.categorical_5, built.categorical_5),
        ("categorical_6", stock.categorical_6, built.categorical_6),
        ("categorical_7", stock.categorical_7, built.categorical_7),
        ("categorical_8", stock.categorical_8, built.categorical_8),
        ("sequential_1", stock.sequential_1, built.sequential_1),
        ("sequential_2", stock.sequential_2, built.sequential_2),
        ("sequential_3", stock.sequential_3, built.sequential_3),
        ("sequential_4", stock.sequential_4, built.sequential_4),
        ("sequential_5", stock.sequential_5, built.sequential_5),
        ("sequential_6", stock.sequential_6, built.sequential_6),
        ("sequential_7", stock.sequential_7, built.sequential_7),
        (
            "diverging_negative",
            stock.diverging_negative,
            built.diverging_negative,
        ),
        (
            "diverging_midpoint",
            stock.diverging_midpoint,
            built.diverging_midpoint,
        ),
        (
            "diverging_positive",
            stock.diverging_positive,
            built.diverging_positive,
        ),
        ("other", stock.other, built.other),
        ("status_success", stock.status_success, built.status_success),
        ("status_warning", stock.status_warning, built.status_warning),
        ("status_serious", stock.status_serious, built.status_serious),
        ("status_error", stock.status_error, built.status_error),
    ];
    for (slot, (field, before, after)) in colours.into_iter().enumerate() {
        let want = probe(slot as u8);
        assert_ne!(
            before, want,
            "{field}: the probe colour must differ from the stock value"
        );
        assert_eq!(
            after, want,
            "ChartPalette::with_{field} did not set {field}"
        );
    }
    for (field, before, after, want) in [
        (
            "texture_spacing",
            stock.texture_spacing,
            built.texture_spacing,
            11.0,
        ),
        (
            "texture_width",
            stock.texture_width,
            built.texture_width,
            2.25,
        ),
        (
            "texture_shade",
            stock.texture_shade,
            built.texture_shade,
            0.6,
        ),
    ] {
        assert_ne!(
            before, want,
            "{field}: the probe value must differ from the stock value"
        );
        assert_eq!(
            after, want,
            "ChartPalette::with_{field} did not set {field}"
        );
    }

    // The resolved theme carries the built palette, and the palette's own
    // readers (the doors a chart paints through) see every slot.
    let theme = ThemeSpec::light().with_chart(built.clone()).resolve();
    assert_eq!(
        theme.chart, built,
        "ThemeSpec::with_chart must round-trip the built palette"
    );
    assert_eq!(
        theme.chart.categorical(),
        std::array::from_fn(|i| probe(i as u8))
    );
    assert_eq!(
        theme.chart.sequential(),
        std::array::from_fn(|i| probe(8 + i as u8))
    );
    assert_eq!(theme.chart.diverging(), [probe(15), probe(16), probe(17)]);
    for (status, slot) in [
        (ChartStatus::Success, 19),
        (ChartStatus::Warning, 20),
        (ChartStatus::Serious, 21),
        (ChartStatus::Error, 22),
    ] {
        assert_eq!(
            theme.chart.status(status),
            probe(slot),
            "status({status:?}) reads its built slot"
        );
    }
}

#[test]
fn elevation_scale_setters_build_every_field_from_outside_the_crate() {
    let shadow =
        |blur: f32, shade: u8| Shadow::new(Shadow::NONE.offset, blur, Color::rgba(shade, 1, 2, 77));
    let (page, drag, floating, menu, dialog) = (
        shadow(1.5, 10),
        shadow(2.5, 20),
        shadow(3.5, 30),
        shadow(4.5, 40),
        shadow(5.5, 50),
    );
    let stock = ElevationScale::baseline();
    let built = ElevationScale::baseline()
        .with_page(page)
        .with_drag(drag)
        .with_floating(floating)
        .with_menu(menu)
        .with_dialog(dialog);
    for (field, before, after, want) in [
        ("page", stock.page, built.page, page),
        ("drag", stock.drag, built.drag, drag),
        ("floating", stock.floating, built.floating, floating),
        ("menu", stock.menu, built.menu, menu),
        ("dialog", stock.dialog, built.dialog, dialog),
    ] {
        assert_ne!(
            before, want,
            "{field}: the probe shadow must differ from the baseline"
        );
        assert_eq!(
            after, want,
            "ElevationScale::with_{field} did not set {field}"
        );
    }
    let theme = ThemeSpec::light().with_elevation(built.clone()).resolve();
    assert_eq!(
        theme.elevation, built,
        "ThemeSpec::with_elevation must round-trip the built scale"
    );
}

#[test]
fn density_setter_builds_the_row_factor_from_outside_the_crate() {
    let stock = Density::regular();
    let built = Density::regular().with_row(2.5);
    assert_ne!(
        stock.row, 2.5,
        "the probe factor must differ from the stock 1.8"
    );
    assert_eq!(built.row, 2.5, "Density::with_row did not set row");
    let theme = ThemeSpec::light().with_density(built).resolve();
    assert_eq!(
        theme.density, built,
        "ThemeSpec::with_density must round-trip the built density"
    );
    // The one row reader follows it: a 14 px row type × 2.5 = 35 px.
    assert_eq!(defaults::row_pitch(14.0, &theme.density), 35.0);
}

#[test]
fn line_scale_setters_build_every_field_from_outside_the_crate() {
    let stock = LineScale::baseline();
    let built = LineScale::baseline().with_rule(0x21).with_border(0x99);
    assert_ne!(
        stock.rule, 0x21,
        "the probe rule alpha must differ from the baseline"
    );
    assert_ne!(
        stock.border, 0x99,
        "the probe border alpha must differ from the baseline"
    );
    assert_eq!(built.rule, 0x21, "LineScale::with_rule did not set rule");
    assert_eq!(
        built.border, 0x99,
        "LineScale::with_border did not set border"
    );
    let theme = ThemeSpec::light().with_lines(built).resolve();
    assert_eq!(
        theme.lines, built,
        "ThemeSpec::with_lines must round-trip the built scale"
    );
    // The rule ink a widget paints reads the built alpha.
    assert_eq!(
        defaults::rule(&theme).to_rgba_u32() & 0xFF,
        0x21,
        "defaults::rule reads lines.rule"
    );
}
