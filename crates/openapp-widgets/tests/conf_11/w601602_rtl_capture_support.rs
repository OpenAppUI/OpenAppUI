//! Additive 16-frame reference population; no golden writes or new test family.
use openapp_geo::{Insets, LayoutDirection, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{
    badge, button, chip, chip_group, column, container, BadgePosition, MenuBar, MenuBarGroup,
    WidgetBadge, WidgetContextMenu,
};
use std::{fs, io::Write, path::Path};
type Harness = HeadlessHarness<WidgetApp>;
const SIZE: Size = Size {
    width: 420.0,
    height: 420.0,
};
fn exclusive(path: &Path, data: &[u8]) {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap()
        .write_all(data)
        .unwrap();
}
fn build(scene: &str) -> Box<dyn Widget> {
    let body: Box<dyn Widget> = match scene {
        "badge-corners" => {
            let positions = [BadgePosition::TopLeading, BadgePosition::TopTrailing,
                BadgePosition::BottomLeading, BadgePosition::BottomTrailing, BadgePosition::Inline];
            let mut rows = column().gap(24.0).width(320.0);
            for (index, position) in positions.into_iter().enumerate() {
                rows = rows.child(button(format!("Badge {index}")).width(140.0).height(32.0)
                    .badge(badge(3u32).position(position)));
            }
            Box::new(rows)
        }
        "chip-group" => Box::new(chip_group(Signal::new(vec!["A".to_string(),
            "Longer chip".to_string(), "Third item".to_string(), "Four".to_string()]))
            .chip_builder(|label: &String| chip(label.clone()).removable(true).value(Signal::new(label == "Longer chip")))
            .gap(8.0).wrap(true).width(220.0)),
        "context-wrapper" => Box::new(container().width(320.0).height(96.0).body(
            button("Context target").context_menu(|_, defaults| Some(openapp_widgets::Menu::new(vec![defaults.item("Copy", "capture.copy")]))))),
        "menu-bar-group" => Box::new(container().width(320.0).height(96.0).body(
            MenuBarGroup::new(MenuBar::new(MenuDef::new("Capture", vec![
                MenuItem::item("File", None, "u48.fixture.crates.openapp-widgets.tests.conf_4.w601602_rtl_capture_support.rs:37", openapp_signals::Event::new()), MenuItem::item("Window", None, "u48.fixture.crates.openapp-widgets.tests.conf_4.w601602_rtl_capture_support.rs:37", openapp_signals::Event::new()),
            ])).width(160.0)).width(320.0))),
        _ => panic!("unknown capture scene"),
    };
    Box::new(
        column()
            .width(SIZE.width)
            .height(SIZE.height)
            .padding(Insets::uniform(24.0))
            .child(body),
    )
}
fn mount(scene: &'static str, dark: bool, direction: LayoutDirection) -> Harness {
    let app = WidgetApp::new(move || WidgetApp::root(build(scene))).theme(Signal::new(if dark {
        Theme::dark()
    } else {
        Theme::light()
    }));
    let mut harness = Harness::new(app, SIZE);
    let window = harness.app().primary_window();
    harness.app_mut().set_layout_direction(window, direction);
    let start = harness.now();
    {
        let __w606_frame_count: u64 = 6;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    assert_eq!(
        harness.now(),
        start,
        "rest captures must advance no animation time"
    );
    assert_eq!(harness.app().layout_direction(window), direction);
    harness
}
fn save(root: &Path, scene: &str, harness: &mut Harness, direction: LayoutDirection) {
    let window = harness.app().primary_window();
    let runtime = harness
        .app()
        .runtime(window)
        .expect("actual receiving runtime");
    let arena = runtime.arena();
    let ids = runtime.descendants(runtime.root().expect("actual root"));
    let expected = match scene {
        "badge-corners" => ("BadgedWidget", 5),
        "chip-group" => ("ChipGroup", 1),
        "context-wrapper" => ("ContextMenuWrapper", 1),
        "menu-bar-group" => ("MenuBarGroup", 1),
        _ => unreachable!(),
    };
    let mut count = 0;
    let (mut menu_group, mut menu_child) = (None, None);
    let mut observations = String::new();
    for id in ids {
        let widget = arena.get(id).expect("mounted node");
        let native = harness.widget_bounds(id);
        if widget.type_name() == "MenuBarGroup" {
            menu_group = native;
        }
        if widget.type_name() == "MenuBar" {
            menu_child = native;
        }
        let committed = runtime.bounds_for_test_support().get(id);
        if widget.type_name() == expected.0 {
            count += 1;
            let owner = native.expect("observed owner must have native bounds");
            assert!(
                owner.size.width > 0.0 && owner.size.height > 0.0,
                "observed owner must retain a nonempty allocation"
            );
        }
        // These scenes have no scroll, sticky or transforms. This independent
        // identity premise makes historical untyped observations comparable;
        // no geometry is manufactured or fed back into the runtime.
        if let (Some(a), Some(b)) = (native, committed) {
            assert_eq!((a.origin.x, a.origin.y), (b.origin.x, b.origin.y));
            // Native AABB width/height may round through edge subtraction;
            // record both extents without inventing a coordinate conversion.
        }
        observations.push_str(&format!(
            "node={id:?} type={} native={native:?} committed={committed:?}\n",
            widget.type_name()
        ));
    }
    assert_eq!(
        count, expected.1,
        "all intended production owners must mount"
    );
    if scene == "menu-bar-group" {
        let group = menu_group.expect("actual menu group allocation");
        let child = menu_child.expect("actual menu child allocation");
        assert_eq!(
            group.size.width, 320.0,
            "explicit group width must take effect"
        );
        assert_eq!(
            child.size.width, 160.0,
            "explicit narrower menu child must retain its extent"
        );
        let slack = group.size.width - child.size.width;
        assert!(
            slack > 1.0,
            "logical anchoring requires real unused child room"
        );
        observations.push_str(&format!(
            "menu_group_unused_width={slack} group={group:?} child={child:?}\n"
        ));
    }
    assert_eq!(
        runtime.direction(),
        direction,
        "actual runtime direction must match capture variant"
    );
    drop(arena);
    let (width, height) = harness.physical_size();
    let bytes = harness.framebuffer_rgba();
    assert_eq!(bytes.len(), width as usize * height as usize * 4);
    exclusive(&root.join(format!("{scene}.rgba")), &bytes);
    exclusive(&root.join(format!("{scene}.txt")), format!(
        "width={width}\nheight={height}\nformat=RGBA8888\nlogical_width={}\nlogical_height={}\nwindow={window:?}\ndirection={direction:?}\nticks=6\nclock_advance_ns=0\n{observations}", SIZE.width, SIZE.height).as_bytes());
}
pub(crate) fn capture_if_requested() {
    let Some(output) = std::env::var_os("OPENAPP_W601602_RTL_SUPPLEMENT_CAPTURE_DIR") else {
        return;
    };
    let reference =
        std::env::var("OPENAPP_W601602_CAPTURE_REFERENCE").expect("explicit G1 or G2 reference");
    assert!(
        reference == "G1" || reference == "G2",
        "new scenes have no historical G0"
    );
    let commit =
        std::env::var("OPENAPP_W601602_CAPTURE_COMMIT").expect("explicit full source commit");
    assert!(commit.len() == 40 && commit.bytes().all(|c| c.is_ascii_hexdigit()));
    if reference == "G1" {
        assert_eq!(commit, "a2fb21aa532e4ee352846587cae29fcee0a8448b");
    }
    let output = std::path::PathBuf::from(output);
    fs::create_dir_all(&output).unwrap();
    exclusive(
        &output.join("producer.rs"),
        include_bytes!("w601602_rtl_capture_support.rs"),
    );
    exclusive(
        &output.join("provenance.txt"),
        format!("reference={reference}\ncommit={commit}\ng0=missing\nscenes=4\nframes=16\n")
            .as_bytes(),
    );
    for dark in [false, true] {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let root = output.join(format!(
                "{}-{}",
                if dark { "dark" } else { "light" },
                if direction.is_rtl() { "rtl" } else { "ltr" }
            ));
            fs::create_dir_all(&root).unwrap();
            for scene in [
                "badge-corners",
                "chip-group",
                "context-wrapper",
                "menu-bar-group",
            ] {
                let mut harness = mount(scene, dark, direction);
                save(&root, scene, &mut harness, direction);
            }
        }
    }
}
