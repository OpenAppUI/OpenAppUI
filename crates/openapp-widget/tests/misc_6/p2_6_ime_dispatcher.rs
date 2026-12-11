//! Phase 2 P2.6 — §8.3 #7 + #8 IME dispatcher integration tests.
//!
//! These tests exercise the production dispatcher arm in
//! [`openapp_widget::Runtime::dispatch_event`] against P2.5's real
//! [`openapp_text::Caret`] + [`openapp_text::caret::TextModelRegistryImpl`]
//! and P2.2's [`String`]-backed [`openapp_text::TextModel`] reference
//! impl. Synthetic [`UiEvent::ImeComposition`] / [`UiEvent::ImeCommit`]
//! payloads are injected directly via `Runtime::dispatch_event`; the
//! AppKit / NSTextInput floor is covered by P1.6.3's real-AppKit smoke
//! tests in `cargo xtask test-real-winit`.
//!
//! # Substrate choice (P2.6 card Pitfall 6)
//!
//! Regular `cargo test` against the `WidgetApp` __test-support shim,
//! NOT `cargo xtask test-real-winit`. Why: the `xtask` harness is
//! heavy (P1.6.2 — spins up a real winit window, posts events
//! through `NSApp`); the dispatcher logic is pure-Rust and runs
//! against synthetic payloads. The two layers compose: P1.6.3 proves
//! the platform side; P2.6 proves the dispatcher; together they
//! prove production reach (anti-pattern #8 reachability).
//!
//! # Anti-pattern #8 reachability — the dispatcher is production
//!
//! The dispatcher arm in `Runtime::dispatch_event` (the `match event {
//! UiEvent::ImeComposition { .. } => ... }` branch added by P2.6) is
//! NOT inside any `#[cfg(test)]` or `#[cfg(any(test, feature =
//! "__test-support"))]` gate; the production reach is
//! `OpenAppHandler::window_event` (`crates/openapp-platform/src/app.rs`
//! line 583) → `event_translate::translate` → returned `UiEvent::Ime*`
//! → `app.on_event(WindowId, &event)` (line 631) →
//! `WidgetApp::on_event` (`crates/openapp-widget/src/app.rs` line 415)
//! → `Runtime::dispatch_event` → IME dispatch arm. AC #13 + #15 of the
//! P2.6 card enforce this structurally via grep.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::{CursorIcon, EventResult, ImeState, UiEvent, WindowId};
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, TextModel, TextModelId};
use openapp_widget::{
    AccessibilityNode, EventCtx, PaintCtx, Renderable, Runtime, TextModelRegistry, TextModelToken,
    Widget, WidgetArena, WidgetHandle,
};

// ───────────────────────────────────────────────────────────────────────
// Singleton-worker harness — see `runtime.rs::tests_support` rustdoc
// for why this is required (signal-runtime thread-affinity
// invariant; openapp-text Caret + TextModelRegistryImpl both touch
// the signal runtime).
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────
// IME-aware test widget: owns a TextModelToken (registered with the
// arena's text registry) + a real openapp_text::Caret bound to the
// model's TextModelId. The widget's `__ime_caret_set_position` impl
// calls Caret::set_position(pos) verbatim — exercising the AC #17a
// production-reach assertion at the integration-test level (the
// inline runtime::tests::* tests cover the same path with a stub
// registry to avoid the openapp-text compile-time cycle).
// ───────────────────────────────────────────────────────────────────────

struct ImeBoundTextWidget {
    /// Token returned by `arena.text_registry_mut().register_any(...)`
    /// during `__register_text_model`. The dispatcher's IME arm reads
    /// this through `Widget::__ime_text_model_token`.
    token: Cell<TextModelToken>,
    /// The bound Caret. P2.7's TextField will be shaped the same
    /// way (own a Caret + a TextModelToken). The Caret's primary
    /// cursor position is updated in `__ime_caret_set_position`
    /// via `Caret::set_position` — the literal call site of
    /// `Caret::set_position` for the IME dispatcher's reach.
    caret: RefCell<Option<Caret>>,
    /// Pre-construction holding bay for the model — drained by
    /// `__register_text_model`. We use `RefCell<Option<...>>`
    /// because once the model is registered, ownership transfers
    /// to the registry.
    pending_model: RefCell<Option<Box<dyn TextModel>>>,
}

impl ImeBoundTextWidget {
    /// Construct a widget owning a fresh `String`-backed TextModel
    /// with the given initial text. The model is held in
    /// `pending_model` until `arena.insert_dyn` calls
    /// `__register_text_model`, at which point ownership transfers
    /// to the registry and `token` + `caret` are populated.
    fn new(initial_text: &str) -> Self {
        let model: Box<dyn TextModel> =
            Box::new(openapp_text::GapBuffer::from(initial_text.to_string()));
        Self {
            token: Cell::new(TextModelToken::new(0)),
            caret: RefCell::new(None),
            pending_model: RefCell::new(Some(model)),
        }
    }
}

impl Renderable for ImeBoundTextWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ImeBoundTextWidget {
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
    // Editable IME model target — binds a framework `TextModel` token (below).
    // Post the default-DENY flip (`Widget::accepts_text_input` defaults to
    // `false`), this fixture must declare `-> true` or `focused_is_ime_model_
    // target` gates the model path off (the dispatcher never mutates the model).
    fn accepts_text_input(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// Fully construct a Runtime + a bound IME-aware widget + wire its
/// `TextModel` + `Caret` into a fresh
/// `openapp_text::caret::TextModelRegistryImpl`. The model is
/// pre-registered (so we have a stable `TextModelId` to bind the
/// widget's `Caret` to) before the arena swap; the widget's pre-
/// baked `token` + `caret` are then visible to the dispatcher arm
/// through the [`Widget::__ime_text_model_token`] +
/// [`Widget::__ime_caret_set_position`] hooks.
///
/// The arena swap is necessary because `Runtime::new` builds its
/// own arena via [`WidgetArena::new`] (which uses the default-
/// registry factory hook); to inject our pre-populated registry we
/// `mem::swap` the auto-built arena out and ours in. The dispatch
/// arm's production reach through
/// `arena.text_registry_mut().ime_set_composition(...)` lands on
/// the same registry the model was registered into above.
fn make_test_runtime_with_widget(initial_text: &str) -> TestRig {
    // Build a fresh registry + register the model up-front so we
    // have a `TextModelId` we can pre-bake into the widget's bound
    // `Caret`. P2.5's lazy-hook flow (register on insert) doesn't
    // expose the resulting `TextModelId` to the test synchronously,
    // so we use the concrete impl directly.
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> =
        Box::new(openapp_text::GapBuffer::from(initial_text.to_string()));
    let model_id: TextModelId = registry.register(model);
    let token = model_id.to_token();
    let boxed_registry: Box<dyn TextModelRegistry> = Box::new(registry);

    // Construct the runtime + swap our pre-populated arena in via
    // `mem::swap` against the auto-built one (Runtime::new builds
    // its own arena; there's no public Runtime constructor that
    // accepts an arena).
    let mut runtime = Runtime::new(WindowId::MAIN);
    let mut our_arena = WidgetArena::with_registry(boxed_registry);
    std::mem::swap(&mut *runtime.arena_mut(), &mut our_arena);
    drop(our_arena);

    // Build the widget with the pre-baked token + Caret bound to
    // the registered TextModelId. The widget's pending_model
    // holding bay is drained — the model is already in the
    // registry. Cell + RefCell + Cell give the widget interior
    // mutability, so `widget_box` doesn't need `mut`.
    let widget_box = Box::new(ImeBoundTextWidget::new(initial_text));
    widget_box.token.set(token);
    *widget_box.caret.borrow_mut() = Some(Caret::new(model_id));
    widget_box.pending_model.borrow_mut().take();
    // hook-fold — clone the caret before the box moves so we can register the
    // arena-side IME state the dispatcher now reads: the position_usv signal
    // (`caret_position_signal`), a CaretView set_position writer (`caret_view_for`),
    // and the model token (`ime_text_model_for`, the target gate) — the
    // production `register_drop_targets` self-registration this hand-built
    // fixture skips.
    let caret_clone = widget_box
        .caret
        .borrow()
        .as_ref()
        .expect("caret set above")
        .clone();

    let (widget_id, _handle) = runtime.arena_mut().insert_dyn(widget_box);
    runtime
        .arena_mut()
        .register_caret_position(widget_id, caret_clone.placement_signal());
    runtime
        .arena_mut()
        .register_ime_text_model(widget_id, token);
    {
        let set_caret = caret_clone.clone();
        runtime.arena_mut().register_caret_view(
            widget_id,
            caret_clone.caret_view(Rc::new(|| None)).with_set_position(
                openapp_widget::SyncWriter::new(move |usv| {
                    set_caret.set_position(openapp_text::CaretPos(usv))
                }),
            ),
        );
    }
    runtime.set_root(widget_id);

    // Focus the widget so the dispatcher arm targets it on
    // `dispatch_event(&UiEvent::ImeComposition { ... })`.
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));

    TestRig {
        runtime,
        widget_id,
        token,
        model_id,
    }
}

struct TestRig {
    runtime: Runtime,
    widget_id: WidgetId,
    token: TextModelToken,
    /// Held for documentation — the dispatcher reaches the model via
    /// `token`, but tests doing direct registry inspection (rare —
    /// the IME facade is the canonical assertion surface) can use
    /// this id with the concrete `TextModelRegistryImpl`.
    #[allow(dead_code)]
    model_id: TextModelId,
}

// ───────────────────────────────────────────────────────────────────────
// §8.3 #7 — CJK composition produces correct text and caret.
// ───────────────────────────────────────────────────────────────────────

/// §8.3 #7 — CJK composition produces correct text and caret.
///
/// Asserts the canonical Pinyin → Hiragana flow:
/// 1. Initial state: TextModel content empty, ImeState::Idle.
/// 2. `ImeComposition { preedit: "n", cursor: (1, 1) }` →
///    - TextModel composition_range == 0..1, model length 1.
///    - Caret position == 1 (range.start + cursor.0 = 0 + 1).
///    - ImeState::Composing { preedit_text: "n", cursor_range: (1, 1) }.
/// 3. `ImeComposition { preedit: "ni", cursor: (2, 2) }` →
///    - TextModel composition_range == 0..2 (range expanded).
///    - Caret position == 2.
///    - ImeState::Composing { preedit_text: "ni", cursor_range: (2, 2) }.
/// 4. `ImeCommit { text: "你" }` →
///    - TextModel content == "你" (commit replaces preedit per
///      P0.6 module docs lines 92–97).
///    - TextModel length == 3 bytes (UTF-8 encoding of "你").
///    - Caret position == 3 (end of committed text).
///    - ImeState::Idle.
///    - composition_range == None (no residue).
#[test]
fn cjk_composition_produces_correct_text_and_caret() {
    on_main(|| {
        let mut rig = make_test_runtime_with_widget("");

        // Initial state assertions.
        assert_eq!(rig.runtime.ime_state(), ImeState::Idle);
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(0)
        );
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            None
        );

        // Step 1: feed the first preedit "n".
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "n".to_string(),
            cursor: Some((1, 1)),
        });

        // After "n":
        // - composition_range = 0..1
        // - model length = 1 (preedit inserted at byte 0)
        // - Caret position = 0 + 1 = 1
        // - ImeState::Composing { "n", (1, 1) }
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            Some(0..1)
        );
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(1)
        );
        match rig.runtime.ime_state() {
            ImeState::Composing {
                ref preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, "n");
                assert_eq!(cursor_range, (1, 1));
            }
            other => panic!("expected Composing after first preedit; got {:?}", other),
        }
        // Caret position via the widget's __ime_caret_get_position
        // — production reach for the Caret update.
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(1)
        );

        // Step 2: feed "ni" (preedit grows).
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".to_string(),
            cursor: Some((2, 2)),
        });
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            Some(0..2)
        );
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(2)
        );
        match rig.runtime.ime_state() {
            ImeState::Composing {
                ref preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, "ni");
                assert_eq!(cursor_range, (2, 2));
            }
            other => panic!("expected Composing after 'ni'; got {:?}", other),
        }
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(2)
        );

        // Step 3: commit "你" (the canonical CJK output).
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "\u{4F60}".to_string(),
        });
        // After commit: model length = 3 (UTF-8 bytes of "你"),
        // composition_range = None, caret at end.
        //
        // **Phase 3.1 D5 BINDING (post-P3.1.3).** The widget hook
        // `__ime_caret_get_position()` returns a USV-counted value
        // (the dispatcher converted BYTE→USV via `byte_to_caret_pos_for`
        // at the platform boundary before pushing through
        // `__ime_caret_set_position`). "你" is 3 bytes / 1 USV; the
        // caret position is `1`, not `3`. Pre-Phase-3.1 the hook
        // signature carried raw byte units (test pinned `Some(3)`);
        // post-D5 it carries USV units per the D1 widget-hook unit
        // binding.
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(3)
        );
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            None
        );
        assert_eq!(rig.runtime.ime_state(), ImeState::Idle);
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(1)
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// §8.3 #8 — composition cancel restores pre-composition state.
// ───────────────────────────────────────────────────────────────────────

/// §8.3 #8 — composition cancel restores pre-composition state.
///
/// **The bug class CoWriter shipped with for 2 years.** The user
/// types Pinyin "ni" then presses Escape inside the IME candidate
/// window — the OS emits an empty preedit while we were composing,
/// which the [`openapp_platform::ImeStateMachine`] surfaces as
/// `ImeTransition::Disabled`. The dispatcher must:
/// 1. Drop the in-flight preedit ("ni" — 2 bytes) by replacing the
///    composition_range with "".
/// 2. Call `commit_composition` to clear the marker.
/// 3. Restore the focused widget's caret to the pre-composition
///    position (the start of the dropped preedit).
///
/// Pre-state: TextModel content "hello " (6 bytes including the
/// trailing space), Caret at byte 6, ImeState::Idle.
///
/// 1. `ImeComposition { preedit: "n", cursor: (1, 1) }` →
///    - Visible content: "hello n" (8 bytes — model + preedit at
///      6..7).
///    - composition_range = 6..7.
///    - Caret position = 6 + 1 = 7.
///    - ImeState::Composing.
/// 2. `ImeComposition { preedit: "ni", cursor: (2, 2) }` →
///    - Visible content: "hello ni" (9 bytes — preedit grew at
///      6..8).
///    - composition_range = 6..8.
///    - Caret position = 8.
///    - ImeState::Composing { "ni", (2, 2) }.
/// 3. `ImeComposition { preedit: "", cursor: None }` (cancel) →
///    - Model reverts to "hello " (6 bytes).
///    - composition_range = None.
///    - Caret position = 6 (back to pre-composition).
///    - ImeState::Idle.
#[test]
fn composition_cancel_restores_pre_composition_state() {
    on_main(|| {
        let mut rig = make_test_runtime_with_widget("hello ");
        // Pre-state: model length 6, ImeState::Idle.
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(6)
        );
        assert_eq!(rig.runtime.ime_state(), ImeState::Idle);
        // Move caret to byte 6 — matches the test pre-state.
        let _ = rig
            .runtime
            .arena()
            .caret_view_for(rig.widget_id, |v| v.set_position(6));
        // The registered caret-position handle is a read-only derived
        // projection of the canonical caret Signal; it agrees with a bare
        // `set_position` only after derived settlement (a live IME dispatch
        // settles on its own — this pre-state write does not).
        // docs/selection-text-inventory.md, "Settlement and command
        // semantics": read-only projections "do not synchronously refresh
        // themselves when a source is written … read it after normal derived
        // settlement".
        openapp_signals::SignalRuntime::settle_derived();
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(6)
        );

        // Step 1: feed "n". Visible content becomes "hello n".
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "n".to_string(),
            cursor: Some((1, 1)),
        });
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(7)
        );
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            Some(6..7)
        );
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(7)
        );

        // Step 2: feed "ni". Visible content "hello ni".
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".to_string(),
            cursor: Some((2, 2)),
        });
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(8)
        );
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            Some(6..8)
        );
        match rig.runtime.ime_state() {
            ImeState::Composing {
                ref preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, "ni");
                assert_eq!(cursor_range, (2, 2));
            }
            other => panic!("expected Composing 'ni'; got {:?}", other),
        }
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(8)
        );

        // Step 3: cancel (empty preedit while composing).
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        // Model reverts to "hello " (6 bytes).
        assert_eq!(
            rig.runtime.arena().text_registry().ime_text_len(rig.token),
            Some(6)
        );
        // Composition marker cleared.
        assert_eq!(
            rig.runtime
                .arena()
                .text_registry()
                .ime_composition_range(rig.token),
            None
        );
        // ImeState back to Idle.
        assert_eq!(rig.runtime.ime_state(), ImeState::Idle);
        // Caret restored to pre-composition position (byte 6 — the
        // start of the dropped preedit).
        // D1: the caret-position handle is a read-only derived PROJECTION of the
        // canonical caret Signal; under the owner design (option D) an event
        // dispatch no longer settles derived signals synchronously (a live IME
        // dispatch used to, via the retired b46801d00 in-dispatch geometry
        // settle). Settle here so the projection refreshes before the peek —
        // the "read it after normal derived settlement" contract this test
        // cites (docs/selection-text-inventory.md). No asserted value changes.
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            rig.runtime
                .arena()
                .caret_position_signal(rig.widget_id)
                .map(|s| s.peek().usv),
            Some(6)
        );
    });
}
