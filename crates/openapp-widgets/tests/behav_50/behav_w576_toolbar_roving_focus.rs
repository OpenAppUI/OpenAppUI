//! w5-76: one Toolbar tab stop and a real overflow trigger.
use crate::common;
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_widget::{Accessible as _, Sizable as _, WidgetApp};
use openapp_widgets::{button, column, row, toolbar, Toolbar};

fn mount(direction: LayoutDirection, width: f32) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut bar = toolbar().width(width).accessibility_label("Commands");
        for name in ["A", "B", "C", "D"] {
            bar = bar.child(button(name));
        }
        WidgetApp::root(
            column()
                .child(button("Before"))
                .child(row().child(bar))
                .child(button("After")),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 600.0,
            height: 300.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn id(h: &HeadlessHarness<WidgetApp>, name: &str) -> WidgetId {
    h.find(openapp_platform::query::Query::label(name))
        .unique_ax()
        .unwrap_or_else(|| panic!("published {name}"))
        .widget_id()
        .unwrap()
}
fn parts(h: &HeadlessHarness<WidgetApp>) -> (Vec<WidgetId>, Vec<WidgetId>) {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let barid = rt.find(openapp_platform::query::Query::type_name("Toolbar"))[0];
    let arena = rt.arena();
    let w = arena.get(barid).unwrap();
    let bar = (w as &dyn std::any::Any).downcast_ref::<Toolbar>().unwrap();
    let mut children = Vec::new();
    w.children(&mut children);
    let (visible, overflowed, _) = bar.overflow_snapshot();
    (
        visible.into_iter().map(|i| children[i]).collect(),
        overflowed.into_iter().map(|i| children[i]).collect(),
    )
}
fn enter(h: &mut HeadlessHarness<WidgetApp>) {
    h.press_key(Key::Tab);
    assert_eq!(h.focused_widget(), Some(id(h, "Before")));
    h.press_key(Key::Tab);
    assert_eq!(h.focused_widget(), Some(id(h, "A")));
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=Tab enters/leaves a real Toolbar once and remembered roving focus survives departure and re-entry
#[test]
fn one_tab_stop_remembers_the_roving_item() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(direction, 400.0);
            enter(&mut h);
            let next = if direction.is_rtl() {
                Key::ArrowLeft
            } else {
                Key::ArrowRight
            };
            h.press_key(next);
            assert_eq!(h.focused_widget(), Some(id(&h, "B")));
            h.press_key(Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "After")));
            h.chord(Modifiers::NONE.with_shift(true), Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "B")));
            h.chord(Modifiers::NONE.with_shift(true), Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "Before")));
        }
    });
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=ArrowLeft/Right rove visually in both directions and Home/End select the declaration endpoints
#[test]
fn arrows_are_visual_and_home_end_select_endpoints() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(direction, 400.0);
            enter(&mut h);
            let a = h.widget_bounds(id(&h, "A")).unwrap();
            h.press_key(if direction.is_rtl() {
                Key::ArrowLeft
            } else {
                Key::ArrowRight
            });
            assert_eq!(h.focused_widget(), Some(id(&h, "B")));
            let b = h.widget_bounds(id(&h, "B")).unwrap();
            assert_eq!(b.origin.x < a.origin.x, direction.is_rtl());
            h.press_key(Key::End);
            assert_eq!(h.focused_widget(), Some(id(&h, "D")));
            h.press_key(Key::Home);
            assert_eq!(h.focused_widget(), Some(id(&h, "A")));
            h.press_key(if direction.is_rtl() {
                Key::ArrowRight
            } else {
                Key::ArrowLeft
            });
            assert_eq!(
                h.focused_widget(),
                Some(id(&h, "D")),
                "the arrow ring wraps"
            );
        }
    });
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=the actual overflow button is an AX child and arrow endpoint; Space/Enter focus a lent drawer row and Escape returns to the trigger before Tab exits
#[test]
fn overflow_is_an_announced_stop_and_restores_focus() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for activation in [Key::Space, Key::Enter] {
                let mut h = mount(direction, 100.0);
                let (_, overflowed) = parts(&h);
                assert!(!overflowed.is_empty());
                let chip = h
                    .find(openapp_platform::query::Query::role(
                        openapp_a11y::AxRole::Button,
                        Some("More"),
                    ))
                    .unique_ax()
                    .expect("published overflow trigger");
                let chipid = chip.widget_id().unwrap();
                assert!(chip.bounds.is_some());
                assert!(h
                    .find(openapp_platform::query::Query::role(
                        openapp_a11y::AxRole::Toolbar,
                        Some("Commands")
                    ))
                    .unique_ax()
                    .is_some());
                enter(&mut h);
                h.press_key(Key::End);
                assert_eq!(h.focused_widget(), Some(chipid));
                h.press_key(activation);
                assert_eq!(h.focused_widget(), Some(overflowed[0]));
                h.press_key(Key::Escape);
                assert_eq!(h.focused_widget(), Some(chipid));
                h.press_key(Key::Tab);
                assert_eq!(h.focused_widget(), Some(id(&h, "After")));
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=the real Tab dispatcher advances from a Toolbar entry directly to the next external control, without depending on any arrow implementation
#[test]
fn tab_leaves_the_toolbar_without_visiting_its_other_items() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(direction, 400.0);
            enter(&mut h);
            h.press_key(Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "After")));
        }
    });
}

fn export(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    if let Some(folder) = std::env::var_os("OPENAPP_W576_FRAMES") {
        let frame = h.snapshot();
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(
            std::fs::File::create(path).unwrap(),
            frame.width(),
            frame.height(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(frame.rgba())
            .unwrap();
    }
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=visual-seam; mechanism=actual keyboard focus moves from the visible item to the overflow chip and then into its lent drawer, with light/dark LTR/RTL frames
#[test]
fn focus_frames_cover_the_item_chip_and_drawer_in_four_worlds() {
    common::on_main(|| {
        for dark in [false, true] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let mut h = mount(direction, 100.0);
                h.env().set_system_theme(if dark {
                    openapp_style::Theme::dark()
                } else {
                    openapp_style::Theme::light()
                });
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let prefix = format!("{}-{direction:?}", if dark { "dark" } else { "light" });
                let baseline = h.snapshot();
                export(&mut h, &format!("{prefix}-unfocused"));
                enter(&mut h);
                export(&mut h, &format!("{prefix}-item"));
                h.press_key(Key::End);
                let chip = id(&h, "More");
                assert_eq!(h.focused_widget(), Some(chip));
                export(&mut h, &format!("{prefix}-chip"));
                let focused = h.snapshot();
                let bounds = h.widget_bounds(chip).unwrap();
                let mut ring_pixels = 0;
                for y in 0..focused.height() {
                    for x in 0..focused.width() {
                        let (x, y) = (x as f32, y as f32);
                        let inside = x >= bounds.origin.x
                            && x < bounds.origin.x + bounds.size.width
                            && y >= bounds.origin.y
                            && y < bounds.origin.y + bounds.size.height;
                        let near = x >= bounds.origin.x - 4.0
                            && x < bounds.origin.x + bounds.size.width + 4.0
                            && y >= bounds.origin.y - 4.0
                            && y < bounds.origin.y + bounds.size.height + 4.0;
                        let at = ((y as usize) * focused.width() as usize + x as usize) * 4;
                        if near
                            && !inside
                            && focused.rgba()[at..at + 4] != baseline.rgba()[at..at + 4]
                        {
                            ring_pixels += 1;
                        }
                    }
                }
                assert!(ring_pixels>40,"{prefix}: the real chip must paint its ring outside its box; got {ring_pixels}");
                let (_, overflowed) = parts(&h);
                h.press_key(Key::Space);
                assert_eq!(h.focused_widget(), Some(overflowed[0]));
                export(&mut h, &format!("{prefix}-drawer"));
                h.press_key(Key::Escape);
                assert_eq!(h.focused_widget(), Some(chip));
                h.press_key(Key::Tab);
                let erased = h.snapshot();
                for y in bounds.origin.y.ceil() as u32
                    ..(bounds.origin.y + bounds.size.height).floor() as u32
                {
                    for dx in [-3.0, -2.0, bounds.size.width + 1.0, bounds.size.width + 2.0] {
                        let x = (bounds.origin.x + dx) as usize;
                        let at = (y as usize * erased.width() as usize + x) * 4;
                        assert_eq!(
                            &erased.rgba()[at..at + 4],
                            &baseline.rgba()[at..at + 4],
                            "{prefix}: departed chip ring must erase"
                        );
                    }
                }
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=the shared group map lets an arrow and Tab dispatched before any frame leave the group once
#[test]
fn arrow_then_tab_before_a_frame_leaves_the_group() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(direction, 400.0);
            enter(&mut h);
            for key in [
                if direction.is_rtl() {
                    Key::ArrowLeft
                } else {
                    Key::ArrowRight
                },
                Key::Tab,
            ] {
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            }
            assert_eq!(h.focused_widget(), Some(id(&h, "After")));
            h.tick();
            h.chord(Modifiers::NONE.with_shift(true), Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "B")));
        }
    });
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=disabled controls, separators, flexible space and text cannot become roving stops; pointer-selected entries are remembered by the common focus walk
#[test]
fn shared_eligibility_and_pointer_memory_are_preserved() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let app = WidgetApp::new(|| {
                WidgetApp::root(
                    column()
                        .child(button("Before"))
                        .child(
                            row().child(
                                toolbar()
                                    .width(550.0)
                                    .child(button("A"))
                                    .separator()
                                    .child(button("Disabled").disabled(true))
                                    .flexible_space()
                                    .child(openapp_widgets::text("Label"))
                                    .child(button("B")),
                            ),
                        )
                        .child(button("After")),
                )
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 600.0,
                    height: 300.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            enter(&mut h);
            h.press_key(if direction.is_rtl() {
                Key::ArrowLeft
            } else {
                Key::ArrowRight
            });
            assert_eq!(h.focused_widget(), Some(id(&h, "B")));
            h.click(id(&h, "A"));
            assert_eq!(h.focused_widget(), Some(id(&h, "A")));
            h.press_key(Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "After")));
            h.chord(Modifiers::NONE.with_shift(true), Key::Tab);
            assert_eq!(h.focused_widget(), Some(id(&h, "A")));
            assert!(
                h.find(openapp_platform::query::Query::label("More"))
                    .unique_ax()
                    .is_none(),
                "a hidden chip is absent from AX"
            );
        }
    });
}
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=the published More button belongs under the real Toolbar and its AX press opens the same lent-child popup
#[test]
fn overflow_accessibility_press_uses_the_existing_drawer() {
    common::on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(direction, 100.0);
            let bar = id(&h, "Commands");
            let chip = id(&h, "More");
            assert!(h.focus_path(chip).contains(&bar));
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            let axbar = accesskit::NodeId(bar.raw().get());
            let axchip = accesskit::NodeId(chip.raw().get());
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(id, _)| *id == axbar)
                .expect("published Toolbar node");
            assert_eq!(node.role(), accesskit::Role::Toolbar);
            assert!(
                node.children().contains(&axchip),
                "More is an actual published child"
            );
            let (_, overflowed) = parts(&h);
            h.ax_press("More")
                .expect("More binds its actual drawer activation");
            assert_eq!(h.focused_widget(), Some(overflowed[0]));
            h.press_key(Key::Escape);
            assert!(h
                .find(openapp_platform::query::Query::label("More"))
                .unique_ax()
                .is_some());
        }
    });
}
