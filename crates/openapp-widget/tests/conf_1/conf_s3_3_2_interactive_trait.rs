//! §3.2 CONFORMANCE — the interaction methods + defaults.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:158–169`) is the NORMATIVE
//! SPEC. CARD F1 folded the former `Interactive` trait into `Widget` as
//! DEFAULTED methods; the interaction contract is now:
//!
//! ```text
//! pub trait Widget: Renderable + std::any::Any {
//!     fn handle(&self, ctx: &mut EventCtx, event: &UiEvent) -> EventResult { EventResult::Ignored }
//!     fn cursor_icon(&self, local_pos: Point) -> Option<CursorIcon> { None }
//!     fn is_focusable(&self) -> bool { false }
//!     // …composition + framework metadata…
//! }
//! ```
//!
//! GREEN conformance tests — the code at
//! `crates/openapp-widget/src/widget.rs:45–68` matches the doc contract.
//! Each test asserts the doc-claimed behavior by implementing the trait and
//! driving the methods. The two default-bodied methods are exercised on a
//! fixture that does NOT override them, so the test pins the spec'd DEFAULTS
//! (`cursor_icon -> None`, `is_focusable -> false`) rather than fixture code.

use std::cell::Cell;

use openapp_geo::Size;
use openapp_platform::{CursorIcon, EventResult};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, UiEvent, Widget};

// Inlined single-threaded test harness. The `mod harness` shared file the
// §3 audit batch referenced was never committed (broken on origin/main too);
// this matches the inline `on_main` worker-thread helper ~30 sibling tests use
// to honor the signals single-threaded-runtime contract.

use openapp_test_worker::on_main;

/// `Point` has no `new` constructor — build via struct literal.
fn pt(x: f32, y: f32) -> openapp_geo::space::Point<openapp_geo::space::Local> {
    openapp_geo::space::Point::new(x, y)
}

/// A widget that records each `handle` invocation and returns a chosen
/// result. Does NOT override `cursor_icon` / `is_focusable`, so those
/// methods exercise the trait DEFAULTS.
struct DefaultInteractive {
    handled: Cell<bool>,
}

impl Renderable for DefaultInteractive {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DefaultInteractive {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.handled.set(true);
        EventResult::Handled
    }
    // cursor_icon + is_focusable intentionally NOT overridden.
}

/// A widget that DOES override `cursor_icon` + `is_focusable`, to confirm
/// the doc-spec'd signatures accept overrides.
struct OverridingInteractive;

impl Renderable for OverridingInteractive {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for OverridingInteractive {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

fn assert_impl_interactive<I: Widget + 'static>() {}

/// §3.2:161 — `Widget::handle(&self, &mut EventCtx, &UiEvent)
/// -> EventResult`. Drive the exact spec'd signature through an
/// `EventCtx` and assert it runs under `&self` and returns the 3-variant
/// `EventResult`.
#[test]
fn interactive_handle_runs_and_returns_event_result() {
    on_main(|| {
        assert_impl_interactive::<DefaultInteractive>();

        let w = DefaultInteractive {
            handled: Cell::new(false),
        };

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let result: EventResult = Widget::handle(&w, &mut ctx, &UiEvent::MouseEnter);

        assert!(
            w.handled.get(),
            "ARCH §3.2:161 — Widget::handle must run under `&self`"
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "ARCH §3.2:161 — handle returns the 3-variant EventResult"
        );
    });
}

/// §3.2:165 — `Widget::cursor_icon(&self, Point) -> Option<CursorIcon>`
/// DEFAULTS to `None`. Pin the doc-spec'd default on a non-overriding
/// fixture.
#[test]
fn interactive_cursor_icon_defaults_to_none() {
    let w = DefaultInteractive {
        handled: Cell::new(false),
    };
    assert_eq!(
        w.cursor_icon(pt(5.0, 5.0)),
        None,
        "ARCH §3.2:165 — Widget::cursor_icon defaults to None \
         (\"inherit from parent / platform default\")"
    );
}

/// §3.2:168 — `Widget::is_focusable(&self) -> bool` DEFAULTS to
/// `false`. Pin the doc-spec'd default on a non-overriding fixture.
#[test]
fn interactive_is_focusable_defaults_to_false() {
    let w = DefaultInteractive {
        handled: Cell::new(false),
    };
    assert!(
        !w.is_focusable(),
        "ARCH §3.2:168 — Widget::is_focusable defaults to false"
    );
}

/// §3.2:165/168 — the spec'd signatures accept overrides that return a
/// concrete icon / `true`.
#[test]
fn interactive_overrides_take_effect() {
    let w = OverridingInteractive;
    assert_eq!(
        w.cursor_icon(pt(0.0, 0.0)),
        Some(CursorIcon::IBeam),
        "ARCH §3.2:165 — cursor_icon override must return Some(icon)"
    );
    assert!(
        w.is_focusable(),
        "ARCH §3.2:168 — is_focusable override must return true"
    );
}
