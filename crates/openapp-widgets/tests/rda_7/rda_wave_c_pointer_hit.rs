//! C5 RED-first: the visible corner cursor must agree with the real resize.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::space::{Local, Rect};
use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, DocEmbedRenderer, PageSetup, RichDocModel, SharedRichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
use std::{any::Any, cell::Cell, rc::Rc};
const INK: Color = Color::rgb(20, 160, 90);
struct Embed(Rc<Cell<usize>>);
impl DocEmbedRenderer for Embed {
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        80.0
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(INK));
    }
    fn cursor_at(&self, _: &dyn Any, _: openapp_geo::space::Point<Local>) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }
    fn offers_resize_handles(&self, _: &dyn Any) -> bool {
        true
    }
    fn resize(&self, _: &dyn Any, requested: Size, _: f32) -> Option<Size> {
        self.0.set(self.0.get() + 1);
        Some(requested)
    }
}
#[test]
fn painted_embed_corner_grid_cursor_matches_actual_resize_in_both_modes() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        for paged in [false, true] {
            let mut model = RichDocModel::new();
            model.insert_embed_after(DocCaret::start(), Rc::new(0u8));
            assert!(model.set_embed_display(
                1,
                Some(Size {
                    width: 120.0,
                    height: 80.0
                })
            ));
            assert!(model.set_page_setup(
                PageSetup::default()
                    .with_page_width(300.0)
                    .with_page_height(240.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
            ));
            let count = Rc::new(Cell::new(0));
            let renderer = Embed(count.clone());
            let mut area = rich_doc_area_shared(SharedRichDocModel::new(model))
                .font_size(16.0)
                .embed_renderer(renderer);
            if paged {
                area = area.paged(true).page_zoom(2.0);
            }
            let handle = area.handle();
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 640.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.observe_native_fills(fills.clone());
            h.tick_until_idle();
            assert!(handle.select_block(handle.block_id_for_test(1)));
            h.tick_until_idle();
            openapp_widgets_testkit::dump(&mut h, &format!("rda-wave-c-selected-embed-{paged}"))
                .expect("captured selected embed frame");
            for dx in [-2.0, 0.0, 2.0] {
                for dy in [-2.0, 0.0, 2.0] {
                    let frame = fills
                        .records()
                        .iter()
                        .rev()
                        .find(|f| f.color == INK)
                        .expect("actual painted embed")
                        .rect;
                    let p = Point::new(
                        frame.origin.x + frame.size.width + dx,
                        frame.origin.y + frame.size.height + dy,
                    );
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    h.tick();
                    let cursor = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .last_resolved_cursor();
                    let before = count.get();
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let end = Point::new(p.x + 15.0, p.y + 10.0);
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: end,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: end,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    h.tick_until_idle();
                    assert!(count.get()>before,"precondition: painted corner point actually arms resize, paged={paged},dx={dx},dy={dy}");
                    if cursor != CursorIcon::NwseResize {
                        failures.push(format!(
                            "paged={paged},dx={dx},dy={dy}: cursor={cursor:?}, press resized"
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "corner pointer classification disagrees with actual press:\n{}",
            failures.join("\n")
        );
    });
}

// New cursor-hook behavior is checked with the stage's one combined AP18.
type HitTrace = Rc<std::cell::RefCell<Vec<(&'static str, &'static str)>>>;
struct CursorLayer {
    name: &'static str,
    enabled: Rc<Cell<bool>>,
    trace: HitTrace,
    claim: bool,
    cursor: Option<CursorIcon>,
}
impl openapp_widgets::DocChromeLayer for CursorLayer {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(&self, context: &openapp_widgets::ChromeAnchor) -> Option<Rect<Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(context) = context else {
            return None;
        };
        self.trace.borrow_mut().push(("rect", self.name));
        self.enabled.get().then_some(context.rect)
    }
    fn paint(
        &self,
        _: &mut openapp_paint::LocalPaintScope<'_>,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return;
        };
    }
    fn begin(
        &self,
        request: &openapp_widgets::DocDragRequest,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return false;
        };
        assert_eq!(
            request.target.block_kind,
            if request.target.cell.is_some() {
                openapp_text::DocBlockKind::Table
            } else {
                openapp_text::DocBlockKind::Paragraph
            }
        );
        self.trace.borrow_mut().push(("begin", self.name));
        self.claim
    }
    fn cursor(
        &self,
        _: &openapp_widgets::DocDragRequest,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: Rect<Local>,
    ) -> Option<CursorIcon> {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return None;
        };
        self.trace.borrow_mut().push(("cursor", self.name));
        self.cursor
    }
    fn step(&self, _: openapp_geo::space::Point<Local>) {
        self.trace.borrow_mut().push(("step", self.name));
    }
    fn finish(&self, _: openapp_geo::space::Point<Local>) {
        self.trace.borrow_mut().push(("finish", self.name));
    }
}
#[test]
fn pure_chrome_cursor_and_declined_press_share_prepared_candidates_in_both_contexts() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for paged in [false, true] {
            for cell_edit in [false, true] {
                let mut document = RichDocModel::new();
                if cell_edit {
                    document.insert_table_block(DocCaret::start(), 1, 1);
                } else {
                    document.insert_text(DocCaret::start(), "alpha bravo charlie");
                }
                assert!(document.set_page_setup(
                    PageSetup::default()
                        .with_page_width(300.0)
                        .with_page_height(240.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                ));
                let model = SharedRichDocModel::new(document);
                let before = model.borrow_untracked().full_text();
                let enabled = Rc::new(Cell::new(!cell_edit));
                let trace: HitTrace = Rc::new(std::cell::RefCell::new(Vec::new()));
                let layer = |name, claim, cursor| CursorLayer {
                    name,
                    enabled: enabled.clone(),
                    trace: trace.clone(),
                    claim,
                    cursor,
                };
                let mut area = rich_doc_area_shared(model.clone())
                    .font_size(16.0)
                    .chrome_layer(layer("low", true, Some(CursorIcon::Crosshair)))
                    .chrome_layer(layer("high", false, None));
                if paged {
                    area = area.paged(true).page_zoom(2.0);
                }
                let handle = area.handle();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 700.0,
                    height: 640.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
                let press = if cell_edit {
                    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                    let arena = runtime.arena();
                    let area = (arena.get(root).unwrap() as &dyn Any)
                        .downcast_ref::<openapp_widgets::RichDocArea>()
                        .unwrap();
                    let rect = area
                        .table_cell_rect_for_test(1, 0, 0)
                        .expect("actual native cell placement");
                    Point::new(
                        rect.origin.x + rect.size.width / 2.0,
                        rect.origin.y + rect.size.height / 2.0,
                    )
                } else {
                    let rect = handle.block_rects(model.borrow_untracked().block(0).id())[0].rect;
                    Point::new(rect.origin.x + 15.0, rect.origin.y + rect.size.height / 2.0)
                };
                let down = |pos| {
                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                };
                let up = |pos| {
                    openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                };
                let moved = |pos| {
                    openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                };
                if cell_edit {
                    h.dispatch_event(&down(press));
                    h.dispatch_event(&up(press));
                    h.tick_until_idle();
                    assert_eq!(
                        handle.active_cell(),
                        Some((
                            handle.block_id_for_test(1),
                            openapp_model::CellAddr::new(0, 0)
                        )),
                        "actual live-cell precondition"
                    );
                    enabled.set(true);
                }
                trace.borrow_mut().clear();
                h.dispatch_event(&moved(Point::new(press.x + 1.0, press.y)));
                h.tick_until_idle();
                assert_eq!(
                    h.app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .last_resolved_cursor(),
                    CursorIcon::Crosshair,
                    "pure cursor, paged={paged},cell_edit={cell_edit}"
                );
                assert!(
                    trace.borrow().iter().all(|(phase, _)| *phase != "begin"),
                    "cursor/hover must never probe begin"
                );
                trace.borrow_mut().clear();
                h.dispatch_event(&down(press));
                let begin_positions: Vec<_> = trace
                    .borrow()
                    .iter()
                    .enumerate()
                    .filter_map(|(index, (phase, name))| {
                        (*phase == "begin").then_some((index, *name))
                    })
                    .collect();
                assert_eq!(
                    begin_positions
                        .iter()
                        .map(|(_, name)| *name)
                        .collect::<Vec<_>>(),
                    ["high", "low"],
                    "reverse paint order, decline then claim"
                );
                assert!(
                    trace.borrow()[begin_positions[0].0 + 1..begin_positions[1].0]
                        .iter()
                        .all(|(phase, _)| *phase != "rect"),
                    "a declined begin must reuse the already prepared fallback geometry"
                );
                let end = Point::new(press.x + 12.0, press.y);
                h.dispatch_event(&moved(end));
                h.tick_until_idle();
                assert_eq!(
                    h.app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .last_resolved_cursor(),
                    CursorIcon::Crosshair,
                    "claimed gesture retains the pure cursor"
                );
                h.dispatch_event(&up(end));
                h.tick_until_idle();
                assert!(trace.borrow().contains(&("step", "low")));
                assert!(trace.borrow().contains(&("finish", "low")));
                assert!(!trace.borrow().iter().any(|(phase,name)|*name=="high"&&matches!(*phase,"step"|"finish")),"declined layer owns no gesture");
                assert_eq!(
                    model.borrow_untracked().full_text(),
                    before,
                    "chrome routing does not mutate either text story"
                );
                if cell_edit {
                    assert_eq!(
                        handle.active_cell(),
                        Some((
                            handle.block_id_for_test(1),
                            openapp_model::CellAddr::new(0, 0)
                        )),
                        "claim preserves cell-edit containment"
                    );
                }
            }
        }
    });
}

#[test]
fn live_cell_hover_refreshes_without_changing_the_editing_session() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for paged in [false, true] {
            let mut document = RichDocModel::new();
            document.insert_table_block(DocCaret::start(), 1, 1);
            assert!(document.set_page_setup(
                PageSetup::default()
                    .with_page_width(300.0)
                    .with_page_height(240.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
            ));
            let model = SharedRichDocModel::new(document);
            let reporter = openapp_widgets::DocHoverReporter::new();
            let mut area = rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .with_hover_reporter(reporter.clone());
            if paged {
                area = area.paged(true).page_zoom(2.0);
            }
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 640.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            let press = {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let area = (arena.get(root).unwrap() as &dyn Any)
                    .downcast_ref::<openapp_widgets::RichDocArea>()
                    .unwrap();
                let rect = area
                    .table_cell_rect_for_test(1, 0, 0)
                    .expect("native cell slot");
                Point::new(
                    rect.origin.x + rect.size.width / 2.0,
                    rect.origin.y + rect.size.height / 2.0,
                )
            };
            let moved = |pos| {
                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            };
            h.dispatch_event(&moved(press));
            h.tick_until_idle();
            let initial = reporter
                .target()
                .expect("control: actual reporter mounted and publishing before TEXT mode");
            assert_eq!((initial.pos.x, initial.pos.y), (press.x, press.y));
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick_until_idle();
            let active = Some((
                handle.block_id_for_test(1),
                openapp_model::CellAddr::new(0, 0),
            ));
            assert_eq!(handle.active_cell(), active, "actual TEXT precondition");
            let parked = handle.caret();
            let version = model.borrow_untracked().version();
            for dx in [8.0, 14.0] {
                let point = Point::new(press.x + dx, press.y);
                h.dispatch_event(&moved(point));
                h.tick_until_idle();
                assert_eq!(handle.active_cell(), active);
                assert_eq!(handle.caret(), parked);
                assert_eq!(
                    model.borrow_untracked().version(),
                    version,
                    "pure hover leaves the document unchanged"
                );
                let target = reporter
                    .target()
                    .expect("live-cell pointer remains over the mounted document");
                assert_eq!(target.cell, Some(openapp_model::CellAddr::new(0, 0)));
                assert_eq!(
                    (target.pos.x, target.pos.y),
                    (point.x, point.y),
                    "live-cell hover must refresh its pure classification, paged={paged}"
                );
            }
        }
    });
}
