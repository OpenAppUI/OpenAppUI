//! Before fitting can share cell measurements, the painted cell must read its
//! TypeStep from the current node theme rather than a baseline snapshot.
use openapp_geo::{
    space::{Committed, Rect},
    LayoutDirection,
};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_style::{ComputedStyle, Theme, TypeStep};
use openapp_widget::InkSurfaceStyle;
use openapp_widgets_testkit::{on_main, FixtureGeometry};
fn width(multiplier: f32) -> f32 {
    let model = SparseGridModel::new();
    model.set_cell(
        CellAddr::new(0, 0),
        CellContent::Value(CellValue::Text("WWWW".into())),
    );
    let mut sheet = openapp_widgets::sheet_view(model)
        .cell_style(InkSurfaceStyle::new().font_size(TypeStep::Small));
    let bounds = Rect::<Committed>::new(0.0, 0.0, 300.0, 160.0);
    let mut geometry = FixtureGeometry::default();
    geometry.prepare(&mut sheet, bounds);
    let mut theme = Theme::light();
    theme.type_scale.small *= multiplier;
    let theme = std::rc::Rc::new(theme);
    geometry.publish_with_theme(
        &sheet,
        bounds,
        ComputedStyle::from_theme(&theme),
        theme,
        LayoutDirection::Ltr,
        0,
    );
    openapp_signals::SignalRuntime::settle_derived();
    let paint = geometry.paint_into_mock(&sheet);
    let values: Vec<_> = paint
        .paragraph_records()
        .iter()
        .filter(|p| p.glyph_count == 4)
        .collect();
    assert_eq!(
        values.len(),
        1,
        "the seeded cell is the sole four-glyph run"
    );
    values[0].intrinsic_size.width
}
#[test]
fn cell_step_font_follows_the_current_theme_before_measurement_is_exposed() {
    on_main(|| {
        let ordinary = width(1.0);
        let scoped = width(1.5);
        assert!((scoped - ordinary * 1.5).abs() < 0.05,
            "w5-185: cell paint resolves its step against the baseline, not the current theme: {ordinary} -> {scoped}; expected {}", ordinary * 1.5);
    });
}
