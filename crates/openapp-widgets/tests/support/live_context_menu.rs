//! U4-5 fixtures obtain defaults from a mounted host's actual right-click policy.
#![allow(dead_code)] // Shared fixture functions are used by different existing test families.
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::{Accessible, WidgetApp};
use openapp_widgets::{
    text_field, Menu, MenuDefaults, MenuRequest, TextFieldHandle, WidgetContextMenu,
};
use openapp_widgets_testkit::MountSpec;
use std::cell::RefCell;
use std::rc::Rc;

pub struct LiveDefaults {
    harness: HeadlessHarness<WidgetApp>,
    pub handle: TextFieldHandle<EditHistory<GapBuffer>>,
    opened: Rc<RefCell<Option<(MenuRequest, Menu)>>>,
    pub activated: openapp_signals::Event<openapp_widgets::ActionId>,
}
impl LiveDefaults {
    pub fn new(content: &str, read_only: bool) -> Self {
        Self::with_rows(content, read_only, |_, defaults| defaults.into_menu())
    }
    pub fn with_rows(
        content: &str,
        read_only: bool,
        rows: impl Fn(&MenuRequest, MenuDefaults) -> Menu + 'static,
    ) -> Self {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(GapBuffer::from(content.to_owned())))
            .read_only(read_only)
            .accessibility_label("Default menu host");
        let handle = builder.handle();
        let activated = builder.context_menu_activated();
        let opened = Rc::new(RefCell::new(None));
        let capture = opened.clone();
        let field = builder
            .context_menu(move |request, defaults| {
                *capture.borrow_mut() = Some((request.clone(), rows(request, defaults)));
                None
            })
            .build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut harness = MountSpec::new(Size {
            width: 400.0,
            height: 140.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            harness.tick();
        }
        Self {
            harness,
            handle,
            opened,
            activated,
        }
    }
    pub fn open(&mut self) -> (MenuRequest, Menu) {
        for _ in 0..2 {
            self.harness.tick();
        }
        let bounds = self
            .harness
            .find(Query::label("Default menu host"))
            .unique_ax()
            .expect("published host")
            .bounds
            .unwrap();
        self.harness
            .right_click_at(Point::new(bounds.origin.x + 8.0, bounds.origin.y + 8.0));
        for _ in 0..3 {
            self.harness.tick();
        }
        self.opened
            .borrow_mut()
            .take()
            .expect("one live host policy invocation")
    }
}

pub fn labels(menu: &Menu) -> Vec<String> {
    menu.items()
        .iter()
        .filter_map(|row| match row {
            openapp_platform_services::MenuItem::Action { label, .. } => Some(label.peek()),
            _ => None,
        })
        .collect()
}

pub fn snapshot(content: &str, selection: bool, read_only: bool) -> (MenuRequest, Menu) {
    let mut fixture = LiveDefaults::new(content, read_only);
    if selection {
        fixture.handle.select_all();
    }
    fixture.open()
}

pub fn full_menu() -> Menu {
    openapp_platform::clipboard::with_mock_backend(|| {
        openapp_platform::Clipboard::set_text("payload").unwrap();
        snapshot("alpha beta", true, false).1
    })
}

pub fn activate_default(label: &str) -> (Vec<openapp_widgets::ActionId>, String) {
    activate_default_repeated(label, 1)
}

pub fn activate_default_repeated(
    label: &str,
    repetitions: usize,
) -> (Vec<openapp_widgets::ActionId>, String) {
    use openapp_platform::{Clipboard, ContextMenuPolicy};
    use openapp_platform_services::set_context_menu_policy;
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .unwrap();
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .unwrap();
    set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
    openapp_text::install_default_text_model_registry_factory();
    let result = openapp_platform::clipboard::with_mock_backend(|| {
        Clipboard::set_text("payload").unwrap();
        let builder = text_field(EditHistory::new(GapBuffer::from("alpha beta".to_owned())))
            .accessibility_label("Default menu host");
        let handle = builder.handle();
        let fired = Rc::new(RefCell::new(Vec::new()));
        let capture = fired.clone();
        let _sub = builder
            .context_menu_activated()
            .subscribe(move |id| capture.borrow_mut().push(id.clone()));
        let app = WidgetApp::new_once(move || WidgetApp::root(builder.build()));
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 140.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            h.tick();
        }
        handle.select_all();
        h.tick();
        let bounds = h
            .find(Query::label("Default menu host"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        for _ in 0..repetitions {
            h.right_click_at(Point::new(bounds.origin.x + 8.0, bounds.origin.y + 8.0));
            for _ in 0..3 {
                h.tick();
            }
            h.ax_press(label)
                .expect("default row is published and selectable");
            h.tick();
            h.tick();
        }
        let ids = fired.borrow().clone();
        (ids, handle.text().with(str::to_owned))
    });
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .unwrap();
    result
}

/// Compose isolated keyed rows with a real host sink, without a global action registry.
pub fn keyed_menu(
    rows: Vec<(String, openapp_widgets::ActionId)>,
) -> (Menu, openapp_signals::Event<openapp_widgets::ActionId>) {
    let mut fixture = LiveDefaults::with_rows("alpha", false, move |_, defaults| {
        Menu::new(
            rows.iter()
                .map(|(label, id)| defaults.item(label.clone(), id.clone()))
                .collect(),
        )
    });
    let menu = fixture.open().1;
    (menu, fixture.activated.clone())
}

/// The native Cut/Copy pair, with its original sink and one-shot edit operations.
pub fn default_edit_rows() -> (Menu, openapp_signals::Event<openapp_widgets::ActionId>) {
    openapp_platform::clipboard::with_mock_backend(|| {
        let mut fixture = LiveDefaults::new("alpha beta", false);
        fixture.handle.select_all();
        let menu = fixture.open().1;
        assert_eq!(
            menu.items().len(),
            3,
            "a nonempty selection offers Cut/Copy/Select All"
        );
        let pair = Menu::new(menu.items()[..2].to_vec());
        (pair, fixture.activated.clone())
    })
}

pub fn shortcut(row: &openapp_platform_services::MenuItem) -> Option<openapp_platform::Shortcut> {
    match row {
        openapp_platform_services::MenuItem::Action { shortcut, .. } => shortcut.clone(),
        _ => panic!("action row"),
    }
}
