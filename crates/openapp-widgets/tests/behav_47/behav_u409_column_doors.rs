//! U4-9 — mounted column viewports, local AX sets, and offered height.
#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_model::{MapTreeModel, Selection};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable as _, Theme};
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::{column_view, Accessible as _, TreeCell};
use openapp_widgets_testkit::{main_runtime, on_main, MountSpec};

const VIEW: Size = Size {
    width: 500.0,
    height: 200.0,
};

fn model() -> MapTreeModel<u32, String> {
    let mut m = MapTreeModel::new(0, "root".to_owned());
    // Both first and second columns overflow, with unequal totals to expose
    // a flattened AX position/size and a wheel sent to the wrong viewport.
    for i in 1..=40 {
        m.insert_child(0, i, format!("A{i}")).unwrap();
    }
    for i in 1..=30 {
        m.insert_child(1, 100 + i, format!("B{i}")).unwrap();
    }
    m
}

fn mount(
    direction: LayoutDirection,
    theme: Theme,
) -> (HeadlessHarness<WidgetApp>, Signal<Selection<u32>>) {
    mount_with_hover(direction, theme, None)
}

fn mount_with_hover(
    direction: LayoutDirection,
    theme: Theme,
    hover: Option<Style>,
) -> (HeadlessHarness<WidgetApp>, Signal<Selection<u32>>) {
    let selected = Signal::new(Selection::single(1));
    let s = selected.clone();
    let app = WidgetApp::new_once(move || {
        let view = column_view(model(), TreeCell::display)
            .selection(s)
            .accessibility_label("Columns")
            .width(VIEW.width)
            .height(VIEW.height);
        WidgetApp::root(match hover {
            Some(style) => view.hover_style(style),
            None => view,
        })
    })
    .theme(Signal::new(theme));
    let mut h = MountSpec::new(VIEW).unpainted().install(app);
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    for _ in 0..3 {
        h.tick();
    }
    (h, selected)
}

fn bounds(h: &HeadlessHarness<WidgetApp>, label: &str) -> Rect {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.announced_label.as_deref() == Some(label))
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("published bounds for {label}"))
}

fn evidence(h: &mut HeadlessHarness<WidgetApp>, tag: &str) {
    // Runtime output is outside tracked reports; delivery copies follow LOOK.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/u4-9")
        .join(tag);
    let dump = openapp_widgets_testkit::dump::dump_with_traces(h, &path, None)
        .expect("captured frame/layout/AX");
    println!("U409_LOOK {} {:?}", dump.directory.display(), dump.hashes);
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=a wheel over the second populated column changes only that column's row positions, in both directions and themes
#[test]
fn a_wheel_moves_only_the_column_under_the_pointer() {
    on_main(|| {
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let (mut h, _) = mount(direction, theme.clone());
                let a = bounds(&h, "A1");
                let b = bounds(&h, "B1");
                let point = Point::new(
                    b.origin.x + b.size.width * 0.5,
                    b.origin.y + b.size.height * 0.5,
                );
                h.mouse_move(point);
                evidence(&mut h, &format!("{mode}-{direction:?}-before"));
                let mut moved = false;
                for dy in [-90.0, 90.0, 90.0] {
                    h.scroll_at(point, 0.0, dy);
                    h.tick();
                    h.tick();
                    let now_a = bounds(&h, "A1");
                    assert_eq!(
                        now_a.origin.y, a.origin.y,
                        "{direction:?}: wheel over B moved column A"
                    );
                    let now_b = h
                        .ax_hits()
                        .into_iter()
                        .find(|hit| hit.announced_label.as_deref() == Some("B1"))
                        .and_then(|hit| hit.bounds);
                    moved |= now_b.is_none_or(|rect| (rect.origin.y - b.origin.y).abs() > 0.5);
                }
                assert!(
                    moved,
                    "[U4-9] {direction:?}: wheel over column B moved no B row"
                );
                evidence(&mut h, &format!("{mode}-{direction:?}-scrolled"));
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-AX × L6; kind=behavioural-matrix; mechanism=published TreeItems announce position and total within their own column, and an inbound AX Click selects the key that item names
#[test]
fn ax_positions_and_totals_belong_to_each_column() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, selected) = mount(direction, Theme::light());
            let update = main_runtime(&h).publish_full_ax_tree().into_accesskit();
            // AccessKit stores zero-based positions; native adapters add one for AT.
            for (label, position, total) in
                [("A1", 0, 40), ("A3", 2, 40), ("B1", 0, 30), ("B3", 2, 30)]
            {
                let (_, node) = update
                    .nodes
                    .iter()
                    .find(|(_, node)| {
                        node.label() == Some(label) && node.position_in_set().is_some()
                    })
                    .unwrap_or_else(|| panic!("published stamped item {label}"));
                assert_eq!(
                    node.position_in_set(),
                    Some(position),
                    "[U4-9] {direction:?}/{label}: position is flattened across columns"
                );
                assert_eq!(
                    node.size_of_set(),
                    Some(total),
                    "[U4-9] {direction:?}/{label}: total includes other columns"
                );
            }
            h.ax_press("B3").expect("published B3 accepts Click");
            assert_eq!(
                selected.peek().first(),
                Some(&103),
                "the published B3 key selects B3"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-SCROLL × L6; kind=behavioural-matrix; mechanism=an unsized ColumnView inside a fixed-height flex column accepts its offered height, and its vertical content overflows inside the column rather than sizing the parent
#[test]
fn an_unsized_column_view_accepts_a_flex_parents_height() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let app = WidgetApp::new_once(|| {
                WidgetApp::root(
                    openapp_widgets::column()
                        .width(VIEW.width)
                        .height(VIEW.height)
                        .child(
                            column_view(model(), TreeCell::display)
                                .selection(Signal::new(Selection::single(1)))
                                .accessibility_label("Columns"),
                        ),
                )
            });
            let mut h = MountSpec::new(VIEW).unpainted().install(app);
            let window = h.window_id();
            h.app_mut().set_layout_direction(window, direction);
            for _ in 0..3 {
                h.tick();
            }
            let hit = h
                .find(openapp_platform::query::Query::label("Columns"))
                .unique_ax()
                .expect("named ColumnView");
            let id = hit.widget_id().expect("real ColumnView node");
            let allocation = main_runtime(&h)
                .native_allocation_for_test(id)
                .expect("full allocation");
            assert_eq!(
                allocation.size.height, VIEW.height,
                "[U4-9] {direction:?}: tallest-column extent escaped the offered height"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=scroll under a still pointer updates the item wash to the row now under it; moving into the empty tail clears that wash exactly like leaving the whole view
#[test]
fn scroll_rehits_a_still_pointer_and_empty_tail_clears_the_wash() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let marker =
                Style::default().with_background(openapp_paint::Color::rgba(227, 19, 173, 255));
            let (mut h, _) = mount_with_hover(direction, Theme::light(), Some(marker));
            let row = bounds(&h, "B1");
            let point = Point::new(
                row.origin.x + row.size.width * 0.5,
                row.origin.y + row.size.height * 0.5,
            );
            // Away from the label, disclosure, separator and runtime thumb.
            let sample = Point::new(point.x + 35.0, point.y);
            let rest = h.snapshot().pixel_logical(sample.x, sample.y);
            h.mouse_move(point);
            h.tick();
            let hover = h.snapshot().pixel_logical(sample.x, sample.y);
            assert_ne!(
                hover, rest,
                "precondition: the declared hover surface changes real row pixels"
            );
            let before = bounds(&h, "B1").origin.y;
            let mut moved = false;
            for dy in [-60.0, 60.0, 60.0] {
                h.scroll_at(point, 0.0, dy);
                h.tick();
                h.tick();
                let first = h
                    .ax_hits()
                    .into_iter()
                    .find(|hit| hit.announced_label.as_deref() == Some("B1"))
                    .and_then(|hit| hit.bounds);
                if first.is_none_or(|rect| (rect.origin.y - before).abs() > 0.5) {
                    moved = true;
                    break;
                }
            }
            assert!(
                moved,
                "[U4-9] {direction:?}: still-pointer premise needs a real vertical scroll"
            );
            assert_eq!(
                h.snapshot().pixel_logical(sample.x, sample.y),
                hover,
                "[U4-9] {direction:?}: scrolling left the wash on the old item"
            );
            // Empty band beyond two columns, mirrored with the declared direction.
            let empty = Point::new(if direction.is_rtl() { 50.0 } else { 450.0 }, point.y);
            h.mouse_move(empty);
            h.tick();
            let tail = h.snapshot().pixel_logical(sample.x, sample.y);
            assert_ne!(tail, hover, "the empty tail clears the previous row wash");
            // An outside point goes to no item host; its frame must give the same
            // row pixels as an in-view gap. No theme color is pinned.
            h.mouse_move(Point::new(-10.0, -10.0));
            h.tick();
            assert_eq!(
                h.snapshot().pixel_logical(sample.x, sample.y),
                tail,
                "[U4-9] {direction:?}: a departed item retained its pointer wash"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-LIFETIME × L6; kind=behavioural-matrix; mechanism=a surviving column keeps its mounted identity, a replaced column retires, and the one parent cursor reveals its last row through the column viewport
#[test]
fn surviving_columns_keep_their_nodes_and_keyboard_reveal_uses_the_viewport() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, selection) = mount(direction, Theme::light());
            let columns = |h: &HeadlessHarness<WidgetApp>| {
                main_runtime(h).find(openapp_platform::query::Query::type_name(
                    "ColumnViewColumn",
                ))
            };
            let before = columns(&h);
            assert_eq!(
                before.len(),
                2,
                "[U4-9] root and selected-parent columns are actual nodes"
            );
            let owner = |h: &HeadlessHarness<WidgetApp>, label: &str| match h
                .ax_hits()
                .into_iter()
                .find(|hit| hit.announced_label.as_deref() == Some(label))
                .expect("published row")
                .target
            {
                openapp_platform::AxTarget::Item { owner, .. } => owner,
                _ => panic!("a row is a keyed item"),
            };
            let root_column = owner(&h, "A1");
            let child_column = owner(&h, "B1");
            selection.update_if_changed(|selected| selected.select_only(2));
            for _ in 0..3 {
                h.tick();
            }
            let after = columns(&h);
            assert!(
                after.contains(&root_column),
                "the surviving root column keeps its node"
            );
            assert!(
                !after.contains(&child_column),
                "the outgoing parent column retires"
            );
            assert_eq!(
                owner(&h, "A1"),
                root_column,
                "AX uses the surviving column host"
            );
            h.press_key(openapp_platform::Key::Tab);
            h.press_key(openapp_platform::Key::End);
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(
                selection.peek().first(),
                Some(&40),
                "the parent's one cursor reaches A40"
            );
            let last = bounds(&h, "A40");
            assert!(last.origin.y >= 0.0 && last.origin.y + last.size.height <= VIEW.height + 0.5,
                "[U4-9] {direction:?}: keyboard reveal left the selected last row outside its column: {last:?}");
            let rt = main_runtime(&h);
            let id = rt.find(openapp_platform::query::Query::of::<
                openapp_widgets::ColumnView<MapTreeModel<u32, String>>,
            >())[0];
            let arena = rt.arena();
            let view = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::ColumnView<MapTreeModel<u32, String>>>()
                .unwrap();
            assert!(
                view.column_scroll_for_test()[0] > 0.0,
                "the actual root-column viewport scrolled"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-STATE × L6; kind=behavioural; mechanism=disabling the whole mounted navigator suppresses item hover and activation through its new column descendants, with one shared disabled layer
#[test]
fn a_disabled_view_suppresses_its_column_pointer_wash_and_clicks() {
    on_main(|| {
        let selected = Signal::new(Selection::<u32>::default());
        let disabled = Signal::new(false);
        let (s, d) = (selected.clone(), disabled.clone());
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column_view(model(), TreeCell::display)
                    .selection(s)
                    .disabled(d)
                    .width(VIEW.width)
                    .height(VIEW.height)
                    .hover_style(
                        Style::default()
                            .with_background(openapp_paint::Color::rgba(227, 19, 173, 255)),
                    ),
            )
        });
        let mut h = MountSpec::new(VIEW).unpainted().install(app);
        for _ in 0..3 {
            h.tick();
        }
        let row = bounds(&h, "A1");
        let point = Point::new(row.origin.x + 80.0, row.origin.y + row.size.height * 0.5);
        let sample = Point::new(point.x + 50.0, point.y);
        h.mouse_move(point);
        h.tick();
        let enabled_hover = h.snapshot().pixel_logical(sample.x, sample.y);
        disabled.set(true);
        h.tick();
        h.tick();
        let disabled_hover = h.snapshot().pixel_logical(sample.x, sample.y);
        assert_ne!(
            disabled_hover, enabled_hover,
            "disabling suppresses the previous item hover look"
        );
        h.mouse_move(Point::new(-10.0, -10.0));
        h.tick();
        assert_eq!(
            h.snapshot().pixel_logical(sample.x, sample.y),
            disabled_hover,
            "disabled item pixels are the same with and without the pointer"
        );
        h.click_at(point);
        h.tick();
        assert!(
            selected.peek().is_empty(),
            "disabled descendant clicks cannot write selection"
        );
    });
}
