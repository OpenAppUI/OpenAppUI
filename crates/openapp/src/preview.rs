//! Isolated component fixtures using the ordinary app, ownership and reload paths.
//! The native runner follows OS locale/text scale; headless matrices use the same
//! factories with `testing::Ui::configure`. No per-component mock OS is installed.
use crate::prelude::*;
use crate::{Appearance, RetainedPane};
use std::{cell::RefCell, rc::Rc};

type Factory<S> = Rc<dyn Fn() -> S>;
type View<S> = Rc<dyn Fn(&S) -> Box<dyn Widget>>;

/// One of the runner's own toolbar words, by its key in the framework catalog
/// (`preview-*` in the bundled widget catalogs), in the active language. The
/// lookup is a runtime one: this crate's `tr!` checks keys against an app's
/// catalog directory, not the framework's.
fn word(key: &'static str) -> crate::ReadSignal<String> {
    crate::derived(move || crate::translate(key, &crate::TranslationArgs::new()).into_owned())
}

/// A small named-fixture runner. Reset/case selection creates a new model scope;
/// hot reload rebuilds the view with the current model. Factories should supply
/// deterministic services instead of reaching a live backend.
///
/// The runner's own toolbar (its name, Reset, and the three appearance buttons)
/// is worded from the bundled widget catalogs, like every framework string. An
/// app that layers no catalogs stays in English, so [`Self::run`] shows English;
/// to preview another language, [`Self::build`] the app, layer the catalogs
/// with [`WidgetApp::translations`] and hand it to [`run_app`]. Case names are
/// shown as written.
pub struct Preview<S> {
    title: String,
    cases: Vec<(String, Factory<S>)>,
    view: View<S>,
    size: Size,
    initial: usize,
}
impl<S: 'static> Preview<S> {
    /// Define the first named fixture and the ordinary component view function.
    pub fn new<W: Widget + 'static>(
        name: impl Into<String>,
        factory: impl Fn() -> S + 'static,
        view: impl Fn(&S) -> W + 'static,
    ) -> Self {
        let name = name.into();
        Self {
            title: name.clone(),
            cases: vec![(name, Rc::new(factory))],
            view: Rc::new(move |state| view(state).into_boxed_widget()),
            size: Size {
                width: 800.0,
                height: 600.0,
            },
            initial: 0,
        }
    }
    /// Add another state of the same component. Names must be unique.
    ///
    /// # Panics
    ///
    /// Panics when `name` repeats a case already added.
    pub fn case(mut self, name: impl Into<String>, factory: impl Fn() -> S + 'static) -> Self {
        let name = name.into();
        assert!(
            !self.cases.iter().any(|(known, _)| known == &name),
            "duplicate preview case: {name}"
        );
        self.cases.push((name, Rc::new(factory)));
        self
    }
    /// Choose the initial fixture by name.
    ///
    /// # Panics
    ///
    /// Panics when no case added so far is named `name`.
    pub fn selected(mut self, name: &str) -> Self {
        self.initial = self
            .cases
            .iter()
            .position(|(known, _)| known == name)
            .unwrap_or_else(|| panic!("unknown preview case: {name}"));
        self
    }
    /// Initial logical native-window size. Resizing keeps the mounted component.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
    /// Build the same app for native preview or application UI tests.
    pub fn build(self) -> WidgetApp {
        let cases = Rc::new(self.cases);
        let view = self.view;
        let initial = self.initial;
        let initial_factory = cases[initial].1.clone();
        let (app, (_, _, _, appearance)) = WidgetApp::build(
            move || {
                (
                    Signal::new(initial),
                    Signal::new(0u64),
                    Rc::new(RefCell::new(RetainedPane::new(|| initial_factory()))),
                    Signal::new(Appearance::Auto),
                )
            },
            move |(active, revision, current, appearance)| {
                let mut controls = toolbar().accessibility_label(word("preview-controls"));
                for (index, (name, factory)) in cases.iter().enumerate() {
                    let choose = button(name.clone()).variant(ButtonVariant::Toolbar);
                    let factory = factory.clone();
                    choose.clicked().listen(clone_capture!(
                        [active, revision, current],
                        move |_| {
                            let next = RetainedPane::new(|| factory());
                            current.replace(next);
                            active.set(index);
                            revision.update(|r| *r += 1);
                        }
                    ));
                    controls = controls.child(choose);
                }
                let reset = button(word("preview-reset-fixture")).variant(ButtonVariant::Toolbar);
                reset.clicked().listen(clone_capture!(
                    [cases, active, revision, current],
                    move |_| {
                        let next = RetainedPane::new(|| cases[active.peek()].1());
                        current.replace(next);
                        revision.update(|r| *r += 1);
                    }
                ));
                controls = controls.child(reset);
                for (key, value) in [
                    ("preview-appearance-light", Appearance::Light),
                    ("preview-appearance-dark", Appearance::Dark),
                    ("preview-appearance-system", Appearance::Auto),
                ] {
                    let toggle = button(word(key)).variant(ButtonVariant::Toolbar);
                    toggle
                        .clicked()
                        .listen(clone_capture!([appearance], move |_| appearance.set(value)));
                    controls = controls.child(toggle);
                }
                let component = dynamic(
                    revision.clone(),
                    (current.clone(), view.clone()),
                    |_, (current, view)| view(&current.borrow()),
                );
                WidgetApp::root(
                    column()
                        .gap(12.0)
                        .child(controls)
                        .child(component.fill())
                        .fill(),
                )
            },
        );
        app.appearance(appearance)
    }
    /// Open a normal application window. Enable/install the existing DevTools
    /// integration in the caller; the preview uses that same inspected runtime.
    pub fn run(self) -> Result<(), PlatformError> {
        let config = WindowConfig::default()
            .title(self.title.clone())
            .size(self.size);
        run_app(config, self.build())
    }
}
