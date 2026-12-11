//! All five spell-enabled editors share configuration, startup and provider rules.
use openapp_geo::{Locale, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::{
    EditHistory, MisspelledSpan, RichDocModel, RichStyle, SpellCheckProvider, StyledString,
    WordVerdict,
};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field, RichDocArea,
    RichTextArea, RichTextField, SpellcheckConfig, TextArea, TextField,
};
use openapp_widgets_testkit::on_main;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
enum Kind {
    Field,
    RichField,
    Area,
    RichArea,
    Document,
}
struct Dictionary {
    calls: Arc<Mutex<Vec<String>>>,
    wrong: bool,
}
impl SpellCheckProvider for Dictionary {
    fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
        self.calls.lock().unwrap().push(word.to_owned());
        if self.wrong {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
        vec![]
    }
    fn supports_locale(&self, _: &Locale) -> bool {
        true
    }
}
fn dictionary(wrong: bool) -> (Dictionary, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    (
        Dictionary {
            calls: calls.clone(),
            wrong,
        },
        calls,
    )
}
fn settle() {
    SignalRuntime::flush();
    // The synchronous worker completes before posting; drain delivers every
    // queued result, including a coalesced replacement pass, without timing sleeps.
    openapp_async::drain_main_thread_queue();
    SignalRuntime::flush();
}
struct Fixture {
    rt: Runtime,
    id: WidgetId,
    kind: Kind,
    set: Box<dyn Fn(bool)>,
    calls: Arc<Mutex<Vec<String>>>,
}
impl Fixture {
    fn new(kind: Kind, config: impl Into<SpellcheckConfig>, password: bool) -> Self {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        openapp_text::install_default_text_model_registry_factory();
        let config = config.into();
        let (provider, calls) = dictionary(true);
        macro_rules! build {
            ($builder:expr) => {{
                let builder = $builder.spellcheck(config);
                let handle = builder.handle(); // before build: must alias the final owner
                let widget = builder.build();
                widget.install_spell_provider(provider);
                (
                    Box::new(widget) as Box<dyn Widget>,
                    Box::new(move |value| handle.set_spellcheck(value)) as Box<dyn Fn(bool)>,
                )
            }};
        }
        let (widget, set) = match kind {
            Kind::Field => {
                build!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "wrong".to_string()
                )))
                .password(password))
            }
            Kind::Area => build!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "wrong".to_string()
            )))),
            Kind::RichField => build!(rich_text_field(StyledString::with_text(
                "wrong",
                RichStyle::plain()
            ))
            .password(password)),
            Kind::RichArea => build!(rich_text_area(StyledString::with_text(
                "wrong",
                RichStyle::plain()
            ))),
            Kind::Document => {
                let mut model = RichDocModel::new();
                model.push_paragraph("wrong", RichStyle::plain());
                let widget = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                    .spellcheck(config);
                let handle = widget.handle();
                handle.install_spell_provider(provider);
                (
                    Box::new(widget) as Box<dyn Widget>,
                    Box::new(move |value| handle.set_spellcheck(value)) as Box<dyn Fn(bool)>,
                )
            }
        };
        assert!(
            calls.lock().unwrap().is_empty(),
            "provider must not read unmounted text"
        );
        let mut rt = Runtime::new(WindowId::MAIN);
        let id = rt.insert_dyn_scoped(widget).0;
        rt.set_root(id);
        settle();
        Self {
            rt,
            id,
            kind,
            set,
            calls,
        }
    }
    fn spans(&self) -> Vec<MisspelledSpan> {
        let arena = self.rt.arena();
        let widget = arena.get(self.id).unwrap() as &dyn std::any::Any;
        match self.kind {
            Kind::Field => widget
                .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap()
                .squiggle_spans_for_test(),
            Kind::Area => widget
                .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap()
                .squiggle_spans_for_test(),
            Kind::RichField => widget
                .downcast_ref::<RichTextField<StyledString>>()
                .unwrap()
                .squiggle_spans_for_test(),
            Kind::RichArea => widget
                .downcast_ref::<RichTextArea<StyledString>>()
                .unwrap()
                .squiggle_spans_for_test(),
            Kind::Document => widget
                .downcast_ref::<RichDocArea>()
                .unwrap()
                .squiggle_spans_for_test(),
        }
    }
    fn replace_provider(&self, provider: Dictionary) {
        let arena = self.rt.arena();
        let widget = arena.get(self.id).unwrap() as &dyn std::any::Any;
        match self.kind {
            Kind::Field => widget
                .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap()
                .install_spell_provider(provider),
            Kind::Area => widget
                .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap()
                .install_spell_provider(provider),
            Kind::RichField => widget
                .downcast_ref::<RichTextField<StyledString>>()
                .unwrap()
                .install_spell_provider(provider),
            Kind::RichArea => widget
                .downcast_ref::<RichTextArea<StyledString>>()
                .unwrap()
                .install_spell_provider(provider),
            Kind::Document => widget
                .downcast_ref::<RichDocArea>()
                .unwrap()
                .install_spell_provider(provider),
        }
        settle();
    }
}
fn initial(kind: Kind) {
    on_main(move || {
        let f = Fixture::new(kind, true, false);
        assert_eq!(*f.calls.lock().unwrap(), ["wrong"]);
        assert_eq!(f.spans(), [MisspelledSpan { start: 0, end: 5 }]);
    });
}
fn disabled(kind: Kind) {
    on_main(move || {
        let f = Fixture::new(kind, false, false);
        assert!(f.calls.lock().unwrap().is_empty());
        assert!(f.spans().is_empty());
        (f.set)(true);
        settle();
        assert_eq!(*f.calls.lock().unwrap(), ["wrong"]);
        assert!(!f.spans().is_empty());
    });
}
fn live(kind: Kind) {
    on_main(move || {
        let source = Signal::new(true);
        let f = Fixture::new(kind, source.clone(), false);
        (f.set)(false);
        assert!(!source.peek());
        settle();
        assert!(f.spans().is_empty());
        source.set(true);
        settle();
        assert!(
            source.peek(),
            "the app's source is the one truth (Was: the retired `spellcheck_binding()`)"
        );
        assert_eq!(f.calls.lock().unwrap().len(), 2);
        assert!(!f.spans().is_empty());
    });
}
fn replacement(kind: Kind) {
    on_main(move || {
        let f = Fixture::new(kind, true, false);
        assert!(!f.spans().is_empty());
        let (provider, calls) = dictionary(false);
        f.replace_provider(provider);
        assert_eq!(*calls.lock().unwrap(), ["wrong"]);
        assert!(f.spans().is_empty());
    });
}
fn projected(kind: Kind) {
    on_main(move || {
        let source = Signal::new((true, 23_u32));
        let binding = source.project(|v| v.0, |v, enabled| v.0 = enabled);
        let f = Fixture::new(kind, binding, false);
        (f.set)(false);
        settle();
        assert_eq!(source.peek(), (false, 23));
        assert!(f.spans().is_empty());
        source.update(|value| value.0 = true);
        settle();
        assert!(!f.spans().is_empty());
        assert_eq!(source.peek().1, 23);
    });
}
fn retired(kind: Kind) {
    on_main(move || {
        let mut f = Fixture::new(kind, true, false);
        assert_eq!(f.calls.lock().unwrap().len(), 1);
        drop(f.rt.arena_mut().remove(f.id));
        (f.set)(false);
        settle();
        (f.set)(true);
        settle();
        assert_eq!(
            f.calls.lock().unwrap().len(),
            1,
            "retained handles must not restart retired spell work"
        );
    });
}
macro_rules! cases {
    ($name:ident, $kind:expr) => {
        mod $name {
            use super::*;
            #[test]
            fn mount_scans_initial_content() {
                initial($kind);
            }
            #[test]
            fn disabled_constant_prebuild_handle_can_enable() {
                disabled($kind);
            }
            #[test]
            fn live_source_and_handle_share_owner() {
                live($kind);
            }
            #[test]
            fn replacement_provider_rescans_unchanged_content() {
                replacement($kind);
            }
            #[test]
            fn retained_handle_does_not_restart_after_removal() {
                retired($kind);
            }
            #[test]
            fn projected_binding_preserves_other_settings() {
                projected($kind);
            }
        }
    };
}
cases!(plain_field, Kind::Field);
cases!(styled_field, Kind::RichField);
cases!(plain_area, Kind::Area);
cases!(styled_area, Kind::RichArea);
cases!(document, Kind::Document);
fn password(kind: Kind) {
    on_main(move || {
        let source = Signal::new(true);
        let f = Fixture::new(kind, source.clone(), true);
        assert!(f.calls.lock().unwrap().is_empty());
        (f.set)(false);
        settle();
        (f.set)(true);
        settle();
        assert!(source.peek());
        assert!(f.calls.lock().unwrap().is_empty());
        assert!(f.spans().is_empty());
    });
}
#[test]
fn plain_password_never_scans_despite_enabled_config() {
    password(Kind::Field);
}
#[test]
fn rich_password_never_scans_despite_enabled_config() {
    password(Kind::RichField);
}

/// Exercise the installed Linux provider through an editor, without a mock.
/// A fresh process gives the lazy dictionary cache a hermetic DICPATH.
#[cfg(all(target_os = "linux", feature = "spellcheck"))]
#[test]
fn linux_default_provider_uses_fixture_dictionary() {
    const CHILD: &str = "OPENAPP_LINUX_DEFAULT_SPELL_CHILD";
    if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "editor_spell_contract::linux_default_provider_uses_fixture_dictionary",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env(
                "DICPATH",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../openapp-text/test_dictionaries"),
            )
            .status()
            .unwrap();
        assert!(status.success(), "default Linux spellcheck child failed");
        return;
    }
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        openapp_text::install_default_text_model_registry_factory();
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello helo",
        )))
        .spellcheck(true)
        .build();
        let mut rt = Runtime::new(WindowId::MAIN);
        let id = rt.insert_dyn_scoped(Box::new(field)).0;
        rt.set_root(id);
        settle();
        let arena = rt.arena();
        let field = (arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .unwrap();
        assert_eq!(
            field.squiggle_spans_for_test(),
            vec![MisspelledSpan { start: 6, end: 10 }],
            "the default provider must accept hello and underline helo"
        );
    });
}
