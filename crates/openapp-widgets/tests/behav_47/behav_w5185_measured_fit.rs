//! Fit reads the actual painted advances and writes the model's one width door.
use openapp_geo::{
    space::{Committed, Rect},
    LayoutDirection,
};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::mock::{MockPainter, ParagraphRecord};
use openapp_style::{AccessibilityPreferences, ComputedStyle, Theme, TypeStep};
use openapp_widget::InkSurfaceStyle;
use openapp_widgets::{sheet_view, SheetView};
use openapp_widgets_testkit::{on_main, FixtureGeometry};
const BOUNDS: Rect<Committed> = Rect::new(0.0, 0.0, 420.0, 180.0);
fn seeded() -> SheetView {
    let model = SparseGridModel::new();
    for (col, text) in [(0, "WWWW"), (1, "iiii")] {
        model.set_cell(
            CellAddr::new(0, col),
            CellContent::Value(CellValue::Text(text.into())),
        );
    }
    sheet_view(model).cell_style(InkSurfaceStyle::new().font_size(TypeStep::Small))
}
fn values(paint: &MockPainter) -> Vec<&ParagraphRecord> {
    let mut records: Vec<_> = paint
        .paragraph_records()
        .iter()
        .filter(|p| p.glyph_count == 4)
        .collect();
    records.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
    assert_eq!(
        records.len(),
        2,
        "both seeded values must paint exactly once"
    );
    records
}
#[test]
fn equal_character_counts_fit_to_their_distinct_painted_advances_and_insets() {
    on_main(|| {
        let mut sheet = seeded();
        let mut geometry = FixtureGeometry::default();
        geometry.prepare(&mut sheet, BOUNDS);
        let paint = geometry.paint_into_mock(&sheet);
        let records = values(&paint);
        let theme = Theme::light();
        let padding = openapp_style::defaults::sheet_cell_padding(&theme.spacing);
        let wide = sheet.fit_width(0, 0..=0);
        let narrow = sheet.fit_width(1, 0..1);
        assert!(
            wide > narrow,
            "WWWW and iiii have equal char counts and different shaped widths"
        );
        for (got, paragraph) in [(wide, records[0]), (narrow, records[1])] {
            assert!(
                (got - paragraph.intrinsic_size.width - padding.left - padding.right).abs() < 0.01,
                "fit {got} must equal the actual painted advance {} + insets",
                paragraph.intrinsic_size.width
            );
        }
    });
}
#[test]
fn auto_fit_updates_only_named_columns_through_model_widths() {
    on_main(|| {
        let mut sheet = seeded();
        let mut geometry = FixtureGeometry::default();
        geometry.prepare(&mut sheet, BOUNDS);
        let expected = [sheet.fit_width(0, ..), sheet.fit_width(1, ..)];
        let untouched = sheet.model().col_width(2);
        sheet.auto_fit([0, 1]);
        assert_eq!(sheet.model().col_width(0), expected[0]);
        assert_eq!(sheet.model().col_width(1), expected[1]);
        assert_eq!(sheet.model().col_width(2), untouched);
    });
}
#[test]
fn fit_reads_live_type_ramp_reading_scale_and_spacing_from_the_node() {
    on_main(|| {
        let previous = AccessibilityPreferences::signal().peek();
        struct Restore {
            old: AccessibilityPreferences,
        }
        impl Drop for Restore {
            fn drop(&mut self) {
                AccessibilityPreferences::set_system_for_test(self.old);
            }
        }
        let _restore = Restore { old: previous };
        let mut normal = previous;
        normal.text_scale = 1.0;
        AccessibilityPreferences::set_system_for_test(normal);
        let mut sheet = seeded();
        let mut geometry = FixtureGeometry::default();
        geometry.prepare(&mut sheet, BOUNDS);
        let base = sheet.fit_width(0, ..);
        let theme = Theme::light();
        let stock = openapp_style::defaults::sheet_cell_padding(&theme.spacing);
        let mut scoped = theme;
        scoped.type_scale.small *= 1.5;
        scoped.spacing.sm *= 1.5;
        let padding = openapp_style::defaults::sheet_cell_padding(&scoped.spacing);
        let scoped = std::rc::Rc::new(scoped);
        geometry.publish_with_theme(
            &sheet,
            BOUNDS,
            ComputedStyle::from_theme(&scoped),
            scoped,
            LayoutDirection::Ltr,
            0,
        );
        let mut scaled = previous;
        scaled.text_scale = 1.5;
        AccessibilityPreferences::set_system_for_test(scaled);
        openapp_signals::SignalRuntime::settle_derived();
        let fit = sheet.fit_width(0, ..);
        let paint = geometry.paint_into_mock(&sheet);
        let records = values(&paint);
        assert!(
            (fit - records[0].intrinsic_size.width - padding.left - padding.right).abs() < 0.01,
            "current scope and reading scale must match the painted paragraph"
        );
        assert!(
            ((fit - padding.left - padding.right) - (base - stock.left - stock.right) * 2.25).abs()
                < 0.1,
            "type step ×1.5 and reading scale ×1.5 must each apply once"
        );
    });
}
#[test]
fn empty_column_still_fits_its_painted_header_and_declared_header_insets() {
    on_main(|| {
        let mut sheet = sheet_view(SparseGridModel::new())
            .header_style(InkSurfaceStyle::new().font_size(32.0).padding(5.0));
        let mut geometry = FixtureGeometry::default();
        geometry.prepare(&mut sheet, BOUNDS);
        let paint = geometry.paint_into_mock(&sheet);
        let header = paint
            .paragraph_records()
            .first()
            .expect("empty sheet still paints column A");
        assert!(
            (sheet.fit_width(0, ..) - header.intrinsic_size.width - 10.0).abs() < 0.01,
            "an empty column's measurement includes its actual styled header"
        );
    });
}
#[test]
fn row_range_filter_and_sparse_extreme_addresses_do_not_scan_the_axis() {
    on_main(|| {
        let model = SparseGridModel::new();
        for (row, text) in [(0, "iiii"), (9, "WWWW"), (u32::MAX, "MMMM")] {
            model.set_cell(
                CellAddr::new(row, 0),
                CellContent::Value(CellValue::Text(text.into())),
            );
        }
        let only = model.column_cells(0, 1..=9);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].0, 9);
        let mut sheet = sheet_view(model);
        let mut geometry = FixtureGeometry::default();
        geometry.prepare(&mut sheet, BOUNDS);
        let narrow = sheet.fit_width(0, 0..1);
        let wide = sheet.fit_width(0, 9..=9);
        assert!(
            wide > narrow,
            "bounded rows choose their own shaped content"
        );
        assert!(
            sheet.fit_width(0, ..) >= wide,
            "unbounded fitting includes the sparse extreme without address iteration"
        );
    });
}

#[test]
fn native_auto_fit_evidence_under_stock_and_scaled_cell_typography() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        for scoped in [false, true] {
            let sheet = seeded();
            let app =
                openapp_widget::WidgetApp::new_once(move || openapp_widget::WidgetApp::root(sheet));
            let mut theme = Theme::light();
            if scoped {
                theme.type_scale.small *= 1.5;
                theme.spacing.sm *= 1.5;
            }
            let mut h = {
                let __w606_mount_app = app.theme(openapp_signals::Signal::new(theme));
                let __w606_mount_size = openapp_geo::Size {
                    width: 420.0,
                    height: 180.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let window = h.window_id();
            let rt = h.app().runtime(window).unwrap();
            let id = rt.root().unwrap();
            rt.widget::<SheetView>(id).unwrap().auto_fit([0, 1]);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let widths = {
                let sheet = h
                    .app()
                    .runtime(window)
                    .unwrap()
                    .widget::<SheetView>(id)
                    .unwrap();
                (sheet.model().col_width(0), sheet.model().col_width(1))
            };
            if let Ok(directory) = std::env::var("W5185_EVIDENCE_DIR") {
                let directory = std::path::PathBuf::from(directory);
                std::fs::create_dir_all(&directory).unwrap();
                openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &directory.join(if scoped { "scoped-fit" } else { "stock-fit" }),
                    None,
                )
                .expect("evidence dump");
                std::fs::write(
                    directory.join(if scoped {
                        "scoped-widths.txt"
                    } else {
                        "stock-widths.txt"
                    }),
                    format!("{} {}\n", widths.0, widths.1),
                )
                .unwrap();
            }
            assert!(
                h.count_window_ink(8) > 1000,
                "the fitted sheet must have actual native ink"
            );
            assert!(
                widths.0 > widths.1,
                "native fit follows shaped advances, not equal character counts"
            );
        }
    });
}
