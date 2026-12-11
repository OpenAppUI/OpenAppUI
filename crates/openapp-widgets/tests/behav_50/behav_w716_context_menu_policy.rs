//! W7-16: policies retain native actions, observe filtered defaults and share a six-host door.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{Clipboard, ContextMenuPolicy};
use openapp_platform_services::{set_context_menu_policy, MenuItem};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
const SEED: &str = "alpha beta";
#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
}
#[derive(Debug)]
struct Snapshot {
    labels: Vec<String>,
    read_only: bool,
    selected: bool,
}
type Observations = Rc<RefCell<Vec<Snapshot>>>;
fn compose(
    seen: Observations,
    app_row: Rc<Cell<u32>>,
) -> impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu> {
    move |request, defaults| {
        assert_eq!(defaults.len(), defaults.labels().count());
        assert!(!defaults.is_empty(), "the selected host offers native rows");
        seen.borrow_mut().push(Snapshot {
            labels: defaults.labels().collect(),
            read_only: request.read_only,
            selected: request.has_selection,
        });
        let mut items = defaults.into_menu().items().to_vec();
        items.push(MenuItem::separator());
        let app_row = app_row.clone();
        items.push({
        let __u48_label = "Inspect";
        let __u48_shortcut = None;
        let __u48_callback = move || app_row.set(app_row.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_47.behav_w716_context_menu_policy.rs:30", __u48_sink)
    });
        Some(Menu::new(items))
    }
}
struct Fixture {
    widget: Box<dyn Widget>,
    select: Box<dyn Fn()>,
    text: Box<dyn Fn() -> String>,
}
fn fixture(kind: Kind, read_only: bool, seen: Observations, app_row: Rc<Cell<u32>>) -> Fixture {
    macro_rules! field {
        ($builder:expr) => {{
            let builder = $builder
                .read_only(read_only)
                .context_menu(compose(seen, app_row))
                .accessibility_label("Menu host");
            let handle = builder.handle();
            let select = handle.clone();
            Fixture {
                widget: Box::new(builder.build()),
                select: Box::new(move || select.select_all()),
                text: Box::new(move || handle.text().with(str::to_owned)),
            }
        }};
    }
    match kind {
        Kind::Field => field!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::Area => field!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::RichField => field!(rich_text_field(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::RichArea => field!(rich_text_area(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .read_only(read_only)
            .accessibility_label("Menu host");
            let handle = widget.handle();
            let select = handle.clone();
            // U4-5: configure the native widget before attaching its transparent carrier.
            let widget = widget.context_menu(compose(seen, app_row));
            Fixture {
                widget: Box::new(widget),
                select: Box::new(move || select.select(0..SEED.len())),
                text: Box::new(move || handle.text().with(str::to_owned)),
            }
        }
    }
}
fn open(h: &mut HeadlessHarness<WidgetApp>) {
    let bounds = h
        .find(Query::label("Menu host"))
        .unique_ax()
        .expect("published host")
        .bounds
        .expect("committed host");
    h.right_click_at(Point::new(bounds.origin.x + 5.0, bounds.origin.y + 5.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}
struct PolicyRestore(openapp_test_worker::reset_registry::Registry);
impl Drop for PolicyRestore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("cold policy reset after fixture teardown");
    }
}
fn policy(mode: ContextMenuPolicy) -> PolicyRestore {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .expect("registered policy owner");
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .expect("cold policy reset before fixture");
    set_context_menu_policy(mode).expect("context menu policy");
    PolicyRestore(registry)
}
#[test]
fn composed_rows_keep_native_copy_and_read_only_filters_in_all_five_editors() {
    on_main(|| {
        // Cold reset is outside the clipboard restore scope, through its owner.
        let _policy = policy(ContextMenuPolicy::InCanvas);
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in [
                Kind::Field,
                Kind::Area,
                Kind::RichField,
                Kind::RichArea,
                Kind::Code,
            ] {
                for read_only in [false, true] {
                    Clipboard::set_text("paste payload").expect("mock clipboard");
                    let seen = Rc::new(RefCell::new(Vec::new()));
                    let app_row = Rc::new(Cell::new(0));
                    // U4-5: native Widget forms attach a child carrier inside the build session.
                    let callbacks = Rc::new(RefCell::new(None));
                    let capture = callbacks.clone();
                    let observations = seen.clone();
                    let row = app_row.clone();
                    let app = WidgetApp::new_once(move || {
                        let Fixture {
                            widget,
                            select,
                            text,
                        } = fixture(kind, read_only, observations, row);
                        *capture.borrow_mut() = Some((select, text));
                        WidgetApp::root(column().child(widget))
                    });
                    let mut h = MountSpec::new(Size {
                        width: 600.0,
                        height: 300.0,
                    })
                    .unpainted()
                    .install(app);
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let (select, text) = callbacks.borrow_mut().take().unwrap();
                    assert!(h.ax_focus("Menu host"), "{kind:?} remains focusable");
                    h.tick();
                    select();
                    h.tick();
                    open(&mut h);
                    let snapshots = seen.borrow();
                    let snapshot = snapshots.last().expect("policy called on the real open");
                    assert!(snapshot.selected, "{kind:?} policy receives the selection");
                    assert_eq!(snapshot.read_only, read_only);
                    let expected = if read_only {
                        vec!["Copy", "Select All"]
                    } else {
                        vec!["Cut", "Copy", "Paste", "Select All"]
                    };
                    assert_eq!(
                        snapshot.labels, expected,
                        "{kind:?} native rows are filtered before policy evaluation"
                    );
                    drop(snapshots);
                    assert_eq!(h.ax_press("Copy"), Ok(()), "{kind:?} composed Copy is live");
                    h.tick();
                    assert_eq!(
                        Clipboard::get_text().expect("copied text"),
                        SEED,
                        "{kind:?} keeps native Copy's edit action"
                    );
                    assert_eq!(text(), SEED, "Copy preserves the model");
                    open(&mut h);
                    assert_eq!(h.ax_press("Inspect"), Ok(()));
                    h.tick();
                    assert_eq!(app_row.get(), 1);
                    assert_eq!(text(), SEED, "the application row preserves the document");
                }
            }
        });
    });
}
#[test]
fn button_policy_receives_empty_defaults_and_its_application_row_runs() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        let _policy = policy(ContextMenuPolicy::InCanvas);
        let app_row = Rc::new(Cell::new(0));
        let row = app_row.clone();
        let seen = Rc::new(Cell::new(false));
        let request_seen = seen.clone();
        let app = WidgetApp::new_once(move || {
            let host = button("Menu host").accessibility_label("Menu host").context_menu(move |request, defaults| {
                assert!(defaults.is_empty()); assert_eq!(defaults.len(), 0); assert!(!request.has_selection);
                request_seen.set(true); let row = row.clone();
                Some(Menu::new(vec![{
        let __u48_label = "Inspect";
        let __u48_shortcut = None;
        let __u48_callback = move || row.set(row.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_47.behav_w716_context_menu_policy.rs:118", __u48_sink)
    }]))
            });
            WidgetApp::root(column().child(host))
        });
        let mut h = MountSpec::new(Size {
            width: 320.0,
            height: 160.0,
        })
        .unpainted()
        .install(app);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        open(&mut h);
        assert!(seen.get());
        assert_eq!(h.ax_press("Inspect"), Ok(()));
        h.tick();
        assert_eq!(app_row.get(), 1);
    });
}

#[test]
fn composed_context_menu_frames_at_4x() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _policy = policy(ContextMenuPolicy::InCanvas);
        openapp_platform::clipboard::with_mock_backend(|| {
            Clipboard::set_text("paste").unwrap();
            // The shared evidence-directory policy reads OPENAPP_DUMP_DIR and falls
            // back to the temp dir.
            let root = openapp_widgets_testkit::dump::dump_dir("u45-menu-frames");
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                for kind in [
                    Kind::Field,
                    Kind::Area,
                    Kind::RichField,
                    Kind::RichArea,
                    Kind::Code,
                ] {
                    let callbacks = Rc::new(RefCell::new(None));
                    let capture = callbacks.clone();
                    let app = WidgetApp::new_once(move || {
                        let Fixture { widget, select, .. } = fixture(
                            kind,
                            false,
                            Rc::new(RefCell::new(Vec::new())),
                            Rc::new(Cell::new(0)),
                        );
                        *capture.borrow_mut() = Some(select);
                        WidgetApp::root(column().child(widget))
                    })
                    .theme(openapp_signals::Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 360.0,
                        height: 220.0,
                    })
                    .scale_factor(4.0)
                    .unpainted()
                    .install(app);
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let select = callbacks.borrow_mut().take().unwrap();
                    assert!(h.ax_focus("Menu host"));
                    h.tick();
                    select();
                    h.tick();
                    let dir = root.join(format!("{mode}-{kind:?}"));
                    let rest = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("rest"),
                        None,
                    )
                    .unwrap();
                    open(&mut h);
                    assert!(h.find(Query::label("Copy")).unique_ax().is_some());
                    assert!(h.find(Query::label("Inspect")).unique_ax().is_some());
                    let menu = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("menu"),
                        None,
                    )
                    .unwrap();
                    assert_ne!(
                        rest.hashes["frame.png"], menu.hashes["frame.png"],
                        "{mode}/{kind:?}: real composed menu pixels"
                    );
                }
                let app = WidgetApp::new_once(move || {
                    let host = button("Menu host")
                        .accessibility_label("Menu host")
                        .context_menu(|_, defaults| {
                            assert!(defaults.is_empty());
                            Some(Menu::new(vec![defaults.item("Inspect", "test.inspect")]))
                        });
                    WidgetApp::root(column().child(host))
                })
                .theme(openapp_signals::Signal::new(theme));
                let mut h = MountSpec::new(Size {
                    width: 360.0,
                    height: 220.0,
                })
                .scale_factor(4.0)
                .unpainted()
                .install(app);
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let dir = root.join(format!("{mode}-Button"));
                let rest = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &dir.join("rest"),
                    None,
                )
                .unwrap();
                open(&mut h);
                assert!(h.find(Query::label("Inspect")).unique_ax().is_some());
                let menu = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &dir.join("menu"),
                    None,
                )
                .unwrap();
                assert_ne!(rest.hashes["frame.png"], menu.hashes["frame.png"]);
            }
        });
    });
}
