//! AppendixB#27: actual keyed chips, one construction per key and real node input.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_platform::App as _;
use openapp_platform::{headless::HeadlessHarness, AxTarget};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Accessible as _, Sizable as _, WidgetApp};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};
// Keep the existing Clone+Eq public payload contract: Hash is unnecessary.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Token(u32);
type Removed = Rc<RefCell<Vec<(usize, Token)>>>;
struct Scene {
    h: HeadlessHarness<WidgetApp>,
    items: Signal<Vec<Token>>,
    builds: Rc<Cell<usize>>,
    removed: Removed,
    live: Signal<String>,
}
fn mount(direction: LayoutDirection, theme: Theme, duplicates: bool) -> Scene {
    let values = Signal::new(if duplicates {
        vec![Token(1), Token(1), Token(2)]
    } else {
        (0..20).map(Token).collect()
    });
    let edits = values.clone();
    let builds = Rc::new(Cell::new(0));
    let counter = builds.clone();
    let removed: Removed = Rc::new(RefCell::new(Vec::new()));
    let observed = removed.clone();
    let live = Signal::new("Live".to_owned());
    let label = live.clone();
    let app = WidgetApp::new_once(move || {
        let group = openapp_widgets::chip_group(values)
            .chip_builder(move |value: &Token| {
                counter.set(counter.get() + 1);
                let chip = if value.0 == 0 {
                    openapp_widgets::chip(label.clone())
                } else {
                    openapp_widgets::chip(format!("T{}", value.0))
                };
                chip.removable(true).disabled(value.0 == 19)
            })
            .accessibility_label("Tags")
            .width(260.0);
        group
            .removed()
            .listen(move |value: &(usize, Token)| observed.borrow_mut().push(value.clone()));
        WidgetApp::root(
            openapp_widgets::column()
                .child(openapp_widgets::spacer().height(12.0))
                .child(
                    openapp_widgets::row()
                        .child(openapp_widgets::spacer().width(18.0))
                        .child(group),
                ),
        )
    })
    .theme(Signal::new(theme));
    let mut h = MountSpec::new(Size {
        width: 320.0,
        height: 300.0,
    })
    .unpainted()
    .install(app);
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    for _ in 0..5 {
        h.tick();
    }
    Scene {
        h,
        items: edits,
        builds,
        removed,
        live,
    }
}
fn chips(h: &HeadlessHarness<WidgetApp>) -> BTreeMap<String, WidgetId> {
    h.ax_hits()
        .into_iter()
        .filter_map(|hit| match hit.target {
            AxTarget::Widget(id) if h.app().widget_type_name(h.window_id(), id) == Some("Chip") => {
                Some((hit.announced_label?, id))
            }
            _ => None,
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=KEYED-CHIP × L6; kind=behavioural-matrix; mechanism=ItemRows owns actual Chip nodes; repeated paint/pointer/model reorder does not rebuild retained keys
#[test]
fn chips_build_once_and_reorder_retains_node_identity() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let Scene {
                mut h,
                items,
                builds,
                ..
            } = mount(direction, Theme::light(), false);
            assert_eq!(
                builds.get(),
                20,
                "builder runs once per mounted key, never in geometry/measure/paint"
            );
            assert_eq!(
                h.find(openapp_platform::query::Query::of::<openapp_widgets::Chip>())
                    .len(),
                20,
                "[B#27] inline chips have no real arena nodes"
            );
            let before = chips(&h);
            assert_eq!(before.len(), 20);
            for _ in 0..20 {
                h.mouse_move(Point::new(250.0, 250.0));
                h.tick();
            }
            assert_eq!(builds.get(), 20, "pointer/frames rebuild no chip");
            let mut reordered = items.peek();
            reordered.reverse();
            items.set(reordered);
            for _ in 0..4 {
                h.tick();
            }
            assert_eq!(
                chips(&h),
                before,
                "a reorder preserves each actual widget node"
            );
            assert_eq!(builds.get(), 20, "retained keys retain their construction");
            let mut changed = items.peek();
            changed.retain(|v| v.0 != 7);
            changed.push(Token(99));
            items.set(changed);
            for _ in 0..4 {
                h.tick();
            }
            let after = chips(&h);
            assert!(!after.contains_key("T7"));
            assert!(after.contains_key("T99"));
            for (label, id) in before {
                if label != "T7" {
                    assert_eq!(after.get(&label), Some(&id));
                }
            }
            assert_eq!(builds.get(), 21, "only the new key builds");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=KEYED-CHIP × L6; kind=behavioural-matrix; mechanism=actual AX/keyboard dismiss forwards the current index/value and respects each chip disabled source; wrapping/RTL uses mounted geometry
#[test]
fn mounted_ax_dismiss_and_live_measurement_follow_current_items() {
    on_main(|| {
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let Scene {
                    mut h,
                    items,
                    builds,
                    removed,
                    live,
                } = mount(direction, theme.clone(), false);
                let hits = h.ax_hits();
                let positions: Vec<_> = hits
                    .iter()
                    .filter(|hit| {
                        matches!(hit.target, AxTarget::Widget(_))
                            && hit.node.role == openapp_a11y::AxRole::Button
                    })
                    .filter_map(|hit| hit.bounds.map(|r| r.origin.y))
                    .collect();
                assert!(
                    positions.iter().any(|y| *y > positions[0]),
                    "actual chips wrap to multiple rows"
                );
                let id = chips(&h)["Live"];
                let old = hits
                    .iter()
                    .find(|hit| hit.target == AxTarget::Widget(id))
                    .unwrap()
                    .bounds
                    .unwrap();
                live.set("A much longer live chip label".to_owned());
                for _ in 0..4 {
                    h.tick();
                }
                let hits = h.ax_hits();
                let new = hits
                    .iter()
                    .find(|hit| hit.target == AxTarget::Widget(id))
                    .unwrap()
                    .bounds
                    .unwrap();
                assert!(
                    new.size.width > old.size.width,
                    "reactive chip width reaches parent wrap geometry"
                );
                assert_eq!(
                    builds.get(),
                    20,
                    "a live label changes no constructor identity"
                );
                let mut reordered = items.peek();
                reordered.reverse();
                items.set(reordered);
                for _ in 0..4 {
                    h.tick();
                }
                h.ax_press("T5")
                    .expect("actual operable chip exposes dismiss");
                h.tick();
                assert_eq!(
                    removed.borrow().last(),
                    Some(&(14, Token(5))),
                    "dismiss reads current reordered index/value"
                );
                let before = removed.borrow().len();
                assert!(
                    h.ax_press("T19").is_err(),
                    "disabled chip rejects AX activation"
                );
                assert_eq!(removed.borrow().len(), before);
                h.press_key(openapp_platform::Key::Tab);
                h.press_key(openapp_platform::Key::Enter);
                for _ in 0..3 {
                    h.tick();
                }
                assert_eq!(
                    removed.borrow().last(),
                    Some(&(1, Token(18))),
                    "ordinary Tab/Enter reaches the first enabled actual chip after reorder"
                );
                let out = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| {
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../../target/style-axes-evidence/b27/frames")
                    });
                openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &out.join(format!("{mode}-{direction:?}-mounted")),
                    None,
                )
                .unwrap();
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=KEYED-CHIP × L6; kind=behavioural-witness; mechanism=equal payload occurrences still mount distinct keys and dismiss the actual occurrence
#[test]
fn duplicate_values_have_distinct_real_nodes() {
    on_main(|| {
        let Scene {
            mut h,
            builds,
            removed,
            ..
        } = mount(LayoutDirection::Ltr, Theme::light(), true);
        let nodes = h.find(openapp_platform::query::Query::of::<openapp_widgets::Chip>());
        assert_eq!(nodes.len(), 3, "equal values do not collapse into one key");
        assert_eq!(builds.get(), 3);
        let hits = h.ax_hits();
        let duplicates: Vec<_> = hits
            .iter()
            .filter(|hit| {
                hit.announced_label.as_deref() == Some("T1")
                    && matches!(hit.target, AxTarget::Widget(_))
            })
            .collect();
        assert_eq!(duplicates.len(), 2);
        assert_ne!(duplicates[0].target, duplicates[1].target);
        let rect = duplicates[1].bounds.unwrap();
        let pos = Point::new(
            rect.origin.x + rect.size.width - 16.0,
            rect.origin.y + rect.size.height * 0.5,
        );
        h.mouse_down(pos);
        h.mouse_up(pos);
        h.tick();
        assert_eq!(removed.borrow().as_slice(), &[(1, Token(1))]);
    });
}

// Observer-only reference receiver: same public declaration/input at G0/G1/G2.
// Does not bless goldens or skip any binding assertion in the behavioral tests.
#[test]
fn mounted_chip_reference_capture() {
    on_main(|| {
        let Some(out) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") else {
            return;
        };
        let out = std::path::PathBuf::from(out);
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let Scene {
                    mut h, items, live, ..
                } = mount(direction, theme.clone(), false);
                for state in ["idle", "hover", "pressed", "reorder", "label"] {
                    let target = Point::new(if direction.is_rtl() { 270.0 } else { 30.0 }, 26.0);
                    match state {
                        "hover" => {
                            h.mouse_move(target);
                        }
                        "pressed" => {
                            h.mouse_down(target);
                        }
                        "reorder" => {
                            h.mouse_up(target);
                            let mut v = items.peek();
                            v.reverse();
                            items.set(v);
                        }
                        "label" => live.set("A much longer live chip label".to_owned()),
                        _ => {}
                    }
                    for _ in 0..4 {
                        h.tick();
                    }
                    openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &out.join(format!("{mode}-{direction:?}-{state}")),
                        None,
                    )
                    .unwrap();
                }
            }
        }
    });
}

#[test]
fn dismissal_owner_can_edit_the_vector_in_its_callback() {
    on_main(|| {
        let values = Signal::new(vec![1u8, 2]);
        let edits = values.clone();
        let app = WidgetApp::new_once(move || {
            let group = openapp_widgets::chip_group(values)
                .chip_builder(|v| openapp_widgets::chip(format!("T{v}")).removable(true));
            group.removed().listen(move |(index, _): &(usize, u8)| {
                edits.update(|v| {
                    v.remove(*index);
                });
            });
            WidgetApp::root(group)
        });
        let mut h = MountSpec::new(Size {
            width: 240.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            h.tick();
        }
        h.ax_press("T1").unwrap();
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(
            h.find(openapp_platform::query::Query::of::<openapp_widgets::Chip>())
                .len(),
            1
        );
        assert!(!chips(&h).contains_key("T1"));
        assert!(chips(&h).contains_key("T2"));
    });
}

#[test]
fn configured_chip_dimensions_contribute_to_wrap_measurement() {
    on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp_widgets::chip_group(Signal::new(vec![0u8, 1, 2]))
                    .chip_builder(|_| {
                        openapp_widgets::chip("A")
                            .width(openapp_style::Dimension::Percent(0.5))
                            .height(40.0)
                    })
                    .width(200.0),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 240.0,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..5 {
            h.tick();
        }
        let group = h.find(openapp_platform::query::Query::of::<
            openapp_widgets::ChipGroup<u8>,
        >())[0]
            .owner;
        let rt = h.app().runtime(h.window_id()).unwrap();
        let rects = rt.bounds_snapshot_for_test();
        let group = rects.iter().find(|(id, _)| *id == group).unwrap().1;
        let chips = h.find(openapp_platform::query::Query::of::<openapp_widgets::Chip>());
        assert_eq!(chips.len(), 3);
        for chip in chips.iter() {
            let rect = rects.iter().find(|(id, _)| *id == chip.owner).unwrap().1;
            assert_eq!(rect.size.width, 100.0);
            assert_eq!(rect.size.height, 40.0);
            assert!(
                rect.origin.y + rect.size.height <= group.origin.y + group.size.height,
                "assigned percentage widths must reserve all wrapped rows in the measured group"
            );
        }
    });
}
