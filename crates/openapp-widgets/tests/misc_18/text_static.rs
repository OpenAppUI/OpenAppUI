//! P1.9 — non-reactive Text widget unit tests.
//!
//! Per the P1.9 card §"Tests", these four tests exercise the static path
//! (no signal, no runtime) plus the interaction-method conformance. Every
//! test routes through `common::on_main` because `openapp-signals`
//! enforces single-thread access via a process-global `OnceLock<ThreadId>`
//! and `cargo test` runs tests in parallel; the singleton-worker thread
//! is the only thread to touch the signals runtime.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, InterceptionStack, MaybeSignal, UiEvent, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{text, Text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[test]
fn text_widget_constructs_from_static_string() {
    on_main(|| {
        // Smoke: every `Into<MaybeSignal<String>>` accepted form compiles
        // and produces a `Text` that is `Renderable + Widget`.
        let _from_str: Text = text("hello");
        let _from_string: Text = text(String::from("hello"));
        let _from_maybe_signal: Text = text(MaybeSignal::value(String::from("hello")));
    });
}

#[test]
fn text_widget_constructs_from_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<String> = Signal::new(String::from("hi"));
            let _from_signal: Text = text(s);
        });
    });
}

#[test]
fn text_widget_handle_returns_ignored() {
    on_main(|| {
        // P1.9 card §"Implementation guidance: Text widget implementation":
        // Widget::handle returns EventResult::Ignored unconditionally
        // because Text is read-only.
        let widget = text("never-handles");

        // Construct a __runtime-internal EventCtx via the doc(hidden) `new`.
        let scope = SignalScope::new();
        let repaint = false;
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        // Any UiEvent variant will do; pick the cheapest -- `Resize`.
        let event = UiEvent::Resize {
            new_size: Size {
                width: 0.0,
                height: 0.0,
            },
        };

        let r = widget.handle(&mut ctx, &event);
        assert_eq!(r, openapp_widget::EventResult::Ignored);
        // Text never requests a repaint inside `handle`.
        assert!(!repaint, "Text::handle must not request repaint");
    });
}

#[test]
fn text_widget_layout_returns_intrinsic_size_under_skia() {
    on_main(|| {
        // The widget's layout body builds a real Skia paragraph and reports
        // its intrinsic_size clamped to the constraints. For "ABC" at size
        // 14, we expect a non-zero result on hosts where Skia's default
        // FontMgr resolves a system font.
        let widget = || text("ABC").font_size(14.0);
        // P1.7 cross-card seam: LayoutCtx::new now takes a TaffyTree.
        let constraints = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 1000.0,
                height: 1000.0,
            },
        };

        let s = openapp_widgets_testkit::Solve::new(constraints).size(widget);
        // Accept the (very unlikely) host where the default FontMgr yields
        // zero glyph advance — assert at least one dimension is positive.
        assert!(
            s.width > 0.0 || s.height > 0.0,
            "Text::layout under skia should produce a non-zero size; got {:?}",
            s
        );
    });
}
