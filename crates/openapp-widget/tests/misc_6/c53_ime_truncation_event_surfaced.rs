//! **C53 — end-to-end witness: the IME-composition-truncated event reaches
//! the dispatch/app layer.**
//!
//! Finding C53 (docs/architectural_debt.md Entry 22) shipped a 1 MB hard cap
//! on incoming IME composition strings (`MAX_IME_COMPOSITION_BYTES`,
//! `ImeStateMachine::on_preedit` truncates over-cap preedits to a UTF-8 char
//! boundary). The *memory* half — the cap — is load-bearing and covered by
//! `crates/openapp-platform/tests/misc_4/ime_composition_cap_c53.rs`. The
//! *event-delivery* half is what this test pins: when an over-cap preedit is
//! driven through the **real runtime dispatch path**
//! ([`Runtime::dispatch_event`] → the `UiEvent::ImeComposition` arm →
//! `Runtime::dispatch_ime_composition`), the runtime must SURFACE a
//! [`UiEvent::ImeCompositionTruncated`] into the same dispatch pipeline every
//! other `UiEvent` flows through, so apps/diagnostics actually receive it.
//!
//! # Why this is a runtime-dispatch witness, not a direct-drain unit test
//!
//! `ImeStateMachine::take_truncation_event()` returns the event, but that is
//! an internal drain method. This test NEVER calls `take_truncation_event`
//! directly. Instead it focuses a widget whose `Widget::handle`
//! **records every `UiEvent::ImeCompositionTruncated` it is dispatched**, then
//! drives one over-cap `UiEvent::ImeComposition` through
//! `Runtime::dispatch_event`. The observed event proves the runtime drained
//! the pending truncation and re-injected it through the dispatch pipeline
//! (the production reach is `OpenAppHandler::window_event` →
//! `WidgetApp::on_event` → `Runtime::dispatch_event`).
//!
//! **Mutation-resistance witness.** If the wiring that drains
//! `take_truncation_event()` after `on_preedit` and re-dispatches the
//! resulting `UiEvent::ImeCompositionTruncated` is removed, the over-cap
//! preedit is still truncated in the state machine (the cap test stays
//! green) but the observing widget's `handle` is never reached for the
//! truncation event — `observed.len() == 0` and this test FAILS RED.

use std::cell::{Cell, RefCell};

use openapp_platform::ime::MAX_IME_COMPOSITION_BYTES;
use openapp_platform::{CursorIcon, EventResult, UiEvent, WindowId};
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, TextModel, TextModelId};
use openapp_widget::{
    AccessibilityNode, EventCtx, PaintCtx, Renderable, Runtime, TextModelRegistry, TextModelToken,
    Widget, WidgetArena, WidgetHandle,
};

// ───────────────────────────────────────────────────────────────────────
// Singleton-worker harness — see `p2_6_ime_dispatcher.rs` for why this is
// required (signal-runtime thread-affinity invariant; openapp-text Caret +
// TextModelRegistryImpl both touch the signal runtime).
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────
// Observing IME-aware widget. Same shape as the P2.6 dispatcher test's
// `ImeBoundTextWidget` (owns a TextModelToken + a real Caret), PLUS its
// `Widget::handle` records every `UiEvent::ImeCompositionTruncated`
// dispatched to it. The recorded `(original_len, truncated_len)` pairs are
// the load-bearing witness that the runtime re-injected the truncation
// event into the dispatch pipeline.
// ───────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct TruncationLog(std::rc::Rc<RefCell<Vec<(usize, usize)>>>);

impl TruncationLog {
    fn new() -> Self {
        TruncationLog(std::rc::Rc::new(RefCell::new(Vec::new())))
    }
    fn observed(&self) -> Vec<(usize, usize)> {
        self.0.borrow().clone()
    }
}

struct ObservingImeWidget {
    token: Cell<TextModelToken>,
    caret: RefCell<Option<Caret>>,
    pending_model: RefCell<Option<Box<dyn TextModel>>>,
    /// Every `ImeCompositionTruncated` event this widget's `handle`
    /// receives is appended here as `(original_len, truncated_len)`.
    truncations: TruncationLog,
}

impl ObservingImeWidget {
    fn new(initial_text: &str, truncations: TruncationLog) -> Self {
        let model: Box<dyn TextModel> =
            Box::new(openapp_text::GapBuffer::from(initial_text.to_string()));
        Self {
            token: Cell::new(TextModelToken::new(0)),
            caret: RefCell::new(None),
            pending_model: RefCell::new(Some(model)),
            truncations,
        }
    }
}

impl Renderable for ObservingImeWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ObservingImeWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The load-bearing observation: record the truncation event the
        // runtime re-injected into the dispatch pipeline. We deliberately
        // do NOT touch `ImeStateMachine::take_truncation_event` — this is
        // the dispatch/app layer observing a real dispatched `UiEvent`.
        if let UiEvent::ImeCompositionTruncated {
            original_len,
            truncated_len,
        } = event
        {
            self.truncations
                .0
                .borrow_mut()
                .push((*original_len, *truncated_len));
            return EventResult::Handled;
        }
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
    // Editable IME model target — binds a framework `TextModel` token (via
    // `make_test_runtime_with_widget`), so the runtime's over-cap truncation is
    // re-injected through the model path. Post the default-DENY flip
    // (`Widget::accepts_text_input` defaults to `false`), this fixture must
    // declare `-> true` or `focused_is_ime_model_target` gates the model path
    // off and no `ImeCompositionTruncated` is ever surfaced.
    fn accepts_text_input(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

struct TestRig {
    runtime: Runtime,
    truncations: TruncationLog,
}

/// Build a Runtime + a focused IME-aware observing widget. Mirrors
/// `p2_6_ime_dispatcher.rs::make_test_runtime_with_widget`.
fn make_test_runtime_with_widget(initial_text: &str) -> TestRig {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> =
        Box::new(openapp_text::GapBuffer::from(initial_text.to_string()));
    let model_id: TextModelId = registry.register(model);
    let token = model_id.to_token();
    let boxed_registry: Box<dyn TextModelRegistry> = Box::new(registry);

    let mut runtime = Runtime::new(WindowId::MAIN);
    let mut our_arena = WidgetArena::with_registry(boxed_registry);
    std::mem::swap(&mut *runtime.arena_mut(), &mut our_arena);
    drop(our_arena);

    let truncations = TruncationLog::new();
    let widget_box = Box::new(ObservingImeWidget::new(initial_text, truncations.clone()));
    widget_box.token.set(token);
    *widget_box.caret.borrow_mut() = Some(Caret::new(model_id));
    widget_box.pending_model.borrow_mut().take();
    // hook-fold — clone the caret before the box moves so we can register the
    // arena-side IME state the dispatcher now reads: the position_usv signal
    // (`caret_position_signal`), a CaretView set_position writer (`caret_view_for`),
    // and the model token (`ime_text_model_for`, the target gate).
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
            caret_clone
                .caret_view(std::rc::Rc::new(|| None))
                .with_set_position(openapp_widget::SyncWriter::new(move |usv| {
                    set_caret.set_position(openapp_text::CaretPos(usv))
                })),
        );
    }
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));

    TestRig {
        runtime,
        truncations,
    }
}

/// **C53 end-to-end witness.** An over-cap `UiEvent::ImeComposition` driven
/// through `Runtime::dispatch_event` results in a
/// `UiEvent::ImeCompositionTruncated` being OBSERVED by the focused widget's
/// `Widget::handle` (the dispatch/app layer), carrying the original +
/// truncated byte lengths — WITHOUT this test calling
/// `take_truncation_event()`.
#[test]
fn over_cap_preedit_surfaces_truncation_event_to_dispatch_layer() {
    on_main(|| {
        let rig = make_test_runtime_with_widget("");
        let mut rig = rig;

        // Build an over-cap preedit: cap + 100 bytes of ASCII 'a' (ASCII so
        // every byte is its own char boundary; truncation lands exactly on
        // the cap).
        let original_len = MAX_IME_COMPOSITION_BYTES + 100;
        let preedit = "a".repeat(original_len);

        // Drive it through the REAL dispatch path. No direct call to
        // `take_truncation_event` anywhere.
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: None,
        });

        // The observing widget's `handle` must have seen exactly one
        // truncation event carrying (original_len, MAX_IME_COMPOSITION_BYTES).
        let observed = rig.truncations.observed();
        assert_eq!(
            observed.len(),
            1,
            "exactly one ImeCompositionTruncated event must reach the \
             dispatch/app layer for one over-cap preedit; observed {observed:?}. \
             If this is 0, the runtime constructed the event via \
             take_truncation_event() but never injected it into the dispatch \
             pipeline — the C53 event-delivery half is unwired."
        );
        assert_eq!(
            observed[0],
            (original_len, MAX_IME_COMPOSITION_BYTES),
            "the surfaced event must carry the original byte length and the \
             truncated (= cap) byte length"
        );
    });
}

/// An UNDER-cap preedit driven through the same dispatch path surfaces NO
/// truncation event — the wiring must not spuriously fire.
#[test]
fn under_cap_preedit_surfaces_no_truncation_event() {
    on_main(|| {
        let mut rig = make_test_runtime_with_widget("");

        let preedit = "a".repeat(1024);
        let _ = rig.runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit,
            cursor: None,
        });

        assert!(
            rig.truncations.observed().is_empty(),
            "an under-cap preedit must not surface any ImeCompositionTruncated \
             event; observed {:?}",
            rig.truncations.observed()
        );
    });
}
