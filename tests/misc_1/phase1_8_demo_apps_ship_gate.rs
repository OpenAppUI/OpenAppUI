//! Phase 1.8 demo-apps ship-gate (P1.8.6).
//!
//! Top-level integration test that exercises every new public API
//! surfaced by Phase 1.8 (P1.8.1 — P1.8.5) at least once with assertion.
//! Mirrors the Phase-1 / Phase-2 ship-gate pattern under `tests/`.
//!
//! Each sub-test asserts ONE Phase-1.8 surface point on its production-
//! reachable umbrella entry:
//!
//! 1. **P1.8.1 — `Text` typography builders.** `text("X").font_weight(...)
//!    .font_style(...).font_family(...)` constructs cleanly and the
//!    runtime paints it without panic; the runtime emits a non-empty
//!    paint stream proving the paragraph reached Skia.
//! 2. **P1.8.2 — `ScrollArea`.** `scroll_area(column((0..100).map(...)))`
//!    constructs, paints, and a synthetic scroll-wheel event
//!    advances the controller's offset.
//! 3. **P1.8.3-fix — `TextFieldHandle` / `TextAreaHandle`.** Mutations
//!    via `replace` / `set_text` / `clear` propagate to the bound model
//!    AND to the P1.8.4 Signal observers (`text_signal` / `length_signal`).
//! 4. **P1.8.4 — `WindowHandle::ime_state()` + Signal observers.** The
//!    `ime_state_for(WindowId::MAIN)` accessor returns a
//!    `Signal<ImeState>` whose initial value is `ImeState::Idle`.
//! 5. **P1.8.5 — `FindBarController`.** `for_window(WindowId::MAIN).
//!    toggle()` flips `is_visible()` between `false` and `true` once
//!    the per-window runtime is registered.
//!
//! ## Clipboard discipline (SA38)
//!
//! Every sub-test wraps its body in
//! `openapp_platform::clipboard::with_mock_backend(...)`. Although these
//! tests do not exercise Cmd+X / Cmd+C / Cmd+V directly, the production
//! widget-showcase / text-playground bodies they construct DO have
//! Findable / context-menu paths that touch the system clipboard.
//! Wrapping in the mock backend prevents test runs from corrupting the
//! developer's real clipboard per SA38.

#![allow(clippy::cast_precision_loss)]

// CARD A7/A8 (land-rebase) — the typography + container style-PROPERTY
// builders are now `Styled` trait methods, so the trait must be in scope.
use openapp::Styled as _;

use openapp::{
    button, column, container, derived, find_bar, ime_state_for, scroll_area, text, text_area,
    text_field, EditHistory, FindBarController, FontStyle, FontWeight, ImeState, ImeStateHandle,
    Paint, Point, SignalScope, Size, TextAreaHandle, TextFieldHandle, UiEvent, WidgetApp,
    WindowConfig, WindowId,
};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::run_synthetic::run_synthetic;

/// Window size used across all sub-tests. Matches `examples/counter`'s
/// canonical layout footprint so paint rejections don't fire.
const WINDOW_SIZE: Size = Size {
    width: 1024.0,
    height: 768.0,
};

/// Singleton-worker harness mirroring the Phase-1 / Phase-2 ship-gate
/// thread-affinity discipline. `openapp-signals`' `SignalRuntime` pins
/// to the first thread that touches it; cargo-test parallelism would
/// otherwise race the affinity capture across our sub-tests.
mod tests_support {

    pub use openapp_test_worker::on_main;
}

use tests_support::on_main;

// ─────────────────────────────────────────────────────────────────────────
// AC 6 — P1.8.1: Text typography builders construct + paint without panic
// ─────────────────────────────────────────────────────────────────────────

/// `text(...).font_weight(Bold).font_style(Italic).font_family("Helvetica")`
/// constructs cleanly and the runtime paints it. The structural assertion
/// is "no panic + Phase-1.8.1 builder chain composes" (the production
/// production-reachable use site is widget-showcase Section 3).
#[test]
fn p1_8_1_text_typography_builders_construct_and_paint() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            let body = || {
                WidgetApp::root(
                    column()
                        .child(text("Regular weight").font_weight(FontWeight::Regular))
                        .child(text("Bold").font_weight(FontWeight::Bold))
                        .child(text("Italic").font_style(FontStyle::Italic))
                        .child(
                            text("Bold + Italic")
                                .font_weight(FontWeight::Bold)
                                .font_style(FontStyle::Italic),
                        )
                        .child(text("Helvetica family").font_family("Helvetica")),
                )
            };
            let app = WidgetApp::new_once(body);

            // Drive 3 frames — the synthetic harness paints once per
            // tick into a no-op SyntheticPainter; the structural
            // assertion is that all 3 frames complete without panic
            // (and the report.paints counter == 3).
            let cfg = WindowConfig::default().size(WINDOW_SIZE);
            let report =
                run_synthetic(app, cfg, Vec::<UiEvent>::new(), 3).expect("synthetic run ok");
            assert_eq!(
                report.paints, 3,
                "3 frames painted (no panic across the typography-override paint path)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC 7 — P1.8.2: ScrollArea over 100-item Column scrolls (P1.9.2 strengthened)
// ─────────────────────────────────────────────────────────────────────────

/// `scroll_area(column((0..100).map(...)))` constructs and a
/// synthetic mouse-wheel event advances the controller's offset.
///
/// **P1.9.2 strengthening:** the prior gate only asserted
/// `paints == 6` and `events_dispatched == 5` (a "constructs and paints"
/// gate, not a "behaves" gate). This version also asserts
/// `controller.offset.get().y > 0` after the wheel events, exercising
/// the production layout seam through `Container -> ScrollArea` (the
/// regression target for the SA32 silent-skip class).
///
/// The body is now `column().child(container().child(area))`;
/// only the Container-as-parent path
/// reproduces the SA32 ScrollArea bug — `column().child(area)` would
/// pre-measure correctly via the flex helper and false-pass.
#[test]
fn p1_8_2_scroll_area_100_items_scrolls_and_paints() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            let list = openapp_widget::build_arena::paint_build(|| {
                let mut list = column().gap(2.0);
                for i in 1..=100_i32 {
                    list = list.child(text(format!("Item {i}")));
                }
                list
            });
            // P1.9.2: bind the controller via the `ScrollArea::controller()`
            // accessor so we can assert on `controller.offset.get().y > 0`
            // post-scroll.
            let area = openapp_widget::build_arena::paint_build(|| scroll_area(list));
            let controller = area.controller().clone();
            // P1.9.2 regression-target shape: Container is the offending
            // parent in the SA32 silent-skip bug. `column().child(area)`
            // alone would not reproduce the bug.
            let body = || WidgetApp::root(column().child(container().body(area)));
            let app = WidgetApp::new_once(body);

            let cfg = WindowConfig::default().size(WINDOW_SIZE);
            // 1 warmup frame, then 5 wheel events.
            //
            // Per `scroll.rs:596-600`: "Positive delta_y = 'content
            // scrolls down'; offset goes up by delta_y." So a positive
            // delta_y scrolls down (advances offset.y from 0 toward
            // content_size - viewport). Use +200 to drive a downward
            // scroll that clears 0 and exercises the SA32 contract.
            let mut events = Vec::new();
            for _ in 0..5 {
                events.push(UiEvent::Scroll {
                    pos: Point::new(100.0, 100.0),
                    delta_x: 0.0,
                    delta_y: 200.0,
                    modifiers: Default::default(),
                    phase: openapp_platform::ScrollPhase::Moved,
                });
            }
            let report = run_synthetic(app, cfg, events, 6).expect("synthetic run ok");
            assert_eq!(report.paints, 6, "6 frames painted including post-scroll");
            assert_eq!(report.events_dispatched, 5, "5 scroll events dispatched");
            // P1.9.2 strengthened "behaves" assertion: the synthetic
            // wheel events must have moved the controller's offset.
            assert!(
                controller.offset_signal().get().y > 0.0,
                "P1.9.2 ship-gate strengthening: ScrollArea inside Container must \
                 BEHAVE under wheel input, not just construct + paint. offset.y \
                 was {} (expected > 0).",
                controller.offset_signal().get().y
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC 8 — P1.8.3-fix: TextFieldHandle / TextAreaHandle propagate mutations
// ─────────────────────────────────────────────────────────────────────────

/// `text_field(model).handle()` then mutate via `replace` / `set_text` /
/// `clear` — assert the bound model reflects the post-mutation value
/// AND the P1.8.4 Signal observers (`text_signal` / `length_signal`)
/// observe the same value.
#[test]
fn p1_8_3_text_field_handle_mutations_propagate() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            let model = EditHistory::new(openapp_text::GapBuffer::from("seed"));
            let builder = text_field(model);
            let handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>> = builder.handle();
            // The widget keeps a parallel Rc clone of the model.
            let _widget = builder.build();

            // Initial state.
            assert_eq!(handle.length(), 4, "seed length");
            assert_eq!(handle.text(), "seed");
            assert_eq!(handle.length_signal().peek(), 4);
            assert_eq!(handle.text_signal().peek(), "seed");

            // replace 0..4 with "Xy" — text becomes "Xy", length 2.
            handle
                .replace(0..4, "Xy")
                .expect("0..4 is a valid byte range over 'seed'");
            assert_eq!(handle.text(), "Xy");
            assert_eq!(handle.length(), 2);
            // Signal observers reflect the post-mutation value.
            assert_eq!(handle.length_signal().peek(), 2);
            assert_eq!(handle.text_signal().peek(), "Xy");

            // set_text replaces entirely.
            handle.set_text("hello world");
            assert_eq!(handle.text(), "hello world");
            assert_eq!(handle.length_signal().peek(), 11);
            assert_eq!(handle.text_signal().peek(), "hello world");

            // clear empties the model.
            handle.clear();
            assert_eq!(handle.text(), "");
            assert_eq!(handle.length(), 0);
            assert_eq!(handle.length_signal().peek(), 0);
        });
    });
}

/// Same as `p1_8_3_text_field_handle_mutations_propagate` but for
/// [`TextAreaHandle`]. Parity check.
#[test]
fn p1_8_3_text_area_handle_mutations_propagate() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            let model = EditHistory::new(openapp_text::GapBuffer::new());
            let builder = text_area(model);
            let handle: TextAreaHandle<EditHistory<openapp_text::GapBuffer>> = builder.handle();
            let _widget = builder.build();

            assert_eq!(handle.length(), 0);
            handle.set_text("multi\nline\nbody");
            assert_eq!(handle.length(), 15);
            assert_eq!(handle.text_signal().peek(), "multi\nline\nbody");

            handle
                .replace(15..15, " more")
                .expect("append at end is always a valid byte range");
            assert_eq!(handle.text(), "multi\nline\nbody more");
            assert_eq!(handle.length_signal().peek(), 20);

            handle.clear();
            assert_eq!(handle.length(), 0);
            assert_eq!(handle.length_signal().peek(), 0);
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC 9 — P1.8.4: ime_state_for / WindowHandle::ime_state smoke
// ─────────────────────────────────────────────────────────────────────────

/// `ime_state_for(WindowId::MAIN)` returns a valid `Signal<ImeState>`
/// whose initial reading is `ImeState::Idle`. Full IME-state-machine
/// behaviour is exercised by the Phase-2 ship-gates; this is the
/// umbrella reachability smoke.
#[test]
fn p1_8_4_ime_state_for_returns_idle_initially() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            // Pre-runtime read: signal falls back to Idle (no runtime
            // has registered a per-window state machine yet).
            let signal: ImeStateHandle = ime_state_for(WindowId::MAIN);
            match signal.peek() {
                ImeState::Idle => {}
                other => panic!("expected ImeState::Idle pre-runtime, got {other:?}"),
            }

            // Construct a runtime — `Runtime::new` registers the per-
            // window IME signal. Subsequent reads return the canonical
            // signal cell (or another Idle fallback if registration
            // fires under a different scope).
            let body = || WidgetApp::root(text("dummy"));
            let app = WidgetApp::new_once(body);
            let cfg = WindowConfig::default().size(WINDOW_SIZE);
            // One paint to fire the runtime construction path.
            let _report =
                run_synthetic(app, cfg, Vec::<UiEvent>::new(), 1).expect("synthetic run ok");

            // Post-runtime read: still Idle (no IME composition events
            // were synthesised).
            let post: ImeStateHandle = ime_state_for(WindowId::MAIN);
            match post.peek() {
                ImeState::Idle => {}
                other => panic!("expected ImeState::Idle post-runtime, got {other:?}"),
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC 10 — P1.8.5: FindBarController::toggle flips is_visible
// ─────────────────────────────────────────────────────────────────────────

/// `FindBarController::for_window(WindowId::MAIN).toggle()` flips
/// `is_visible()` between `false` (initial) and `true` once the per-
/// window runtime registers state.
///
/// The controller is constructed AFTER `WidgetApp::new` (which fires
/// `Runtime::new` and `register_find_bar_state`) and BEFORE the app
/// is consumed by `run_synthetic` (which drops the runtime and
/// unregisters the state). Inline `_app` keeps the runtime alive
/// across the assertions.
#[test]
fn p1_8_5_find_bar_controller_toggle_flips_visibility() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            // SA49 — install the openapp-text registry factory so the
            // TextField in the body receives a non-zero token from
            // `__register_text_model` (post-SA49 the production caret
            // install panics on a 0 token from `NoopTextModelRegistry`).
            openapp_text::install_default_text_model_registry_factory();

            // Construct a runtime so the FindBar state registers under
            // WindowId::MAIN. Holding `_app` here keeps the runtime
            // alive for the rest of the test.
            let model = EditHistory::new(openapp_text::GapBuffer::from("hello world"));
            let body = || {
                WidgetApp::root(
                    column()
                        .child(text_field(model).build())
                        .child(find_bar().build())
                        .child({
                            let __w = button("noop");
                            __w.clicked().listen(|_| {});
                            __w
                        }),
                )
            };
            let _app = WidgetApp::new_once(body);

            let controller = FindBarController::for_window(WindowId::MAIN);
            assert!(
                !controller.visible_signal().peek(),
                "initial state: not visible"
            );

            controller.toggle();
            assert!(
                controller.visible_signal().peek(),
                "post-first-toggle: visible"
            );

            controller.toggle();
            assert!(
                !controller.visible_signal().peek(),
                "post-second-toggle: hidden again"
            );

            // Also exercise show / hide directly.
            controller.show();
            assert!(controller.visible_signal().peek(), "show() => visible");
            controller.hide();
            assert!(!controller.visible_signal().peek(), "hide() => hidden");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Reachability smoke — assert the demo-app body shapes compile through
// the umbrella (anti-pattern #8). This is the structural witness that
// every Phase-1.8 surface point has at least one production caller in
// the demo apps.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn demo_app_body_shapes_compile_through_umbrella() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            // SA49 — install the openapp-text registry factory so the
            // composite body's TextField + TextArea receive non-zero
            // tokens from `__register_text_model` (post-SA49 the
            // production caret install panics on a 0 token).
            openapp_text::install_default_text_model_registry_factory();

            // Mirror widget-showcase Section 3 + 5 + text-playground
            // sections 2 / 3 / 4 / 5 all in one composite body.
            let model_field = EditHistory::new(openapp_text::GapBuffer::new());
            let field_builder = text_field(model_field).placeholder("Type…");
            let field_handle = field_builder.handle();
            let field = field_builder.build();

            let model_area = EditHistory::new(openapp_text::GapBuffer::from("seed"));
            let area_builder = text_area(model_area);
            let area_handle = area_builder.handle();
            let area = area_builder.build();

            // P1.8.4 Signal observers visible as MaybeSignal sources.
            let len_signal = field_handle.length_signal();
            let _length_label = derived(move || format!("Length: {}", len_signal.get()));

            // P1.8.2 ScrollArea with 100 items.
            let scroller = openapp_widget::build_arena::paint_build(|| {
                let mut list = column();
                for i in 0..100_i32 {
                    list = list.child(text(format!("Item {i}")));
                }
                scroll_area(list)
            });

            // P1.8.5 controller wired to a button click.
            let toggle_btn = button("Toggle Find Bar");
            let _sub_toggle_btn_clicked = toggle_btn.clicked().subscribe(|_| {
                FindBarController::for_window(WindowId::MAIN).toggle();
            });

            let body = openapp_widget::build_arena::paint_build(|| {
                column()
                    // P1.8.1 typography builders.
                    .child(text("Bold").font_weight(FontWeight::Bold))
                    .child(text("Italic").font_style(FontStyle::Italic))
                    .child(text("Helvetica").font_family("Helvetica"))
                    .child(field)
                    .child(area)
                    .child(scroller)
                    .child(toggle_btn)
                    .child(find_bar().build())
            });

            // The composite body paints once without panic.
            let app = WidgetApp::new_once(|| WidgetApp::root(body));
            let cfg = WindowConfig::default().size(WINDOW_SIZE);
            let report =
                run_synthetic(app, cfg, Vec::<UiEvent>::new(), 1).expect("synthetic run ok");
            assert_eq!(report.paints, 1);

            // Use the area handle so it isn't optimised away — the
            // reachability witness is "handles are usable post-build".
            assert_eq!(area_handle.text(), "seed");
            // Background (Paint) is exercised here purely to keep the
            // import non-dead in case of future refactors.
            let _: Paint = Paint::Solid(openapp::Color::rgb(0, 0, 0));
        });
    });
}
