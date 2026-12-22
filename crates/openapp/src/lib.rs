//! OpenApp — a native, general-purpose desktop UI framework for Rust.
//!
//! This crate is the framework's public surface. It re-exports the
//! user-facing items of the `openapp-*` implementation crates, so an
//! application depends on `openapp` alone and never names one of those
//! crates directly.
//!
//! **Semver boundary.** This crate is the only semver boundary. The `openapp-*`
//! sub-crates are internal, pinned here with `=`, and promise nothing on their own
//! paths. Items that are `#[doc(hidden)]`, named with a leading `__` or placed
//! under `__private`, and Cargo features named with a leading `__`, are outside
//! semver and workspace-only.
//!
//! ## Supported hosts
//!
//! **macOS 14 (Sonoma) or later**, Windows and Linux. The macOS floor is the
//! system the AppKit paths are built and tested on. Declare it for your own
//! build too — cargo does not pass a dependency's deployment target on to your
//! binary, so without it rustc links for its default (macOS 11) — by adding to
//! your app's `.cargo/config.toml`:
//!
//! ```toml
//! [env]
//! MACOSX_DEPLOYMENT_TARGET = "14.0"
//! ```
//!
//! At startup the framework also checks the running macOS version; below the
//! floor it prints one line on stderr naming the floor and the running version.
//!
//! ## A first app
//!
//! A window with a counter: the state is a [`Signal`], the label re-renders
//! when the signal changes, and the button's [`clicked`](Button::clicked)
//! event writes it.
//!
//! ```no_run
//! use openapp::prelude::*;
//!
//! fn main() -> Result<(), PlatformError> {
//!     // The state is created once; the body closure builds the widget tree
//!     // and may run again (a hot-reload rebuild), reading the same state.
//!     let (app, _count) = WidgetApp::build(
//!         || Signal::new(0_i32),
//!         |count| {
//!             let increment = button("Increment");
//!             increment
//!                 .clicked()
//!                 .listen({
//!                     let count = count.clone();
//!                     move |_| count.update(|c| *c += 1)
//!                 });
//!             let label = {
//!                 let count = count.clone();
//!                 text!("Count: {}", count.get())
//!             };
//!             WidgetApp::root(column().child(label).child(increment))
//!         },
//!     );
//!     run_app(WindowConfig::default().title("Counter"), app)
//! }
//! ```
//!
//! ## Application UI tests
//!
//! Enable `features = ["ui-testing"]` in your `openapp` dev-dependency to use
//! `openapp::testing::{run, Ui, role}`. Tests query published roles/names and
//! drive pointer, keyboard, and IME input through the real headless runtime.
//! Virtual time advances explicitly; failures include an accessibility tree.
//! This opt-in native test API is part of the public surface.
//!
//! ## Where things are
//!
//! - **Application and windows** — [`WidgetApp`] owns the widget tree of every
//!   window and the platform services; [`run_app`] runs the event loop;
//!   [`WindowConfig`] configures a window and [`WindowHandle`] controls an
//!   open one.
//! - **Reactive state** — [`Signal`] holds a value, [`ReadSignal`] is its
//!   read-only view and [`derived`] computes one value from others. Widgets
//!   take state as [`MaybeSignal`], so a plain value and a signal are both
//!   accepted. One-off occurrences such as a click arrive as [`Event`]s.
//! - **Widgets** — layout containers ([`column()`], [`row()`],
//!   [`container()`], [`scroll_area()`]), controls ([`button()`],
//!   [`text()`], [`text_field()`], [`text_area()`]) and the rest of the
//!   widget set, each with its builder functions at the crate root.
//! - **Styling** — [`Theme`] carries the design tokens; [`Style`] overlays a
//!   widget's properties and [`ComputedStyle`] is the cascaded result.
//! - **Text editing** — [`TextModel`] and [`EditHistory`] back the editors;
//!   [`find_bar()`] and [`Findable`] provide find and replace.
//! - **Localisation** — the `tr!` macro, [`Locale`], [`LocaleService`] and
//!   [`Translator`]; values are formatted through `format::value`, with the
//!   number, date and bidirectional-text helpers in [`number`], [`date`] and
//!   [`bidi`].
//! - **Platform services** — clipboard, file dialogs, notifications, printing
//!   ([`print_pdf`]), URL opening ([`open_url`]), power state and more.
//!
//! `use openapp::prelude::*;` brings the names a typical app uses into scope.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// Skia is the native renderer and text shaper: the GPU backends of every
// native host build on it, and without the `skia` feature the widgets would
// shape text with the stub backend (degenerate geometry). A build without
// `skia` is the wasm32 build only.
#[cfg(all(not(feature = "skia"), not(target_arch = "wasm32")))]
compile_error!(
    "openapp: a native build needs the `skia` feature; `--no-default-features` without \
     `skia` is the wasm32 build only (add `features = [\"skia\"]`)"
);

/// Umbrella reachability doctests: each block names part of the public
/// surface through `openapp::` alone, so a rename or removal that drops an
/// umbrella re-export fails `cargo test --doc`.
///
/// Text editing:
///
/// ```
/// use openapp::{text_field, TextField, TextFieldBuilder};
/// use openapp::{find_bar, find_bar_surface, FindBar, FindBarBuilder};
/// use openapp::{WidgetContextMenu, MenuRequest, MenuDefaults, MenuItem};
/// use openapp::system_clipboard_has_text;
/// use openapp::{EditHistory, GapBuffer, TextError, TextModel, UndoableTextModel};
/// use openapp::{Findable, ReplaceAllTransaction};
/// use openapp::{TextStyle, TextDecoration, ScrollController};
///
/// fn _smoke() {
///     let _ = text_field::<GapBuffer>;
///     let _ = find_bar;
///     let _ = system_clipboard_has_text;
/// }
/// ```
///
/// Style types:
///
/// ```
/// use openapp::{Style, ComputedStyle, FontWeight, FontStyle};
/// use openapp::{divider_horizontal, divider_vertical};
///
/// fn _smoke() {
///     let _: fn() -> Style = Style::default;
///     let _ = FontWeight::Regular;
///     let _ = FontStyle::Normal;
///     let _ = divider_horizontal;
///     let _ = divider_vertical;
///     // ComputedStyle is produced by the cascade; name the type only.
///     fn _takes_computed(_: &ComputedStyle) {}
/// }
/// ```
///
/// The window's find-bar controller (read-only observations):
///
/// ```
/// use openapp::{FindBarController, ReadSignal, WindowHandle};
///
/// fn _smoke() {
///     fn _takes_handle(h: &WindowHandle) -> FindBarController { h.find_bar() }
///     fn _show(c: &FindBarController) { c.show(); }
///     fn _hide(c: &FindBarController) { c.hide(); }
///     fn _toggle(c: &FindBarController) { c.toggle(); }
///     fn _visible_signal(c: &FindBarController) -> ReadSignal<bool> { c.visible_signal() }
///     fn _search_text(c: &FindBarController) -> ReadSignal<String> { c.search_text_signal() }
///     fn _show_find(c: &FindBarController) { c.show_find(); }
///     fn _show_replace(c: &FindBarController) { c.show_replace(); }
/// }
/// ```
///
/// Scroll area:
///
/// ```
/// use openapp::{scroll_area, ScrollArea, ScrollController};
///
/// fn _smoke() {
///     fn _takes_controller(_: &ScrollController) {}
///     // The free constructor returns the finished `ScrollArea` (no builder).
///     fn _takes_area(_: ScrollArea<openapp::Container>) {}
///     let _: fn(openapp::Container) -> ScrollArea<openapp::Container> =
///         scroll_area;
/// }
/// ```
///
/// Editor handles, taken from the builder before it is built:
///
/// ```
/// use openapp::{text_area, text_field, EditHistory, TextAreaHandle, TextFieldHandle};
///
/// fn _smoke() {
///     let model = EditHistory::new(openapp::GapBuffer::from("hi"));
///     let builder = text_field(model);
///     let handle: TextFieldHandle<EditHistory<openapp::GapBuffer>> = builder.handle();
///     let _widget = builder.build();
///     assert_eq!(handle.length(), 2);
///     handle.replace(0..0, "X").expect("0..0 always valid");
///     assert_eq!(handle.text(), "Xhi");
///     handle.clear();
///     assert_eq!(handle.length(), 0);
///
///     let area_model = EditHistory::new(openapp::GapBuffer::new());
///     let area_builder = text_area(area_model);
///     let area_handle: TextAreaHandle<EditHistory<openapp::GapBuffer>> = area_builder.handle();
///     let _area = area_builder.build();
///     area_handle.set_text("multi\nline");
///     assert_eq!(area_handle.length(), 10);
/// }
/// ```
///
/// Input-method state and the editors' observation signals:
///
/// ```
/// use openapp::{
///     text_area, text_field, Caret, EditHistory, ImeState, ImeStateHandle, ReadSignal, Signal,
///     TextAreaHandle, TextFieldHandle, WindowHandle,
/// };
/// use openapp::{TextPublication, TextRevision, TextView};
///
/// // Committed observations publish a borrowed TextView.
/// fn _publication(p: &TextPublication, r: &TextRevision) {
///     let _: ReadSignal<TextView> = p.text_signal();
///     let _: ReadSignal<usize> = p.length_signal();
///     let _: ReadSignal<u64> = p.render_revision_signal();
///     let _: ReadSignal<u64> = r.revision_signal();
/// }
///
/// fn _smoke() {
///     // The handle's peek()/get() read ImeState; no bare Signal<ImeState> escapes.
///     fn _ime_state(h: &WindowHandle) -> ImeStateHandle { h.ime_state() }
///     let _: fn(&ImeStateHandle) -> ImeState = |h| h.peek();
///
///     let field_model = EditHistory::new(openapp::GapBuffer::from("seed"));
///     let field_builder = text_field(field_model);
///     let field_handle: TextFieldHandle<EditHistory<openapp::GapBuffer>> = field_builder.handle();
///     let _widget = field_builder.build();
///     let _: ReadSignal<TextView> = field_handle.text_signal();
///     let _: ReadSignal<usize> = field_handle.length_signal();
///     let _: ReadSignal<Option<Caret>> = field_handle.caret_signal();
///     let _: ReadSignal<bool> = field_handle.has_focus_signal();
///     // Initial values are seeded from the bound model.
///     assert_eq!(field_handle.length_signal().peek(), 4);
///
///     let area_model = EditHistory::new(openapp::GapBuffer::new());
///     let area_builder = text_area(area_model);
///     let area_handle: TextAreaHandle<EditHistory<openapp::GapBuffer>> = area_builder.handle();
///     let _area = area_builder.build();
///     let _: ReadSignal<TextView> = area_handle.text_signal();
///     let _: ReadSignal<usize> = area_handle.length_signal();
///     let _: ReadSignal<Option<Caret>> = area_handle.caret_signal();
///     let _: ReadSignal<bool> = area_handle.has_focus_signal();
/// }
/// ```
///
/// Localisation. Compile-only: the install slots are process-global and
/// main-thread-affine, so the body only names the surface. (`tr!` reads the
/// on-disk catalog at expansion time and is not named here.)
///
/// ```
/// use openapp::{
///     install_locale_service, install_translator, translate, FluentTranslator,
///     I18nError, Locale, LocaleService, TranslationArgs, Translator,
/// };
///
/// fn _smoke() {
///     let _l: Locale = Locale::EN_US;
///     let _d: Locale = Locale::default();
///     fn _bcp47(l: &Locale) -> &str { l.as_bcp47() }
///
///     // The install door takes a shareable `Rc<dyn Translator>` (the slot
///     // is main-thread only).
///     fn _takes_translator(_: &dyn Translator) {}
///     fn _takes_fluent(_: &FluentTranslator) {}
///     let _: fn(std::rc::Rc<dyn Translator>) = install_translator;
///     let _: fn(&str, &TranslationArgs) -> std::borrow::Cow<'static, str> = translate;
///
///     // `install_locale_service` takes a constructed service value.
///     let _: fn(LocaleService) = install_locale_service;
///     fn _takes_service(_: &LocaleService) {}
///     fn _new_service(l: Locale) -> LocaleService { LocaleService::new(l) }
///
///     fn _takes_err(_: I18nError) {}
///
///     // The value formatter and the number / date / layout-direction paths.
///     let _ = openapp::format::value as fn(&openapp::format::Value, &Locale) -> String;
///     let _ = openapp::number::plural_category as fn(f64, &Locale) -> openapp::number::PluralCategory;
///     let _ = openapp::date::zoned_date_time as fn(i64, &str) -> Result<openapp::date::ZonedDateTime, openapp::date::DateError>;
///     fn _takes_layout_direction(_: openapp::LayoutDirection) {}
/// }
/// ```
#[doc(hidden)]
mod _crate_surface_reachability_doctest_anchor {}

// Shared portable clock input types: these are the leaf's same items.
pub use openapp_platform::clock::{Instant, SystemTime};

// ─── Core platform surface (P0.4 / P0.5 / P0.6 / P0.7 / P0.8) ──────────────
//
// Phase 7 (p7h-07, P3) — the render-backend election surface joins the
// umbrella, sibling to `WindowConfig`/`WindowChrome`. The umbrella already
// gates the `.backend(Backend)` builder (via `WindowConfig`), and the
// `WindowConfig::backend` rustdoc advertises
// `WindowConfig::default().backend(Backend::Softbuffer)` as the CPU opt-out —
// but `Backend` itself was unreachable, so that documented opt-out did not
// compile for umbrella-only consumers (examples). Re-export `Backend` (the
// enum) plus the election surface — `resolve_backend` (the fn), its
// `ResolvedBackend` result, and the `DeviceHandle` device-init payload (R1 —
// ONE election shape) — so the opt-out the docs promise actually builds.
use openapp_platform::run_app as platform_run_app;

pub use openapp_platform::{
    focused_window, ime_state_for, quit_requested, request_quit, request_window_close,
    resolve_backend, window_closed, App, Backend, Clipboard, ContextMenuPolicy, CursorIcon,
    DeviceHandle, EditCommand, EventResult, FileDialog, FileFilter, ImeState, ImeStateHandle, Key,
    Modifiers, MouseButton, NextWake, PlatformError, ResolvedBackend, ScrollPhase, Shortcut,
    UiEvent, WidgetId, WindowChrome, WindowConfig, WindowHandle, WindowId, WindowSizeHandle,
};

// ─── Trace / perf instrumentation surface ──────────────────────────────────
// Re-export the trace subscriber API so an umbrella-only app can install a
// subscriber WITHOUT depending on `openapp-trace` directly. `PerfTraceSubscriber`
// streams traces to stderr with per-span cost attribution (paint vs layout vs
// shape); see its docs.
pub use openapp_trace::{
    clear_subscriber, set_subscriber, FanOutSubscriber, LogBridgeSubscriber, PerfTraceSubscriber,
    RedactedFieldValue, Subscriber,
};

// The emit side of the same surface: an app adds its own spans and events to
// the stream every installed subscriber (DevTools, `PerfTraceSubscriber`, a
// custom `Subscriber`) receives. `Field` is the element type of the borrowed
// `Trace::Event` / `Trace::SpanEnter` field slices a subscriber reads.
pub use openapp_trace::{event, span_enter, span_exit, Field};

// The read side of a record's origin: a custom `Subscriber` calls this inside
// `on_trace` to learn which window's work emitted the event it was handed.
pub use openapp_trace::current_trace_origin;

/// Launch an [`App`] and run its event loop — the framework entry point.
///
/// Thin wrapper over [`openapp_platform::run_app`] that adds one convenience:
/// when the `OPENAPP_TRACE_STDERR` environment variable is set (and no trace
/// subscriber is already installed), it installs a [`PerfTraceSubscriber`]
/// before the loop starts, so any app can be perf/behaviour-traced with zero
/// code changes:
///
/// ```text
/// OPENAPP_TRACE_STDERR=1 my-app                          # stream everything
/// OPENAPP_TRACE_STDERR=frame,paint,layout my-app         # filter by name
/// OPENAPP_TRACE_MIN_US=200 OPENAPP_TRACE_STDERR=1 my-app  # + per-span cost floor
/// ```
///
/// Opt-in only: with the var unset this is exactly `openapp_platform::run_app`
/// (the no-subscriber emit cost is untouched). It does NOT clobber
/// an already-installed subscriber (e.g. DevTools): it TEES alongside it via a
/// [`FanOutSubscriber`], so the stderr stream and the existing subscriber (the
/// DevTools ring) observe the SAME events. With DevTools open, the stream shows
/// exactly the records that reach the ring, each tagged with its emitting window.
///
/// A [`WidgetApp`] that opted into [`WidgetApp::single_instance`] claims the
/// per-app lock here, before the loop starts. When the running instance
/// accepts this launch's argv, `run_app` returns `Ok(())` without opening a
/// window: the app value drops first, so its destructors run.
pub fn run_app<A: App>(config: WindowConfig, app: A) -> std::result::Result<(), PlatformError> {
    install_env_trace_subscriber();
    let app_value: &dyn std::any::Any = &app;
    if let Some(widget_app) = app_value.downcast_ref::<WidgetApp>() {
        if widget_app.claim_instance() {
            drop(app);
            return Ok(());
        }
    }
    platform_run_app(config, app)
}

/// Install a [`PerfTraceSubscriber`] from `OPENAPP_TRACE_STDERR` /
/// `OPENAPP_TRACE_MIN_US`, unless a subscriber is already active. No-op when the
/// var is unset. Runs on the calling (main) thread, before the event loop, per
/// the [`set_subscriber`] thread-affinity contract.
fn install_env_trace_subscriber() {
    let Ok(spec) = openapp_env::var("OPENAPP_TRACE_STDERR") else {
        return;
    };
    let spec = spec.trim().to_owned();
    let mut sub = PerfTraceSubscriber::new();
    // A comma list filters by name substring; "1" / "all" / empty = keep all.
    if !spec.is_empty() && spec != "1" && !spec.eq_ignore_ascii_case("all") {
        let names: Vec<&str> = spec
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        sub = sub.with_name_filter(names);
    }
    if let Ok(us) = openapp_env::var("OPENAPP_TRACE_MIN_US") {
        if let Ok(us) = us.trim().parse::<u64>() {
            sub = sub.with_min_exit_us(us);
        }
    }
    let perf: Box<dyn Subscriber + Send> = Box::new(sub);
    // One subscriber slot, so TEE rather than clobber: if a subscriber is
    // already installed (e.g. the DevTools ring), take it out and re-install
    // BOTH behind a `FanOutSubscriber` so the stderr stream and the existing
    // sink observe the same events. `clear_subscriber` + `set_subscriber` run
    // here on the main thread before the event loop, per the slot's
    // thread-affinity / no-swap-during-dispatch contract.
    match clear_subscriber() {
        Some(existing) => {
            let tee = FanOutSubscriber::new(vec![existing, perf]);
            let _ = set_subscriber(Box::new(tee));
            eprintln!(
                "[openapp] trace: OPENAPP_TRACE_STDERR active — PerfTraceSubscriber tee'd alongside the existing subscriber (spec={spec:?})"
            );
        }
        None => {
            let _ = set_subscriber(perf);
            eprintln!(
                "[openapp] trace: OPENAPP_TRACE_STDERR active — PerfTraceSubscriber installed (spec={spec:?})"
            );
        }
    }
}

// ─── Geometric primitives ──────────────────────────────────────────────────
// P5.0-i18n C6/B2a (`p5i18n-19`) — `LayoutDirection` joins the geo re-export so
// production callers reach the per-window base-direction type via the umbrella
// (`openapp::LayoutDirection`). A NEW name on the umbrella surface — no E0252
// clash (pre-checked). The per-window setter `WidgetApp::set_layout_direction`
// consumes it; `WidgetApp` / `WindowId` are already on the umbrella + prelude.
// SA88 (weather-app Tier-1 reachability) — `Alignment` joins the geo re-export
// so `Stack::align(Alignment)` (stack.rs) is nameable via the umbrella alone
// (`openapp::Alignment`). A NEW name on the umbrella surface — no E0252 clash
// (pre-checked: `Alignment` was absent from this lib.rs). geo lib.rs:55
// `pub use alignment::Alignment` is its canonical home.
pub use openapp_geo::{
    Affine, Alignment, BoxConstraints, Insets, LayoutDirection, Point, Rect, Size,
};

/// Canonical typed coordinate spaces shared with the framework event vocabulary.
pub use openapp_geo::space;
/// Finite content insets shared by widget measurement and content placement.
/// Resolve padding once, then use its constraint and rectangle operations together.
pub use openapp_geo::ContentInsets;

/// Physical edge used to reserve named content regions from a rectangle.
/// Pair with Rect::split_edge to share affordance and content boundaries.
pub use openapp_geo::{RectEdge, ScrollThumb};

// ─── Reactive primitives (P1.1) ────────────────────────────────────────────
//
// P3.10 / Pitfall 9 (BINDING) — `SignalId` joined the umbrella as a
// public opaque newtype to support hot-reload signal-scope preservation
// (PLAN §8.4 #13). `Signal::id()` returns one; downstream code uses
// `signal.id() == prior_id` to assert "same signal cell across reload".
// See `openapp_signals::SignalId` rustdoc for the load-bearing rationale.
//
// P4.14.5 (deficiency D3 close) — `SignalSetFallback` joins the umbrella
// root re-export. Per ARCH §4.2/§4.4, the `set` write path is split at
// the call site (P4.7.3): the inherent `set` wins where `T: Debug` is
// provable, and `SignalSetFallback::set` is selected otherwise. A
// non-`Debug` / generic-`T` call site must have the trait in scope for
// `.set()` to resolve, so the umbrella-only discipline (P0.13 binding)
// requires the trait reach `openapp` directly — both at the root (here)
// and in the prelude (below). This closes the §4.6 "Prelude export
// pending" deviation.
// The effect doors, in two pairs that read like `Event::listen` /
// `Event::subscribe`: `effect(f)` is owned by the scope it is made in and
// returns nothing; `guarded_effect(f)` returns an `EffectHandle` whose drop
// disposes it early. `root_effect(f)` / `guarded_root_effect(f)` are the same
// pair homed in the never-disposed default scope (the app-lifetime case). All
// four are on the umbrella root here and in the prelude below.
pub use openapp_signals::{
    derived, effect, field, guarded_effect, guarded_root_effect, root_effect, AggregateBinding,
    AggregateEdit, AggregateValue, EditSession, EditSessionError, EffectHandle, Signal,
    SignalBinding, SignalBindingId, SignalEdit, SignalId, SignalScope, SignalSetFallback,
    ValueEdit,
};

/// Clone explicit captures once, then construct an ordinary move closure.
///
/// Each capture is either a bare name, `count` (expands to
/// `let count = count.clone();`), or `name = path`, `store = app.store`
/// (expands to `let store = app.store.clone();`), so a field of a shared state
/// struct is captured without a separate `let`. Clones happen at
/// construction, in order, not on each invocation. Other captures follow
/// Rust's usual move/copy rules. No reactive scope, dependency tracking, weak
/// capture, or state retention is introduced. Cloning an owning handle still
/// retains its owner.
///
/// ```
/// use openapp::clone_capture;
/// use std::{cell::Cell, rc::Rc};
/// struct App { total: Rc<Cell<i32>> }
/// let count = Rc::new(Cell::new(0));
/// let app = App { total: Rc::new(Cell::new(0)) };
/// let increment = clone_capture!([count, total = app.total], move || {
///     count.set(count.get() + 1);
///     total.set(total.get() + 1);
/// });
/// increment();
/// assert_eq!((count.get(), app.total.get()), (1, 1)); // originals still usable
/// ```
#[macro_export]
macro_rules! clone_capture {
    ([$($capture:ident $(= $($path:ident).+)?),* $(,)?], move $($closure:tt)+) => {{
        $(let $capture = $crate::clone_capture!(@source $capture $(= $($path).+)?).clone();)*
        move $($closure)+
    }};
    (@source $capture:ident) => { $capture };
    (@source $capture:ident = $($path:ident).+) => { $($path).+ };
}

// Owner ruling #1 (audit 2026-09, A6-15) — the reactive ONE-SHOT primitive
// every widget's `clicked()` / `submitted()` / `removed()` / … accessor
// returns, plus the listener handle `subscribe` hands back — named
// `EventSubscription` at its definition because `openapp::Subscription` is the
// `openapp_model` listener guard (a different RAII type). Joined ALSO into
// `pub mod prelude` below (dual+prelude discipline).
pub use openapp_signals::Event;

pub use openapp_signals::EventSubscription;

// signals-v2 — `Signal<T>` is itself the owning handle (the guard types
// `DisposableSignal`/`SharedDisposableSignal` are retired), so the remaining
// lifetime vocabulary an umbrella-only app needs is `WeakSignal<T>`: the
// non-owning observer produced by `Signal::downgrade()` (upgrade-or-None once
// the last owning handle drops). Joined ALSO into `pub mod prelude` below (the
// dual+prelude discipline — `Signal`/`SignalScope` are already prelude
// entries). NEW symbol — no clash with an existing umbrella re-export.
pub use openapp_signals::WeakSignal;

// signals-v2 (finding N2) — the READ-ONLY handle tier. `derived(..)` returns a
// `ReadSignal<T>`, and `Signal::read_only()` produces one from a source you
// own, so an umbrella-only app (P0.13 discipline) must be able to NAME the
// type it gets back and the weak observer it downgrades to. `MemoEq` /
// `ReflexiveEq` are the memo-equality tier `derived`'s bound now names
// (finding P1): a user type reaches `derived` by writing
// `impl ReflexiveEq for MyType {}` (or a field-wise `impl MemoEq`), which an
// umbrella-only app cannot do without the traits in scope — the compiler
// diagnostic on the failed bound spells both names. `derived_with_eq` is the
// escape hatch for a type neither impl is possible for (a genuinely
// third-party type the orphan rule locks out). `reflexive_eq!` /
// `memo_eq_fields!` are the two declaration macros those impls are written
// with. All join `pub mod prelude` below (dual+prelude discipline). NEW
// symbols — no clash.
pub use openapp_signals::{
    derived_with_eq, memo_eq_fields, reflexive_eq, MemoEq, ReadSignal, ReflexiveEq, WeakReadSignal,
};

// Runtime installation and worker-await bridges remain available to embedders.
// v0.2 application work uses explicit scopes; unowned spawn requires executor::*.
/// Low-level executor integration. These functions do not establish ownership.
/// Application work should use scoped_resource, scoped_mutation, or scoped_task.
/// ```compile_fail
/// use openapp::{spawn_local, spawn_blocking, spawn_blocking_cancellable};
/// ```
pub mod executor {
    pub use openapp_async::{spawn_blocking, spawn_blocking_cancellable, spawn_local};
}
pub use openapp_async::{
    drain_main_thread_queue, has_queued_main_thread_work, install_spawner,
    install_spawner_with_waker, main_thread_post, main_thread_proxy, noop_spawner,
    spawner_installed, try_drain_main_thread_queue, unblock, unblock_cancellable, LocalBoxFuture,
    MainThreadProxy, Spawner, Timer,
};
/// A typed `Send` handle a worker thread writes a main-thread `Signal` through.
///
/// Build it on the main thread from the app's [`main_thread_proxy`] and the
/// signal, move it into the worker, and [`send`](SignalSender::send) values:
/// the signal reads each one after the main thread's next drain.
///
/// ```
/// use openapp::prelude::*;
/// use openapp::{main_thread_proxy, SignalSender};
///
/// fn report_progress(progress: &Signal<u32>) -> Result<(), openapp::PlatformError> {
///     let proxy = main_thread_proxy().expect("the app is running");
///     let sender = SignalSender::new(&proxy, progress)?;
///     std::thread::spawn(move || {
///         for percent in [25, 50, 100] {
///             sender.send(percent); // read on the main thread after its next drain
///         }
///     });
///     Ok(())
/// }
/// # let _ = report_progress;
/// ```
///
/// Outside a running app (a test, a tool) the caller installs the executor and
/// drains the queue itself:
///
/// ```standalone_crate
/// use openapp::prelude::*;
/// use openapp::{
///     drain_main_thread_queue, install_spawner, main_thread_proxy, noop_spawner, SignalSender,
/// };
///
/// install_spawner(noop_spawner());
/// let proxy = main_thread_proxy().expect("a spawner is installed");
/// let progress = Signal::new(0u32);
/// let sender = SignalSender::new(&proxy, &progress).expect("built on the runtime thread");
/// std::thread::spawn(move || sender.send(100)).join().unwrap();
/// assert_eq!(progress.peek(), 0); // not yet: the write is queued for the main thread
/// drain_main_thread_queue();
/// assert_eq!(progress.peek(), 100);
/// ```
pub use openapp_platform::SignalSender;

/// The scheduling floor of the one repeating timer ([`interval`]): a period
/// below it is clamped up so an interval never fires on every frame.
pub use openapp_widget::timer::MIN_PERIOD;

// `tokio_spawner` exists only when the umbrella's `async-tokio` feature
// (in the default set) forwards `openapp-async/tokio`, so the re-export
// carries the same gate. The feature ALSO opts `WidgetApp::new`'s default
// spawner install into `tokio_spawner()` (see
// `crate::widget_app::default_async_spawner`).
#[cfg(feature = "async-tokio")]
pub use openapp_async::tokio_spawner;

// `smol_spawner` exists only when the umbrella's `async-smol` feature
// forwards `openapp-async/smol`, so the re-export carries the same gate.
#[cfg(feature = "async-smol")]
pub use openapp_async::smol_spawner;

// ─── First-class HTTP (§13.5 / Crate 23) ───────────────────────────────────
// Module form, not a flat prelude re-export: the names are too generic for the
// root namespace (`net::Request` / `net::fetch` read far better than a bare
// `Request` / `fetch`). Card api-globs-aliases: a CURATED module, not a crate
// alias — the alias made every `pub` the sub-crate root grew an `openapp::net::`
// path (the SSRF guard, the __test-support retry math, the bundled client) with no
// list anyone wrote. The list is the app-facing surface: the request/response
// vocabulary, the four fetch doors, the client seam. Evidence per name:
// `examples/support-desk/src/claude.rs` (`fetch_streaming`, `Request`),
// `examples/image-gallery` (`fetch`, `Request`, `Response`),
// `tests/misc_3/seam_net_json_roundtrip.rs` (`fetch_blocking`, `Response`),
// user_manual §Networking (`RetryPolicy::bounded`, `install_http_client`,
// `StreamOutcome`, `NetError`, `Method`), ARCHITECTURE §13.5 (`fetch`,
// `Request::get`); `fetch_streaming_blocking` / `InstallRefused` / `HttpClient`
// are the blocking twin and the client seam's own signature types.
//
//
// Pre-check (P4.6-fix1 silent-rebase regression class): grep confirmed no `net`
// symbol is already bound at this crate's root.
/// HTTP: the request/response vocabulary
/// ([`Request`](net::Request), [`Response`](net::Response), [`Method`](net::Method),
/// [`NetError`](net::NetError), [`RetryPolicy`](net::RetryPolicy),
/// [`StreamOutcome`](net::StreamOutcome)), the fetch doors ([`fetch`](net::fetch),
/// [`fetch_streaming`](net::fetch_streaming) and their blocking twins) and the
/// pluggable client seam ([`HttpClient`](net::HttpClient),
/// [`install_http_client`](net::install_http_client),
/// [`InstallRefused`](net::InstallRefused)). JSON bodies ride the
/// `RequestJsonExt` / `ResponseJsonExt` extension traits here (feature `net-json`).
pub mod net {
    pub use openapp_net::{
        fetch, fetch_blocking, fetch_streaming, fetch_streaming_blocking, install_http_client,
        HttpClient, InstallRefused, Method, NetError, Request, Response, RetryPolicy,
        StreamOutcome,
    };

    // The bundled transport (`net-ureq`, in the default set): a custom
    // `HttpClient` wraps or delegates to it instead of re-implementing it.
    #[cfg(feature = "net-ureq")]
    pub use openapp_net::ureq_client;

    // Hermetic HTTP doubles (`MockClient`, …) for tests that drive the seam
    // through the umbrella — the umbrella's `__test-support` feature only.
    #[cfg(feature = "__test-support")]
    pub use openapp_net::test_support;

    // The JSON body helpers (`net-json` feature; the private `net_json` module below).
    #[cfg(feature = "net-json")]
    pub use crate::net_json::{JsonError, RequestJsonExt, ResponseJsonExt};
}

// ─── JSON body helpers for `net` (`net-json` feature) ──────────────────────
// The three names ride the `net` namespace (`net::RequestJsonExt`; card
// api-root-only — was a second module, `openapp::net_json`). The sealed serde ext-traits land the serialize +
// `content-type` + `from_slice` contract ONE TIER UP from the byte-oriented
// `openapp-net` core, whose no-foreign-types-in-signatures rule holds absolutely
// — exactly like `net-ureq` assembles the reference client onto the bounded
// core. Gated on `net-json` (in the umbrella `default` set); a
// `--no-default-features` build sheds serde entirely.
#[cfg(feature = "net-json")]
mod net_json;

// The two crates `net_json`'s trait bounds are written in. Without these an
// umbrella-only consumer CANNOT use the module it is offered: `RequestJsonExt::
// json` is bounded on `serde::Serialize` and `ResponseJsonExt::json` on
// `serde::de::DeserializeOwned`, and neither the bound nor a `serde_json::Value`
// / `json!` body could be named. Re-exported rather than left to the consumer's
// own dependency so a single `openapp` version governs the codec — a
// consumer-pinned `serde_json` that resolved to a different major would not
// satisfy these bounds at all. Both are already dependencies under this
// feature; this adds reachability, not weight. `serde` is re-exported under
// `typed-preferences` too: `Preferences::get` / `set` are bounded on its
// traits, so that world must be able to name them without `net-json`.
#[cfg(any(feature = "net-json", feature = "typed-preferences"))]
pub use serde;

#[cfg(feature = "net-json")]
pub use serde_json;

// ─── Style + theme types (P1.7 / P1.10 — SA25) ─────────────────────────────
//
// SA25 fold: the Phase 1 widget surface (Button / Text / Container / Column
// / Row) accepts user-supplied `Style` overlays per ARCH §3.5 and
// renders against the cascaded `ComputedStyle`. Both types — plus the
// font enums `FontWeight` / `FontStyle` and the per-widget
// `ButtonTheme` — were `pub` on `openapp-style` since P1.7 / P1.10 but
// were never re-exported through the umbrella. The widget-showcase
// example maker (running parallel to text-playground that surfaced
// SA24) hit the umbrella-only discipline rule immediately on its first
// custom-themed button. No sub-crate visibility changed; SA25 only adds
// the missing `pub use` lines. See the crate-level rustdoc above for the
// SA25 reachability doctest that pins the surface.
//
// Symbols intentionally kept sub-crate-only at this layer:
// `StyleError` /
// `TextFieldTheme` / `DialogTheme` / `cascade()` / `apply_pseudo_states`
// / `FieldTag` / `StyleField` / `classify` — internals
// or v0.2-lift candidates not yet exercised by a v0.1 user-facing
// surface. Lift in v0.2 if user demand surfaces; the SA25 ledger
// records the boundary. (`PseudoStates` is NOT withheld: custom widgets read
// their pseudo-state in paint through it — re-exported below beside
// `PseudoStateRead`, which composes it via `PseudoStateRead::states()`;
// api-leftovers-5.) (SA88 LIFTED `Border` / `BorderStyle` out of
// this withheld list — the weather-app Tier-1 demand surfaced them; they
// are now re-exported via the SA88 block above. `Dimension` is LIFTED by
// phase6.6 Stream A — per-widget sizing — which is the demand surface
// (`.width(300.0)` / `.height(100)` resolve `Dimension` through the
// umbrella per Doctrine rule 9); it is re-exported via the SA88 block
// above, mirroring the `Border`/`BorderStyle` lift.)
//
// SA87 / P3.13 fold (Phase 3 convergence): `Theme` is lifted to the
// umbrella because `examples/todo` (the production-feeling Phase 3
// binary) consumes `Theme::system_signal()` / `Theme::light()` /
// `Theme::dark()` directly through `app().theme(...)`. The umbrella
// dependency discipline (P0.13 binding) requires that every symbol an
// example body names is reachable through `openapp` alone.
pub use openapp_style::{ComputedStyle, FontStyle, FontWeight, Style, Theme};

// Chart heat: the theme's chart palette role group (`Theme::chart`) and its status scale.
pub use openapp_style::{ChartPalette, ChartStatus};

// ─── Design-token ramps + framework default colour-role module (G103) ──────
//
// Class-R reachability fix (`docs/build/lifecycle-sweep/R.md`, gated by
// `openapp/tests/misc_3/sweep_r_g103_theme_ramp_reexport_gate`). Two design-
// token surfaces were `pub` on `openapp-style` yet unreachable through the
// umbrella, forcing an umbrella-only app (P0.13 discipline) to either depend on
// `openapp-style` directly or restate framework literals by hand.
//
// (b) The four token RAMP types — `TypeScale` / `SpacingScale` / `RadiusScale`
//     / `ElevationScale` — are the argument types of `ThemeSpec::with_type_scale`
//     / `with_spacing` / `with_radius` / `with_elevation`. Without them a
//     downstream crate can name `ThemeSpec` (re-exported at the SA88 ledger
//     below) but cannot build a custom ramp to hand it. Re-exported dual+prelude
//     (Doctrine rule 9 — they pair with the prelude-resident `ThemeSpec`; the
//     prelude half lands in the `pub mod prelude` block below). They live at the `openapp-style` crate ROOT
//     (`mod theme` is private), so a whole-module glob is impossible — an
//     explicit brace list is the honest form, and the sweep gate is its drift
//     guard. Pre-check: grep confirmed none of the four is bound elsewhere in
//     this lib.rs.
//
// (c) The `defaults` colour-role MODULE — `defaults::border` / `rule` /
//     `neutral_fill` / `wash` (and the widget default packs) ARE the framework's
//     OWN control border + neutral fill; there is no equivalent colour ROLE on
//     `Theme`, so these functions are the only umbrella-only way to match the
//     stock controls' 1px frame / neutral surface. Re-exported as an explicit
//     list, crate-root only — mirroring the sibling `palette` colour module
//     below, which is also root-only (not prelude). The list leaves out the
//     names the root already exports (`ButtonVariant`, `ControlSize`), the
//     style crate's second name for `ButtonVariant`, and the two editor palette
//     builders, whose structs have no public consumer (the editors style
//     through their kind-typed parts). Each `defaults::*` fn takes `&Theme`, so the
//     caller pairs it with a build-time theme read (see G103(a) below).
//
// (a) There is NO missing build-time theme accessor. An app installs a theme by
//     first constructing the value it owns — `ThemeSpec::…​.resolve()` for a
//     static `Theme`, or a `Signal<Theme>` (e.g. `Theme::system_signal()`) for a
//     reactive one — and passing it to `WidgetApp::theme(impl Into<ReadSignal<
//     Theme>>)`. The app therefore ALREADY holds the handle: at build time it
//     reads its own `Theme` (or `theme_sig.get()` — a tracked reactive read,
//     never a callback) and feeds it to `defaults::*`. A new accessor on
//     `WidgetApp` would be a redundant back-channel to a value the caller
//     already has, and a footgun (it could only exist AFTER `.theme(..)`).
//     `ThemeSpec::resolve()` IS the honest static answer; the reactive answer is
//     the app's own `Signal<Theme>`. Both, plus `defaults` and the ramps, are
//     now umbrella-reachable — nothing further is missing. The invariant (an
//     app-side read of the installed theme reproduces `ThemeSpec::resolve()`'s
//     tokens AND the framework chrome colours) is pinned by
//     `misc_3/seam_g103_build_time_theme_read`.
/// The framework's default colour roles, paddings and widget style packs, as
/// functions of a [`Theme`].
pub mod defaults {
    pub use openapp_style::defaults::{
        accent_ink, badge_fill, badge_padding_x, banner_action_fill, banner_action_padding_x,
        banner_affordance_gap, banner_padding, border, breadcrumb_segment_gap,
        breadcrumb_segment_padding, breadcrumb_slots, button_ground, button_padding, button_slots,
        calendar_selected_fill, calendar_selected_ink, calendar_today_fill, caret_width,
        chip_dismiss_fill, chip_ground, chip_padding, chip_selected_style, chip_slots,
        code_area_padding_x, collection_slots, color_picker_gap, date_time_picker_gap, dial_slots,
        dialog_padding, dialog_surface, dialog_title_gap, disabled_opacity, disabled_slot,
        disclosure_group_slots, disclosure_header_inset, error_graphic, field_padding,
        filled_text_field_slots, find_highlight, focus_outline, focus_slot, form_dialog_inset,
        form_field_band_width, graphic_on, group_box_padding, group_box_title_inset, handle,
        icon_label_gap, indicator, ink_on, inline_file_picker_min_width, labeled_control_padding,
        line_height, link_ink, menu_bar_leading_inset, menu_panel, menu_panel_padding_y, menu_row,
        menu_row_padding_x, menu_separator, menu_separator_inset, motion, muted_ink, neutral_fill,
        palette_margin, palette_padding, palette_section_gap, popup_list_padding, quiet_fill,
        radio_option_gap, radio_option_padding, radio_slots, raised_surface, range_slider_slots,
        row_hover_alpha, row_hover_slot, row_pitch, rule, rule_on, scrim, scroll_thumb,
        scroll_track, segment_padding, segmented_control_indicator_ink, segmented_control_slots,
        selectable_row_slots, selected_row, selection_ground, sheet_cell_padding, sheet_cell_slots,
        sidebar_slots, slider_slots, stepper_slots, surface_pole, tab_close_gap, tab_padding_x,
        tab_panel_slots, text_area_padding, text_field_slots, text_selection,
        time_picker_active_field_fill, time_picker_active_field_ink,
        time_picker_active_field_padding, time_segment_gap, time_segment_inset, toast_glyph_gutter,
        toast_margin, toast_spacing, toolbar_gap, toolbar_overflow_wash, tooltip_anchor_gap,
        tooltip_fill, tooltip_ink, tooltip_padding, track, trigger_padding, trigger_slots, wash,
        wash_slot, wizard_footer_gap, ChipVariantKind, LineBoxRole, MotionRole, WashState,
    };
}

pub use openapp_style::{
    ElevationScale, FontSize, IntoFontSize, IntoRadius, IntoSpacingInsets, Radius, RadiusScale,
    RadiusStep, Spacing, SpacingInsets, SpacingScale, SpacingStep, TypeScale, TypeStep,
};

// card `w3-13` — the two names `defaults::wash(theme, ground, state)` and
// `ThemeSpec::with_wash(..)` cannot be called without: the GROUND a state
// layer lands on (it picks the layer's ink) and the `Theme::wash` alpha token.
// Without them an umbrella-only app could not reproduce a stock hover, which is
// exactly the G103 gap (c) closed for the border and the neutral fill.
pub use openapp_style::{GroundRole, ThemeDiagnostic, WashScale};

// card `w5-151` — the `Theme::lines` token's type (the rule / border weights
// `defaults::rule` / `border` / `handle` read, and `ThemeSpec::with_lines(..)`'s
// argument), beside its sibling `WashScale`.
pub use openapp_style::LineScale;

// Card `w3-25` — the motion token: `ThemeSpec::with_motion(..)` takes a
// `MotionScale`, and an app reads `Theme::motion` / `defaults::motion(..)`.
// Without these an umbrella-only app could not scope its animation lengths.
pub use openapp_style::{MotionEasing, MotionScale};

// Card api-tuning-consts — the dwell token: `ThemeSpec::with_dwell(..)` takes a
// `DwellScale` (the waits before something happens: the submenu hover intent),
// and an app reads `Theme::dwell`. Reduce motion leaves it as set.
pub use openapp_style::DwellScale;

// Card `role-valued-colors` (half 2) — the vocabulary an app writes a colour
// ROLE with, and the doors it reaches a builder through. Without these an
// umbrella-only app could not write `.color(ColorRole::Primary)`, which is the
// card's whole payoff. `ResolvedBorder` / `ResolvedOutline` are what the
// computed-style doors hand back; `Outline` itself was a gap older than the
// card (`Style::outline` was reachable, the type it takes was not).
// Witness: `misc_3::seam_umbrella_reachability_role_valued_colors` (E0432 at
// base) and the doctest below.
pub use openapp_style::{
    AppColorRole, Background, ColorRole, IntoBackground, IntoShadowStyle, IntoThemeColor, Outline,
    ResolvedBorder, ResolvedOutline, ShadowStyle, ThemeColor,
};

/// Role-valued colours through the umbrella alone:
/// a widget's ink, fill, border and focus ring each take a theme ROLE, and a
/// role resolves against the theme that PAINTS it.
///
/// ```
/// use openapp::{
///     WidgetApp, button, container, Background, Border, ColorRole, Outline, SignalScope,
///     Styled, Theme, ThemeColor,
/// };
/// SignalScope::new().run(|| {
///     let app = WidgetApp::new(|| {
///         // A focus ring goes on a widget that has one (a container rejects it).
///         let _ = button("Save").outline(Outline::new(2.0, 1.0, ColorRole::Primary));
///         WidgetApp::root(container()
///             .color(ColorRole::OnBackground)
///             .background(ColorRole::Surface)
///             .border(Border::solid(1.0, ColorRole::Primary)))
///     });
///     drop(app);
/// });
/// // One declaration, two themes, two colours.
/// let ink = ThemeColor::from(ColorRole::OnBackground);
/// assert_eq!(ink.resolve(&Theme::light()), Theme::light().on_background);
/// assert_eq!(ink.resolve(&Theme::dark()), Theme::dark().on_background);
/// let _fill: openapp::Paint = Background::from(ColorRole::Surface).resolve(&Theme::dark());
/// let border: openapp::ResolvedBorder =
///     Border::solid(1.0, ColorRole::Primary).resolve(&Theme::light());
/// assert_eq!(border.color, Theme::light().primary);
/// // A shadow's declaration is `ShadowStyle` (its resolved type is the
/// // paint crate's `Shadow`, which never holds a role).
/// let lift = openapp::ShadowStyle::new(
///     openapp::Point::new (  0.0,  2.0 ),
///     4.0,
///     0.0,
///     ColorRole::OnBackground,
/// );
/// let painted: openapp::paint::Shadow = lift.resolve(&Theme::dark());
/// assert_eq!(painted.color, Theme::dark().on_background);
/// ```
#[doc(hidden)]
mod _role_valued_colors_reachability_doctest_anchor {}

/// Reachability doctests — the design-token ramps + the `defaults` colour
/// module must resolve through the umbrella alone (an umbrella-only
/// app never depends on `openapp-style` directly). Fails fast under `cargo test
/// --doc` on any rename / removal that regresses a re-export.
///
/// ```
/// // (b) The four ramp types are nameable AND usable to build a custom ramp for
/// // `ThemeSpec::with_spacing(..)` umbrella-only. `SpacingScale` is
/// // `#[non_exhaustive]`; a `with_*` setter customises one step off the baseline.
/// use openapp::{ElevationScale, RadiusScale, SpacingScale, ThemeSpec, TypeScale};
/// let spacing = SpacingScale::baseline().with_md(10.0);
/// let theme = ThemeSpec::light().with_spacing(spacing).resolve();
/// assert_eq!(theme.spacing.md, 10.0);
/// fn _names(_a: &TypeScale, _b: &RadiusScale, _c: &ElevationScale) {}
/// ```
///
/// ```
/// // (c) The framework's own border / rule / neutral fill are reproducible
/// // from a `&Theme` through `openapp::defaults` — no restating of literals.
/// use openapp::{defaults, Color, Theme};
/// let t = Theme::light();
/// let _border: Color = defaults::border(&t);
/// let _rule: Color = defaults::rule(&t);
/// let _fill: Color = defaults::neutral_fill(&t);
/// // The stock hover over that fill is a LAYER: the ground it
/// // lands on names its ink, and the alpha is the theme's `wash` token.
/// let _hover_layer: Color =
///     defaults::wash(&t, openapp::GroundRole::Secondary, defaults::WashState::Hover).resolve(&t);
/// let _token: openapp::WashScale = t.wash;
/// ```
#[doc(hidden)]
mod _g103_token_ramp_and_defaults_reachability_doctest_anchor {}

// CARD B1 — the per-widget-kind sub-theme structs (`ButtonTheme` / … ) and the
// per-variant override API (`ThemeSpec::with_button_override`) are GONE: a
// `Theme` carries tokens only, and a button variant recolors either by a token
// move (`ThemeSpec::with_primary` recolors every Primary button, whose fill
// derives from the `primary` role) or per-instance via a `Styleable` slot / part
// override. The default packs key off `ButtonVariant`
// (`defaults::button_slots`). The former `with_button_override` reachability
// doctest anchor is deleted with the API it pinned.

// ─── Palette catalog (P3.7.1 — design-token vocabulary) ──────────────────
//
// The `palette` module is the canonical home for framework + example
// color constants. Re-exported here so example apps (which depend ONLY
// on the `openapp` umbrella per P0.13 BINDING) can consume named
// palette tokens via `openapp::palette::NEUTRAL_BACKDROP_LIGHT` etc.,
// not via inline `Color::rgb(...)` literals. Consumed by P3.7.25
// text-playground (backdrop tints) + P3.7.26 hello-window (gradient
// stops) + future palette-adopting example surfaces. The P3.7.28 cross-
// app token audit (`docs/build/CROSS_APP_TOKEN_AUDIT.md`) enforces this
// discipline workspace-wide.
pub use openapp_style::palette;

// ─── Accessibility preferences (P3.2 — OS-level a11y signal) ─────────────
//
// `AccessibilityPreferences` is the user-facing struct apps subscribe to
// via `AccessibilityPreferences::signal()`. Re-exported through
// the umbrella per the v0.1 umbrella-only discipline. The
// `AccessibilityBackend` trait + `DefaultBackend` are framework-internal
// and stay sub-crate-only.
pub use openapp_style::AccessibilityPreferences;

// ─── Phase 3 hot-reload surface (P3.10; SA82) ─────────────────────────────
//
// SA87 / P3.13 fold (Phase 3 convergence): when the `hot-reload`
// cargo feature is active, the `theme_from_path` constructor is
// reachable through the umbrella so `examples/todo` (and any
// adopter app) can subscribe to a file-watched `Signal<Theme>`
// without importing `openapp-style` directly. The companion error
// type `ThemeError` is also re-exported so application code can
// `match` on the `Result<Signal<Theme>, ThemeError>` returned by
// `theme_from_path(...)`. `pump_pending_reloads` is the
// test-friendly main-thread drain helper used by the
// `phase3_hot_reload_state_preservation.rs` ship-gate.
#[cfg(feature = "hot-reload")]
pub use openapp_style::{theme_from_path, ThemeError};

// The ONE reload call of the one hot-reload engine — themes, assets, files,
// style sheets and catalogs.
#[cfg(feature = "hot-reload")]
pub use openapp_async::pump_pending_reloads;

// Tier 2: ask every window body to rebuild on the next turn.
#[cfg(feature = "hot-reload")]
pub use openapp_async::hot_reload::request_rebuild;

// Tier 3: the state of Rust code hot patching (`dx serve --hot-patch`, feature
// `hot-patch`), for a status line in a development build. `Off` otherwise.
// `hot_call` lets code no window body reaches take patches too.
pub use openapp_widget::{hot_call, hot_patch_status, HotPatchEvent, HotPatchStatus};

// Tier 1b: the asset producers and the generic `watched_file` reach apps
// through the umbrella too.
#[cfg(feature = "hot-reload")]
pub use openapp_style::{
    watched_file, watched_font, watched_image, watched_style, AssetError, FontHandle, ImageHandle,
    WatchedStyle,
};

// ─── Phase 5.0 i18n `.ftl` hot-reload (p5i18n-14 / C9) ────────────────────
//
// With `hot-reload`, `WidgetApp::translations(Catalogs::watched(..))` follows
// its `.ftl` files on the one hot-reload engine: the runtime's one per-turn
// drain applies a changed catalog with NO manual pump call (card w5-84).

// ─── Widget trait + multi-window orchestrator (P1.3 / P1.12 / P1.13) ───────
//
// Class E #24 closure (`docs/build/impl/classE24-widget-app-auto-install-
// default-factories.md`): `WidgetApp` is no longer re-exported directly
// from `openapp-widget`. Instead, the umbrella owns a thin newtype
// wrapper (in [`crate::widget_app`]) whose `new` constructor auto-
// installs the default `TextModelRegistry` + `FindableRegistry`
// factories before forwarding to `openapp_widget::WidgetApp::new`. The
// dep-graph audit (in the impl doc + the module-level rustdoc on
// `crate::widget_app`) shows that the install calls cannot live in
// `openapp-widget` itself without creating a circular dep:
// `openapp-text` depends on `openapp-widget`, and the install
// functions live in `openapp-text` + `openapp-widgets` — the umbrella
// is the unique top-of-graph crate that can name both. The free
// function `install_default_factories` is also re-exported for apps
// that construct widget trees outside the `WidgetApp::new` entry-point
// (custom `App` impls per ARCH §11.2:2503).
/// Widget preparation and its borrowed transient allocation are nameable by
/// applications depending only on the umbrella crate.
///
/// ```
/// use openapp::{DetachedGeometryFrame, GeometryCtx, IntrinsicSize, MeasureCtx,
///     PaintCtx, Renderable, Size, StyleProps, Widget};
/// use openapp::space::{Committed, Local, Rect};
/// struct PreparedLeaf;
/// impl Renderable for PreparedLeaf {
///     fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
/// }
/// impl Widget for PreparedLeaf {
///     fn style_properties(&self) -> Option<&StyleProps> { None }
///     fn intrinsic_size(&self, _: &MeasureCtx<'_>) -> Option<IntrinsicSize> {
///         Some(IntrinsicSize::new(Size::default()))
///     }
///     fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, _: Rect<Committed>) {
///         let frame: Option<DetachedGeometryFrame<'_>> = ctx.detached_frame();
///         if let Some(frame) = frame {
///             let local: Rect<Local> = frame.local();
///             assert_eq!(local.origin, openapp::space::Point::<Local>::ZERO);
///         }
///     }
/// }
/// let _ = PreparedLeaf;
/// ```
pub use openapp_widget::{
    DetachedGeometryFrame, DetachedPaintFrame, EventCtx, FindBarStyles, Frame, GeometryBounds,
    GeometryCtx, GeometryMount, IdPublication, IntrinsicSize, LocalPaintCtx, MaybeSignal,
    MeasureCtx, MeasureInput, Measured, PaintCtx, Renderable, SubmitFocus, SubmitKey, Widget,
    WindowSink,
};
// api-h3 lane W (audit A20b) sealed the framework probes off `Widget` onto
// `openapp_widget::WidgetInternals`; API W2 keeps that trait off the umbrella
// and the prelude (sealed stops implementing, not calling), and the erasure
// `into_boxed_widget` is a provided `Widget` method again.

// w5-102: umbrella-only custom collection leaves use the framework's item
// surface and outline painters; never duplicate the state wash algorithm.
pub use openapp_widget::{
    paint_item, paint_outline_ring, paint_resolved_surface, ItemState, ItemSurfaces,
    ResolvedSurface,
};

pub use openapp_style::PseudoStates;
pub use openapp_widgets::pseudo_state_paint::PseudoStateRead;

// hairline-parts — the PART kinds (`SurfaceStyle` / `InkSurfaceStyle` /
// `HairlineStyle`, card w3-21's `LabelStyle` / `InkStateStyle`, and api-h3's
// narrow `FillStyle` / `DiscStyle` / `InkFillStyle` / `RingStyle`) are the parameter types of every `<part>_style(..)` builder
// (`Slider::track_style`, `Menu::separator_style`, `SplitView::divider_style`,
// `Divider::rule_style`, `RichDocArea::block_outline_style`, …). Public API
// discipline: a public method may not take a type the caller cannot name, so an
// umbrella-only app reaches every kind here (and in the prelude).
/// `SurfaceChrome` joins them as the holder a widget STORES a part in: a declared viewport's bar reads its track and thumb off the
/// widget (`ScrollViewport::track_part` / `thumb_part` take
/// `Fn(&W) -> &SurfaceChrome`), so a widget written against the umbrella alone
/// must be able to name it — as must a named `extent` helper its argument
/// type, `GeometryCtx`. Witness (umbrella paths only; `no_run`: it pins that
/// every name resolves, and rustdoc repeats it once per re-exported item, so
/// running it would build a signal runtime on several merged-doctest threads):
///
/// ```no_run
/// use openapp::{
///     EdgePolicy, GeometryCtx, MountCtx, PaintCtx, Renderable,
///     ScrollAxes, ScrollController, ScrollViewport, ScrollbarKind, ScrollbarMode, Size,
///     SurfaceChrome, SurfaceStyle, Widget,
/// };
/// use openapp::{Color, Paint};
/// use openapp::space::{Committed, Rect};
///
/// struct Log {
///     controller: ScrollController,
///     track: SurfaceChrome,
///     thumb: SurfaceChrome,
/// }
/// impl Renderable for Log {
///     fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
/// }
/// /// The declaration's content extent, as a NAMED helper.
/// fn log_extent(_log: &Log, _ctx: &GeometryCtx<'_>, bounds: Rect<Committed>) -> Size {
///     Size { width: bounds.size.width, height: 4_000.0 }
/// }
/// impl Widget for Log {
///     fn style_properties(&self) -> Option<&openapp::StyleProps> { None }
///     fn mount(&self, mount: &MountCtx<'_>) {
///         mount.scroll_viewport(
///             ScrollViewport::new(&self.controller, ScrollAxes::Vertical, EdgePolicy::Chain)
///                 .scrollbar(ScrollbarKind::Interactive, ScrollbarMode::Auto)
///                 .track_part(|log: &Self| &log.track)
///                 .thumb_part(|log: &Self| &log.thumb)
///                 .extent(log_extent),
///         );
///     }
/// }
/// let ink = |a| SurfaceChrome::new(SurfaceStyle::new().background(Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, a))));
/// let _log = Log { controller: ScrollController::new(), track: ink(0x14), thumb: ink(0x33) };
/// ```
pub use openapp_widget::{
    DiscStyle, EditorInkStyle, FillStyle, GutterStyle, HairlineStyle, InkFillStyle, InkStateStyle,
    InkSurfaceStyle, LabelStyle, RingStyle, SurfaceChrome, SurfaceStyle,
};

/// Declarative mappings are available without a direct widget-crate dependency.
///
/// ```
/// use openapp::prelude::{Mapping, MappingValue, ResolvedMapping};
/// let input: MappingValue<bool> = false.into();
/// let declaration: Mapping = Mapping::new().skip_hits(input);
/// let resolved: ResolvedMapping = declaration.resolve(
///     openapp::LayoutDirection::Ltr, openapp::space::Rect::<openapp::space::Committed>::default(),
/// );
/// assert!(!resolved.skip);
/// ```
pub use openapp_widget::{Mapping, MappingValue, ResolvedMapping};

// ─── Widget escape-hatch surface unreachable behind the P0.13 layering rule ──
//
// Reachability-sweep fold (umbrella-only discipline / P0.13 BINDING). Every
// example (and any umbrella-only consumer) is forbidden from depending on the
// `openapp-*` sub-crates directly — the rule restated in every example's
// `Cargo.toml` — so a type is part of the *usable* public API only if it
// reaches `openapp`. The symbols below are all named by an already-umbrella-
// reachable public API (a public `Widget` default-method signature, an
// `EventCtx` / `PaintCtx` public surface), yet were never re-exported — so a
// consumer could name the API but not the type it forces, leaving the escape
// hatch walled off. Grep-verified: none of these names was already bound at
// this crate root (no E0252). Each group cites the forcing surface:
//
// - `EventFilter` / `ModifierMatch` / `InterceptorHandle` — the ARCH §5.5
//   global event-interception surface. A
//   widget registers a global interceptor from inside its own
//   `Widget::handle` via `EventCtx::push_interceptor(handle, EventFilter)`
//   (the in-handler door — `EventCtx` is already re-exported above), then pops
//   with the returned `InterceptorHandle`. The stack itself stays in the
//   runtime: one built outside it is never consulted. This is THE escape
//   hatch for "intercept a bare Enter in a composer / route a global Cmd-K".
//   (The mount-time door `Runtime::register_interceptor` stays behind the
//   deliberately-unexposed per-window `Runtime`; the in-handler door fully
//   covers the umbrella-only widget-author case.)
// - `WidgetHandle` — the typed widget reference. Forced by
//   `EventCtx::push_interceptor(widget: WidgetHandle<W>, …)` and
//   `EventCtx::request_focus(WidgetHandle<W>)`: a widget that owns a child
//   handle cannot pass it without naming the type.
// - `AccessibilityNode` / `AxRole` / `AxState` / `AxNumeric` — forced by the
//   public `Widget::accessibility(&self) -> Option<AccessibilityNode>` default
//   method. A custom widget with semantic meaning overrides it and returns
//   `Some(AccessibilityNode { role: AxRole::…, … })`; without these types
//   reachable, an umbrella-only widget cannot join the accessibility tree.
// - `AxItem` / `AxItemCollection` — forced by the public
//   `Widget::accessibility_items(&self) -> Option<AxItemCollection>` default
//   method (the compliance-by-default item surface): an umbrella-only
//   collection widget cannot publish enumerable items without naming them.
//   `AxExpandAction` — forced by `AxActionTable::expansion`, whose closure
//   receives it when an assistive technology expands or collapses a node.
// - `ModalControl` — forced by the public
//   `Widget::as_modal_control(&self) -> Option<ModalControl>` default method
//   (a third-party modal widget overrides it to opt into Esc / outside-click
//   dismissal). `ModalCloseNotice` rides with it: `ModalControl::close_notice`
//   takes the widget's close notice (api-leftovers-5 follow-up).
// - `PaintTarget` — the `pub target: PaintTarget` field (+ `with_target`) on
//   the already-reachable `PaintCtx`; a print-aware custom widget matches on
//   `ctx.target` in its `paint` and must be able to name the enum.
// - `LayoutStyle` — forced by the public `Sizable` trait (already reachable): its
//   required methods `fn sizing(&self) -> &LayoutStyle` / `fn sizing_mut(&mut self)
//   -> &mut LayoutStyle` cannot be written without naming `LayoutStyle`, so the
//   documented "embed one `sizing: LayoutStyle` field + a 2-line `impl Sizable`"
//   adoption pattern needs it at the umbrella.
// - `CaretView` — forced by `WidgetArena::register_caret_view(node, view:
//   CaretView)` and the mount declarations that carry a `CaretView`, which a
//   caret-owning custom editor reaches from its `Widget::mount(&self, mount:
//   &MountCtx)` override to register its declarative caret geometry.
pub use openapp_widget::{
    AccessibilityNode, AxExpandAction, AxItem, AxItemCollection, AxNumeric, AxOrientation, AxRole,
    AxState, AxToggle, CaretView, EventFilter, InterceptorHandle, LayoutStyle, ModalCloseNotice,
    ModalControl, ModifierMatch, PaintTarget, SolvedChild, SyncWriter, TaffyStyleContribution,
    WidgetHandle,
};

// `ModalControl::initial_focus` takes the initial-focus
// resolver and `WidgetApp::with_find_bar` the find-bar factory: both aliases
// reach the umbrella so the signatures name `openapp::` types.
pub use openapp_widget::{FindBarFactory, InitialFocus};

/// Interception escape-hatch reachability doctest — an umbrella-only consumer
/// (which does not depend on `openapp-widget` directly) must be able to REGISTER a global event interceptor from
/// inside its own widget, plus WRITE the a11y / modal / paint-target overrides
/// whose public `Widget` default-method signatures name the forced types in
/// the block above. Proves the escape hatch end-to-end through `openapp::`
/// alone (crate-root tier) AND through `use openapp::prelude::*;` (Doctrine
/// rule 9 — reachability is BOTH crates). Fails fast under `cargo test --doc`
/// on any rename / removal that regresses the interception + forced-widget
/// surface. Compile-only (`if false` for the async offload; the interceptor
/// registration lives inside a never-run `handle`): the doctest NAMES the
/// surface, it does not drive a runtime.
///
/// ```
/// // (a) crate-root tier — every symbol resolves via `openapp::…` alone.
/// use openapp::{
///     AccessibilityNode, AxNumeric, AxOrientation, AxRole, AxState, CancelFlag, CaretView,
///     EventCtx, EventFilter, EventResult, InterceptorHandle,
///     Key, ModalControl, ModifierMatch, Modifiers, PaintCtx, PaintTarget, Rect,
///     Renderable, Size, LayoutStyle, UiEvent, Widget, WidgetHandle,
/// };
///
/// // A composer that intercepts a BARE Enter globally, through the general
/// // escape hatch — registered from inside its own `handle`; removing
/// // the input ends it. Umbrella-only imports throughout.
/// struct Composer {
///     input: WidgetHandle<dyn Widget>,
///     interceptor: std::cell::Cell<Option<InterceptorHandle>>,
/// }
/// impl Renderable for Composer {
///     fn paint(&self, ctx: &mut PaintCtx<'_>, _: openapp::space::Rect<openapp::space::Committed>) {
///         // `PaintCtx::target` is a `pub PaintTarget` field — a print-aware
///         // custom widget must be able to name the enum to read it.
///         let _target: &PaintTarget = &ctx.target;
///     }
/// }
/// impl Widget for Composer {
///     fn style_properties(&self) -> Option<&openapp::StyleProps> { None }
///     fn handle(&self, ctx: &mut EventCtx<'_>, _e: &UiEvent<openapp::space::Committed>) -> EventResult {
///         if self.interceptor.get().is_none() {
///             // Exact-match Enter: Shift-Enter (newline) is NOT intercepted.
///             let h = ctx.push_interceptor(
///                 self.input,
///                 EventFilter::key_chord(Key::Enter, Modifiers::NONE, ModifierMatch::Exact),
///             );
///             self.interceptor.set(Some(h)); // pop early with pop_interceptor
///         }
///         EventResult::Ignored
///     }
///     // The a11y + modal override signatures must be WRITABLE with umbrella-
///     // only imports (their default-method return types are the forced surface).
///     fn accessibility(&self) -> Option<AccessibilityNode> { None }
///     fn as_modal_control(&self) -> Option<ModalControl> { None }
/// }
///
/// // Turning the router off early pops the stored handle.
/// fn _turn_off(ctx: &mut EventCtx<'_>, c: &Composer) {
///     if let Some(h) = c.interceptor.get() {
///         ctx.pop_interceptor(h);
///     }
/// }
///
/// // The a11y node-construction vocabulary is nameable.
/// fn _ax(_: AxRole, _: AxState, _: AxNumeric) {}
///
/// // The `Sizable` carrier (`LayoutStyle`) + the custom-editor caret-view value: both
/// // are forced by an already-reachable API (`Sizable::sizing` / `WidgetArena::
/// // register_caret_view`) yet were unreachable before this fold.
/// fn _more_forced(_: &LayoutStyle, _: &CaretView) {}
///
/// // The awaitable worker-offload bridge reaches via the umbrella alone.
/// fn _offload() {
///     if false {
///         let _ = openapp::unblock(|| 6 * 7);
///         let _ = openapp::unblock_cancellable(|_flag: CancelFlag| 6 * 7);
///     }
/// }
/// ```
///
/// ```
/// // (b) prelude tier — `use openapp::prelude::*;` alone must reach the same
/// // interception + forced-widget surface (a crate-root-only add would leave
/// // this arm RED).
/// use openapp::prelude::*;
///
/// struct Router {
///     target: WidgetHandle<dyn Widget>,
/// }
/// impl Renderable for Router {
///     fn paint(&self, _: &mut PaintCtx<'_>, _: openapp::space::Rect<openapp::space::Committed>) {}
/// }
/// impl Widget for Router {
///     fn style_properties(&self) -> Option<&openapp::StyleProps> { None }
///     fn handle(&self, ctx: &mut EventCtx<'_>, _e: &UiEvent<openapp::space::Committed>) -> EventResult {
///         let _h: InterceptorHandle = ctx.push_interceptor(self.target, EventFilter::All);
///         EventResult::Ignored
///     }
///     fn accessibility(&self) -> Option<AccessibilityNode> { None }
///     fn as_modal_control(&self) -> Option<ModalControl> { None }
/// }
/// fn _names(
///     _: ModifierMatch,
///     _: &PaintTarget,
///     _: AxRole,
///     _: &LayoutStyle,
///     _: &CaretView,
/// ) {
/// }
/// ```
#[doc(hidden)]
mod _interception_escape_hatch_reachability_doctest_anchor {}

// ─── Phase 4 scene graph (P4.2) ─────────────────────────────────────────────
//
// `SceneNode: Widget` extension trait + `SceneView<N>` host widget land
// on the umbrella so the `scene-editor` example (P4.2 AP#11 production
// caller; P4.17 full version) reaches them without importing
// `openapp-scene` directly. Per the umbrella-only discipline noted on
// every example's `Cargo.toml`, sub-crate imports in examples are
// auto-defects; the re-exports below close the route.
pub use openapp_scene::{
    scene_view, SceneNode, SceneNodeId, SceneNodeSemantics, ScenePixelUnit, SceneView,
    SceneViewHandle, SceneViewMode, Viewport, WidgetSceneNode, Zoom, ZoomBounds,
    BUNDLED_SCENE_CATALOGS,
};

// ─── Phase 4 Popup primitive (P4.3; D4 BINDING) ─────────────────────────────
//
// `Popup<W>` is THE foundation popup primitive per Phase 4 INDEX D4:
// every "popup-shaped" surface (ContextMenu, CommandPalette, Combobox,
// in-canvas menu) instantiates `Popup<W>`. `PopupAnchor` describes the
// directional anchor relationship. The dismiss reason is
// `PopupDismissReason`; `resolve_anchor` is the public anchor-resolve + flip-on-
// overflow helper consumers may call directly when pre-computing
// placement. P4.3 lands the primitive; consumers (P4.8 ContextMenu,
// P4.11 CommandPalette, P4.15 Combobox) reach for it through this
// umbrella re-export.
pub use openapp_widget::{
    resolve_anchor, OutsideClickDelivery, Popup, PopupAnchor, PopupDismissReason, PopupOptions,
    PopupRegion,
};

// ─── Phase 4 P4.11 — CommandPalette<I> (D4 + D8 BINDING) ──────────────
//
// `CommandPalette<I: Clone + 'static>` is the Cmd+P fuzzy-find dialog
// per `docs/build/phase4/p4-11-command-palette.md`, §30-reconciled to
// the WIDGETS.md closure model (2026-07-07): the `PaletteItem` trait is
// DELETED (labels via `Display`; keywords via a custom `matcher` +
// `rank::score_with_keywords`; row icons via a custom `item_renderer`
// composing `Image`). `shortcut_palette` binds a global toggle chord
// (§30). The widget wraps a window-centered `Popup<PaletteBody<I>>`
// (D4 BINDING). Determinism contract: no `HashMap` on the fuzzy-rank
// path — witness at PLAN §8.5 test #24
// (`crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`).
pub use openapp_widgets::SpellcheckConfig;

pub use openapp_widgets::{command_palette, shortcut_palette, CommandPalette, PaletteBody};

// ─── Phase 4 Native menu surface (P4.8; D4 + D5 BINDING) ────────────────────
//
// `MenuDef` + `MenuItem` are the menu-bar-side data type per
// `docs/ARCHITECTURE.md` §11.3. `set_menu_policy` is the app-global
// policy setter (Path A) per the P4.8 card § Sub-deliverable B;
// `set_menu_bar` dispatches per the stored policy: Drawn
// (in-canvas via `Popup<MenuBar>` per D4) or Native (NSMenu via
// objc2 per D5, the cfg-isolated `crate::macos::menu` backend).
//
// The MenuBar / Menu / ContextMenuWidget widgets re-exported below
// from `openapp-widgets` are the rendering surface companions:
// MenuBar is the `W` in `Popup<MenuBar>`; Menu is the `W` in
// `Popup<Menu>`; ContextMenuWidget wraps Menu with
// `PopupAnchor::AtPoint(click_point)` for right-click consumers.
//
// Pre-check (P4.6-fix1 lesson — `e6671ee` HOT-FIX pattern): grep
// confirmed `MenuDef`/`MenuItem`/`set_menu_bar`/`set_menu_policy`/
// `MenuBar`/`Menu`/`ContextMenuWidget` are NOT already re-exported
// elsewhere in this lib.rs. `MenuPolicy` is not on the umbrella surface:
// the menu bar's policy is the framework's, not an app door.
// Menu buildout Tier 1+2 (2026-07-06) — `MenuRole` (the Predefined
// framework-item vocabulary), `standard_menu_bar()` + its builder types,
// and the shared role-dispatch queue entry points join the original
// P4.8 quartet. All NEW symbols — no clashes.
pub use openapp_platform_services::{
    dispatch_menu_role, set_menu_bar, standard_menu_bar, MenuDef, MenuItem, MenuRole, MenuSection,
    StandardMenuBar,
};

// Native-context-menu campaign CM-1 — the context-menu policy seam.
// `ContextMenuPolicy` (the enum) is re-exported above from
// `openapp_platform`; these are the platform-services setter/getter
// pair. DECOUPLED from the menu bar's policy, which is off the umbrella
// surface: §11.3's `MenuPolicy` governs the menu BAR only,
// while this pair keys right-click context menus (PlatformNative
// default = real NSMenu on macOS; InCanvas = the Skia opt-out +
// non-macOS / headless fallback).
pub use openapp_platform_services::{context_menu_policy, set_context_menu_policy};

// Menu buildout Tier 3a (2026-07-06) — the ARCH §11.3 ActionId action
// registry: define an action once (`register_action`), project it into
// menus via `MenuSection::command(id)` / `MenuItem::Command`. All NEW
// umbrella symbols — no clashes.
pub use openapp_platform_services::{
    action_in, register_action, registered_actions, registered_actions_in, run_action,
    run_action_in, scoped_action, scoped_action_or_inert, unregister_action, unregister_action_in,
    ActionDef, ActionHandle, ActionId, ActionScopeExt, ScopedActionRefused,
};

// Menu buildout Tier 3b (2026-07-07) — the command-palette projection of
// the action registry. `action_palette(visible)` returns a
// `CommandPalette<CommandEntry>` listing every registered enabled
// action; mount as the LAST root child (the §30 palette mount).
pub use openapp_widgets::{
    action_palette, action_palette_in, action_palette_items_keyed, action_palette_items_keyed_in,
    shortcut_help, shortcut_help_in, ActionPaletteItems, CommandEntry,
};

pub use openapp_widgets::{Menu, MenuBar, MenuDefaults, MenuRequest, MenuTarget};

// MenuButton buildout (79ea6f06a) — the in-chrome anchored command-menu
// trigger: a labeled shell you place INSIDE your own layout (a header, a
// toolbar, a hamburger corner) that opens its `MenuDef` as a `Popup<Menu>`
// directly below itself on click (keyboard Space/Enter + a11y `expanded`
// wired). It is the missing middle between `MenuBar` (in-canvas labels) and
// `standard_menu_bar` (native NSMenu), letting an umbrella-only app (e.g.
// CoWriterOA) project its ActionId registry via `MenuItem::command(id)` into
// in-header File/Edit/Insert/Format menus. Re-exported dual+prelude (Doctrine
// rule 9 — reachability is BOTH crates): `openapp::MenuButton` AND
// `use openapp::prelude::*;` both resolve (the prelude half lands in the
// `pub mod prelude` block below). Both NEW symbols — grep confirmed neither
// `menu_button` nor `MenuButton` is re-exported elsewhere in this lib.rs.
pub use openapp_widgets::{menu_button, MenuButton};

// w7-18a — the door that closes a MenuButton's chain (`MenuButton::dismiss_chain`).
pub use openapp_widgets::MenuDismiss;

/// MenuButton reachability doctest — the in-chrome command-menu trigger must
/// resolve via the umbrella alone, through the crate root and the prelude; fails fast
/// under `cargo test --doc` on any rename / removal that regresses either the
/// crate-root re-export or the prelude glob.
///
/// ```
/// // (a) crate-root path — `openapp::MenuButton` / `openapp::menu_button`.
/// use openapp::{menu_button, MenuButton};
///
/// fn _smoke() {
///     let _ = menu_button;
///     fn _takes_menu_button(_: &MenuButton) {}
/// }
/// ```
///
/// ```
/// // (b) prelude-glob path — `use openapp::prelude::*;` alone must reach both
/// // the free constructor and the builder type (a top-level-only re-export
/// // would leave this arm RED).
/// use openapp::prelude::*;
///
/// fn _smoke() {
///     let _ = menu_button;
///     fn _takes_menu_button(_: &MenuButton) {}
/// }
/// ```
#[doc(hidden)]
mod _menu_button_reachability_doctest_anchor {}

// `with_theme` C6 (SPEC §Public API / §Mechanism item 9) — the cascade scope.
// `with_theme(spec, child)` + `ThemeScope` re-root BOTH theme channels for a
// subtree (dark chrome over a light window, a branded surface color, …).
// `Styleable` / `StyleSlots` (the openapp-style styling substrate the scope +
// widgets consume) ride along so app code can name the whole vocabulary through
// the umbrella alone (`ThemeSpec` already re-exported below at the SA88
// ledger). The resolved scope theme is the scope's internal mechanism: no
// public API takes or returns it, so it is not re-exported. Re-exported
// dual+prelude (Doctrine rule 9 — reachability is BOTH crates); the prelude
// half lands in the `pub mod prelude` block below.
pub use openapp_widgets::{with_theme, StyleSlots, StyleTarget, Styleable, ThemeScope};

/// `with_theme` reachability doctest — the cascade scope must resolve via the
/// umbrella alone, through the crate root and the prelude; fails fast under
/// `cargo test --doc` on any rename / removal that regresses either the
/// crate-root re-export or the prelude glob.
///
/// ```
/// // (a) crate-root path — `openapp::with_theme` / `openapp::ThemeScope`.
/// use openapp::{with_theme, ThemeScope, Styleable, StyleSlots, ThemeSpec, Container};
///
/// // Coerce the generic `with_theme` to a concrete fn pointer (proves the free
/// // constructor is reachable + monomorphizable) WITHOUT constructing one (the
/// // ctor mints signals — main-thread-only, unsafe under parallel doctests).
/// fn _uses(_f: fn(ThemeSpec, Container) -> ThemeScope) {}
/// fn _smoke() {
///     _uses(with_theme);
///     fn _takes_theme_scope(_: &ThemeScope) {}
///     fn _takes_styleable<T: Styleable>(_: &T) {}
///     fn _takes_style_slots(_: &StyleSlots) {}
/// }
/// ```
///
/// ```
/// // (b) prelude-glob path — `use openapp::prelude::*;` alone must reach the
/// // free constructor and every companion type.
/// use openapp::prelude::*;
///
/// fn _uses(_f: fn(ThemeSpec, Container) -> ThemeScope) {}
/// fn _smoke() {
///     _uses(with_theme);
///     fn _takes_theme_scope(_: &ThemeScope) {}
///     fn _takes_style_slots(_: &StyleSlots) {}
///     fn _takes_styleable<T: Styleable>(_: &T) {}
/// }
/// ```
#[doc(hidden)]
mod _with_theme_reachability_doctest_anchor {}

// ─── One tray door on every host (hunt U5-8, card api-host-neutral) ─────────
//
pub use openapp_platform_services::{PlatformTrayService, TrayConfig, TrayIcon, TrayService};

// ─── SA88 — weather-app Tier-1 umbrella reachability ledger ─────────────────
//
// The `weather-app` example (the first real consumer app composed against the
// umbrella-only v0.1 boundary) surfaced a cluster of reachability gaps: symbols
// that exist + are `pub` on their implementation sub-crates, but were never
// re-exported through the `openapp` umbrella. Under the umbrella-only discipline
// (P0.13 BINDING — apps must not name `openapp-*` sub-crates) those symbols are
// unnameable, so builder methods that already accept them (`Row::align` /
// `Row::justify` / `Stack::align` / `Button::icon_position`, …) could not be
// called. SA88 closes the gap by adding the missing `pub use` lines below (and
// the matching prelude block — Doctrine rule 9: reachability is BOTH crates).
// No sub-crate visibility changed.
//
// Tier-1 surface added by SA88 (NEW names — none clash; silent-rebase pre-check
// grepped each over this lib.rs and found no prior root re-export):
//
// - [`AlignItems`] / [`JustifyContent`] (`openapp-layout`) — the flex-alignment
//   enums `Row::align(AlignItems)` / `Row::justify(JustifyContent)` (and the
//   `Column` equivalents) consume. `openapp-layout` is their canonical home
//   (`openapp_layout::taffy_integration`); the row/column builders already
//   import them internally.
// - [`Stack`] / [`stack`] (`openapp-widgets`) — the z-layered overlap container
//   widget + its free-fn constructor (the `Image` precedent shape).
// - [`spacer_of`] (`openapp-widgets`) — fixed-size spacer constructor (companion
//   to the already-re-exported `spacer` / `Spacer`).
// - [`icon`] / [`Icon`] (`openapp-widgets`) — the DISPLAY-widget `Icon` + its
//   `icon()` constructor. The widgets crate establishes the naming: `Icon` is
//   the display widget; [`PaintIcon`] (= `openapp_paint::Icon`) is the SVG
//   SOURCE resource, and [`IconError`] is its parse error. SA88 propagates that
//   exact convention to the umbrella root. (`PaintIcon` / `IconError` at the
//   root are their one path.)
// - [`IconPosition`] (`openapp-widgets`) — the `Button::icon_position(IconPosition)`
//   enum (`Leading` / `Trailing`). Already re-exported at the `openapp-widgets`
//   crate root (button.rs), so this is a single-layer umbrella add.
// - [`ThemeSpec`] (`openapp-style`) — the desync-proof theme builder
//   (`ThemeSpec::resolve()`).
// - [`Border`] / [`BorderStyle`] (`openapp-style`) — the border value + its line
//   style enum. Lifted now (the weather app is the demand) out of the SA25
//   "kept sub-crate-only … v0.2-lift candidates" withheld list — see the updated
//   SA25 comment below (`Dimension` is now lifted too, by phase6.6 Stream A).
// - [`Dimension`] (`openapp-style`) — the logical-pixel sizing value type
//   (`Px` / `Percent` / `Auto`). Lifted now (phase6.6 Stream A — per-widget
//   sizing — is the demand surface) out of the SA25 withheld list, mirroring the
//   SA88 `Border`/`BorderStyle` lift: the `.width(300.0)` / `.height(100)`
//   ergonomic resolves `Dimension` through `openapp` alone (Doctrine rule 9).
// - [`Pct`] (`openapp-style`) — the postfix percentage sugar trait
//   (blanket-impl on `f32`/`i32`) that the documented `.width(40.pct())` form
//   needs IN SCOPE to resolve `40.pct() -> Dimension`. Rides alongside
//   `Dimension` here (and in the prelude below): without it the sugar is
//   unreachable umbrella-only and only the `.width(Dimension::Percent(0.40))`
//   long form works — the exact `Sizable`-style silent method-resolution gap.
// - [`Preferences`] (`openapp-platform-services`) — the on-disk key/value store
//   (the `persisted_signal` backing), with [`PreferencesError`], the typed reason
//   `Preferences::load` hands the app (api-h3 lane E).
// - [`CancelHandle`] / [`CancelFlag`] (`openapp-async`) — the cooperative async
//   cancellation pair (pub structs at the async crate root).
pub use openapp_async::{CancelFlag, CancelHandle};

// `GridTrack` (the `openapp-layout` `Px`/`Fr`/`Auto`/`MinMax` grid-track enum)
// rides the same tier as the flex-alignment enums: it is the ONLY companion type
// the umbrella `Grid::columns`/`Grid::rows` builders name, so an umbrella-only
// app must reach it to construct the `Vec<GridTrack>` those builders require.
// ALSO folded into the `pub mod prelude` block below (the AlignItems/JustifyContent
// dual+prelude discipline).
pub use openapp_layout::{AlignItems, GridTrack, JustifyContent};

pub use openapp_platform_services::{Preferences, PreferencesError};
pub use openapp_style::{Border, BorderStyle, Dimension, Pct, ThemeSpec};
pub use openapp_widgets::{
    icon, spacer_of, stack, Icon, IconError, IconPosition, PaintIcon, Stack,
};

/// Reachability doctest — every symbol below (the surface a small networked
/// app uses) must resolve via the umbrella alone (root re-exports); fails fast under `cargo test --doc` on any rename / removal that
/// regresses umbrella reachability. The prelude half is pinned by the
/// companion doctest at the end of this module.
///
/// ```
/// use openapp::{AlignItems, JustifyContent, Alignment};
/// use openapp::{stack, Stack, spacer_of};
/// use openapp::{icon, Icon, PaintIcon, IconError, IconPosition};
/// use openapp::{ThemeSpec, Border, BorderStyle, Dimension, Preferences};
/// use openapp::{CancelHandle, CancelFlag};
///
/// fn _smoke() {
///     // Flex-alignment enums (Row::align / Row::justify args).
///     let _ = AlignItems::Center;
///     let _ = JustifyContent::SpaceBetween;
///     // Stack alignment arg (geo::Alignment).
///     let _ = Alignment::Center;
///     // Layout-widget constructors.
///     let _ = stack;
///     let _ = spacer_of;
///     fn _takes_stack(_: &Stack) {}
///     // Display Icon + its SVG source resource + parse error. `icon` is
///     // generic (`impl Into<PaintIcon>`) so it is coerced to a concrete fn
///     // pointer — a bare `let _ = icon;` cannot infer the type parameter
///     // (E0283).
///     let _: fn(PaintIcon) -> Icon = icon;
///     fn _takes_icon(_: &Icon) {}
///     fn _takes_src(_: &PaintIcon) {}
///     fn _takes_icon_err(_: &IconError) {}
///     let _ = IconPosition::Trailing;
///     // Style + preferences + async cancellation.
///     fn _takes_theme_spec(_: &ThemeSpec) {}
///     fn _takes_border(_: &Border) {}
///     let _ = BorderStyle::Solid;
///     // Sizing value type — bare numbers coerce to `Px`.
///     let _: Dimension = 300.0_f32.into();
///     fn _takes_prefs(_: &Preferences) {}
///     fn _takes_cancel(_: &CancelHandle, _: &CancelFlag) {}
/// }
/// ```
///
/// ```
/// // Prelude half — the same surface (plus the prelude's own additions) must
/// // also resolve via `use openapp::prelude::*;` alone.
/// use openapp::prelude::*;
///
/// fn _smoke() {
///     let _ = AlignItems::Center;
///     let _ = JustifyContent::SpaceBetween;
///     let _ = Alignment::Center;
///     let _ = stack;
///     let _ = spacer_of;
///     fn _takes_stack(_: &Stack) {}
///     // `icon` is generic; coerce to a concrete fn pointer (see the crate-root
///     // block above) — a bare `let _ = icon;` cannot infer the type parameter.
///     let _: fn(PaintIcon) -> Icon = icon;
///     fn _takes_icon(_: &Icon) {}
///     fn _takes_src(_: &PaintIcon) {}
///     fn _takes_icon_err(_: &IconError) {}
///     let _ = IconPosition::Trailing;
///     fn _takes_theme_spec(_: &ThemeSpec) {}
///     fn _takes_border(_: &Border) {}
///     let _ = BorderStyle::Solid;
///     let _: Dimension = 300.0_f32.into();
///     fn _takes_prefs(_: &Preferences) {}
///     fn _takes_cancel(_: &CancelHandle, _: &CancelFlag) {}
///     // root names the prelude also carries:
///     fn _takes_insets(_: &Insets) {}
///     let _: fn(SignalBinding<u8>) -> SegmentedControl<u8> = segmented_control::<u8>;
///     fn _takes_seg(_: &Segment<u8>) {}
///     fn _takes_segctl(_: &SegmentedControl<u8>) {}
///     fn _takes_popup_anchor(_: &PopupAnchor) {}
///     let _ = PopupDismissReason::Escape;
///     fn _takes_box_fut(_: LocalBoxFuture<'static, ()>) {}
/// }
/// ```
#[doc(hidden)]
mod _sa88_reachability_doctest_anchor {}

// ─── openapp-icons — the bundled in-house icon set (Crate 24) ────────────────
//
// The set was reachable only by its owning crate `openapp-icons` and its sibling
// consumer `openapp-widgets`; the umbrella never re-exported it, so umbrella-only
// app code (the `examples/` layering rule — examples must not reach into
// sub-crates) could not feed a built-in glyph to the widget builders that accept
// `openapp_paint::Icon` — `Button::icon`, `SegmentedControl::segment_with_icon` /
// `segment_icon_only`, `Toolbar::overflow_icon`. Found building
// `examples/feed-reader`, which wanted a refresh / rss / dot glyph in its toolbar
// + sidebar and had to design icon-free because the set was unreachable.
//
// MODULE FORM for the accessors — the `net` precedent (`pub mod net { … }`
// above). `openapp::icons::{shared_icon, owned_icon, svg_source, IconCategory}`
// keeps the generic accessor names off the root; the glyph enum is the root
// `openapp::OpenIcon` (card api-root-only: one path per item, and the prelude
// re-imports root names only):
//
//     button("Refresh").icon(OpenIcon::Refresh)
//
// The widget builders take `impl Into<openapp_paint::Icon>` and openapp-icons
// ships `impl From<OpenIcon> for openapp_paint::Icon`, so a bundled glyph feeds
// them directly — no `owned_icon(..)` wrapper at the call site. (`owned_icon`
// still yields that OWNED `openapp_paint::Icon` = `openapp::PaintIcon`, and
// `shared_icon` the shared `Rc<PaintIcon>` for the by-`Rc` render paths — both
// stay public.)
//
// A curated module, for symmetry with `net`: the openapp-icons crate root has
// exactly these five `pub` items (the glyph-table modules are private); a sixth
// root item joins this list by name instead of appearing on the umbrella unasked.
/// The bundled icon set (Crate 24): the [`IconCategory`](icons::IconCategory) of
/// each root [`OpenIcon`] glyph, and the paint-resource accessors
/// [`shared_icon`](icons::shared_icon) (shared `Rc<PaintIcon>`), [`owned_icon`](icons::owned_icon)
/// (owned `PaintIcon`) and [`svg_source`](icons::svg_source) (the SVG text).
pub mod icons {
    pub use openapp_icons::{owned_icon, shared_icon, svg_source, IconCategory};
}
/// The bundled icon-set glyph enum; feeds `icon(..)`, `Button::icon(..)` and the
/// accessors in [`icons`].
pub use openapp_icons::OpenIcon;

/// `openapp::icons` reachability doctest — the bundled icon set must resolve via
/// the umbrella alone, through the crate root and the prelude; fails fast
/// under `cargo test --doc` on any rename / removal that regresses either the
/// crate-root module re-export or the prelude glob.
///
/// ```
/// // (a) crate-root path — the `openapp::icons` namespace.
/// use openapp::icons::{owned_icon, shared_icon, svg_source, IconCategory};
/// use openapp::OpenIcon; // the glyph enum is a root name
/// use openapp::PaintIcon; // = openapp_paint::Icon, the resource the accessors yield
/// use std::rc::Rc;
///
/// // Coerce each accessor to a concrete fn pointer — proves reachability +
/// // signature WITHOUT running the SVG parser (or panicking on a placeholder)
/// // inside the doctest.
/// fn _uses(
///     _shared: fn(OpenIcon) -> Rc<PaintIcon>,
///     _owned: fn(OpenIcon) -> PaintIcon,
///     _src: fn(OpenIcon) -> &'static str,
/// ) {}
/// fn _smoke() {
///     _uses(shared_icon, owned_icon, svg_source);
///     let _ = OpenIcon::Refresh;
///     let _ = IconCategory::Navigation;
///     fn _takes_open_icon(_: OpenIcon) {}
/// }
/// ```
///
/// ```
/// // (b) prelude-glob path — `use openapp::prelude::*;` alone must bring the
/// // `icons` namespace into scope (a crate-root-only add would leave this RED).
/// use openapp::prelude::*;
/// use std::rc::Rc;
///
/// fn _uses(
///     _shared: fn(OpenIcon) -> Rc<PaintIcon>,
///     _owned: fn(OpenIcon) -> PaintIcon,
/// ) {}
/// fn _smoke() {
///     _uses(icons::shared_icon, icons::owned_icon);
///     let _ = icons::svg_source;
///     let _ = OpenIcon::Refresh;
///     let _ = icons::IconCategory::Navigation;
/// }
/// ```
#[doc(hidden)]
mod _icons_reachability_doctest_anchor {}

// ─── URL-open surface — launch a link in the OS default handler ──────────────
//
// The outbound URL surface (`UrlService::open` + `register_scheme` + the inbound
// `deep_links`) lived only in `openapp-platform-services`; none of the
// `UrlService` trait, the `PlatformUrlService` alias (macOS `MacosUrlService`,
// else `NoopUrlService`), the always-exported `NoopUrlService`, or the external
// `Url` type were reachable through the umbrella. Found building
// `examples/feed-reader`, which must open the selected article in the browser
// and — under the umbrella-only layering rule (P0.13 BINDING) — had no way to
// launch a link. Dual+prelude per Doctrine rule 9 (reachability is BOTH crates):
// the four symbols land at the crate root here AND in the `pub mod prelude`
// block below (re-forwarded through `crate::`). Pre-check: grep confirmed none
// of `UrlService` / `PlatformUrlService` / `NoopUrlService` / `Url` / `open_url`
// is already bound at this crate's root.
pub use openapp_platform_services::{NoopUrlService, PlatformUrlService, Url, UrlService};

// ─── Print surface — hand an already-rendered PDF to the system print dialog ──
//
// The print seam lives in `openapp-platform-services` (the tier that owns the
// status item / menu bar / file dialog); the umbrella brings it to an
// umbrella-only app, at the crate root and in the prelude. An app renders its
// own PDF and hands the bytes to `print_pdf`.
pub use openapp_platform_services::{
    NoopPrintService, PlatformPrintService, PrintFailure, PrintOutcome, PrintService,
};

// Volume-info service (card C4) — the mounted-volume enumeration + per-volume
// total/free/important-usage capacities + purgeable estimate. Reached through the
// umbrella so an umbrella-only app (e.g. `examples/disk-treemap`, which shows the
// scanned volume's Scanned / Purgeable / Free / Unaccounted footer) can resolve
// the scanned path's volume without naming `#[cfg]` branches. `VolumeInfo` is the
// snapshot value; `PlatformVolumeInfoService` is the macOS `NSFileManager` impl
// (else `NoopVolumeInfoService`); `volume_containing` is the shared longest-prefix
// resolver. Pre-check: grep confirmed none of these names is already bound at this
// crate's root.
pub use openapp_platform_services::{
    volume_containing, NoopVolumeInfoService, PlatformVolumeInfoService, VolumeInfo,
    VolumeInfoService,
};

// Filesystem service (trash / reveal / read_dir / watch) — the production
// surface was reachable only through the sub-crate, so an umbrella-only app
// (P0.13 discipline: examples name NOTHING but `openapp` in [dependencies])
// could not call `reveal_in_file_manager` at all — the exact gap that blocked
// disk-treemap's Cmd+R Reveal-in-Finder leg (wave-A card A3; the maker stopped
// on it rather than reaching past the umbrella, correctly). Mirrors the
// volume-info block directly above: the trait + the `#[cfg]`-resolved
// `PlatformFileSystemService` alias (macOS `NSWorkspace`/`NSFileManager`
// backend; `NoopFileSystemService` elsewhere). The __test-support
// `MockFileSystemService` spy stays sub-crate-gated (dev-deps may name
// sub-crates; the umbrella-only rule governs production [dependencies]).
// Pre-check: grep confirmed none of these three names is already bound at
// this crate's root (only a doc-comment mention of the service existed).
pub use openapp_platform_services::{
    FileSystemService, NoopFileSystemService, PlatformFileSystemService,
};

// MIME queries — the MIME type for a file extension or path, and the default
// application registered for a MIME type. `PlatformMimeService` is the same type
// on every host (native on macOS, Windows and Linux; `NoopMimeService` answers
// `None` where no backend exists, and `is_available` says which).
pub use openapp_platform_services::{MimeService, MimeType, NoopMimeService, PlatformMimeService};

// OS notifications — post, cancel, ask for permission, observe action clicks.
// The app posts through the service its `WidgetApp` installed
// (`WidgetApp::notifications`); the OS allows one notification delegate per
// process, so the host type is reached, not constructed twice.
pub use openapp_platform_services::{
    Notification, NotificationAction, NotificationActionEvent, NotificationIcon, NotificationId,
    NotificationParseError, NotificationService, NotificationSound, PermissionState,
    PlatformNotificationService,
};

// Power (sleep / wake): the host service the app's `WidgetApp` installed
// (`WidgetApp::power`), whose read-only state signal pauses animations.
pub use openapp_platform_services::PlatformPowerService;

/// Open a URL in the operating system's default handler — a browser for
/// `http` / `https`, or the registered app for a custom scheme.
///
/// The umbrella-only convenience over the [`UrlService`] surface: it parses
/// `url` into a [`Url`] and hands it to the [`PlatformUrlService`]. App code
/// that just wants to launch a link writes `openapp::open_url(article_url)?`
/// instead of constructing a service and parsing a `Url` by hand.
///
/// What each launch host does:
///
/// - **macOS** — `NSWorkspace` opens the URL.
/// - **Windows** — `ShellExecuteW` opens the URL.
/// - **Linux** — the desktop portal's `OpenURI` when a portal answers,
///   otherwise `xdg-open` (a sandboxed app without a portal gets
///   `Unsupported`). A `file:` URL goes to `xdg-open`, or from inside a
///   sandbox to the portal's `OpenFile`.
///
/// # No request surface
///
/// This makes **no in-process network request** — it hands the URL to the OS,
/// whose default handler performs any fetch out of process. In-process HTTP
/// stays on [`net`]; `open_url` adds nothing to that attack surface.
///
/// # Faithful `Result`
///
/// - `Err(`[`PlatformError::InvalidUrl`]`)` — `url` is not a well-formed URL.
/// - `Err(`[`PlatformError::Unsupported`]`)` — the host could not open it (no
///   handler, a sandbox without a portal, or a target with no URL backend).
///   This is **not** swallowed into `Ok`: an app that believes it opened a
///   browser when it did not would fail silently. A caller that means to
///   fire-and-forget says so with `let _ = open_url(..)`.
/// - `Ok(())` — the OS accepted the open request.
///
/// # No reactive-graph allocation
///
/// The service is constructed per call and holds no signal, so `open_url`
/// never touches the reactive graph.
///
/// # Thread affinity
///
/// Call on the main thread, like every UI action (a link launch is triggered by
/// a click).
pub fn open_url(url: &str) -> std::result::Result<(), PlatformError> {
    // Parse first: a malformed input (e.g. a junk feed URL) is a real,
    // caller-actionable error surfaced as `InvalidUrl`, not mapped onto
    // `Unsupported` ("the backend lacks this capability").
    let parsed = Url::parse(url).map_err(|e| PlatformError::InvalidUrl {
        input: url.to_owned(),
        message: e.to_string(),
    })?;
    // Construct-per-call is signal-free; `open` is a stateless OS hand-off. `UrlService` is in scope via
    // the crate-root re-export above, so `.open` resolves.
    PlatformUrlService::default().open(&parsed)
}

/// `open_url` reachability doctest — the URL-open surface must resolve via the
/// umbrella alone, through the crate root and through the prelude glob; a
/// rename or removal that drops either fails `cargo test --doc`.
///
/// ```
/// // (a) crate-root path — `openapp::open_url` + the service surface.
/// use openapp::{open_url, NoopUrlService, PlatformError, PlatformUrlService, Url, UrlService};
///
/// // Coerce the free fn to a concrete fn pointer — proves reachability +
/// // signature WITHOUT invoking it (a real call hands the URL to the OS default
/// // handler; the doctest must stay side-effect-free).
/// fn _uses(_f: fn(&str) -> Result<(), PlatformError>) {}
/// fn _smoke() {
///     _uses(open_url);
///     fn _takes_url_service<T: UrlService>(_: &T) {}
///     fn _takes_platform(_: &PlatformUrlService) {}
///     fn _takes_noop(_: &NoopUrlService) {}
///     fn _takes_url(_: &Url) {}
/// }
/// ```
///
/// ```
/// // (b) prelude-glob path — `use openapp::prelude::*;` alone must reach the
/// // free fn and every companion type.
/// use openapp::prelude::*;
///
/// fn _uses(_f: fn(&str) -> Result<(), PlatformError>) {}
/// fn _smoke() {
///     _uses(open_url);
///     fn _takes_url_service<T: UrlService>(_: &T) {}
///     fn _takes_platform(_: &PlatformUrlService) {}
///     fn _takes_noop(_: &NoopUrlService) {}
///     fn _takes_url(_: &Url) {}
/// }
/// ```
#[doc(hidden)]
mod _open_url_reachability_doctest_anchor {}

/// Print an already-rendered PDF through the operating system's print pipeline.
///
/// What each launch host does:
///
/// - **macOS** — the system print panel (`NSPrintOperation`), as a standalone
///   app-modal panel.
/// - **Linux** — the desktop print portal, or CUPS (`lp`) where no portal
///   answers outside a sandbox.
/// - **Windows** — the system print dialog, Windows PDF decoder and GDI spooler.
///   Pages are rasterized at up to 300 dpi and fitted to the printable area.
///
/// [`PlatformPrintService::is_available`] says whether the running host has a
/// print backend (`false` on hosts without one), so an app can hide or disable
/// its Print command instead of offering one that always fails.
///
/// The umbrella-only convenience over the [`PrintService`] surface: an app that
/// renders its own PDF hands the bytes here instead of constructing a service
/// by hand. `window` names the window the print dialog belongs to; `None`
/// requests a standalone dialog. Only the Linux print portal uses it (the
/// dialog is parented to that window); macOS and Windows present a standalone
/// modal panel for either value.
///
/// # Reactive completion — no callback
///
/// Returns a read-only [`ReadSignal<PrintOutcome>`](PrintOutcome) seeded
/// [`PrintOutcome::Pending`]; the terminal outcome
/// ([`Completed`](PrintOutcome::Completed) / [`Cancelled`](PrintOutcome::Cancelled)
/// / [`Failed`](PrintOutcome::Failed)) arrives via a later `Signal::set`, so a
/// subscribed `effect()` re-fires and reads it. App code reacts to the outcome
/// reactively (update a status band, re-enable a menu row) rather than passing a
/// completion callback.
///
/// # No silent success
///
/// A host without a print backend reports
/// `Failed(`[`PrintFailure::Unsupported`]`)`, never `Completed`; macOS, Linux
/// and Windows each have one. On Linux the same outcome arrives at run time
/// when nothing can take the job: inside a Flatpak or Snap sandbox without a
/// print portal, or outside one with neither a portal nor `lp`. A caller that
/// means to fire-and-forget ignores the returned signal explicitly.
///
/// # Thread affinity
///
/// Call on the main thread, like every UI action (a print is triggered by a
/// menu row or a keystroke). Off the main thread the macOS backend returns
/// `Failed(`[`PrintFailure::Backend`]`)` rather than risk AppKit UB.
pub fn print_pdf(
    pdf: &[u8],
    window: Option<WindowId>,
) -> openapp_signals::ReadSignal<PrintOutcome> {
    // Construct-per-call is cheap: `PlatformPrintService` is stateless on every
    // host and touches the reactive graph only via the one outcome signal this
    // returns.
    // `PrintService` is in scope through the crate-root re-export above.
    // `new()` (not `default()`) — both platform impls are unit structs, and a
    // `default()` on a unit struct trips `clippy::default_constructed_unit_structs`.
    PlatformPrintService::new().print_pdf(pdf, window)
}

/// `print_pdf` reachability doctest — the print surface must resolve via the
/// umbrella alone, through the crate root and through the prelude glob; a
/// rename or removal that drops either fails `cargo test --doc`.
///
/// ```
/// // (a) crate-root path — `openapp::print_pdf` + the service surface.
/// use openapp::{
///     print_pdf, NoopPrintService, PlatformPrintService, PrintFailure, PrintOutcome,
///     PrintService, ReadSignal, WindowId,
/// };
///
/// // Coerce the free fn to a concrete fn pointer — proves reachability +
/// // signature WITHOUT invoking it (a real call presents a dialog on macOS; the
/// // doctest must stay side-effect-free).
/// fn _uses(_f: fn(&[u8], Option<WindowId>) -> ReadSignal<PrintOutcome>) {}
/// fn _smoke() {
///     _uses(print_pdf);
///     fn _takes_print_service<T: PrintService>(_: &T) {}
///     fn _takes_platform(_: &PlatformPrintService) {}
///     fn _takes_noop(_: &NoopPrintService) {}
///     let _pending = PrintOutcome::Pending;
///     let _floor = PrintOutcome::Failed(PrintFailure::Unsupported);
/// }
/// ```
///
/// ```
/// // (b) prelude-glob path — `use openapp::prelude::*;` alone must reach the
/// // free fn and every companion type.
/// use openapp::prelude::*;
///
/// fn _uses(_f: fn(&[u8], Option<WindowId>) -> ReadSignal<PrintOutcome>) {}
/// fn _smoke() {
///     _uses(print_pdf);
///     fn _takes_print_service<T: PrintService>(_: &T) {}
///     fn _takes_platform(_: &PlatformPrintService) {}
///     fn _takes_noop(_: &NoopPrintService) {}
///     let _floor = PrintOutcome::Failed(PrintFailure::Unsupported);
/// }
/// ```
#[doc(hidden)]
mod _print_pdf_reachability_doctest_anchor {}

// ─── U5-10 — `DroppedFiles`, the OS file-drop payload (Finder / Explorer drag
// into the window). A widget or `Container::drop_target` declares
// `DropDecl<DroppedFiles>`; the runtime delivers file drops through the same
// enter / leave / commit path as in-app drags.
pub use openapp_widget::{
    DroppedFiles, MountCtx, MountedCapabilitiesHandle, RepaintHandle, WidgetArena,
};

// w5-14a — the declared scroll viewport's vocabulary
// (`MountCtx::scroll_viewport(&controller, ScrollAxes, EdgePolicy)`).
// `GeometryCtx` is the argument of the declaration's `viewport` / `extent`
// closures (w5-14b): a named helper fn must be able to state it (w5-14c sweep).
pub use openapp_widget::{EdgePolicy, ScrollAxes, ScrollViewport, ScrollbarKind};

// What the most recent build published, for handles a widget only hands out
// after it is built. Joined ALSO into `pub mod prelude` below.
pub use openapp_widget::RebuildSlot;

// App build identities. Mount bodies through WidgetApp::build.
pub use openapp_widget::build_arena::{current_build_arena, with_build_arena_scope, Child};

pub use openapp_grid::{CellObservation, ReactiveCells, ReactiveSheetError, ReactiveSheetModel};

// The cell-write contract `ReactiveSheetModel` and `SparseGridModel` implement:
// one transaction bracket plus `set_cell` / `set_input`.
pub use openapp_grid::engine::CellWriter;
pub use openapp_widget::Appearance;
// Grid navigation uses the canonical root CellAddr.

mod widget_app;
pub use widget_app::{app_locale_service, install_default_factories, Catalogs, WidgetApp};

/// Workspace-only plumbing for the umbrella's own test targets — OUTSIDE
/// semver, absent from every release build.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub mod __private {
    pub use crate::widget_app::{
        build_secondary_launch_bridge, claim_single_instance, InstanceClaim, OpenDocsDrain,
    };
}

// ─── Concrete widget library (P1.8 / P1.9 / P1.10 / P2.7 / P2.8 / P2.9 /
// P2.10 / SA24) ────────────────────────────────────────────────────────────
//
// SA24 fold: Phase 2 widget surface — `text_field` / `find_bar` /
// `ContextMenu` family + `ScrollController` — was already `pub` on
// `openapp-widgets` but absent from this umbrella block. The
// text-playground example maker hit the umbrella-discipline stop
// condition; SA24 lands the missing re-exports without any sub-crate
// visibility change.
// Phase 4.6 (P4.6.1, D8/AP#11) — `ToggleButton` + `toggle_button` reach
// the umbrella so the single-import surface (`use openapp::*;`) resolves
// the new latching-button widget. Added alongside the existing
// `Button` / `ButtonVariant` / `button` controls surface.
// Phase 4.6 (P4.6.2, D8/D10/AP#11) — `Checkbox` + the built `checkbox`
// free fn join the umbrella here, alongside the existing controls
// surface, so `openapp::{Checkbox, checkbox}` resolves for the
// single-import production caller (the `widget-showcase` Controls
// category). Neither name collides with any prior umbrella re-export
// (the silent-rebase umbrella-re-export regression doctrine applies).
// Phase 4.6 (P4.6.3, D8/D10/AP#11) — `RadioGroup` + the built
// `radio_group` free fn + the shared `Orientation` enum (D6, consumed by
// RadioGroup's `.orientation`) join the umbrella alongside the existing
// controls surface, so `openapp::{RadioGroup, radio_group, Orientation}`
// resolves for the single-import production caller (the `widget-showcase`
// Controls category). None collide with any prior umbrella re-export.
// Phase 4.6 (P4.6.4, D8/D10/AP#11) — `Switch` + the built `switch` free fn
// join the umbrella here, alongside the existing controls surface, so
// `openapp::{Switch, switch}` resolves for the single-import production
// caller (the `widget-showcase` Controls category). Neither name collides
// with any prior umbrella re-export (the silent-rebase umbrella-re-export
// regression doctrine applies).
// Phase 4.6 (P4.6.5, D8/AP#11) — `Slider` joins the umbrella here, alongside
// the existing controls surface, so `openapp::Slider` resolves for the
// single-import production caller (the `widget-showcase` Controls category).
// It consumes the shared `Orientation` (D6, already re-exported above). The
// name collides with no prior umbrella re-export. (No `slider` free fn —
// OPTIONAL/ungated per D10 for Slider, not shipped.)
// Phase 4.6 (P4.6.6, D8/AP#11) — `ProgressBar` + `ProgressSpinner` join the
// umbrella here, alongside the existing controls surface, so
// `openapp::{ProgressBar, ProgressSpinner}` resolves for the single-import
// production caller (the `widget-showcase` Progress category). Both
// progress primitives co-ship (D7); they consume the P3.5 `Animated<T>` tick
// driver (`Animated` / `Easing` / `animated` already re-exported below at the
// P3.5 block). Neither name collides with any prior umbrella re-export (the
// silent-rebase umbrella-re-export regression doctrine applies). No
// (SUPERSEDED by A3-13 / owner ruling #7: the `progress_bar()` free fn IS
// shipped and is re-exported from the umbrella below; `progress_spinner()`
// ships too but stays umbrella-unexported until it has a caller.)
// p6-05a (Phase 6): the `RichTextField` single-line styled-text editor +
// `rich_text_field` free constructor + builder + handle join the prelude
// beside `text_field` / `TextField`. p6-05b ADDS `rich_text_area` /
// `RichTextArea` / `RichTextAreaBuilder` / `RichTextAreaHandle` (the multi-line
// styled editor) to this same block. (Phase 8 / IE3 S4: the never-consumed
// `NoBlockRenderer` / `BlockRenderer` / `NoBlock` inline-block seam was RETIRED
// — superseded by the model-carried inline-object path, S1-S4 `DocObjectRenderer`.)
// Phase 6.3 (p63-08, dual+prelude re-export) — `RangeSlider` (the two-handle
// min/max range selector) + its `range_slider()` free fn join the umbrella here
// (the top-level tier), beside the single-value `Slider`, so
// `openapp::{RangeSlider, range_slider}` resolves for the single-import
// production caller. They are ALSO re-exported from the `pub mod prelude` block
// below (the dual+prelude discipline — the RadioGroup precedent). Both NEW
// symbols — neither collides with a prior umbrella re-export.
// Phase 6.3 (p63-12, dual+prelude re-export) — `Dial` (the rotary value control
// = a `Slider` in polar coordinates) + its `dial()` free fn join the umbrella
// here (the top-level tier), beside the single-value `Slider`, so
// `openapp::{Dial, dial}` resolves for the single-import production caller. They
// are ALSO re-exported from the `pub mod prelude` block below (the dual+prelude
// discipline). Both NEW symbols — neither collides (`Dialog`/`dialog` carry the
// `Dial`/`dial` substring only, never as a whole token).
// Phase 6.3 (p63-13, dual+prelude re-export) — `LcdDisplay` (the seven-segment
// numeric readout) + its `lcd_display()` free fn join the umbrella here (the
// top-level tier), so `openapp::{LcdDisplay, lcd_display}` resolves for the
// single-import production caller. They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline). Both NEW symbols —
// neither collides with a prior umbrella re-export.
// Phase 6.3 (p63-02, dual+prelude re-export) — `CalendarView` (the self-painting
// month-grid day-selection control) + its `calendar_view()` free fn + the bound
// `CalendarDate` value type join the umbrella here (the top-level tier), so
// `openapp::{CalendarView, calendar_view, CalendarDate}` resolves for the
// single-import production caller. They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent). All NEW symbols — none collide with a prior umbrella re-export.
// Phase 6.3 (p63-07, dual+prelude re-export) — `ColorPicker` (the HSV color
// picker over a caller-owned `Signal<Color>`) + its `color_picker()` free fn
// join the umbrella here (the top-level tier), so
// `openapp::{ColorPicker, color_picker}` resolves for the single-import
// production caller. They are ALSO re-exported from the `pub mod prelude` block
// below (the dual+prelude discipline). Both NEW symbols — neither collides with
// a prior umbrella re-export.
pub use openapp_widgets::{
    action_button, action_toggle, avatar, bundled_widget_catalog_translator, button, checkbox,
    color_picker, color_well, column, container, dial, divider, divider_horizontal,
    divider_vertical, find_bar, find_bar_surface, grid, install_bundled_widget_catalog,
    install_bundled_widget_catalog_if_absent, labeled, lcd_display, radio_group, range_slider,
    rich_text_area, rich_text_area_bound, rich_text_area_shared, rich_text_field,
    rich_text_field_bound, rich_text_field_shared, row, scroll_area, sidebar, spacer, switch,
    system_clipboard_has_text, text, text_area, text_area_bound, text_area_shared, text_field,
    text_field_bound, text_field_shared, text_run, text_spans, toggle_button, Avatar, AvatarShape,
    AvatarStatus, Button, ButtonVariant, Checkbox, ClickEvent, ColorPicker, ColorWell, Column,
    Container, ContextMenuWrapper, Dial, Divider, FindBar, FindBarBuilder, FindBarController,
    FindOptions, Grid, HoverReporter, ImageFit, ImageWidget, KeyClaim, KeyEvent, LcdDisplay,
    Orientation, PlainTextEditorHandle, ProgressBar, ProgressSpinner, RadioGroup, RangeHandle,
    RangeSlider, RefreshTarget, RichTextArea, RichTextAreaBuilder, RichTextAreaHandle,
    RichTextField, RichTextFieldBuilder, RichTextFieldHandle, Row, ScrollArea, ScrollController,
    ScrollbarMode, Sidebar, SidebarPosition, SizeReporter, Slider, Spacer, SubmitTarget, Switch,
    Text, TextAlign, TextArea, TextAreaBuilder, TextAreaHandle, TextField, TextFieldBuilder,
    TextFieldHandle, TextRun, ToggleButton, TruncationMode, VerticalAlign, WhileBusy,
    WidgetContextMenu, BUNDLED_WIDGET_CATALOGS,
};

// Launch lane C — a link's target (`Text` link runs, `Button::link_target`).
pub use openapp_widgets::LinkTarget;

// Card `w7-11` — each value is spelled ONE way: a Checkbox's tri-state is one
// `TriState` (bound through `CheckValue`), a ProgressBar's value one `Progress`
// (bound through `ProgressValue`).
pub use openapp_widgets::{CheckValue, Progress, ProgressValue, TriState};

// Reactive computed-text shorthand: `text_fn(closure)`. The companion
// `text!` format macro needs no line of its own — the `text` entry in
// the list above re-exports EVERY namespace of the name, macro included.
pub use openapp_widgets::text_fn;

// ─── Audit 2026-09 A3-12 — widgets-root symbols that had no umbrella route ───
// Reachability parity for real widgets-root exports an umbrella-only app must
// name: the
// per-locale bundled widget catalogs (`BUNDLED_WIDGET_CATALOGS` +
// `install_bundled_widget_catalog_if_absent` already ride the blocks above).
pub use openapp_widgets::{calendar_view, CalendarDate, CalendarView};

pub use openapp_widgets::{
    WIDGET_CATALOG_AR, WIDGET_CATALOG_DE, WIDGET_CATALOG_EN_US, WIDGET_CATALOG_ES,
    WIDGET_CATALOG_FR, WIDGET_CATALOG_IT, WIDGET_CATALOG_JA,
};

// CodeArea SCAFFOLD — the code-editor tier of the two-tier text-surface
// architecture (per-LINE layout + virtualization; see
// `openapp_widgets::code_area` module docs). The range-decoration vocabulary
// (`Decoration` et al) + line-layout engine pieces ride along from
// `openapp-text` so an editor app stays umbrella-only.
pub use openapp_text::{Decoration, DecorationKind, HighlightSpan, LineIndex, UnderlineStyle};
// How much shaped state document paragraphs keep before releasing it.
pub use openapp_text::{set_shaped_paragraph_budget, shaped_paragraph_usage, ShapedParagraphUsage};

// Styled-shaping seam: apps implement `ShapedRunStyle` on their own run
// vocabulary (syntax tokens, word-processor run styles) and shape it via
// `layout_styled`; `ResolvedRunStyle` is the per-run override set.
pub use openapp_text::{ResolvedRunStyle, ShapedRunStyle};

pub use openapp_widgets::{code_area, code_area_shared, CodeArea, CodeAreaHandle};

// RichDocArea SCAFFOLD — the document tier of the text-surface family
// (per-BLOCK layout over styled paragraphs; see
// `openapp_widgets::rich_doc_area` module docs). The block model +
// styled-run vocabulary ride along so a document app stays umbrella-only.
//
// The doc-layout GEOMETRY surface rides along for the same reason:
// `DocLayoutIndex`'s query API is unusable without it. `entries()` returns a
// `&[BlockLayout]`, and each row's `kind` is a `BlockLayoutKind` an
// umbrella-only consumer must be able to `match` (its four arms — Paragraph /
// Rule / Embed / Table — are the whole point of walking the index to paint or
// hit-test). The table arm carries `TableRowLayout` / `TableCellLayout`. The
// structural-height constants (`EMBED_FALLBACK_HEIGHT` for a no-renderer embed
// row, `RULE_BLOCK_HEIGHT` for a rule, the K4 table metrics `TABLE_CELL_PADDING`
// / `TABLE_BORDER` / `TABLE_ROW_MIN_HEIGHT`, `LIST_INDENT` for list-item text
// indent) + the inline-object AX label `INLINE_OBJECT_AX_LABEL` let a consumer
// reason about that geometry
// against named constants instead of magic numbers. Without these an
// umbrella-only app can CALL `relayout`/`entries()` but can neither name the
// slice's element type nor match `entry.kind`.
pub use openapp_text::{
    BlockId, BlockLayout, BlockLayoutKind, BytePos, DocBlock, DocBreak, DocBreakKind, DocCaret,
    DocCellBorder, DocCellBorders, DocCellInsets, DocCellProps, DocCellSide, DocCellStyleField,
    DocCellStyleFields, DocCellVerticalAlign, DocClipSlice, DocEmbed, DocEmbedEvent,
    DocEmbedRenderer, DocLayoutIndex, DocListCounterPolicy, DocListDefinition, DocListLevel,
    DocObjectRenderer, DocOutline, DocOutlineEntry, DocParagraph, DocRule, DocSectionBlankRegions,
    DocSectionBreak, DocSectionCounterStart, DocSectionError, DocSectionFirstRegionPage,
    DocSectionId, DocSectionNumbering, DocSectionProperties, DocSectionRegionChoice,
    DocSectionSource, DocSectionStoryBinding, DocSectionStoryPlan, DocSectionStorySource,
    DocTableBorderDefaults, DocTableBorderSegment, DocTableBoundary, DocTableEdgeBorders,
    EmbedRendererRegistry, FirstLineSlot, FormatState, HeadingLevel, ListInstanceId,
    ListMarkerAlignment, ListMarkerGeometry, ListStyle, NumberStyle, ObjectId, ObjectMeasureCtx,
    ObjectPaintCtx, PageColumn, PageColumns, PageSetup, ParagraphBoundary, ParagraphIndents,
    ParagraphPagination, ParagraphProps, ParagraphSpacing, ParagraphTabEdit, ParagraphTabs,
    PreparedParagraphTransition, RichDocModel, RichStyle, RunEdit, RunFormat, TabAlignment,
    TabLeader, TabStop, TableCellLayout, TableRowLayout, TypedDocEmbedRenderer, MAX_LIST_LEVEL,
};

// Pagination P2 — the page/column carving ENGINE rides the umbrella so a
// document app (the CoWriter port, a page-preview sidebar, an AI outline)
// paginates umbrella-only. `DocPageLayout::paginate` turns the `DocLayoutIndex`
// geometry above into `PageAssignment`s of `BlockSlice`s (the output contract
// the consumer walks: `first_block`/`last_block`/`contains_block`/
// `y_offset_for_block`, and the `BlockSlice { source_start:0, block, first_line, line_count,
// height, column }` fields for a split paragraph). Without these the consumer
// can build + relayout a document through the umbrella but cannot carve it into
// pages.
pub use openapp_text::{
    BlockSlice, DocNoteFragment, DocNoteLabel, DocNoteLayoutError, DocNoteLineWindow,
    DocPageLayout, DocPreparationToken, PageAssignment, PageRegionLayoutError,
    PreparedCellBorderSegment, PreparedCellSpan, TextTransfer,
};

pub use openapp_text::doc_layout::EmbedProviderBindings;
pub use openapp_text::doc_page_layout::{
    CurrentCellDestination, CurrentCellPiece, CurrentCellTerminal, CurrentCellWindows,
    TableCellBand, TableCellPiece, TableParagraphPiece, TableRowPiece,
};
pub use openapp_text::{
    DocFieldLabels, DocFieldOccurrence, DocFieldUnresolvedReason, DocFieldValue,
    DocPreeditFieldObjects, DocPreparationError, DocPrintedPage, DocRelativePageValue,
    FieldPreparationError, PreparedDocDestination, PreparedDocField, PreparedDocFieldInputs,
    PreparedDocFields,
};

// Native document points and shared page-region source vocabulary.
pub use openapp_text::{
    AnchorError, AnchorGravity, AnchorId, AnchorState, BookmarkError, DocEndnotePlacement,
    DocNoteError, DocNoteId, DocNoteKind, DocNoteLayout, DocNoteNumbering, DocNotePolicy,
    DocNoteRestart, DocNoteSource, DocPageCounter, DocPageNumberRestart, DocPageNumbering,
    DocReferenceProvenance, DocRegion, DocRegionSource, DocRootStoryBinding, DocRootStoryChoice,
    DocRootStoryPlan, DocStoredAnchor, DocStoredReference, DocStoredReferenceTarget,
    DocStoredSection, DocStoryOccurrence, DocStoryPlanError, DocStoryRetirement, DocTargetGraph,
    DocTargetGraphError, DocTargetMapping, PageBodyBoundary, PageRegionActivation,
    PageRegionBinding, PageRegionOverride, PageRegionRole, PageRegionSettings, PageRegionVariant,
    ReferenceError, RegionError, RegionId, RegionOccurrenceHint, RegionParagraphContent,
};

// DocTable word-processor-parity (K1-K4) — the doc-table VOCABULARY, so a
// document app (the CoWriter port) assembles a table tier umbrella-only. The
// MODEL types the editor + DOCX importer construct: `DocTable` (the block),
// `StyledParagraphCell` + `CellParagraph` (a cell is a multi-paragraph
// mini-document, K1), `CellCaret` (a `(row, col, BytePos)` cell address). The
// K3 column-width SSOT constants (`TABLE_COL_MIN_WIDTH` /
// `TABLE_COL_DEFAULT_WIDTH`) a border-drag resize clamps to, plus the K4
// vertical metrics `TABLE_CELL_PADDING` / `TABLE_BORDER` /
// `TABLE_ROW_MIN_HEIGHT`. And the laid-out geometry the consumer's
// border-drag hit-testing reads out of one layout pass: `BlockLayout` +
// `BlockLayoutKind` (a laid-out block; `Table` carries the rows),
// `TableRowLayout` / `TableCellLayout` / `TableCellParaLayout` (the per-row /
// per-cell / per-cell-paragraph slots) — `BlockLayout`/`BlockLayoutKind`/
// `TableRowLayout`/`TableCellLayout` already ride the doc-layout geometry block
// ABOVE, so only `TableCellParaLayout` joins here.
pub use openapp_text::{
    CellCaret,
    CellParagraph,
    ColId,
    DocAddress,
    DocEmbedPlacement,
    DocEmbedSizing,
    DocLinkTarget,
    DocParagraphEdit,
    DocSelection,
    DocTable,
    DocTableDefaults,
    DocTableGeometry,
    DocTableSpacing,
    DocTextEdit,
    DocTextMove,
    // U5-20 — a table's sizing mode and the document's new-table defaults.
    OverflowWrap,
    PageColumnRule,
    ResolvedDocAddress,
    RowId,
    StyledParagraphCell,
    TableCellParaLayout,
    TableSizing,
};

// Styled-string MODEL tier — the run-granular read/write surface a document
// app names when it builds a `Document <-> RichDocModel` converter. The
// RichDocArea block above re-exports the block model (`RichDocModel`,
// `DocParagraph`, `RichStyle`, `DocCaret`, `BytePos`, …) and the doc-table
// block the cell vocabulary (`DocTable` / `StyledParagraphCell` /
// `CellCaret`); this block completes the STYLED-BUFFER seam both wrap:
//
// - `StyledTextModel` (+ its `BoundaryInsertionStyle` mode and the
//   `DynStyledTextModel` object-safe escape hatch) is the §9.10 trait carrying
//   `runs_in` (O(runs) styled read-back) and `replace_styled` (styled write) —
//   umbrella-only, a consumer had NO trait to name either, so the widget's own
//   cell-edit middle link (`grid().cell -> cell.text.replace_styled ->
//   grid().set_cell`) was unreachable outside `openapp-widgets`;
// - `StyledString` is the buffer those methods run on (a `DocParagraph::text()`
//   and a `StyledParagraphCell::text` both ARE one);
// - `SpanValue<T>` is the nameable `Empty`/`Uniform`/`Mixed` return of every
//   `RichDocModel::span_run_*` reader (e.g. `span_run_color`), so a caller can
//   match its arms and store the result.
//
// All five are NEW umbrella symbols — none collide with an existing crate-root
// name. `ObjectId` / `OBJECT_REPLACEMENT` (the sibling `styled_string.rs`
// exports) already ride the RichDocArea block above.
pub use openapp_text::{
    BoundaryInsertionStyle, DynStyledTextModel, SpanValue, StyledSource, StyledSourceError,
    StyledString, StyledTextModel,
};

// Pagination P1 follow-on (CoWriter G27) — the doc-tier UNDO HISTORY.
// `DocHistory` + `SnapshotSource` complete the snapshot protocol every
// `RichDocModel` mutating-op rustdoc prescribes ("record a
// `SnapshotSource::Structural` `DocHistory` snapshot BEFORE calling"): the
// model half (`RichDocModel` / `PageSetup` / `DocCaret`) already rides the
// doc-layout block above, so an umbrella-only consumer could CALL the ops
// but not NAME the history type the docs told it to record — it worked
// around with `model.clone()` + `restore()`. Root-only like the rest of the
// doc tier (no prelude). Both NEW symbols — grep confirmed neither exists
// at the umbrella root.
/// Doc-tier undo/redo — re-exported so the snapshot protocol is
/// assemblable umbrella-only:
///
/// ```
/// use openapp::{DocCaret, DocHistory, PageSetup, RichDocModel, SnapshotSource};
///
/// let mut m = RichDocModel::new();
/// let at = DocCaret::start();
/// let mut h = DocHistory::new();
///
/// // The protocol the model's `set_*` rustdocs prescribe: snapshot the
/// // CURRENT (pre-edit) state BEFORE the mutation…
/// h.snapshot(&m, at, SnapshotSource::Structural);
/// assert!(m.set_page_setup(PageSetup::default().with_page_width(842.0).with_page_height(595.0)));
///
/// // …and undo restores the pre-edit geometry.
/// h.undo(&mut m, at);
/// assert_eq!(m.page_setup(), PageSetup::default());
/// ```
pub use openapp_text::{
    DocEditState, DocGridSelection, DocHistory, DocHistoryCheckpoint, DocHistorySnapshot,
    DocTransactionError, DocTransactionOutcome, SnapshotSource,
};

pub use openapp_text::{
    AuthoredLanguages, CharacterStyleBinding, CharacterStyleId, DocAmbientDefaults,
    DocCharacterFamilyRelations, DocCharacterStyle, DocCharacterStyleRef,
    DocCharacterStyleRelations, DocDefaultsOrigin, DocParagraphBatch, DocParagraphDefaults,
    DocParagraphDefaultsBinding, DocParagraphFamilyRelations, DocParagraphStyle,
    DocParagraphStyleRef, DocParagraphStyleRelations, DocParagraphTabChange, DocStyleCombination,
    DocStyleError, DocStyleFamilyPlan, DocStyleFamilyResult, DocTableStyle, DocTableStyleLook,
    DocTableStyleRegion, DocTableStyleRule, DocTableStyleText, KerningPolicy, ParagraphFormatting,
    ParagraphStyleBinding, ParagraphStyleField, ParagraphStyleFields, ParagraphStyleId,
    RunLanguageRole, RunStyleField, RunStyleFields, SpellingLanguageSpan, SpellingText,
    TableStyleBinding, TableStyleId,
};
pub use openapp_text::{
    DocBlockInsert, DocBlockInsertError, DocBlockPlacement, DocBoundarySide, DocCharacterScope,
    DocFieldInteraction, DocFieldKind, DocFieldNumberFormat, DocFormat, DocFormatError,
    DocFormatScope, DocFormatValue, DocObjectError, DocPageReferenceDisplay,
    DocPageReferenceOptions, DocParagraphTextError, DocPaste, DocRunFormat,
    DocStoredParagraphBreaks, FieldInsertError, PreparedDocClip,
};
pub use openapp_text::{
    DocCommittedView, DocPreview, DocPreviewError, DocReview, DocReviewAppend, DocReviewDecision,
    DocReviewId, DocReviewStatus,
};

// Phase 7.7 GR5 — the doc-table a11y node shapes RichDocArea publishes for its
// Table blocks are the a11y-owned `AxGrid` / `AxGridRow` (re-exported below).
pub use openapp_widgets::{
    rich_doc_area, rich_doc_area_shared, CaretFormat, DocBlockMove, DocFindMatch, DocFindMode,
    DocInputRead, DocInputReadStatus, DocInputSnapshot, DocLineTarget, DocLineTargetError,
    DocPageViewTarget, DocPrintedPageMap, DocViewTarget, PdfFontPolicy, RichDocArea,
    RichDocAreaHandle, RichDocPageContent, RichDocPdfError, RichDocPdfSnapshot, RichDocPdfStyle,
    RichDocPreview,
};

// Spell-check (ARCH §9.12) — the seam a document app programs against:
// `SpellCheckProvider` (bring your own dictionary), `WordVerdict`,
// `SpellCheckStore` (override where "Add to Dictionary" / "Ignore" persist),
// and the inert `NoOpSpellChecker`. The squiggle spans the editors compute
// from a provider's verdicts are the editors' own state, not API.
// FEATURE-FREE: these names compile with `spellcheck` OFF, so app code that
// merely NAMES the trait does not fork on the feature.
pub use openapp_text::{NoOpSpellChecker, SpellCheckProvider, SpellCheckStore, WordVerdict};

// The system spelling provider — the whole reason a document app needs no
// shipped dictionary — as ONE door on every host (hunt U6-13, card
// api-host-neutral): `SystemSpellCheckerProvider::shared()` is `Some` where the
// host has a checker (`NSSpellChecker`, Hunspell, `ISpellChecker`) and the
// `spellcheck` feature is on, `None` otherwise (`is_available()` says which);
// its `learn_word` / `ignore_word` / `ignore_word_with_tag` are the dictionary
// writes, `SpellDictionaryError` their typed failure, `doc_tag()` the
// per-document scope (`Some` on macOS). A `rich_doc_area` installs the shared
// checker by default; the export is here for apps that want to name it
// explicitly (a per-document provider).
pub use openapp_text::{SpellDictionaryError, SystemSpellCheckerProvider};

// P3 paged presentation — the paged-view consumer surface: `PresentationSettings`
// (the widget-side presentation-settings home, incl. `show_page_numbers` per the
// G27 ruling), `PageChromeCtx` (the per-page rect context every decoration/
// chrome paint hook receives), and the per-block overlay seam (`BlockOverlayCtx`
// for the overlay paint hook, `BlockFragmentRect` as the `block_rects` fragment
// answer — one rect per page a block spans). Without these an umbrella-only
// document app can flip `.paged(true)` but can neither name the hook contexts
// nor read a block's paged rects.
pub use openapp_widgets::{
    BlockFragmentRect, BlockOverlayCtx, DocLinkEditTarget, PageChromeCtx, PreparedTableBorder,
    PreparedTableCell, PreparedTableFragment, PresentationSettings,
};

// hairline-parts — the retired `DocPaletteStyle` bag is gone: the selected-block
// outline is the `RichDocArea::block_outline_style(HairlineStyle)` PART, whose
// kind is re-exported with the other two PART kinds above.
// E2 — the RichDocArea context-menu + hover seams' app-facing vocabulary:
// `DocMenuTarget` (what was right-clicked — the `MenuTarget::Document` arm of
// the one context-menu door's request, w5-192), `DocHoverTarget` + `DocHoverReporter`
// (the `with_hover_reporter` classification), the `DocTableEdge` /
// `DocBlockEdge` affordance-proximity discriminants, and `DocBlockKind` (the
// payload-free `DocBlock` discriminant both payloads speak). Without these an
// umbrella-only document app can neither name the policy's argument type nor
// read the hover classification. G41 / w7-21: the chrome seam's
// `DocChromeLayer` trait + `ChromeZ` + the `DocDragRequest` a layer's `begin`
// receives ride along — without them an umbrella-only app cannot install
// `RichDocArea::chrome_layer` (w7-21b retired the `DocDragPolicy` door they
// replace).
// w5-177: `EmbedCorner` — the corner a built-in embed resize handle sits on,
// the type of `DocHoverTarget::resize_corner`, shared through `DocDragRequest::target`.
// w5-178: `DocTableInsert` — the table insert "+" a hover / press sits on
// (`DocHoverTarget::table_insert`, shared through `DocDragRequest::target`).
pub use openapp_widgets::{
    ChromeAnchor, ChromeZ, DocBlockEdge, DocBlockKind, DocChromeLayer, DocDragRequest,
    DocHoverReporter, DocHoverTarget, DocMenuTarget, DocTableEdge, DocTableInsert, EmbedCorner,
};

// Phase 7.7 (GR3/GR6) — the grid-substrate WIDGET tier reaches the umbrella
// crate root so a spreadsheet/table app assembles it umbrella-only. `SheetView`
// (the Excel-class virtualized typed-value surface) + its `sheet_view(model)`
// free constructor (mirrors `table_view`), whose `widget_cells` mounts the
// widget-hosting cells. All NEW symbols — none collide with the layout `grid`/`Grid` (which
// carry no `Sheet`/`Host`/`Cell` token). The GR1 grid-model vocabulary those
// constructors name rides the `openapp_model` re-export block below
// (`SparseGridModel`, `CellContent`, `CellAddr`, …). The in-cell editor
// (`GridCellEditor`) is a crate-internal implementation detail of `SheetView`,
// not a standalone umbrella symbol.
pub use openapp_widgets::{
    CellPasteRefused, PasteDecision, PasteOutcome, PastePolicy, RejectedCell,
};

pub use openapp_widgets::{
    sheet_view, CellRef, SheetCellAction, SheetCellActions, SheetCellAlignment, SheetCellBar,
    SheetCellPresentation, SheetCellVerticalAlignment, SheetContext, SheetContextTarget,
    SheetDirection, SheetEditSession, SheetInteractionPolicy, SheetJump, SheetModel,
    SheetMoveCommand, SheetMoveMode, SheetStep, SheetTextFit, SheetView,
};
pub use openapp_widgets::{
    SheetCellBorder, SheetCellBorderPattern, SheetCellBorderSide, SheetCellBorders,
    SheetCellDiagonal, SheetCellDiagonals,
};

// phase7.4 (C7) + signal-lifetime C-3 — the URL-image loader's app-observable
// consumer surface reaches the umbrella crate root so an app (e.g.
// `examples/image-gallery`) can render its own per-image loading UI from the
// loader state WITHOUT reaching past the umbrella into `openapp-widgets`.
// `url_image_state(&ImageSource)` returns the current `UrlImageState` by value
// (kicking exactly one fetch the first time a key is requested; no bare `Signal`
// escapes, so a stashed handle can never outlive an eviction). `UrlImageState`
// is the `Loading`/`Ready(Image)`/`Failed(String)` state a widget's fallback and
// a caption both read. `url_image_evict` / `url_image_clear` are the explicit
// app-level eviction APIs (rotated avatar, logout). The re-exported `ImageSource`
// (from `openapp-paint`, above) completes the surface.
pub use openapp_widgets::{
    url_image_clear, url_image_evict, url_image_invalidate, url_image_state, UrlImageState,
};

// STICKY-ON-SCROLL (v1, dual+prelude re-export) — the `Sticky` consumer surface
// reaches the umbrella crate root (so `openapp::sticky` / `openapp::Sticky`
// resolve for the single-import production caller, e.g. `examples/scroll-demo`):
// `sticky(child)` free fn + `Sticky` wrapper + the `StickyEdge` edge enum
// (`#[non_exhaustive]`, Top-only in v1). ALSO re-exported from the `pub mod
// prelude` block below (the dual+prelude discipline). All NEW symbols — none
// collide with a prior umbrella re-export.
pub use openapp_widgets::{sticky, Sticky, StickyEdge};

// GAPS G95 (dual+prelude re-export) — the menu-bar tracking-session enrolment
// scope reaches the umbrella crate root (so `openapp::menu_bar_group` /
// `openapp::MenuBarGroup` resolve for the single-import production caller): the
// `menu_bar_group(band)` free fn + the `MenuBarGroup` wrapper. ALSO re-exported
// from the `pub mod prelude` block below. NEW symbols — none collide.
pub use openapp_widgets::{menu_bar_group, MenuBarGroup};

// Phase 6.4 (p64-01, dual+prelude re-export) — the DockArea core public surface
// reaches the umbrella crate root (so `openapp::DockArea` resolves for the
// single-import production caller): `DockArea` (host) + `DockPanel` (leaf) + the
// `DockLayout` split-tree + `DockNode` + the `DockAxis` vocabulary
// + the `dock_area`/`dock_panel` free fns. They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent). All NEW symbols — none collide with a prior umbrella re-export
// (`Dialog`/`dialog` carry no `Dock` token). p64-04 adds the persist delta
// `LayoutSnapshot` (the serializable `DockLayout::to_snapshot()`/`restore()`
// round-trip value); `Tabbed`/`Float` are p64-02/03.
pub use openapp_widgets::{
    dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode, DockPanel, DockPanelId,
    DockRepairReport, LayoutSnapshot, LayoutSnapshotError,
};

// Phase 6.4 (p64-05, dual+prelude re-export) — the `ColumnView` Miller-column
// (Finder-style) hierarchy navigator + its `column_view()` free fn reach the
// umbrella crate root (so `openapp::ColumnView` resolves for the single-import
// production caller). ALSO re-exported from the `pub mod prelude` block below
// (the dual+prelude discipline — the RadioGroup precedent). NEW symbols — none
// clash with a prior umbrella re-export (the vertical-flex `Column`/`column`
// carry no `ColumnView` token).
pub use openapp_widgets::{column_view, ColumnView};

// Phase 6.4 (p64-08, dual+prelude re-export) — the `Wizard` multi-step flow
// container + its `WizardPage` step value + the `wizard(current_step)` free
// constructor reach the umbrella crate root (so `openapp::Wizard` resolves for
// the single-import production caller). They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent). All NEW symbols — none clash with a prior umbrella re-export (no
// shipped widget carries a `Wizard`/`WizardPage`/`wizard` token).
pub use openapp_widgets::{wizard, Wizard, WizardPage};

// Phase 6.4 (p64-12, triple re-export) — the `InlineFilePicker` embedded
// file-browser (a `Tree<FsPickerModel>` over the shipped `FileSystemService`,
// `selected: Signal<PathBuf>`) + its `inline_file_picker()` free fn reach the
// umbrella crate root (so `openapp::InlineFilePicker` resolves for the
// single-import production caller). They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent). Both NEW symbols — neither collides with a prior umbrella
// re-export (the `Tree`/`tree` tokens carry no `InlineFilePicker` token).
pub use openapp_widgets::{inline_file_picker, InlineFilePicker, SelectionStatus};

// Phase 6.4 (p64-09, dual+prelude re-export) — the `NotificationBanner`
// page-level inline severity banner + its `notification_banner()` free fn reach
// the umbrella crate root (so `openapp::NotificationBanner` resolves for the
// single-import production caller). They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent), where `Severity` is ALSO folded in so a banner author writing
// `notification_banner("x").level(Severity::Warning)` after
// `use openapp::prelude::*;` can name `Severity` (it is already at the umbrella
// top level via the P4.13 toolbar/badge block). Both NEW symbols — neither
// collides with a prior umbrella re-export.
pub use openapp_widgets::{notification_banner, NotificationBanner};

// Phase 6.4 (p64-10, dual+prelude re-export) — the `SplashScreen` chromeless,
// always-on-top, programmatically-dismissed startup window + its
// `splash_screen()` free-fn builder + the dismissable `SplashHandle` reach the
// umbrella crate root (so `openapp::SplashScreen` resolves for the
// single-import production caller). They are ALSO re-exported from the
// `pub mod prelude` block below (the dual+prelude discipline — the RadioGroup
// precedent). All NEW symbols — none collide with a prior umbrella re-export
// (the splash tokens carry no overlap with any shipped widget name).
pub use openapp_widgets::{splash_screen, SplashHandle, SplashScreen};

// Phase 6.3 (p63-03) — `DatePicker` (the closed trigger field hosting a
// `CalendarView` in a live popup) + its `date_picker()` free fn reach the
// umbrella crate root. ALSO re-exported from the `pub mod prelude` block below
// (the dual+prelude discipline). Binds the SAME `Signal<CalendarDate>` the
// sibling CalendarView re-export carries.
pub use openapp_widgets::{date_picker, DatePicker};

// ─── Phase 3 Dialog + FormDialog family (P3.12; SA83) ───────────────────────
//
// SA87 / P3.13 fold: the Dialog / ModalDialog / FormDialog<F> family
// reaches the umbrella so `examples/todo` can compose its "Add Item"
// surface without importing `openapp-widgets` directly. `FormFields`
// is the user-implemented trait describing a form's fields +
// validation per WIDGETS.md §22; `FormField` / `FormFieldKind` /
// `FormError` are its companion value types.
pub use openapp_widgets::{
    dialog, modal_dialog, Dialog, FormDialog, FormError, FormErrorTarget, FormField, FormFieldKind,
    FormFields, ModalDialog,
};

// Phase 6.4 (p64-11, dual+prelude re-export) — AboutDialog: a templated
// OS-convention "About this app" box (app name / version / copyright /
// credits) over the shipped `ModalDialog` chrome. The `about_dialog()`
// free-fn builder + the non-generic `AboutDialog` type reach the umbrella
// crate root here (so `openapp::AboutDialog` / `openapp::about_dialog`
// resolve) AND are folded into the `pub mod prelude` block below (the
// dual+prelude discipline). Both NEW symbols — neither clashes.
pub use openapp_widgets::{about_dialog, AboutDialog};

// ─── Phase 4 P4.10 — Tree<N> widget over the one TreeModel ──────────────────
//
// Per `docs/build/phase4/p4-10-tree-widget.md` § Sub-deliverable A +
// B. The `Tree<N>` widget is the generic-monomorphized (Path A) tree-
// view over `openapp_model::TreeModel` — the ONE tree model contract, shared
// with `ColumnView` (card w6-07a). `TreeCell` is the row
// descriptor both tree views' `cell_template` returns.
//
// None of these names collide with any
// prior umbrella re-export per `grep -n "Tree\|TreeCell\|NodeId"
// crates/openapp/src/lib.rs` BEFORE adding — the silent-rebase
// umbrella-re-export regression class doctrine fold (P4.6-fix1 +
// P4.7-fix1) applies.
//
// §43 (Tree v0.1 public identity): `TreeNode` / `TreeNodeId` are the
// documented per-node model, bridged onto `TreeModel` by
// `TreeNodeModel` / `TreeNodeRow` (`Tree::from_root`).
pub use openapp_widgets::{
    tree, Tree, TreeCell, TreeDrop, TreeMove, TreeNode, TreeNodeId, TreeNodeModel, TreeNodeRow,
};

// ─── Breadcrumb + DisclosureGroup + Combobox ─────────────────────────────────
//
// - `Breadcrumb<T>` — hierarchical path navigation with collapse-to-ellipsis
//   overflow; the ellipsis chip opens a `Popup` listing the hidden segments.
//   `BreadcrumbSeparator` styles the separators; `DragPayload` / `SegmentDrop`
//   are the payload and the `Breadcrumb::dropped` event value of a drop on a
//   segment (`DragPayload` is also the `Tree` drop payload).
// - `DisclosureGroup` + `ChevronPosition` — a header + collapsible body whose
//   height animates; the animation honours the reduce-motion preference.
// - `Combobox<T>` / `combobox()` — text input + a filtered options popup.
//   `Combobox::selected` fires with the chosen option, and (with
//   `allow_freeform`) `Combobox::submitted` fires with free text on Enter.
//   `MatchScore` is the match-ranking type `Combobox::matcher` /
//   `Combobox::option_renderer` consume.
pub use openapp_widgets::{
    combobox, Breadcrumb, BreadcrumbSeparator, ChevronPosition, Combobox, DisclosureGroup,
    DragPayload, MatchScore, SegmentDrop,
};

// ─── Phase 4 P4.12 — Toast queue (window-level transient notifications) ─────
//
// Per `docs/build/phase4/p4-12-toast-queue.md` § Sub-deliverable A-F.
// `Toast` + `ToastPosition` are user-facing types; `ToastQueue` is the
// per-window state container the application holds as a resource;
// (`DismissAction` retired in W4 — `Toast::action(label)` +
// `action_activated()`); `ToastShowError`
// is returned by `Toast::show()` when no thread-local queue is installed;
// `install_thread_local_queue` is the application-side startup hook the
// AP#11 production caller (`examples/todo`) invokes. None of these
// names clash with existing umbrella entries (silent-rebase regression
// class guard per the third-trip threshold note in the dispatch prompt:
// `grep -n "Toast\|ToastQueue" crates/openapp/src/lib.rs`
// returned no occurrences before this addition).
pub use openapp_widgets::{
    install_thread_local_queue, toast, Toast, ToastPosition, ToastQueue, ToastShowError,
};

// TooltipOverlay mounts as an ordinary widget through WidgetApp::with_detached,
// with an explicit receiving window and origin.
pub use openapp_widgets::TooltipOverlay;

pub use openapp_widget::{OverlayOrigin, TooltipDecl, TooltipTarget};

// ─── Phase 4 P4.13 — Toolbar + Badge widgets (D4 + D8 BINDING) ─────────────
//
// Per `docs/build/phase4/p4-13-toolbar-and-badge.md` § Sub-deliverables
// A + B. `Toolbar` is the top-of-window action bar with overflow handling
// per `docs/WIDGETS.md` §33; its overflow drawer consumes the P4.3
// `Popup<W: Widget>` primitive (D4 BINDING). `Badge` is the small overlay
// indicator per `docs/WIDGETS.md` §38; `WidgetBadge::badge` is a
// blanket-impl extension trait that attaches a `Badge` to any `Widget`.
//
// AMEND Option 1 (BINDING per the card's STATUS banner 2026-05-16):
// toolbar buttons re-use the shipped `ButtonVariant::Toolbar`; no new
// IconButton surface lands.
//
// Pre-check (P4.6-fix1 + P4.7-fix1 silent-rebase regression class —
// THIRD-trip threshold flagged in the P4.13 maker spawn): grep
// confirmed `Toolbar` / `Badge` / `BadgePosition` / `BadgedWidget` /
// `Severity` / `CollapsePriority` /
// `WidgetBadge` / `toolbar` /
// `DEFAULT_TOOLBAR_HEIGHT` are NOT already re-exported elsewhere in
// this lib.rs. `Popup` / `PopupAnchor` (the D4 dependency) are
// re-exported above at the P4.3 block; not re-added here.
pub use openapp_widgets::{
    toolbar, Badge, BadgePosition, BadgedWidget, CollapsePriority, Severity, Toolbar, WidgetBadge,
};

// ─── Phase 4 P4.14 — NumberField + SegmentedControl + Chip/ChipGroup ────────
//
// Per `docs/build/phase4/p4-14-numberfield-segmented-chip.md`
// § Sub-deliverables A-D. Three Wave-D second-batch widgets per
// WIDGETS.md §33 (NumberField), §34 (SegmentedControl), §42
// (Chip/ChipGroup). The `Number` trait + 8 reference impls
// (`f32`/`f64`/`i32`/`i64`/`u32`/`u64`/`isize`/`usize`) ship in the
// `openapp-widgets::number` module per per-maker decision A.
//
// C8b (p5i18n-16): the numeric `Locale` carrier's Phase-5 swap HAS landed —
// the 3-variant `System/EnUs/EuropeanComma` stand-in is RETIRED and replaced
// by `openapp_geo::Locale` (re-exported through `openapp_widgets::Locale` as a
// same-item geo re-export). `Locale` is therefore DROPPED from this
// `openapp_widgets::{…}` group: the canonical `openapp::Locale` ≡
// `openapp_geo::Locale` identity is published by p5i18n-17's
// `pub use openapp_i18n::*;` glob (collision-free precisely because this card
// already made `openapp_widgets::Locale` the SAME geo `DefId`). Re-pointing
// `:742` to the geo type BEFORE p5i18n-16 retired the stand-in would have been
// the E0252 the house pre-check guards.
//
// **D2 BINDING — Animated<Rect> indicator slide.** SegmentedControl
// consumes the P4.1-shipped `Animated<Rect>` primitive (at
// `crates/openapp-widget/src/animation.rs:447`); pause-on-occluded +
// power-notification inherit transparently per `Runtime::
// advance_animations`.
//
// Pre-check (silent-rebase umbrella-re-export THIRD-trip threshold —
// per the spawn instructions; `e6671ee` P4.6-fix1 + `89e6be4` P4.7-
// fix1 are the two prior trips): `grep -n "NumberField\|
// SegmentedControl\|Chip\|ChipGroup\|ChipVariant\|number_field\|
// segmented_control\|Segment\b\|Locale\|Number\b" crates/openapp/
// src/lib.rs` returned NO occurrences before this addition. The
// umbrella post-check `cargo build -p openapp` MUST be clean
// (`grep -E "(E0252|error\[)"` empty) after this card lands.
// `ControlSize` (the `SegmentedControl::size(ControlSize)` §35 size lever —
// `Small`/`Medium`/`Large`, a pub `non_exhaustive` enum re-exported at the
// widgets root) joins this block: the documented `.size(ControlSize::Large)`
// builder takes a type an umbrella-only caller could not otherwise name (no
// glob, no `::default()` escape — `ControlSize::default()` still names the
// type), so the size lever was inert umbrella-only. Also folded into the
// prelude below beside the `segmented_control` trio (dual+prelude discipline).
pub use openapp_widgets::{
    chip, number_field, segmented_control, Chip, ChipGroup, ChipVariant, ControlSize, Number,
    NumberBinding, NumberField, NumberInputError, NumberInputErrorKind, NumberInputPolicy, Segment,
    SegmentedControl,
};

// ─── Chart heat (2026-10-22) — line, bar, scatter, pie / donut, sparkline ─────
//
// One constructor per shape over the data an app already holds (`IntoRows` /
// `ChartDatum`; app rows chain `.x / .y / .series / .series_label / .size` on
// the returned `TypedChart`, a value a `ChartValue` — a number or an `Option`
// of one where values may be missing), the keys an app reads back (`.selection` → `PointKey`,
// `.hidden` → `HiddenSeries` of `SeriesKey`), the app's `.state(ChartState)`,
// the axis formats and the document renderer (`ChartRenderer`, pre-seeded in
// every RichDocArea; `RichDocAreaHandle::insert_chart` is the door). Joined
// into the prelude below (dual+prelude discipline).
pub use openapp_widgets::{
    bar_chart, line_chart, pie_chart, scatter_chart, sparkline, AxisFormat, Chart, ChartAxis,
    ChartDatum, ChartPoint, ChartRenderer, ChartState, ChartValue, CustomAxisFormat, DataPoint,
    HiddenSeries, IntoRows, LegendPlacement, PointKey, SerialEpoch, SeriesKey, SeriesKind,
    Trendline, TrendlineSpec, TypedChart, XValue,
};

// ─── Launch-widgets heat, lane A — the search field ─────────────────────────
//
// `search_field(Signal<String>)` and its widget type; joined into the prelude
// below (dual+prelude discipline).
pub use openapp_widgets::{search_field, SearchField};

// Launch-widgets heat, lane D — the popover: `popover(open, build)` with
// `.trigger / .placement / .panel_style / .within`, the side it opens on,
// and THE popup panel it shows (public as the popover's panel). Joined into
// the prelude below (dual+prelude discipline).
pub use openapp_widgets::{popover, Popover, PopoverSide};

// Launch-widgets heat, lane B — `alert` / `confirm`: modal templates over
// `ModalDialog` (an `AlertDialog` named by its title, described by its
// message); a confirm answers once per opening through `answered()` →
// `ConfirmAnswer`. Joined into the prelude below (dual+prelude discipline).
pub use openapp_widgets::{alert, confirm, Alert, Confirm, ConfirmAnswer};

// ─── A3-13 / OWNER RULING #7 — the dual `widget()` free fn beside its type ──
//
// Owner ruling #7 restores the dual form for EVERY public widget: the
// lowercase free fn ships alongside `Type::new`, and the free fn is the
// intended construction spelling. These four were re-added to
// `openapp-widgets` by the A3-13 roster-completeness pass but never reached
// the umbrella, so an example — which may depend on the umbrella ONLY (the
// P0.13 layering rule) — had no way to call them at all.
//
// This REVERSES the P4.24 Appendix A.1-A.3 DELETE pass for
// `disclosure_group` (see the stale comment blocks above at the Breadcrumb /
// Combobox re-export and in the prelude, now annotated): that pass deleted the
// shorthands because the reformed AST audit found zero in-workspace callers.
// Owner ruling #7 makes the dual form the standard rather than a
// caller-count question, and this commit wires the real callers
// (`examples/todo` for chip_group / disclosure_group / form_dialog,
// `examples/widget-showcase` for progress_bar).
//
// All four are NEW umbrella symbols — none collides with a prior re-export
// (the silent-rebase umbrella-re-export regression doctrine applies; the
// `Chip`/`chip`, `Dialog`/`dialog` substring pairs are distinct items).
pub use openapp_widgets::{chip_group, disclosure_group, form_dialog, progress_bar};

// ─── Phase 6.3 (p63-04) — TimePicker H/M/S wraparound field selector ────────
//
// Per `docs/build/phase6.3-PickersVisualControls/p63-04-time-picker.md`
// (WIDGETS.md §A.1.4 v0.1 ship). `TimePicker` + the `time_picker()` free fn +
// the bound `Time` value type are surfaced from the umbrella here (the
// top-level tier) AND from the `pub mod prelude` block below (the dual+prelude
// re-export discipline — the RadioGroup precedent). All NEW symbols — none
// clash (the only `Time`-shaped token elsewhere is `TimerHandle`). Heat 2 /
// U6-1: `Time` is the civil family's (one `Time` for the picker, the formatter
// and the zone path).
pub use openapp_widgets::{time_picker, Time, TimePicker};

// ─── Phase 6.3 (p63-05) — DateTimePicker self-managing composite ────────────
//
// Per `docs/build/phase6.3-PickersVisualControls/p63-05-datetime-picker.md`
// (WIDGETS.md §A.1.4 v0.1 ship). `DateTimePicker` + the combined `DateTime`
// value type (`CalendarDate` ⊕ `Time`) reach the umbrella crate root here AND
// the `pub mod prelude` block below (the dual+prelude discipline); the
// `date_time_picker()` free fn rides the free-fn roster re-export below.
pub use openapp_widgets::{DateTime, DateTimePicker};

// ─── Phase 6.3 (p63-10) — FontPicker font-family picker ─────────────────────
//
// Per `docs/build/phase6.3-PickersVisualControls/p63-10-font-picker-widget.md`
// (WIDGETS.md §A.1.4 v0.1 ship). `FontPicker` + the `font_picker()` free fn are
// surfaced from the umbrella here (the top-level tier) AND from the
// `pub mod prelude` block below (the dual+prelude re-export discipline). A thin
// self-managing wrapper over `Combobox<String>` whose options come from
// `openapp_text::available_font_families()`. Both NEW symbols — neither clashes.
pub use openapp_widgets::{font_picker, FontPicker};

// ─── Phase 6.2 (p62-01) — TabPanel selection-driven tab container ───────────
//
// Per `docs/build/phase6.2-AppShellFoundations/p62-01-tab-panel-core.md`
// (WIDGETS.md §27). `TabPanel<T>` + `TabPosition` + the `tab_panel()` free fn
// are surfaced from the umbrella here (the top-level tier) AND from the
// `pub mod prelude` block below (FIX-4 dual+prelude re-export). All NEW
// symbols — none clash (the only `Tab*` tokens elsewhere are test fixtures /
// the cancelled-consumer comment). Tear-off wave (WIDGETS.md §A.1.7): the
// `.detachable(true)` drag-channel types `TabTearPayload<T>` + `TabTearToken`
// ride the same both-tiers re-export.
pub use openapp_widgets::{tab_panel, TabPanel, TabPosition, TabTearPayload, TabTearToken};

// ─── Phase 5.4 — Splitter N-ary resizable multi-pane container ──────────────
//
// Per `docs/build/phase5.4-splitter/`. `Splitter` + the lowercase `splitter()`
// free fn (house convention, mirrors `split_view`) are surfaced from the
// umbrella here (the top-level tier) so a consumer that depends on the umbrella
// alone — e.g. `examples/widget-showcase` — reaches the N-ary resizable
// multi-pane container via `openapp::splitter(...)` without naming
// `openapp_widgets` directly. Both NEW symbols — neither clashes (no prior
// `Splitter`/`splitter` token; the two-region `SplitView`/`split_view` carry no
// `Splitter` token).
pub use openapp_widgets::{splitter, Splitter};

// ─── WIDGETS.md §68 — SplitButton toolbar split-control ─────────────────────
//
// `SplitButton` + the lowercase `split_button(state, menu)` free fn (the primary
// action + attached `MenuDef` dropdown, re-exported at the widgets root
// `openapp-widgets/src/lib.rs:734`) join the umbrella here so an umbrella-only
// app reaches the toolbar split-control pattern via `openapp::split_button(...)`
// without naming `openapp_widgets` directly (the in-workspace `use
// openapp_widgets::{split_button, SplitButton}` workaround existed, hence the
// P2 severity — but the umbrella boundary is the sanctioned surface). Also
// folded into the prelude below (dual+prelude discipline). Both NEW symbols —
// neither clashes with a prior umbrella re-export (the N-ary `Splitter` /
// `splitter` above and the two-region `SplitView` / `split_view` below carry no
// `SplitButton` / `split_button` token).
pub use openapp_widgets::{split_button, SplitButton};

// ─── P3.5.6 — SelectableRow translucent macOS-HIG selection row ─────────────
//
// `SelectableRow` + the lowercase `selectable_row()` free fn join the
// umbrella here (the top-level tier) AND the `pub mod prelude` block below
// (the dual+prelude re-export discipline). The widget is `Sidebar`'s natural
// row companion — it paints the selected-row fill AND publishes the a11y
// `AxState { selected }` on an `AxRole::ListItem` node. Its sibling `Sidebar`
// was surfaced (the big re-export block above) but this one was omitted, so an
// umbrella-only consumer (P0.13 — examples depend on `openapp` alone) could
// not name it and fell back to a raw `Container`, which paints selection but
// reaches NO `selected` node to assistive tech (found building
// `examples/model-chat`; same class as the 57321d730 reachability sweep). Both
// are NEW umbrella symbols — no clash.
// w3-03: `SELECTION_OVERLAY_COLOR` is gone — a selected row reads the
// `selection` / `secondary` role pairs (`openapp_style::defaults::selected_row`).
pub use openapp_widgets::{selectable_row, SelectableRow};

// The Phase 6.6 Stream A per-widget sizing trait — `Sizable` carries the
// `.height(...)` / `.width(...)` / `.min_height(...)` builders every sizeable
// widget (`Splitter`, `Container`, …) picks up. Surfaced from the umbrella so a
// consumer that depends on the umbrella alone can bound a `splitter(...)`'s
// height via `use openapp::Sizable;`. A NEW symbol — no clash.
pub use openapp_widget::Sizable;

// CARD A6 / `style-one-storage` — the PROPERTIES axis of the style model.
// `Styled` carries the standardized per-instance style-property builders
// (`.background(...)` / `.padding(...)` / `.border(...)` / `.corner_radius(...)`
// / `.shadow(...)` / `.outline(...)` / `.opacity(...)` + the inherited
// `color`/`font_*`/`text_*`/`cursor` set); it is a blanket over `Styleable`, so
// every styleable widget has them. Surfaced from the umbrella exactly like
// `Sizable`, with `StyleProps` (the declaration each slot holds).
/// A custom widget stores one `StyleSlots<StyleProps>`, implements
/// `Styleable`, and gets the property builders; a box property it does not
/// paint is rejected at the builder.
/// ```
/// use openapp::{StyleProps, StyleSlots, StyleTarget, Styleable, Styled};
/// struct Label(StyleSlots<StyleProps>);
/// impl Styleable for Label {
///     fn style_slots(&self) -> &StyleSlots<StyleProps> { &self.0 }
///     fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> { &mut self.0 }
///     fn supports(&self, _: StyleTarget) -> bool { false }
/// }
/// let label = Label(StyleSlots::default()).font_size(18.0);
/// assert!(!label.supports(StyleTarget::Padding));
/// assert!(label.style_slots().base.as_ref().is_some_and(|b| b.font_size.is_some()));
/// ```
pub use openapp_widget::{StyleProps, Styled};

// Card `w5-08` — the shared accessibility builder (`.accessibility_hidden()`).
pub use openapp_widget::{Accessible, AxDecl};

// CARD F2a — the flex-child cross-axis alignment enum `SelfAlign`, the pure
// (`taffy`-free) public peer of `LayoutStyle::align_self` that the `.align_self(_)`
// / `.fill()` `Sizable` builders take. Surfaced from the umbrella alongside
// `Sizable` so a consumer can write `container().align_self(SelfAlign::Center)`
// with `use openapp::{Sizable, SelfAlign};`. A NEW symbol — no clash.
pub use openapp_widget::SelfAlign;

// ─── Phase 6.2 (p62-03) — Dropdown closed-list selector ─────────────────────
//
// Per `docs/build/phase6.2-AppShellFoundations/p62-03-dropdown-closed-list-selector.md`
// (WIDGETS.md §12). `Dropdown<T>` + the `dropdown()` free fn
// are surfaced from the umbrella here (the top-level tier) AND from the
// `pub mod prelude` block below (FIX-4 dual+prelude re-export). An OWN
// click-to-open closed picker on the shipped Popup primitive — NOT a Combobox
// wrapper. All NEW symbols — none clash (no prior `Dropdown` token outside the
// Combobox-popup prose).
pub use openapp_widgets::{dropdown, Dropdown};

// ─── GroupBox — titled, bordered grouping container ──────────────────────────
//
// `GroupBox` + the `group_box()` free fn are surfaced from the umbrella here and
// from the `pub mod prelude` block below. A titled, bordered grouping container
// composed from Container and DisclosureGroup.
pub use openapp_widgets::{group_box, GroupBox};

// ─── Form — two-column label/field layout ────────────────────────────────────
//
// `Form` + the `form()` free fn are surfaced from the umbrella here and from the
// `pub mod prelude` block below: a two-column, aligned label/field layout
// composed over Grid (a shared `Auto` label column). The bare `form` fn and
// `Form` type are distinct from `FormDialog` / `FormError` / `FormField` /
// `FormFieldKind` / `FormFields`.
pub use openapp_widgets::{form, Form};

// ─── Phase 5.0-i18n (p5i18n-17 / C8) — umbrella i18n surface ────────────────
//
// Per `docs/build/Phase5.0-i18n/p5i18n-17-c8-umbrella-reexport.md`. This is
// the consumer-side stable boundary: app code writes `use openapp::tr;` /
// `openapp::LocaleService` / `openapp::Locale` and never reaches a sub-crate
// (I18N.md §2; the v0.1 boundary is the umbrella crate alone — ARCH §3 +
// SA24/SA25). Card api-globs-aliases: the surface is an EXPLICIT list (the
// export policy — every public item has exactly one documented umbrella path,
// no `pub use <crate>::*`), curated by what app code reaches through
// `openapp::`. Evidence per name:
//
// - `tr` — ONE name, two namespaces: the `#[proc_macro]` `tr!` AND the
//   `tr(key, &args)` free fn (I18N.md §2 `use openapp::tr;`; every `examples/`
//   catalog user). `translate` — the runtime seam `tr!` expands to; the
//   crate-level rustdoc ledger row above names it and
//   `examples/app-world-hot-reload` calls `openapp::translate(..)` directly.
// - `Locale` (geo-homed, Q1 — IDENTITY FLIP below), `TranslationArgs`,
//   `Translator`, `FluentTranslator` — the translation seam + its reference
//   backend (prelude members; `examples/app-world-hot-reload`,
//   `spec_default_factories_installs_widget_catalog`). `I18nError` — the error
//   type in `FluentTranslator::from_roots` / `watch_translator` signatures
//   (user_manual §Errors).
// - `LocaleService`, `strings_locale_signal`, `format_locale_signal`,
//   `format_locale_for` — the active-locale service and its STRINGS / FORMAT
//   locale doors (card `w5-87`): the crate-level ledger row above names the
//   two signals, the umbrella `install_locale_service` rustdoc below sends
//   readers to them, and `behav_w587_formats_follow_the_users_region` calls
//   `openapp::format_locale_for`. The INSTALL doors are the umbrella's own
//   `install_translator(Arc<..>)` / `install_locale_service(LocaleService)`
//   below (shape (b)).
// - `catalog_for`, `negotiation_locales`, `static_root_locales` — the catalog
//   negotiation doors `WidgetApp::translations`' rustdoc sends an app that
//   supplies its own catalogs to (no workspace caller spells them
//   `openapp::` yet; they stay because the documented contract names them).
// - `format` — the i18n formatter module: `openapp::format::value(&Value,
//   &locale)` is the ONE value door (card `w7-05`; the crate-level reachability
//   doctest above); `openapp::number` / `openapp::date` / `openapp::bidi` below
//   flatten its readers.
// - `watch_translator` / `watch_bundles` (feature `hot-reload`) — the
//   `.ftl` watch doors `WidgetApp::translations(Catalogs::watched(..))` is built
//   on (user_manual §Hot reload; `behav_w584_hot_reload_drains_cost_nothing_idle`
//   reaches `watch_bundles` through `openapp::`). The reload call is the one
//   engine's `pump_pending_reloads` (re-exported above), drained per turn by
//   the runtime.
//
//
// IDENTITY FLIP (Q1): `openapp::Locale` IS `openapp_geo::Locale`. The list
// re-exports `openapp_i18n::Locale` (itself `pub use openapp_geo::Locale;`),
// so the umbrella `Locale` resolves to the canonical geo `DefId`. The legacy
// 3-variant `System/EnUs/EuropeanComma` widgets stand-in was already RETIRED
// by p5i18n-16 (it dropped `Locale` from the `:781` `openapp_widgets::{…}`
// group above), so there is no surviving widgets `Locale` re-export to
// collide with — a clean, single-source `Locale`.
pub use openapp_i18n::{
    catalog_for, format, format_locale_for, format_locale_signal, negotiation_locales,
    static_root_locales, strings_locale_signal, tr, translate, ArgNumber, FluentTranslator,
    I18nError, Locale, LocaleService, TranslationArgs, Translator,
};

// The ONE translator install door (hunt U5-18): the i18n crate's
// `install_translator(Rc<dyn Translator>)`, re-exported as is — the slot's
// thread-owner and REPLACEABLE (C9) semantics live in the sub-crate.
pub use openapp_i18n::install_translator;

// The currency and unit vocabulary a chart axis is built from
// (`AxisFormat::currency(code, options)`, `AxisFormat::unit(unit, options)`):
// root names, so the prelude can carry them beside `AxisFormat`.
pub use openapp_i18n::format::{
    CurrencyCode, CurrencyOptions, CurrencyStyle, UnitOptions, UnitWidth,
};

#[cfg(feature = "hot-reload")]
pub use openapp_i18n::{watch_bundles, watch_translator};

// ─── Audit 2026-09 A5-09 — macro-support crate re-exports (umbrella-only) ────
//
// `#[derive(ModelRow)]` (openapp-model-derive) and `tr!` (openapp-i18n-macros) must
// expand to a crate path that resolves from an UMBRELLA-ONLY consumer — a crate
// whose only dependency is `openapp`, like every crate under `examples/`. A leading
// `::openapp_model` / `::openapp_i18n` in the expansion resolves ONLY against the
// extern prelude (direct deps), so those macros were unusable from such a crate.
// The macros now resolve their crate root via `proc-macro-crate`: a direct
// dependent still expands to `::openapp_model` / `::openapp_i18n` (unchanged),
// and an umbrella-only dependent falls back to these re-exports. Hidden from docs
// — an implementation detail of the macro expansion, not a public surface.
#[doc(hidden)]
pub mod __macro_support {
    #[doc(hidden)]
    pub use openapp_i18n;
    #[doc(hidden)]
    pub use openapp_model;
}

// ─── Phase 5.0-i18n (p5i18n-17 / C8) — umbrella i18n surface SHAPE ───────────
//
// The i18n crate's own shape (its `format`/`bidi` modules, its
// `install_translator(Box<dyn ..>)` / `install_locale_service(Locale) ->
// LocaleService` free fns) is NOT byte-identical to the spec'd app-facing shape
// the umbrella — the v0.1 STABLE BOUNDARY (ARCH §3 + SA24/SA25) — publishes:
// app code reaches `openapp::number` / `openapp::date` / `openapp::bidi`
// (NOT the i18n-internal `format::number` / `format::date` nesting) and the
// install seams take the OWNERSHIP shapes a host app naturally holds
// (`Rc<dyn Translator>` for a shareable translator handle; a `LocaleService`
// VALUE for the constructed service). These umbrella-LOCAL `pub mod`s + `pub fn`s
// republish the i18n behavior under the stable umbrella shape; since card
// api-globs-aliases the explicit list above simply does not import the
// sub-crate's same-named items, so nothing is shadowed. The behavior is
// entirely the sub-crate's;
// these are surface adapters.
//
// (a) Module shape — `openapp::number` / `openapp::date` re-export the i18n
//     `format::number` / `format::date` formatter surfaces at the umbrella root
//     (the i18n crate nests them under `format`; the umbrella flattens to the
//     spec'd `openapp::number` / `openapp::date` paths; formatting itself is the
//     one door `openapp::format::value`, card `w7-05`). `openapp::bidi` re-exports the i18n `bidi` surface
//     . Each module writes
//     its names out (card api-globs-aliases — no `::*`).

/// CLDR locale-aware **number** surface: `openapp::number::plural_category`
/// and the options types. A number is formatted through the one value door,
/// `openapp::format::value(&Value::number(..), &locale)`.
pub mod number {
    pub use openapp_i18n::format::number::{plural_category, NumberOptions, PluralCategory};
}

/// CLDR locale-aware **date** surface: the date readers and their types
/// (`zoned_date_time`, `ZonedDateTime`, `weekday_names`, `Weekday`, …; the
/// date style is the root [`DateStyle`]). The civil values themselves —
/// [`CalendarDate`], [`Time`], [`DateTime`] — are root names, and so is the
/// time-zone family: [`CivilTimeZone`], [`ZoneInstant`], [`ZoneDay`],
/// [`LocalResolution`], [`ZoneError`]. A root name is not repeated here. A
/// date is formatted through the one value door,
/// `openapp::format::value(&Value::date(..), &locale)`, and a UTC offset by
/// [`format::utc_offset`]: formatting lives in [`format`](mod@format), not in this
/// module.
///
/// [`format::date`] is the same i18n module reached through the whole
/// `format` tree, so it lists these readers again together with the root
/// names and `utc_offset`. Application code names the readers as
/// `openapp::date::..` and everything else by its root or `format` path.
pub mod date {
    // Card api-globs-aliases —
    // Every `pub` item of the i18n `format::date` module, written out; a new
    // reader joins this list by name.
    // Heat 2 / U6-1 — the civil family is the root `CalendarDate` / `Time` /
    // `DateTime` (`ZonedDateTime::date_time` returns the root `DateTime`); the
    // family's names are not repeated here.
    pub use openapp_i18n::format::date::{
        first_weekday, hour_cycle, time_parts, weekday_names, zoned_date_time, DateError,
        HourCycle, TimeField, TimePart, Weekday, ZonedDateTime,
    };
}

/// The date style is a ROOT name: it is a named input of the chart axes
/// (`AxisFormat::serial_date(DateStyle, ..)`), which the prelude carries, and a
/// prelude name must be a root name that no module repeats.
pub use openapp_i18n::format::date::DateStyle;

/// Bidirectional-text base-direction surface.
///
/// Carries `paragraph_direction` and `resolve_direction`. Both speak the root
/// [`LayoutDirection`], the one reading direction: a resolved paragraph direction is its `Ltr`
/// or `Rtl`, and the per-window base direction is the same type.
pub mod bidi {
    // The names of the i18n `bidi` surface, written out.
    pub use openapp_i18n::bidi::{paragraph_direction, resolve_direction};
}

// (b) Install-seam shape — the translator door is the i18n crate's own
//     `install_translator(Rc<dyn Translator>)`, re-exported above (hunt U5-18:
//     one contract). The umbrella `install_locale_service` takes a constructed
//     `LocaleService` VALUE (so app code writes
//     `install_locale_service(LocaleService::new(loc))`) and delegates to
//     `openapp_i18n::publish_locale_service`; the sub-crate's
//     `install_locale_service(Locale) -> LocaleService` stays for its in-crate
//     callers.

/// Install a constructed [`LocaleService`] value as the process-global
/// active-locale source — the umbrella stable-boundary install seam.
///
/// App code constructs the service (`LocaleService::new(locale)`) then installs
/// it; this publishes the service's active-locale `Signal` into the process-global
/// [`strings_locale_signal`] and
/// [`format_locale_signal`] slots (delegating
/// to [`openapp_i18n::publish_locale_service`]), so deeply-nested locale-reactive
/// consumers (widget paint bodies) subscribe through the umbrella surface alone.
/// REPLACEABLE — the last installed service wins.
///
/// This is the door for code that runs WITHOUT a [`WidgetApp`] (a test, a
/// tool, a custom [`App`]). A `WidgetApp` owns the app's service and binds
/// window direction and the OS-language bridge to it; installing another one
/// does not move those, so under a `WidgetApp` switch the language through
/// [`WidgetApp::locale_service`] instead.
#[inline]
pub fn install_locale_service(service: LocaleService) {
    openapp_i18n::publish_locale_service(&service);
}

// ─── Phase 3 animation primitives (P3.5; SA73) ──────────────────────────────
//
// SA87 / P3.13 fold: `Animated<T>` + `Lerp` + `Easing` + `animated()`
// are the Phase 3 animation primitives `examples/todo` and adopter
// apps reach for to animate sidebar resizes, fade-ins, etc. The
// runtime-side `Runtime::advance_animations` is driven from
// `WidgetApp`'s about_to_wait hook and does not need user-facing
// re-export. The internal caret-blink driver (P3.5's J4 closure)
// stays sub-crate-only.
// Phase 6.3 (p63-14) — the physics-spring primitive joins the animation
// surface here (the umbrella top-level tier) AND in the `pub mod prelude`
// block below (the dual+prelude re-export discipline): the `spring()` builder
// + `SpringConfig` (the `Easing::Spring` variant rides the existing `Easing`
// re-export). All NEW symbols — none clash.
pub use openapp_widget::{animated, spring, Animated, Easing, Lerp, SpringConfig};

// ─── Phase 5.3 (p5-3-06) reactive subtree-swap surface ──────────────────────
//
// A keyed branch with explicit retained state, also exported by the prelude.
pub use openapp_widget::{dynamic, Dynamic};

// ─── `popup_when` command-openable focus-scoped modal surface ───────────────
//
// `popup_when` (the `Signal<bool>`-bound [`Popup`] host) + the `PopupWhen` node
// it returns land at `openapp-widget`'s `reactive` module alongside `dynamic`
// (a mount drives the `Runtime` popup stack). It closes the "open a
// focus-scoped modal from a menu command / shortcut — no `EventCtx`" gap. The
// umbrella re-exports the public surface so an app reaches it via
// `use openapp::prelude::*;` alone (the prelude re-export of `popup_when` is
// added in `pub mod prelude` below, together with `PopupWhen`, now a named
// builder input for `PopupWhen::within`).
pub use openapp_widget::{popup_when, PopupWhen};

// ─── Phase 5.3 (p5-3-09) keyed reactive-list surface ────────────────────────
//
// `for_each` (the keyed reactive LIST constructor) + the `ForEach<K>` node it
// returns land at `openapp-widget`'s `reactive` module alongside `dynamic`
// (a `ForEach` keyed diff needs `Runtime` + arena). The umbrella re-exports the
// public surface so an app reaches the keyed list via `use openapp::prelude::*;`
// alone (the prelude re-export of `for_each` is added in `pub mod prelude`
// below). Both NEW symbols — neither clashes with existing crate-root re-exports
// (grep over this file confirmed no prior `for_each` / `ForEach`).
pub use openapp_widget::{for_each, ForEach};

// ─── P3 — `reorderable_column` drag-to-reorder list surface ─────────────────
//
// `reorderable_column(items, key, view)` (the drag-to-reorder vertical list
// over a `Signal<Vec<T>>`) + the `ReorderableColumn<K>` builder it returns land
// at `openapp-widgets`' `reorderable_column` module (the widget COMPOSES
// `for_each` for its keyed rows and registers its OWN `DragSource<usize>` +
// `DropTarget<usize>` on the container id — the first COMPOSED drag source, per
// the P1 leaf→root drag-source walk). It re-exports from `openapp_widgets`
// (crate root, P2) — NOT `openapp_widget` like `for_each` above — so this is a
// distinct `pub use openapp_widgets::{…}` line beside the other widget
// re-exports (the `Tree` / `list_view` precedent). The umbrella re-exports the
// public surface so an app reaches the drag-to-reorder list via
// `use openapp::prelude::*;` alone (the prelude re-export is added in
// `pub mod prelude` below; the PUBLIC-WIDGET both-tiers idiom + Doctrine rule 9
// — reachability is BOTH crates). Both NEW symbols — neither clashes with an
// existing crate-root re-export (grep over this file confirmed no prior
// `reorderable_column` / `ReorderableColumn`).
pub use openapp_widgets::{reorderable_column, ReorderableColumn};

// ─── P5.3 model-view family — VirtualList / ListView / TableView ────────────
//
// WIDGETS.md §28 (VirtualList, ListView) + §29 (TableView). The whole
// windowed-row model-view family lives in `openapp-widgets`
// (`virtual_list` / `list_view` / `table_view` modules) and is re-exported at
// the widgets crate root (`openapp-widgets/src/lib.rs` :905 / :912 / :922) but
// was NEVER surfaced through the umbrella — so an umbrella-only app (the sole
// sanctioned consumer boundary, P0.13) could not name a `ListView` / `TableView`
// / `VirtualList` at all (`use openapp::ListView` → E0432). This block closes
// that gap and mirrors the sibling `ColumnView` dual+prelude re-export whose own
// comment cites this family as its precedent. The view-side model + selection
// companion types a consumer needs (`ListModel` / `TableModel` / `VecModel` /
// `Selection` / `SelectionMode` / `RowsModel` / …) are ALREADY reachable via the
// `openapp_model::{…}` block below, so this block adds only the widget symbols.
// They ALSO join the `pub mod prelude` block below (the dual+prelude discipline
// — the ColumnView / reorderable_column precedent). All NEW symbols — none
// clashes with a prior umbrella re-export (grep of this file for
// `VirtualList` / `ListView` / `TableView` / `virtual_list` / `list_view` /
// `table_view` returned no prior occurrence; the vertical-flex `column`/`Column`
// and the `ReorderableColumn` above carry none of these tokens). Card `w3-24`:
// the per-widget row-height consts are gone (row type × density).
pub use openapp_widgets::{
    list_view, table_view, virtual_list, ListView, TableRow, TableView, VirtualList,
};

// D-03 — the row collections' one click routine for a list an app draws
// itself (click / Shift-extend / accelerator-toggle over a `Selection`).
pub use openapp_widgets::press_row;

// ─── Phase 6.6 — CustomPaint closure-painting leaf ──────────────────────────
//
// The `custom_paint(size, draw)` free fn + its `CustomPaint` widget (the
// arbitrary-path drawing leaf that hands a closure a `&mut dyn Painter`,
// re-exported at the widgets root `openapp-widgets/src/lib.rs:1047-1048`) join
// the umbrella — the sole recent catalog leaf that shipped a widgets-root
// re-export but no umbrella one (every sibling — command_palette / wizard /
// notification_banner / column_view / reorderable_column / …  — already reaches
// the umbrella). Also folded into the prelude below (dual+prelude discipline).
// Both NEW symbols — neither clashes with a prior umbrella re-export.
pub use openapp_widgets::{custom_paint, CustomPaint};

// ─── Phase 5.8 (p58-09b) reactive cross-fade surface ────────────────────────
//
// The `crossfade` / `crossfade_from` cross-fade constructors (and the
// `CrossFade<K>` node they return) land at `openapp-widget`'s `reactive`
// module alongside `dynamic` / `for_each` (the arena/Runtime crate — a
// CrossFade holds two child subtrees alive across a fade, which needs
// `Runtime` + arena). The umbrella re-exports the public surface so an app
// reaches the cross-fade constructors via `use openapp::prelude::*;` alone
// (the prelude re-export of `crossfade` / `crossfade_from` is added in
// `pub mod prelude` below; the returned `CrossFade<K>` node is reachable
// unqualified through THIS crate-root re-export but is NOT prelude-globbed,
// matching the `Dynamic<K>` / `ForEach<K>` treatment). All NEW symbols —
// none clash with existing crate-root re-exports (grep over this file
// confirmed no prior `crossfade` / `crossfade_from` / `CrossFade`).
pub use openapp_widget::{crossfade, crossfade_from, CrossFade};

// ─── Phase 5.6 (RS-4) reactive window-size + breakpoint surface ─────────────
//
// The ambient `window_size()` / `size_class()` reactive accessors + the
// `SizeClass` breakpoint enum land at `openapp-widget`'s `window_size`
// module (RS-1 allocates the per-window `Signal<Size>` on `Runtime`; RS-2
// adds the TLS-ambient free fns + the enum). The umbrella re-exports the
// public surface so an app reaches the responsive-layout entry point via
// `use openapp::prelude::*;` alone (the prelude re-export is added in
// `pub mod prelude` below). This is the SAME umbrella-reachability discipline
// the `dynamic` / `for_each` reactive surface follows (lines 1073 / 1084) —
// and the rule the Phase-5.5 `interval` / `IntervalHandle` surface VIOLATED
// (it never reached the umbrella; grep confirmed zero hits). **That violation
// is now FIXED by phase6.1 p61-05:** the timer-surface re-export block below
// (search `Phase 6.1 (p61-05 / B4) timer surface`) folds `interval` /
// `IntervalHandle` into the umbrella + prelude alongside the new `timeout` /
// `debounce` / `TimerHandle`, so the whole timer facility now satisfies
// Doctrine rule 9 (reachability is BOTH crates). Steer apps toward
// `dynamic(size_class(), …)` over raw `window_size().get()` — the
// `derived` PartialEq memo on `size_class()` collapses per-pixel resize churn
// to one fire per breakpoint crossing.
//
// All NEW symbols — none clash with existing crate-root re-exports (grep over
// this file confirmed no prior `window_size` / `size_class` / `SizeClass`).
// `Signal` (openapp_signals, line 372) and `Size` (openapp_geo, line 353) are
// already on the umbrella, so the `Signal<Size>` these fns return is nameable
// through `openapp` already — this line adds only the three new names.
pub use openapp_widget::{size_class, window_size, SizeClass};

// ─── Phase 6.1 (p61-05 / B4) timer surface (interval + one-shot + debounce) ──
//
// The synchronous main-thread timer facility lands at `openapp-widget`'s
// `timer` module (it needs the per-runtime `TimerRegistry` + `Signal`):
// `interval()` / `IntervalHandle` (Phase 5.5), and — new in p61-05 — the
// ONE-shot `timeout()` + its cancel-on-drop `TimerHandle`, plus the trailing
// `debounce()` combinator built over `timeout` + `effect`. The umbrella
// re-exports the public surface so an app reaches the timer entry points via
// `use openapp::prelude::*;` alone (the prelude re-export is added in
// `pub mod prelude` below).
//
// **This ALSO fixes the documented Phase-5.5 umbrella-reachability
// violation:** the `interval` / `IntervalHandle` surface "never reached the
// umbrella; grep confirms zero hits" (the note at the `window_size` block
// above). Folding `interval` / `IntervalHandle` into this re-export alongside
// the new `timeout` / `debounce` / `TimerHandle` satisfies Doctrine rule 9
// (reachability is BOTH crates) for the whole timer facility.
//
// All NEW symbols at the crate root — none clash with existing crate-root
// re-exports (grep over this file confirmed no prior `interval` /
// `IntervalHandle` / `timeout` / `debounce` / `TimerHandle`). `Signal`
// (openapp_signals) and `Duration` (std) are already nameable, so the
// `Signal<T>` `debounce` returns and the `Duration` args resolve.
pub use openapp_widget::{debounce, interval, timeout, IntervalHandle, TimerHandle};

// ─── Phase 5.3 (p5-3-12) async/Suspense sugar surface ───────────────────────
//
// `show` (Leptos `<Show>`) / `suspend` (Leptos `<Suspense>`) are thin SUGAR over
// `dynamic` (keyed on a `bool` discriminant — they add no new arena node), plus
// the `SuspenseState<T>` payload `suspend` keys on. They land in
// `openapp-widget`'s `reactive` module alongside `dynamic` / `for_each`. The
// umbrella re-exports them so an app reaches both common reactive-swap idioms via
// `use openapp::prelude::*;` alone (the prelude re-export is added in
// `pub mod prelude` below). `SuspenseState` is re-exported too — an app
// constructs a `Signal<SuspenseState<T>>` to call `suspend`, so the enum must be
// reachable. All NEW symbols — none clash with existing crate-root re-exports
// (grep over this file confirmed no prior `show` / `suspend` / `SuspenseState`).
//
// Scope-owned reads, writes, progressive tasks, and their presentation helpers.
pub use openapp_widget::{loadable, show, suspend, Loadable, SuspenseState};
pub use openapp_widget::{scoped_mutation, MutationScopeExt, MutationState, ScopedMutation};
pub use openapp_widget::{scoped_resource, ResourceScopeExt, ScopedResource};
pub use openapp_widget::{
    scoped_task, scoped_task_with_completion, ProgressDelivery, ProgressSendError, ProgressSender,
    ScopedTask, TaskPhase, TaskScopeExt, TaskState,
};
pub use openapp_widgets::{EditableForm, FormDraft};

// ─── Phase 6.1 (p61-08 / B2b) persist_signal — the killer Preferences primitive ─
//
// `persist_signal<T>(key, &signal)` (in `openapp-widget`'s `reactive` module
// alongside `Signal` / `Resource` / `loadable`) binds an app-owned `Signal` to
// on-disk `Preferences`: it LOADS the stored value and DEBOUNCED-flushes every
// `.set()` back (w5-191 — was `persisted_signal(key, default) -> Signal<T>`). The
// umbrella re-exports it (and the ambient-app-id seam `set_current_app_id` /
// `with_app_id` it reads, primed at runtime install via `WidgetApp::with_app_id`)
// so an app reaches the whole persistence surface via `use openapp::prelude::*;`
// alone (the prelude re-export is added in `pub mod prelude` below) — the same
// umbrella-reachability discipline every prior reactive primitive (`dynamic` /
// `for_each` / `crossfade` / `loadable`) follows. All NEW symbols — none clash with
// an existing crate-root re-export (grep over this file confirmed no prior
// `persisted_signal` / `set_current_app_id` / `with_app_id`).
pub use openapp_widget::{persist_signal, set_current_app_id, with_app_id, PersistEncode};

// ─── Phase 4 P4.7 drag-and-drop typed trait pair ────────────────────────────
//
// Per Phase 4 INDEX § D7 BINDING + P4.7 card spec: the
// `DragSource` (associated `type Payload`) / `DropTarget<T>` traits
// + `DragPreview` + the
// orchestrator-level `WidgetApp::dispatch_drag_event` seam land at
// `openapp-widget`'s `drag` module. The umbrella re-exports the
// public types so the `examples/drag-drop-smoke` AP#11 consumer (and
// future user-facing drag/drop adopters) can write
// `use openapp::prelude::*;` and reach them without naming
// `openapp-widget` directly.
//
// `BoxConstraints`, `Affine`, `EventCtx`, `PaintCtx`,
// `CursorIcon`, `EventResult` (already re-exported
// above) are also surfaced so the example can implement custom
// widgets that participate in the drag/drop trait pair. The umbrella's
// public surface stays inside the framework-types-only discipline
// per the public-API rules in `docs/build/README.md`.
// HOT-FIX 2026-05-17 (sibling of P4.6-fix1 `e6671ee` — same silent-rebase
// regression class): the comment above explicitly acknowledged the listed
// names are "already re-exported above" yet still re-exported them, producing
// 6× E0252 errors. Trimmed to only the NEW P4.7 drag/drop symbols.
// {Affine, BoxConstraints} at line 261; {EventCtx,
// PaintCtx} at line 344. (`LayoutCtx` was deleted by heat 3 / U5-1 c.)
// Same staff lesson as e6671ee applies — umbrella
// post-check `cargo build -p openapp` MUST be part of staff-rebase smoke.
pub use openapp_widget::{
    DragGhost, DragOperation, DragOperations, DragPreview, DragSourceDecl, DropContext, DropDecl,
    DropPlacement,
};

// ─── Phase 3 dirty-tracking + damage-rect surfaces (P3.7 / P3.9) ────────────
//
// SA87 / P3.13 fold: `DirtyBits` is the three-bit per-widget sidecar
// the ship-gates assert against; `DamageSet` is the per-frame
// damage-rect aggregate the runtime emits via the `paint::damage_rect`
// trace event. Both types are framework-public so external test
// harnesses (and adopter apps doing custom paint accounting) can
// reach them through the umbrella.
pub use openapp_widget::DirtyBits;

// `Color` — the leaf packed-sRGB value type — re-exported flat at the crate
// root (alongside `Insets`, `Segment`, and the other flat-at-root value types)
// so a consumer can name `openapp::Color` directly, without reaching into the
// `openapp::paint::` module or pulling the whole prelude. It is also in
// `openapp::prelude::*`.
pub use openapp_paint::{
    Color, ColorParseError, PatternPaint, Shading, ShadingColor, ShadingDensity, ShadingPattern,
};

// `Paint` — the fill/stroke SOURCE (`Solid(Color)` / `LinearGradient` /
// `RadialGradient` / `Image`) — re-exported flat at the crate root as the
// matched pair to `Color`: every `Container::background(Paint::…)` names both,
// and the `Painter` fill/stroke methods take `&Paint`. Leaving it root-absent
// while `Color` is root-present is the same asymmetry that bites a palette
// module importing the type directly (without the prelude). Also in
// `openapp::prelude::*`.
pub use openapp_paint::Paint;

// card api-root-only: the painter contract and the image / local-recording inputs
// the prelude carries are root names (the prelude re-imports root names only).
pub use openapp_paint::{ImageSource, LocalPaintScope, Painter};

// Named widget-builder input: one umbrella path, also carried by prelude.
pub use openapp_paint::ParagraphDecorations;

// PDF configuration is owned by the shared painter backend.
pub use openapp_paint::pdf::{PdfError, PdfMetadata, PdfOptions, PdfReport};

/// Paint facade, local command recording and renderer-owned replay.
/// Paragraph construction accepts only the qualified recorder; receiving
/// frames expose no native canvas.
pub mod paint {
    // `PathBuilder` + `PathSegment` (K7 / Chip B1) join `Path` in the re-export
    // list so an umbrella-only consumer can BUILD an arbitrary (non-rect,
    // non-empty) shape and hand it to `Painter::fill_path` / `stroke_path`
    // WITHOUT dropping into raw Skia via `painter.skia_scope()`. openapp-paint
    // already re-exports the trio at its crate root
    // (`openapp-paint/src/lib.rs`: `pub use path::{Path, PathBuilder,
    // PathSegment};`); the umbrella previously forwarded only the opaque `Path`,
    // which left every arbitrary-shape fill forced through `skia_scope` (two
    // logged forced call sites in CoWriter). The feature-independent
    // `PathSegment` IR rides along so a consumer can pattern-match / construct
    // the segment vocabulary the builder accumulates.
    pub use openapp_paint::{
        paragraph_decoration_rects, set_image_cache_budget_bytes, EffectParams, IconInk,
        IconRendering, Image, ImageDecodeError, ImageHash, ImagePaint, ImageUrlError,
        LinearGradient, PaintError, Paragraph, ParagraphDecorationLine, ParagraphRecorder,
        ParagraphUnderline, Path, PathBuilder, PathSegment, RadialGradient, RecordedParagraph,
        Shadow, Stroke, StrokeCap, StrokeJoin,
    };
}

// ─── Text surface ────────────────────────────────────────────────────────────
//
// The `Paragraph` rendering contract lives in `openapp-paint` (re-exported via
// `paint::Paragraph` above); the concrete `LaidOutParagraph` shaper lives in
// `openapp-text` and is re-exported at the crate root. A `text` module name is
// not used here: the widget builder `text(content)` occupies that identifier in
// the umbrella's root namespace, and a collision would block prelude imports.
//
// The editing surface re-exported below: the text models and undo history
// (`EditHistory` / `TextError` / `TextModel` / `UndoableTextModel`), find and
// replace (`Findable` and the Replace All transaction), the text styling types
// (`TextStyle` / `TextDecoration`), the font collection an app installs through
// `WidgetApp::with_font_collection` (bundled faces via
// `FontCollection::register_font`, family aliases via `set_family_alias`), and
// the layout read-outs (`LineInfo`, `CaretPos`, `CharBox`). Paragraph layout
// for custom drawing is `TextLayoutEngine` with `ParagraphOptions`.
//
// Kept inside `openapp-text`: `RangedTextAx` (the widgets' accessibility
// bridge) and the free grapheme and hit-test helpers the widgets use (callers
// use `TextModel` traversal and the `LaidOutParagraph` methods instead).
pub use openapp_text::LaidOutParagraph;

#[doc(hidden)]
pub use openapp_text::{
    InlineObject, ObjectMeasureCache, ObjectParagraph, PlaceholderVerticalAlign, StyledLayoutItem,
};
/// Public construction of recordable paragraphs using the same installed fonts
/// and native layout engine as framework text. Direction is [`crate::LayoutDirection`].
/// Backend selection, shaping and recording remain owned by `openapp-text`.
pub use openapp_text::{ParagraphOptions, TextLayoutEngine};

// ─── App-wide font install ─────────────────────────────────────────────────
//
// `FontCollection` (the app builds one: `register_font` validated bundled faces +
// `set_family_alias` Word-family substitutions) is installed through
// `WidgetApp::with_font_collection` so every text tier shapes against the same
// faces and fallback chains.
pub use openapp_text::FontCollection;

/// Validated font face; decode once before registering in a FontCollection.
pub use openapp_text::{Font, GlyphPaint};

/// **Install an app-wide [`FontCollection`] consulted by every text
/// tier, for apps that build their widget tree outside
/// [`WidgetApp::new`](crate::WidgetApp::new).**
///
/// [`WidgetApp::with_font_collection`](crate::WidgetApp::with_font_collection)
/// is the door for the normal builder-chain shape. This free function is its
/// twin for a custom [`App`] impl that
/// constructs and inserts widgets itself and so never passes through the
/// umbrella constructor's builder — the same reason
/// [`install_default_factories`] is re-exported as a free function alongside
/// `WidgetApp::new`'s auto-install. One door per entry point.
///
/// Returns `true` iff the install took effect (`false` only when `fc` carries
/// nothing the shaper would consult). A late call — after the build has already
/// shaped text — is honoured: it bumps the measure memo's install generation so
/// the memo re-shapes against the newly-installed collection. Runs on the
/// calling (render) thread; the collection lives in that thread's process font
/// registry. Delegates to [`openapp_text::install_font_collection`].
pub fn install_font_collection(fc: &FontCollection) -> bool {
    openapp_text::install_font_collection(fc)
}

// ─── Phase 2 caret pipeline (P2.5) ─────────────────────────────────────────
//
// `Caret` / `CursorPos` per ARCH §9.3: the multi-cursor primitive every stock
// editor handle returns from `caret_signal()`. Its constructor and opaque model
// id (`TextModelId`) are editor plumbing, off the documented umbrella.
pub use openapp_text::{install_default_text_model_registry_factory, Caret, CursorPos};

// w5-141b1: the caret's affinity — `Caret` / `CursorPos` name these.
pub use openapp_text::{Affinity, CaretPlacement};

// ─── Phase 2 text model + history + findable + style surface (SA24) ────────
//
// All symbols below are already `pub` on `openapp-text`; SA24 only adds
// the umbrella `pub use` lines. See the rustdoc above on the
// `LaidOutParagraph` block for the kept-out list and reasons.
pub use openapp_text::{EditHistory, GapBuffer, TextError, TextModel, UndoableTextModel};

pub use openapp_text::TextStyle;
pub use openapp_text::{
    DocSearchSegment, DocSourceToken, SharedRichDocEdit, SharedRichDocModel, SharedTextEdit,
    SharedTextModel, TextChange, TextChangeKind, TextObservations, TextPublication, TextRevision,
    TextView,
};
pub use openapp_text::{FindMatch, FindParticipation, FindScope, Findable, ReplaceAllTransaction};

// `TextDecoration` is the ONE decoration enum: the cascaded
// `Styled::text_decoration` property, owned by `openapp-style`, and also the
// `TextStyle::decoration` shaping input (`openapp_text` re-exports it).
// `TextTransform` is the ONE display-only case-fold enum: the cascaded
// `Styled::text_transform` property, owned by `openapp-style`, which the
// editable widgets' `.text_transform(..)` also take. `TextTransformExt`
// (`openapp-text`) supplies its `transform.apply(s)`. `DisplayMap` /
// `DisplayFold` are the ONE model↔display offset map a surface that shows
// something other than its model (a case fold, a password mask) crosses — the
// map the four editors and `Text` use, for editors built on the umbrella.
// Dual+prelude — all five ride the `crate::{..}` entries in the glob below.
pub use openapp_style::{TextDecoration, TextTransform};

pub use openapp_text::{DisplayFold, DisplayMap, TextTransformExt};

// ─── Phase 4 P4.16 — DevTools (`--features devtools` gated) ────────────
//
// When the umbrella's `devtools` feature is OFF (release default), the
// `openapp-devtools` crate compiles to an empty rlib + no DevTools
// symbols are linked. Per the P4.16 INDEX Q2 RESOLUTION binding +
// `crates/openapp-devtools/tests/seam_p4_16_release_symbol_absence.rs`
// the structural witness pins the symbol-absence contract.
//
// When ON, `openapp::DevToolsSubscriber` / `openapp::install_devtools`
// / `openapp::open_devtools_window` / `openapp::signal_hotkey` /
// `openapp::take_hotkey_request` reach the user-facing surface via the
// umbrella alone — examples (`examples/counter --features devtools`)
// do not import `openapp-devtools` directly. Per the umbrella re-export
// discipline (P4.6-fix1 hot-fix 2026-05-17), these are NEW symbols
// only — none of them clash with existing re-exports above.
#[cfg(feature = "devtools")]
pub use openapp_devtools::{
    build_devtools_root_widget, devtools_opened_window_id, install_devtools, install_devtools_with,
    install_subscriber, installed_handle, open_devtools_window, signal_hotkey, take_hotkey_request,
    DevToolsConfig, DevToolsHotkey, DevToolsRoot, DevToolsSubscriber, DevToolsWindowId, OpenError,
    TraceFilter,
};

// Produced only by `DevToolsWindowId::hotkey_registration_status`, so it lives
// in the DevTools world.
#[cfg(feature = "devtools")]
pub use openapp_platform::HotkeyError;

// ─── Phase 5.0 Model/View surface (openapp-model, p5m) ─────────────────────
//
// CRATES.md Crate 19 specifies the umbrella re-exports the `openapp-model`
// surface (the `openapp-model` manifest edge has existed since Phase 0; the
// re-exports were never added — the SA25 umbrella-reachability defect class).
// The model layer is the collection-data substrate (MODEL_VIEW.md): the
// `ListModel` / `TableModel` / `TreeModel` trait tiers, their change enums +
// listener aliases, the RAII `Subscription`, the eight free implementations,
// view-side `Selection`, and the typed `CellValue` cell vocabulary.
//
// api-root-only: the table-row trait + its derive is `openapp::ModelRow` (renamed
// at the definition from `openapp_model::Row`, which collided with the layout
// `openapp::Row` from `openapp-widgets`). One `pub use` brings both namespaces
// (the trait and `#[derive(ModelRow)]`), the serde-style pairing.
pub use openapp_model::{
    EditCheckpoint, EditError, EditStatus, EditStore, EditTransaction, UndoCommand,
};
pub use openapp_model::{
    NavigationRequest, NavigationResolution, NavigationState, Navigator, RetainedPane,
    RetainedPanes, RetentionError,
};

pub use openapp_model::{
    CellKind, CellValue, ChainedListModel, CoalescingListModel, ColumnIdAny, ColumnSort,
    ColumnSpec, ColumnWidth, FilteredListModel, InsertChildError, KeyOrder, KeyedItems, ListChange,
    ListModel, MapTreeModel, MappedListModel, ModelChange, ModelChannels, ModelPublisher,
    ModelReactivity, ModelRow, MovableTreeModel, MoveRefused, NodeIdAny, Notifier, OrderSnapshot,
    Presence, RangeModel, RemoveSubtreeError, RowIndexError, RowsModel, Selection, SelectionMode,
    SetItemError, SortOrder, SortedListModel, Subscription, TableChange, TableModel, TreeChange,
    TreeModel, TreeNotifier, VecModel,
};

// Phase 7.7 GR1 — the sparse 2-D grid-model tier (the same umbrella-reachability
// completion the block above documents): the grid model `SparseGridModel`, the
// `GridChange` change value (the grid-tier sibling of `ListChange`), the
// `CellAddr` key +
// `CellContent` cell vocabulary + the model-minted `ContentId`, and the
// `CellRect`/`Span`/`MergeError` span-merge value types. These are the surface a
// `SheetView` (re-exported above) is constructed + addressed over, so an
// umbrella-only spreadsheet app builds one without naming `openapp-model`.
pub use openapp_model::{
    CellAddr, CellContent, CellRect, ContentId, GridChange, MergeError, Span, SparseGridModel,
};

/// Model/View through `openapp::` alone.
///
/// # A hand-written tree model, through `openapp::` alone
///
/// One [`TreeNotifier`] is the publisher behind both of
/// a model's channels: `reactivity()` (what the views track) and `subscribe`
/// (the deltas). Every committed change goes through `notify`, which feeds
/// both in one call. The same model value backs a [`Tree`] and a
/// [`ColumnView`]; implementing
/// [`MovableTreeModel`] makes a `reorderable` Tree
/// possible.
///
/// ```
/// use openapp::{
///     ModelChannels, ModelPublisher, MovableTreeModel, MoveRefused, NodeIdAny, Notifier, TreeChange,
///     TreeChildren, TreeModel, TreeNavigation, TreeNotifier,
/// };
///
/// /// Root 0 with the rows 1.. under it, in `order`.
/// struct Playlist {
///     titles: Vec<&'static str>,
///     order: Vec<u32>,
///     notifier: TreeNotifier,
/// }
///
/// // The one publisher both channels come from.
/// impl ModelPublisher for Playlist {
///     type Change = TreeChange;
///     fn notifier(&self) -> Notifier<TreeChange> {
///         self.notifier.clone()
///     }
/// }
///
/// impl TreeNavigation for Playlist {
///     type NodeId = u32;
///     fn root_untracked(&self) -> u32 {
///         0
///     }
///     fn child_slots_untracked(&self, node: u32) -> TreeChildren<u32> {
///         TreeChildren::dense(if node == 0 { self.order.clone() } else { Vec::new() })
///     }
/// }
///
/// impl TreeModel for Playlist {
///     type Item = &'static str;
///     fn parent_untracked(&self, node: u32) -> Option<u32> {
///         self.order.contains(&node).then_some(0)
///     }
///     fn item_untracked(&self, node: u32) -> Option<&'static str> {
///         node.checked_sub(1).and_then(|i| self.titles.get(i as usize).copied())
///     }
/// }
///
/// impl MovableTreeModel for Playlist {
///     // A refusal names its rule and publishes nothing.
///     fn move_node(&mut self, node: u32, parent: u32, index: usize) -> Result<(), MoveRefused> {
///         if node == 0 {
///             return Err(MoveRefused::Root);
///         }
///         let from = self.order.iter().position(|n| *n == node).ok_or(MoveRefused::UnknownNode)?;
///         if parent != 0 {
///             return Err(MoveRefused::UnknownParent);
///         }
///         if index >= self.order.len() {
///             return Err(MoveRefused::IndexPastEnd);
///         }
///         if from == index {
///             return Ok(()); // the slot it holds: publish nothing
///         }
///         self.order.remove(from);
///         self.order.insert(index, node);
///         self.notifier.notify(&TreeChange::Removed { parent: NodeIdAny::new(0u32), start: from, len: 1 });
///         self.notifier.notify(&TreeChange::Inserted { parent: NodeIdAny::new(0u32), start: index, len: 1 });
///         Ok(())
///     }
/// }
///
/// let mut list = Playlist { titles: vec!["a", "b", "c"], order: vec![1, 2, 3], notifier: TreeNotifier::new() };
/// let deltas = std::rc::Rc::new(std::cell::Cell::new(0));
/// let seen = std::rc::Rc::clone(&deltas);
/// let _sub = list.subscribe(move |_| seen.set(seen.get() + 1));
/// let before = list.reactivity().revision();
/// list.move_node(3, 0, 0).expect("3 → (0, 0) is a valid move");
/// assert_eq!(list.children(0), vec![3, 1, 2]);
/// assert_eq!(deltas.get(), 2, "Removed + Inserted reached the listener");
/// assert!(list.reactivity().revision() > before, "the views' tracked reads were invalidated");
/// assert_eq!(list.move_node(3, 0, 9), Err(MoveRefused::IndexPastEnd));
/// assert_eq!(deltas.get(), 2, "a refused move published nothing");
/// ```
#[doc(hidden)]
mod _model_tree_doctest_anchor {}

/// Common imports. Glob-importing this module pulls in the application
/// surface a typical OpenApp program needs: the [`App`] trait, the
/// window-config builder, the event vocabulary, the paint primitives,
/// the reactive primitives ([`Signal`] / [`derived`]), the
/// widget builders ([`button()`] / [`column()`] / [`row()`] / [`text()`] /
/// [`container()`] and the rest), the style surface ([`Style`] / [`FontWeight`]
/// / [`FontStyle`] alongside
/// [`divider_horizontal()`] / [`divider_vertical()`]), and
/// the text-editing surface ([`text_field()`] / [`TextField`] /
/// [`text_area()`] / [`TextArea`] / [`find_bar()`] / [`FindBar`] /
/// [`WidgetContextMenu`] / [`EditHistory`] / [`TextModel`] / [`Findable`]).
///
/// The prelude re-imports root names only (`Row` is the layout container; the
/// table-row trait and its derive are [`ModelRow`]).
///
/// The prelude is closed: every type a prelude function returns or takes,
/// every type a prelude builder or constructor takes as an argument, and every
/// type a variant of a prelude enum carries is itself in the prelude, so code
/// that starts from `use openapp::prelude::*;` can name what it is handed.
///
/// Commands are in the prelude as one whole: the action registry
/// ([`register_action`], [`scoped_action`], [`action_in`], [`run_action`] and
/// their window forms), the shortcut resolver ([`resolve_shortcut`],
/// [`command_entries_in`]) and every type they report ([`ShortcutResolution`],
/// [`ShortcutCandidate`], [`ShortcutDisposition`], [`ShortcutSource`],
/// [`ShortcutStatus`]).
///
/// The [`paint`] module comes along by name, not by content: its items are
/// written `paint::Stroke`, `paint::Path`, and so on. That includes the
/// [`paint::Paragraph`] trait, whose methods a [`LaidOutParagraph`] answers
/// (`intrinsic_size()` and the rest). The prelude does not bring the trait
/// into scope, so a file that calls those methods adds one line:
///
/// ```
/// use openapp::prelude::*;
/// use openapp::paint::Paragraph as _;
///
/// fn width(paragraph: &LaidOutParagraph) -> f32 {
///     paragraph.intrinsic_size().width
/// }
/// ```
pub mod prelude {
    // The closure of the prelude: the types the items below hand out or take.
    pub use crate::{
        identity, main_thread_proxy, number, paint, url_image_clear, url_image_evict,
        url_image_invalidate, url_image_state, Affinity, AxLiveRegion, BlockId, BytePos, Catalogs,
        CellDirection, CellPasteRefused, CharacterStyleBinding, Chart, ChartPalette, Child,
        ChildClip, ClipboardFormat, ClipboardPasteRefused, CodeArea, CodeAreaHandle, ColId,
        ColumnSpec, ColumnWidth, ComputedStyle, ContextMenuPolicy, CrossFade, CustomAxisFormat,
        Density, DocAddress, DocFieldLabels, DocNoteError, DocNoteId, DocNoteLayoutError,
        DocParagraphDefaultsBinding, DocPreparationError, DwellScale, Dynamic,
        FieldPreparationError, FindBarFactory, FocusArrival, FocusRing, FontCollection, ForEach,
        GlyphPaint, Grid, HotPatchEvent, InitialFocus, LaidOutParagraph, LayoutDirection,
        LineScale, MainThreadProxy, MenuBarFactory, MenuBarPresentation, ModalCloseNotice,
        ModelRow, MotionEasing, MotionScale, MouseButton, OverlayOrigin, PageRegionLayoutError,
        PaintCacheKey, PatternPaint, PdfError, PersistValue, Platform, RegionId, ResolvedBorder,
        ResolvedOutline, RichDocArea, RichStyle, RichTextAreaBuilder, RichTextFieldBuilder, RowId,
        ScrollPhase, SelectionAxis, Shading, SheetView, StyledSource, StyledString, SyncWriter,
        ThemeIntent, TranslationArgs, TreeDrop, TreeMove, TypedChart, UrlImageState, WashScale,
        WindowChrome, WindowKind,
    };

    // Commands, as one whole: the action registry, the shortcut resolver and
    // every type they report.
    pub use crate::{
        action_in, action_palette_items_keyed, action_palette_items_keyed_in, command_entries_in,
        register_action, registered_actions, registered_actions_in, resolve_shortcut, run_action,
        run_action_in, shortcut_help, unregister_action, unregister_action_in, CommandEntry,
        CommandIdentity, ShortcutCandidate, ShortcutDisposition, ShortcutSource, ShortcutStatus,
    };
    pub use crate::{content_panel, resource_content_status, ContentPanel, ContentStatus};
    pub use crate::{
        focus_first_invalid, form_validation_summary, DragOperation, DragOperations, DropContext,
        FieldTarget, FieldValidation, FormIssue, ValidationFocus, ValidationSeverity,
    };
    pub use crate::{
        persist_with, PersistError, PersistErrorKind, PersistenceBinding, WorkspaceCodec,
        WorkspaceError, WorkspaceErrorKind, WorkspaceRestore, WorkspaceState,
    };

    pub use crate::{
        document_close_dialog, Document, DocumentActions, DocumentCloseCoordinator,
        DocumentCloseLabels, DocumentCloseTarget, DocumentCodec, DocumentError, DocumentLeave,
        DocumentModel, DocumentOpenRequest, DocumentPhase, DocumentRecord, DocumentRecords,
        DocumentRecoveryStore, DocumentSession, DocumentState, DocumentWorkspace, FileDialog,
        LeaveIntent, LeaveResolution, NativeDocumentStorage, RecentDocuments, RichDocument,
        TextDocument,
    };
    pub use crate::{
        NavigationRequest, NavigationResolution, NavigationState, Navigator, RetainedPane,
        RetainedPanes, RetentionError,
    };

    pub use crate::{
        EditCheckpoint, EditError, EditStatus, EditStore, EditTransaction, UndoCommand,
    };

    pub use crate::{clone_capture, field};

    pub use crate::{
        node_graph, timeline_view, validate_graph, validate_timeline, GraphDocument, GraphEdge,
        GraphEdgeId, GraphEdit, GraphFragment, GraphNode, GraphNodeId, GraphObject, GraphPort,
        GraphPortId, GraphRules, NodeGraph, NodeGraphHandle, PortDirection, TimelineClip,
        TimelineClipId, TimelineDocument, TimelineDragMode, TimelineEdit, TimelineMarker,
        TimelineMarkerId, TimelineObject, TimelineTimebase, TimelineTrack, TimelineTrackId,
        TimelineView, TimelineViewHandle,
    };
    pub use crate::{
        print_preview, PageBodyBoundary, PageColumn, PageColumnRule, PageColumns, PageSetup,
        PrintPreview, PrintPreviewError, PrintPreviewHandle, RichDocPdfStyle,
    };
    pub use crate::{
        scene_toolbar, scene_view, ImageLoadState, ImageMetadata, ScenePixelUnit, SceneViewHandle,
        SceneViewMode, WidgetSceneNode,
    };
    pub use crate::{
        tree_grid, TableViewSource, TreeGrid, TreeGridCell, TreeGridError, TreeGridSource,
    };

    pub use crate::{announcement, app_asset, Announcement, AppAsset, AppAssetError, RovingFocus};
    pub use crate::{
        compare_lines, diff_view, local_tasks_supported, DiffComparison, DiffError, DiffHunk,
        DiffOptions, DiffPresentation, DiffRow, DiffState, DiffView, DiffViewHandle,
        DiffWhitespace, LineProjection, LineProjectionError, VerticalScrollLink,
    };
    pub use crate::{
        filter_builder, form_error_summary, form_field, keyed_form, matches_filter,
        property_inspector, validate_filter, EditorPreparation, EditorPreparationError,
        FilterBuilder, FilterBuilderHandle, FilterError, FilterField, FilterGroup, FilterLogic,
        FilterNode, FilterNodeId, FilterOperator, FilterRule, PrepareEditor, Property,
        PropertyError, PropertyErrorKind, PropertyInspector, PropertyValueState,
    };
    // Types the prelude's document, print-preview, filter and shortcut items name.
    pub use crate::{
        action_palette_in, shortcut_help_in, ActionPaletteItems, CellKind, DocumentIoError,
        DocumentIoErrorKind, DocumentRecoveryId, DocumentStorage, PdfFontPolicy, PdfMetadata,
        PdfOptions, RichDocPdfError, RichDocPdfSnapshot, ShortcutResolution,
    };
    // Tier 3: the state of Rust code hot patching (dual + prelude).
    pub use crate::{hot_call, hot_patch_status, HotPatchStatus};

    pub use crate::{
        AppColorRole, Appearance, ReactiveCells, ReactiveSheetModel, SheetCellAction,
        SheetCellActions, SheetCellPresentation, SheetContext, SheetContextTarget, SheetDirection,
        SheetEditSession, SheetInteractionPolicy, SheetJump, SheetModel, SheetMoveCommand,
        SheetMoveMode, SheetStep, SheetTextFit,
    };
    pub use crate::{BackdropMaterial, CompositionIsolation};
    pub use crate::{PasteDecision, PasteOutcome, PastePolicy, RejectedCell};

    pub use crate::SelfAlign;

    // api-foreign-types: inputs of REQUIRED constructors the w6-10 prelude
    // census now reaches to a fixed point (`MenuItem::predefined(MenuRole)`
    // behind `menu(Vec<MenuItem>)`, the `ThemeColor` / `ColorRole` inputs of
    // the styling builders, the `GeometryBounds` a popup viewport is placed in).
    pub use crate::{ColorRole, GeometryBounds, MenuRole, ThemeColor};

    // api-h2: the inputs of the constructors and setters that replaced struct and
    // variant literals (`Style::with_background` / `with_outline` / `with_shadow`,
    // `Decoration::new(.., DecorationKind)`, `DecorationKind::underline(.., UnderlineStyle)`,
    // the openapp-text run-style constructors), reached by the same fixed point.
    pub use crate::{
        AuthoredLanguages, Background, DecorationKind, KerningPolicy, Outline, ResolvedRunStyle,
    };

    pub use crate::{RunStyleFields, ScriptPosition, ShadowStyle, UnderlineStyle};

    // The inputs of the chart's axis-format constructors (main merge).
    pub use crate::{CurrencyCode, CurrencyOptions, CurrencyStyle, UnitOptions, UnitWidth};

    // w6-10: constructors and named fluent inputs, checked by source identity.
    pub use crate::{
        action_button, action_toggle, scoped_action, scoped_action_or_inert, ActionDef,
        ActionHandle, ActionId, ActionScopeExt, ScopedActionRefused,
    };

    pub use crate::AxisMetrics;
    pub use crate::BlockOverlayCtx;
    pub use crate::CellAddr;
    pub use crate::CellContent;
    pub use crate::CellValue;
    pub use crate::ChromeAnchor;
    pub use crate::ChromeZ;
    pub use crate::CollapsePriority;
    pub use crate::ParagraphDecorations;
    pub use crate::{CellRect, CellRef, OverflowWrap};

    // w6-05b3b: `SheetView::widget_cells` names the cell's data identity.
    pub use crate::ContentId;

    pub use crate::action_palette;
    pub use crate::badge;
    pub use crate::breadcrumb;
    pub use crate::code_area;
    pub use crate::date_time_picker;
    pub use crate::find_bar_surface;
    pub use crate::grid;
    pub use crate::image;
    pub use crate::menu;
    pub use crate::progress_spinner;
    pub use crate::rich_doc_area;
    pub use crate::rich_text_area;
    pub use crate::rich_text_area_bound;
    pub use crate::rich_text_field;
    pub use crate::rich_text_field_bound;
    pub use crate::sheet_view;
    pub use crate::slider;
    pub use crate::space;
    pub use crate::splitter;
    pub use crate::tree;
    pub use crate::Decoration;
    pub use crate::DocChromeLayer;
    pub use crate::DocEmbedRenderer;
    pub use crate::DocHoverReporter;
    pub use crate::DocMenuTarget;
    pub use crate::DocObjectRenderer;
    pub use crate::FileSystemService;
    pub use crate::Frozen;
    pub use crate::HighlightSpan;
    pub use crate::HoverReporter;
    pub use crate::IntoBackground;
    pub use crate::IntoShadowStyle;
    pub use crate::IntoThemeColor;
    pub use crate::Menu;
    pub use crate::MenuDef;
    pub use crate::MenuItem;
    pub use crate::Number;
    pub use crate::OutsideClickDelivery;
    pub use crate::PageChromeCtx;
    pub use crate::PopupFocus;
    pub use crate::PopupRegion;
    pub use crate::PresentationSettings;
    pub use crate::RichDocModel;
    pub use crate::Selection;
    pub use crate::Selection2D;
    pub use crate::SelectionMode;
    pub use crate::SparseGridModel;
    pub use crate::SpellCheckProvider;
    pub use crate::SpellCheckStore;
    pub use crate::SpellcheckConfig;
    pub use crate::StyleProps;
    pub use crate::StyledTextModel;
    pub use crate::SubmitFocus;
    pub use crate::SubmitKey;
    pub use crate::TableRow;
    pub use crate::TextKind;
    pub use crate::TypedDocEmbedRenderer;
    pub use crate::VerticalAlign;
    pub use crate::ViewportGestures;
    pub use crate::WidgetId;
    pub use crate::WindowHandle;
    pub use crate::{focus_requester, FocusRequester};
    pub use crate::{
        paint_item, paint_outline_ring, paint_resolved_surface, ItemState, ItemSurfaces,
        PseudoStateRead, PseudoStates, ResolvedSurface,
    };
    pub use crate::{CloseDecision, ClosePolicy};
    pub use crate::{ColumnSort, SortOrder};
    pub use crate::{DocFindMode, FindOptions};
    pub use crate::{ImageSource, LocalPaintScope};
    pub use crate::{MenuDefaults, MenuRequest, MenuTarget};
    pub use crate::{QuitDecision, QuitPolicy, QuitReason};
    pub use crate::{TreeChildren, TreeNavigation};

    pub use crate::FindBarStyles;
    pub use crate::{
        code_area_shared, rich_doc_area_shared, rich_text_area_shared, rich_text_field_shared,
        text_area_shared, SharedRichDocEdit, SharedRichDocModel, SharedTextEdit, SharedTextModel,
        TextChange, TextChangeKind, TextObservations,
    };
    pub use crate::{MountCtx, MountedCapabilitiesHandle, RepaintHandle};
    pub use crate::{TooltipDecl, TooltipTarget};

    pub use crate::{Color, ColorParseError, Paint, Painter};

    // Skia-raster-only (wasm compile-parity, 2026-07-21): exists in
    // openapp-paint only under its `skia` feature (umbrella default-on).
    // Phase 4.6 (P4.6.3) — `radio_group` / `RadioGroup` / the shared
    // `Orientation` enum (consumed by RadioGroup's `.orientation`, D6) join
    // the prelude alongside the existing controls surface so the
    // `widget-showcase` AP#11 production caller reaches them via
    // `use openapp::prelude::*;` alone. All NEW symbols — none clash.
    // Phase 4.6 (P4.6.4) — `switch` / `Switch` join the prelude alongside
    // the existing controls surface so the `widget-showcase` AP#11
    // production caller reaches them via `use openapp::prelude::*;` alone.
    // Both NEW symbols — neither clashes.
    // Phase 4.6 (P4.6.5) — `Slider` joins the prelude alongside the existing
    // controls surface so the `widget-showcase` AP#11 production caller
    // reaches it via `use openapp::prelude::*;` alone. It consumes the shared
    // `Orientation` (already in the prelude, D6). A NEW symbol — no clash.
    // Phase 4.6 (P4.6.6) — `ProgressBar` / `ProgressSpinner` join the prelude
    // alongside the existing controls surface so the `widget-showcase` AP#11
    // production caller (the Progress category) reaches them via
    // `use openapp::prelude::*;` alone. Both NEW symbols — neither clashes.
    pub use crate::{
        about_dialog, animated, avatar, button, checkbox, column, container, derived, dialog,
        divider, divider_horizontal, divider_vertical, find_bar, labeled, modal_dialog,
        radio_group, row, run_app, scroll_area, sidebar, spacer, switch, text, text_area,
        text_area_bound, text_field, text_field_bound, text_field_shared, text_run, text_spans,
        toggle_button, AboutDialog, AccessibilityPreferences, Animated, App, Avatar, AvatarShape,
        AvatarStatus, BoxConstraints, Button, ButtonVariant, Checkbox, ClickEvent, Column,
        Container, ContextMenuWrapper, CursorIcon, Dialog, DisplayFold, DisplayMap, Divider,
        DragGhost, DragPreview, DragSourceDecl, DropDecl, DropPlacement, DroppedFiles, Easing,
        EditHistory, EventCtx, EventResult, FindBar, FindBarBuilder, FindBarController, Findable,
        FontStyle, FontWeight, FormDialog, FormError, FormField, FormFieldKind, FormFields,
        GapBuffer, ImageFit, ImageWidget, KeyClaim, KeyEvent, Lerp, LinkTarget, Mapping,
        MappingValue, MaybeSignal, ModalDialog, NextWake, Orientation, PaintCtx, PlatformError,
        Point, ProgressBar, ProgressSpinner, RadioGroup, RebuildSlot, Rect, RefreshTarget,
        Renderable, ResolvedMapping, Row, ScrollArea, ScrollController, Sidebar, SidebarPosition,
        Signal, SignalScope, Size, SizeReporter, Slider, Spacer, Style, SubmitTarget, Switch, Text,
        TextAlign, TextArea, TextAreaBuilder, TextAreaHandle, TextDecoration, TextField,
        TextFieldBuilder, TextFieldHandle, TextModel, TextRun, TextStyle, TextTransform,
        TextTransformExt, Theme, ToggleButton, TruncationMode, UiEvent, UndoableTextModel,
        WhileBusy, Widget, WidgetApp, WidgetArena, WidgetContextMenu, WindowConfig, WindowId,
    };

    // Card `w7-11` — the one-value vocabulary of Checkbox / ProgressBar (the
    // values and the binding inputs their builders take).
    pub use crate::{CheckValue, Progress, ProgressValue, TriState};

    // Keyboard accelerator vocabulary — `Shortcut` + its `Modifiers` / `Key`
    // parts join the prelude beside the widget surface (the dual+prelude half of
    // Doctrine rule 9 — reachability is BOTH crates). All three were already at
    // the umbrella crate root (`pub use openapp_platform::{… Key, Modifiers,
    // Shortcut …}`) but ABSENT from the prelude, so `use openapp::prelude::*;`
    // reached `Button::shortcut(..)` yet could not NAME the `Shortcut` argument
    // it takes (`Shortcut::new(Modifiers::ACCELERATOR, Key::Character(..))`) —
    // the exact single-import paper-cut a feed-reader's Cmd+R hit. These
    // re-forward through `crate::` (where the top-level `pub use
    // openapp_platform::{…}` tier landed them). NEW to the prelude — none clash
    // (grep over this `prelude` module confirmed no prior `Key` / `Modifiers` /
    // `Shortcut` entry).
    pub use crate::{Key, Modifiers, Shortcut};

    // signals-v2 — `WeakSignal` joins the prelude beside `Signal`/
    // `SignalScope` (already in the list above) so an umbrella-only app
    // reaches the non-owning observer handle via `use openapp::prelude::*;`
    // alone (the prelude half of the dual+prelude discipline — the crate-root
    // re-export landed above). Re-forwarded through `crate::`. NEW — no clash.
    pub use crate::WeakSignal;

    // signals-v2 (findings N2 + P1) — the read-only handle tier + the memo
    // equality tier join the prelude beside `Signal` / `derived` (the prelude
    // half of the dual+prelude discipline; the crate-root re-export landed
    // above). `use openapp::prelude::*;` must reach: the type `derived(..)`
    // RETURNS (`ReadSignal`), the observer it downgrades to
    // (`WeakReadSignal`), the two traits the failed-bound diagnostic tells a
    // user to implement (`ReflexiveEq` / `MemoEq`), the two macros those impls
    // are written with (`reflexive_eq!` / `memo_eq_fields!`), and the
    // explicit-comparison escape hatch (`derived_with_eq`). Re-forwarded
    // through `crate::`. NEW — no clash.
    pub use crate::{
        derived_with_eq, memo_eq_fields, reflexive_eq, MemoEq, ReadSignal, ReflexiveEq,
        WeakReadSignal,
    };

    // Reactive computed-text shorthand (`text_fn` + the `text!` macro —
    // the macro namespace rides the `text` entry in the list above).
    pub use crate::text_fn;

    // MenuButton (79ea6f06a) — the in-chrome anchored command-menu trigger
    // joins the prelude beside the other widget surfaces so an umbrella-only
    // app reaches `menu_button(def)` / `MenuButton` via `use openapp::prelude::*;`
    // alone (the prelude half of Doctrine rule 9 — the crate-root re-export
    // landed above at the `pub use openapp_widgets::{menu_button, MenuButton};`
    // line). Re-forwarded through `crate::` (NOT `openapp_widgets::`) so the
    // dual-site discipline holds. Both NEW symbols — neither clashes with an
    // existing prelude entry.
    pub use crate::{menu_button, MenuButton};

    // Phase 4 P4.11 — the `CommandPalette<I>` Cmd+P fuzzy-find surface joins the
    // prelude beside the other command/menu widgets so an umbrella-only app
    // reaches `command_palette(visible)` / `CommandPalette` / `shortcut_palette`
    // / `PaletteBody` via `use openapp::prelude::*;` alone — the prelude half of
    // Doctrine rule 9 (reachability is BOTH crates). The crate-root re-export
    // landed above at the `pub use openapp_widgets::{command_palette,
    // shortcut_palette, CommandPalette, PaletteBody};` line, but the prelude
    // block OMITTED it — the one command/menu widget free fn that did NOT
    // resolve through the prelude glob while every sibling
    // (`menu_button` / `dropdown` / `wizard` / …) did. Re-forwarded through
    // `crate::` (NOT `openapp_widgets::`) so a crate-root-only add does NOT
    // reach the prelude (the dual-site discipline the umbrella seam pins). All
    // NEW symbols — none clash with an existing prelude entry.
    pub use crate::{command_palette, shortcut_palette, CommandPalette, PaletteBody};

    // `with_theme` C6 — the cascade scope + the openapp-style styling substrate
    // join the prelude beside the other widget surfaces so an umbrella-only app
    // reaches `with_theme(spec, child)` / `ThemeScope` / `Styleable` /
    // `StyleSlots` via `use openapp::prelude::*;` alone (the
    // prelude half of Doctrine rule 9 — the crate-root re-export landed above).
    // Re-forwarded through `crate::` (NOT `openapp_widgets::`) so the dual-site
    // discipline holds. All NEW symbols — none clashes with an existing entry.
    pub use crate::{with_theme, StyleSlots, Styleable, ThemeScope};

    // Card `w5-160` — the one accessibility door (`accessibility_label`,
    // `accessibility_role`, `accessibility_hidden`) is a trait's builders, so
    // an umbrella-only app reaches them via `use openapp::prelude::*;` alone
    // (the `Styleable` precedent). Re-forwarded through `crate::`.
    pub use crate::Accessible;

    // URL-open surface — `open_url` (the free convenience) + the `UrlService`
    // trait / `PlatformUrlService` alias / `NoopUrlService` fallback / external
    // `Url` type join the prelude beside the other platform surfaces so an
    // umbrella-only app reaches `open_url(article_url)?` via
    // `use openapp::prelude::*;` alone (the prelude half of Doctrine rule 9 —
    // the crate-root re-export + free fn landed above). Re-forwarded through
    // `crate::` (NOT `openapp_platform_services::`) so the dual-site discipline
    // holds. All NEW symbols — none clashes with an existing prelude entry.
    pub use crate::{open_url, NoopUrlService, PlatformUrlService, Url, UrlService};

    // Print surface — `print_pdf` (the free convenience) + the `PrintService`
    // trait / `PlatformPrintService` alias / `NoopPrintService` fallback +
    // `PrintOutcome` / `PrintFailure` join the prelude beside the URL surface so
    // an umbrella-only app reaches `print_pdf(bytes, window)` via
    // `use openapp::prelude::*;` alone (the prelude half of Doctrine rule 9 —
    // the crate-root re-export + free fn landed above). Re-forwarded through
    // `crate::` so the dual-site discipline holds. All NEW symbols — none
    // clashes with an existing prelude entry.
    pub use crate::{
        print_pdf, NoopPrintService, PlatformPrintService, PrintFailure, PrintOutcome, PrintService,
    };

    // P3.5.6 — `selectable_row` / `SelectableRow` (the selection row,
    // `Sidebar`'s natural companion) join the prelude beside the
    // other widget surfaces so an umbrella-only app reaches them via
    // `use openapp::prelude::*;` alone (the prelude half of Doctrine rule 9 —
    // the crate-root re-export landed above). Re-forwarded through `crate::`
    // (NOT `openapp_widgets::`) so the dual-site discipline holds. Both NEW
    // symbols — neither clashes with an existing prelude entry.
    pub use crate::{selectable_row, SelectableRow};

    // openapp-icons (Crate 24) — the bundled icon set joins the prelude as its
    // namespaced module so an umbrella-only app reaches
    // `icons::{shared_icon, owned_icon, svg_source, IconCategory}` via
    // `use openapp::prelude::*;` alone (the prelude half of Doctrine rule 9 —
    // the crate-root `pub use openapp_icons as icons;` landed above at the SA88
    // icon ledger). Re-forwarded through `crate::` (NOT `openapp_icons::`) so the
    // dual-site discipline holds. The MODULE is preluded, not its members:
    // `shared_icon` / `owned_icon` / `svg_source` are too generic for the root
    // glob — the `net`-style namespace keeps every glyph accessor under `icons::`.
    pub use crate::icons;

    // …plus the `OpenIcon` glyph enum FLAT — the ONE member safe to flatten (a
    // TYPE name, not one of the `icon`-colliding free fns) — so the headline
    // ergonomic `button("Refresh").icon(OpenIcon::Refresh)` resolves from
    // `use openapp::prelude::*;` alone (the widget `.icon(..)` builders take
    // `impl Into<openapp_paint::Icon>`, satisfied for `OpenIcon` by the
    // `From<OpenIcon>` impl in openapp-icons — no `owned_icon(..)` wrapper). A
    // NEW name — no clash with an existing prelude entry.
    pub use crate::OpenIcon;

    // Phase 7 (p7h-07, P3) — the render-backend election surface joins the
    // prelude, sibling to `WindowConfig`. These re-forward through `crate::`
    // (where the top-level `pub use openapp_platform::{…}` tier landed them),
    // so `use openapp::prelude::*; WindowConfig::default().backend(Backend::Softbuffer)`
    // — the CPU opt-out the `WindowConfig::backend` rustdoc advertises —
    // compiles for an example body that imports the prelude alone. NEW symbols
    // — none clash.
    pub use crate::{resolve_backend, Backend, DeviceHandle, ResolvedBackend};

    // Phase 4 (P4.10): Tree<N> widget (over the one `TreeModel`, card w6-07a).
    // Open Q3 RESOLUTION — `examples/file-explorer` is the AP#11
    // production caller; the prelude includes the Tree types so
    // user code (`examples/file-explorer/src/lib.rs`) can name
    // them via `use openapp::prelude::*;` alone.
    pub use crate::{Tree, TreeCell, TreeNode, TreeNodeId, TreeNodeModel, TreeNodeRow};

    // Phase 6.4 (p64-01, dual+prelude re-export) — the DockArea core surface
    // joins the prelude so a consumer reaches it via `use openapp::prelude::*;`
    // alone — the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella
    // top-level tier above AND here, the RadioGroup precedent). These re-forward
    // through `crate::`, NOT `openapp_widgets::`, so a top-level-only add does
    // NOT reach the prelude (the witness extracts this block body specifically to
    // defeat that false-GREEN). All NEW symbols — none clash (`Dialog`/`dialog`
    // carry no `Dock` token). p64-04 adds the persist delta `LayoutSnapshot` (the
    // serializable `DockLayout::to_snapshot()`/`restore()` round-trip value).
    pub use crate::{
        dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode, DockPanel, DockPanelId,
        DockRepairReport, LayoutSnapshot,
    };

    // STICKY-ON-SCROLL (v1, dual+prelude re-export) — the `Sticky` consumer
    // surface joins the prelude so a consumer reaches `sticky(child)` via
    // `use openapp::prelude::*;` alone (the PUBLIC-WIDGET both-tiers idiom —
    // re-exported from the umbrella top-level tier above AND here). These
    // re-forward through `crate::` (NOT `openapp_widgets::`). NEW symbols —
    // none clash.
    pub use crate::{sticky, Sticky, StickyEdge};

    // GAPS G95 (dual+prelude re-export) — the menu-bar tracking-session
    // enrolment scope joins the prelude so a consumer reaches
    // `menu_bar_group(band)` via `use openapp::prelude::*;` alone. Re-forwards
    // through `crate::` (NOT `openapp_widgets::`). NEW symbols — none clash.
    pub use crate::{menu_bar_group, MenuBarGroup};

    // Phase 6.4 (p64-05, dual+prelude re-export) — the `ColumnView` Miller-column
    // navigator joins the prelude so a consumer reaches it via
    // `use openapp::prelude::*;` alone — the PUBLIC-WIDGET both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here, the RadioGroup
    // precedent). These re-forward through `crate::`, NOT `openapp_widgets::`, so a
    // top-level-only add does NOT reach the prelude (the witness extracts this
    // block body specifically to defeat that false-GREEN). NEW symbols — none clash
    // (the vertical-flex `Column`/`column` carry no `ColumnView` token).
    pub use crate::{column_view, ColumnView};

    // Phase 6.4 (p64-08, dual+prelude re-export) — the `Wizard` multi-step flow
    // container + its `WizardPage` step value + the `wizard(current_step)` free
    // constructor join the prelude so a consumer reaches them via
    // `use openapp::prelude::*;` alone — the PUBLIC-WIDGET both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here, the
    // RadioGroup precedent). These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does NOT reach the prelude
    // (the witness extracts this block body specifically to defeat that
    // false-GREEN). All NEW symbols — none clash with a prior prelude re-export.
    pub use crate::{wizard, Wizard, WizardPage};

    // Phase 6.4 (p64-12, triple re-export) — the `InlineFilePicker` embedded
    // file-browser + its `inline_file_picker()` free fn join the prelude so a
    // consumer reaches them via `use openapp::prelude::*;` alone — the
    // PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level tier
    // above AND here, the RadioGroup precedent). These re-forward through
    // `crate::`, NOT `openapp_widgets::`, so a top-level-only add does NOT reach
    // the prelude (the witness extracts this block body specifically to defeat
    // that false-GREEN). Both NEW symbols — neither clashes (the `Tree`/`tree`
    // tokens carry no `InlineFilePicker` token).
    pub use crate::{inline_file_picker, InlineFilePicker, SelectionStatus};

    // Phase 6.4 (p64-09, dual+prelude re-export) — the `NotificationBanner`
    // page-level inline severity banner + its `notification_banner()` free fn
    // join the prelude so a consumer reaches them via `use openapp::prelude::*;`
    // alone (the PUBLIC-WIDGET both-tiers idiom — re-exported from the umbrella
    // top-level tier above AND here). The shared `Severity` level enum is ALSO
    // folded in HERE so `notification_banner("x").level(Severity::Warning)`
    // compiles after `use openapp::prelude::*;` — `Severity` already exists at
    // the umbrella TOP LEVEL (the P4.13 toolbar/badge block) but was absent from
    // the prelude glob; this is the one currently-top-level-only symbol promoted
    // into the prelude. These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does NOT reach the prelude
    // (the witness extracts this block body specifically to defeat that
    // false-GREEN). NEW symbols — none clash with a prior prelude re-export.
    pub use crate::{notification_banner, NotificationBanner, Severity};

    // Phase 6.4 (p64-10, dual+prelude re-export) — the `SplashScreen` chromeless
    // startup-window builder + its `splash_screen()` free fn + the dismissable
    // `SplashHandle` join the prelude so a consumer reaches them via
    // `use openapp::prelude::*;` alone (the PUBLIC-WIDGET both-tiers idiom —
    // re-exported from the umbrella top-level tier above AND here). These
    // re-forward through `crate::`, NOT `openapp_widgets::`, so a top-level-only
    // add does NOT reach the prelude (the witness extracts this block body
    // specifically to defeat that false-GREEN). All NEW symbols — none clash
    // with a prior prelude re-export.
    pub use crate::{splash_screen, SplashHandle, SplashScreen};

    // Phase 6.4 (p64-17, dual+prelude re-export) — the `TooltipOverlay`
    // ordinary widget presenter joins the prelude. The app facade mounts the
    // presenter in the selected window; consumers reach it via
    // `use openapp::prelude::*;` alone (the PUBLIC-WIDGET both-tiers idiom —
    // re-exported from the umbrella top-level tier above AND here). It
    // re-forwards through `crate::`, NOT `openapp_widgets::`, so a
    // top-level-only add does NOT reach the prelude.
    pub use crate::TooltipOverlay;

    // Phase 6.3 (p63-04) — TimePicker H/M/S wraparound field selector
    // (WIDGETS.md §A.1.4 v0.1 ship). Surfaces the `time_picker` free fn + the
    // `TimePicker` builder type + the bound `Time` value type in the prelude so
    // a consumer reaches them via `use openapp::prelude::*;` alone — the
    // PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // tier above AND here, the RadioGroup precedent). These re-forward through
    // `crate::`, NOT `openapp_widgets::`, so a top-level-only add does not reach
    // the prelude. All NEW symbols — none clash (`TimerHandle` carries `Time`
    // only as a substring, a distinct token).
    pub use crate::{time_picker, Time, TimePicker};

    // Phase 6.3 (p63-10) — `FontPicker` (the self-managing font-family picker
    // wrapping `Combobox<String>`) + the `font_picker()` free fn join the
    // prelude, so a consumer reaches them via `use openapp::prelude::*;` alone —
    // the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // tier above AND here). These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does not reach the prelude.
    // Both NEW symbols — neither clashes.
    pub use crate::{font_picker, FontPicker};

    // Phase 6.3 (p63-08) — `RangeSlider` (the two-handle min/max range selector)
    // + the `range_slider()` free fn join the prelude beside the single-value
    // `Slider`, so a consumer reaches them via `use openapp::prelude::*;` alone —
    // the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // tier above AND here, the RadioGroup precedent). These re-forward through
    // `crate::`, NOT `openapp_widgets::`, so a top-level-only add does not reach
    // the prelude. Both NEW symbols — neither clashes.
    pub use crate::{range_slider, RangeHandle, RangeSlider};

    // Phase 6.3 (p63-12) — `Dial` (the rotary value control = a `Slider` in
    // polar coordinates) + the `dial()` free fn join the prelude beside the
    // single-value `Slider`, so a consumer reaches them via
    // `use openapp::prelude::*;` alone — the PUBLIC-WIDGET both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here, the
    // RadioGroup precedent). These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does not reach the prelude.
    // Both NEW symbols — neither clashes (`Dialog`/`dialog` carry the substring
    // only, never as a whole token).
    pub use crate::{dial, Dial};

    // Phase 6.3 (p63-07) — `ColorPicker` (the HSV color picker over a
    // caller-owned `Signal<Color>`) + the `color_picker()` free fn join the
    // prelude, so a consumer reaches them via `use openapp::prelude::*;` alone —
    // the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // tier above AND here). These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does not reach the prelude.
    // Both NEW symbols — neither clashes. G9/G6 (UI-parity) — `ColorWell` (the
    // compact swatch + popup variant) + `color_well()` join the same prelude
    // re-export.
    pub use crate::{color_picker, color_well, ColorPicker, ColorWell};

    // Phase 6.3 (p63-13) — `LcdDisplay` (the seven-segment numeric readout) + the
    // `lcd_display()` free fn join the prelude, so a consumer reaches them via
    // `use openapp::prelude::*;` alone — the PUBLIC-WIDGET both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here). These
    // re-forward through `crate::`, NOT `openapp_widgets::`, so a top-level-only
    // add does not reach the prelude. Both NEW symbols — neither clashes.
    pub use crate::{lcd_display, LcdDisplay};

    // Phase 6.3 (p63-02) — `CalendarView` (the self-painting month-grid
    // day-selection control) + the `calendar_view()` free fn + the bound
    // `CalendarDate` value type join the prelude, so a consumer reaches them via
    // `use openapp::prelude::*;` alone — the PUBLIC-WIDGET both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here, the
    // RadioGroup precedent). These re-forward through `crate::`, NOT
    // `openapp_widgets::`, so a top-level-only add does not reach the prelude.
    // All NEW symbols — none clash.
    pub use crate::{calendar_view, CalendarDate, CalendarView};

    // Phase 6.3 (p63-03) — `DatePicker` (the closed trigger field hosting a
    // `CalendarView` in a live popup) + the `date_picker()` free fn join the
    // prelude, so a consumer reaches them via `use openapp::prelude::*;` alone.
    // Re-forwarded through `crate::` (NOT `openapp_widgets::`), so a
    // top-level-only add does not reach the prelude (the dual+prelude discipline
    // the umbrella seam pins). All NEW symbols — none clash.
    pub use crate::{date_picker, DatePicker};

    // Phase 6.3 (p63-05) — `DateTimePicker` (the self-managing composite hosting
    // one `DatePicker` + one `TimePicker` over a single combined
    // `Signal<DateTime>`) + the combined `DateTime` value type join the prelude
    // (the `date_time_picker()` free fn rides the roster line above), so a consumer reaches them via
    // `use openapp::prelude::*;` alone. Re-forwarded through `crate::` (NOT
    // `openapp_widgets::`), so a top-level-only add does not reach the prelude
    // (the dual+prelude discipline the umbrella seam pins). The widgets-crate
    // `DateTime` is the civil family's (heat 2 / U6-1) — none clash.
    pub use crate::{DateTime, DateTimePicker};

    // Phase 6.3 (p63-14) — the physics-spring animation primitive: the
    // `spring()` builder + the `SpringConfig` type join the prelude beside the
    // existing `animated`/`Easing` animation surface, so a consumer reaches
    // them via `use openapp::prelude::*;` alone — the both-tiers idiom
    // (re-exported from the umbrella top-level tier above AND here). These
    // re-forward through `crate::`, NOT `openapp_widget::`, so a top-level-only
    // add does not reach the prelude. The `Easing::Spring` variant rides the
    // existing `Easing` prelude export. Both NEW symbols — neither clashes.
    pub use crate::{spring, SpringConfig};

    // Phase 4 (P4.2): scene-graph primitives — `SceneNode` extension
    // trait + `SceneView<N>` host widget. Reach for these to compose
    // a 2D scene-graph under a viewport (pan + zoom) transform.
    // The trait surface (`PaintCtx`,
    // `EventCtx`, `BoxConstraints`, `Affine`) is also surfaced here
    // so user crates implementing custom `SceneNode` impls can name
    // every parameter type without reaching for `openapp_widget`
    // directly.
    // HOT-FIX 2026-05-17: BoxConstraints, EventCtx,
    // PaintCtx are already in the prelude above (lines
    // 559-565) — listing them again triggers E0252 duplicate-import
    // errors. Trimmed to only the NEW P4.2 symbols here.
    // `ScrollAction` / `ZoomCurve` are the `ViewportGestures` setter inputs (the
    // config is `#[non_exhaustive]` with builders).
    pub use crate::{
        Affine, SceneNode, SceneNodeId, SceneNodeSemantics, SceneView, ScrollAction, Viewport,
        Zoom, ZoomBounds, ZoomCurve,
    };

    // P4.12 — Toast queue (window-level transient notifications).
    // Surfaces the Toast widget public types in the prelude so
    // `examples/todo` (the AP#11 production caller) can write
    // `use openapp::prelude::*;` and call `Toast::info(...).show()` /
    // `install_thread_local_queue(...)` without naming
    // `openapp::Toast::...` explicitly. Per the third-trip silent-
    // rebase guard, these are NEW symbols only — none clash with
    // existing prelude entries (`Toast`, `ToastQueue`,
    // `ToastShowError`, `install_thread_local_queue`).
    pub use crate::{
        install_thread_local_queue, toast, Toast, ToastPosition, ToastQueue, ToastShowError,
    };

    // P4.15 — Breadcrumb + DisclosureGroup + Combobox (Wave D
    // second-batch widgets). Surfaces the public types in the
    // prelude so `examples/file-explorer` (Breadcrumb AP#11
    // production caller) and `examples/todo` (DisclosureGroup +
    // Combobox AP#11 callers) can write `use openapp::prelude::*;`
    // and reach the widgets without naming `openapp::Breadcrumb`
    // explicitly. Per the third-trip silent-rebase guard, all
    // symbols are NEW additions — none clash.
    // **P4.24 Appendix A.1-A.3 — DELETE pass.** Pre-P4.24 the free-fn
    // shorthands `breadcrumb` / `combobox` / `disclosure_group` were
    // re-exported here too; they were deleted per
    // `docs/build/phase4/p4-24-ap11-production-caller-real-wiring.md`
    // Appendix A (zero in-workspace callers — consumers use `::new(...)`
    // directly). (SUPERSEDED for `disclosure_group` by A3-13 / owner ruling
    // #7 — restored in the dual+prelude block near the ChipGroup fold.) The `combobox` shorthand is RESTORED as part of the
    // WIDGETS.md §41 v0.1 builder surface (§41 documents the free fn +
    // `.options(..)` builder as the canonical construction idiom);
    // `MatchScore` rides along (the §41 match-ranking type consumed by
    // `Combobox::matcher` / `Combobox::option_renderer`).
    pub use crate::{
        combobox, Breadcrumb, BreadcrumbSeparator, ChevronPosition, Combobox, DisclosureGroup,
        DragPayload, MatchScore, SegmentDrop,
    };

    // Phase 6.2 (p62-01) — TabPanel selection-driven tab container (WIDGETS.md
    // §27). Surfaces the `tab_panel` free fn + the `TabPanel` / `TabPosition`
    // types in the prelude so the `widget-showcase` AP#11 production caller (the
    // Tabs category) reaches them via `use openapp::prelude::*;` alone — the
    // PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // block above AND here). All NEW symbols — none clash. Tear-off wave
    // (WIDGETS.md §A.1.7): `TabTearPayload<T>` + `TabTearToken` ride along.
    pub use crate::{
        kanban_board, KanbanBoard, KanbanBoardHandle, KanbanCard, KanbanCardId, KanbanColumn,
        KanbanColumnId, KanbanDocument, KanbanMove,
    };
    pub use crate::{
        multi_select, token_field, TokenField, TokenFieldError, TokenFieldHandle, TokenOption,
    };
    pub use crate::{
        pivot_view, project_schedule, resolve_schedule_local, scheduler_view, CivilTimeZone,
        LocalResolution, PivotAggregate, PivotCell, PivotColumn, PivotColumnKey, PivotError,
        PivotField, PivotLimits, PivotMeasure, PivotModel, PivotRow, PivotSpec, PivotStatus,
        PivotView, PivotViewHandle, ScheduleCoverage, ScheduleDocument, ScheduleDraft,
        ScheduleEdit, ScheduleEvent, ScheduleEventId, ScheduleFold, ScheduleMode,
        ScheduleProjection, ScheduleRange, ScheduleSegment, ScheduleWindow, SchedulerView,
        SchedulerViewHandle, ZoneDay, ZoneError, ZoneInstant,
    };
    pub use crate::{tab_panel, TabPanel, TabPosition, TabTearPayload, TabTearToken};
    pub use crate::{
        PivotColumnId, PivotFieldId, PivotFieldValue, PivotFields, PivotMeasureId, PivotNodeId,
    };

    // Phase 6.2 (p62-03) — Dropdown closed-list selector (WIDGETS.md §12).
    // Surfaces the `dropdown` free fn + the `Dropdown` type in
    // the prelude so callers reach them via `use openapp::prelude::*;` alone —
    // the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella
    // top-level block above AND here). All NEW symbols — none clash.
    pub use crate::{dropdown, Dropdown};

    // Phase 6.2 (p62-04) — GroupBox titled bordered grouping container
    // (WIDGETS.md §A.1.6). Surfaces the `group_box` free fn + the `GroupBox`
    // type in the prelude so callers reach them via `use openapp::prelude::*;`
    // alone — the PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella
    // top-level block above AND here). All NEW symbols — none clash.
    pub use crate::{group_box, GroupBox};

    // Form — two-column label/field layout
    // (WIDGETS.md §A.1.6). Surfaces the `form` free fn + the `Form` type in the
    // prelude so callers reach them via `use openapp::prelude::*;` alone — the
    // PUBLIC-WIDGET both-tiers idiom (re-exported from the umbrella top-level
    // block above AND here). The bare `form`/`Form` tokens are distinct from the
    // existing `FormDialog`/`FormField`/... entries — none clash.
    pub use crate::{form, Form};

    // Async runtime seam (ARCH §13.2/§13.3; async-audit-fix 2026-06-10,
    // deficiency A2). The §13.2 user surface joins the prelude per
    // CRATES.md Crate 10's prelude spec (`Spawner, spawn_local,
    // spawn_blocking, main_thread_post`). All NEW symbols — none clash
    // with existing prelude entries (silent-rebase regression-class
    // pre-check: grep over this module returned no occurrences).
    pub use crate::{main_thread_post, Spawner};
    // Phase 5.0 (p5m) — the Model/View trait tiers + the two free
    // implementations an app names first (CRATES.md:2156's prelude list).
    // All NEW symbols — none clash (the model `Row` trait is deliberately
    // NOT here — `Row` in this prelude is the layout container; the
    // table-row trait + derive is the root `openapp::ModelRow`). Card w6-07a: the
    // move extension and the one publisher a hand-written tree model owns.
    // Card w6-13a: `ModelChannels` provides every model's `reactivity()` /
    // `subscribe()`, so concrete-type call sites reach them through the prelude;
    // `ModelPublisher` is the one method a hand-written model implements.
    // `KeyedItems` and `MapTreeModel` are the keyed list and the stock tree
    // model, named first the same way `VecModel` and `RowsModel` are.
    pub use crate::{
        KeyedItems, ListModel, MapTreeModel, ModelChannels, ModelPublisher, MovableTreeModel,
        RowsModel, TableModel, TreeModel, TreeNotifier, VecModel,
    };

    // P4.14.5 (deficiency D3 close) — the reactive-primitive prelude gap.
    // `Signal` / `SignalScope` / `derived` were already in the prelude
    // (above); `effect` / `EffectHandle` were on the umbrella root but
    // NOT the prelude, and `SignalSetFallback` was on neither. Per ARCH
    // §4.2/§4.4 the `.set()` write path on a non-`Debug` / generic-`T`
    // signal resolves only with `SignalSetFallback` in scope, and §4.4's
    // canonical `use openapp::prelude::*;` example must make that
    // resolve — so the trait joins the prelude. `effect` / `EffectHandle`
    // join alongside (the side-effect registration primitive + its
    // disposal handle belong in the common-imports surface next to
    // `derived`). All NEW prelude symbols — none clash with existing
    // prelude entries (grep over this module confirmed no occurrence).
    pub use crate::{
        effect, guarded_effect, AggregateBinding, AggregateEdit, AggregateValue, EditSession,
        EditSessionError, EffectHandle, Event, EventSubscription, SignalBinding, SignalEdit,
        SignalSetFallback, ValueEdit,
    };

    // The app-lifetime pair beside `effect` / `guarded_effect` (above).
    pub use crate::{guarded_root_effect, root_effect};

    // Phase 5.3 — the `dynamic` (p5-3-06) single-child type-
    // switch + the `for_each` (p5-3-09) keyed reactive-LIST constructor join the
    // prelude alongside the reactive primitives (`Signal` / `derived` / `effect`)
    // so app code reaches both reactive entry points via `use openapp::prelude::*;`
    // alone (the umbrella-only-import discipline the Phase-4.6 / P4.14.5 / p5i18n-17
    // prelude additions all follow). All NEW symbols — none clash with an existing
    // prelude entry (grep over this `prelude` module confirmed no prior occurrence
    // of any of them). The returned nodes (`Dynamic<K>` / `ForEach<K>`) are
    // reachable unqualified through the crate-root re-exports above but are
    // intentionally NOT prelude-globbed — app code names only the fns.
    pub use crate::{dynamic, for_each};

    // P3 — the `reorderable_column` drag-to-reorder list constructor + its
    // `ReorderableColumn<K>` builder join the prelude alongside the keyed
    // reactive-list `for_each` so app code reaches the drag-to-reorder list via
    // `use openapp::prelude::*;` alone (the PUBLIC-WIDGET both-tiers idiom —
    // re-exported from the umbrella crate-root tier above AND here; Doctrine
    // rule 9, reachability is BOTH crates). These re-forward through `crate::`
    // (NOT `openapp_widgets::`), so a crate-root-only add does NOT reach the
    // prelude (the sibling reachability witness's `..._through_prelude` fn pins
    // this half independently). Both NEW symbols — neither clashes with an
    // existing prelude entry (grep over this `prelude` module confirmed no
    // prior occurrence of `reorderable_column` / `ReorderableColumn`).
    pub use crate::{reorderable_column, ReorderableColumn};

    // CARD-7 — the P5.3 model-view family (`ListView` / `TableView` /
    // `VirtualList` + their lowercase constructors), the §68 `SplitButton`
    // toolbar split-control, and the Phase 6.6 `CustomPaint` closure-painting
    // leaf join the prelude alongside their crate-root re-exports above (the
    // PUBLIC-WIDGET both-tiers idiom — the `ColumnView` / `reorderable_column`
    // precedent; reachability is BOTH crates). These re-forward through
    // `crate::` (NOT `openapp_widgets::`), so a crate-root-only add does NOT
    // silently reach the prelude. All NEW symbols — none clashes with an
    // existing prelude entry (grep over this `prelude` module confirmed no prior
    // `list_view` / `table_view` / `virtual_list` / `split_button` /
    // `custom_paint` occurrence; the vertical-flex `column` and the
    // `ReorderableColumn` above carry none of these tokens).
    pub use crate::{
        custom_paint, list_view, split_button, table_view, virtual_list, CustomPaint, ListView,
        SplitButton, TableView, VirtualList,
    };

    // `popup_when` — the command-openable focus-scoped modal host joins the
    // prelude alongside the other reactive subtree entry points so app code
    // reaches it via `use openapp::prelude::*;` alone.
    // PopupWhen is a named input of `within`, so the reachability census
    // requires the type.
    pub use crate::{popup_when, PopupWhen};

    // Phase 5.8 (p58-09b) — the `crossfade` / `crossfade_from` cross-fade
    // constructors join the prelude alongside the other reactive subtree-swap
    // entry points (`dynamic`) so app code reaches the
    // cross-fade builders via `use openapp::prelude::*;` alone (the
    // umbrella-only-import discipline every prior reactive prelude addition
    // follows). The returned `CrossFade<K>` node is reachable unqualified
    // through the crate-root re-export above but is intentionally NOT
    // prelude-globbed — app code names only the fns, exactly as `Dynamic<K>` /
    // `ForEach<K>` are treated. NEW symbols — neither clashes with an existing
    // prelude entry (grep over this `prelude` module confirmed no prior
    // occurrence of `crossfade` / `crossfade_from`).
    pub use crate::{crossfade, crossfade_from};

    // Phase 5.6 (RS-4) — the ambient `window_size()` / `size_class()` reactive
    // accessors + the `SizeClass` breakpoint enum join the prelude alongside the
    // reactive primitives (`Signal` / `derived` / `dynamic` / `for_each`) so app
    // code reaches the responsive-layout entry point via `use openapp::prelude::*;`
    // alone (the umbrella-only-import discipline every Phase-4.6 / P4.14.5 /
    // Phase-5.3 / p5i18n-17 prelude addition follows). This is the prelude half of
    // Doctrine rule 9 (reachability is BOTH crates) — the half the Phase-5.5 timer
    // facility omitted (**now FIXED by phase6.1 p61-05 — see the timer-surface
    // prelude re-export immediately below, which folds `interval` /
    // `IntervalHandle` into the prelude alongside the new `timeout` / `debounce`
    // / `TimerHandle`**). All NEW prelude symbols — none clash with an existing
    // prelude entry (grep over this `prelude` module confirmed no prior occurrence
    // of `window_size` / `size_class` / `SizeClass`).
    pub use crate::{size_class, window_size, SizeClass};

    // Phase 6.1 (p61-05 / B4) — the synchronous timer surface joins the
    // prelude so app code reaches the timer entry points via
    // `use openapp::prelude::*;` alone (the umbrella-only-import discipline
    // every prior reactive prelude addition follows). This is the prelude
    // half of Doctrine rule 9 (reachability is BOTH crates) — the half the
    // Phase-5.5 timer facility OMITTED (the `window_size` block above flags
    // it as VIOLATED). p61-05 closes it: the repeating `interval` /
    // `IntervalHandle` are folded in here alongside the NEW one-shot
    // `timeout` / cancel-on-drop `TimerHandle` and the trailing `debounce`
    // combinator. All NEW prelude symbols — none clash with an existing
    // prelude entry (grep over this `prelude` module confirmed no prior
    // occurrence of `interval` / `IntervalHandle` / `timeout` / `debounce` /
    // `TimerHandle`).
    pub use crate::{debounce, interval, timeout, IntervalHandle, TimerHandle};

    // Phase 5.3 (p5-3-12) — the `show` (Leptos `<Show>`) / `suspend` (Leptos
    // `<Suspense>`) async/Suspense SUGAR over `dynamic` join the prelude so app
    // code reaches both common reactive-swap idioms via `use openapp::prelude::*;`
    // alone (the same umbrella-only-import discipline `dynamic` / `for_each`
    // follow). `SuspenseState` joins too — an app constructs a
    // `Signal<SuspenseState<T>>` to call `suspend`, so the enum must be reachable
    // from the prelude. All NEW prelude symbols — none clash with an existing
    // prelude entry (grep over this `prelude` module confirmed no prior occurrence
    // of `show` / `suspend` / `SuspenseState`).
    //
    // Application async work always has an explicit scope owner.
    pub use crate::{
        collection_view, infinite_scroll, infinite_scroll_with, CollectionView, InfiniteScroll,
        ItemRetention, Page, PageAdmissionError, PageError, PageLimits, PageReceipt, PageRequest,
        PageRetention, PageSide, PageTicket, PagedCollection, PagedListModel, ScrollableContent,
    };
    pub use crate::{loadable, show, suspend, Loadable, SuspenseState};
    pub use crate::{scoped_mutation, MutationScopeExt, MutationState, ScopedMutation};
    pub use crate::{scoped_resource, ResourceScopeExt, ScopedResource};
    pub use crate::{
        scoped_task, scoped_task_with_completion, ProgressDelivery, ProgressSendError,
        ProgressSender, ScopedTask, TaskPhase, TaskScopeExt, TaskState,
    };
    pub use crate::{EditableForm, FormDraft, FormErrorTarget};
    // Phase 6.1 (p61-08 / B2b) — `persist_signal` (the killer Preferences
    // primitive: binds an app-owned `Signal` to on-disk `Preferences` and
    // debounced-flushes `.set()` back) joins the prelude beside the reactive
    // surface so app code reaches it via `use openapp::prelude::*;` alone (the
    // umbrella-only-import discipline every prior reactive prelude addition
    // follows). `set_current_app_id` / `with_app_id` (the ambient-app-id seam
    // `persist_signal` reads, primed at runtime install via
    // `WidgetApp::with_app_id`) join too so an app can prime the id from the
    // prelude. All NEW prelude symbols — none clash with an existing prelude entry
    // (grep over this `prelude` module confirmed no prior occurrence of
    // `persisted_signal` / `set_current_app_id` / `with_app_id`).
    pub use crate::{persist_signal, set_current_app_id, with_app_id, PersistEncode};

    // Phase 5.0-i18n (p5i18n-17 / C8) — the canonical i18n user surface joins
    // the prelude so app code reaches it through `use openapp::prelude::*;`
    // alone (I18N.md §2; the umbrella-only-import discipline). `tr` is the
    // `#[proc_macro]` `tr!` re-exported at the crate root by the explicit
    // `pub use openapp_i18n::{tr, …}` list above — re-exporting it here makes it
    // nameable unqualified after the prelude glob. `Locale` is the geo-homed
    // carrier (Q1); `LocaleService` / `install_locale_service` are the
    // active-locale service + its install slot; `Translator` /
    // `FluentTranslator` / `install_translator` are the translation seam +
    // its reference backend. All NEW symbols — none clash with existing
    // prelude entries (silent-rebase pre-check: `grep` over this `prelude`
    // module returned no prior occurrence of any of them; in particular the
    // pre-p5i18n widgets `Locale` stand-in was never in this prelude).
    pub use crate::{
        install_locale_service, install_translator, tr, FluentTranslator, Locale, LocaleService,
        Translator,
    };

    // SA88 (weather-app Tier-1) — the prelude half of Doctrine rule 9
    // (reachability is BOTH crates). Every Tier-1 symbol the SA88 root block
    // above adds joins the prelude here so an app reaches the whole surface via
    // `use openapp::prelude::*;` alone (the umbrella-only-import discipline). These
    // re-forward through `crate::`, NOT the sub-crates, so a root-only add does
    // NOT silently reach the prelude (the umbrella-seam witness extracts this body
    // to defeat that false-GREEN). This block ALSO folds in the symbols the
    // weather-app flagged as already-at-the-umbrella-ROOT but ABSENT from the
    // prelude: `Insets` (geo), `segmented_control` / `Segment` / `SegmentedControl`
    // (P4.14), the `Popup` family (`Popup` / `PopupAnchor` /
    // `PopupDismissReason`, P4.3), and `LocalBoxFuture` (async §13.2). All NEW
    // prelude symbols — none clash with an existing prelude entry (silent-rebase
    // pre-check: grep over this `prelude` module found no prior occurrence of any
    // of them; in particular the umbrella `Icon` now means the DISPLAY widget per
    // the SA88 `Icon as TrayIcon` rename, so there is no `Icon` prelude clash with
    // the macOS tray icon).
    // `Sizable` (the per-widget `.width()`/`.height()`/min/max sizing trait,
    // card A3) is folded in here too: it lived only at the umbrella ROOT, so
    // `use openapp::prelude::*;` alone left `container().width(240.0)` failing at
    // method resolution with no hint the trait import was missing — the exact
    // silent-failure the prelude exists to prevent.
    // `SplitView` / `split_view` (P4.7.9a-0) join alongside their G4
    // umbrella-root fold-in (2026-07-06): the two-region split was unreachable
    // from the umbrella entirely, so both tiers gain the symbols together per
    // the dual+prelude discipline. The three PART kinds (`SurfaceStyle` /
    // `InkSurfaceStyle` / `HairlineStyle`, hairline-parts) ride here too: they
    // are the argument types of every `<part>_style(..)` builder.
    // `GridTrack` joins the prelude beside its `AlignItems`/`JustifyContent`
    // layout-enum siblings (the dual+prelude discipline — the crate-root
    // re-export landed above): an umbrella-only app reaches the `Grid` builder
    // INPUT type via `use openapp::prelude::*;` alone, so `grid().columns(vec![
    // GridTrack::Px(50.0), …])` compiles from the prelude.
    // CARD-7 dual+prelude completion: `ControlSize` rides beside its
    // `segmented_control` / `Segment` / `SegmentedControl` siblings (so
    // `segmented_control(sig).size(ControlSize::Large)` compiles from the
    // prelude), and `Pct` rides beside `Dimension` / `Sizable` (so the
    // `container().width(40.pct())` postfix sugar resolves from the prelude —
    // the same silent method-resolution gap the `Sizable` fold-in closes).
    // G103(b) — the four token-ramp types join the prelude beside their pairing
    // partner `ThemeSpec` (both crate-root re-exported above): an app writing
    // `use openapp::prelude::*;` must reach `SpacingScale` to build the argument
    // for `ThemeSpec::with_spacing(..)`. Dual+prelude (Doctrine rule 9).
    // `defaults` stays crate-root only,
    // matching the sibling `palette` colour module.
    pub use crate::{
        icon, segmented_control, spacer_of, stack, AlignItems, Alignment, Border, BorderStyle,
        CancelFlag, CancelHandle, ContentInsets, ControlSize, Dimension, DiscStyle, EditorInkStyle,
        FillStyle, GridTrack, GutterStyle, HairlineStyle, Icon, IconError, IconPosition,
        InkFillStyle, InkStateStyle, InkSurfaceStyle, Insets, JustifyContent, LabelStyle,
        LocalBoxFuture, PaintIcon, Pct, Popup, PopupAnchor, PopupDismissReason, PopupOptions,
        Preferences, RectEdge, RingStyle, ScrollThumb, Segment, SegmentedControl, Sizable,
        Splitter, Stack, Styled, SurfaceStyle, ThemeSpec,
    };

    pub use crate::{
        ElevationScale, FontSize, IntoFontSize, IntoRadius, IntoSpacingInsets, Radius, RadiusScale,
        RadiusStep, Spacing, SpacingInsets, SpacingScale, SpacingStep, TypeScale, TypeStep,
    };

    // w5-14c — a declared bar's builder inputs (`.scrollbar(ScrollbarKind,
    // ScrollbarMode)`) and the part holder a scrolling widget stores for
    // `.track_part` / `.thumb_part` (dual+prelude).
    pub use crate::{ScrollbarKind, ScrollbarMode, SurfaceChrome};

    // Chart heat: the kind constructors and every named builder input
    // (dual+prelude).
    pub use crate::{
        bar_chart, line_chart, pie_chart, scatter_chart, sparkline, AxisFormat, ChartAxis,
        ChartPoint, ChartState, HiddenSeries, IntoRows, LegendPlacement, PointKey, SerialEpoch,
        SeriesKey, SeriesKind, Trendline, TrendlineSpec, XValue,
    };

    // The serial-date axis's inputs (`AxisFormat::serial_date(DateStyle,
    // SerialEpoch)`): the date style is a root name and joins the chart inputs here.
    pub use crate::DateStyle;

    // Launch-widgets heat, lane A: the search field (dual+prelude).
    pub use crate::{search_field, SearchField};

    // Launch-widgets heat, lane D: the popover and its side (dual+prelude).
    pub use crate::{popover, Popover, PopoverSide};

    // Launch-widgets heat, lane B: alert / confirm and the confirm's answer
    // (dual+prelude).
    pub use crate::{alert, confirm, Alert, Confirm, ConfirmAnswer};

    // One tray door on every host (hunt U5-8, card api-host-neutral).
    pub use crate::{PlatformTrayService, TrayConfig, TrayIcon, TrayService};

    // P4.13/P4.14 prelude completion — the Badge/Toolbar (P4.13) and Chip/Number
    // (P4.14) families were added to the umbrella ROOT but never got their
    // prelude companion: the pre-Doctrine-rule-9 sweep predated the enforced
    // dual+prelude discipline, and SA88 later rescued only the sibling
    // SegmentedControl trio from the SAME P4.14 block — leaving Chip/Number and
    // the whole P4.13 Badge block visibly arbitrary omissions. Folding them in
    // here restores 'reachability is BOTH crates'. `WidgetBadge` is the
    // load-bearing case: its `.badge(...)` extension method silently fails
    // method-resolution without the trait in scope (identical rationale to the
    // `Sizable` fold-in above). Zero NEW public API — every symbol here is
    // already `pub use`d at the umbrella root (P4.13 + P4.14 blocks); this is a
    // re-export VIEW only, so it cannot widen the semver commitment the root
    // already pins. `Number` stays root-only by choice (a bound whose blanket
    // impls auto-resolve, so `number_field(sig)` needs it only for a rare
    // user-written `<T: Number>` annotation, which gives a clear compiler hint).
    pub use crate::{
        chip, number_field, toolbar, Badge, BadgePosition, BadgedWidget, Chip, ChipGroup,
        ChipVariant, NumberBinding, NumberField, NumberInputError, NumberInputErrorKind,
        NumberInputPolicy, Toolbar, WidgetBadge,
    };

    // A3-13 / OWNER RULING #7 — the dual+prelude discipline for the four
    // restored free fns (`chip_group` / `disclosure_group` / `form_dialog` /
    // `progress_bar`), re-exported at the crate root just above their types.
    // Their TYPES (`ChipGroup`, `DisclosureGroup`, `FormDialog`, `ProgressBar`)
    // are already in the prelude; only the free-fn halves were missing, which
    // is what left them unreachable from an umbrella-only example.
    pub use crate::{chip_group, disclosure_group, form_dialog, progress_bar};

    // Reachability-sweep fold (dual+prelude, Doctrine rule 9) — the widget
    // escape-hatch surface that the P0.13 layering rule left unreachable joins
    // the prelude beside its crate-root re-export (the `pub use openapp_widget::{
    // …interception + forced-widget types… }` block near the umbrella top).
    // Re-forwarded through `crate::` (NOT `openapp_widget::`) so the dual-site
    // discipline holds. Groups: the ARCH §5.5 event-interception surface
    // (`EventFilter` + `ModifierMatch` + `InterceptorHandle`), the typed `WidgetHandle` those APIs take, the a11y
    // node vocabulary the public `Widget::accessibility` override forces
    // (`AccessibilityNode` + `AxRole` + `AxState` + `AxNumeric`), the
    // `ModalControl` the `Widget::as_modal_control` override forces, and the
    // `PaintTarget` `PaintCtx::target` field type. All NEW — none clash with a
    // prior prelude re-export.
    pub use crate::{
        AccessibilityNode, AxNumeric, AxOrientation, AxRole, AxState, AxToggle, CaretView,
        EventFilter, InterceptorHandle, LayoutStyle, ModalControl, ModifierMatch, PaintTarget,
        SolvedChild, WidgetHandle,
    };

    // §13.3 awaitable worker-offload bridge joins the async prelude group
    // (beside `spawn_local` / `spawn_blocking` / `main_thread_post`): `unblock`
    // hands a `Send` closure to the blocking pool and resolves on the main
    // thread; `unblock_cancellable` is the `CancelFlag`-cooperative form. Both
    // re-forward through `crate::`. NEW — neither clashes.
    pub use crate::{unblock, unblock_cancellable};
}

/// Compiled homes of the `openapp_widget::reactive` rustdoc examples that use the
/// umbrella crate (`use openapp::prelude::*`). `openapp-widget` has no dev-dependency
/// on `openapp`, so those examples are `ignore` there and compile here instead.
///
/// ```no_run
/// use openapp::prelude::*;
/// let key = Signal::new(0i32);
/// // Force the wrapper to hug even around a fill-intent child. (`Signal<T>` is
/// // an owning handle, not `Copy`, so each `move` closure takes its own clone.)
/// let _pinned = dynamic(key.clone(), (), |_, _| container()).flex_grow(0.0);
/// // …or give it a definite extent (CSZ-1 also zeroes its grow):
/// let _sized  = dynamic(key.clone(), (), |_, _| container()).width(Dimension::Px(200.0));
/// // …or force it to span the parent on both axes regardless of child:
/// let _filled = dynamic(key, (), |_, _| container()).fill();
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = dynamic(
///     tab, (),
///     |t: &Tab, _| match t {
///         Tab::Home => container(),
///         Tab::Settings => container(),
///     },
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = dynamic(tab, (), |t: &Tab, _| match t {
///     Tab::Home => container(),
///     Tab::Settings => container(),
/// });
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// // The view's node-lifetime controller — one instance for the node's life.
/// struct Editor {
///     draft: Signal<String>,
///     dirty: Signal<bool>,
/// }
///
/// let selected = Signal::new(0_usize);
/// let _view = dynamic(
///     selected.clone(),
///     Editor { draft: Signal::new(String::new()), dirty: Signal::new(false) },
///     |&idx: &usize, s: &Editor| {
///         // SEED — see "Seeding per key change" below.
///         s.draft.set(format!("record {idx}"));
///         s.dirty.set(false);
///         // …build the editor UI over `s.draft` / `s.dirty`…
///         container()
///     },
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// struct Editor { draft: Signal<String> }
///
/// let selected = Signal::new(0_usize);
/// let _view = dynamic(
///     selected,
///     Editor { draft: Signal::new(String::new()) },
///     |&idx: &usize, s: &Editor| {
///         s.draft.set(format!("record {idx}"));
///         container()
///     },
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
/// # use openapp::{MenuDef, MenuItem, PopupAnchor};
/// # #[derive(Clone, PartialEq)] struct Grid;
/// # impl Grid { fn new(_: Signal<bool>) -> Self { Grid } }
/// # impl Renderable for Grid {
/// #   fn paint(&self, _: &mut PaintCtx<'_>, _: openapp::space::Rect<openapp::space::Committed>) {}
/// # }
/// # impl Widget for Grid {
/// #   fn style_properties(&self) -> Option<&openapp::StyleProps> { None }
/// # }
/// let open = Signal::new(false);
///
/// // A MENU COMMAND opens it — impossible with `mount_popup` (no `EventCtx`).
/// // (`Signal<T>` is an owning handle, not `Copy` — clone per capture.)
/// let activated = openapp::Event::new();
/// let _subscription = activated.subscribe({
///     let open = open.clone();
///     move |_id: &openapp::ActionId| open.set(true)
/// });
/// let _item = MenuItem::item("Insert Table…", None, "app.insert-table", activated);
///
/// // The host lives once in the root tree; `open.set(true)` mounts the modal.
/// let _root = column()
///     .child(popup_when(open.clone(), move || Grid::new(open.clone())));
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = crossfade(
///     move || tab.get(),
///     |t: &Tab| match t {
///         Tab::Home => container(),
///         Tab::Settings => container(),
///     },
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = crossfade_from(tab, |t: &Tab| match t {
///     Tab::Home => container(),
///     Tab::Settings => container(),
/// });
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone)]
/// struct RowItem { id: u64 }
///
/// let rows = Signal::new(vec![RowItem { id: 1 }, RowItem { id: 2 }]);
///
/// // ✓ SANCTIONED — `expanded` is this ROW's state, minted once for key `r.id`.
/// //   `view` is not re-run while the key survives, so the row keeps whatever
/// //   the user did to it across every later collection change.
/// let _list = for_each(
///     move || rows.get(),
///     |r: &RowItem| r.id,
///     |_r: &RowItem| {
///         let expanded = Signal::new(false);
///         selectable_row(container()).selected(expanded)
///     },
/// );
/// ```
///
/// ```no_run
///    use openapp::prelude::*;
///
///    #[derive(Clone)]
///    struct RowItem { id: u64 }
///
///    let rows = Signal::new(vec![RowItem { id: 1 }]);
///    let sel = Signal::new(Some(1_u64));
///
///    // ✓ FINE at HEAD — the derived rides the row widget, so it lives exactly
///    //   as long as the row: the diff's teardown drops the row, which drops
///    //   the handle, which retires the derived.
///    let _list = for_each(
///        move || rows.get(),
///        |r: &RowItem| r.id,
///        move |r: &RowItem| {
///            // HOIST THE CAPTURES. `view` is an `Fn`, and `Signal<T>` is an
///            // owning handle with NO `Copy` impl — reading `sel` straight out
///            // of the inner `move` closure is E0507. Copy the id out of the
///            // borrowed item for the same reason in reverse: a `move` closure
///            // that captured `r` would borrow `&RowItem` and could not be
///            // `'static` (E0521).
///            let id = r.id;
///            let sel = sel.clone();
///            selectable_row(container()).selected(derived(move || sel.get() == Some(id)))
///        },
///    );
/// ```
///
/// ```no_run
///    use openapp::prelude::*;
///
///    // ✓ ALSO GOOD, and the choice when the state must SURVIVE a remove/re-add:
///    //   the row OWNS its reactive cell; the view only READS it (cloning the
///    //   handle — `Signal<T>` is not `Copy`).
///    #[derive(Clone)]
///    struct RowItem { id: u64, selected: Signal<bool> }
///
///    // NOTE the constructor. `Signal::new` bounds its payload `T: Send`
///    // exactly so a value cannot own a handle, and `Signal<T>` is `!Send` — so
///    // a collection signal whose ITEMS carry cells does not typecheck through
///    // `Signal::new`. `Signal::new_shared_payload` is the one greppable
///    // spelling that permits it (and the one that accepts the payload-carried
///    // cycle risk); this is the `examples/todo` `TodoItem.done` shape.
///    let rows = Signal::new_shared_payload(
///        vec![RowItem { id: 1, selected: Signal::new(false) }],
///    );
///    let _list = for_each(
///        move || rows.get(),
///        |r: &RowItem| r.id,
///        |r: &RowItem| selectable_row(container()).selected(r.selected.clone()),
///    );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone)]
/// struct Todo { id: u64, text: String }
///
/// let todos = Signal::new(vec![Todo { id: 1, text: "buy milk".into() }]);
/// let _list = for_each(
///     move || todos.get(),
///     |t: &Todo| t.id,
///     |_t: &Todo| container(),
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// let visible = Signal::new(true);
/// let _view = show(move || visible.get(), || container());
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Profile {
///     name: String,
/// }
///
/// let state = Signal::new(SuspenseState::<Profile>::Loading);
/// let _view = suspend(state, || container(), |_p: &Profile| container());
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Profile {
///     name: String,
/// }
///
/// let state = Signal::new(Loadable::<Profile, String>::Idle);
/// let _view = loadable(
///     state,
///     || container(),
///     || container(),
///     |_p: &Profile| container(), // reloading: render the prior value (+ veil)
///     |_p: &Profile| container(),
///     |_e: &String| container(),
/// );
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
///
/// // Track source reads separately from asynchronous work; the scope owns it.
/// let owner = SignalScope::new();
/// let res = owner.resource(|| (), |()| async { Ok::<_, String>(42u32) });
/// // A UI callback can re-run the fetch (mints a fresh generation):
/// res.refresh();
/// // The reactive read subscribes the calling effect, the way `Signal::get` does:
/// let _state: Loadable<u32, String> = res.state_signal().get();
/// ```
///
/// ```no_run
/// use openapp::prelude::*;
/// // The ambient app id is primed by `WidgetApp::with_app_id("com.example.weather")`.
/// let units = Signal::new("C".to_string());
/// persist_signal("units", &units);
/// units.set("F".to_string()); // debounced-flushed to disk; survives the next launch.
/// ```
#[doc(hidden)]
mod _reactive_examples_doctest_anchor {}

/// Shared structural tree navigation, independent of borrowed or owned payloads.
/// See [`TreeNavigation`] for ordered and sparse child access.
pub use openapp_model::{TreeChildren, TreeNavigation};

// w6-10: signature reachability, checked transitively by the source graph.
pub use openapp_a11y::AxGrid;

pub use openapp_a11y::AxGridRow;
pub use openapp_a11y::AxLiveRegion;
pub use openapp_a11y::AxTextPosition;
pub use openapp_a11y::AxValueAction;
pub use openapp_a11y::{
    AxTextContent, AxTextHeading, AxTextSurface, AxTextSurfaceTarget, AxTextSurfaces,
};
pub use openapp_geo::BoxInsets;
pub use openapp_geo::HorizontalKey;
pub use openapp_geo::ParseLocaleError;
pub use openapp_geo::Platform;
pub use openapp_grid::engine::AxisMetrics;
pub use openapp_grid::engine::Frozen;
pub use openapp_grid::engine::Selection2D;
pub use openapp_layout::FlexDirection;

pub use openapp_paint::PaintCacheKey;
pub use openapp_paint::StrokePattern;
pub use openapp_paint::TextKind;
pub use openapp_paint::{BackdropMaterial, CompositionIsolation};

// The headless-harness vocabulary: only the `App` hooks that exist under the
// test-support feature name these types, so they live in that world too. The
// user-implementable `App` an app writes in a normal build carries none of them.
#[cfg(feature = "__test-support")]
pub use openapp_platform::{
    AxGesture, AxHit, AxPressRefused, AxPublishedActions, AxTarget, DispatchedEvent, FrameDebt,
    FrameReport, HeadlessAnswer, HeadlessAxDemand, HitEntry, HitLayer, MainThreadNotifier,
};

pub use openapp_platform::ClipboardPasteRefused;
pub use openapp_platform::PointerFacts;
pub use openapp_platform::{QuitDecision, QuitPolicy, QuitReason};

// A window's close veto (WindowConfig::close_policy), asked on every user close.
pub use openapp_platform::{CloseDecision, ClosePolicy};

pub use openapp_platform::WindowKind;
pub use openapp_platform_services::FsEntry;
pub use openapp_platform_services::FsWatch;
pub use openapp_platform_services::ServiceBackendKind;
pub use openapp_scene::ViewportGestures;
pub use openapp_style::Density;
pub use openapp_style::FocusRing;

// api-plumbing-drop: `#[doc(hidden)]` at its definition (theme-file readers and
// token audits); kept reachable for `Theme::TOKENS`, hidden here as there.
#[doc(hidden)]
pub use openapp_style::TokenDesc;

pub use openapp_text::CaretPos;
pub use openapp_text::CharBox;
pub use openapp_text::LineInfo;
pub use openapp_text::ScriptPosition;

// A36 — the paragraph base direction is the root `LayoutDirection`
// (`TextStyle::direction`).
pub use openapp_trace::SpanId;

pub use openapp_text::spellcheck::SpellDocTag;
pub use openapp_trace::Trace;
pub use openapp_trace::TraceKind;
pub use openapp_trace::{TraceOrigin, TraceRecord};
pub use openapp_widget::{AxAction, AxActionDeclarations, AxActionTable, AxActionTarget};
pub use openapp_widgets::{
    badge, breadcrumb, date_time_picker, image, menu, progress_spinner, slider,
};

// api-deref-removal: the one menu-bar presentation door's argument
// (`WidgetApp::menu_bar_presentation`). The framework sets the menu policy from
// the presentation; apps cannot.
// api-frame-key-menu-closure: `Custom` takes a `MenuBarFactory` closure handle
// (`MenuBarFactory::new(|def, window| ..)`), so apps name it.
pub use openapp_widget::{MenuBarFactory, MenuBarPresentation};

// api-deref-removal: `ThemeIntent` rides `WindowConfig::theme`, so it is the platform's type now.
pub use openapp_platform::ThemeIntent;

// Card `w6-05b3a` — the two-axis item geometry `ItemGeometry::Grid` carries.
pub use openapp_widget::{GridAxis, GridGeometry, GridKeys, GridSpan, GridSpans, ItemGeometry};

pub use openapp_widget::EditorMount;
pub use openapp_widget::{ChildClip, ContentFloor, DeadlineRequest};
pub use openapp_widget::{FloorAxes, FloorNode, OverlayKind};
pub use openapp_widget::{ItemPointer, ItemPointerState, RowKeys};

// api-plumbing-drop: `#[doc(hidden)]` at its definition; named by
// `WidgetArena::findable_registry` (a production find-bar reader), so kept, hidden as there.
#[doc(hidden)]
pub use openapp_widget::FindableRegistry;

// Framework plumbing named only by doors hidden as above (`EventCtx::new`,
// `PaintCtx`'s bounds door, `FindableRegistry`, `EditorMount::ime`): kept
// nameable for the workspace, hidden as those doors are.
#[doc(hidden)]
pub use openapp_widget::{
    DispatchEffects, FindableId, ImeBinding, InterceptionStack, WidgetBounds,
};

pub use openapp_widget::{FocusArrival, GeometryBinding, GeometryUnbind};

// App code moves keyboard focus through a requester taken in a window's body.
pub use openapp_widget::{focus_requester, FocusRequester};

pub use openapp_widget::{GridChildPlacement, GridEditControl, GridTrackContribution};

// `LayoutStyle` (also carried by the deleted module) is exported once, in the
// `Sizable` block above.
pub use openapp_widget::{ItemHost, LoanRefused};

pub use openapp_widget::PersistValue;
pub use openapp_widget::PopupFocus;
pub use openapp_widget::PreparedGeometry;
pub use openapp_widget::{MountBound, MountedNode, NodeState, OwnSize};
pub use openapp_widget::{StructuralChildPlacement, StructuralPlacement};

// api-plumbing-drop: `TextModelToken` is `#[doc(hidden)]` at its definition; named by
// `TextModelId`, so kept, hidden as there.
#[doc(hidden)]
pub use openapp_widget::TextModelToken;

// api-plumbing-drop: `TextModelId` has no public constructor; it is named only by
// the `#[doc(hidden)]` editor plumbing `Caret::new` / `Caret::model_id`, so it
// stays reachable for them and hidden as they are.
#[doc(hidden)]
pub use openapp_text::TextModelId;

pub use openapp_widget::Visibility;

// Transitive signature dependencies of the exports above.
pub use openapp_a11y::AxTextRun;

pub use openapp_platform::ClipboardFormat;
pub use openapp_platform_services::FsEvent;
pub use openapp_scene::ScrollAction;
pub use openapp_scene::ZoomCurve;

// api-plumbing-drop: `#[doc(hidden)]` at its definition; hidden here as there.
#[doc(hidden)]
pub use openapp_style::TokenKind;

pub use openapp_trace::FieldValue;
pub use openapp_trace::OwnedFieldValue;
// The spreadsheet cell cursor: the axis a selection last spanned and the four
// arrow steps (`openapp::grid` is the layout fn, not a module).
pub use openapp_grid::engine::{CellDirection, SelectionAxis};

// A36 — the a11y wire
// vocabulary stays in its zero-dependency leaf; an app sets a run's direction
// from the one reading direction through the bridge's door.
pub use openapp_widget::AxTextRunDirection;

pub use openapp_platform_services::LauncherEntry;
pub use openapp_platform_services::NoopTrayService;
pub use openapp_platform_services::PowerService;
pub use openapp_platform_services::PowerState;
pub use openapp_platform_services::TrayButton;
pub use openapp_platform_services::TrayClick;
pub use openapp_platform_services::TrayClickKind;
pub use openapp_platform_services::TrayHandle;

/// Real-loop quit probe capabilities, available only to explicit __test-support clients.
#[cfg(feature = "__test-support")]
pub mod native_quit_probe {
    #[cfg(target_os = "macos")]
    pub use openapp_platform::app::terminate_appkit_for_test;
    pub use openapp_platform::app::{
        deliver_native_quit_for_test, deliver_session_end_for_test, deliver_session_query_for_test,
        run_app_pumped_with_hook,
    };
}

/// Related widget accessibility outputs captured in one publication.
pub use openapp_widget::{AxSourceChild, WidgetAccessibilitySnapshot};

/// Typed native same-document PDF annotation destination.
pub use openapp_paint::PdfDestination;

/// The app is `!Send` by design: it owns the per-window widget arenas and signal scope of the UI thread.
/// The pin is a doctest pair: the first block names the type and compiles; the
/// second asks for `Send` and must not compile.
///
/// ```
/// fn named(_: Option<&openapp::WidgetApp>) {}
/// ```
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<openapp::WidgetApp>();
/// ```
#[allow(dead_code)]
mod auto_traits_not_send_widget_app {}

// Native source casing policy; application editorial/locale choice stays external.
pub use openapp_text::{DocCaseEdit, DocCasePolicy};

/// Accepted native original embed box; application chrome consumes this receipt.
pub use openapp_widgets::DocEmbedGeometry;

/// Read-only native Find query validation, separate from match count.
pub use openapp_platform::FindQueryStatus;

/// Portable application identity and native-string admission.
pub use openapp_platform::identity;
/// Ambient identity shared with native services.
pub use openapp_platform_services::app_identity;
/// Drain queued secondary launches on the reactive UI thread.
pub use openapp_platform_services::pump_secondary_launches;
pub use openapp_text::{is_hard_break, position_through_splice};
/// Whole-edit byte-budget refusal feedback from native editor views.
pub use openapp_widgets::TextInputRefusal;

/// Application-facing native UI tests over the existing headless runtime.
#[cfg(all(feature = "ui-testing", not(target_arch = "wasm32")))]
pub mod testing;

// Isolated component fixtures over the ordinary application runtime.
mod preview;
pub use preview::Preview;
// Composed staged forms and typed query editing.
pub use openapp_widgets::{
    filter_builder, form_error_summary, form_field, keyed_form, matches_filter, property_inspector,
    validate_filter, EditorPreparation, EditorPreparationError, FilterBuilder, FilterBuilderHandle,
    FilterError, FilterField, FilterGroup, FilterLogic, FilterNode, FilterNodeId, FilterOperator,
    FilterRule, PrepareEditor, Property, PropertyError, PropertyErrorKind, PropertyInspector,
    PropertyValueState,
};

// Shared line comparison and composed read-only diff editor.
pub use openapp_async::local_tasks_supported;
pub use openapp_text::{
    compare_lines, DiffComparison, DiffError, DiffHunk, DiffOptions, DiffRow, DiffWhitespace,
    LineProjection, LineProjectionError,
};
pub use openapp_widget::VerticalScrollLink;
pub use openapp_widgets::{diff_view, DiffPresentation, DiffState, DiffView, DiffViewHandle};

/// Integer-time timeline and typed node graph editors.
pub use openapp_widgets::{
    node_graph, timeline_view, validate_graph, validate_timeline, GraphDocument, GraphEdge,
    GraphEdgeId, GraphEdit, GraphFragment, GraphNode, GraphNodeId, GraphObject, GraphPort,
    GraphPortId, GraphRules, NodeGraph, NodeGraphHandle, PortDirection, TimelineClip,
    TimelineClipId, TimelineDocument, TimelineDragMode, TimelineEdit, TimelineMarker,
    TimelineMarkerId, TimelineObject, TimelineTimebase, TimelineTrack, TimelineTrackId,
    TimelineView, TimelineViewHandle,
};

/// Optional native viewing controls and read-only Image source metadata.
pub use openapp_widgets::{scene_toolbar, ImageLoadState, ImageMetadata};

pub use openapp_widgets::{
    tree_grid, TableViewSource, TreeGrid, TreeGridCell, TreeGridError, TreeGridSource,
};

pub use openapp_widgets::{print_preview, PrintPreview, PrintPreviewError, PrintPreviewHandle};

pub use openapp_model::{
    DocumentError, DocumentLeave, DocumentModel, DocumentPhase, DocumentSave, DocumentSession,
    DocumentState, LeaveIntent, LeaveResolution,
};
pub use openapp_platform_services::{
    DocumentIoError, DocumentIoErrorKind, DocumentRecovery, DocumentRecoveryEntry,
    DocumentRecoveryId, DocumentRecoveryStore, DocumentStorage, DocumentWriteLease,
    DocumentWriteOutcome, NativeDocumentStorage, RecentDocuments,
};
pub use openapp_text::{TextDocument, TextSavepoint};
// Retained document save, close and recovery workflows.
mod document;
pub use document::{Document, DocumentActions, DocumentCodec, DocumentId, DocumentRecords};

pub use openapp_widgets::{RichDocument, RichDocumentSavepoint};

pub use document::{
    DocumentCloseCoordinator, DocumentCloseItem, DocumentClosePrompt, DocumentCloseTarget,
    DocumentView,
};

pub use document::{DocumentClosePolicies, DocumentOpenRequest, DocumentRecord, DocumentWorkspace};

pub use document::{document_close_dialog, DocumentCloseLabels};

// Read-only field validation presentation and existing mount-bound navigation.
pub use openapp_widgets::{
    focus_first_invalid, form_validation_summary, FieldTarget, FieldValidation, FormIssue,
    ValidationFocus, ValidationSeverity,
};

mod workspace_state;
pub use openapp_widget::{persist_with, PersistError, PersistErrorKind, PersistenceBinding};
pub use workspace_state::{
    WorkspaceCodec, WorkspaceError, WorkspaceErrorKind, WorkspaceRestore, WorkspaceState,
};

pub use openapp_platform_services::{
    command_entries_in, resolve_shortcut, CommandIdentity, ShortcutCandidate, ShortcutDisposition,
    ShortcutResolution, ShortcutSource, ShortcutStatus,
};

pub use openapp_widgets::{content_panel, resource_content_status, ContentPanel, ContentStatus};

pub use openapp_platform::{repair_window_frame, FrameRepairMode};
/// Reusable keyboard focus policy for composite controls.
pub use openapp_widgets::{announcement, Announcement, RovingFocus};

/// Named embedded application assets and their existing decoder diagnostics.
pub use openapp_paint::{app_asset, AppAsset, AppAssetError};

// Typed multi-selection composed from the existing input/collection owners.
pub use openapp_widgets::{
    multi_select, token_field, TokenField, TokenFieldError, TokenFieldHandle, TokenOption,
};

pub use openapp_widgets::{
    kanban_board, KanbanBoard, KanbanBoardHandle, KanbanCard, KanbanCardId, KanbanColumn,
    KanbanColumnId, KanbanDocument, KanbanMove,
};

pub use openapp_i18n::format::date::{
    CivilTimeZone, LocalResolution, ZoneDay, ZoneError, ZoneInstant,
};
pub use openapp_model::{
    ItemRetention, Page, PageAdmissionError, PageLimits, PageReceipt, PageRequest, PageRetention,
    PageSide, PageTicket, PagedListModel,
};
pub use openapp_model::{
    PivotAggregate, PivotCell, PivotColumn, PivotError, PivotField, PivotLimits, PivotMeasure,
    PivotModel, PivotRow, PivotSpec, PivotStatus,
};
pub use openapp_model::{
    PivotColumnId, PivotFieldId, PivotFieldValue, PivotFields, PivotMeasureId, PivotNodeId,
};
pub use openapp_widgets::{collection_view, CollectionView, PageError, PagedCollection};
pub use openapp_widgets::{
    infinite_scroll, infinite_scroll_with, InfiniteScroll, ScrollableContent,
};
pub use openapp_widgets::{
    pivot_view, project_schedule, resolve_schedule_local, scheduler_view, PivotColumnKey,
    PivotView, PivotViewHandle, ScheduleCoverage, ScheduleDocument, ScheduleDraft, ScheduleEdit,
    ScheduleEvent, ScheduleEventId, ScheduleFold, ScheduleMode, ScheduleProjection, ScheduleRange,
    ScheduleSegment, ScheduleWindow, SchedulerView, SchedulerViewHandle,
};
