//! Optional evidence exporter invoked by an existing meaningful interaction test.
//! No test registration, fixture-only private helpers, no golden writes.
use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Insets, LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, Key};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::{cell::Cell, fs, io::Write, path::Path, rc::Rc};
type Harness = HeadlessHarness<WidgetApp>;
fn mount(
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
    size: Size,
    dark: bool,
    direction: LayoutDirection,
) -> Harness {
    let theme = if dark { Theme::dark() } else { Theme::light() };
    let app = WidgetApp::new_once(move || WidgetApp::root(build())).theme(Signal::new(theme));
    let mut h = Harness::new(app, size);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, direction);
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn id(h: &mut Harness, label: &str) -> WidgetId {
    h.find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .expect("fixture label")
        .widget_id()
        .expect("real arena widget")
}
fn runtime(h: &mut Harness) -> &mut openapp_widget::Runtime {
    let window = h.app().primary_window();
    h.app_mut()
        .runtime_mut(window)
        .expect("fixture receiving window")
}
fn committed_bounds(h: &mut Harness, owner: WidgetId) -> SpaceRect<Committed> {
    runtime(h)
        .bounds_for_test_support()
        .get(owner)
        .expect("live owner committed allocation")
}
// These fixtures install no scale/rotation. Use both actual owner publications
// to transport a point; never assume that a committed carrier is native Window.
fn translation_only_owner_point(
    h: &mut Harness,
    owner: WidgetId,
    point: SpacePoint<Committed>,
) -> Point {
    let committed = committed_bounds(h, owner);
    let window = h
        .widget_bounds(owner)
        .expect("live owner window allocation");
    assert_eq!(
        committed.size, window.size,
        "fixture adapter requires translation-only owner mapping"
    );
    Point::new(
        window.origin.x + (point.x - committed.origin.x),
        window.origin.y + (point.y - committed.origin.y),
    )
}
fn center(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}
fn save(root: &Path, name: &str, h: &mut Harness, observation: &str) {
    // This is the existing harness's actual rendered framebuffer, not a
    // second layout/prepare call or a text-filtered painter reconstruction.
    let (width, height) = h.physical_size();
    let pixels = h.framebuffer_rgba();
    assert_eq!(pixels.len(), width as usize * height as usize * 4);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("{name}.rgba")))
        .unwrap();
    file.write_all(&pixels).unwrap();
    let mut meta = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("{name}.txt")))
        .unwrap();
    writeln!(
        meta,
        "width={width}\nheight={height}\nformat=RGBA8888\n{observation}"
    )
    .unwrap();
}
fn offset(widget: impl Widget + 'static, width: f32, height: f32) -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::column()
            .width(width)
            .height(height)
            .padding(Insets::uniform(24.0))
            .child(widget),
    )
}
fn split(root: &Path, dark: bool, direction: LayoutDirection) {
    let fraction = Signal::new(vec![0.35, 1.0 - (0.35)]);
    let value = fraction.clone();
    let scroll = openapp_widgets::ScrollController::new();
    let scroller = scroll.clone();
    let mut h = mount(
        move || {
            Box::new(
                openapp_widgets::scroll_area(
                    openapp_widgets::column()
                        .child(openapp_widgets::spacer_of(140.0))
                        .child(
                            openapp_widgets::row()
                                .child(openapp_widgets::spacer_of(44.0))
                                .child(
                                    openapp_widgets::Splitter::new_boxed(vec![
                                        (openapp_widgets::text("Leading pane")
                                            .accessibility_label("capture-leading"))
                                        .into_boxed_widget(),
                                        (openapp_widgets::text("Trailing pane"))
                                            .into_boxed_widget(),
                                    ])
                                    .sizes(value)
                                    .width(380.0)
                                    .height(140.0),
                                ),
                        )
                        .child(openapp_widgets::spacer_of(500.0)),
                )
                .with_controller(scroller),
            )
        },
        Size {
            width: 520.0,
            height: 300.0,
        },
        dark,
        direction,
    );
    scroll.scroll_to(SpacePoint::new(0.0, 100.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let leading = id(&mut h, "capture-leading");
    // Committed boxes deliberately remain in content coordinates; the known
    // scroll displacement converts the observed pane seam into this gesture.
    let rect = committed_bounds(&mut h, leading);
    let x = if direction.is_rtl() {
        rect.origin.x
    } else {
        rect.origin.x + rect.size.width
    };
    let from = Point::new(
        x,
        rect.origin.y + rect.size.height * 0.5 - scroll.offset_signal().peek().y,
    );
    assert!(from.x > 24.0 && from.y > 0.0 && from.y < 300.0);
    save(
        root,
        "split-rest",
        &mut h,
        &format!("fraction={} seam={from:?}", fraction.peek()[0]),
    );
    let before = fraction.peek()[0];
    let _ = h.drag(from, Point::new(from.x + 28.0, from.y), 3);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        (fraction.peek()[0] - before).abs() > 0.02,
        "real scrolled seam must move"
    );
    save(
        root,
        "split-driven",
        &mut h,
        &format!("fraction={} seam_start={from:?}", fraction.peek()[0]),
    );
}
fn range(root: &Path, dark: bool, direction: LayoutDirection) {
    let pair = Signal::new((0.3, 0.8));
    let value = pair.clone();
    let mut h = mount(
        move || {
            offset(
                openapp_widgets::range_slider(value)
                    .width(320.0)
                    .height(44.0)
                    .accessibility_label("capture-range"),
                440.0,
                140.0,
            )
        },
        Size {
            width: 440.0,
            height: 140.0,
        },
        dark,
        direction,
    );
    let widget = id(&mut h, "capture-range");
    let rect = h.widget_bounds(widget).unwrap();
    save(
        root,
        "range-rest",
        &mut h,
        &format!("value={:?} rect={rect:?}", pair.peek()),
    );
    let x = if direction.is_rtl() { 0.8 } else { 0.2 };
    let _ = h.click_at(Point::new(
        rect.origin.x + rect.size.width * x,
        center(rect).y,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!((pair.peek().0 - 0.3).abs() > 0.02);
    assert_eq!(pair.peek().1, 0.8);
    save(
        root,
        "range-driven",
        &mut h,
        &format!("value={:?}", pair.peek()),
    );
}
fn toolbar(root: &Path, dark: bool, direction: LayoutDirection) {
    let mut h = mount(
        || {
            let mut bar = openapp_widgets::toolbar()
                .width(150.0)
                .collapse_priority(openapp_widgets::CollapsePriority::RightToLeft);
            for label in ["Alpha", "Bold", "Superscript", "Italic"] {
                bar = bar.child_with_popup_builder(openapp_widgets::button(label), move || {
                    Box::new(openapp_widgets::button(label))
                });
            }
            offset(bar, 320.0, 140.0)
        },
        Size {
            width: 320.0,
            height: 140.0,
        },
        dark,
        direction,
    );
    let (toolbar_id, chip) = {
        let rt = runtime(&mut h);
        rt.descendants(rt.root().unwrap())
            .into_iter()
            .find_map(|id| {
                let arena = rt.arena();
                let chip = (arena.get(id)? as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::Toolbar>()?
                    .overflow_chip_rect_for_test()?;
                Some((id, chip))
            })
            .expect("actual overflow pill must exist")
    };
    save(root, "toolbar-rest", &mut h, &format!("pill={chip:?}"));
    let hover = translation_only_owner_point(
        &mut h,
        toolbar_id,
        SpacePoint::new(
            chip.origin.x + chip.size.width * 0.5,
            chip.origin.y + chip.size.height * 0.5,
        ),
    );
    let _ = h.mouse_move(hover);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    save(
        root,
        "toolbar-driven",
        &mut h,
        &format!("hover={hover:?} pill={chip:?}"),
    );
}
fn actions(root: &Path, dark: bool, direction: LayoutDirection) {
    let date = Signal::new(openapp_widgets::DateTime::new(
        openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
        openapp_widgets::Time::from_hms(10, 30, 0),
    ));
    let message = Signal::new("Unsaved changes".to_owned());
    let text = message.clone();
    let pressed = Rc::new(Cell::new(0));
    let count = pressed.clone();
    let mut h = mount(
        move || {
            let banner = openapp_widgets::notification_banner(text.clone())
                .action("Review")
                .width(400.0);
            banner.action_activated().listen(move |_| {
                count.set(count.get() + 1);
                text.set("Action handled".to_owned());
            });
            offset(
                openapp_widgets::column()
                    .child(
                        openapp_widgets::date_time_picker(date)
                            .width(320.0)
                            .height(40.0),
                    )
                    .child(banner),
                500.0,
                220.0,
            )
        },
        Size {
            width: 500.0,
            height: 220.0,
        },
        dark,
        direction,
    );
    save(
        root,
        "actions-rest",
        &mut h,
        "date=2026-01-15T10:30:00 action_count=0",
    );
    // Observe the unique painted pill inside the actual Banner owner, and
    // independently identify its six-glyph Review caption. Draw order alone
    // cannot identify a specific action in a composite capture fixture.
    let (banner_id, action_committed, pill, caption) = {
        use openapp_paint::test_support::mock::{MockPainter, PaintCall};
        let rt = runtime(&mut h);
        let owners = rt
            .descendants(rt.root().unwrap())
            .into_iter()
            .filter(|id| {
                rt.arena()
                    .get(*id)
                    .unwrap()
                    .type_name()
                    .ends_with("NotificationBanner")
            })
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 1, "one actual Review action owner");
        let owner = owners[0];
        let bounds = rt
            .bounds_for_test_support()
            .get(owner)
            .expect("laid out Banner");
        let mut paint = MockPainter::new();
        assert!(rt.mark_root_paint_dirty_window_scoped());
        rt.paint(&mut paint);
        let pills = paint
            .calls
            .iter()
            .filter_map(|call| match call {
                PaintCall::FillRrect { rect, .. }
                    if rect.size.width > 0.0
                        && rect.size.width < bounds.size.width
                        && rect.origin.x >= bounds.origin.x
                        && rect.origin.y >= bounds.origin.y
                        && rect.origin.x + rect.size.width
                            <= bounds.origin.x + bounds.size.width
                        && rect.origin.y + rect.size.height
                            <= bounds.origin.y + bounds.size.height =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            pills.len(),
            1,
            "unique actual action pill inside Banner {bounds:?}; candidates={pills:?}"
        );
        let pill = pills[0];
        let captions = paint
            .paragraph_records
            .iter()
            .filter(|record| {
                let ink = record.ink_bounds;
                let center = SpacePoint::<Committed>::new(
                    record.origin.x + ink.origin.x + ink.size.width * 0.5,
                    record.origin.y + ink.origin.y + ink.size.height * 0.5,
                );
                record.glyph_count == "Review".chars().count() as u32 && pill.contains(center)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            captions.len(),
            1,
            "pill must contain precisely the Review caption, not the last arbitrary paragraph"
        );
        (
            owner,
            SpacePoint::<Committed>::new(
                pill.origin.x + pill.size.width * 0.5,
                pill.origin.y + pill.size.height * 0.5,
            ),
            pill,
            format!("{:?}", captions[0]),
        )
    };
    let action = translation_only_owner_point(&mut h, banner_id, action_committed);
    let chain = h.hit_chain(action);
    assert!(
        chain.iter().any(|entry| entry.widget == banner_id),
        "actual Review pill must hit its Banner owner: {chain:?}"
    );
    let _ = h.click_at(action);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    save(
        root,
        "banner-driven",
        &mut h,
        &format!(
            "action_count={} click={action:?} pill={pill:?} caption={caption} message={:?}",
            pressed.get(),
            message.peek()
        ),
    );
    assert_eq!(
        pressed.get(),
        1,
        "actual painted Review action must fire exactly once"
    );
    let date_id = {
        let rt = runtime(&mut h);
        rt.descendants(rt.root().unwrap())
            .into_iter()
            .find(|id| {
                rt.arena()
                    .get(*id)
                    .unwrap()
                    .type_name()
                    .ends_with("DatePicker")
            })
            .unwrap()
    };
    let rect = h.widget_bounds(date_id).unwrap();
    let _ = h.click_at(center(rect));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(runtime(&mut h).popup_stack_depth(), 1);
    save(
        root,
        "date-driven",
        &mut h,
        &format!("date_half={rect:?} popup_depth=1"),
    );
}
fn grid(root: &Path, dark: bool, direction: LayoutDirection) {
    use openapp_grid::engine::Selection2D;
    use openapp_model::CellAddr;
    let selected = Signal::new(Selection2D::default());
    selected.update(|s| s.click(CellAddr { row: 1, col: 1 }));
    let mut h = mount(
        move || {
            offset(
                crate::style_support::roster::sweep_sheet()
                    .selection(selected)
                    .width(400.0)
                    .height(200.0),
                480.0,
                280.0,
            )
        },
        Size {
            width: 480.0,
            height: 280.0,
        },
        dark,
        direction,
    );
    let sheet = {
        let rt = runtime(&mut h);
        rt.descendants(rt.root().unwrap())
            .into_iter()
            .find(|id| {
                rt.arena()
                    .get(*id)
                    .unwrap()
                    .type_name()
                    .ends_with("SheetView")
            })
            .unwrap()
    };
    let rect = h.widget_bounds(sheet).unwrap();
    let cell = {
        let rt = runtime(&mut h);
        let grids = rt.arena().get(sheet).unwrap().accessibility_grids();
        let item = grids
            .into_iter()
            .flat_map(|(_, grid)| grid.rows)
            .flat_map(|row| row.cells.items)
            .find(|item| {
                item.node.role == openapp_a11y::AxRole::Cell
                    && item.node.state.row_index == Some(1)
                    && item.node.state.col_index == Some(1)
            })
            .and_then(|item| item.rect)
            .expect("actual cell (1,1)");
        Rect::new(
            rect.origin.x + item[0],
            rect.origin.y + item[1],
            item[2],
            item[3],
        )
    };
    let _ = h.click_at(center(cell));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    save(
        root,
        "grid-rest",
        &mut h,
        &format!("sheet={rect:?} selected_cell={cell:?}"),
    );
    let _ = h.press_key(Key::F2);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let field = h.focused_widget().expect("cell editor must focus");
    assert_ne!(field, sheet);
    let rect = h.widget_bounds(field).expect("actual field rectangle");
    assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
    assert_eq!(rect, cell, "focused editor fills the actual selected cell");
    save(
        root,
        "grid-driven",
        &mut h,
        &format!("focused_editor={field:?} bounds={rect:?} actual_cell={cell:?}"),
    );
}
fn rich(root: &Path, dark: bool, direction: LayoutDirection) {
    let mut h = mount(
        || {
            let mut model = openapp_text::RichDocModel::new();
            assert!(model.set_page_setup(
                (openapp_text::PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(400.0)
                    .with_page_height(260.0)
                    .with_margin_top(20.0)
                    .with_margin_right(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_column_count(1)
                    .with_column_gap(24.0)
            ));
            let text = (0..40)
                .map(|i| format!("Line segment number {i} wraps across the column. "))
                .collect::<String>();
            model.push_paragraph(&text, openapp_text::RichStyle::plain());
            offset(
                openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                    .paged(true)
                    .width(460.0)
                    .height(670.0),
                520.0,
                740.0,
            )
        },
        Size {
            width: 520.0,
            height: 740.0,
        },
        dark,
        direction,
    );
    let area_id = {
        let rt = runtime(&mut h);
        rt.descendants(rt.root().unwrap())
            .into_iter()
            .find(|id| {
                rt.arena()
                    .get(*id)
                    .unwrap()
                    .type_name()
                    .ends_with("RichDocArea")
            })
            .unwrap()
    };
    let click_committed = {
        let rt = runtime(&mut h);
        let arena = rt.arena();
        let area = (arena.get(area_id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .unwrap();
        let fragments = area.probe_paged_block_fragments(0);
        let tail = fragments
            .iter()
            .find(|f| f.page == 1)
            .expect("split paragraph reaches second page");
        SpacePoint::<Committed>::new(
            tail.paint_origin.x + 8.0,
            tail.clip_top_window + tail.clip_height * 0.5,
        )
    };
    let click = translation_only_owner_point(&mut h, area_id, click_committed);
    save(
        root,
        "rich-rest",
        &mut h,
        &format!("page_two_click={click:?}"),
    );
    let _ = h.click_at(click);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (caret, card) = {
        let rt = runtime(&mut h);
        let arena = rt.arena();
        let area = (arena.get(area_id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .unwrap();
        assert_eq!(area.probe().doc_caret().block, 0);
        (
            area.probe().caret_local_rect().expect("prepared caret"),
            area.paged_page_card_rect_for_test(1).unwrap(),
        )
    };
    let area = committed_bounds(&mut h, area_id);
    let caret_y = area.origin.y + caret.origin.y;
    assert!(
        caret_y >= card.origin.y && caret_y < card.origin.y + card.size.height,
        "caret occupies second-page fragment"
    );
    save(
        root,
        "rich-driven",
        &mut h,
        &format!("caret_local={caret:?} second_page={card:?}"),
    );
}
pub(crate) fn capture_if_requested() {
    crate::w601602_tab_capture_support::capture_if_requested();
    supplemental_if_requested();
    let Some(output) = std::env::var_os("OPENAPP_W601602_CAPTURE_DIR") else {
        return;
    };
    let output = std::path::PathBuf::from(output);
    for dark in [false, true] {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let root = output.join(format!(
                "{}-{}",
                if dark { "dark" } else { "light" },
                if direction.is_rtl() { "rtl" } else { "ltr" }
            ));
            fs::create_dir_all(&root).unwrap();
            split(&root, dark, direction);
            range(&root, dark, direction);
            toolbar(&root, dark, direction);
            actions(&root, dark, direction);
            grid(&root, dark, direction);
            rich(&root, dark, direction);
        }
    }
}

// Supplemental states are deliberately a separate evidence population: none
// has a historical G0/G1 image merely because the fixed 52-scene set exists.
fn supplemental_pair(
    root: &Path,
    label: &str,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
    change: impl FnOnce(),
    dark: bool,
    direction: LayoutDirection,
    size: Size,
) {
    let mut h = mount(build, size, dark, direction);
    save(
        root,
        &format!("{label}-rest"),
        &mut h,
        "state=initial; source=current G2 only",
    );
    let rest_pixels = h.framebuffer_rgba();
    change();
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // tick_n advances no synthetic time. Finish the150ms selection track
    // deterministically without wall-clock sleeps, identically in G1/G2.
    let start = h.now();
    let elapsed = std::time::Duration::from_millis(500);
    let _ = h.advance(elapsed);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.now().duration_since(start), elapsed);
    assert!(
        h.framebuffer_rgba() != rest_pixels,
        "{label}: driven state must change actual pixels after deterministic time advancement"
    );
    save(
        root,
        &format!("{label}-driven"),
        &mut h,
        "state=model-change; source=current G2 only",
    );
}
fn supplemental(root: &Path, dark: bool, direction: LayoutDirection) {
    use openapp_widgets::*;
    let size = Size {
        width: 480.0,
        height: 260.0,
    };
    let selected = Signal::new(0u8);
    let next = selected.clone();
    supplemental_pair(
        root,
        "radio",
        move || {
            offset(
                radio_group(selected)
                    .option(0u8, "Small")
                    .option(1u8, "A longer label")
                    .option(2u8, "Last")
                    .width(380.0),
                size.width,
                size.height,
            )
        },
        move || next.set(2),
        dark,
        direction,
        size,
    );
    let selected = Signal::new(0u8);
    let next = selected.clone();
    supplemental_pair(
        root,
        "segmented",
        move || {
            offset(
                segmented_control(selected)
                    .segment(0u8, "One")
                    .segment(1u8, "Longer two")
                    .segment(2u8, "Three")
                    .width(380.0),
                size.width,
                size.height,
            )
        },
        move || next.set(2),
        dark,
        direction,
        size,
    );
    let time = Signal::new(Time::from_hms(10, 30, 15));
    let next = time.clone();
    supplemental_pair(
        root,
        "time",
        move || {
            offset(
                time_picker(time).seconds(true).width(340.0),
                size.width,
                size.height,
            )
        },
        move || next.set(Time::from_hms(23, 59, 47)),
        dark,
        direction,
        size,
    );
    let number = Signal::new(Some(12.5f64));
    let next = number.clone();
    supplemental_pair(
        root,
        "number",
        move || {
            offset(
                number_field(number)
                    .show_steppers(true)
                    .step(0.5)
                    .width(340.0),
                size.width,
                size.height,
            )
        },
        move || next.set(Some(-1234.5)),
        dark,
        direction,
        size,
    );
    let date = Signal::new(CalendarDate::from_ymd(2026, 1, 15));
    let next = date.clone();
    let calendar_size = Size {
        width: 480.0,
        height: 420.0,
    };
    supplemental_pair(
        root,
        "calendar",
        move || {
            offset(
                calendar_view(date).width(380.0).height(320.0),
                calendar_size.width,
                calendar_size.height,
            )
        },
        move || next.set(CalendarDate::from_ymd(2026, 1, 25)),
        dark,
        direction,
        calendar_size,
    );
    let color = Signal::new(openapp_paint::Color::rgba(220, 60, 30, 190));
    let next = color.clone();
    supplemental_pair(
        root,
        "color",
        move || {
            offset(
                color_picker(color).alpha(true).width(350.0).height(230.0),
                480.0,
                320.0,
            )
        },
        move || next.set(openapp_paint::Color::rgba(20, 110, 210, 90)),
        dark,
        direction,
        Size {
            width: 480.0,
            height: 320.0,
        },
    );
    let path = Signal::new(vec![
        "Home".to_owned(),
        "Documents".to_owned(),
        "Draft".to_owned(),
    ]);
    let next = path.clone();
    supplemental_pair(
        root,
        "breadcrumb",
        move || {
            offset(
                breadcrumb(path, |s: &String| s.clone())
                    .collapse_threshold(2)
                    .width(380.0),
                size.width,
                size.height,
            )
        },
        move || {
            next.set(vec![
                "Home".to_owned(),
                "Projects".to_owned(),
                "OpenApp".to_owned(),
                "Final".to_owned(),
            ])
        },
        dark,
        direction,
        size,
    );
    let expanded = Signal::new(false);
    let next = expanded.clone();
    supplemental_pair(
        root,
        "disclosure",
        move || {
            offset(
                disclosure_group("Details", expanded)
                    .animate(false)
                    .body(text("Expanded body with a longer sentence."))
                    .width(380.0),
                size.width,
                size.height,
            )
        },
        move || next.set(true),
        dark,
        direction,
        size,
    );
    let selected = Signal::new(openapp_model::Selection::single(0usize));
    let next = selected.clone();
    supplemental_pair(
        root,
        "table",
        move || {
            offset(
                table_view(crate::style_support::roster::sweep_table_filled())
                    .selection(selected, |row| row.index())
                    .cell_template(|_, col, _| {
                        text(if col.0 == 0 { "Alpha" } else { "Longer beta" })
                    })
                    .width(380.0)
                    .height(180.0),
                size.width,
                size.height,
            )
        },
        move || next.set(openapp_model::Selection::single(2usize)),
        dark,
        direction,
        size,
    );
    supplemental_native_overlay(root, dark, direction);
}
thread_local! {
    static CAPTURE_OVERLAY_OWNER: Cell<Option<(openapp_platform::WindowId, WidgetId)>> = const { Cell::new(None) };
}
fn capture_native_overlay(ctx: &mut openapp_widget::NativeOverlayCtx<'_>) {
    let Some((window, owner)) = CAPTURE_OVERLAY_OWNER.with(Cell::get) else {
        return;
    };
    assert_eq!(
        ctx.window_id(),
        window,
        "native overlay keeps the actual receiving window"
    );
    let r = ctx
        .widget_bounds(owner)
        .expect("mapped native overlay owner");
    ctx.fill_rrect(
        Rect::new(r.origin.x + 3.0, r.origin.y + 4.0, 37.0, 13.0),
        3.0,
        openapp_paint::Color::rgba(220, 30, 180, 230),
    );
}
fn supplemental_native_overlay(root: &Path, dark: bool, direction: LayoutDirection) {
    type Callback = for<'a> fn(&mut openapp_widget::NativeOverlayCtx<'a>);
    struct Restore(Option<Callback>);
    impl Drop for Restore {
        fn drop(&mut self) {
            openapp_widget::clear_devtools_overlay_paint_callback();
            CAPTURE_OVERLAY_OWNER.with(|owner| owner.set(None));
            if let Some(old) = self.0 {
                openapp_widget::set_devtools_overlay_paint_callback(old);
            }
        }
    }
    let restore = Restore(openapp_widget::set_devtools_overlay_paint_callback(
        capture_native_overlay,
    ));
    openapp_widget::clear_devtools_overlay_paint_callback();
    let mut h = mount(
        || {
            offset(
                openapp_widgets::button("Mapped overlay owner")
                    .accessibility_label("capture-overlay-owner")
                    .width(220.0),
                400.0,
                160.0,
            )
        },
        Size {
            width: 400.0,
            height: 160.0,
        },
        dark,
        direction,
    );
    save(root, "native-overlay-rest", &mut h, "callback=disabled");
    let owner = id(&mut h, "capture-overlay-owner");
    CAPTURE_OVERLAY_OWNER.with(|slot| slot.set(Some((h.app().primary_window(), owner))));
    openapp_widget::set_devtools_overlay_paint_callback(capture_native_overlay);
    assert!(runtime(&mut h).mark_root_paint_dirty_window_scoped());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let start = h.now();
    let elapsed = std::time::Duration::from_millis(500);
    let _ = h.advance(elapsed);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.now().duration_since(start), elapsed);
    save(
        root,
        "native-overlay-driven",
        &mut h,
        "callback=enabled; actual mapped native owner",
    );
    drop(restore);
}
fn supplemental_if_requested() {
    let Some(output) = std::env::var_os("OPENAPP_W601602_SUPPLEMENTAL_CAPTURE_DIR") else {
        return;
    };
    let output = std::path::PathBuf::from(output);
    for dark in [false, true] {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let root = output.join(format!(
                "{}-{}",
                if dark { "dark" } else { "light" },
                if direction.is_rtl() { "rtl" } else { "ltr" }
            ));
            fs::create_dir_all(&root).unwrap();
            supplemental(&root, dark, direction);
        }
    }
}
