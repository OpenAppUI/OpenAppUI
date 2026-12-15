//! w6-08 RED-first: real translator input, window ownership, and a source sweep.
use openapp_geo::{Platform, Size};
use openapp_paint::Painter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, EventFilter, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};
use openapp_widgets_testkit::on_main;
use std::num::NonZeroU64;
const VIEW: Size = Size {
    width: 220.0,
    height: 80.0,
};
fn window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn native_command() -> Modifiers {
    // Physical + virtual twin: precisely the native translator's shape. This
    // goes through raw_key, never a hand-stamped UiEvent with CMD alone.
    Modifiers::NONE
        .with_accelerator(true)
        .with_cmd(Platform::current() == Platform::MacOs)
        .with_ctrl(Platform::current() != Platform::MacOs)
}
struct Router {
    fired: Signal<u32>,
}
impl Renderable for Router {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Router {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.fired.set(self.fired.peek() + 1);
        EventResult::Handled
    }
}
struct InterceptApp {
    runtime: Runtime,
    translated: Signal<Modifiers>,
}
impl App for InterceptApp {
    fn primary_window(&self) -> WindowId {
        self.runtime.window_id()
    }
    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        assert_eq!(window, self.runtime.window_id());
        match event {
            UiEvent::KeyDown { modifiers, .. }
            | UiEvent::MouseDown { modifiers, .. }
            | UiEvent::Scroll { modifiers, .. } => self.translated.set(*modifiers),
            _ => (),
        }
        self.runtime.dispatch_event(event)
    }
    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        assert_eq!(window, self.runtime.window_id());
        self.runtime.layout(size);
        self.runtime.paint(painter);
    }
}
#[test]
fn native_translator_command_matches_exact_without_swallowing_extra_bits() {
    on_main(|| {
        let fired = Signal::new(0u32);
        let translated = Signal::new(Modifiers::NONE);
        let mut runtime = Runtime::new(window(601));
        let (id, _) = runtime.insert_dyn_scoped(Box::new(Router {
            fired: fired.clone(),
        }));
        runtime.set_root(id);
        runtime.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(id),
            EventFilter::key_chord(
                Key::Character("k".into()),
                Modifiers::ACCELERATOR,
                openapp_platform::ModifierMatch::Exact,
            ),
        );
        let mut h = HeadlessHarness::new(
            InterceptApp {
                runtime,
                translated: translated.clone(),
            },
            VIEW,
        );
        h.tick();
        h.raw_key(Key::Character("k".into()), true, native_command(), None);
        assert!(
            translated.peek().accelerator,
            "the measured event carries the native accelerator twin"
        );
        assert_eq!(fired.peek(), 1, "w6-08: an Exact command filter rejects the real physical + accelerator translator shape");
        for extra in [Modifiers::SHIFT, Modifiers::ALT] {
            h.raw_key(
                Key::Character("k".into()),
                true,
                native_command() | extra,
                None,
            );
            assert_eq!(fired.peek(), 1, "Exact must keep extra {extra:?}");
        }
    });
}
#[test]
fn raw_translation_stamps_the_native_primary_for_keys_mouse_and_scroll() {
    on_main(|| {
        let translated = Signal::new(Modifiers::NONE);
        let mut runtime = Runtime::new(window(604));
        let (id, _) = runtime.insert_dyn_scoped(Box::new(Router {
            fired: Signal::new(0u32),
        }));
        runtime.set_root(id);
        let mut h = HeadlessHarness::new(
            InterceptApp {
                runtime,
                translated: translated.clone(),
            },
            VIEW,
        );
        let physical = if Platform::current() == Platform::MacOs {
            Modifiers::CMD
        } else {
            Modifiers::CTRL
        };
        h.raw_key(Key::Character("k".into()), true, physical, None);
        assert!(
            translated.peek().accelerator,
            "raw key must derive the native accelerator, not preserve a CMD-only event"
        );
        h.raw_mouse(
            openapp_platform::MouseButton::Left,
            true,
            openapp_geo::Point::new(5.0, 5.0),
            physical,
        );
        assert!(
            translated.peek().accelerator,
            "raw pointer modifiers share native stamping"
        );
        h.raw_scroll(
            openapp_platform::ScrollPhase::Moved,
            0.0,
            1.0,
            openapp_geo::Point::new(5.0, 5.0),
            physical,
        );
        assert!(
            translated.peek().accelerator,
            "raw scroll modifiers share native stamping"
        );
    });
}
fn button_app(id: WindowId, fired: Signal<u32>) -> openapp_widget::WidgetApp {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_widget::WidgetApp::new_as_once(id, move || {
        let button = openapp_widgets::button("Save").shortcut(Shortcut::new(
            Modifiers::ACCELERATOR,
            Key::Character("s".into()),
        ));
        button
            .clicked()
            .listen(move |_| fired.set(fired.peek() + 1));
        openapp_widget::WidgetApp::root(openapp_widgets::column().child(button))
    })
}
#[test]
fn two_window_buttons_share_a_chord_without_colliding_or_cross_firing() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let first = Signal::new(0u32);
        let second = Signal::new(0u32);
        // Distinct actual app/arena window identities share the same production
        // action registry. No post-registration stamp or palette exemption.
        let mut a = HeadlessHarness::new(button_app(window(602), first.clone()), VIEW);
        {
            let __w606_frame_count: u64 = 2;
            let _ = a.now();
            for _ in 0..__w606_frame_count {
                let _ = a.tick();
            }
        };
        let mut b = HeadlessHarness::new(button_app(window(603), second.clone()), VIEW);
        {
            let __w606_frame_count: u64 = 2;
            let _ = b.now();
            for _ in 0..__w606_frame_count {
                let _ = b.tick();
            }
        };
        b.raw_key(Key::Character("s".into()), true, native_command(), None);
        assert_eq!(
            (first.peek(), second.peek()),
            (0, 1),
            "B fires only B's button"
        );
        a.raw_key(Key::Character("s".into()), true, native_command(), None);
        assert_eq!(
            (first.peek(), second.peek()),
            (1, 1),
            "A fires only A's button"
        );
        let a_id = a.window_id();
        a.app_mut().on_window_close(a_id);
        b.raw_key(Key::Character("s".into()), true, native_command(), None);
        assert_eq!(
            (first.peek(), second.peek()),
            (1, 2),
            "closing A keeps B's binding live"
        );
        drop(a);
        drop(b);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

fn cmd_reads(source: &str) -> Vec<String> {
    use syn::visit::Visit;
    struct Reads {
        function: String,
        offenders: Vec<String>,
    }
    impl<'ast> Visit<'ast> for Reads {
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            if m.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && match &a.meta {
                        syn::Meta::List(l) => l.tokens.to_string() == "test",
                        _ => false,
                    }
            }) {
                return;
            }
            syn::visit::visit_item_mod(self, m);
        }
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            if f.attrs.iter().any(|a| a.path().is_ident("test")) {
                return;
            }
            self.function = f.sig.ident.to_string();
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            self.function = f.sig.ident.to_string();
            syn::visit::visit_impl_item_fn(self, f);
        }
        fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
            if matches!(&f.member, syn::Member::Named(n) if n == "cmd") {
                self.offenders.push(self.function.clone());
            }
            syn::visit::visit_expr_field(self, f);
        }
        fn visit_pat_struct(&mut self, p: &'ast syn::PatStruct) {
            for field in &p.fields {
                if matches!(&field.member, syn::Member::Named(n) if n == "cmd")
                    && !matches!(&*field.pat, syn::Pat::Wild(_))
                {
                    self.offenders.push(self.function.clone());
                }
            }
            syn::visit::visit_pat_struct(self, p);
        }
        fn visit_expr_assign(&mut self, a: &'ast syn::ExprAssign) {
            self.visit_expr(&a.right);
        }
    }
    let mut reads = Reads {
        function: "<item>".into(),
        offenders: Vec::new(),
    };
    reads.visit_file(&syn::parse_file(source).unwrap());
    reads.offenders
}
#[test]
fn widgets_read_command_intent_through_the_platform_matcher() {
    fn walk(dir: &std::path::Path, failures: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().unwrap() != "test_support" {
                    walk(&path, failures);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                for function in cmd_reads(&std::fs::read_to_string(&path).unwrap()) {
                    failures.push(format!("{}::{function} reads physical cmd", path.display()));
                }
            }
        }
    }
    let mut failures = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut failures,
    );
    failures.sort();
    assert!(
        failures.is_empty(),
        "w6-08: widget command-intent violations:\n{}",
        failures.join("\n")
    );
}
#[test]
fn cmd_read_detector_separates_code_from_comments_literals_and_assignments() {
    assert_eq!(
        cmd_reads("fn handler(modifiers: M) { if modifiers.cmd { run(); } }"),
        ["handler"]
    );
    assert_eq!(
        cmd_reads("fn handler(m: M) { let M { cmd: physical, .. } = m; if physical { run(); } }"),
        ["handler"]
    );
    assert!(cmd_reads("fn handler(m: M) { let M { cmd: _, .. } = m; }").is_empty());
    assert!(cmd_reads("// modifiers.cmd\nfn handler(m: M) { let s = \"modifiers.cmd\"; m.cmd = true; if m.accelerator { run(); } }").is_empty());
}

#[test]
fn native_translated_button_command_frame_evidence() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let count = Signal::new(0u32);
        let seen = count.clone();
        let label = count.clone();
        let app = openapp_widget::WidgetApp::new_once(move || {
            let button = openapp_widgets::button("Native command").shortcut(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("k".into()),
            ));
            button
                .clicked()
                .listen(move |_| seen.update(|value| *value += 1));
            openapp_widget::WidgetApp::root(openapp_widgets::column().child(button).child(
                openapp_widgets::text(openapp_signals::derived(move || {
                    format!("Invocations: {}", label.get())
                })),
            ))
        })
        .theme(Signal::new(openapp_style::Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 120.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.raw_key(Key::Character("k".into()), true, native_command(), None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if let Ok(directory) = std::env::var("W608_EVIDENCE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &directory.join("native-command"),
                None,
            )
            .expect("evidence dump");
        }
        assert!(
            h.count_window_ink(8) > 500,
            "native command fixture must paint real ink"
        );
        assert_eq!(count.peek(), 1, "the translated command fires once");
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}
