//! Independently shaped mounted geometry across columns/pages and translated ancestors.
#![forbid(unsafe_code)]
use openapp_geo::space::{Committed, Content, Local, Point, Rect};
use openapp_geo::{Insets, LayoutDirection, Size};
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_style::Theme;
use openapp_text::{
    BytePos, DocCaret, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle, TextStyle,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{container, rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    handle: &RichDocAreaHandle,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    let node = arena.get(handle.widget_id().unwrap()).unwrap();
    f((node as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .unwrap())
}
fn close<S: Copy, T: Copy>(actual: Rect<S>, expected: Rect<T>) {
    let a = [
        actual.origin.x,
        actual.origin.y,
        actual.size.width,
        actual.size.height,
    ];
    let e = [
        expected.origin.x,
        expected.origin.y,
        expected.size.width,
        expected.size.height,
    ];
    for (a, e) in a.into_iter().zip(e) {
        assert!(
            (a - e).abs() < 0.003,
            "actual {a}, independently expected {e}"
        );
    }
}
fn corpus() -> openapp_text::SharedRichDocModel {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(180.0)
            .with_margin_top(17.0)
            .with_margin_right(19.0)
            .with_margin_bottom(21.0)
            .with_margin_left(23.0)
            .with_column_count(2)
            .with_column_gap(16.0)
    ));
    let text = (0..110).map(|n| format!("word{n:03} ")).collect::<String>();
    model.push_paragraph(&text, RichStyle::plain());
    for (start, end, size) in [(0, 70, 23.0), (120, 200, 11.0)] {
        model.set_run_font_size(
            DocCaret {
                block: 0,
                pos: BytePos(start),
            },
            DocCaret {
                block: 0,
                pos: BytePos(end),
            },
            Some(size),
        );
    }
    model.push_rule();
    openapp_text::SharedRichDocModel::new(model)
}
fn exercise(paged: bool, zoom: f32, rtl: bool, atomic_only: bool) {
    let model = corpus();
    let setup = model.borrow_untracked().page_setup();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(paged)
        .page_zoom(zoom)
        .page_gap(37.0)
        .page_inset(23.0);
    let handle = area.handle();
    let controller = area.controller().clone();
    let theme = openapp_signals::Signal::new(Theme::light());
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(container().padding(Insets::uniform(29.0)).body(area))
    })
    .theme(theme);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 260.0,
    })
    .unpainted()
    .install(app);
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
    );
    for _ in 0..3 {
        h.tick();
    }
    let bounds = with_area(&h, &handle, |area| {
        area.view_transform_probe_for_test(0).unwrap().bounds
    });
    assert!(
        bounds.origin.x > 20.0 && bounds.origin.y > 20.0,
        "real translated ancestor"
    );
    let applied = if paged { zoom } else { 1.0 };
    let mut index = DocLayoutIndex::new();
    index.set_window_direction(if rtl {
        openapp_geo::LayoutDirection::Rtl
    } else {
        openapp_geo::LayoutDirection::Ltr
    });
    index.relayout(
        &model.borrow_untracked(),
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        if paged {
            setup.column_width()
        } else {
            bounds.size.width - 32.0
        },
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    if paged {
        assert!(
            pages.pages().len() >= 3,
            "actual paragraph crosses columns and pages"
        );
        assert_eq!(handle.page_count(), Some(pages.pages().len()));
    }
    controller.scroll_to(Point::<Content>::new(
        0.0,
        if paged {
            (setup.page_height + 37.0) * zoom + 9.0
        } else {
            90.0
        },
    ));
    for _ in 0..2 {
        h.tick();
    }
    let scroll = controller.offset_signal().peek().y;
    assert!(scroll > 0.0);
    let entry = &index.entries()[0];
    let shaped = entry.shaped().unwrap();
    let rows = shaped.selection_rects(0..shaped.text_byte_len());
    assert!(rows.len() > 10);
    let mut expected = Vec::<Rect<Committed>>::new();
    let card_left = if bounds.size.width > setup.page_width * applied {
        bounds.origin.x + (bounds.size.width - setup.page_width * applied) / 2.0
    } else {
        bounds.origin.x + 23.0 * applied
    };
    if paged {
        let mut continuations = 0;
        for (page, assignment) in pages.pages().iter().enumerate() {
            let card_top = bounds.origin.y
                + 23.0 * applied
                + page as f32 * (setup.page_height * applied + 37.0 * applied)
                - scroll;
            for (slice, col_top) in assignment
                .placed_slices()
                .filter(|(slice, _)| slice.block == entry.id)
            {
                if slice.first_line > 0 {
                    continuations += 1;
                }
                let column = setup.column_rect(slice.column).unwrap();
                let x = card_left + column.origin.x * applied;
                let y = card_top + (column.origin.y + col_top) * applied;
                let clip = Rect::new(x, y, column.size.width * applied, slice.height * applied);
                let first_top = shaped.line_box(slice.first_line).0;
                for row in &rows {
                    let placed = Rect::new(
                        x + (entry.indent + row.origin.x) * applied,
                        y + (row.origin.y - first_top) * applied,
                        row.size.width * applied,
                        row.size.height * applied,
                    );
                    if let Some(rect) = placed.intersection(clip) {
                        expected.push(rect);
                    }
                }
            }
        }
        assert!(continuations >= 3);
    } else {
        expected.extend(rows.iter().map(|row| {
            Rect::new(
                bounds.origin.x + 16.0 + entry.indent + row.origin.x,
                bounds.origin.y + 16.0 + entry.y - scroll + row.origin.y,
                row.size.width,
                row.size.height,
            )
        }));
    }
    if !atomic_only {
        let actual = with_area(&h, &handle, |area| {
            area.projected_text_rects_for_test(0, &rows)
        });
        assert_eq!(
            actual.len(),
            expected.len(),
            "fragment clipping cardinality paged={paged} zoom={zoom} rtl={rtl}"
        );
        for (actual, expected) in actual.into_iter().zip(expected) {
            close(actual, expected);
        }
    }
    // The following atomic entry has no paragraph. Project its cell-like rect
    // using independent engine assignment and authored card/column geometry.
    if atomic_only {
        let atomic = &index.entries()[1];
        assert!(atomic.shaped().is_none());
        let local = Rect::<Local>::new(3.0, 5.0, 17.0, 11.0);
        let origin = if paged {
            pages
                .pages()
                .iter()
                .enumerate()
                .find_map(|(page, p)| {
                    p.placed_slices()
                        .find(|(s, _)| s.block == atomic.id)
                        .map(|(slice, top)| {
                            let col = setup.column_rect(slice.column).unwrap();
                            (
                                card_left + (col.origin.x + atomic.indent) * applied,
                                bounds.origin.y
                                    + 23.0 * applied
                                    + page as f32 * (setup.page_height * applied + 37.0 * applied)
                                    - scroll
                                    + (col.origin.y + top) * applied,
                            )
                        })
                })
                .unwrap()
        } else {
            (
                bounds.origin.x + 16.0 + atomic.indent,
                bounds.origin.y + 16.0 + atomic.y - scroll,
            )
        };
        let expected = Rect::<Committed>::new(
            origin.0 + local.origin.x * applied,
            origin.1 + local.origin.y * applied,
            local.size.width * applied,
            local.size.height * applied,
        );
        let (window, widget_local) = with_area(&h, &handle, |area| {
            area.projected_entry_rect_for_test(1, local).unwrap()
        });
        close(window, expected);
        close(
            widget_local,
            Rect::<Local>::new(
                expected.origin.x - bounds.origin.x,
                expected.origin.y - bounds.origin.y,
                expected.size.width,
                expected.size.height,
            ),
        );
    }
    if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let name = format!(
            "projection-{}-{}-{zoom}-{}",
            if atomic_only { "atomic" } else { "paragraph" },
            if paged { "paged" } else { "continuous" },
            if rtl { "rtl" } else { "ltr" }
        );
        openapp_widgets_testkit::dump::dump_with_traces(
            &mut h,
            &std::path::PathBuf::from(output).join(name),
            None,
        )
        .unwrap();
    }
}
fn matrix(atomic_only: bool) {
    openapp_widgets_testkit::on_main(move || {
        for paged in [false, true] {
            for zoom in [0.5, 1.0, 2.0] {
                for rtl in [false, true] {
                    exercise(paged, zoom, rtl, atomic_only);
                }
            }
        }
    });
}
#[test]
fn paragraph_fragment_rectangles_match_independent_engine_layout() {
    matrix(false);
}
#[test]
fn atomic_entry_window_and_local_rectangles_match_independent_engine_layout() {
    matrix(true);
}
