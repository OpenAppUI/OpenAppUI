//! G160 model: one native bank, live bindings and explicit neutral cell intent.
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::*;
fn red() -> Color {
    Color::rgb(210, 30, 40)
}
fn blue() -> Color {
    Color::rgb(30, 60, 200)
}
fn definition(name: &str, color: Color) -> DocTableStyle {
    DocTableStyle::default()
        .with_name(name.into())
        .with_rules(vec![DocTableStyleRule::new(
            DocTableStyleRegion::Whole,
            DocCellProps::default()
                .with_fill(Some(color))
                .with_vertical_align(DocCellVerticalAlign::Bottom),
        )])
}
fn model() -> RichDocModel {
    let mut m = RichDocModel::new();
    for _ in 0..3 {
        m.push_table(4, 3);
    }
    m
}
fn props(m: &RichDocModel, index: usize, row: u32, col: u32) -> DocCellProps {
    m.block(index)
        .as_table()
        .unwrap()
        .resolved_cell_props(CellAddr::new(row, col))
        .unwrap()
}
#[test]
fn two_bound_tables_follow_one_definition_without_materializing_sparse_cells() {
    let mut m = model();
    let id = m.create_table_style(definition("Shared", red())).unwrap();
    let other = m
        .create_table_style(definition("Other", Color::rgb(40, 180, 40)))
        .unwrap();
    for index in [0, 1] {
        assert_eq!(m.bind_table_style(index, Some(&id)), Ok(true));
    }
    m.bind_table_style(2, Some(&other)).unwrap();
    for index in 0..3 {
        for row in 0..4 {
            for col in 0..3 {
                assert!(m
                    .block(index)
                    .as_table()
                    .unwrap()
                    .cell(CellAddr::new(row, col))
                    .is_none());
            }
        }
    }
    assert_eq!(props(&m, 0, 2, 1).fill, Some(red()));
    assert_eq!(props(&m, 1, 2, 1).fill, Some(red()));
    assert_eq!(
        m.update_table_style(&id, definition("Shared", blue())),
        Ok(true)
    );
    assert_eq!(props(&m, 0, 2, 1).fill, Some(blue()));
    assert_eq!(props(&m, 1, 2, 1).fill, Some(blue()));
    assert_eq!(props(&m, 2, 2, 1).fill, Some(Color::rgb(40, 180, 40)));
    let revision = m.version();
    assert_eq!(
        m.update_table_style(&id, definition("Shared", blue())),
        Ok(false)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(m.remove_table_style(&id), Err(DocStyleError::InUse));
    let foreign = model()
        .create_table_style(definition("Foreign", red()))
        .unwrap();
    assert_eq!(
        m.bind_table_style(0, Some(&foreign)),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(m.version(), revision);
}
#[test]
fn explicit_neutral_cell_intent_and_clear_use_the_existing_property_carrier() {
    let mut m = model();
    let id = m.create_table_style(definition("Live", red())).unwrap();
    m.bind_table_style(0, Some(&id)).unwrap();
    let neutral = DocCellProps::default().with_direct(
        DocCellStyleFields::default()
            .with(DocCellStyleField::Fill)
            .with(DocCellStyleField::VerticalAlign),
    );
    assert!(m.set_table_cell_props(0, CellAddr::new(1, 1), neutral));
    assert_eq!(props(&m, 0, 1, 1).fill, None);
    assert_eq!(props(&m, 0, 1, 1).vertical_align, DocCellVerticalAlign::Top);
    m.update_table_style(&id, definition("Live", blue()))
        .unwrap();
    assert_eq!(props(&m, 0, 1, 1).fill, None);
    assert_eq!(props(&m, 0, 0, 0).fill, Some(blue()));
    assert!(m.set_table_cell_props(0, CellAddr::new(1, 1), DocCellProps::default()));
    assert_eq!(props(&m, 0, 1, 1).fill, Some(blue()));
    assert_eq!(
        props(&m, 0, 1, 1).vertical_align,
        DocCellVerticalAlign::Bottom
    );
    assert!(m.set_table_cell_props(
        0,
        CellAddr::new(2, 1),
        DocCellProps::default().with_fill(Some(red()))
    ));
    assert_eq!(
        props(&m, 0, 2, 1).fill,
        Some(red()),
        "legacy nonneutral direct values retain precedence"
    );
}
#[test]
fn native_conditional_regions_follow_declared_precedence_and_original_axes() {
    let mut m = model();
    let rule = |region, color| {
        DocTableStyleRule::new(region, DocCellProps::default().with_fill(Some(color)))
    };
    let id = m
        .create_table_style(
            DocTableStyle::default()
                .with_name("Conditional".into())
                .with_rules(vec![
                    rule(DocTableStyleRegion::Whole, red()),
                    rule(DocTableStyleRegion::OddRows, blue()),
                    rule(DocTableStyleRegion::Header, Color::rgb(40, 180, 40)),
                    rule(DocTableStyleRegion::FirstColumn, Color::rgb(200, 180, 10)),
                ]),
        )
        .unwrap();
    assert!(m.set_table_header_rows(0, 2));
    m.bind_table_style(0, Some(&id)).unwrap();
    m.set_table_style_look(
        0,
        DocTableStyleLook::default()
            .with_header(true)
            .with_first_column(true),
    )
    .unwrap();
    assert_eq!(props(&m, 0, 1, 1).fill, Some(Color::rgb(40, 180, 40)));
    assert_eq!(props(&m, 0, 2, 1).fill, Some(blue()));
    assert_eq!(props(&m, 0, 3, 1).fill, Some(red()));
    assert_eq!(props(&m, 0, 2, 0).fill, Some(Color::rgb(200, 180, 10)));
    assert!(m.insert_row(0, 2));
    assert_eq!(props(&m, 0, 3, 1).fill, Some(red()));
    assert_eq!(props(&m, 0, 4, 1).fill, Some(blue()));
}
#[test]
fn invalid_and_equivalent_definitions_are_atomic_and_scoped_bindings_are_owned() {
    let mut m = model();
    let before = m.version();
    assert_eq!(
        m.create_table_style(DocTableStyle::default()),
        Err(DocStyleError::InvalidName)
    );
    assert_eq!(m.version(), before);
    let id = m.create_table_style(definition("Owned", red())).unwrap();
    m.bind_table_style(0, Some(&id)).unwrap();
    let saved = m
        .block(0)
        .as_table()
        .unwrap()
        .style_binding()
        .unwrap()
        .clone();
    let before = m.version();
    let mut invalid = definition("Owned", blue());
    invalid.rules[0].props.borders.top = DocCellBorder::Solid {
        color: red(),
        width: f32::NAN,
    };
    assert_eq!(
        m.update_table_style(&id, invalid),
        Err(DocStyleError::InvalidDefinition)
    );
    let mut duplicate = definition("Duplicate", red());
    duplicate.rules.push(duplicate.rules[0].clone());
    assert_eq!(
        m.create_table_style(duplicate),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(m.version(), before);
    assert_eq!(
        m.update_table_style(&id, definition(" Owned ", red())),
        Ok(false)
    );
    assert_eq!(m.version(), before);
    m.update_table_style(&id, definition("Owned", blue()))
        .unwrap();
    assert_eq!(saved.definition().rules[0].props.fill, Some(red()));
    assert_eq!(saved.id(), &id);
    assert_eq!(m.table_styles().count(), 1);
    assert_eq!(m.remove_table_style(&id), Err(DocStyleError::InUse));
    m.bind_table_style(0, None).unwrap();
    m.remove_table_style(&id).unwrap();
    assert!(m.table_style(&id).is_none());
    assert_eq!(saved.definition().name, "Owned");
}
#[test]
fn explicit_theme_border_overrides_named_solid_and_rule_order_is_fixed() {
    let mut m = model();
    let solid = DocCellBorder::Solid {
        color: blue(),
        width: 4.0,
    };
    let mut value = definition("Order", red());
    value.rules[0].props.borders.right = solid;
    value.rules.insert(
        0,
        DocTableStyleRule::new(
            DocTableStyleRegion::FirstRow,
            DocCellProps::default().with_fill(Some(blue())),
        ),
    );
    let id = m.create_table_style(value.clone()).unwrap();
    m.bind_table_style(0, Some(&id)).unwrap();
    m.set_table_style_look(0, DocTableStyleLook::default().with_first_row(true))
        .unwrap();
    assert_eq!(props(&m, 0, 0, 1).fill, Some(blue()));
    value.rules.reverse();
    let revision = m.version();
    assert_eq!(m.update_table_style(&id, value), Ok(false));
    assert_eq!(m.version(), revision);
    assert_eq!(props(&m, 0, 1, 1).borders.right, solid);
    assert!(m.set_table_cell_props(
        0,
        CellAddr::new(1, 1),
        DocCellProps::default()
            .with_direct(DocCellStyleFields::EMPTY.with(DocCellStyleField::RightBorder))
    ));
    assert_eq!(props(&m, 0, 1, 1).borders.right, DocCellBorder::Inherit);
    assert!(m.set_table_cell_props(0, CellAddr::new(1, 1), DocCellProps::default()));
    assert_eq!(props(&m, 0, 1, 1).borders.right, solid);
}
#[test]
fn native_preparation_and_cached_definition_updates_paint_without_source_rewrites() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        use openapp_widgets::rich_doc_area_shared;
        let mut raw = RichDocModel::new();
        raw.push_table(2, 2);
        assert!(raw.set_table_cell(
            0,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("Original", RichStyle::plain())
        ));
        let id = raw
            .create_table_style(definition("Painted", red()))
            .unwrap();
        raw.bind_table_style(0, Some(&id)).unwrap();
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let before = h.snapshot();
        let count = |frame: &openapp_platform::headless::Frame, rgb: [u8; 3]| {
            frame
                .rgba()
                .chunks_exact(4)
                .filter(|pixel| pixel[..3] == rgb)
                .count()
        };
        assert!(
            count(&before, [210, 30, 40]) > 2000,
            "prepared native cells must consume named fill, including sparse originals"
        );
        model
            .borrow_mut()
            .update_table_style(&id, definition("Painted", blue()))
            .unwrap();
        for _ in 0..3 {
            h.tick();
        }
        let after = h.snapshot();
        assert!(count(&after, [30, 60, 200]) > 2000);
        assert_eq!(count(&after, [210, 30, 40]), 0);
        assert!(count(&before, [210, 30, 40]) > 2000);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "Original"
        );
        assert!(model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell(CellAddr::new(1, 1))
            .is_none());
        if let Some(path) = std::env::var_os("OPENAPP_G160_EVIDENCE_DIR") {
            let path = std::path::PathBuf::from(path);
            std::fs::create_dir_all(&path).unwrap();
            before.write_png(&path.join("style-before.png"));
            after.write_png(&path.join("style-after.png"));
        }
    });
}
#[test]
fn all_conditional_roles_corner_flags_and_grouped_band_sizes_have_native_precedence() {
    let mut m = model();
    let fill = |region, n| {
        DocTableStyleRule::new(
            region,
            DocCellProps::default().with_fill(Some(Color::rgb(n, 50, 100))),
        )
    };
    let mut value = DocTableStyle::default()
        .with_name("All roles".into())
        .with_rules(vec![
            fill(DocTableStyleRegion::Whole, 10),
            fill(DocTableStyleRegion::OddRows, 20),
            fill(DocTableStyleRegion::EvenRows, 30),
            fill(DocTableStyleRegion::FirstColumn, 40),
            fill(DocTableStyleRegion::LastColumn, 50),
            fill(DocTableStyleRegion::Header, 60),
            fill(DocTableStyleRegion::FirstRow, 70),
            fill(DocTableStyleRegion::LastRow, 80),
            fill(DocTableStyleRegion::TopLeft, 90),
            fill(DocTableStyleRegion::TopRight, 100),
            fill(DocTableStyleRegion::BottomLeft, 110),
            fill(DocTableStyleRegion::BottomRight, 120),
            DocTableStyleRule::new(
                DocTableStyleRegion::OddColumns,
                DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Center),
            ),
            DocTableStyleRule::new(
                DocTableStyleRegion::EvenColumns,
                DocCellProps::default()
                    .with_borders(DocCellBorders::default().with_bottom(DocCellBorder::None)),
            ),
        ]);
    let id = m.create_table_style(value.clone()).unwrap();
    assert!(m.set_table_header_rows(0, 2));
    m.bind_table_style(0, Some(&id)).unwrap();
    let mut look = DocTableStyleLook::default()
        .with_header(true)
        .with_first_row(true)
        .with_last_row(true)
        .with_first_column(true)
        .with_last_column(true);
    m.set_table_style_look(0, look).unwrap();
    for (row, col, n) in [
        (0, 0, 90),
        (0, 2, 100),
        (3, 0, 110),
        (3, 2, 120),
        (0, 1, 70),
        (1, 1, 60),
        (1, 0, 60),
        (2, 0, 40),
        (2, 1, 20),
        (2, 2, 50),
        (3, 1, 80),
    ] {
        assert_eq!(
            props(&m, 0, row, col).fill,
            Some(Color::rgb(n, 50, 100)),
            "role at {row},{col}"
        );
    }
    assert_eq!(
        props(&m, 0, 2, 1).vertical_align,
        DocCellVerticalAlign::Center
    );
    look.first_row = false;
    m.set_table_style_look(0, look).unwrap();
    assert_eq!(
        props(&m, 0, 0, 0).fill,
        Some(Color::rgb(60, 50, 100)),
        "header alone does not activate corners"
    );
    value.row_band_size = std::num::NonZeroU32::new(2).unwrap();
    value.column_band_size = std::num::NonZeroU32::new(2).unwrap();
    m.update_table_style(&id, value.clone()).unwrap();
    m.set_table_style_look(0, DocTableStyleLook::default())
        .unwrap();
    for row in 0..4 {
        assert_eq!(
            props(&m, 0, row, 0).fill,
            Some(Color::rgb(if row < 2 { 20 } else { 30 }, 50, 100))
        );
    }
    assert_eq!(
        props(&m, 0, 0, 1).vertical_align,
        DocCellVerticalAlign::Center
    );
    assert_eq!(props(&m, 0, 0, 2).vertical_align, DocCellVerticalAlign::Top);
    assert_eq!(props(&m, 0, 0, 2).borders.bottom, DocCellBorder::None);
    let mut single = RichDocModel::new();
    single.push_table(1, 1);
    let id = single.create_table_style(value).unwrap();
    single.bind_table_style(0, Some(&id)).unwrap();
    single.set_table_style_look(0, look).unwrap();
    look.first_row = true;
    single.set_table_style_look(0, look).unwrap();
    assert_eq!(
        props(&single, 0, 0, 0).fill,
        Some(Color::rgb(120, 50, 100)),
        "coincident last corner wins fixed order"
    );
}
