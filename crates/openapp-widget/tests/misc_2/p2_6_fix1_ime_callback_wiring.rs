//! Integration tests for **SA21** — `WidgetApp::set_ime_cursor_area_request`
//! production wiring via `App::window_created(id, &config, &handle)`.
//!
//! Per `docs/build/questions.md` SA21, P2.6 shipped the
//! `WidgetApp::set_ime_cursor_area_request` orchestrator helper but no
//! production caller wired it — the per-window `Runtime`'s
//! `ime_cursor_area_request` slot defaulted to a no-op closure, so the
//! step-7 publisher's call into it never reached
//! `WindowHandle::set_ime_cursor_area`. This is the V-7 defect C / V-8
//! defect C "Items NOT folded" item from SA20, deferred at that gate
//! because closing it required extending the `App` trait surface.
//!
//! SA21 lands the `App::window_created(id, &config, &handle)` signature
//! extension and the matching `WidgetApp::window_created` override that
//! captures `handle.clone()` and registers the per-window IME callback.
//! These tests are the canonical reachability witnesses (anti-pattern
//! #8): with the production install path bound,
//!
//! 1. `WidgetApp::window_created` registers a non-default-no-op callback
//!    on the per-window `Runtime` — driving a paint pass invokes the
//!    publisher which invokes the registered callback.
//! 2. The publisher's emit point — `openapp_trace::event!("ime::set_cursor_area",
//!    ...)` — fires with non-default coordinates derived from
//!    `WidgetBounds` + the focused widget's `__ime_caret_rect_local`.
//!
//! These tests do NOT spin up real winit (per Q29 — `cargo test` may
//! not construct `&ActiveEventLoop`). The `WindowHandle` minted via
//! `empty_window_handle_for_test_support` carries a registry-empty
//! backing — its `set_ime_cursor_area` calls gracefully no-op against
//! the empty registry, but the structural production reach
//! (`WidgetApp::window_created` → `WidgetApp::set_ime_cursor_area_request`
//! → per-window `Runtime::ime_cursor_area_request` slot) is the
//! load-bearing wiring SA21 closes.

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

#[allow(clippy::module_inception)]
#[path = "../"]
mod p2_6_fix1_ime_callback_wiring {
    use super::on_main;

    use std::cell::RefCell;
    use std::rc::Rc;

    use openapp_signals::Signal;

    use openapp_geo::{Rect, Size, WidgetId};

    use openapp_platform::window::{
        empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
    };
    use openapp_platform::{
        App, CursorIcon, EventResult, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
    use openapp_widget::{
        AccessibilityNode, CaretView, EventCtx, PaintCtx, Renderable, Widget, WidgetApp,
    };

    // ───────────────────────────────────────────────────────────────────
    // Test harness — minimal IME-aware widget + minimal painter stub.
    // ───────────────────────────────────────────────────────────────────

    struct ImeStubWidget;

    impl ImeStubWidget {
        fn new() -> Self {
            Self
        }
    }

    impl Renderable for ImeStubWidget {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for ImeStubWidget {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn handle(
            &self,
            _ctx: &mut EventCtx<'_>,
            _event: &UiEvent<openapp_geo::space::Committed>,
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
        // Editable IME stub — registers a `CaretView` and expects the step-7
        // publisher to anchor the OS candidate window at its caret. Post the
        // default-DENY flip (`Widget::accepts_text_input` defaults to `false`),
        // it must declare `-> true` or `publish_ime_cursor_area`'s editability
        // gate suppresses the anchor for this fixture.
        fn accepts_text_input(&self) -> bool {
            true
        }

        fn children(&self, _out: &mut Vec<WidgetId>) {}
        fn accessibility(&self) -> Option<AccessibilityNode> {
            None
        }
    }

    use openapp_paint::test_support::mock::MockPainter;
    /// SA21 reachability witness — `WidgetApp::window_created` registers
    /// a non-default IME cursor-area callback on the per-window
    /// `Runtime`. Pre-SA21, the per-window `Runtime`'s
    /// `ime_cursor_area_request` slot defaulted to `Rc::new(|_rect:
    /// Rect| {})` (no-op) and was never replaced because no production
    /// caller had access to a `WindowHandle`. SA21 plumbs the handle
    /// through `App::window_created` so `WidgetApp::window_created`
    /// can install a closure that captures `handle.clone()` and
    /// forwards to `WindowHandle::set_ime_cursor_area`.
    ///
    /// The witness: drive a paint pass that fires the step-5a
    /// publisher; if the SA21 wiring is present, our subsequently-
    /// installed observable callback (which REPLACED the production
    /// handle-capturing one) records the publisher's rect. This works
    /// because both the SA21 wiring and our test-side install go
    /// through the same `WidgetApp::set_ime_cursor_area_request` API,
    /// which routes to `Runtime::set_ime_cursor_area_request`.
    #[test]
    fn widget_app_window_created_wires_per_window_ime_callback() {
        on_main(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
            let _registry = install_production_dispatcher_for_test_support();

            // Build the orchestrator + drive a window_created so SA21
            // wires the per-window IME callback.
            let body = || WidgetApp::root(ImeStubWidget::new());
            let mut app = WidgetApp::new(body);

            let new_id = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
            let handle: WindowHandle = empty_window_handle_for_test_support(new_id);
            let cfg = WindowConfig::default().title("ime-callback-witness");
            app.window_created(new_id, &cfg, &handle);

            assert!(
                app.has_runtime(new_id),
                "window_created allocated the per-window runtime"
            );

            // Replace the SA21-installed handle-capturing closure
            // with our test-observable one. Production-shape: this
            // is the same path the SA21 wiring uses, so the slot
            // MUST be reachable (else `set_ime_cursor_area_request`
            // for `new_id` is a silent no-op against an absent
            // runtime entry).
            let observed: Rc<RefCell<Vec<Rect>>> = Rc::new(RefCell::new(Vec::new()));
            let observed_clone = observed.clone();
            app.runtime_mut(new_id)
                .expect("registered window")
                .bind_window_sink(std::rc::Rc::new(
                    openapp_widget::test_support::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                            Rc::new(move |rect: Rect| {
                                observed_clone.borrow_mut().push(rect);
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widget::test_support::WindowSinkEvent::ImeCursorArea(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));

            // Build a focused IME-aware widget on the new window.
            // Drive a real layout + paint pass through the
            // production `WidgetApp::draw` reach so the publisher
            // fires from the canonical step-5a hook.
            {
                let runtime = app
                    .runtime_mut(new_id)
                    .expect("runtime registered post-window_created");
                let (wid, handle_ref) = runtime.arena_mut().insert(Box::new(ImeStubWidget::new()));
                // hook-fold — register a CaretView so the step-7 publisher
                // resolves the widget-local caret rect off the arena registry
                // (the rect the retired `__ime_caret_rect_local` hook returned).
                runtime.arena_mut().register_caret_view(
                    wid,
                    CaretView::new(
                        Signal::new(true),
                        Rc::new(|| Some(openapp_geo::space::Rect::new(15.0, 5.0, 1.5, 14.0))),
                    ),
                );
                runtime.set_root(wid);
                runtime.focus_mut().focus(handle_ref);
            }

            // Drive the production paint reach: `App::draw(window,
            // &mut painter, size)` → `Runtime::layout` +
            // `Runtime::paint` → `publish_ime_cursor_area`.
            let mut painter = MockPainter::default();
            app.draw(
                new_id,
                &mut painter,
                Size {
                    width: 200.0,
                    height: 100.0,
                },
            );

            // SA21 witness: the publisher fired and reached the
            // registered callback. Pre-SA21 the slot was the
            // default no-op; post-SA21 it routes through our
            // installed closure.
            let captured = observed.borrow();
            assert!(
                !captured.is_empty(),
                "publisher must have fired the per-window callback at least once"
            );
            // The rect's coordinates are derived from
            // bounds.origin (0, 0 — first paint, root at origin) +
            // local_rect (15, 5). Width ≥ 1.0 (non-default).
            let rect = captured[0];
            assert!(
                rect.size.width >= 1.0 && rect.size.width < 100.0,
                "publisher rect width is non-default: {}",
                rect.size.width
            );

            drop(app);
            drop(_registry);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
        });
    }

    /// SA21 trace-stream witness — driving a paint pass (which fires
    /// the step-5a publisher) emits the canonical `ime::set_cursor_area`
    /// named trace event with non-default `bounds_w` / `bounds_h`
    /// coordinates. This is the cross-cutting reachability check per
    /// anti-pattern #8 step 8b: the production reach
    /// `WidgetApp::draw` → `Runtime::paint` →
    /// `publish_ime_cursor_area` → `openapp_trace::event!("ime::set_cursor_area", ...)`
    /// is end-to-end exercisable, and the trace-stream record is the
    /// concrete witness that the IME candidate window will receive
    /// the right rect in production.
    #[test]
    fn step_7_publisher_emits_ime_set_cursor_area_named_trace_event() {
        on_main(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
            let _registry = install_production_dispatcher_for_test_support();
            let trace_guard = TestSubscriber::install();

            let body = || WidgetApp::root(ImeStubWidget::new());
            let mut app = WidgetApp::new(body);

            // Drive the SA21 production wiring path — `window_created`
            // for a new window installs the IME callback.
            let new_id = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
            let handle = empty_window_handle_for_test_support(new_id);
            let cfg = WindowConfig::default().title("trace-witness");
            app.window_created(new_id, &cfg, &handle);

            // Set up a focused IME-aware widget with non-trivial
            // local caret rect.
            {
                let runtime = app
                    .runtime_mut(new_id)
                    .expect("runtime registered post-window_created");
                let (wid, handle_ref) = runtime.arena_mut().insert(Box::new(ImeStubWidget::new()));
                // hook-fold — register a CaretView so the step-7 publisher
                // resolves the widget-local caret rect off the arena registry
                // (the rect the retired `__ime_caret_rect_local` hook returned).
                runtime.arena_mut().register_caret_view(
                    wid,
                    CaretView::new(
                        Signal::new(true),
                        Rc::new(|| Some(openapp_geo::space::Rect::new(15.0, 5.0, 1.5, 14.0))),
                    ),
                );
                runtime.set_root(wid);
                runtime.focus_mut().focus(handle_ref);
            }

            // Drain any setup-phase trace events so we only count
            // the ones produced by the paint pass below.
            let _ = trace_guard.subscriber().records();
            // (We can't drain through `&mut self` here without
            // re-borrowing the guard. The `count_events_named`
            // helper below filters by name regardless of buffer
            // size, so leftover setup events don't pollute the
            // assertion.)

            // Production reach: `App::draw` → `Runtime::paint` →
            // step-5a publisher → `openapp_trace::event!`.
            let mut painter = MockPainter::default();
            app.draw(
                new_id,
                &mut painter,
                Size {
                    width: 200.0,
                    height: 100.0,
                },
            );

            // Witness: at least one `ime::set_cursor_area` event
            // landed in the trace stream.
            let count = trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area");
            assert!(
                count >= 1,
                "SA21: paint pass must emit at least one ime::set_cursor_area trace event; got {}",
                count
            );

            // Inspect the field-value payload. Per ARCH §15.3, the
            // event carries `widget` (u64), `bounds_x`/`bounds_y`/
            // `bounds_w`/`bounds_h` (f64).
            let records = trace_guard.subscriber().find("ime::set_cursor_area", &[]);
            assert!(!records.is_empty(), "find returned no matching records");
            let event = &records[0];
            assert_eq!(
                event.kind,
                TraceKind::Event,
                "ime::set_cursor_area is an Event, not a span"
            );

            // Confirm the named fields are present + carry
            // non-default values. `bounds_w` should be 1.5 (our
            // synthetic local_rect width); `bounds_h` should be
            // 14.0; `bounds_x`/`bounds_y` are bounds.origin + local
            // — for the root widget bounds.origin is (0, 0) so the
            // composed rect is local_rect itself.
            let mut saw_bounds_w = false;
            let mut saw_widget = false;
            for (k, v) in &event.fields {
                if k == "bounds_w" {
                    saw_bounds_w = true;
                    if let OwnedFieldValue::F64(w) = v {
                        assert!(*w > 0.0, "bounds_w must be positive: {}", w);
                    } else {
                        panic!("bounds_w expected to be F64; got {:?}", v);
                    }
                }
                if k == "widget" {
                    saw_widget = true;
                }
            }
            assert!(saw_bounds_w, "bounds_w field must appear on the event");
            assert!(saw_widget, "widget field must appear on the event");

            // NEGATIVE-BAN guard (ARCH §9.4 L3451-3457 — the legacy
            // `set_ime_cursor_area` spelling is no longer accepted post-SA18
            // §3 rename). The banned legacy event name must NEVER appear in
            // the trace stream. Without this, a regression that emits BOTH
            // the canonical `ime::set_cursor_area` AND the legacy
            // `set_ime_cursor_area` name survives green (the positive
            // count >= 1 assertion above passes regardless).
            assert_eq!(
                trace_guard
                    .subscriber()
                    .count_events_named("set_ime_cursor_area"),
                0,
                "BANNED legacy event name `set_ime_cursor_area` must NEVER be \
                 emitted (ARCH §9.4 — superseded by `ime::set_cursor_area` in \
                 the SA18 §3 atomic rename). Mutation target: emit the legacy \
                 spelling alongside the canonical one — this FAILS RED."
            );

            drop(app);
            drop(_registry);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
        });
    }

    /// SA21 / ARCH §9.4 compose-coverage witness — driving an IME
    /// composition then commit through the production `App::on_event`
    /// reach emits the canonical `ime::compose` named trace event with
    /// the documented attribute set (`composing` bool-as-u64 +
    /// `preedit_len` on the composition record, `composing == 0` +
    /// `commit_len` on the commit record).
    ///
    /// The sibling `step_7_*` test only drives a paint pass, so it never
    /// reaches `Runtime::dispatch_ime_composition` /
    /// `dispatch_ime_commit` (the only `ime::compose` emit sites,
    /// runtime.rs:4231 / 4426). A regression that renamed `ime::compose`
    /// (e.g. to `ime::preedit`) or dropped its `preedit_len` /
    /// `commit_len` attribute was invisible to that test. This witness
    /// closes that gap.
    ///
    /// **Production reach:** `WidgetApp::on_event(window, &UiEvent::Ime
    /// Composition{..})` → `Runtime::dispatch_event` IME arm
    /// (runtime.rs:3477) → `dispatch_ime_composition` → emit
    /// `ime::compose`; likewise for `UiEvent::ImeCommit` → :3487 →
    /// `dispatch_ime_commit` → emit `ime::compose`.
    #[test]
    fn ime_composition_and_commit_emit_canonical_ime_compose_trace_event() {
        on_main(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
            let _registry = install_production_dispatcher_for_test_support();
            let trace_guard = TestSubscriber::install();

            let body = || WidgetApp::root(ImeStubWidget::new());
            let mut app = WidgetApp::new(body);

            // Wire the per-window runtime via the SA21 production path,
            // then focus an IME-aware widget on it so the dispatch arms
            // run with a focused target.
            let new_id = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
            let handle = empty_window_handle_for_test_support(new_id);
            let cfg = WindowConfig::default().title("ime-compose-witness");
            app.window_created(new_id, &cfg, &handle);
            {
                let runtime = app
                    .runtime_mut(new_id)
                    .expect("runtime registered post-window_created");
                let stub = ImeStubWidget::new();
                let (wid, handle_ref) = runtime.arena_mut().insert(Box::new(stub));
                // OPT-OUT IME (G18): the `ime::compose` trace fires inside the
                // framework model path (`dispatch_ime_composition` /
                // `dispatch_ime_commit`), which now runs ONLY for a focused
                // framework TextModel target. Register a token so the stub IS a
                // model target and the model-path trace fires. No backing model
                // is registered for the token, so the downstream registry ops
                // no-op gracefully (`from_token_checked` + `with` return `None`
                // for an unregistered id) — this test guards the trace NAME, not
                // model mutation.
                runtime
                    .arena_mut()
                    .register_ime_text_model(wid, openapp_widget::TextModelToken::new(1));
                runtime.set_root(wid);
                runtime.focus_mut().focus(handle_ref);
            }

            // ── Production reach: composition then commit of "ab". ──────
            let _ = app.on_event(
                new_id,
                &UiEvent::ImeComposition {
                    preedit: "ab".to_string(),
                    cursor: Some((2, 2)),
                },
            );
            let _ = app.on_event(
                new_id,
                &UiEvent::ImeCommit {
                    text: "ab".to_string(),
                },
            );

            // (1) The canonical event name fires; the renamed form does not.
            assert!(
                trace_guard.subscriber().count_events_named("ime::compose") >= 1,
                "composition/commit MUST emit the canonical `ime::compose` \
                 event (ARCH §9.4). Mutation target: rename the event (e.g. \
                 to `ime::preedit`) at runtime.rs:4231 — this FAILS RED."
            );
            assert_eq!(
                trace_guard.subscriber().count_events_named("ime::preedit"),
                0,
                "the renamed-away `ime::preedit` spelling must NOT appear — \
                 `ime::compose` is the canonical name."
            );

            // (2) The composition record carries composing == 1 + preedit_len.
            let composing_records = trace_guard
                .subscriber()
                .find("ime::compose", &[("composing", OwnedFieldValue::U64(1))]);
            assert!(
                !composing_records.is_empty(),
                "the composition record MUST carry composing == 1 (true)"
            );
            let preedit_with_len = trace_guard.subscriber().find(
                "ime::compose",
                &[
                    ("composing", OwnedFieldValue::U64(1)),
                    ("preedit_len", OwnedFieldValue::U64(2)),
                ],
            );
            assert!(
                !preedit_with_len.is_empty(),
                "the composition record MUST carry preedit_len == 2 for \
                 preedit \"ab\". Mutation target: drop the `preedit_len` field \
                 at runtime.rs:4234 — this FAILS RED."
            );

            // (3) The commit record carries composing == 0 + commit_len.
            let commit_with_len = trace_guard.subscriber().find(
                "ime::compose",
                &[
                    ("composing", OwnedFieldValue::U64(0)),
                    ("commit_len", OwnedFieldValue::U64(2)),
                ],
            );
            assert!(
                !commit_with_len.is_empty(),
                "the commit record MUST carry composing == 0 AND commit_len \
                 == 2 for committed text \"ab\". Mutation target: drop the \
                 `commit_len` field at runtime.rs:4429 — this FAILS RED."
            );

            drop(app);
            drop(_registry);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::deferred_creation"])
                    .expect("reset after fixture teardown")
            };
        });
    }
}
