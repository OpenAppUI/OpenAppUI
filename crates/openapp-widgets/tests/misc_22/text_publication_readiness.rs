//! Committed text is state: same-text edits must not wake its observers.
use openapp_signals::{derived, SignalRuntime};
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};

macro_rules! publication_contract {
    ($name:ident, $builder:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let builder = $builder;
                let handle = builder.handle();
                let _widget = builder.build();
                let calls = Rc::new(Cell::new(0));
                let observed = derived({
                    let calls = calls.clone();
                    let text: openapp_signals::ReadSignal<openapp_text::TextView> =
                        handle.text_signal();
                    let length: openapp_signals::ReadSignal<usize> = handle.length_signal();
                    move || {
                        calls.set(calls.get() + 1);
                        (text.get().with(str::to_owned), length.get())
                    }
                });
                assert_eq!(observed.get(), ("seed".into(), 4));
                let initial_calls = calls.get();
                handle.set_text("é🙂");
                // Source writes are synchronous; downstream derived work is deferred.
                assert_eq!(calls.get(), initial_calls);
                SignalRuntime::settle_derived();
                assert_eq!(observed.get(), ("é🙂".into(), 6));
                let before = calls.get();
                handle.set_text("é🙂");
                SignalRuntime::settle_derived();
                assert_eq!(
                    calls.get(),
                    before,
                    "same committed text must not republish"
                );
                assert!(handle.replace(999..1000, "bad").is_err());
                SignalRuntime::settle_derived();
                assert_eq!(calls.get(), before, "failed edit must not republish");
                handle.clear();
                SignalRuntime::settle_derived();
                assert_eq!(observed.get(), (String::new(), 0));
            });
        }
    };
}
publication_contract!(
    plain_field_publication,
    openapp_widgets::text_field(openapp_text::GapBuffer::from("seed"))
);
publication_contract!(
    plain_area_publication,
    openapp_widgets::text_area(openapp_text::GapBuffer::from("seed"))
);
publication_contract!(
    rich_field_publication,
    openapp_widgets::rich_text_field(openapp_text::StyledString::with_text(
        "seed",
        openapp_text::RichStyle::plain()
    ))
);
publication_contract!(
    rich_area_publication,
    openapp_widgets::rich_text_area(openapp_text::StyledString::with_text(
        "seed",
        openapp_text::RichStyle::plain()
    ))
);

#[test]
fn shared_publication_separates_composition_from_committed_text() {
    on_main(|| {
        use openapp_text::{BytePos, EditHistory, TextModel, TextPublication};
        let mut model = EditHistory::new(openapp_text::GapBuffer::from("seed"));
        let publication = TextPublication::new(model.version(), "seed".into());
        let handle = publication.clone();
        let text = publication.text_signal();
        let render = publication.render_revision_signal();
        let before = render.peek();
        model.set_composition(0..4, "仮");
        assert!(!handle.publish(&model));
        assert_ne!(render.peek(), before);
        assert_eq!(text.peek(), "seed");
        assert_eq!(publication.length_signal().peek(), 4);
        model.abort_composition();
        assert!(!handle.publish(&model));
        assert_eq!(text.peek(), "seed");
        model.replace(BytePos(0)..model.len(), "確定").unwrap();
        assert!(handle.publish(&model));
        assert_eq!(text.peek(), "確定");
        assert_eq!(publication.length_signal().peek(), 6);
        drop(publication);
        model
            .replace(BytePos(0)..model.len(), "still alive")
            .unwrap();
        assert!(handle.publish(&model));
        assert_eq!(text.peek(), "still alive");
    });
}

#[test]
fn render_only_publication_does_not_wake_committed_observers() {
    on_main(|| {
        let publication = openapp_text::TextPublication::new(0, "same".into());
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let calls = calls.clone();
            let text = publication.text_signal();
            move || {
                calls.set(calls.get() + 1);
                text.get()
            }
        });
        assert_eq!(observed.get(), "same");
        let count = calls.get();
        publication.publish_render(1);
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), count);
        assert_eq!(publication.render_revision_signal().peek(), 1);
    });
}

/// A model whose edits leave its revision untouched — the shape an
/// external buffer has when it is edited behind the publication's back.
struct FrozenRevision(openapp_text::GapBuffer);

impl openapp_text::TextModel for FrozenRevision {
    fn len(&self) -> openapp_text::BytePos {
        self.0.len()
    }
    fn text_slice(
        &self,
        range: std::ops::Range<openapp_text::BytePos>,
    ) -> std::borrow::Cow<'_, str> {
        self.0.text_slice(range)
    }
    fn replace(
        &mut self,
        range: std::ops::Range<openapp_text::BytePos>,
        with: &str,
    ) -> Result<openapp_text::BytePos, openapp_text::TextError> {
        self.0.replace(range, with)
    }
    fn set_composition(&mut self, range: std::ops::Range<usize>, text: &str) {
        self.0.set_composition(range, text)
    }
    fn commit_composition(&mut self) {
        self.0.commit_composition()
    }
    fn composition_range(&self) -> Option<std::ops::Range<usize>> {
        self.0.composition_range()
    }
    fn prev_boundary(&self, pos: openapp_text::BytePos) -> openapp_text::BytePos {
        self.0.prev_boundary(pos)
    }
    fn next_boundary(&self, pos: openapp_text::BytePos) -> openapp_text::BytePos {
        self.0.next_boundary(pos)
    }
    fn version(&self) -> u64 {
        0
    }
}

#[test]
fn explicit_publication_renders_string_edits_even_when_model_revision_is_unchanged() {
    on_main(|| {
        use openapp_text::{BytePos, TextModel};
        let model = Rc::new(std::cell::RefCell::new(FrozenRevision(
            openapp_text::GapBuffer::from("before"),
        )));
        let model_revision = model.borrow().version();
        let publication = openapp_text::TextPublication::new(model_revision, "before".into());
        let rendered = derived({
            let model = model.clone();
            let revision = publication.render_revision_signal();
            move || {
                let _ = revision.get();
                model.borrow().0.to_string()
            }
        });
        assert_eq!(rendered.get(), "before");
        let end = model.borrow().len();
        model
            .borrow_mut()
            .replace(BytePos(0)..end, "after")
            .unwrap();
        assert_eq!(model.borrow().version(), model_revision);
        assert!(publication.publish(&*model.borrow()));
        SignalRuntime::settle_derived();
        assert_eq!(
            rendered.get(),
            "after",
            "committed edits must wake rendering"
        );
        let end = model.borrow().len();
        model
            .borrow_mut()
            .replace(end..end, " provisional")
            .unwrap();
        publication.publish_render(model_revision);
        SignalRuntime::settle_derived();
        assert_eq!(rendered.get(), "after provisional");
        assert_eq!(publication.text_signal().peek(), "after");
    });
}

#[test]
fn field_handle_set_text_is_visible_without_pointer_movement() {
    on_main(|| {
        use openapp_text::{BytePos, TextModel};
        let mut model = openapp_text::GapBuffer::new();
        model.replace(BytePos(0)..BytePos(0), "").unwrap();
        model.replace(BytePos(0)..BytePos(0), "").unwrap();
        let builder = openapp_widgets::text_field(model);
        let handle = builder.handle();
        let _widget = builder.build();
        let rendered = derived({
            let handle = handle.clone();
            move || {
                // w3-33: `render_version_signal` is deleted (its one consumer,
                // the Combobox lookalike, is gone); a programmatic edit is
                // committed text, observed through `text_signal`.
                handle.text_signal().get().with(str::to_owned)
            }
        });
        assert_eq!(rendered.get(), "");
        handle.set_text("visible without pointer movement");
        SignalRuntime::settle_derived();
        assert_eq!(rendered.get(), "visible without pointer movement");
        assert_eq!(handle.text_signal().peek(), rendered.get());
    });
}
