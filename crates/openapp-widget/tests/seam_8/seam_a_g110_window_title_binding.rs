//! **CARD G110 (lifecycle-sweep CLASS A) — the reactive-by-design window title,
//! carried by the window's config.**
//!
//! # What this pins
//!
//! An app never calls an imperative title setter: a window's
//! `WindowConfig::title_signal(impl Into<MaybeSignal<String>>)` binds its title
//! as a BINDING — a static string binds a fixed title; a `Signal` / `derived`
//! retitles the window on the next signal-flush after each write. The binding
//! travels with the config, so a window the app opens later (whose id it cannot
//! know in advance) is bound the same way as the primary.
//!
//! The four legs read the RESOLVED title back through the per-window `Runtime`
//! (the observable the production sink forwards to `WindowHandle::set_title`):
//!
//!   1. **static binding → title** at `window_created`.
//!   2. **Signal binding → set() → updates after a flush**, not synchronously.
//!   3. **a later window** is bound when `App::window_created` allocates its
//!      runtime.
//!   4. **re-creation replaces.** A second `window_created` with a new config
//!      keeps only the last binding (the prior effect is dropped).
//!
//! `openapp-widget` tests may not use `openapp_widgets`; this uses only
//! `openapp_widget` + `openapp_platform` + `openapp_signals`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::{MaybeSignal, Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

struct Blank;
impl Renderable for Blank {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Blank {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn harness() -> HeadlessHarness<WidgetApp> {
    openapp_widget::test_support::MountSpec::new(VIEWPORT)
        .unpainted()
        .install(WidgetApp::new(|| WidgetApp::root(Blank)))
}

fn create(h: &mut HeadlessHarness<WidgetApp>, window: WindowId, title: MaybeSignal<String>) {
    let config = WindowConfig::default().title_signal(title);
    let handle = empty_window_handle_for_test_support(window);
    h.app_mut().window_created(window, &config, &handle);
}

fn title_of(harness: &HeadlessHarness<WidgetApp>, window: WindowId) -> Option<String> {
    harness
        .app()
        .runtime(window)
        .and_then(|rt| rt.window_title_for_test_support())
}

#[test]
fn static_binding_resolves_the_title_at_creation() {
    on_main(|| {
        let mut h = harness();
        create(&mut h, WindowId::MAIN, "Untitled.md".to_string().into());
        assert_eq!(
            title_of(&h, WindowId::MAIN).as_deref(),
            Some("Untitled.md"),
            "G110 leg 1: a static config title binding resolves when the window is created"
        );
    });
}

#[test]
fn signal_binding_retitles_on_the_next_flush_after_set() {
    on_main(|| {
        let mut h = harness();
        let doc_name = Signal::new("Untitled".to_string());
        create(&mut h, WindowId::MAIN, doc_name.clone().into());
        assert_eq!(title_of(&h, WindowId::MAIN).as_deref(), Some("Untitled"));
        doc_name.set("report.md".to_string());
        h.tick();
        SignalRuntime::flush();
        assert_eq!(
            title_of(&h, WindowId::MAIN).as_deref(),
            Some("report.md"),
            "G110 leg 2: writing the bound Signal retitles the window on the next flush"
        );
    });
}

#[test]
fn a_later_window_is_bound_at_creation() {
    on_main(|| {
        let secondary = WindowId::from_raw(NonZeroU64::new(2).expect("non-zero window id"));
        let mut h = harness();
        assert_eq!(title_of(&h, secondary), None, "no runtime yet");
        create(&mut h, secondary, "Second.md".to_string().into());
        assert_eq!(
            title_of(&h, secondary).as_deref(),
            Some("Second.md"),
            "G110 leg 3: a later window takes its config's title binding at creation"
        );
    });
}

#[test]
fn re_creation_replaces_the_prior_binding() {
    on_main(|| {
        let first = Signal::new("First".to_string());
        let second = Signal::new("Second".to_string());
        let mut h = harness();
        create(&mut h, WindowId::MAIN, first.clone().into());
        create(&mut h, WindowId::MAIN, second.clone().into());
        assert_eq!(title_of(&h, WindowId::MAIN).as_deref(), Some("Second"));
        first.set("First-CHANGED".to_string());
        h.tick();
        SignalRuntime::flush();
        assert_eq!(
            title_of(&h, WindowId::MAIN).as_deref(),
            Some("Second"),
            "G110 leg 4: the replaced binding's signal must not retitle"
        );
        second.set("Second-CHANGED".to_string());
        h.tick();
        SignalRuntime::flush();
        assert_eq!(
            title_of(&h, WindowId::MAIN).as_deref(),
            Some("Second-CHANGED"),
            "G110 leg 4: the surviving binding stays live"
        );
    });
}
