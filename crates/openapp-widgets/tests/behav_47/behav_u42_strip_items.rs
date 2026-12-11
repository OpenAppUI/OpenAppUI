//! U4-2 a: mounted strip pointer bands and published item actions.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable as _, Theme};
use openapp_widget::{Accessible as _, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, container, radio_group, segmented_control, tab_panel};
use openapp_widgets_testkit::{on_main, MountSpec};

fn mount(
    kind: &'static str,
    direction: LayoutDirection,
    theme: Theme,
) -> (HeadlessHarness<WidgetApp>, Signal<usize>) {
    let selected = Signal::new(0usize);
    let read = selected.clone();
    let marker = Style::default().with_background(openapp_paint::Color::rgba(231, 23, 171, 255));
    let app = WidgetApp::new_once(move || {
        let widget: Box<dyn Widget> = match kind {
            "segments" => Box::new(
                segmented_control(selected)
                    .segment(0, "Zero")
                    .segment(1, "One")
                    .segment(2, "Two")
                    .hover_style(marker)
                    .accessibility_label("Strip")
                    .width(500.0)
                    .height(35.0),
            ),
            "radio" => Box::new(
                radio_group(selected)
                    .option(0, "Zero")
                    .option(1, "One")
                    .option(2, "Two")
                    .hover_style(marker)
                    .accessibility_label("Strip")
                    .width(500.0)
                    .height(160.0),
            ),
            _ => Box::new(
                tab_panel(selected)
                    .tab(0, "Zero", container())
                    .tab(1, "One", container())
                    .tab(2, "Two", container())
                    .hover_style(marker)
                    .accessibility_label("Strip")
                    .width(500.0)
                    .height(160.0),
            ),
        };
        WidgetApp::root(column().child(widget))
    })
    .theme(Signal::new(theme));
    let mut h = MountSpec::new(Size {
        width: 520.0,
        height: 180.0,
    })
    .unpainted()
    .install(app);
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    for _ in 0..3 {
        h.tick();
    }
    (h, read)
}
fn bounds(h: &HeadlessHarness<WidgetApp>, label: &str) -> Rect {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.announced_label.as_deref() == Some(label))
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("bounds for {label}"))
}
fn centre(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}
fn capture(h: &mut HeadlessHarness<WidgetApp>, tag: &str) {
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/u4-2a")
        .join(tag);
    openapp_widgets_testkit::dump::dump_with_traces(h, &output, None).unwrap();
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=a live pointer paints only its strip item; radio/tab in-node empty tails clear exactly like leaving, in both themes and directions; segmented bands tile the entire node so their clear point is outside
#[test]
fn empty_tail_and_departure_paint_the_same_frame() {
    on_main(|| {
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                for kind in ["segments", "radio", "tabs"] {
                    let (mut h, _) = mount(kind, direction, theme.clone());
                    let item = bounds(&h, "Two");
                    h.mouse_move(centre(item));
                    h.tick();
                    let hover = h.snapshot();
                    capture(&mut h, &format!("{mode}-{direction:?}-{kind}-hover"));
                    let strip = bounds(&h, "Strip");
                    let tail = if kind == "radio" {
                        Point::new(
                            strip.origin.x + strip.size.width / 2.0,
                            (item.origin.y + item.size.height + strip.origin.y + strip.size.height)
                                / 2.0,
                        )
                    } else if kind == "tabs" {
                        Point::new(
                            if direction.is_rtl() {
                                strip.origin.x + 2.0
                            } else {
                                strip.origin.x + strip.size.width - 2.0
                            },
                            item.origin.y + item.size.height / 2.0,
                        )
                    } else {
                        Point::new(-5.0, -5.0)
                    };
                    if kind != "segments" {
                        assert!(
                            strip.contains(tail)
                                && !["Zero", "One", "Two"]
                                    .into_iter()
                                    .any(|name| bounds(&h, name).contains(tail)),
                            "precondition: an in-node gap"
                        );
                    }
                    h.mouse_move(tail);
                    h.tick();
                    let gap = h.snapshot();
                    capture(&mut h, &format!("{mode}-{direction:?}-{kind}-tail"));
                    assert!(
                        hover.rgba() != gap.rgba(),
                        "declared hover visibly clears for {kind}/{direction:?}"
                    );
                    h.mouse_move(Point::new(-5.0, -5.0));
                    h.tick();
                    let outside = h.snapshot();
                    assert!(
                        gap.rgba() == outside.rgba(),
                        "[U4-2 a] {mode}/{direction:?}/{kind}: empty tail washes the node"
                    );
                }
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-AX × L6; kind=behavioural-matrix; mechanism=every published strip item clicked through its published key selects exactly that item's bound value in LTR and RTL
#[test]
fn published_item_keys_select_the_named_values() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for kind in ["segments", "radio", "tabs"] {
                let (mut h, selected) = mount(kind, direction, Theme::light());
                for (name, want) in [("Two", 2), ("Zero", 0), ("One", 1)] {
                    h.ax_press(name).expect("published item accepts click");
                    assert_eq!(selected.peek(), want, "{kind}/{direction:?}/{name}");
                }
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=strip selection remains a release gesture; release outside any item does not select, and real pointer presses select the resolved item in both directions
#[test]
fn pointer_selection_still_commits_on_release() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for kind in ["segments", "radio", "tabs"] {
                let (mut h, selected) = mount(kind, direction, Theme::light());
                let one = centre(bounds(&h, "One"));
                h.mouse_down(one);
                assert_eq!(selected.peek(), 0, "{kind}: press commits too early");
                h.mouse_up(one);
                assert_eq!(
                    selected.peek(),
                    1,
                    "{kind}/{direction:?}: release selects One"
                );
                let two = centre(bounds(&h, "Two"));
                h.mouse_down(two);
                h.mouse_up(Point::new(-5.0, -5.0));
                assert_eq!(
                    selected.peek(),
                    1,
                    "{kind}: outside release selects an item"
                );
            }
        }
    });
}
