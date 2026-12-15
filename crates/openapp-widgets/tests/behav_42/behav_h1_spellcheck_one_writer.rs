//! Heat 1 lane D — hunt U6-3, the editors' spellcheck has ONE handle writer.
//!
//! `set_spellcheck` is the only handle door that writes the spellcheck
//! configuration. For every editor kind bound to an app
//! `Signal<bool>`: `set_spellcheck(false)` writes the APP's signal, and the
//! runner stops issuing passes (a provider swap while disabled scans nothing);
//! the app's `set(true)` resumes them.
//!
//! Preservation arm (green at base by design: the deletion must not lose the
//! behaviour); the RED half of U6-3 is the conf_2 w7-18a roster arm.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{Locale, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::{
    EditHistory, RichDocModel, RichStyle, SpellCheckProvider, StyledString, WordVerdict,
};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
    RichDocArea, RichTextArea, RichTextField, TextArea, TextField,
};
use openapp_widgets_testkit::on_main;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Document,
}
const KINDS: [Kind; 6] = [
    Kind::Field,
    Kind::Area,
    Kind::RichField,
    Kind::RichArea,
    Kind::Code,
    Kind::Document,
];

struct Counting(Arc<Mutex<usize>>);
impl SpellCheckProvider for Counting {
    fn check_word(&self, _: &str, _: &Locale) -> WordVerdict {
        *self.0.lock().unwrap() += 1;
        WordVerdict::MisSpelled
    }
    fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
        vec![]
    }
    fn supports_locale(&self, _: &Locale) -> bool {
        true
    }
}

fn settle() {
    SignalRuntime::flush();
    openapp_async::drain_main_thread_queue();
    SignalRuntime::flush();
}

struct Mounted {
    rt: Runtime,
    id: WidgetId,
    kind: Kind,
    set: Box<dyn Fn(bool)>,
    /// CodeArea installs through its handle; the others through the widget.
    code_install: Option<Box<dyn Fn(Counting)>>,
}

impl Mounted {
    /// Swap the provider: an ENABLED runner rescans unchanged content at once.
    fn install(&self, provider: Counting) {
        if let Some(install) = &self.code_install {
            return install(provider);
        }
        let arena = self.rt.arena();
        let widget = arena.get(self.id).unwrap() as &dyn std::any::Any;
        type Plain = EditHistory<openapp_text::GapBuffer>;
        match self.kind {
            Kind::Field => widget
                .downcast_ref::<TextField<Plain>>()
                .unwrap()
                .install_spell_provider(provider),
            Kind::Area => widget
                .downcast_ref::<TextArea<Plain>>()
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
            Kind::Code => unreachable!("CodeArea installs through its handle"),
        }
    }
}

/// A built editor: the widget, its `set_spellcheck` door, CodeArea's provider installer.
type Built = (
    Box<dyn Widget>,
    Box<dyn Fn(bool)>,
    Option<Box<dyn Fn(Counting)>>,
);

fn mount(kind: Kind, app: Signal<bool>, first: Counting) -> Mounted {
    macro_rules! pull {
        ($builder:expr) => {{
            let builder = $builder.spellcheck(app.clone());
            let handle = builder.handle();
            let widget = builder.build();
            widget.install_spell_provider(first);
            (
                Box::new(widget) as Box<dyn Widget>,
                Box::new(move |v| handle.set_spellcheck(v)) as Box<dyn Fn(bool)>,
                None,
            )
        }};
    }
    let (widget, set, code_install): Built = match kind {
        Kind::Field => pull!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "wrong".to_string()
        )))),
        Kind::Area => pull!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "wrong".to_string()
        )))),
        Kind::RichField => pull!(rich_text_field(StyledString::with_text(
            "wrong",
            RichStyle::plain()
        ))),
        Kind::RichArea => pull!(rich_text_area(StyledString::with_text(
            "wrong",
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                "// wrong".to_string(),
            )))
            .spellcheck(app.clone());
            let handle = widget.handle();
            handle.install_spell_provider(first);
            let installer = handle.clone();
            (
                Box::new(widget),
                Box::new(move |v| handle.set_spellcheck(v)),
                Some(Box::new(move |p: Counting| {
                    installer.install_spell_provider(p)
                })),
            )
        }
        Kind::Document => {
            let mut model = RichDocModel::new();
            model.push_paragraph("wrong", RichStyle::plain());
            let widget = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                .spellcheck(app.clone());
            let handle = widget.handle();
            handle.install_spell_provider(first);
            (
                Box::new(widget),
                Box::new(move |v| handle.set_spellcheck(v)),
                None,
            )
        }
    };
    let mut rt = Runtime::new(WindowId::MAIN);
    let id = rt.insert_dyn_scoped(widget).0;
    rt.set_root(id);
    settle();
    Mounted {
        rt,
        id,
        kind,
        set,
        code_install,
    }
}

#[test]
fn set_spellcheck_writes_the_app_signal_and_stops_the_passes_on_every_editor() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        openapp_text::install_default_text_model_registry_factory();
        for kind in KINDS {
            let app = Signal::new(true);
            let first = Arc::new(Mutex::new(0));
            let m = mount(kind, app.clone(), Counting(first.clone()));
            assert!(
                *first.lock().unwrap() > 0,
                "{kind:?}: an enabled editor scans on mount"
            );

            (m.set)(false);
            assert!(
                !app.peek(),
                "{kind:?}: set_spellcheck(false) writes the app's bound Signal<bool>"
            );
            settle();
            let idle = Arc::new(Mutex::new(0));
            m.install(Counting(idle.clone()));
            settle();
            assert_eq!(
                *idle.lock().unwrap(),
                0,
                "{kind:?}: a disabled runner issues no pass"
            );

            app.set(true);
            settle();
            assert!(
                *idle.lock().unwrap() > 0,
                "{kind:?}: the app's set(true) resumes the passes"
            );
        }
    });
}
