//! U4-2b: Breadcrumb's real mounted items own pointer and AX routing.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable as _, Theme};
use openapp_widget::{Accessible as _, Sizable as _, WidgetApp};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::{cell::RefCell, rc::Rc};

type Clicks = Rc<RefCell<Vec<(usize, String)>>>;
fn mount(
    direction: LayoutDirection,
    theme: Theme,
    collapsed: bool,
    disabled: bool,
) -> (HeadlessHarness<WidgetApp>, Signal<Vec<String>>, Clicks) {
    let path = Signal::new(
        if collapsed {
            vec!["root", "one", "two", "three", "parent", "current"]
        } else {
            vec!["root", "parent", "current"]
        }
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>(),
    );
    let edits = path.clone();
    let clicks: Clicks = Rc::new(RefCell::new(Vec::new()));
    let observed = clicks.clone();
    let app = WidgetApp::new_once(move || {
        let crumb = openapp_widgets::breadcrumb(path, |s: &String| s.clone())
            .collapse_threshold(3)
            .disabled(disabled)
            .hover_style(
                Style::default().with_background(openapp_paint::Color::rgba(231, 23, 171, 255)),
            )
            .active_style(
                Style::default().with_background(openapp_paint::Color::rgba(13, 193, 171, 255)),
            )
            .accessibility_label("Crumbs")
            .width(480.0)
            .height(60.0);
        crumb
            .clicked()
            .listen(move |value: &(usize, String)| observed.borrow_mut().push(value.clone()));
        WidgetApp::root(
            openapp_widgets::column()
                .child(openapp_widgets::spacer().height(20.0))
                .child(
                    openapp_widgets::row()
                        .child(openapp_widgets::spacer().width(30.0))
                        .child(crumb),
                ),
        )
    })
    .theme(Signal::new(theme));
    let mut h = MountSpec::new(Size {
        width: 550.0,
        height: 100.0,
    })
    .unpainted()
    .install(app);
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    for _ in 0..3 {
        h.tick();
    }
    (h, edits, clicks)
}
fn bounds(h: &HeadlessHarness<WidgetApp>, label: &str) -> Rect {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.announced_label.as_deref() == Some(label))
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("published bounds for {label}"))
}
fn centre(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}
fn capture(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    let output = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/style-axes-evidence/u4-2b/frames")
        });
    openapp_widgets_testkit::dump::dump_with_traces(h, &output.join(name), None).unwrap();
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=only a live Breadcrumb item washes; a real in-node empty tail exactly equals outside in both directions and themes
#[test]
fn tail_gap_and_departure_have_identical_pixels() {
    on_main(|| {
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                for collapsed in [false, true] {
                    let (mut h, _, _) = mount(direction, theme.clone(), collapsed, false);
                    let owner = bounds(&h, "Crumbs");
                    let item = bounds(&h, "parent");
                    let tail = Point::new(
                        if direction.is_rtl() {
                            owner.origin.x + 2.0
                        } else {
                            owner.origin.x + owner.size.width - 2.0
                        },
                        centre(item).y,
                    );
                    assert!(owner.contains(tail));
                    assert!(
                        h.ax_hits()
                            .iter()
                            .filter(|hit| hit.node.role == openapp_a11y::AxRole::ListItem)
                            .all(|hit| !hit.bounds.is_some_and(|r| r.contains(tail))),
                        "premise: true empty tail"
                    );
                    h.mouse_move(centre(item));
                    h.tick();
                    let hover = h.snapshot();
                    capture(
                        &mut h,
                        &format!("tail-gap/{mode}-{direction:?}-{collapsed}-hover"),
                    );
                    h.mouse_move(tail);
                    h.tick();
                    let tail_frame = h.snapshot();
                    capture(
                        &mut h,
                        &format!("tail-gap/{mode}-{direction:?}-{collapsed}-tail"),
                    );
                    h.mouse_move(Point::new(-5.0, -5.0));
                    h.tick();
                    let outside = h.snapshot();
                    capture(
                        &mut h,
                        &format!("tail-gap/{mode}-{direction:?}-{collapsed}-outside"),
                    );
                    assert!(
                        hover.rgba() != tail_frame.rgba(),
                        "real hover must reach the item wash"
                    );
                    assert!(tail_frame.rgba()==outside.rgba(),"[U4-2b] {mode}/{direction:?}/{collapsed}: empty Breadcrumb tail washes the whole node");
                }
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-AX × L6; kind=behavioural-matrix; mechanism=published keys are shared item identities, and each real chip routes the exact original-index/value event despite collapse and RTL
#[test]
fn published_keys_route_original_segments() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for collapsed in [false, true] {
                let (mut h, _, clicks) = mount(direction, Theme::light(), collapsed, false);
                let hits: Vec<_> = h
                    .ax_hits()
                    .into_iter()
                    .filter(|hit| hit.node.role == openapp_a11y::AxRole::ListItem)
                    .collect();
                assert_eq!(hits.len(), if collapsed { 4 } else { 3 });
                let mut keys = std::collections::BTreeSet::new();
                for hit in &hits {
                    if let openapp_platform::AxTarget::Item { key, .. } = hit.target {
                        assert!(
                            keys.insert(key),
                            "keys are unique across real and ellipsis chips"
                        );
                        assert!(
                            key >= hits.len() as u64,
                            "[U4-2b] raw visual-position AX identity survives"
                        );
                    } else {
                        panic!("a published chip must remain an item target");
                    }
                }
                for (label, index) in [
                    ("current", if collapsed { 5 } else { 2 }),
                    ("root", 0),
                    ("parent", if collapsed { 4 } else { 1 }),
                ] {
                    h.ax_press(label).expect("published chip action");
                    h.tick();
                    assert_eq!(clicks.borrow().last(), Some(&(index, label.to_owned())));
                }
                let before = clicks.borrow().len();
                h.ax_press("does not exist")
                    .expect_err("unknown item is not routed");
                assert_eq!(clicks.borrow().len(), before);
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=release uses ItemHost's receiving point, no press-time commit, gap no-op, disabled no-op and refreshed path geometry
#[test]
fn release_disabled_and_live_path_preserve_the_click_contract() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, path, clicks) = mount(direction, Theme::light(), false, false);
            let owner = bounds(&h, "Crumbs");
            let current = centre(bounds(&h, "current"));
            h.mouse_down(current);
            assert!(clicks.borrow().is_empty());
            let tail = Point::new(
                if direction.is_rtl() {
                    owner.origin.x + 2.0
                } else {
                    owner.origin.x + owner.size.width - 2.0
                },
                current.y,
            );
            h.mouse_up(tail);
            h.tick();
            assert!(
                clicks.borrow().is_empty(),
                "release in a gap does not activate the pressed chip"
            );
            h.mouse_down(current);
            h.mouse_up(current);
            h.tick();
            assert_eq!(clicks.borrow().as_slice(), &[(2, "current".to_owned())]);
            path.set(vec!["replacement".to_owned(), "new parent".to_owned()]);
            for _ in 0..3 {
                h.tick();
            }
            h.ax_press("new parent").unwrap();
            h.tick();
            assert_eq!(clicks.borrow().last(), Some(&(1, "new parent".to_owned())));
            path.set(Vec::new());
            for _ in 0..3 {
                h.tick();
            }
            let before = clicks.borrow().len();
            h.mouse_down(current);
            h.mouse_up(current);
            h.tick();
            assert_eq!(
                clicks.borrow().len(),
                before,
                "empty path cannot retain an old item"
            );
            let (mut disabled, _, log) = mount(direction, Theme::light(), false, true);
            let current = centre(bounds(&disabled, "current"));
            disabled.mouse_down(current);
            disabled.mouse_up(current);
            disabled.tick();
            assert!(log.borrow().is_empty(), "disabled node does not activate");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=evidence-capture; mechanism=real baseline/candidate/restored scenes, independent of the binding pixel-equality assertion above
#[test]
fn reference_frames() {
    on_main(|| {
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                for collapsed in [false, true] {
                    let (mut h, _, _) = mount(direction, theme.clone(), collapsed, false);
                    let owner = bounds(&h, "Crumbs");
                    let item = centre(bounds(&h, "parent"));
                    h.mouse_move(Point::new(-5.0, -5.0));
                    h.tick();
                    capture(&mut h, &format!("{mode}-{direction:?}-{collapsed}-outside"));
                    h.mouse_move(item);
                    h.tick();
                    capture(&mut h, &format!("{mode}-{direction:?}-{collapsed}-hover"));
                    h.mouse_move(Point::new(
                        if direction.is_rtl() {
                            owner.origin.x + 2.0
                        } else {
                            owner.origin.x + owner.size.width - 2.0
                        },
                        item.y,
                    ));
                    h.tick();
                    capture(&mut h, &format!("{mode}-{direction:?}-{collapsed}-tail"));
                }
            }
        }
    });
}
