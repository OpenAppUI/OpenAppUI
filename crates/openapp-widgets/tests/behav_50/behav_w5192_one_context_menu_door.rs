//! **One context-menu door, on every host** (card `w5-192`).
//!
//! The six w7-16 hosts and RichDocArea answer the right-click through ONE
//! door: `context_menu(Fn(&MenuRequest, MenuDefaults) -> Option<Menu>)`. Each
//! host names what the press hit (`MenuRequest::target`): `Host` for the
//! fields, areas, CodeArea and Button; `Document(DocMenuTarget)` for
//! RichDocArea. A keyed row (`MenuDefaults::item(label, id)`) fires its id
//! through THAT host's `context_menu_activated()` — Button's included, which
//! had no such event (its defaults' sink was a fresh, unobserved event).
//! `no_context_menu()` suppresses the menu on every host, RichDocArea's
//! included (it had no opt-out but a policy returning `None`).
//!
//! Driven for real: a right-click on the mounted host, the in-canvas menu,
//! the row pressed through accessibility.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{Clipboard, ContextMenuPolicy};
use openapp_platform_services::{set_context_menu_policy, ActionId};
use openapp_text::{EditHistory, RichDocModel, RichStyle, StyledString};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};

const SEED: &str = "alpha beta";
const KEYED: &str = "test.w5192.keyed";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Host {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Button,
    Doc,
    Text,
    BoxedField,
}
const HOSTS: [Host; 9] = [
    Host::Field,
    Host::Area,
    Host::RichField,
    Host::RichArea,
    Host::Code,
    Host::Button,
    Host::Doc,
    Host::Text,
    Host::BoxedField,
];

/// What each open saw: is the target the host's own, or a document's?
type Targets = Rc<RefCell<Vec<&'static str>>>;
type Fired = Rc<RefCell<Vec<ActionId>>>;

fn policy(targets: Targets) -> impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu> {
    move |request, defaults| {
        targets.borrow_mut().push(match &request.target {
            MenuTarget::Host => "Host",
            MenuTarget::Document(_) => "Document",
        });
        Some(Menu::new(vec![defaults.item("Keyed row", KEYED)]))
    }
}

/// The host, its policy installed (or suppressed), its activation event
/// recorded into `fired`.
fn host(kind: Host, targets: Targets, fired: Fired, suppress: bool) -> Box<dyn Widget> {
    macro_rules! wire {
        ($builder:expr) => {{
            let builder = $builder;
            let builder = if suppress {
                builder.no_context_menu()
            } else {
                builder.context_menu(policy(targets))
            };
            let fired = Rc::clone(&fired);
            builder
                .context_menu_activated()
                .listen(move |id| fired.borrow_mut().push(id.clone()));
            builder
        }};
    }
    match kind {
        Host::Text => Box::new(wire!(text(SEED).accessibility_label("Menu host"))),
        Host::BoxedField => {
            let field: Box<dyn Widget> = Box::new(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    SEED.to_owned(),
                )))
                .accessibility_label("Menu host")
                .build(),
            );
            Box::new(wire!(field))
        }
        Host::Field => Box::new(
            wire!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned()
            ))))
            .accessibility_label("Menu host")
            .build(),
        ),
        Host::Area => Box::new(
            wire!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned()
            ))))
            .accessibility_label("Menu host")
            .build(),
        ),
        Host::RichField => Box::new(
            wire!(rich_text_field(StyledString::with_text(
                SEED,
                RichStyle::plain()
            )))
            .accessibility_label("Menu host")
            .build(),
        ),
        Host::RichArea => Box::new(
            wire!(rich_text_area(StyledString::with_text(
                SEED,
                RichStyle::plain()
            )))
            .accessibility_label("Menu host")
            .build(),
        ),
        Host::Code => Box::new(wire!(code_area(EditHistory::new(
            openapp_text::GapBuffer::from(SEED.to_owned())
        ))
        .accessibility_label("Menu host"))),
        Host::Button => Box::new(wire!(button("Menu host").accessibility_label("Menu host"))),
        Host::Doc => {
            let mut m = RichDocModel::new();
            m.push_paragraph(SEED, RichStyle::plain());
            Box::new(wire!(rich_doc_area_shared(
                openapp_text::SharedRichDocModel::new(m)
            )
            .font_size(16.0)
            .accessibility_label("Menu host")))
        }
    }
}

fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(build())));
    let mut h = MountSpec::new(Size {
        width: 600.0,
        height: 300.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    h
}

/// A right-click inside the host, a few pixels in from its top-left (on the
/// first line of a text host).
fn open(h: &mut HeadlessHarness<WidgetApp>) {
    let bounds = h
        .find(Query::label("Menu host"))
        .unique_ax()
        .expect("published host")
        .bounds
        .expect("committed host");
    h.right_click_at(Point::new(bounds.origin.x + 8.0, bounds.origin.y + 8.0));
    for _ in 0..3 {
        let _ = h.tick();
    }
}

struct PolicyRestore(openapp_test_worker::reset_registry::Registry);
impl Drop for PolicyRestore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("cold policy reset after fixture teardown");
    }
}
fn in_canvas() -> PolicyRestore {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .expect("registered policy owner");
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .expect("cold policy reset before fixture");
    set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("context menu policy");
    PolicyRestore(registry)
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=on each of TextField, TextArea, RichTextField, RichTextArea, CodeArea, Button and RichDocArea mounted on a real runtime: a right-click opens the in-canvas menu of the ONE door's policy; the request's target is Host on the six and Document on RichDocArea; the policy's keyed row (MenuDefaults::item) pressed through accessibility fires its id through that host's context_menu_activated()
#[test]
fn every_host_answers_through_the_one_door_and_its_keyed_row_reports_on_the_host() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _policy = in_canvas();
        let mut failures = Vec::new();
        for kind in HOSTS {
            let targets: Targets = Rc::default();
            let fired: Fired = Rc::default();
            let host_targets = targets.clone();
            let host_fired = fired.clone();
            let mut h = mount(move || host(kind, host_targets, host_fired, false));
            open(&mut h);
            let want = if kind == Host::Doc {
                "Document"
            } else {
                "Host"
            };
            if targets.borrow().as_slice() != [want] {
                failures.push(format!(
                    "{kind:?}: the policy saw targets {:?}, want [{want}]",
                    targets.borrow()
                ));
                continue;
            }
            if h.ax_press("Keyed row") != Ok(()) {
                failures.push(format!("{kind:?}: the keyed row is not in the open menu"));
                continue;
            }
            for _ in 0..2 {
                let _ = h.tick();
            }
            let got: Vec<String> = fired
                .borrow()
                .iter()
                .map(|id| id.as_str().to_string())
                .collect();
            if got != [KEYED] {
                failures.push(format!(
                    "{kind:?}: context_menu_activated() fired {got:?}, want [{KEYED}]"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-192] {} hosts\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=RichDocArea holding text with a clipboard payload: without a policy a right-click opens the default rows (CONTROL: "Select All" is published); with no_context_menu() the same right-click publishes no menu row
#[test]
fn no_context_menu_suppresses_the_documents_menu() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _policy = in_canvas();
        openapp_platform::clipboard::with_mock_backend(|| {
            Clipboard::set_text("paste payload").expect("mock clipboard");
            for suppress in [false, true] {
                let mut h = mount(move || {
                    let mut m = RichDocModel::new();
                    m.push_paragraph(SEED, RichStyle::plain());
                    let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
                        .font_size(16.0);
                    let area = area.accessibility_label("Menu host");
                    if suppress {
                        Box::new(area.no_context_menu()) as Box<dyn Widget>
                    } else {
                        Box::new(area)
                    }
                });
                open(&mut h);
                let shown = h.find(Query::label("Select All")).unique_ax().is_some();
                if suppress {
                    assert!(!shown, "no_context_menu(): the right-click opens no menu");
                } else {
                    assert!(shown, "CONTROL: without a policy the default rows open");
                }
            }
        });
    });
}

// U4-5: a policy may capture its own editor handle; the handle must not own the policy.
#[test]
fn u45_policy_capturing_its_handle_is_released_with_the_host() {
    on_main(|| {
        let marker = Rc::new(());
        let weak = Rc::downgrade(&marker);
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned(),
        )));
        let handle = builder.handle();
        let field = WidgetContextMenu::context_menu(builder, move |_, defaults| {
            let _capture = (&handle, &marker);
            Some(defaults.into_menu())
        })
        .build();
        assert!(
            weak.upgrade().is_some(),
            "the installed policy owns its capture"
        );
        drop(field);
        assert!(
            weak.upgrade().is_none(),
            "dropping the host releases a policy that captured its handle"
        );
    });
}

#[test]
fn u45_boxed_native_host_reuses_live_defaults_and_emits_once() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _policy = in_canvas();
        openapp_platform::clipboard::with_mock_backend(|| {
            Clipboard::set_text("payload").unwrap();
            let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .accessibility_label("Menu host");
            let handle = builder.handle();
            let host: Box<dyn Widget> = Box::new(builder.build());
            let seen = Rc::new(RefCell::new(Vec::new()));
            let capture = seen.clone();
            let fired: Fired = Rc::default();
            let firing = fired.clone();
            let mut h = mount(move || {
                let wrapped = WidgetContextMenu::context_menu(host, move |request, defaults| {
                    capture.borrow_mut().push((
                        request.has_selection,
                        request.clipboard_has_text,
                        request.content_empty,
                        defaults.labels().collect::<Vec<_>>(),
                    ));
                    let extra = defaults.item("Keyed row", KEYED);
                    let mut rows = defaults.into_menu().items().to_vec();
                    rows.push(extra);
                    Some(Menu::new(rows))
                });
                WidgetContextMenu::context_menu_activated(&wrapped)
                    .listen(move |id| firing.borrow_mut().push(id.clone()));
                Box::new(wrapped)
            });
            handle.select_all();
            h.tick();
            open(&mut h);
            assert_eq!(
                &*seen.borrow(),
                &[(
                    true,
                    true,
                    false,
                    vec![
                        "Cut".into(),
                        "Copy".into(),
                        "Paste".into(),
                        "Select All".into()
                    ]
                )],
                "one callback with this editor's live defaults"
            );
            assert_eq!(
                h.app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .popup_stack_depth(),
                1,
                "one native host handler presents one menu"
            );
            h.ax_press("Keyed row").unwrap();
            h.tick();
            h.tick();
            assert_eq!(&*fired.borrow(), &[ActionId::from(KEYED)]);
        });
    });
}

#[test]
fn u45_native_policy_reuses_one_host_request_then_activates_the_same_row() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        set_context_menu_policy(ContextMenuPolicy::PlatformNative).unwrap();
        let _restore = PolicyRestore(registry);
        for kind in HOSTS {
            let targets: Targets = Rc::default();
            let fired: Fired = Rc::default();
            let host_targets = targets.clone();
            let host_fired = fired.clone();
            let mut h = mount(move || host(kind, host_targets, host_fired, false));
            let bounds = h
                .find(Query::label("Menu host"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            let at = Point::new(bounds.origin.x + 8.0, bounds.origin.y + 8.0);
            #[cfg(target_os = "macos")]
            openapp_widget::take_native_context_menu_request_count_for_test();
            let right = openapp_platform::input_recipe::MouseDown {
                pos: at,
                button: openapp_platform::MouseButton::Right,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build();
            // Drive the production runtime before WidgetApp resolves a native request.
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .dispatch_event(&right);
            assert_eq!(targets.borrow().len(), 1, "{kind:?}: one policy invocation");
            #[cfg(target_os = "macos")]
            {
                assert_eq!(
                    openapp_widget::native_context_menu_request_count(),
                    1,
                    "{kind:?}: one native request"
                );
                assert_eq!(
                    h.app()
                        .runtime(openapp_platform::WindowId::MAIN)
                        .unwrap()
                        .popup_stack_depth(),
                    0,
                    "native decision creates no drawn popup"
                );
            }
            // Headless has no native view. WidgetApp resolves that request through the same menu's fallback;
            // hosts without native support directly present this same row in-canvas.
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: openapp_platform::MouseButton::Right,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
            h.tick();
            assert_eq!(
                h.app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .popup_stack_depth(),
                1
            );
            h.ax_press("Keyed row").unwrap();
            h.tick();
            h.tick();
            assert_eq!(
                &*fired.borrow(),
                &[ActionId::from(KEYED)],
                "{kind:?}: the owning host fires exactly once"
            );
        }
    });
}
