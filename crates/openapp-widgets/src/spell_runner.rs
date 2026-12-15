//! Widget adapter for the engine-owned spell session. The engine owns dirty
//! paragraphs, pass coalescing, stale-result rejection and ranges; this adapter
//! supplies the worker transport, weak widget lifetime and precise paint damage.
use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
#[cfg(any(test, feature = "__test-support"))]
use openapp_geo::Locale;
use openapp_signals::{guarded_root_effect, EffectHandle, Signal, SignalBinding};
use openapp_text::{MisspelledSpan, SpellCheckProvider, SpellSession, SpellSessionResult};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// Reactive spellcheck configuration. Bound values and handle writes share the
/// caller's signal. A constant allocates one owner on first use, shared by its
/// builder, handles obtained before build, and the mounted editor.
#[derive(Clone)]
pub struct SpellcheckConfig {
    value: bool,
    binding: Rc<OnceCell<SignalBinding<bool>>>,
}
impl SpellcheckConfig {
    pub(crate) fn into_binding(self) -> SignalBinding<bool> {
        self.binding
            .get_or_init(|| Signal::new(self.value).into())
            .clone()
    }
}
impl From<bool> for SpellcheckConfig {
    fn from(value: bool) -> Self {
        Self {
            value,
            binding: Rc::new(OnceCell::new()),
        }
    }
}
impl From<Signal<bool>> for SpellcheckConfig {
    fn from(value: Signal<bool>) -> Self {
        Self::from(SignalBinding::from(value))
    }
}
impl From<SignalBinding<bool>> for SpellcheckConfig {
    fn from(value: SignalBinding<bool>) -> Self {
        Self {
            value: true,
            binding: Rc::new(OnceCell::from(value)),
        }
    }
}

pub(crate) type SharedSpellProvider = Arc<dyn SpellCheckProvider + Send + Sync>;
pub(crate) type SquiggleDamageMapper =
    Rc<dyn Fn(&[MisspelledSpan], &[MisspelledSpan]) -> Vec<Rect>>;
thread_local! {
    static NEXT_TOKEN: Cell<u64> = const { Cell::new(1) };
    static RUNNERS: RefCell<HashMap<u64, Weak<SpellRunner>>> = RefCell::new(HashMap::new());
}

/// Produces a widget's authored proofing text on demand.
type AuthoredSource = Rc<dyn Fn() -> std::sync::Arc<openapp_text::SpellingText>>;

/// Widget lifetime and damage adapter shared by all five text widgets.
pub(crate) struct SpellRunner {
    token: u64,
    enabled: RefCell<SignalBinding<bool>>,
    allowed: Cell<bool>,
    enabled_effect: RefCell<Option<EffectHandle>>,
    store: RefCell<Option<crate::correction_menu::SharedStore>>,
    store_effect: RefCell<Option<EffectHandle>>,
    text: Rc<dyn Fn() -> String>,
    authored: RefCell<Option<AuthoredSource>>,
    session: RefCell<SpellSession>,
    /// The session's spans as of its last change. The session is only ever
    /// changed inside [`Self::change`], which refreshes this, so a paint
    /// copies the list instead of walking every paragraph for it.
    kept_spans: RefCell<Option<Vec<MisspelledSpan>>>,
    widget: openapp_widget::Attached<openapp_signals::ReadSignal<Option<WidgetId>>>,
    /// The mounted node the landed pass damages (the handle carries its window);
    /// `widget` above stays the liveness key for `mount_lifetime`.
    node: RefCell<Option<openapp_widget::RepaintHandle>>,
    mount_lifetime: RefCell<Option<openapp_widget::MountedCapabilitiesHandle>>,
    damage: RefCell<Option<SquiggleDamageMapper>>,
}
impl SpellRunner {
    pub(crate) fn new(text: Rc<dyn Fn() -> String>) -> Rc<Self> {
        Self::with_initial_provider(text, default_provider())
    }
    #[cfg_attr(debug_assertions, inline(never))]
    fn with_initial_provider(
        text: Rc<dyn Fn() -> String>,
        provider: Option<SharedSpellProvider>,
    ) -> Rc<Self> {
        let token = NEXT_TOKEN.with(|c| {
            let t = c.get();
            c.set(t.wrapping_add(1));
            t
        });
        let session = SpellSession::new(&text());
        let me = Rc::new(Self {
            token,
            enabled: RefCell::new(Signal::new(true).into()),
            allowed: Cell::new(true),
            enabled_effect: RefCell::new(None),
            store: RefCell::new(None),
            store_effect: RefCell::new(None),
            text,
            authored: RefCell::new(None),
            session: RefCell::new(session),
            kept_spans: RefCell::new(None),
            widget: openapp_widget::Attached::new(),
            node: RefCell::new(None),
            mount_lifetime: RefCell::new(None),
            damage: RefCell::new(None),
        });
        RUNNERS.with(|r| r.borrow_mut().insert(token, Rc::downgrade(&me)));
        me.configure_enabled(me.enabled_binding(), true);
        if let Some(provider) = provider {
            me.install_provider(provider);
        }
        me
    }
    /// Snapshot the current owner for menu actions. Open menus retain their store
    /// even when the editor subsequently installs a replacement.
    pub(crate) fn store(&self) -> Option<crate::correction_menu::SharedStore> {
        self.store.borrow().clone()
    }
    pub(crate) fn install_store(self: &Rc<Self>, store: crate::correction_menu::SharedStore) {
        self.store_effect.borrow_mut().take();
        let revision = store
            .try_borrow()
            .ok()
            .and_then(|store| store.revision_signal());
        *self.store.borrow_mut() = Some(store);
        if let Some(revision) = revision {
            let weak = Rc::downgrade(self);
            *self.store_effect.borrow_mut() = Some(guarded_root_effect(move || {
                let _ = revision.get();
                if let Some(runner) = weak.upgrade() {
                    runner.dictionary_changed();
                }
            }));
        }
        self.dictionary_changed();
    }
    pub(crate) fn set_authored_source(
        &self,
        source: Rc<dyn Fn() -> std::sync::Arc<openapp_text::SpellingText>>,
    ) {
        *self.authored.borrow_mut() = Some(source);
    }
    fn source(&self) -> std::sync::Arc<openapp_text::SpellingText> {
        self.authored.borrow().as_ref().map_or_else(
            || std::sync::Arc::new(openapp_text::SpellingText::plain((self.text)())),
            |source| source(),
        )
    }
    pub(crate) fn locale_at(&self, byte: usize) -> openapp_geo::Locale {
        self.source()
            .locale_at(byte, &crate::correction_menu::active_locale())
    }
    pub(crate) fn generation(&self) -> u64 {
        self.session.borrow().generation()
    }
    pub(crate) fn source_is_current(&self) -> bool {
        self.session.borrow().source_matches(&self.source())
    }
    /// Bind configuration to its sole writable owner. Password editors keep the
    /// configured value intact while preventing any effective dictionary work.
    pub(crate) fn configure_enabled(self: &Rc<Self>, enabled: SignalBinding<bool>, allowed: bool) {
        self.enabled_effect.borrow_mut().take();
        *self.enabled.borrow_mut() = enabled.clone();
        self.allowed.set(allowed);
        self.sync_enabled();
        let weak = Rc::downgrade(self);
        let effect = guarded_root_effect(move || {
            let _ = enabled.get();
            if let Some(runner) = weak.upgrade() {
                runner.kick();
            }
        });
        *self.enabled_effect.borrow_mut() = Some(effect);
        self.kick();
    }
    pub(crate) fn enabled_binding(&self) -> SignalBinding<bool> {
        self.enabled.borrow().clone()
    }
    pub(crate) fn enabled(&self) -> bool {
        self.allowed.get() && self.enabled.borrow().peek()
    }
    fn sync_enabled(&self) {
        let enabled = self.enabled();
        self.change(|session| session.set_enabled(enabled));
    }
    /// The registration handle ties async work to the mount, even when a public
    /// editor handle keeps its model and spell runner alive after removal.
    pub(crate) fn attach_mounted(
        self: &Rc<Self>,
        node: &openapp_widget::MountCtx<'_>,
        publication: openapp_signals::ReadSignal<Option<WidgetId>>,
        damage: SquiggleDamageMapper,
    ) {
        *self.mount_lifetime.borrow_mut() = Some(node.arena().mounted_capabilities_handle());
        *self.node.borrow_mut() = Some(node.repaint_handle());
        self.attach_publication(publication, damage);
    }
    /// Unit tests build no `MountCtx`: the lifetime without a mounted node
    /// (the mapper runs; no damage is queued).
    #[cfg(test)]
    fn attach_lifetime(
        self: &Rc<Self>,
        widget: WidgetId,
        damage: SquiggleDamageMapper,
        lifetime: openapp_widget::MountedCapabilitiesHandle,
    ) {
        *self.mount_lifetime.borrow_mut() = Some(lifetime);
        self.attach(widget, damage);
    }
    fn mount_is_live(&self) -> bool {
        let lifetime = self.mount_lifetime.borrow();
        match lifetime.as_ref() {
            Some(lifetime) => self.widget_id().is_some_and(|id| lifetime.is_mounted(id)),
            None => true,
        }
    }
    fn widget_id(&self) -> Option<WidgetId> {
        self.widget
            .peek()
            .and_then(|publication| publication.peek())
    }
    // Unit fixtures have no mounted widget; production receives the editor's
    // existing read-only publication and never stores a copied WidgetId.
    #[cfg(test)]
    fn attach(self: &Rc<Self>, widget: WidgetId, damage: SquiggleDamageMapper) {
        self.attach_publication(Signal::new(Some(widget)).read_only(), damage);
    }
    fn attach_publication(
        self: &Rc<Self>,
        publication: openapp_signals::ReadSignal<Option<WidgetId>>,
        damage: SquiggleDamageMapper,
    ) {
        self.widget.attach(publication);
        *self.damage.borrow_mut() = Some(damage);
        self.kick();
    }
    pub(crate) fn spans(&self) -> Vec<MisspelledSpan> {
        if let Some(kept) = &*self.kept_spans.borrow() {
            return kept.clone();
        }
        let spans = self.session.borrow().spans();
        *self.kept_spans.borrow_mut() = Some(spans.clone());
        spans
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn set_spans(&self, spans: Vec<MisspelledSpan>) {
        let text = self.source();
        self.change(|s| {
            s.update_source(&text);
            s.set_spans(spans);
        });
    }
    /// Read ranges untracked and request only the changed visible bands.
    fn change<T>(&self, change: impl FnOnce(&mut SpellSession) -> T) -> T {
        let before = self.spans();
        let (text_changes, _) = self.session.borrow().text_change();
        let result = change(&mut self.session.borrow_mut());
        let after = self.session.borrow().spans();
        *self.kept_spans.borrow_mut() = Some(after.clone());
        if before == after || !self.mount_is_live() {
            return result;
        }
        let (now, kept) = self.session.borrow().text_change();
        let (before, after) =
            changed_spans(before, after, (now == text_changes + 1).then_some(kept));
        if before.is_empty() && after.is_empty() {
            return result;
        }
        let Some(mapper) = self.damage.borrow().clone() else {
            return result;
        };
        let node = self.node.borrow().clone();
        for rect in mapper(&before, &after) {
            if let Some(node) = &node {
                node.content(rect);
            }
        }
        result
    }
    pub(crate) fn set_enabled(self: &Rc<Self>, enabled: bool) {
        self.enabled.borrow().set_if_changed(enabled);
        self.kick();
    }
    pub(crate) fn provider(&self) -> Option<SharedSpellProvider> {
        self.sync_enabled();
        self.session.borrow().provider()
    }
    pub(crate) fn install_provider(self: &Rc<Self>, provider: SharedSpellProvider) {
        self.change(|s| s.install_provider(provider));
        self.kick();
    }
    pub(crate) fn invalidate(self: &Rc<Self>) {
        self.sync_enabled();
        if self.session.borrow().provider().is_none() {
            return;
        }
        let text = self.source();
        self.change(|s| s.update_source(&text));
        self.kick();
    }
    /// Dictionary mutations change verdicts even when the document bytes match.
    pub(crate) fn dictionary_changed(self: &Rc<Self>) {
        self.change(SpellSession::invalidate_all);
        self.kick();
    }
    pub(crate) fn kick(self: &Rc<Self>) {
        if !self.mount_is_live() {
            return;
        }
        self.sync_enabled();
        // Configuration and damage attribution must be ready before either a
        // default or an explicitly installed provider can observe the text.
        if self.widget_id().is_none() {
            return;
        }
        if self.session.borrow().provider().is_none() {
            return;
        }
        let text = self.source();
        self.change(|s| s.update_source(&text));
        let pass = self.change(|s| s.begin_pass(crate::correction_menu::active_locale()));
        let Some(pass) = pass else {
            return;
        };
        if !openapp_async::spawner_installed() {
            self.deliver(pass.run());
            return;
        }
        let token = self.token;
        openapp_async::spawn_blocking(move || {
            let result = pass.run();
            openapp_async::main_thread_post(move || {
                deliver_to(token, result);
            });
        });
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn scan_blocking(
        self: &Rc<Self>,
        provider: &(dyn SpellCheckProvider + Send + Sync),
        locale: &Locale,
    ) {
        self.sync_enabled();
        let text = self.source();
        self.change(|s| {
            s.update_source(&text);
            s.scan_blocking(provider, locale);
        });
    }
    fn deliver(self: &Rc<Self>, result: SpellSessionResult) {
        if !self.mount_is_live() {
            return;
        }
        self.sync_enabled();
        let store = self.store.borrow().clone();
        let dictionary = match store.as_ref().map(|store| store.try_borrow()).transpose() {
            Ok(dictionary) => dictionary,
            Err(_) => {
                self.change(|s| {
                    s.invalidate_all();
                    s.finish(result);
                });
                return;
            }
        };
        self.change(|s| {
            s.finish_accepting(result, |word, locale| {
                dictionary.as_ref().is_some_and(|store| {
                    store.contains(word, locale) || store.ignored_in_session(word, locale)
                })
            });
        });
        self.kick();
    }
}

/// The spans that went away (`before`'s coordinates) and the spans that are
/// new (`after`'s), for damage.
///
/// An edit moves every span behind it by the edit's growth. Such a span is
/// the same underline under the same word: what moved it, if anything moved
/// on screen, was the edit, and the edit's own damage covers that. Without
/// `kept` (no single change of text between the two lists) the lists are
/// compared as they are.
fn changed_spans(
    before: Vec<MisspelledSpan>,
    after: Vec<MisspelledSpan>,
    kept: Option<openapp_text::SpellTextChange>,
) -> (Vec<MisspelledSpan>, Vec<MisspelledSpan>) {
    let carried = |span: &MisspelledSpan| match kept {
        Some(kept) => kept.carried(*span),
        None => Some(*span),
    };
    let still: std::collections::HashSet<MisspelledSpan> = after.iter().copied().collect();
    let was: std::collections::HashSet<MisspelledSpan> =
        before.iter().filter_map(carried).collect();
    let gone = before
        .iter()
        .filter(|span| !carried(span).is_some_and(|now| still.contains(&now)))
        .copied()
        .collect();
    let new = after
        .into_iter()
        .filter(|span| !was.contains(span))
        .collect();
    (gone, new)
}

impl Drop for SpellRunner {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // Self-prune: the registry must never outlive its runner (and a later
        // token reuse must never resolve to this dead entry).
        //
        // **`try_with`, never `with` (G79).** This `Drop` is reachable during
        // THREAD-LOCAL TEARDOWN, not just from ordinary widget teardown: the
        // runner is held by an `Rc` that the signals graph's effect closures
        // capture, and on the real `request_quit` exit path `RUNNERS`'
        // thread-local is destroyed BEFORE the graph that owns those closures.
        // The graph's own destruction then drops this runner with `RUNNERS`
        // already gone — where `with` panics with `AccessError`, and a panic in
        // a TLS destructor is a FATAL ABORT, not a recoverable unwind. That
        // aborted every clean ⌘Q (SIGABRT, 6/6 reproducible) and took the whole
        // exit-time teardown with it, so no clean-exit work could ever run.
        // Losing the prune when the map is already destroyed is a no-op by
        // construction: the entry dies with the map.
        let _ = RUNNERS.try_with(|r| {
            r.borrow_mut().remove(&self.token);
        });
    }
}

/// Resolve a marshaled delivery back to its runner and apply it. Runs on the
/// MAIN thread (inside `drain_main_thread_queue`). A vanished widget — token
/// absent, or `Weak` upgrade failed — silently drops the result.
#[cfg_attr(debug_assertions, inline(never))]
fn deliver_to(token: u64, result: SpellSessionResult) {
    let runner = RUNNERS.with(|r| r.borrow().get(&token).and_then(Weak::upgrade));
    if let Some(runner) = runner {
        runner.deliver(result);
    }
}

/// This build's default provider when `spellcheck` is on: the macOS system
/// dictionary, Windows system spelling or Linux Hunspell dictionaries.
///
/// Returning `None` (rather than the inert `NoOpSpellChecker`) is deliberate:
/// the no-op backend reports every word correct, so a pass against it can only
/// ever produce an empty span set — spawning one would burn a worker per edit
/// to compute nothing.
pub(crate) fn default_provider() -> Option<SharedSpellProvider> {
    openapp_platform_services::spellcheck::default_provider()
}

#[cfg(test)]
mod g79_teardown_tests {
    //! **a `Drop` reachable from thread-local TEARDOWN must not touch a
    //! destroyed thread-local.**
    //!
    //! The shipping symptom was a SIGABRT on every clean ⌘Q (consumer-measured
    //! 6/6, `cannot access a Thread Local Storage value during or after
    //! destruction` panicking inside this module's `Drop`). The chain: the
    //! signals graph's effect closures capture the runner's `Rc`; on the real
    //! `request_quit` exit path `RUNNERS`' TLS is destroyed BEFORE that graph,
    //! so the graph's own teardown drops the runner into an already-dead
    //! registry. A panic in a TLS destructor aborts the process outright.
    //!
    //! The witness reproduces the ORDER rather than mocking it. Rust registers
    //! a thread-local's destructor on FIRST ACCESS and those destructors run in
    //! REVERSE registration order, so the holder is touched FIRST (registered
    //! first => destroyed LAST) and the runner is created afterwards (`RUNNERS`
    //! registers later => destroyed FIRST). That is the app's real order: the
    //! long-lived signals graph is established at start-up, the per-widget
    //! spell registry after it. At HEAD-before-fix the spawned thread's exit
    //! therefore aborts the whole test process (that IS the defect); with the
    //! fix the thread exits cleanly and `join` returns.
    //!
    //! Getting that order backwards is a FALSE GREEN: this witness's first
    //! draft touched `RUNNERS` first and PASSED against the unfixed `Drop`,
    //! because the holder was then torn down while the registry was still
    //! alive. `the_registry_is_destroyed_before_the_holder` pins the ordering
    //! premise itself so the witness cannot rot back into that no-op.

    use super::SpellRunner;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};

    thread_local! {
        /// The runner's parking slot — stands in for the signals graph that
        /// owns the runner's `Rc` in the shipping app.
        static PARKED: RefCell<Option<Rc<SpellRunner>>> = const { RefCell::new(None) };
    }

    /// THE regression witness: a runner still owned at thread exit — the
    /// position the signals graph holds it in — must not abort the process.
    #[test]
    fn dropping_a_runner_during_tls_teardown_does_not_abort() {
        // This witness deliberately destroys the signal-owning thread. Isolate
        // it from the process-global affinity of the ordinary test worker.
        const CHILD: &str = "OPENAPP_SPELL_TLS_CHILD";
        if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "spell_runner::g79_teardown_tests::dropping_a_runner_during_tls_teardown_does_not_abort", "--nocapture"])
                .env(CHILD, "1")
                .status().unwrap();
            assert!(status.success(), "isolated TLS teardown witness failed");
            return;
        }
        let worker = std::thread::spawn(|| {
            // Touch the holder FIRST: registered first => destroyed LAST, the
            // signals graph's position relative to the spell registry.
            PARKED.with(|p| assert!(p.borrow().is_none()));
            // Now the registry registers — later, so it is destroyed FIRST.
            let runner = SpellRunner::new(Rc::new(String::new));
            assert_eq!(Rc::strong_count(&runner), 1, "the registry holds a Weak");
            // Park the ONLY strong ref where teardown will drop it.
            PARKED.with(|p| *p.borrow_mut() = Some(runner));
        });
        worker
            .join()
            .expect("the worker thread must reach TLS teardown and exit cleanly");
    }

    /// Whether `RUNNERS` was ALREADY destroyed when the later-registered
    /// holder was torn down — the premise the witness above depends on.
    static REGISTRY_DIED_FIRST: AtomicBool = AtomicBool::new(false);

    /// Records, from inside a teardown-time `Drop`, whether the registry TLS
    /// is still reachable at that moment.
    struct OrderCanary;

    impl Drop for OrderCanary {
        #[cfg_attr(debug_assertions, inline(never))]
        fn drop(&mut self) {
            REGISTRY_DIED_FIRST.store(super::RUNNERS.try_with(|_| ()).is_err(), Ordering::SeqCst);
        }
    }

    /// **The premise arm.** Pins the destruction ORDER the witness above
    /// relies on: a holder registered BEFORE the registry is torn down AFTER
    /// it, so a `Drop` parked in that holder really does run with `RUNNERS`
    /// already gone. Without this arm, an ordering change (or a re-ordered
    /// first draft) would silently turn the witness into a no-op that passes
    /// against the unfixed `Drop`.
    #[test]
    fn the_registry_is_destroyed_before_the_holder() {
        thread_local! {
            static CANARY: RefCell<Option<OrderCanary>> = const { RefCell::new(None) };
        }
        std::thread::spawn(|| {
            // Registered first => destroyed last.
            CANARY.with(|c| assert!(c.borrow().is_none()));
            // Registered second => destroyed first.
            super::RUNNERS.with(|_| ());
            CANARY.with(|c| *c.borrow_mut() = Some(OrderCanary));
        })
        .join()
        .expect("the ordering probe thread exits cleanly");
        assert!(
            REGISTRY_DIED_FIRST.load(Ordering::SeqCst),
            "PREMISE BROKEN: the registry TLS was still alive when the \
             later-torn-down holder dropped — the teardown witness would be a \
             false green. Re-derive the registration order."
        );
    }

    /// The ordinary path stays intact: a runner dropped while its registry is
    /// alive still self-prunes, so a later token reuse cannot resolve to it.
    #[test]
    fn dropping_a_runner_normally_still_prunes_the_registry() {
        crate::test_worker::on_main(|| {
            let runner = SpellRunner::new(Rc::new(String::new));
            let token = runner.token;
            assert!(
                super::RUNNERS.with(|r| r.borrow().contains_key(&token)),
                "a live runner is registered"
            );
            drop(runner);
            assert!(
                !super::RUNNERS.with(|r| r.borrow().contains_key(&token)),
                "dropping the runner prunes its registry entry"
            );
        });
    }
}

#[cfg(test)]
mod v6_session_integration {
    use super::*;
    use std::sync::Mutex;

    struct Counting(Arc<Mutex<Vec<String>>>);
    impl SpellCheckProvider for Counting {
        fn check_word(&self, word: &str, _: &Locale) -> openapp_text::WordVerdict {
            self.0.lock().unwrap().push(word.to_owned());
            openapp_text::WordVerdict::MisSpelled
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }

    #[test]
    fn edit_only_rescans_touched_paragraph_and_keeps_shifted_suffix() {
        crate::test_worker::on_main(|| {
            let text = Rc::new(RefCell::new("first\nmiddle\nlast".to_string()));
            let source = Rc::clone(&text);
            let runner = SpellRunner::new(Rc::new(move || source.borrow().clone()));
            let calls = Arc::new(Mutex::new(Vec::new()));
            runner.install_provider(Arc::new(Counting(Arc::clone(&calls))));
            // Fixture id: isolated runner fixture, no arena routing asserted
            runner.attach(
                WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap()),
                Rc::new(|_, _| Vec::new()),
            );
            calls.lock().unwrap().clear();
            *text.borrow_mut() = "first\nlongermiddle\nlast".into();
            runner.invalidate();
            runner.invalidate(); // repeated edit notifications must not force a full scan
            assert_eq!(
                *calls.lock().unwrap(),
                vec!["longermiddle"],
                "only the edited paragraph may be checked"
            );
            assert_eq!(
                runner.spans(),
                vec![
                    MisspelledSpan { start: 0, end: 5 },
                    MisspelledSpan { start: 6, end: 18 },
                    MisspelledSpan { start: 19, end: 23 }
                ]
            );
        });
    }
}

#[cfg(test)]
mod reactive_configuration_tests {
    use super::*;
    use openapp_signals::SignalRuntime;
    use std::sync::Mutex;

    struct Dictionary {
        calls: Arc<Mutex<Vec<String>>>,
        incorrect: bool,
    }
    impl SpellCheckProvider for Dictionary {
        fn check_word(&self, word: &str, _: &Locale) -> openapp_text::WordVerdict {
            self.calls.lock().unwrap().push(word.to_owned());
            if self.incorrect {
                openapp_text::WordVerdict::MisSpelled
            } else {
                openapp_text::WordVerdict::Correct
            }
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }
    fn dictionary(incorrect: bool) -> (SharedSpellProvider, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(Dictionary {
                calls: calls.clone(),
                incorrect,
            }),
            calls,
        )
    }
    fn runner() -> Rc<SpellRunner> {
        SpellRunner::with_initial_provider(Rc::new(|| "wrong".into()), None)
    }
    fn attach(runner: &Rc<SpellRunner>) {
        // Fixture id: isolated adapter fixture; no arena routing asserted
        let id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        runner.attach(id, Rc::new(|_, _| vec![]));
    }
    fn configured(value: bool) -> (Rc<SpellRunner>, Signal<bool>) {
        let runner = runner();
        let enabled = Signal::new(value);
        runner.configure_enabled(enabled.clone().into(), true);
        (runner, enabled)
    }

    /// An edit moves the spans behind it; only spans that appear or go
    /// away are damage.
    #[test]
    fn spans_an_edit_only_moved_are_not_damage() {
        let span = |start, end| MisspelledSpan { start, end };
        let mut session = SpellSession::new("teh one\nfine\nteh three\n");
        session.set_spans(vec![span(0, 3), span(13, 16)]);
        let before = session.spans();
        let (changes, _) = session.text_change();
        // One character typed into the middle line.
        session.update("teh one\nfinee\nteh three\n");
        let after = session.spans();
        assert_eq!(after, vec![span(0, 3), span(14, 17)]);
        let (now, kept) = session.text_change();
        assert_eq!(now, changes + 1);
        assert_eq!(
            changed_spans(before.clone(), after.clone(), Some(kept)),
            (vec![], vec![])
        );
        // Compared as they are, the moved span reads as one gone and one new.
        assert_eq!(
            changed_spans(before.clone(), after.clone(), None),
            (vec![span(13, 16)], vec![span(14, 17)])
        );
        // An edit inside a marked line takes that line's span away, and
        // leaves the others alone.
        session.update("thee one\nfinee\nteh three\n");
        let (_, kept) = session.text_change();
        assert_eq!(
            changed_spans(after, session.spans(), Some(kept)),
            (vec![span(0, 3)], vec![])
        );
        // A span that is new where a kept one was is new, not moved.
        let (_, kept) = session.text_change();
        assert_eq!(
            changed_spans(
                vec![span(14, 17)],
                vec![span(15, 18), span(20, 22)],
                Some(kept)
            ),
            (vec![], vec![span(20, 22)])
        );
    }

    #[test]
    fn explicit_install_defers_dictionary_work_until_mount() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            assert!(calls.lock().unwrap().is_empty());
            attach(&runner);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
            assert_eq!(runner.spans(), [MisspelledSpan { start: 0, end: 5 }]);
        });
    }
    #[test]
    fn initial_provider_uses_same_deferred_startup_path() {
        crate::test_worker::on_main(|| {
            let (provider, calls) = dictionary(true);
            let runner =
                SpellRunner::with_initial_provider(Rc::new(|| "wrong".into()), Some(provider));
            assert!(calls.lock().unwrap().is_empty());
            attach(&runner);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
        });
    }
    #[test]
    fn initial_provider_respects_configuration_applied_before_mount() {
        crate::test_worker::on_main(|| {
            let (provider, calls) = dictionary(true);
            let runner =
                SpellRunner::with_initial_provider(Rc::new(|| "wrong".into()), Some(provider));
            runner.configure_enabled(Signal::new(false).into(), true);
            attach(&runner);
            assert!(calls.lock().unwrap().is_empty());
            runner.set_enabled(true);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
        });
    }
    #[test]
    fn repeated_attach_and_kick_do_not_rescan_clean_text() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            attach(&runner);
            attach(&runner);
            runner.kick();
            assert_eq!(calls.lock().unwrap().len(), 1);
        });
    }
    #[test]
    fn default_binding_is_reactive_without_explicit_builder_configuration() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            attach(&runner);
            runner.enabled_binding().set_if_changed(false);
            SignalRuntime::flush();
            assert!(runner.spans().is_empty());
            runner.enabled_binding().set_if_changed(true);
            SignalRuntime::flush();
            assert_eq!(calls.lock().unwrap().len(), 2);
        });
    }
    #[test]
    fn external_disable_clears_existing_spans() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            let (provider, _) = dictionary(true);
            runner.install_provider(provider);
            attach(&runner);
            source.set(false);
            SignalRuntime::flush();
            assert!(runner.spans().is_empty());
            assert!(runner.provider().is_none());
        });
    }
    #[test]
    fn external_reenable_scans_without_edit() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(false);
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            attach(&runner);
            source.set(true);
            SignalRuntime::flush();
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
            assert!(!runner.spans().is_empty());
        });
    }
    #[test]
    fn handle_style_write_updates_external_source() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            runner.set_enabled(false);
            assert!(!source.peek());
            source.set(true);
            SignalRuntime::flush();
            assert!(runner.enabled_binding().peek());
        });
    }
    #[test]
    fn projected_binding_preserves_other_configuration_fields() {
        crate::test_worker::on_main(|| {
            let source = Signal::new((true, 17_u32));
            let binding = source.project(|v| v.0, |v, enabled| v.0 = enabled);
            let runner = runner();
            runner.configure_enabled(binding, true);
            runner.set_enabled(false);
            assert_eq!(source.peek(), (false, 17));
        });
    }
    #[test]
    fn password_gate_never_overwrites_configured_source() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let source = Signal::new(true);
            runner.configure_enabled(source.clone().into(), false);
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            attach(&runner);
            runner.set_enabled(false);
            runner.set_enabled(true);
            SignalRuntime::flush();
            assert!(source.peek());
            assert!(!runner.enabled());
            assert!(runner.provider().is_none());
            assert!(calls.lock().unwrap().is_empty());
        });
    }
    #[test]
    fn replacing_bound_source_retires_previous_observation() {
        crate::test_worker::on_main(|| {
            let (runner, old) = configured(true);
            let next = Signal::new(false);
            runner.configure_enabled(next.clone().into(), true);
            old.set(false);
            old.set(true);
            SignalRuntime::flush();
            assert!(!runner.enabled());
            runner.set_enabled(true);
            assert!(next.peek());
        });
    }
    #[test]
    fn provider_replacement_rescans_unchanged_text() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (bad, _) = dictionary(true);
            runner.install_provider(bad);
            attach(&runner);
            let (good, calls) = dictionary(false);
            runner.install_provider(good);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
            assert!(runner.spans().is_empty());
        });
    }
    #[test]
    fn disabled_provider_replacement_stays_idle_until_enabled() {
        crate::test_worker::on_main(|| {
            let (runner, _) = configured(false);
            attach(&runner);
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            assert!(calls.lock().unwrap().is_empty());
            runner.set_enabled(true);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
        });
    }
    #[test]
    fn pending_pass_is_rejected_after_external_disable_before_flush() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            let (provider, _) = dictionary(true);
            runner.install_provider(provider);
            let result = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::EN_US)
                .unwrap()
                .run();
            source.set(false);
            runner.deliver(result);
            assert!(runner.spans().is_empty());
        });
    }
    #[test]
    fn pending_pass_from_replaced_dictionary_is_rejected() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (provider, _) = dictionary(true);
            runner.install_provider(provider);
            let result = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::EN_US)
                .unwrap()
                .run();
            let (replacement, calls) = dictionary(false);
            runner.install_provider(replacement);
            runner.deliver(result);
            attach(&runner);
            assert_eq!(*calls.lock().unwrap(), ["wrong"]);
            assert!(runner.spans().is_empty());
        });
    }
    #[test]
    fn pending_result_after_runner_drop_cannot_recreate_it() {
        crate::test_worker::on_main(|| {
            let runner = runner();
            let (provider, _) = dictionary(true);
            runner.install_provider(provider);
            let result = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::EN_US)
                .unwrap()
                .run();
            let token = runner.token;
            let weak = Rc::downgrade(&runner);
            drop(runner);
            deliver_to(token, result);
            assert!(weak.upgrade().is_none());
            assert!(!RUNNERS.with(|r| r.borrow().contains_key(&token)));
        });
    }
    #[test]
    fn retired_mount_rejects_pending_result_even_with_retained_runner() {
        crate::test_worker::on_main(|| {
            let mut arena = openapp_widget::WidgetArena::new();
            let id = arena.insert(Box::new(crate::spacer())).0;
            arena.register_size_reporter(
                id,
                Signal::new(openapp_geo::Size {
                    width: 10.0,
                    height: 10.0,
                }),
            );
            let runner = runner();
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            let result = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::EN_US)
                .unwrap()
                .run();
            let damage = Rc::new(Cell::new(0));
            let count = damage.clone();
            runner.attach_lifetime(
                id,
                Rc::new(move |_, _| {
                    count.set(count.get() + 1);
                    vec![]
                }),
                arena.mounted_capabilities_handle(),
            );
            drop(arena.remove(id));
            runner.deliver(result);
            assert!(runner.spans().is_empty());
            runner.set_enabled(false);
            runner.set_enabled(true);
            assert_eq!(calls.lock().unwrap().len(), 1);
            assert_eq!(damage.get(), 0);
        });
    }
    #[test]
    fn dropped_mount_registry_prevents_new_provider_work_and_damage() {
        crate::test_worker::on_main(|| {
            let mut arena = openapp_widget::WidgetArena::new();
            let id = arena.insert(Box::new(crate::spacer())).0;
            arena.register_size_reporter(
                id,
                Signal::new(openapp_geo::Size {
                    width: 10.0,
                    height: 10.0,
                }),
            );
            let runner = runner();
            let damage = Rc::new(Cell::new(0));
            let count = damage.clone();
            runner.attach_lifetime(
                id,
                Rc::new(move |_, _| {
                    count.set(count.get() + 1);
                    vec![]
                }),
                arena.mounted_capabilities_handle(),
            );
            runner.set_spans(vec![MisspelledSpan { start: 0, end: 5 }]);
            assert_eq!(damage.get(), 1);
            drop(arena);
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            assert!(calls.lock().unwrap().is_empty());
            assert_eq!(damage.get(), 1);
        });
    }
    #[test]
    fn reactive_observer_does_not_keep_runner_alive() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            let weak = Rc::downgrade(&runner);
            drop(runner);
            source.set(false);
            SignalRuntime::flush();
            assert!(weak.upgrade().is_none());
        });
    }
    #[test]
    fn missing_provider_remains_idle_across_configuration_changes() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            attach(&runner);
            source.set(false);
            SignalRuntime::flush();
            source.set(true);
            SignalRuntime::flush();
            assert!(runner.spans().is_empty());
            assert!(runner.provider().is_none());
        });
    }
    #[test]
    fn first_scan_reads_latest_premount_text() {
        crate::test_worker::on_main(|| {
            let text = Rc::new(RefCell::new("old".to_string()));
            let read = text.clone();
            let runner =
                SpellRunner::with_initial_provider(Rc::new(move || read.borrow().clone()), None);
            let (provider, calls) = dictionary(true);
            runner.install_provider(provider);
            *text.borrow_mut() = "new".into();
            runner.invalidate();
            attach(&runner);
            assert_eq!(*calls.lock().unwrap(), ["new"]);
        });
    }
    #[test]
    fn enablement_changes_damage_only_changed_spans() {
        crate::test_worker::on_main(|| {
            let (runner, source) = configured(true);
            let (provider, _) = dictionary(true);
            runner.install_provider(provider);
            let damage = Rc::new(RefCell::new(Vec::new()));
            let record = damage.clone();
            // Fixture id: mapper witness returns no routed damage rectangles
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            runner.attach(
                id,
                Rc::new(move |before, after| {
                    record.borrow_mut().push((before.to_vec(), after.to_vec()));
                    vec![]
                }),
            );
            source.set(false);
            SignalRuntime::flush();
            source.set(false);
            SignalRuntime::flush();
            let span = vec![MisspelledSpan { start: 0, end: 5 }];
            assert_eq!(*damage.borrow(), [(vec![], span.clone()), (span, vec![])]);
        });
    }
    #[test]
    fn cloned_constant_configuration_shares_prebuild_handle_owner() {
        crate::test_worker::on_main(|| {
            let config = SpellcheckConfig::from(true);
            let first = config.clone().into_binding();
            let second = config.into_binding();
            first.set_if_changed(false);
            assert!(!second.peek());
        });
    }
    #[test]
    fn independent_constant_configurations_have_independent_owners() {
        crate::test_worker::on_main(|| {
            let first = SpellcheckConfig::from(true).into_binding();
            let second = SpellcheckConfig::from(true).into_binding();
            first.set_if_changed(false);
            assert!(second.peek());
        });
    }
    #[test]
    fn signal_configuration_clones_alias_caller_owner() {
        crate::test_worker::on_main(|| {
            let source = Signal::new(true);
            let config = SpellcheckConfig::from(source.clone());
            let first = config.clone().into_binding();
            let second = config.into_binding();
            first.set_if_changed(false);
            assert!(!source.peek());
            assert!(!second.peek());
        });
    }
}

#[cfg(test)]
mod cowriter_g245_checks {
    use super::*;
    use openapp_text::{SpellCheckStore, WordVerdict};
    struct Reject;
    impl SpellCheckProvider for Reject {
        fn check_word(&self, _: &str, _: &Locale) -> WordVerdict {
            WordVerdict::MisSpelled
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }
    struct Store {
        known: Rc<Cell<bool>>,
        epoch: Signal<u64>,
        locales: Rc<RefCell<Vec<Locale>>>,
    }
    impl SpellCheckStore for Store {
        fn add(&mut self, _: &str, _: &Locale) {
            self.known.set(true);
            self.epoch.update(|v| *v += 1);
        }
        fn ignore_in_session(&mut self, _: &str, _: &Locale) {
            self.known.set(true);
            self.epoch.update(|v| *v += 1);
        }
        fn contains(&self, _: &str, locale: &Locale) -> bool {
            self.locales.borrow_mut().push(locale.clone());
            self.known.get()
        }
        fn ignored_in_session(&self, _: &str, _: &Locale) -> bool {
            false
        }
        fn revision_signal(&self) -> Option<openapp_signals::ReadSignal<u64>> {
            Some(self.epoch.read_only())
        }
    }
    #[test]
    fn learned_verdicts_and_removal_rescan_unchanged_source_without_losing_provider_control() {
        crate::test_worker::on_main(|| {
            let runner = SpellRunner::with_initial_provider(
                Rc::new(|| "Zxqword".into()),
                Some(Arc::new(Reject)),
            );
            let known = Rc::new(Cell::new(true));
            let epoch = Signal::new(0);
            let locales = Rc::new(RefCell::new(Vec::new()));
            runner.install_store(Rc::new(RefCell::new(Store {
                known: known.clone(),
                epoch: epoch.clone(),
                locales: locales.clone(),
            })));
            let pass = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::default())
                .unwrap();
            runner.deliver(pass.run());
            assert!(runner.spans().is_empty());
            assert!(!locales.borrow().is_empty());
            known.set(false);
            epoch.set(1);
            openapp_signals::SignalRuntime::flush();
            let pass = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::default())
                .unwrap();
            runner.deliver(pass.run());
            assert_eq!(runner.spans(), vec![MisspelledSpan { start: 0, end: 7 }]);
            let old = runner.generation();
            runner.dictionary_changed();
            let pass = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::default())
                .unwrap();
            known.set(true);
            epoch.set(2);
            openapp_signals::SignalRuntime::flush();
            assert!(runner.generation() > old);
            runner.deliver(pass.run());
            assert!(
                runner.spans().is_empty(),
                "stale rejected pass cannot restore an underline"
            );
        });
    }
    #[test]
    fn replacing_store_retires_subscription_and_open_menu_keeps_original_owner() {
        crate::test_worker::on_main(|| {
            let runner = SpellRunner::with_initial_provider(Rc::new(|| "wrong".into()), None);
            let old_epoch = Signal::new(0);
            let new_epoch = Signal::new(0);
            let old: crate::correction_menu::SharedStore = Rc::new(RefCell::new(Store {
                known: Rc::new(Cell::new(false)),
                epoch: old_epoch.clone(),
                locales: Default::default(),
            }));
            let new: crate::correction_menu::SharedStore = Rc::new(RefCell::new(Store {
                known: Rc::new(Cell::new(false)),
                epoch: new_epoch.clone(),
                locales: Default::default(),
            }));
            runner.install_store(old.clone());
            let menu_store = runner.store().unwrap();
            runner.install_store(new.clone());
            assert!(Rc::ptr_eq(&runner.store().unwrap(), &new));
            assert!(Rc::ptr_eq(&menu_store, &old));
            openapp_signals::SignalRuntime::flush();
            let generation = runner.generation();
            old_epoch.set(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                runner.generation(),
                generation,
                "old revision subscription retired"
            );
            new_epoch.set(1);
            openapp_signals::SignalRuntime::flush();
            assert!(runner.generation() > generation);
        });
    }
    #[test]
    fn borrowed_dictionary_refuses_publication_and_releases_the_active_pass() {
        crate::test_worker::on_main(|| {
            let runner = SpellRunner::with_initial_provider(
                Rc::new(|| "wrong".into()),
                Some(Arc::new(Reject)),
            );
            let store: crate::correction_menu::SharedStore = Rc::new(RefCell::new(Store {
                known: Rc::new(Cell::new(true)),
                epoch: Signal::new(0),
                locales: Rc::new(RefCell::new(Vec::new())),
            }));
            runner.install_store(store.clone());
            let pass = runner
                .session
                .borrow_mut()
                .begin_pass(Locale::default())
                .unwrap();
            let borrow = store.borrow_mut();
            runner.deliver(pass.run());
            assert!(runner.spans().is_empty());
            drop(borrow);
            assert!(
                runner
                    .session
                    .borrow_mut()
                    .begin_pass(Locale::default())
                    .is_some(),
                "borrow refusal must not wedge the pass slot"
            );
        });
    }
}
