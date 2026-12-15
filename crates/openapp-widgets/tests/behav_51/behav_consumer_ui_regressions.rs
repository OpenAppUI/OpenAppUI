//! Consumer regressions driven through the existing native runtime and widgets.
use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, query::Query};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Event, Signal};
use openapp_style::{ColorRole, Style, Styleable};
use openapp_widget::{Accessible, Sizable, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=native submenu construction retains the parent's row declarations through PopupWhen
#[test]
fn g126_nested_menu_keeps_explicit_ink_and_activation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let sink = Event::new();
        let delivered = Signal::new(0usize);
        let count = delivered.clone();
        let _subscription = sink.subscribe(move |_| count.set(count.peek() + 1));
        let app = WidgetApp::new_once(move || {
            let child = MenuDef::new(
                "Nested",
                vec![MenuItem::item("Readable leaf", None, "leaf", sink)],
            );
            WidgetApp::root(
                menu_button(MenuDef::new("Root menu", vec![MenuItem::submenu(child)]))
                    .menu_row_style(
                        openapp_widget::InkSurfaceStyle::new().color(ColorRole::OnBackground),
                    )
                    .menu_row_highlighted_style(
                        openapp_widget::InkStateStyle::new().color(ColorRole::OnBackground),
                    )
                    .style({
                        let mut style = Style::default();
                        style.color = Some(ColorRole::OnPrimary.into());
                        style.background = Some(openapp_paint::Color::rgb(50, 100, 160).into());
                        style
                    })
                    .width(180.)
                    .height(30.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.,
            height: 400.,
        })
        .unpainted()
        .install(app);
        h.tick_until_presented();
        h.click_label("Root menu");
        h.tick_until_presented();
        h.click_label("Nested");
        h.tick_until_presented();
        let bounds = h
            .find(Query::label("Readable leaf"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let mut ink = 0;
        for y in (bounds.origin.y + 3.) as u32..(bounds.origin.y + bounds.size.height - 3.) as u32 {
            for x in
                (bounds.origin.x + 30.) as u32..(bounds.origin.x + bounds.size.width - 10.) as u32
            {
                let pixel = h.pixel_at(x, y);
                if pixel[0] < 160 && pixel[1] < 160 && pixel[2] < 160 {
                    ink += 1;
                }
            }
        }
        assert!(ink >= 20, "G126: child row has {ink} contrasting pixels");
        h.click_label("Readable leaf");
        h.tick_until_presented();
        assert_eq!(delivered.peek(), 1);
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=picker value declarations carry explicit colour into the existing chromeless input
#[test]
fn g130_styled_font_picker_value_uses_declared_white_ink() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                font_picker(Signal::new("Arial".to_string()))
                    .families(vec!["Arial".to_string()])
                    .accessibility_label("Font family")
                    .style({
                        let mut style = Style::default();
                        style.color = Some(ColorRole::OnPrimary.into());
                        style.background = Some(openapp_paint::Color::rgb(50, 100, 160).into());
                        style
                    })
                    .width(180.)
                    .height(30.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.,
            height: 100.,
        })
        .unpainted()
        .install(app);
        h.tick_until_presented();
        let bounds = h
            .find(Query::label("Font family"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let (mut light, mut dark) = (0, 0);
        for y in (bounds.origin.y + 4.) as u32..(bounds.origin.y + bounds.size.height - 4.) as u32 {
            for x in
                (bounds.origin.x + 4.) as u32..(bounds.origin.x + bounds.size.width - 30.) as u32
            {
                let p = h.pixel_at(x, y);
                if p[0] > 230 && p[1] > 230 && p[2] > 230 {
                    light += 1;
                }
                if p[0] < 60 && p[1] < 60 && p[2] < 60 {
                    dark += 1;
                }
            }
        }
        assert!(
            light > 20 && dark == 0,
            "G130: {light} white and {dark} dark value pixels"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=ship-gate; mechanism=the body drag resolver applies document-edge intent before clamping an off-widget point
#[test]
fn g131_drag_above_editor_extends_to_document_start_without_editing() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = openapp_text::RichDocModel::new();
        model.push_paragraph(
            "The quick brown fox jumps over the lazy dog.",
            openapp_text::RichStyle::plain(),
        );
        model.push_paragraph("Second paragraph.", openapp_text::RichStyle::plain());
        let shared = openapp_text::SharedRichDocModel::new(model);
        let revision = shared.revision();
        let observed = shared.clone();
        let (app, handle) = WidgetApp::build(
            move || {
                let area = rich_doc_area_shared(shared)
                    .paged(false)
                    .accessibility_label("Document")
                    .width(600.)
                    .height(260.);
                let handle = area.handle();
                (
                    WidgetApp::root(column().child(container().height(80.)).child(area)),
                    handle,
                )
            },
            |mount| mount.0,
        );
        let handle = handle.1;
        let mut h = HeadlessHarness::new(
            app,
            Size {
                width: 700.,
                height: 400.,
            },
        );
        h.tick_until_presented();
        let bounds = h
            .find(Query::label("Document"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let press = Point::new(bounds.origin.x + 180., bounds.origin.y + 12.);
        h.mouse_down(press);
        h.tick_until_presented();
        let anchor = handle.caret();
        assert!(anchor.pos.0 > 0);
        h.mouse_move(Point::new(press.x, bounds.origin.y - 40.));
        h.tick_until_presented();
        let selection = handle
            .selection()
            .expect("G131: an upward drag must keep a selection");
        assert_eq!(selection.start, openapp_text::DocCaret::start());
        assert_eq!(selection.end, anchor);
        assert_eq!(observed.revision(), revision);
        assert!(!handle.undo());
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=ship-gate; mechanism=the native viewport restores a paper-local reading point after zoom extents commit
#[test]
fn g180_zoom_preserves_reading_fraction_and_coalesces_before_settlement() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (app, mount) = WidgetApp::build(
            || {
                let mut model = openapp_text::RichDocModel::new();
                assert!(model.set_page_setup(
                    openapp_text::PageSetup::default()
                        .with_page_width(240.)
                        .with_page_height(320.)
                        .with_margin_left(20.)
                        .with_margin_right(20.)
                        .with_margin_top(20.)
                        .with_margin_bottom(20.),
                ));
                for page in 0..12 {
                    if page > 0 {
                        model.push_page_break();
                    }
                    model.push_paragraph(
                        "A native reading position remains on this paper.",
                        openapp_text::RichStyle::plain(),
                    );
                }
                let model = openapp_text::SharedRichDocModel::new(model);
                let area = rich_doc_area_shared(model.clone())
                    .paged(true)
                    .width(500.)
                    .height(240.);
                let handle = area.handle();
                let controller = area.controller().clone();
                (WidgetApp::root(area), handle, controller, model)
            },
            |mount| mount.0,
        );
        let (_, handle, controller, model) = mount;
        let mut h = HeadlessHarness::new(
            app,
            Size {
                width: 500.,
                height: 240.,
            },
        );
        h.tick_until_presented();
        let page = 4;
        let rect = handle.page_rect(page).unwrap();
        controller.scroll_to(openapp_geo::space::Point::new(
            0.,
            rect.origin.y + rect.size.height * 0.3,
        ));
        h.tick_until_presented();
        handle.select_all();
        h.tick_until_presented();
        // Selection is a source witness, not the reading anchor. Move the
        // viewport after native selection settlement, then issue rapid zooms.
        controller.scroll_to(openapp_geo::space::Point::new(
            0.,
            rect.origin.y + rect.size.height * 0.3,
        ));
        h.tick_until_presented();
        let revision = model.revision();
        let selection = handle.selection();
        let caret = handle.caret();
        let count = handle.page_count();
        let fraction = |h: &RichDocAreaHandle, c: &openapp_widget::ScrollController| {
            let rect = h.page_rect(page).unwrap();
            (c.offset_signal().peek().y - rect.origin.y) / rect.size.height
        };
        assert!((fraction(&handle, &controller) - 0.3).abs() < 0.002);
        handle.set_page_zoom(1.25);
        handle.set_page_zoom(1.5);
        h.tick_until_presented();
        assert!(
            (fraction(&handle, &controller) - 0.3).abs() < 0.002,
            "G180: fraction {}",
            fraction(&handle, &controller)
        );
        assert_eq!(handle.page_count(), count);
        assert_eq!(handle.selection(), selection);
        assert_eq!(handle.caret(), caret);
        assert_eq!(model.revision(), revision);
        assert!(!handle.undo());
        // A page jump queued later is the existing explicit-navigation owner.
        handle.set_page_zoom(1.75);
        handle.scroll_to_page(7);
        h.tick_until_presented();
        assert_eq!(handle.current_page(), Some(7));
        // The runtime clamps against the newly committed small extent.
        controller.scroll_to_bottom();
        handle.set_page_zoom(0.1);
        h.tick_until_presented();
        let limit = (controller.content_size_signal().peek().height
            - controller.viewport_size_signal().peek().height)
            .max(0.);
        assert!(controller.offset_signal().peek().y <= limit);
        assert_eq!(model.revision(), revision);
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the native editor paints the marker at the same declared origin as an ordinary native reference glyph
#[test]
fn g181_editor_marker_ink_matches_independent_native_reference() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_text::{
            BytePos, DocCaret, ListMarkerGeometry, ListStyle, ParagraphIndents, ParagraphProps,
            RichDocModel, RichStyle,
        };
        let (app, mount) = WidgetApp::build(
            || {
                let mut model = RichDocModel::new();
                assert!(model.set_page_setup(
                    openapp_text::PageSetup::default()
                        .with_page_width(450.)
                        .with_page_height(260.)
                        .with_margin_left(40.)
                        .with_margin_right(40.)
                        .with_margin_top(20.)
                        .with_margin_bottom(20.)
                ));
                for (pair, marker) in [24., -6.].into_iter().enumerate() {
                    let block = pair * 2;
                    model.push_paragraph(
                        "A numbered paragraph with independently placed ink",
                        RichStyle::plain(),
                    );
                    model.set_paragraph_props(
                        block,
                        ParagraphProps::default()
                            .with_list(ListStyle::Numbered)
                            .with_indents(ParagraphIndents::default().with_left(20.))
                            .with_list_marker(Some(ListMarkerGeometry::new(marker - 48.))),
                    );
                    model.push_paragraph("1.", RichStyle::plain());
                    model.set_paragraph_props(
                        block + 1,
                        ParagraphProps::default()
                            .with_indents(ParagraphIndents::default().with_left(marker)),
                    );
                }
                let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                    .paged(true)
                    .accessibility_label("Document")
                    .width(500.)
                    .height(300.);
                let handle = area.handle();
                (WidgetApp::root(area), handle)
            },
            |mount| mount.0,
        );
        let (_, handle) = mount;
        let mut h = HeadlessHarness::new(
            app,
            Size {
                width: 500.,
                height: 300.,
            },
        );
        h.tick_until_presented();
        let bounds = h
            .find(Query::label("Document"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let column_x = bounds.origin.x + handle.page_rect(0).unwrap().origin.x + 40.;
        let mut left = Vec::new();
        for block in 0..4 {
            handle.set_caret(DocCaret {
                block,
                pos: BytePos(1),
            });
            h.tick_until_presented();
            let caret = handle.caret_rect_signal().peek().unwrap();
            let mut ink = None;
            for x in -14..43 {
                for y in caret.origin.y.floor() as u32
                    ..(caret.origin.y + caret.size.height + 2.).ceil() as u32
                {
                    let p = h.pixel_at(
                        (column_x + x as f32) as u32,
                        (bounds.origin.y + y as f32) as u32,
                    );
                    if p[0] < 140 && p[1] < 140 && p[2] < 140 {
                        ink = Some(x);
                        break;
                    }
                }
                if ink.is_some() {
                    break;
                }
            }
            left.push(ink.expect("native marker/reference ink"));
        }
        assert_eq!(
            [left[0], left[2]],
            [left[1], left[3]],
            "G181: actual marker and reference origins {left:?}"
        );
    });
}
