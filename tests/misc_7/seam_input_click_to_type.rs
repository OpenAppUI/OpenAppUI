//! P1.9.1 boundary test — production click→focus→type seam.
//!
//! Per anti-pattern #9 (BINDING — STAFF_GUIDE): seam test for
//! `UiEvent::MouseDown` → runtime auto-focus + `EventCtx::request_focus`
//! → focused TextField → `UiEvent::TextInput` → model mutation. The
//! test exercises the FULL production click-to-type round-trip without
//! any programmatic shortcut into the focus controller.
//!
//! # The defect this test guards against
//!
//! Pre-P1.9.1, `Runtime::dispatch_event` resolved non-spatial events
//! (`UiEvent::TextInput`, `UiEvent::KeyDown`) by looking up
//! `self.focus.focused()`. Nothing in the framework ever set focus on
//! `MouseDown` — `TextField::handle` matched `MouseDown { Left, .. }`
//! only via a wildcard arm that swallowed the event with
//! `EventResult::Handled` without setting focus. The runtime had no
//! system-level click→focus fallback. Result: focus stayed `None`
//! forever; every `TextInput` / `KeyDown` resolved to empty
//! `target_path` and was silently dropped.
//!
//! P1.9.1 lands two layered fixes (defense-in-depth + obvious-default):
//!
//! 1. `EventCtx::request_focus(WidgetHandle)` — the long-deferred P1.6
//!    promise. TextField/TextArea MouseDown left-click arms call this
//!    explicitly; runtime applies the request after the three-phase
//!    walk (last-write-wins idempotence within a single dispatch).
//! 2. **Runtime auto-focus fallback** — on left-click `MouseDown` with
//!    no explicit request, the runtime walks the hit-test path
//!    leaf-first and focuses the first focusable widget. This catches
//!    third-party focusable widgets whose authors forget the explicit
//!    `request_focus` call.
//!
//! Right-click and middle-click preserve current focus per macOS-native
//! conservatism (context-menu surfacing must not steal focus from the
//! currently-edited field; staff amendment in
//! `docs/build/phase1.9/p1-9-1-click-to-focus.md` §"Staff amendments").
//!
//! # Load-bearing constraint (BINDING per P1.9.1 card AC #6)
//!
//! The test body MUST NOT install focus programmatically through the
//! focus controller's mutable accessor — the whole point is to
//! exercise the production click→focus seam. Verifier greps the file
//! for the programmatic-focus pattern (see card AC #6) and confirms
//! zero matches.

use std::num::NonZeroU64;

use openapp::*;
use openapp_platform::App;

// ───────────────────────────────────────────────────────────────────────
// Singleton-worker harness — same pattern as P2.5 / P2.6 / P2.8 and the
// SA35 typing test. Routes every test body through a single dedicated
// thread so the `openapp-signals` per-process runtime's thread-affinity
// invariant is satisfied across parallel `cargo test` invocations.
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────
// Synthetic painter — minimal no-op for the structural assertions. The
// boundary test does not inspect rendered pixels; it asserts that the
// production click→focus→type round-trip produces the expected model
// mutation. Paint is required only to populate layout bounds (frame
// step 6) so the hit-test in `dispatch_event` can resolve a valid
// `target_path`.
// ───────────────────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// **Load-bearing assertion (P1.9.1).** Click on a TextField, then send
/// keystrokes — the model contains the typed text.
///
/// Production seam exercised end-to-end:
///
/// 1. `WidgetApp::new_once(text_field(...))` inserts the TextField into the
///    MAIN window's arena via `insert_dyn`, firing the
///    `__bind_widget_id` hook so the widget's `widget_id_cell` is
///    populated (SA28 plumbing reused for P1.9.1's `widget_handle()`
///    accessor).
/// 2. Warmup `App::draw` populates layout bounds — the hit-test in
///    `Runtime::dispatch_event` uses these to compute `target_path`.
/// 3. `App::on_event(MouseDown { Left, .. })` reaches the TextField
///    via three-phase dispatch. The widget's MouseDown left-click arm
///    calls `ctx.request_focus(self.widget_handle())` (defense-in-
///    depth). Even if the widget had not, the runtime's auto-focus
///    fallback (`focus_request.is_none() && Left-click MouseDown`) would
///    walk the hit-test path leaf-first and focus the first focusable
///    widget anyway.
/// 4. After the dispatch returns, `Runtime::dispatch_event` applies the
///    focus request via `self.focus.focus(WidgetHandle::from_id(id))`.
/// 5. `App::on_event(TextInput { "hello" })` is non-spatial; the
///    runtime resolves its target via `self.focus.focused()` — now
///    `Some(widget_id)` — and dispatches to the TextField, which
///    mutates the bound `EditHistory<openapp_text::GapBuffer>` model.
/// 6. `handle.text()` reads through the shared `Rc<RefCell<M>>` and
///    observes `"hello"`.
///
/// The chain depends on EVERY layer: `__bind_widget_id` populating the
/// id cell, `widget_handle()` returning Some, `request_focus` recording
/// the id in `focus_request`, runtime applying the request OR the
/// auto-focus fallback firing on left-click MouseDown, `is_focusable()`
/// returning true on the TextField, focus controller routing the next
/// non-spatial event.
#[test]
fn click_on_textfield_focuses_it_then_typing_mutates_model() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        // ── Pre-condition: focus is None before any click. ──────────
        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist immediately after WidgetApp::new");
            assert!(
                runtime.focus().focused().is_none(),
                "PRE: focus must be None before any click — production \
                 click→focus seam is the contract under test. If this is \
                 already Some, an earlier path is setting focus."
            );
        }

        // ── Warmup paint to populate layout bounds. ─────────────────
        // The TextField's `Renderable::layout` body returns its
        // preferred size based on the placeholder + font; the runtime
        // populates `WidgetBounds` so the next `dispatch_event`'s
        // hit-test can resolve `target_path`. Without this paint pass,
        // the bounds sidecar is empty and the hit-test produces an
        // empty path (no auto-focus fallback would fire).
        let cfg = WindowConfig::default().size(Size {
            width: 320.0,
            height: 80.0,
        });
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, cfg.size);

        // ── Synthesize a left-click `MouseDown` at TextField bounds.
        //
        // Coordinates `(50, 30)` land squarely inside the TextField:
        // the widget is the runtime's root, sized to the viewport's
        // 320×80 logical region per Phase 1's full-tree layout. Any
        // point inside the widget's rect resolves to the TextField as
        // the leaf of the hit-test path.
        let click_pos = Point::new(50.0, 30.0);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );

        // ── CORE ASSERTION 1: click set focus on the TextField. ─────
        let focused_id_after_click = {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist post-click");
            runtime.focus().focused().map(|h| h.id())
        };
        assert!(
            focused_id_after_click.is_some(),
            "POST-CLICK: focus must be Some — production click→focus \
             wiring (P1.9.1) is the contract under test. If this is \
             None, either EventCtx::request_focus didn't land, the \
             TextField MouseDown arm doesn't call it, OR the runtime \
             auto-focus-leaf fallback didn't fire on left-click \
             MouseDown. Any of the three is a P1.9.1 regression."
        );

        // The focused widget must be the TextField itself (the root
        // widget id, allocated as `1` by `WidgetArena::insert_dyn` via
        // slotmap's first-slot policy). This guards against an
        // accidental fallback that focuses some unrelated widget.
        let expected_root_id = openapp_geo::WidgetId::from_raw(
            NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
        );
        assert_eq!(
            focused_id_after_click,
            Some(expected_root_id),
            "POST-CLICK: the focused widget must be the TextField (root \
             widget id 1). Got {:?}. Mismatch indicates the auto-focus \
             fallback walked past the TextField or focused a sibling.",
            focused_id_after_click
        );

        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );

        // ── Synthesize `TextInput` — should reach the now-focused
        //    TextField via the runtime's focus-controller lookup.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: "hello".into(),
            }
            .build(),
        );

        // Drive a paint pass so any post-event signal flush completes
        // before the read-back assertion. `handle.text()` reads through
        // the shared `Rc<RefCell<M>>`, so a flush is not strictly
        // necessary for the model read; we paint for parity with
        // `sa35_typing_works_post_registration.rs`'s pattern.
        app.draw(WindowId::MAIN, &mut painter, cfg.size);

        // ── CORE ASSERTION 2: the model mutated end-to-end via the
        //    click + type round-trip. NO programmatic install through
        //    the focus controller anywhere in this test body — the
        //    only way `handle.text()` sees `"hello"` is if the
        //    production click→focus seam fired.
        assert_eq!(
            handle.text(),
            "hello",
            "EXPECTED: clicking the TextField then typing 'hello' \
             produces a model containing 'hello'. ACTUAL: {:?}. This is \
             the canonical production seam test for P1.9.1. If it \
             fails, the click→focus chain is broken — see the test \
             module rustdoc for the layered defense-in-depth contract.",
            handle.text()
        );
        assert_eq!(handle.length(), 5);
    });
}

/// Right-click does NOT auto-focus (macOS-native conservatism per the
/// staff amendment). Even if the click lands on a focusable TextField,
/// focus stays `None` post-MouseDown — context-menu surfacing must not
/// steal focus from any currently-edited field.
#[test]
fn right_click_does_not_auto_focus() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let _handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        let cfg = WindowConfig::default().size(Size {
            width: 320.0,
            height: 80.0,
        });
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, cfg.size);

        // Right-click on the TextField.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(50.0, 30.0),
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );

        let focused_id = {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime.focus().focused().map(|h| h.id())
        };
        assert!(
            focused_id.is_none(),
            "POST-RIGHT-CLICK: focus must remain None — right-click is \
             macOS-native context-menu trigger and must NOT auto-focus. \
             Got {:?}. The runtime's auto-focus fallback must gate on \
             MouseButton::Left only (staff amendment in P1.9.1 card).",
            focused_id
        );
    });
}

/// Middle-click does NOT auto-focus. Same contract as right-click
/// (preserve current focus). Guards against the auto-focus fallback
/// matching too broadly on `MouseDown { .. }` instead of
/// `MouseDown { button: MouseButton::Left, .. }`.
#[test]
fn middle_click_does_not_auto_focus() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let _handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        let cfg = WindowConfig::default().size(Size {
            width: 320.0,
            height: 80.0,
        });
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, cfg.size);

        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(50.0, 30.0),
                button: MouseButton::Middle,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );

        let focused_id = {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime.focus().focused().map(|h| h.id())
        };
        assert!(
            focused_id.is_none(),
            "POST-MIDDLE-CLICK: focus must remain None — middle-click \
             must NOT auto-focus. Got {:?}.",
            focused_id
        );
    });
}
