//! Actual mounted editor witnesses; emitted frames are inspected after execution.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, UiEvent, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{
    BytePos, DocCaret, PageSetup, ParagraphIndents, RichDocModel, RichStyle, SharedRichDocModel,
    StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::any::Any;
const LATIN: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";
const HEBREW: &str =
    "שלום עולם מילים רבות כאן לקריאת הטקסט והמשך השורה הבאה שלום עולם מילים רבות כאן";
struct Rig {
    h: HeadlessHarness<WidgetApp>,
    model: SharedRichDocModel,
    handle: RichDocAreaHandle,
    root: WidgetId,
}
impl Rig {
    fn area<R>(&self, read: impl FnOnce(&RichDocArea) -> R) -> R {
        let rt = self.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        read(
            (arena.get(self.root).unwrap() as &dyn Any)
                .downcast_ref()
                .unwrap(),
        )
    }
    fn caret(&self) -> openapp_geo::space::Rect<openapp_geo::space::Content> {
        self.handle
            .caret_rect_signal()
            .peek()
            .expect("actual prepared body/cell caret")
    }
    fn ax_edge(&self, rtl: bool) -> f32 {
        let rt = self.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let text = arena
            .get(self.root)
            .unwrap()
            .accessibility_text()
            .expect("native addressed text projection");
        let bounds = text.runs[0].bounds.expect("actual glyph run bounds");
        bounds[0] + if rtl { bounds[2] } else { 0.0 }
    }
    fn dump(&mut self, name: &str) {
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut self.h,
                &std::path::PathBuf::from(output).join(name),
                None,
            )
            .unwrap();
        }
    }
    fn key_home(&mut self) {
        let modifiers = Modifiers::ACCELERATOR
            | Modifiers::accelerator_concrete(openapp_geo::Platform::current());
        self.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers,
                repeat: false,
            }
            .build(),
        );
        self.h.tick_until_idle();
    }
}
fn rig(paged: bool, rtl: bool, zoom: f32, theme: Theme) -> Rig {
    let text = if rtl { HEBREW } else { LATIN };
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(460.0)
            .with_page_height(440.0)
            .with_margin_top(24.0)
            .with_margin_right(24.0)
            .with_margin_bottom(24.0)
            .with_margin_left(24.0)
            .with_column_count(1)
            .with_column_gap(20.0)
    ));
    m.insert_text(DocCaret::start(), text);
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(text.len()),
        },
        2,
        1,
    );
    assert!(m.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text(text, RichStyle::plain())
    ));
    let model = SharedRichDocModel::new(m);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(paged)
        .page_zoom(zoom);
    let handle = area.handle();
    let app = WidgetApp::new_once(move || WidgetApp::root(area))
        .theme(openapp_signals::Signal::new(theme));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 760.0,
        height: 720.0,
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
    h.tick_until_idle();
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    Rig {
        h,
        model,
        handle,
        root,
    }
}
fn matrix_case(paged: bool, rtl: bool, dark: bool, zoom: f32, first_line: f32) {
    openapp_widgets_testkit::on_main(move || {
        let theme = if dark { Theme::dark() } else { Theme::light() };
        let _theme = force_system_theme_for_test(theme.clone());
        let mut r = rig(paged, rtl, zoom, theme.clone());
        let prefix = format!(
            "f4a1-{}-{}-{}-z{zoom}-first{first_line}",
            if paged { "paged" } else { "continuous" },
            if rtl { "rtl" } else { "ltr" },
            if dark { "dark" } else { "light" }
        );
        let start = if paged {
            let page = r.handle.page_rect(0).expect("actual prepared page");
            Point::new(page.origin.x + 40.0 * zoom, page.origin.y + 32.0 * zoom)
        } else {
            let p = r.area(|a| a.view_transform_probe_for_test(0).unwrap().window_origin);
            Point::new(p.x + 5.0, p.y + 8.0)
        };
        r.h.click_at(start);
        r.handle.set_caret(DocCaret::start());
        r.h.tick_until_idle();
        let inset = ParagraphIndents::default()
            .with_left(24.0)
            .with_right(36.0)
            .with_first_line(first_line);
        // Physical side insets and logical first-line indentation compose once.
        let expected = if rtl {
            -inset.right - first_line
        } else {
            inset.left + first_line
        } * if paged { zoom } else { 1.0 };
        let before = r.caret();
        let before_ax = r.ax_edge(rtl);
        let pixels = r.h.framebuffer_rgba().to_vec();
        r.dump(&format!("{prefix}-body-zero"));
        let text = r.model.borrow_untracked().full_text();
        r.handle.set_paragraph_indents(inset);
        r.h.tick_until_idle();
        assert_eq!(
            r.model.borrow_untracked().paragraph(0).props().indents,
            inset
        );
        assert_eq!(
            r.model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .indents,
            ParagraphIndents::default()
        );
        let after = r.caret();
        assert!((after.origin.x - before.origin.x - expected).abs() < 0.001, "native body caret consumes physical insets once: {before:?} -> {after:?}, expected {expected}");
        assert!(
            (r.ax_edge(rtl) - before_ax - expected).abs() < 0.001,
            "body accessibility follows the same first native glyph edge"
        );
        assert_ne!(
            r.h.framebuffer_rgba(),
            pixels.as_slice(),
            "actual native glyph pixels move/rewrap"
        );
        r.dump(&format!("{prefix}-body-inset"));
        let owner = r.h.widget_bounds(r.root).unwrap();
        let hit = Point::new(
            owner.origin.x + after.origin.x + if rtl { -1.0 } else { 1.0 },
            owner.origin.y + after.origin.y + after.size.height * 0.5,
        );
        assert_eq!(
            r.area(|a| a.caret_at_point_for_test(openapp_geo::space::Point::new(hit.x, hit.y))),
            Some(DocCaret::start()),
            "native body hit follows the shifted glyph caret"
        );
        let version = r.model.borrow_untracked().version();
        r.handle.set_paragraph_indents(inset);
        r.h.tick_until_idle();
        assert_eq!(r.model.borrow_untracked().version(), version);
        assert!(r.handle.undo());
        r.h.tick_until_idle();
        assert_eq!(
            r.model.borrow_untracked().paragraph(0).props().indents,
            ParagraphIndents::default(),
            "one Undo crosses the real change despite its no-op reapply"
        );
        assert!(r.handle.redo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), after);
        let cell = r.area(|a| a.table_cell_rect_for_test(1, 0, 0).unwrap());
        r.h.click_at(Point::new(
            cell.origin.x + cell.size.width * 0.5,
            cell.origin.y + cell.size.height * 0.5,
        ));
        r.h.tick_until_idle();
        assert_eq!(
            r.handle.active_cell(),
            Some((r.handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        r.key_home();
        let before = r.caret();
        let before_ax = r.ax_edge(rtl);
        let pixels = r.h.framebuffer_rgba().to_vec();
        r.dump(&format!("{prefix}-cell-zero"));
        r.handle.set_paragraph_indents(inset);
        r.h.tick_until_idle();
        let after = r.caret();
        assert_eq!(
            r.model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .indents,
            inset
        );
        assert!((after.origin.x - before.origin.x - expected).abs() < 0.001, "native cell caret consumes the same insets once: {before:?} -> {after:?}, expected {expected}");
        assert!(
            (r.ax_edge(rtl) - before_ax - expected).abs() < 0.001,
            "cell AX consumes actual inset glyph geometry"
        );
        assert_ne!(r.h.framebuffer_rgba(), pixels.as_slice());
        r.dump(&format!("{prefix}-cell-inset"));
        let owner = r.h.widget_bounds(r.root).unwrap();
        let hit = openapp_geo::space::Point::new(
            owner.origin.x + after.origin.x + if rtl { -1.0 } else { 1.0 },
            owner.origin.y + after.origin.y + after.size.height * 0.5,
        );
        assert_eq!(
            r.area(|a| a.cell_offset_at_point_for_test(1, CellAddr::new(0, 0), hit)),
            0,
            "cell hit resolves the real shifted first glyph to byte zero"
        );
        assert!(r.handle.undo());
        r.h.tick_until_idle();
        assert_eq!(
            r.model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .indents,
            ParagraphIndents::default()
        );
        assert_eq!(
            r.model.borrow_untracked().paragraph(0).props().indents,
            inset,
            "cell Undo leaves the earlier body edit intact"
        );
        assert!(r.handle.redo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), after);
        let version = r.model.borrow_untracked().version();
        let marked = if rtl { "אב" } else { "zz" };
        r.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((0, 0)),
        });
        r.h.tick_until_idle();
        assert_eq!(r.model.borrow_untracked().version(), version);
        assert_eq!(
            r.model.borrow_untracked().full_text(),
            text,
            "preedit and formatting never write text"
        );
        let rt = r.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let accessible = arena.get(r.root).unwrap().accessibility_text().unwrap();
        let visible = accessible
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>();
        assert!(
            visible.starts_with(marked),
            "native AX projects actual provisional cell text at byte zero"
        );
        drop(arena);
        r.dump(&format!("{prefix}-cell-preedit"));
        r.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        r.h.tick_until_idle();
        let fills = openapp_paint::test_support::NativeFillProbe::default();
        r.h.observe_native_fills(fills.clone());
        r.handle.select_all();
        r.h.tick_until_idle();
        let selection = openapp_style::defaults::text_selection(&theme);
        assert!(
            fills
                .records()
                .iter()
                .any(|fill| fill.color == selection && fill.clipped_rect().is_some()),
            "selected cell text paints a real native band through the inset geometry"
        );
        r.dump(&format!("{prefix}-cell-selection"));
        assert!(r.handle.commit_cell_edit());
        r.h.tick_until_idle();
        let since = fills.records().len();
        {
            let rt = r.h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let find = arena.get(r.root).unwrap().as_findable().unwrap();
            let matches = find.find(
                if rtl { "שלום" } else { "alpha" },
                openapp_widget::FindOptions::default(),
            );
            find.highlight_match(
                matches
                    .last()
                    .expect("body and original cell have real matches")
                    .clone(),
            );
        }
        r.h.tick_until_idle();
        assert!(
            r.area(|a| a.find_cell_band_for_test()).is_some(),
            "find retains the original cell story"
        );
        let find_color = openapp_style::defaults::find_highlight(&theme);
        assert!(
            fills.records()[since..]
                .iter()
                .any(|fill| fill.color == find_color && fill.clipped_rect().is_some()),
            "find paints its native inset cell text band"
        );
        r.dump(&format!("{prefix}-cell-find"));
    });
}
#[test]
fn continuous_light_ltr_body_cell_native_insets() {
    matrix_case(false, false, false, 1.0, -12.0);
}
#[test]
fn continuous_dark_rtl_body_cell_native_insets() {
    matrix_case(false, true, true, 1.0, -12.0);
}
#[test]
fn paged_dark_ltr_zoomed_body_cell_native_insets() {
    matrix_case(true, false, true, 1.25, -12.0);
}
#[test]
fn paged_light_rtl_zoomed_body_cell_native_insets() {
    matrix_case(true, true, false, 1.5, -12.0);
}

#[test]
fn positive_first_line_continuous_ltr_body_cell() {
    matrix_case(false, false, false, 1.0, 12.0);
}
#[test]
fn positive_first_line_continuous_rtl_body_cell() {
    matrix_case(false, true, true, 1.0, 12.0);
}
#[test]
fn positive_first_line_paged_ltr_zoomed_body_cell() {
    matrix_case(true, false, true, 1.25, 12.0);
}
#[test]
fn positive_first_line_paged_rtl_zoomed_body_cell() {
    matrix_case(true, true, false, 1.5, 12.0);
}

#[test]
fn negative_physical_left_moves_the_actual_marker_into_the_available_inner_gutter() {
    openapp_widgets_testkit::on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "marker");
        m.set_run_color(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(6),
            },
            Some(openapp_paint::Color::rgb(20, 60, 200)),
        );
        m.set_paragraph_props(
            0,
            openapp_text::ParagraphProps::default().with_list(openapp_text::ListStyle::Bullet),
        );
        let model = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 300.0,
            height: 120.0,
        })
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        let leftmost = |pixels: &[u8]| {
            (0..40)
                .flat_map(|y| (0..28).map(move |x| (x, (y * 300 + x) * 4)))
                .filter(|(_, i)| pixels[*i] < 96 && pixels[*i + 1] < 96 && pixels[*i + 2] < 96)
                .map(|(x, _)| x)
                .min()
                .expect("real native marker ink in the inner gutter")
        };
        let before = leftmost(&h.framebuffer_rgba());
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &std::path::PathBuf::from(output).join("f4a1-marker-zero"),
                None,
            )
            .unwrap();
        }
        handle.set_paragraph_indents(ParagraphIndents::default().with_left(-6.0));
        h.tick_until_idle();
        let after = leftmost(&h.framebuffer_rgba());
        assert_eq!(
            before as isize - after as isize,
            6,
            "native common paint must not clamp away a finite negative authored marker origin"
        );
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &std::path::PathBuf::from(output).join("f4a1-marker-negative-left"),
                None,
            )
            .unwrap();
        }
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "marker"
        );
    });
}

fn paged_signed_inset_ink(list: bool) {
    openapp_widgets_testkit::on_main(move || {
        let _theme = force_system_theme_for_test(Theme::light());
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(220.0)
            .with_page_height(160.0)
            .with_margin_top(24.0)
            .with_margin_right(32.0)
            .with_margin_bottom(24.0)
            .with_margin_left(32.0)
            .with_column_count(1)
            .with_column_gap(0.0);
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(setup.clone()));
        let text = if list { "marker" } else { "M" };
        m.insert_text(DocCaret::start(), text);
        // Isolate a black bullet with white text, or one independent blue paragraph glyph.
        m.set_run_color(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(text.len()),
            },
            Some(if list {
                openapp_paint::Color::rgb(255, 255, 255)
            } else {
                openapp_paint::Color::rgb(20, 60, 200)
            }),
        );
        m.set_paragraph_props(
            0,
            openapp_text::ParagraphProps::default().with_list(if list {
                openapp_text::ListStyle::Bullet
            } else {
                Default::default()
            }),
        );
        let model = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .paged(true)
            .page_zoom(1.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.tick_until_idle();
        let paper = handle.page_rect(0).expect("real fitting prepared page");
        assert_eq!(paper.size.width, setup.page_width);
        assert_eq!(paper.size.height, setup.page_height);
        assert!(
            paper.origin.x > 0.0
                && paper.origin.x + paper.size.width < 320.0
                && paper.origin.y >= 0.0
                && paper.origin.y + paper.size.height < 240.0,
            "the whole explicit paper must fit, independently of the marker assertion"
        );
        let column = setup.column_rect(0).unwrap();
        let cx = paper.origin.x + column.origin.x;
        let cy = paper.origin.y + column.origin.y;
        let x0 = (cx - 16.0).floor() as usize;
        let x1 = (cx + 20.0).ceil() as usize;
        let y0 = (cy - 2.0).floor() as usize;
        let y1 = (cy + 30.0).ceil() as usize;
        assert!(x0 as f32 > paper.origin.x + 1.0 && x1 < 320 && y1 < 240,
            "ROI uses actual column coordinates and available paper gutter, excluding paper borders/body caret");
        let ink = |pixels: &[u8]| -> std::collections::BTreeSet<(usize, usize)> {
            (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let i = (y * 320 + x) * 4;
                    (if list {
                        pixels[i] < 96 && pixels[i + 1] < 96 && pixels[i + 2] < 96
                    } else {
                        pixels[i] < 60 && pixels[i + 1] < 100 && pixels[i + 2] > 130
                    }) && pixels[i + 3] == 255
                })
                .collect()
        };
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                openapp_widgets_testkit::dump::dump_with_traces(
                    h,
                    &std::path::PathBuf::from(output).join(name),
                    None,
                )
                .unwrap();
            }
        };
        h.click_at(Point::new(cx + 32.0, cy + 8.0));
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        let ax_edge = |h: &HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            arena
                .get(rt.root().unwrap())
                .unwrap()
                .accessibility_text()
                .unwrap()
                .runs[0]
                .bounds
                .unwrap()[0]
        };
        let before_caret = handle
            .caret_rect_signal()
            .peek()
            .expect("actual focused prepared caret");
        let before_ax = ax_edge(&h);
        let before = ink(&h.framebuffer_rgba());
        dump(
            &mut h,
            if list {
                "f4a1-paged-marker-zero"
            } else {
                "f4a1-paged-glyph-zero"
            },
        );
        assert!(
            before.len() > 4,
            "positive control: actual isolated native marker/glyph ink on the explicit page"
        );
        handle.set_paragraph_indents(ParagraphIndents::default().with_left(-6.0));
        h.tick_until_idle();
        let after = ink(&h.framebuffer_rgba());
        dump(
            &mut h,
            if list {
                "f4a1-paged-marker-negative-left"
            } else {
                "f4a1-paged-glyph-negative-left"
            },
        );
        let expected: std::collections::BTreeSet<_> =
            before.iter().map(|&(x, y)| (x - 6, y)).collect();
        let after_caret = handle
            .caret_rect_signal()
            .peek()
            .expect("actual focused signed caret");
        let after_ax = ax_edge(&h);
        let &(hx, hy) = expected.iter().next().unwrap();
        let hit = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.caret_at_point_for_test(openapp_geo::space::Point::new(
                hx as f32 + 0.5,
                hy as f32 + 0.5,
            ))
        };
        if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            std::fs::write(std::path::PathBuf::from(out).join(if list {"f4a1-paged-marker-geometry.txt"} else {"f4a1-paged-glyph-geometry.txt"}),
                format!("paper={paper:?} column={column:?} ROI=({x0},{y0},{x1},{y1})\nbefore_caret={before_caret:?} after_caret={after_caret:?}\nbefore_ax={before_ax} after_ax={after_ax} hit={hit:?}\n")).unwrap();
        }
        assert!(
            (after_caret.origin.x - before_caret.origin.x + 6.0).abs() < 0.001,
            "paged signed caret must follow the authored gutter origin"
        );
        assert!(
            (after_ax - before_ax + 6.0).abs() < 0.001,
            "paged signed AX must follow the authored gutter origin"
        );
        assert_eq!(
            hit,
            Some(DocCaret::start()),
            "paged signed hit must resolve the actual gutter glyph to its original source"
        );
        assert_eq!(after,expected,
            "paged signed ink must move six pixels into the available paper gutter without being cropped at the column edge; list={list}");
        assert_eq!(model.borrow_untracked().paragraph(0).text().as_str(), text);
    });
}

#[test]
fn paged_negative_physical_left_preserves_marker_ink_in_the_available_paper_gutter() {
    paged_signed_inset_ink(true);
}
#[test]
fn paged_negative_physical_left_preserves_glyph_ink_in_the_available_paper_gutter() {
    paged_signed_inset_ink(false);
}

#[test]
fn paged_negative_physical_right_reveals_glyph_ink_in_the_available_paper_gutter() {
    openapp_widgets_testkit::on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(220.0)
            .with_page_height(160.0)
            .with_margin_top(24.0)
            .with_margin_right(32.0)
            .with_margin_bottom(24.0)
            .with_margin_left(32.0)
            .with_column_count(1)
            .with_column_gap(0.0);
        let text = "MMMMMMMMMM";
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(setup.clone()));
        model.insert_text(DocCaret::start(), text);
        model.set_run_color(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(text.len()),
            },
            Some(openapp_paint::Color::rgb(17, 77, 213)),
        );
        let model = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model)
            .font_size(20.0)
            .paged(true)
            .page_zoom(1.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.tick_until_idle();
        let paper = handle.page_rect(0).unwrap();
        let column = setup.column_rect(0).unwrap();
        let cx = paper.origin.x + column.origin.x;
        let cy = paper.origin.y + column.origin.y;
        let edge = cx + column.size.width;
        h.click_at(Point::new(cx + 4.0, cy + 8.0));
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(text.len()),
        });
        h.tick_until_idle();
        let eof = handle
            .caret_rect_signal()
            .peek()
            .expect("actual focused native EOF caret");
        assert!(eof.origin.x>edge+1.0 && eof.origin.x<edge+28.0,
            "native unbreakable word must extend into the available right paper gutter: {eof:?}, edge={edge}");
        let outside = |pixels: &[u8]| {
            (cy.floor() as usize..(cy + 34.0).ceil() as usize)
                .flat_map(|y| {
                    (edge.ceil() as usize..(edge + 28.0).floor() as usize)
                        .map(move |x| (y * 320 + x) * 4)
                })
                .filter(|&i| pixels[i..i + 4] == [17, 77, 213, 255])
                .count()
        };
        let before = outside(&h.framebuffer_rgba());
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                openapp_widgets_testkit::dump::dump_with_traces(
                    h,
                    &std::path::PathBuf::from(out).join(name),
                    None,
                )
                .unwrap();
            }
        };
        dump(&mut h, "f4a1-paged-right-zero");
        assert_eq!(before, 0, "zero-inset column clipping remains the control");
        handle.set_paragraph_indents(ParagraphIndents::default().with_right(-28.0));
        h.tick_until_idle();
        let after = outside(&h.framebuffer_rgba());
        dump(&mut h, "f4a1-paged-right-negative");
        if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            std::fs::write(std::path::PathBuf::from(out).join("f4a1-paged-right-geometry.txt"),
                format!("paper={paper:?}\ncolumn={column:?}\neof={eof:?}\nzero={before}\nnegative={after}\n")).unwrap();
        }
        assert!(after>4,"negative physical right must reveal native glyph ink in the available paper gutter; zero={before}, negative={after}");
    });
}

fn paged_negative_gutter(first_line: bool) {
    openapp_widgets_testkit::on_main(move || {
        let _theme = force_system_theme_for_test(Theme::light());
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(160.0)
            .with_margin_top(24.0)
            .with_margin_right(32.0)
            .with_margin_bottom(24.0)
            .with_margin_left(32.0)
            .with_column_count(2)
            .with_column_gap(20.0);
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(setup.clone()));
        model.push_paragraph(
            "M",
            RichStyle::default().with_color(Some(openapp_paint::Color::rgb(198, 11, 38))),
        );
        model.push_column_break();
        model.push_paragraph(
            "M",
            RichStyle::default().with_color(Some(openapp_paint::Color::rgb(20, 60, 200))),
        );
        let model = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model)
            .font_size(16.0)
            .paged(true)
            .page_zoom(2.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 400.0,
        })
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.tick_until_idle();
        let paper = handle.page_rect(0).unwrap();
        assert_eq!(paper.size.width, 600.0);
        let col0 = setup.column_rect(0).unwrap();
        let col1 = setup.column_rect(1).unwrap();
        let left = paper.origin.x + 2.0 * col1.origin.x;
        let previous_right = paper.origin.x + 2.0 * (col0.origin.x + col0.size.width);
        assert_eq!(
            left - previous_right,
            40.0,
            "actual two-column gutter at native zoom2"
        );
        let ink = |pixels: &[u8], blue: bool| -> std::collections::BTreeSet<(usize, usize)> {
            (0..400)
                .flat_map(|y| (0..700).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let i = (y * 700 + x) * 4;
                    pixels[i..i + 4]
                        == if blue {
                            [20, 60, 200, 255]
                        } else {
                            [198, 11, 38, 255]
                        }
                })
                .collect()
        };
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                openapp_widgets_testkit::dump::dump_with_traces(
                    h,
                    &std::path::PathBuf::from(out).join(name),
                    None,
                )
                .unwrap();
            }
        };
        let zero = ink(&h.framebuffer_rgba(), true);
        let red = ink(&h.framebuffer_rgba(), false);
        assert!(
            zero.len() > 20 && red.len() > 20,
            "two actual colored paragraphs in separate native columns"
        );
        assert!(zero.iter().all(|&(x, _)| x as f32 >= left));
        dump(&mut h, &format!("f4a1-two-columns-zero-first-{first_line}"));
        handle.set_caret(DocCaret {
            block: 2,
            pos: BytePos(0),
        });
        let small_indent = if first_line { -15.0 } else { -6.0 };
        let indents = |value| {
            if first_line {
                ParagraphIndents::default().with_first_line(value)
            } else {
                ParagraphIndents::default().with_left(value)
            }
        };
        handle.set_paragraph_indents(indents(small_indent));
        h.tick_until_idle();
        let small = ink(&h.framebuffer_rgba(), true);
        assert_eq!(ink(&h.framebuffer_rgba(), false), red);
        dump(
            &mut h,
            &format!("f4a1-two-columns-small-first-{first_line}"),
        );
        if first_line {
            let y = small.iter().map(|&(_, y)| y as f32).sum::<f32>() / small.len() as f32;
            let point = openapp_geo::space::Point::new(left - 29.0, y);
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let root = rt.root().unwrap();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            assert_eq!(area.caret_at_point_for_test(point),Some(DocCaret {block:2,pos:BytePos(0)}),
                "a native hanging glyph in the gutter belongs to its own paragraph, even nearer the previous column");
        }
        handle.set_paragraph_indents(indents(-30.0));
        h.tick_until_idle();
        let middle = ink(&h.framebuffer_rgba(), true);
        let clipped: std::collections::BTreeSet<_> = zero
            .iter()
            .map(|&(x, y)| (x - 60, y))
            .filter(|&(x, _)| x as f32 >= previous_right)
            .collect();
        assert_eq!(
            middle, clipped,
            "native signed overflow is clipped at the actual neighboring content edge at zoom2"
        );
        dump(
            &mut h,
            &format!("f4a1-two-columns-boundary-first-{first_line}"),
        );
        handle.set_paragraph_indents(indents(-64.0));
        h.tick_until_idle();
        let huge = ink(&h.framebuffer_rgba(), true);
        dump(
            &mut h,
            &format!("f4a1-two-columns-large-first-{first_line}"),
        );
        assert!(
            huge.is_empty(),
            "large negative inset must not paint blue glyphs inside the neighboring column content"
        );
        assert_eq!(
            ink(&h.framebuffer_rgba(), false),
            red,
            "neighboring actual red glyphs remain unchanged"
        );
        let expected: std::collections::BTreeSet<_> = zero
            .iter()
            .map(|&(x, y)| ((x as isize + (small_indent * 2.0) as isize) as usize, y))
            .collect();
        assert!(
            expected.iter().all(|&(x, _)| x as f32 > previous_right),
            "small shifted glyph lies wholly in the actual gutter"
        );
        assert_eq!(
            small, expected,
            "signed left must preserve complete zoomed glyph ink inside the intercolumn gutter"
        );
    });
}
#[test]
fn paged_negative_physical_left_uses_zoomed_gutter_without_entering_neighbor_content() {
    paged_negative_gutter(false);
}
#[test]
fn paged_native_hanging_first_line_preserves_zoomed_gutter_and_neighbor() {
    paged_negative_gutter(true);
}

struct GutterObject(std::rc::Rc<std::cell::Cell<usize>>);
impl openapp_text::DocObjectRenderer for GutterObject {
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 16.0,
            height: 16.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.0.set(self.0.get() + 1);
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 60, 200)),
        );
    }
}
#[test]
fn paged_negative_physical_left_repaints_inline_ink_on_actual_gutter_only_damage() {
    openapp_widgets_testkit::on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(220.0)
            .with_page_height(160.0)
            .with_margin_top(24.0)
            .with_margin_bottom(24.0)
            .with_margin_left(32.0)
            .with_margin_right(32.0)
            .with_column_count(1)
            .with_column_gap(0.0);
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(setup.clone()));
        model.insert_text(DocCaret::start(), "a");
        model.insert_object(DocCaret::start(), std::rc::Rc::new(()));
        model.set_paragraph_props(
            0,
            openapp_text::ParagraphProps::default()
                .with_indents(ParagraphIndents::default().with_left(-6.0)),
        );
        let model = SharedRichDocModel::new(model);
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .paged(true)
            .page_zoom(1.0)
            .object_renderer(GutterObject(calls.clone()));
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.tick_until_idle();
        let paper = handle.page_rect(0).unwrap();
        let column = setup.column_rect(0).unwrap();
        let left = paper.origin.x + column.origin.x;
        let top = paper.origin.y + column.origin.y;
        h.click_at(Point::new(left + 40.0, top + 8.0));
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        let version = model.borrow_untracked().version();
        let text = model.borrow_untracked().full_text();
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::F1,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        for _ in 0..3 {
            h.tick();
        }
        let caret = handle.caret_rect_signal().peek().unwrap();
        assert!(
            caret.origin.x + caret.size.width + 1.0 < left,
            "focused native caret and its damage lie entirely in the gutter: {caret:?}"
        );
        assert!(
            h.partial_repaint_engaged(),
            "native persistent-surface partial repaint must be enabled"
        );
        let before = h
            .focused_caret_visible()
            .expect("actual focused caret blink state");
        let initial_calls = calls.get();
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                openapp_widgets_testkit::dump::dump_with_traces(
                    h,
                    &std::path::PathBuf::from(out).join(name),
                    None,
                )
                .unwrap();
            }
        };
        dump(&mut h, "f4a1-gutter-damage-before");
        let mut toggle_calls = initial_calls;
        for _ in 0..5 {
            toggle_calls = calls.get();
            h.advance(std::time::Duration::from_millis(300));
            if h.focused_caret_visible() != Some(before) {
                break;
            }
        }
        assert_ne!(
            h.focused_caret_visible(),
            Some(before),
            "actual timer must toggle the focused caret"
        );
        let damage = h.last_damage_rects();
        assert!(!damage.is_empty());
        assert!(
            damage.iter().all(|r| r.origin.x + r.size.width < left),
            "actual damage is confined to the gutter, with no column overlap: {damage:?}"
        );
        assert!(
            !h.last_frame_was_full_clear(),
            "blink must repaint the retained native surface over actual narrow damage"
        );
        assert!(
            calls.get() > toggle_calls,
            "the exact gutter-only toggle frame must admit the paragraph's inline renderer"
        );
        let pixels = h.framebuffer_rgba();
        let blue = (top.floor() as usize..(top + 32.0).ceil() as usize)
            .flat_map(|y| {
                ((left - 6.0).ceil() as usize..left.floor() as usize)
                    .map(move |x| (y * 320 + x) * 4)
            })
            .filter(|&i| pixels[i..i + 4] == [20, 60, 200, 255])
            .count();
        assert!(
            blue > 4,
            "native inline ink remains in the gutter after its narrow repaint"
        );
        let repainted_blue = damage
            .iter()
            .flat_map(|r| {
                (r.origin.y.ceil() as usize..(r.origin.y + r.size.height).floor() as usize)
                    .flat_map(move |y| {
                        (r.origin.x.ceil() as usize..(r.origin.x + r.size.width).floor() as usize)
                            .map(move |x| (y * 320 + x) * 4)
                    })
            })
            .filter(|&i| pixels[i..i + 4] == [20, 60, 200, 255])
            .count();
        assert!(repainted_blue>4,"actual blue interiors must be redrawn INSIDE the gutter-only damage, excluding retained pixels outside it");
        assert_eq!(model.borrow_untracked().version(), version);
        assert_eq!(model.borrow_untracked().full_text(), text);
        dump(&mut h, "f4a1-gutter-damage-after");
        if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            std::fs::write(std::path::PathBuf::from(out).join("f4a1-gutter-damage.txt"),format!("caret={caret:?}\ncolumn_left={left}\ndamage={damage:?}\ncalls_before={initial_calls}\ncalls_before_toggle={toggle_calls}\ncalls_after={}\nblue={blue}\nblue_inside_actual_damage={repainted_blue}\n",calls.get())).unwrap();
        }
    });
}
