//! [`Wizard`] — a multi-step, linear flow container.
//!
//! A `Wizard` registers N ordered pages and shows EXACTLY ONE at a time — the
//! page selected by a caller-owned `current_step: Signal<usize>`. It is the
//! `Stack` / `Sidebar` / `Splitter` / `DisclosureGroup` structural-placement
//! container family, specialized: instead of placing every child, the Wizard
//! places ONLY `page[current]` at the content rect (upper band) and collapses
//! every inactive page to a degenerate / off-screen rect, then places the
//! Back / Next-or-Finish / (Cancel) chrome `Button`s in a bottom footer band.
//!
//! # Self-managing (REACTIVE-SWAP P0 fence — BINDING)
//!
//! The reactive subtree-swap mechanism (`dynamic`/`for_each`/`show`/…) is DEAD
//! on the real prod mount path, so the Wizard NEVER uses a reactive-swap node.
//! The active page is selected purely inside [`Wizard::structural_placement`] by
//! reading `self.current_step.get()` — the LANDED `DisclosureGroup` Fix-A
//! mechanism (`disclosure_group.rs` reads `expanded.get()` in
//! `structural_placement`). `structural_placement` runs under the connected
//! reconcile's `push_widget_tracking(self, LayoutAffecting)` guard, so the
//! `.get()` registers a `(wizard, current_step, LayoutAffecting)` reactive edge:
//! a later `current_step.set(n)` marks the Wizard layout-dirty and re-solves the
//! layout with the new active page. No reactive node anywhere; no new mechanism,
//! no new `Widget` hook, no new dependency — the Wizard only IMPLEMENTS the
//! existing structural hooks.
//!
//! # Scope
//!
//! The FOUNDATION ships the linear page-registration + active-page
//! placement + the `__advance_for_test` / `__back_for_test` step backdoors. The
//! chrome/validation layer adds, ON TOP of the foundation:
//!
//! - the per-page validity flag ([`WizardPage::valid`], `impl Into<MaybeSignal<bool>>`,
//!   default always-valid) gating `Next`;
//! - the Back / Next-or-Finish / (optional Cancel) chrome `Button` children
//!   (registered into the arena alongside the pages, placed in a footer band by
//!   `structural_placement`, and yielded by `children()`);
//! - the shared validated-advance gate `resolve_advance` (read the ACTIVE
//!   page's validator, then `current_step.set(n + 1)` ONLY if valid), run by BOTH
//!   the live `Next` button's `clicked()` subscriber AND the `Wizard::__try_advance_for_test`
//!   backdoor — so a witness drives the SAME production gate, never a test-only path;
//! - the `finished()` / `cancelled()` one-shot [`Event`] accessors (fired by
//!   `Finish` / `Cancel`);
//! - the [`Widget::accessibility`] override returning `AxRole::Generic` "Step N of M".
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_signals::{derived, Event, EventSubscription, Signal};

use openapp_widget::{ClickEvent, MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena};

use crate::bundled_i18n::tr;
use crate::button::button;

/// The footer-band height the chrome `Button`s are laid into, below the active
/// page's content region. The active page occupies the upper band (the box less
/// this footer); the chrome buttons occupy the bottom `FOOTER_HEIGHT` strip. A
/// modest fixed band — the buttons solve their own intrinsic size and are
/// centered vertically within it.
const FOOTER_HEIGHT: f32 = 32.0;

// Card `padding-defaults`: the horizontal gap between adjacent footer chrome
// buttons (retired `FOOTER_GAP`, 8) is `defaults::wizard_footer_gap`, stamped
// from the covering cascade into `Wizard::footer_gap`.

/// One ordered step of a [`Wizard`]: a content body + a title + an optional
/// per-page validity flag.
///
/// A struct builder VALUE (not a trait) carrying `content: Box<dyn Widget>` +
/// `title: MaybeSignal<String>` + `valid: MaybeSignal<bool>`, mirroring the value-carrying
/// `RadioOption` / `FormField` idiom — it sidesteps a generic-over-page-type
/// explosion. The validator (`valid`) defaults to always-valid; set it with
/// [`WizardPage::valid`] (the `Button::disabled` reactive-builder idiom).
pub struct WizardPage {
    /// The page's content body. With a live ambient build cx
    /// [`Wizard::page`] self-inserts it into the arena AT
    /// CONSTRUCTION; otherwise it is held inline until the owning [`Wizard`]
    /// is inserted into a [`WidgetArena`] (then drained by the retained
    /// [`Wizard::register_children`] compat arm).
    content: Box<dyn Widget>,
    /// The page's title — used for the `AxRole::Generic` "Step N of M" a11y
    /// label. Kept here so the foundation captures it.
    title: MaybeSignal<String>,
    /// The page's optional validity flag (default `Static(true)` — always
    /// valid). `Next` is BLOCKED (and visually `.disabled()`) while the ACTIVE
    /// page's flag reads `false`. Set via [`WizardPage::valid`].
    valid: MaybeSignal<bool>,
}

impl WizardPage {
    /// A page from a title + a content body. The content is boxed; the `impl
    /// Widget` bound already implies `'static` (`Widget: std::any::Any`), so no
    /// explicit `+ 'static` is needed. The validator defaults to always-valid.
    pub fn new(title: impl Into<MaybeSignal<String>>, content: impl Widget) -> Self {
        Self {
            content: content.into_boxed_widget(),
            title: title.into(),
            valid: MaybeSignal::value(true),
        }
    }

    /// Optional per-page validity. Default = always-valid. `Next` is BLOCKED
    /// (and visually `.disabled()`) while the ACTIVE page's flag reads `false`.
    ///
    /// Takes `impl Into<MaybeSignal<bool>>` (the `Button::disabled` /
    /// `Checkbox` reactive-builder idiom), so callers pass a `bool`, a
    /// `Signal<bool>`, or a `derived(|| …)`.
    pub fn valid(mut self, valid: impl Into<MaybeSignal<bool>>) -> Self {
        self.valid = valid.into();
        self
    }
}

/// Page validation metadata shared reactively with footer callbacks.
type Validators = Signal<Vec<MaybeSignal<bool>>>;

/// The SINGLE validated-advance gate authority, expressed over only the data the
/// gate needs (NOT `&Wizard`) so it can be called identically from BOTH the live
/// chrome `Next`/`Finish` button's `'static` `clicked()` subscriber AND the
/// `Wizard::try_advance` method (the test backdoor `__try_advance_for_test`).
/// There is exactly ONE copy of the gate logic; no inline duplicate.
///
/// Returns the resolved `(target_step, should_finish)`:
/// - `target_step` is the step the caller must WRITE on BOTH outcomes (advance →
///   `n + 1`; blocked or last page → `n`). The write happens on both outcomes so
///   the `(wizard, current_step, LayoutAffecting)` edge re-marks and the active
///   page re-renders past the nothing-dirty skip gate (`runtime.rs`) —
///   the same re-solve seam the witnesses rely on. A `Signal::set` to the SAME
///   value still `enqueue_write`s (no write-level value dedup, `signal.rs:319`).
/// - `should_finish` is `true` only on a VALID click of the LAST page — the live
///   primary button fires `finished()` on that outcome; the test backdoor /
///   `Wizard::try_advance` simply ignore it (there is no flow to finish there).
///
/// The gate: read the ACTIVE page's validator; advance to `n + 1` ONLY when the
/// active page is valid AND there is a next page (`n + 1 < page_count`, i.e.
/// `n` is not the last index); otherwise stay at `n`. A step past the end is the
/// last page, the one the wizard shows ([`page_on_screen`]). (The `active_valid`
/// term is load-bearing: without it the target is `n + 1` even on an
/// invalid page, and a blocked `Next` would advance.)
fn resolve_advance(
    step: impl Into<openapp_signals::SignalBinding<usize>>,
    validators: &Validators,
    page_count: usize,
) -> (usize, bool) {
    let step = step.into();

    let n = page_on_screen(step.peek(), page_count);
    let active_valid = page_is_valid(validators, n);
    let has_next = n + 1 < page_count;
    let target = if active_valid && has_next { n + 1 } else { n };
    // `should_finish` ⇔ a VALID click on the LAST page of a NON-empty flow.
    let should_finish = page_count > 0 && active_valid && !has_next;
    (target, should_finish)
}

/// The page a wizard of `page_count` pages shows at `step`: the step is the
/// app's own signal, and one past the end shows the last page.
fn page_on_screen(step: usize, page_count: usize) -> usize {
    step.min(page_count.saturating_sub(1))
}

/// The single non-subscribing validator read (`peek`) — page `n`'s validity, or
/// `true` when there is no validator at `n` (or `n` is out of range). The ONE
/// place the imperative gate reads a page's validity: used solely by
/// [`resolve_advance`], so it carries no inline copy. (The reactive
/// `.disabled(derived(…))` read on the
/// `Next` button uses the SUBSCRIBING `get` path instead, so the button
/// re-evaluates as the step changes.)
fn page_is_valid(validators: &Validators, n: usize) -> bool {
    validators.peek().get(n).map(|v| v.peek()).unwrap_or(true)
}

/// The SINGLE step-decrement authority (Back is never validated — going back is
/// always allowed; clamp at page 0): from the page on screen to the one before
/// it. Called identically from BOTH the live
/// `Back` button's `clicked()` subscriber AND the `Wizard::back` method (the test
/// backdoor `__back_for_test`).
fn do_back(step: impl Into<openapp_signals::SignalBinding<usize>>, page_count: usize) {
    let step = step.into();

    let n = page_on_screen(step.peek(), page_count);
    if n > 0 {
        step.set(n - 1);
    }
}

/// Multi-step flow container — registers N pages + Back/Next/Finish chrome and
/// shows exactly ONE page at a time, the page selected by reading a
/// caller-owned `current_step: Signal<usize>`.
///
/// Build with [`wizard`] + chained [`Wizard::page`]. The active-page switch is
/// self-managing: [`Wizard::structural_placement`] reads `current_step.get()`
/// under the LayoutAffecting guard, so `current_step.set(n)` re-solves the
/// layout with the new active page (NO reactive-swap node). The `Next` button
/// is gated on the ACTIVE page's validator via the shared `resolve_advance` gate.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{container, wizard, WizardPage};
/// use openapp_signals::Signal;
///
/// let step = Signal::new(0usize);
/// let _w = wizard(step)
///     .page(WizardPage::new("Welcome", container()))
///     .page(WizardPage::new("Details", container()));
/// ```
pub struct Wizard {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The footer button gap, resolved from the covering cascade's spacing
    /// ramp by `layout_style_resolved` (read before the post-solve structural
    /// placement that consumes it) and by layout / paint.
    footer_gap: std::cell::Cell<f32>,
    /// The step header's typed PART: the active page's title
    /// row is read through it (`typography::row(.., Part)` over the Title
    /// step), so the part mechanism sizes it. No public door.
    header_part: openapp_widget::InkSurfaceStyle,
    /// The header band's height under the covering cascade — the title row's
    /// pitch, stamped like `footer_gap` for the cascade-less floor.
    header_height: std::cell::Cell<f32>,
    /// Child ownership and mounted references in declaration order.
    pages: openapp_widget::ChildList,
    /// Page titles, parallel to the page ids in declaration order. Read for the
    /// "Step N of M" a11y label.
    page_titles: Vec<MaybeSignal<String>>,
    /// Footer nodes built once from the completed builder configuration.
    chrome: openapp_widget::ChildList,
    /// Reactive validators in page order, shared with the footer callbacks.
    validators: Validators,
    /// The caller-owned step signal — read in [`Self::structural_placement`] to
    /// pick the active page (the self-managing `DisclosureGroup` `expanded`
    /// idiom). The Splitter `Signal<Vec<f32>>` precedent generalized to a single
    /// `usize`.
    current_step: openapp_signals::SignalBinding<usize>,
    /// The footer buttons' `clicked()` subscriptions,
    /// replaced on every chrome rebuild, owned for the wizard's lifetime.
    chrome_subs: RefCell<Vec<EventSubscription>>,
    /// **ONE-SHOT: `Finish` clicked on a valid last page** — the
    /// lazily-minted [`Self::finished`] slot, `Rc`-shared with
    /// the primary button's `'static` `clicked()` subscriber.
    finished: Rc<crate::lazy_event::LazyEvent<()>>,
    /// **ONE-SHOT: `Cancel` clicked** — the [`Self::cancelled`] slot. Its
    /// `is_armed()` (someone minted the event) is what renders the optional
    /// `Cancel` chrome button.
    cancelled: Rc<crate::lazy_event::LazyEvent<()>>,
}

impl Wizard {
    /// Stamp the footer button gap from the covering cascade's spacing ramp.
    fn stamp_footer_gap(&self, style: &openapp_style::ComputedStyle) {
        self.footer_gap
            .set(openapp_style::defaults::wizard_footer_gap(&style.spacing));
        self.header_height.set(self.header_row(style).pitch);
    }

    /// The step header's row: the Title step through the
    /// header part, under the text scale and the density.
    fn header_row(&self, style: &openapp_style::ComputedStyle) -> crate::typography::RowMetrics {
        crate::typography::row(
            style,
            style.type_scale.title,
            crate::typography::RowType::Part(&self.header_part),
        )
    }

    /// Empty wizard over the caller-owned `current_step` signal.
    fn new(current_step: impl Into<openapp_signals::SignalBinding<usize>>) -> Self {
        let current_step = current_step.into();

        Self {
            ax: openapp_widget::AxDecl::default(),
            footer_gap: std::cell::Cell::new(openapp_style::defaults::wizard_footer_gap(
                &openapp_style::SpacingScale::baseline(),
            )),
            header_part: openapp_widget::InkSurfaceStyle::new(),
            header_height: std::cell::Cell::new(0.0),
            sizing: openapp_widget::LayoutStyle::default(),
            pages: openapp_widget::ChildList::new(),
            page_titles: Vec::new(),
            chrome: openapp_widget::ChildList::new(),
            validators: Signal::new_shared_payload(Vec::new()),
            current_step,
            chrome_subs: RefCell::new(Vec::new()),
            finished: Rc::new(crate::lazy_event::LazyEvent::new()),
            cancelled: Rc::new(crate::lazy_event::LazyEvent::new()),
        }
    }

    /// Append a page (declaration order). Consuming → `Self` builder, mirroring
    /// [`crate::Stack::child`].
    ///
    /// **Dual-mode adoption (coexistence).** The page
    /// CONTENT body routes through
    /// [`openapp_widget::ChildList::push`] (it arrives
    /// pre-boxed on `WizardPage::content`; the box is handed to the
    /// `insert_dyn` funnel AS-IS): with a live ambient build cx it
    /// self-inserts AT CONSTRUCTION and its arena id is appended to
    /// `page_ids`; otherwise (the value-box fallback) it is held in
    /// `inline_pages` and drained by the RETAINED
    /// [`Self::register_children`] compat hook. Mode-stable ordering:
    /// a page is adopted cx-live ONLY while no value box is pending,
    /// so cx-adopted ids always precede drained ids and `page_ids[i]` stays
    /// aligned 1:1 with `page_titles[i]` / `page_valids[i]` (pushed
    /// unconditionally — declaration-order metadata, not widgets). The
    /// footer CHROME buttons are NOT adopted here — they are genuinely
    /// deferred to the insert-time realize hook (see
    /// [`Self::register_children`]).
    pub fn page(mut self, page: WizardPage) -> Self {
        self.pages.push(page.content);
        self.page_titles.push(page.title);
        self.validators.update(|valids| valids.push(page.valid));
        self
    }

    /// **ONE-SHOT event: `Finish` was clicked on a VALID last page** — the
    /// flow completed. An [`Event`] the consumer
    /// `listen`s to (delivered in the flush's effect phase; `subscribe`
    /// returns a guard for a listener that must end before its scope). The payload is `()` — the
    /// wizard owns no state the caller lacks (the caller-owned `current_step`
    /// Signal does NOT move on Finish, which is exactly why this is an event
    /// and not a Signal edge). Every call returns a handle to the SAME event;
    /// take it before handing the wizard to the tree (`&self` accessor —
    /// composes with the builder chain). Never fires on an empty wizard
    /// (#23) or on a blocked (invalid-page) click.
    pub fn finished(&self) -> Event<()> {
        self.finished.get()
    }

    /// **ONE-SHOT event: `Cancel` was clicked.** Minting this event (calling
    /// the accessor BEFORE the wizard enters the tree) is what renders the
    /// optional `Cancel` button in the footer band — a wizard whose cancel
    /// nobody observes has no Cancel button. Same delivery + handle-identity rules as
    /// [`Self::finished`].
    pub fn cancelled(&self) -> Event<()> {
        self.cancelled.get()
    }

    /// The page index the active-page selection clamps to: `current_step`
    /// clamped to the last registered page (defensive against an out-of-range
    /// caller value). Reads `current_step.get()` (registers the LayoutAffecting
    /// edge when called from `structural_placement`).
    fn active_index(&self) -> usize {
        page_on_screen(self.current_step.get(), self.pages.ids().len())
    }

    /// The single validated-advance authority the live `Next`/`Finish`
    /// button's `clicked()` subscriber runs — implemented over the free
    /// [`resolve_advance`] gate
    /// (the ONE copy of the gate logic; the live closure calls the SAME
    /// function). Surfaced for the test backdoor
    /// [`Self::__try_advance_for_test`] so a witness drives the SAME production
    /// gate the live button runs, never a parallel test-only copy.
    ///
    /// Reads the ACTIVE page's validator and gates the advance: the step moves to
    /// `n + 1` ONLY when the active page is valid AND there is a next page; an
    /// invalid (or last-page) active page leaves the step at `n`. No second,
    /// un-gated advance path.
    ///
    /// The resolved `target` step is then WRITTEN to `current_step` on BOTH
    /// outcomes (advance → `n + 1`; blocked → `n`). The write re-marks the
    /// `(wizard, current_step, LayoutAffecting)` edge so the runtime re-solves
    /// the layout + repaints — necessary because the nothing-dirty skip gate
    /// (`runtime.rs`) otherwise re-publishes stale geometry on a
    /// blocked attempt and the active page would not re-render. A `Signal::set`
    /// to the SAME value still `enqueue_write`s (no write-level value dedup,
    /// `signal.rs:319`), so the blocked attempt drives a genuine re-solve that
    /// keeps page `n` rendered — exactly the "blocked Next leaves page n on
    /// screen" the witness asserts. The VALUE is the gate (step `n` vs `n + 1`),
    /// not the presence/absence of the write.
    #[cfg(any(test, feature = "__test-support"))]
    fn try_advance(&self) {
        // The SAME [`resolve_advance`] the live `Next`/`Finish` button's
        // `on_click` calls. The backdoor / this path ignore `should_finish`
        // (there is no flow to finish here).
        let (target, _should_finish) = resolve_advance(
            self.current_step.clone(),
            &self.validators,
            self.pages.ids().len(),
        );
        self.current_step.set(target);
    }

    /// The step-decrement the live `Back` button's `clicked()` subscriber runs — implemented
    /// over the free [`do_back`] authority (the ONE copy; the live `Back`
    /// closure calls the SAME function). Writes the PUBLIC `current_step` Signal
    /// (clamped at page 0). Back is never validated — going back is always
    /// allowed. Surfaced for the test backdoor [`Self::__back_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    fn back(&self) {
        // The SAME [`do_back`] the live `Back` button's `on_click` calls.
        do_back(self.current_step.clone(), self.pages.ids().len());
    }

    /// The same validated-advance the Next button's `clicked()` subscriber runs (the
    /// UNCONDITIONAL `__advance_for_test` from the foundation has NO validator
    /// gate; this is its VALIDATED twin). Gated `#[cfg(any(test, feature =
    /// "__test-support"))]` (the `DisclosureGroup::__toggle_for_test` idiom) so a
    /// `--test` integration test (a separate crate) can drive the SAME
    /// production gate.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __try_advance_for_test(&self) {
        self.try_advance();
    }

    /// The same validated step-advance the Next button's `clicked()` subscriber runs — in
    /// THIS UNCONDITIONAL form (NO validator gate), preserved from the
    /// foundation for its step witness. Clamps at the last page. Writes the
    /// PUBLIC `current_step` Signal. Gated as [`Self::__try_advance_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __advance_for_test(&self) {
        let n = self.current_step.peek();
        if n + 1 < self.pages.ids().len() {
            self.current_step.set(n + 1);
        }
    }

    /// The same step-decrement the Back button's `clicked()` subscriber runs. Writes the
    /// PUBLIC `current_step` Signal (clamped at page 0). Gated as
    /// [`Self::__try_advance_for_test`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __back_for_test(&self) {
        self.back();
    }

    /// Build the footer chrome `Button`s in FOOTER ORDER (Back, Next-or-Finish,
    /// optional Cancel) whose `clicked()` subscribers capture `Rc`-clones of the
    /// step signal + the shared validators (+ the `finished`/`cancelled` slots)
    /// and call the shared `try_advance` / `back` / finish / cancel logic. The
    /// `Next`/`Finish` button binds `.disabled(derived(move || !valid))` (the
    /// "Next disabled until page valid" visual), keyed on `current_step`
    /// so it re-evaluates as the step changes.
    fn build_chrome_buttons(&self) -> Vec<Box<dyn Widget>> {
        let mut out: Vec<Box<dyn Widget>> = Vec::new();
        // Owner ruling #1: each chrome button's activation is its `clicked()`
        // one-shot; the subscriptions are owned by the wizard (replaced per
        // rebuild) so they live exactly as long as the buttons they drive.
        let mut chrome_subs: Vec<EventSubscription> = Vec::new();
        // (#23) An EMPTY wizard (zero pages) has no flow to drive: build NO
        // chrome. Pre-fix `last_index = page_ids.len().saturating_sub(1)`
        // collapsed to 0 for an empty wizard, so the primary's `on_click` saw
        // `n (0) >= last_index (0)` and fired `on_finish` on a contentless
        // wizard. With no pages there is nothing to advance to and nothing to
        // finish — return early before constructing any button. (This is also
        // consistent with `taffy_style_contribution` / `structural_placement`
        // returning `None` when empty: an empty wizard registers no children.)
        if self.pages.ids().is_empty() {
            return out;
        }
        let step = self.current_step.clone();
        let validators = self.validators.clone();

        // ── Back ──────────────────────────────────────────────────────────────
        //
        // The on_click routes through the shared [`do_back`] gate authority (the
        // SAME function [`Wizard::back`] / [`Wizard::__back_for_test`] call) — no
        // inline duplicate of the decrement.
        {
            let back_step = step.clone();
            let back_validators = validators.clone();
            // w5-155: the catalog's word, live (the lookup tracks the strings
            // locale).
            let back = button(derived(|| tr!("wizard-back").into_owned()));
            chrome_subs.push(back.clicked().subscribe(move |_ev: &ClickEvent| {
                do_back(back_step.clone(), back_validators.peek().len());
            }));
            out.push(Box::new(back));
        }

        // ── Next (non-last page) OR Finish (last page) ──────────────────────────
        //
        // A linear v0.1 wizard renders Next on every page but the last, Finish
        // on the last. We render a SINGLE primary button whose label + on_click
        // depend on whether `current_step` is the last page. The button's
        // `on_click` re-reads the step at click time, so the same registered
        // button serves both roles as the step advances (no reactive-swap node).
        {
            let advance_step = step.clone();
            let advance_validators = validators.clone();
            let finished = Rc::clone(&self.finished);
            // (#23) Capture the real page count so the `finished` arm can never
            // fire on a contentless wizard even if a future refactor reaches
            // this builder with `page_ids` empty. `build_chrome_buttons`
            // already early-returns for an empty wizard, so this is a
            // belt-and-suspenders gate, not the primary fix.
            // w5-155: the label follows the step — Next, then Finish on the
            // last page — in the catalog's words.
            let label_step = step.clone();
            let label_validators = validators.clone();
            let primary = button(derived(move || {
                let last = label_validators.get().len().saturating_sub(1);
                if label_step.get() >= last {
                    tr!("wizard-finish").into_owned()
                } else {
                    tr!("wizard-next").into_owned()
                }
            }))
            // The button holds BOTH words, so the step switch never resizes
            // the footer (the wizard holds its pages the same way).
            .holds_labels(vec![
                derived(|| tr!("wizard-next").into_owned()).into(),
                derived(|| tr!("wizard-finish").into_owned()).into(),
            ])
            // "Next disabled until valid" — the reactive read of the ACTIVE
            // page's validator (keyed on `current_step` so it re-evaluates
            // as the step changes). `Button::disabled(impl Into<MaybeSignal>)`
            // + `derived`.
            .disabled({
                let valid_step = step.clone();
                let valid_validators = validators.clone();
                derived(move || {
                    let validators = valid_validators.get();
                    let valid = validators
                        .get(page_on_screen(valid_step.get(), validators.len()))
                        .map(|v| v.get())
                        .unwrap_or(true);
                    !valid
                })
            });
            chrome_subs.push(primary.clicked().subscribe(move |_ev: &ClickEvent| {
                // Route through the SINGLE gate authority [`resolve_advance`]
                // — the SAME function [`Wizard::try_advance`] /
                // [`Wizard::__try_advance_for_test`] call. There is no inline
                // copy of the validated-advance gate: `resolve_advance` reads
                // the ACTIVE page's validator and resolves the target step.
                let (target, should_finish) = resolve_advance(
                    advance_step.clone(),
                    &advance_validators,
                    advance_validators.peek().len(),
                );
                // Write on BOTH outcomes (advance OR blocked) so the
                // LayoutAffecting edge re-marks and the active page re-renders
                // past the nothing-dirty skip gate — the same re-solve seam
                // `try_advance` relies on. The VALUE (n vs n+1) is the gate.
                advance_step.set(target);
                // On a VALID last-page Next, fire the `finished` one-shot. `#23`
                // is subsumed by `resolve_advance` (`should_finish` is false for
                // an empty flow) AND by the empty-wizard early-return above.
                if should_finish {
                    finished.fire(());
                }
            }));
            out.push(Box::new(primary));
        }

        // ── Cancel (only when someone observes `cancelled()`) ───────────────────
        if self.cancelled.is_armed() {
            let cancelled = Rc::clone(&self.cancelled);
            // w5-155: the catalog's word.
            let cancel = button(derived(|| tr!("wizard-cancel").into_owned()));
            chrome_subs.push(cancel.clicked().subscribe(move |_ev: &ClickEvent| {
                cancelled.fire(());
            }));
            out.push(Box::new(cancel));
        }

        *self.chrome_subs.borrow_mut() = chrome_subs;
        out
    }
}

/// House free-fn constructor (mirrors `stack()` / `splitter(..)`). Takes the
/// CALLER-OWNED step signal — the app holds the switch state via a Signal, the
/// Splitter `Signal<Vec<f32>>` precedent generalized to a single `usize`.
pub fn wizard(current_step: impl Into<openapp_signals::SignalBinding<usize>>) -> Wizard {
    let current_step = current_step.into();

    Wizard::new(current_step)
}

impl Renderable for Wizard {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.stamp_footer_gap(&ctx.theme);
        // The active page + the footer chrome Buttons paint themselves via the
        // runtime's `paint_subtree` recursion. Card `w7-01b1`: the Wizard paints
        // its STEP HEADER — the active page's title (read live: a step or a
        // language change re-words it) on one ellipsised line at the start of
        // the header band, centred on its cap band.
        let Some(title) = self
            .page_titles
            .get(self.active_index())
            .map(MaybeSignal::get)
        else {
            return;
        };
        if title.is_empty() {
            return;
        }
        let row = self.header_row(&ctx.theme);
        // The band `structural_placement` carves: below the footer's claim.
        let upper = (bounds.size.height - FOOTER_HEIGHT.min(bounds.size.height)).max(0.0);
        let band = openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            row.pitch.min(upper),
        );
        let para = crate::typography::paragraph_with_options(
            &ctx.theme,
            &title,
            row.font,
            ctx.app_theme().on_background,
            band.size.width,
            openapp_text::ParagraphOptions::default()
                .with_max_lines(Some(1))
                .with_ellipsis(true),
            ctx.direction,
        );
        let align = if ctx.direction.is_rtl() {
            openapp_geo::Alignment::CenterRight
        } else {
            openapp_geo::Alignment::CenterLeft
        };
        ctx.painter.save();
        ctx.painter.clip_rect(band);
        ctx.painter.draw_paragraph(
            &para,
            openapp_paint::ParagraphPlacement::origin_in(
                &para,
                band,
                openapp_paint::TextBox::CapBand,
                align,
            ),
        );
        ctx.painter.restore();
    }
}

impl openapp_widget::Sizable for Wizard {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for Wizard {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Wizard {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.stamp_footer_gap(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "Wizard"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Page ids FIRST in DECLARATION ORDER, then the chrome-Button ids in
        // FOOTER ORDER. `paint_subtree` walks this to paint each at its committed
        // bounds; the structural-placement pass zips `structural_placement`'s
        // placements against this order.
        out.extend(self.pages.ids().iter().copied());
        out.extend(self.chrome.ids().iter().copied());
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Own-size-only structural container even with no pages. An empty
        // built-in must not become a legacy leaf measured against the entire
        // root viewport instead of its actual parent's allocation. When pages
        // exist they first solve in flow, then structural_placement positions
        // them; an empty collection simply has no children to place.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// The floor [`Self::structural_placement`] carves: every page
    /// overlaid in the content band (the LARGEST, so a step switch never
    /// resizes the wizard), and below it the footer band, which is
    /// `FOOTER_HEIGHT` high whatever its buttons measure and as wide as the
    /// button row `footer_gap` apart.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        use openapp_widget::{FlexDirection, FloorNode};
        Some(openapp_widget::ContentFloor::Tree(
            FloorNode::sequence(
                FlexDirection::Column,
                0.0,
                vec![
                    // w7-01b1 — the step header: the title row's pitch.
                    FloorNode::band(
                        FlexDirection::Column,
                        self.header_height.get(),
                        FloorNode::Overlay(Vec::new()),
                    ),
                    FloorNode::overlay(self.pages.ids().iter().copied()),
                    FloorNode::band(
                        FlexDirection::Column,
                        FOOTER_HEIGHT,
                        FloorNode::sequence(
                            FlexDirection::Row,
                            self.footer_gap.get(),
                            self.chrome.ids().iter().copied(),
                        ),
                    ),
                ],
            ),
            openapp_widget::FloorAxes::Both,
        ))
    }

    /// The self-managing active-page placement + the footer chrome band. Runs
    /// UNDER the `push_widget_tracking(self, LayoutAffecting)` guard, so
    /// `self.current_step.get()` (via `Wizard::active_index`) registers the
    /// `(wizard, current_step, LayoutAffecting)` reactive edge — a later
    /// `current_step.set(n)` re-solves with the new active page.
    ///
    /// Places ONLY `page[current]` at the content rect (upper band: the box less
    /// the footer), EVERY inactive page at a degenerate / off-screen zero rect,
    /// and the chrome `Button`s in a bottom footer band derived from
    /// `own_solved_size`. Iterates `page_ids` then `chrome_ids` in the SAME order
    /// as [`Self::children`] (which the pass zips against). `None` when there are
    /// no pages.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.pages.ids().is_empty() {
            return None;
        }
        // Read the step signal under the LayoutAffecting guard — registers the
        // reactive edge (the DisclosureGroup Fix-A mechanism). Reverting this to
        // `peek()` (or always placing page[0]) re-REDs Observable A (AP#18).
        let active = self.active_index();

        // The degenerate / off-screen rect for every INACTIVE page: zero size,
        // pushed entirely outside the solved box (origin at the far edge). The
        // witness's `is_degenerate_or_offscreen` accepts zero area OR an off-box
        // rect; this satisfies BOTH.
        let off_screen = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                own_solved_size.width,
                own_solved_size.height,
            ),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        };

        // The content region is the upper band of the box, above the footer
        // chrome band. The footer is the bottom `FOOTER_HEIGHT` strip (clamped so
        // it never exceeds the box height).
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
            size: own_solved_size,
        };
        // w7-01b1 — the footer keeps its band at the bottom (the chrome stays
        // usable in a short box), then the step header on top of the rest (the
        // title row's pitch, squeezed first); the page takes the band between.
        let (footer, upper) = bounds.split_edge(openapp_geo::RectEdge::Bottom, FOOTER_HEIGHT, 0.0);
        let (header, content) = upper.split_edge(
            openapp_geo::RectEdge::Top,
            self.header_row(cascade).pitch,
            0.0,
        );
        let header_h = header.size.height;
        let footer_h = footer.size.height;
        let content_h = content.size.height;

        let mut children = Vec::with_capacity(self.pages.ids().len() + self.chrome.ids().len());

        // ── Pages: active at the content rect, inactives off-screen ────────────
        for (idx, &id) in self.pages.ids().iter().enumerate() {
            let rect = if idx == active {
                // ACTIVE page — placed at the content rect (the box origin),
                // sized to its solved intrinsic size from `solved_children`
                // (clamped into the content band so it never overlaps the footer;
                // default to the full content band if defensively absent).
                let child_size = solved_children
                    .iter()
                    .find(|child| child.id == id)
                    .map(|child| child.size)
                    .unwrap_or(Size {
                        width: own_solved_size.width,
                        height: content_h,
                    });
                // (#24) Clamp the placed height into the content band so a page
                // taller than `content_h` does not bleed DOWN into the footer
                // chrome band (a too-tall scrollable page wraps itself in a
                // ScrollArea, so clamping the PLACEMENT honors the documented
                // upper-band contract). Pre-fix the unmodified solved
                // `child_size` was placed at (0,0), so a tall page inked below
                // `footer_top` (= `content_h`). The width is left as solved.
                // w5-105b — laid out for a left-to-right window, placed at
                // its mirror in a right-to-left one (the Splitter idiom).
                direction.visual(
                    bounds,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::new(0.0, header_h),
                        size: Size {
                            width: child_size.width,
                            height: child_size.height.min(content_h),
                        },
                    },
                )
            } else {
                // INACTIVE page — collapsed degenerate / off-screen.
                direction.visual(bounds, off_screen)
            };
            // w3-16 — an inactive page stays mounted (the floor overlays ALL
            // pages) but is out of sight: HIDDEN, so no paint, hit, AX node or
            // focus reaches it.
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id,
                rect,
                idx != active,
            ));
        }

        // ── Chrome buttons: a start-to-end row in the bottom footer band ───────
        //
        // Each chrome button solves its own intrinsic size; we lay them out
        // from the start with `FOOTER_GAP` between, vertically centered in the
        // footer band (laid out left-to-right, placed at the mirror in a
        // right-to-left window — w5-105b). (Their absolute positions matter only for hit-testing /
        // paint — the witness asserts the footer does NOT overlap the content
        // region, which `content_h`/`footer_h` guarantee.)
        let footer_top = footer.origin.y;
        let mut cursor_x = 0.0_f32;
        for &id in self.chrome.ids().iter() {
            let sz = solved_children
                .iter()
                .find(|child| child.id == id)
                .map(|child| child.size)
                .unwrap_or(Size {
                    width: 0.0,
                    height: 0.0,
                });
            let h = sz.height.min(footer_h);
            let y = footer_top + ((footer_h - h) * 0.5).max(0.0);
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id,
                direction.visual(
                    bounds,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::new(cursor_x, y),
                        size: Size {
                            width: sz.width,
                            height: h,
                        },
                    },
                ),
                false,
            ));
            cursor_x += sz.width + self.footer_gap.get();
        }

        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Drain any still-PENDING inline page bodies in DECLARATION ORDER,
        // inserting each via `WidgetArena::insert_dyn` (whose pre-insert hook
        // recurses children-first), recording each minted id onto `page_ids`.
        // Page ids are registered FIRST so `children()` yields pages-first —
        // the chrome ids append AFTER. Mirror `Stack`.
        //
        // phase7.3 `p7-3-22` — the page drain is the RETAINED compat arm
        // (retires at `p7-3-06a`): cx-live-adopted pages are already
        // resident (their ids precede any drained ids per the ADR §10.3
        // mode-stability rule in [`Self::page`]), so this visits nothing
        // for them.
        self.pages.realize(arena);

        // phase7.3 `p7-3-22` — the chrome build below is a deliberate
        // REALIZE HOOK, not a retire-me drain: the footer `Button`s are
        // GENUINELY deferred-build children, constructed from POST-builder
        // state that is only final when the chain completes — whether a
        // `Cancel` button exists at all (`cancelled()` minted, possible after
        // any `page(...)`), the `finished` slot, the `Rc`-shared `validators`
        // vector (all `page_valids`), and the captured `page_count` in the
        // primary's `on_click`. Building them at construction would bake a
        // stale page count / handler set into the closures (order-dependent
        // builder chains are legal). This hook therefore SURVIVES the
        // `p7-3-06a` drain retirement — the same insert-time realize class
        // as the reactive nodes' initial mint. Idempotency-guarded so a
        // defensive re-register cannot double-insert the chrome (a cx-built
        // wizard reaches here with pages resident but chrome still owed).
        if !self.chrome.ids().is_empty() {
            return;
        }

        // Build + insert the footer chrome `Button`s (Back / Next-or-Finish /
        // optional Cancel) AFTER the pages, recording their ids onto `chrome_ids`
        // in FOOTER ORDER. Their `on_click` closures already captured `Rc`-clones
        // of the step + validators (+ the finish/cancel cells).
        let chrome = self.build_chrome_buttons();
        for btn in chrome {
            let (id, _h) = arena.insert_dyn(btn);
            self.chrome
                .push_mounted(openapp_widget::build_arena::Child::new(id));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Order-preserving prune of a removed page's id, kept in lockstep with
        // the arena slotmap by `WidgetArena::remove` (mirror Stack/Column/Row).
        if let Some(pos) = self.pages.forget(id) {
            // Keep the parallel titles vec aligned with `page_ids`.
            self.page_titles.remove(pos);
            self.validators.update(|valids| {
                valids.remove(pos);
            });
            let current = self.current_step.peek();
            let remaining = self.pages.len();
            let next = if pos < current { current - 1 } else { current };
            self.current_step.set(next.min(remaining.saturating_sub(1)));
            return;
        }
        // A removed chrome button id — order-preserving prune from `chrome_ids`.
        self.chrome.forget(id);
    }

    /// `AxRole::Generic` "Step N of M" (the RadioGroup "N of M" name precedent).
    /// The load-bearing AT signal is the name string carrying the step count;
    /// `AxLiveRegion::Polite` lets AT clients announce the step change when idle.
    /// No new `AxRole::Wizard` variant — `Generic` exists.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let n = self.page_titles.len();
        if n == 0 {
            return None;
        }
        // Non-subscribing read of the step for the AT-tree label (the
        // accessibility pass must not re-subscribe).
        let current = self.current_step.peek().min(n - 1);
        // The step-count name, the catalog's (w5-160); a declared
        // `Accessible::accessibility_label` wins in the runtime's fold.
        // Card `w7-01b1`: "Step N of M: <title>" — the active page's title
        // (read live in the tracked publish); the bare count for an empty one.
        let title = self.page_titles[current].peek();
        let name = Some(if title.is_empty() {
            tr!(
                "wizard-step-of",
                step = (current + 1) as u64,
                count = n as u64
            )
            .into_owned()
        } else {
            tr!(
                "wizard-step-titled",
                step = (current + 1) as u64,
                count = n as u64,
                title = title
            )
            .into_owned()
        });
        let state = openapp_widget::AxState::default()
            .with_live_region(Some(openapp_a11y::AxLiveRegion::Polite));
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Generic)
                .with_name(name)
                .with_state(state),
        )
    }
}
