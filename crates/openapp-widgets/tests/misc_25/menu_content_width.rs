use crate::common::{on_main, PaintFixture};
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, Shortcut};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Dimension, Theme};
use openapp_widget::{InkSurfaceStyle, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{Menu, MenuButton};
fn layout(menu: &Menu, fixture: &PaintFixture, max: f32) -> Size {
    let measure = menu
        .measure_context(&openapp_widget::MeasureCtx::new(
            fixture.computed_style(),
            openapp_geo::LayoutDirection::Ltr,
            1.0,
        ))
        .unwrap();
    let natural = measure(openapp_widget::MeasureInput::new(None, None)).size;
    Size {
        width: natural.width.min(max),
        height: natural.height.min(1000.0),
    }
}
#[test]
fn intrinsic_width_grows_for_long_labels_and_shortcuts_and_agrees_with_container_layout() {
    on_main(|| {
        let fixture = PaintFixture::new(&Theme::light());
        let short = Menu::new(vec![MenuItem::item(
            "Run",
            None,
            "misc3.menu.noop",
            openapp_signals::Event::new(),
        )]);
        assert_eq!(layout(&short, &fixture, 1000.).width, 200.);
        let label = "Insert 3 rows across 2 selected bands";
        let plain = Menu::new(vec![MenuItem::item(
            label,
            None,
            "misc3.menu.noop",
            openapp_signals::Event::new(),
        )]);
        let accelerated = Menu::new(vec![MenuItem::item(
            label,
            Some(Shortcut::new(
                openapp_platform::Modifiers::default()
                    .with_cmd(true)
                    .with_shift(true),
                openapp_platform::Key::Character("z".into()),
            )),
            "misc3.menu.noop",
            openapp_signals::Event::new(),
        )]);
        let a = layout(&plain, &fixture, 1000.).width;
        let b = layout(&accelerated, &fixture, 1000.).width;
        assert!(
            a > 240.,
            "long label must exceed the old clipped panel: {a}"
        );
        assert!(b > a + 20., "accelerator needs a separate trailing column");
        assert_eq!(
            accelerated
                .layout_style_resolved(fixture.computed_style())
                .min_width,
            Some(Dimension::Px(200.0))
        );
        assert_eq!(layout(&accelerated, &fixture, 180.).width, 180.);
    });
}
#[test]
fn intrinsic_width_follows_row_type_and_preserves_explicit_width() {
    on_main(|| {
        let fixture = PaintFixture::new(&Theme::dark());
        let label = "Insert 3 rows across 2 selected bands";
        let ordinary = Menu::new(vec![MenuItem::disabled(label)]);
        let large = Menu::new(vec![MenuItem::disabled(label)])
            .row_style(InkSurfaceStyle::new().font_size(26.));
        assert!(
            layout(&large, &fixture, 1000.).width > layout(&ordinary, &fixture, 1000.).width * 1.8
        );
        let explicit = large.width(170.);
        assert_eq!(
            explicit
                .layout_style_resolved(fixture.computed_style())
                .width,
            Some(Dimension::Px(170.))
        );
    });
}
#[test]
fn an_open_popup_resizes_when_its_reactive_label_grows_and_returns_to_the_floor() {
    on_main(|| {
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            if let Some(root) =
                Some(openapp_env::dump_dir("ledger/menu_content_width").into_os_string())
            {
                let root = std::path::PathBuf::from(root);
                std::fs::create_dir_all(&root).unwrap();
                h.snapshot().write_png(&root.join(format!("{name}.png")));
            }
        };
        let label = Signal::new("Run".to_string());
        let source = label.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::container().padding(20.).body(
                    MenuButton::new(MenuDef::new(
                        "Actions",
                        vec![MenuItem::item(
                            source.clone(),
                            None,
                            "misc3.menu.noop",
                            openapp_signals::Event::new(),
                        )],
                    ))
                    .width(100.)
                    .height(32.),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let trigger = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Button,
                Some("Actions"),
            ))
            .unique_ax()
            .unwrap();
        h.click_hit(&trigger);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let menu = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Menu,
                None,
            ))
            .unique_ax()
            .unwrap();
        assert_eq!(menu.bounds.unwrap().size.width, 200.);
        dump(&mut h, "menu-short");
        label.set("Insert 3 rows across 2 selected bands".into());
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let menu = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Menu,
                None,
            ))
            .unique_ax()
            .unwrap();
        assert!(menu.bounds.unwrap().size.width > 240.);
        dump(&mut h, "menu-grown");
        label.set("Run".into());
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let menu = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Menu,
                None,
            ))
            .unique_ax()
            .unwrap();
        assert_eq!(menu.bounds.unwrap().size.width, 200.);
        dump(&mut h, "menu-returned");
    });
}

#[test]
fn painted_shortcut_leaves_room_for_a_side_opening_disclosure() {
    on_main(|| {
        let fixture = PaintFixture::new(&Theme::light());
        let menu = Menu::new(vec![MenuItem::item(
            "Insert 3 rows across 2 selected bands",
            Some(Shortcut::new(
                openapp_platform::Modifiers::default().with_cmd(true),
                openapp_platform::Key::Character("z".into()),
            )),
            "misc3.menu.noop",
            openapp_signals::Event::new(),
        )
        .side_opening()]);
        let size = layout(&menu, &fixture, 1000.);
        let mut painter = crate::common::MockPainter::new();
        let arena = openapp_widget::WidgetArena::new();
        let id = openapp_widget::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        let mut ctx = fixture.context(&mut painter, id, &arena);
        crate::common::paint_node(
            &mut ctx,
            &menu,
            openapp_geo::space::Rect::new(0., 0., size.width, size.height),
        );
        let runs: Vec<_> = painter
            .calls
            .iter()
            .filter_map(|c| match c {
                crate::common::PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((origin.x, intrinsic_size.width)),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 2);
        assert!(
            runs[0].0 + runs[0].1 < runs[1].0,
            "label and accelerator must not overlap"
        );
        assert!(
            runs[1].0 + runs[1].1 < size.width - 24.,
            "accelerator must leave a separate disclosure column"
        );
    });
}
