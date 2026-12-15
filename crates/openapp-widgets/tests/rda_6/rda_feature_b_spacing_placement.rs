//! Actual native body/cell spacing consumers; private source proposal only.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, UiEvent, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{
    BytePos, DocCaret, PageSetup, ParagraphSpacing, RichDocModel, RichStyle, SharedRichDocModel,
    StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::{any::Any, rc::Rc};
struct Rig {
    h: HeadlessHarness<WidgetApp>,
    model: SharedRichDocModel,
    handle: RichDocAreaHandle,
    root: WidgetId,
}
impl Rig {
    fn area<R>(&self, read: impl FnOnce(&RichDocArea) -> R) -> R {
        let runtime = self.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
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
            .expect("actual native caret")
    }
    fn ax_top(&self) -> f32 {
        let runtime = self.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        arena
            .get(self.root)
            .unwrap()
            .accessibility_text()
            .unwrap()
            .runs[0]
            .bounds
            .unwrap()[1]
    }
    fn dump(&mut self, label: &str) {
        if let Some(root) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let dir = std::path::PathBuf::from(root).join(label);
            std::fs::create_dir_all(&dir).unwrap();
            openapp_widgets_testkit::dump::dump_with_traces(&mut self.h, &dir, None)
                .expect("evidence dump");
        }
    }
    fn home(&mut self) {
        self.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::ACCELERATOR
                    | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                repeat: false,
            }
            .build(),
        );
        self.h.tick_until_idle();
    }
}
fn matrix(paged: bool, rtl: bool, dark: bool, zoom: f32) {
    openapp_widgets_testkit::on_main(move || {
        let theme = if dark { Theme::dark() } else { Theme::light() };
        let _theme = force_system_theme_for_test(theme.clone());
        let text = if rtl {
            "שלום עולם מילים"
        } else {
            "alpha beta gamma"
        };
        let mut doc = RichDocModel::new();
        assert!(doc.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(460.0)
                .with_page_height(440.0)
                .with_margin_top(24.0)
                .with_margin_bottom(24.0)
                .with_margin_left(24.0)
                .with_margin_right(24.0)
                .with_column_count(1)
                .with_column_gap(20.0)
        ));
        doc.insert_text(DocCaret::start(), text);
        doc.insert_table_block(
            DocCaret {
                block: 0,
                pos: BytePos(text.len()),
            },
            1,
            1,
        );
        assert!(doc.set_table_cell(
            1,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text(text, RichStyle::plain())
        ));
        let model = SharedRichDocModel::new(doc);
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .paged(paged)
            .page_zoom(zoom);
        let handle = area.handle();
        let app = WidgetApp::new_once(move || WidgetApp::root(area))
            .theme(openapp_signals::Signal::new(theme.clone()));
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
        let mut r = Rig {
            h,
            model,
            handle,
            root,
        };
        let prefix = format!(
            "f4b-placement-{}-{}-{}-z{zoom}",
            if paged { "paged" } else { "continuous" },
            if rtl { "rtl" } else { "ltr" },
            if dark { "dark" } else { "light" }
        );
        let click = if paged {
            let p = r.area(|a| a.paged_page_card_rect_for_test(0).unwrap());
            Point::new(p.origin.x + 32.0 * zoom, p.origin.y + 32.0 * zoom)
        } else {
            let p = r.area(|a| a.view_transform_probe_for_test(0).unwrap().window_origin);
            Point::new(p.x + 5.0, p.y + 8.0)
        };
        r.h.click_at(click);
        r.handle.set_caret(DocCaret::start());
        r.h.tick_until_idle();
        let applied = if paged { zoom } else { 1.0 };
        let expected = 12.0 * applied;
        let before = r.caret();
        let ax = r.ax_top();
        let pixels = r.h.framebuffer_rgba().to_vec();
        r.dump(&format!("{prefix}-body-zero"));
        let original_text = r.model.borrow_untracked().full_text();
        let state = r.handle.edit_state();
        r.handle.set_paragraph_spacing(
            ParagraphSpacing::default()
                .with_before(12.0)
                .with_after(18.0),
        );
        r.h.tick_until_idle();
        let after = r.caret();
        assert!(
            (after.origin.y - before.origin.y - expected).abs() < 0.003,
            "body native caret spacing once: {before:?} -> {after:?}"
        );
        assert!(
            (r.ax_top() - ax - expected).abs() < 0.003,
            "actual AX first glyph shares body spacing origin"
        );
        assert_eq!(r.handle.edit_state(), state);
        assert_ne!(r.h.framebuffer_rgba(), pixels.as_slice());
        r.dump(&format!("{prefix}-body-spaced"));
        let owner = r.h.widget_bounds(r.root).unwrap();
        let hit = openapp_geo::space::Point::new(
            owner.origin.x + after.origin.x + if rtl { -1.0 } else { 1.0 },
            owner.origin.y + after.origin.y + after.size.height * 0.5,
        );
        assert_eq!(
            r.area(|a| a.caret_at_point_for_test(hit)),
            Some(DocCaret::start())
        );
        let revision = r.model.revision();
        r.handle.set_paragraph_spacing(
            ParagraphSpacing::default()
                .with_before(12.0)
                .with_after(18.0),
        );
        r.h.tick_until_idle();
        assert_eq!(r.model.revision(), revision);
        assert!(r.handle.undo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), before);
        assert!(r.handle.redo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), after);
        let revision = r.model.revision();
        let committed = r
            .handle
            .block_rects(r.model.borrow_untracked().block(0).id());
        let count = r.handle.page_count();
        let generation = r
            .handle
            .with_page_layout(|pages| pages.prepared_generation());
        r.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ZZ".into(),
            cursor: Some((0, 0)),
        });
        r.h.tick_until_idle();
        let provisional = r
            .area(|a| a.preedit_paragraph_for_test())
            .expect("retained native prepared body preedit");
        assert!(provisional.line_count() > 0);
        r.h.tick_until_idle();
        assert!(Rc::ptr_eq(
            &provisional,
            &r.area(|a| a.preedit_paragraph_for_test()).unwrap()
        ));
        assert_eq!(r.model.revision(), revision);
        assert_eq!(r.handle.page_count(), count);
        assert_eq!(
            r.handle
                .with_page_layout(|pages| pages.prepared_generation()),
            generation,
            "cached preedit overlays never repaginate committed content"
        );
        assert_eq!(
            r.handle
                .block_rects(r.model.borrow_untracked().block(0).id()),
            committed
        );
        r.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        r.h.tick_until_idle();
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
        r.home();
        let before = r.caret();
        let ax = r.ax_top();
        let pixels = r.h.framebuffer_rgba().to_vec();
        let state = r.handle.edit_state();
        r.dump(&format!("{prefix}-cell-zero"));
        r.handle.set_paragraph_spacing(
            ParagraphSpacing::default()
                .with_before(12.0)
                .with_after(18.0),
        );
        r.h.tick_until_idle();
        let after = r.caret();
        assert!(
            (after.origin.y - before.origin.y - expected).abs() < 0.003,
            "original cell native caret shares spacing policy: {before:?} -> {after:?}"
        );
        assert!((r.ax_top() - ax - expected).abs() < 0.003);
        assert_eq!(r.handle.edit_state(), state);
        assert_ne!(r.h.framebuffer_rgba(), pixels.as_slice());
        r.dump(&format!("{prefix}-cell-spaced"));
        let owner = r.h.widget_bounds(r.root).unwrap();
        let hit = openapp_geo::space::Point::new(
            owner.origin.x + after.origin.x + if rtl { -1.0 } else { 1.0 },
            owner.origin.y + after.origin.y + after.size.height * 0.5,
        );
        assert_eq!(
            r.area(|a| a.cell_offset_at_point_for_test(1, CellAddr::new(0, 0), hit)),
            0
        );
        assert!(r.handle.undo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), before);
        assert!(r.handle.redo());
        r.h.tick_until_idle();
        assert_eq!(r.caret(), after);
        let revision = r.model.revision();
        let marked = if rtl { "אב" } else { "zz" };
        r.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((0, 0)),
        });
        r.h.tick_until_idle();
        assert_eq!(r.model.revision(), revision);
        assert_eq!(r.model.borrow_untracked().full_text(), original_text);
        {
            let runtime = r.h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let accessible = arena.get(r.root).unwrap().accessibility_text().unwrap();
            assert!(accessible
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
                .starts_with(marked));
        }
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
        let color = openapp_style::defaults::text_selection(&theme);
        assert!(
            fills
                .records()
                .iter()
                .any(|fill| fill.color == color && fill.clipped_rect().is_some()),
            "actual native cell selection paints at the prepared origin"
        );
        r.dump(&format!("{prefix}-cell-selection"));
        assert!(r.handle.commit_cell_edit());
        r.h.tick_until_idle();
        let since = fills.records().len();
        {
            let runtime = r.h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let find = arena.get(r.root).unwrap().as_findable().unwrap();
            let found = find.find(
                if rtl { "שלום" } else { "alpha" },
                openapp_widget::FindOptions::default(),
            );
            find.highlight_match(
                found
                    .last()
                    .expect("original body/cell native match")
                    .clone(),
            );
        }
        r.h.tick_until_idle();
        assert!(r.area(|a| a.find_cell_band_for_test()).is_some());
        let color = openapp_style::defaults::find_highlight(&theme);
        assert!(fills.records()[since..]
            .iter()
            .any(|fill| fill.color == color && fill.clipped_rect().is_some()));
        r.dump(&format!("{prefix}-cell-find"));
    });
}
#[test]
fn continuous_ltr_light_native_body_cell_spacing() {
    matrix(false, false, false, 1.0);
}
#[test]
fn continuous_rtl_dark_native_body_cell_spacing() {
    matrix(false, true, true, 1.0);
}
#[test]
fn paged_ltr_dark_zoom_native_body_cell_spacing() {
    matrix(true, false, true, 1.25);
}
#[test]
fn paged_rtl_light_zoom_native_body_cell_spacing() {
    matrix(true, true, false, 1.5);
}

struct NativeObject(std::rc::Rc<std::cell::Cell<usize>>);
impl openapp_text::DocObjectRenderer for NativeObject {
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
        assert_eq!(
            (bounds.size.width, bounds.size.height),
            (16.0, 16.0),
            "original full native object slot survives spacing/clip"
        );
        self.0.set(self.0.get() + 1);
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 60, 200)),
        );
    }
}
fn blue_bounds(h: &mut HeadlessHarness<WidgetApp>) -> (usize, usize, usize, usize, usize) {
    let raw = h.framebuffer_rgba();
    let mut min_x = usize::MAX;
    let mut min_y = usize::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut count = 0;
    for y in 0..720 {
        for x in 0..760 {
            let offset = 4 * (y * 760 + x);
            if raw[offset..offset + 4] == [20, 60, 200, 255] {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                count += 1;
            }
        }
    }
    assert!(count > 100, "actual native app-object blue interiors");
    (min_x, min_y, max_x, max_y, count)
}
#[test]
fn native_body_and_imported_cell_objects_move_once_and_repaint_shifted_caret_damage() {
    openapp_widgets_testkit::on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        for in_cell in [false, true] {
            let mut doc = RichDocModel::new();
            doc.insert_text(DocCaret::start(), "body");
            assert!(doc.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(460.0)
                    .with_page_height(440.0)
                    .with_margin_top(24.0)
                    .with_margin_bottom(24.0)
                    .with_margin_left(24.0)
                    .with_margin_right(24.0)
                    .with_column_count(1)
                    .with_column_gap(20.0)
            ));
            if in_cell {
                doc.insert_table_block(
                    DocCaret {
                        block: 0,
                        pos: BytePos(4),
                    },
                    1,
                    1,
                );
                let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
                cell.paras[0].text.insert_object(BytePos(0), Rc::new(()));
                assert!(doc.set_table_cell(1, CellAddr::new(0, 0), cell));
            } else {
                doc.insert_object(DocCaret::start(), Rc::new(()));
            }
            let model = SharedRichDocModel::new(doc);
            let calls = Rc::new(std::cell::Cell::new(0));
            let area = rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .paged(true)
                .page_zoom(1.25)
                .object_renderer(NativeObject(calls.clone()));
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 760.0,
                height: 720.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.tick_until_idle();
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            let mut r = Rig {
                h,
                model,
                handle,
                root,
            };
            if in_cell {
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
                r.home();
            } else {
                let card = r.area(|a| a.paged_page_card_rect_for_test(0).unwrap());
                r.h.click_at(Point::new(card.origin.x + 40.0, card.origin.y + 40.0));
                r.handle.set_caret(DocCaret::start());
                r.h.tick_until_idle();
            }
            let prefix = if in_cell {
                "f4b-native-object-cell"
            } else {
                "f4b-native-object-body"
            };
            let before = blue_bounds(&mut r.h);
            let painted = calls.get();
            r.dump(&format!("{prefix}-zero"));
            r.handle.set_paragraph_spacing(
                ParagraphSpacing::default()
                    .with_before(12.0)
                    .with_after(18.0),
            );
            r.h.tick_until_idle();
            let after = blue_bounds(&mut r.h);
            assert_eq!(
                after.1 - before.1,
                15,
                "physical native object moves exactly12pt*1.25"
            );
            assert_eq!((after.0, after.2), (before.0, before.2));
            assert!(calls.get() > painted);
            r.dump(&format!("{prefix}-spaced"));
            let revision = r.model.revision();
            let visible =
                r.h.focused_caret_visible()
                    .expect("actual focused native blink");
            let mut before_toggle = calls.get();
            for _ in 0..5 {
                before_toggle = calls.get();
                r.h.advance(std::time::Duration::from_millis(300));
                if r.h.focused_caret_visible() != Some(visible) {
                    break;
                }
            }
            assert_ne!(r.h.focused_caret_visible(), Some(visible));
            let damage = r.h.last_damage_rects();
            assert!(!damage.is_empty());
            assert!(
                !r.h.last_frame_was_full_clear(),
                "shifted caret damage uses retained native surface"
            );
            assert!(
                calls.get() > before_toggle,
                "actual shifted narrow damage must admit its original object callback"
            );
            let raw = r.h.framebuffer_rgba();
            let blue_inside = damage
                .iter()
                .flat_map(|rect| {
                    (rect.origin.y.ceil().max(0.0) as usize
                        ..(rect.origin.y + rect.size.height).floor().clamp(0.0, 720.0) as usize)
                        .flat_map(move |y| {
                            (rect.origin.x.ceil().max(0.0) as usize
                                ..(rect.origin.x + rect.size.width).floor().clamp(0.0, 760.0)
                                    as usize)
                                .map(move |x| 4 * (y * 760 + x))
                        })
                })
                .filter(|&i| raw[i..i + 4] == [20, 60, 200, 255])
                .count();
            assert!(
                blue_inside > 4,
                "real app-object blue interiors were repainted INSIDE actual shifted damage"
            );
            assert_eq!(r.model.revision(), revision);
            r.dump(&format!("{prefix}-damage"));
        }
    });
}
