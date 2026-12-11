//! Card TD-teardown-ime-settle-foreach-crossfade (#6) — **removing a focused
//! composing row via `for_each` must SETTLE the IME (state machine + the
//! process-global platform IME facade), exactly like `Dynamic` does.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `Runtime::settle_focus_and_ime_for_teardown` (`runtime.rs`) is the ONE
//! mechanism that, when a reactive node tears a subtree down, drives a
//! synchronous `FocusLost` to the still-live dying focused id (D4) and settles
//! the [`ImeStateMachine`] back to `Idle` — reverting the orphaned marked
//! preedit (D5). Before this card its SOLE call site was `Dynamic::rebuild`
//! (`reactive.rs`). `ForEach::rebuild`'s remove loop `remove_widget`'d + dropped
//! each removed row with NO settle, so removing a FOCUSED, COMPOSING row:
//!   - stranded the `ImeStateMachine` in `Composing` (`Runtime::ime_state()`
//!     never returned to `Idle`), and
//!   - left the dead row's preedit leaked into the process-global platform IME
//!     facade (`openapp_platform::ime_state_for(window)` — the per-window
//!     `Signal<ImeState>` the OS-side `WindowHandle::ime_state` reader observes —
//!     stuck at `Composing { preedit_text, .. }`).
//!
//! # The observables (NOT source strings, NOT return values)
//!
//!   1. `Runtime::ime_state()` — the REAL `ImeStateMachine` state
//!      (`ime_state_machine.borrow().state().clone()`).
//!   2. `openapp_platform::ime_state_for(window).peek()` — the REAL
//!      process-global per-window IME-state facade signal.
//! Both must read `ImeState::Idle` after a compose-then-remove.
//!
//! # Harness (matches the landed `Dynamic` teardown witnesses)
//!
//! Raw per-window `Runtime` + `rt.tick` — the EXACT shape of the landed
//! `behav_p5_3_teardown_ime_reset.rs` (B10) and `behav_hunt712_..` (b2)
//! IME-teardown witnesses. The reactive rebuild + deferred teardown run through
//! the production `flush_signals` + `drain_reactive_rebuilds` + next-tick
//! `drop_queue` drain; the observable is read after the settle. (The app-level
//! `WidgetApp::draw` post-layout focus re-dispatch is a DISTINCT, pre-existing
//! shared-mechanism concern and is intentionally out of this behavioral
//! witness — see the card report.)
//!
//! # AP#18 revert-replay
//!
//! Neuter the `ForEach::rebuild` `settle_focus_and_ime_for_teardown` call (the
//! fix this card lands) → the removed composing row again strands the machine +
//! facade at `Composing` → both assertions re-RED. DO NOT delete / `#[ignore]` /
//! weaken / invert.
//!
//! # Adversarial input
//!
//! One CJK arm (`か`) and one ASTRAL-EMOJI arm (`😀`, a UTF-16 surrogate pair) —
//! the historical byte↔USV boundary-conversion bug triggers exercised through
//! the teardown model-revert (`revert_ime_composition_for_widget`).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_text::EditHistory;
use openapp_widget::{
    for_each, ForEach, LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena,
};
use openapp_widgets::{text_field, TextField, TextFieldHandle};

// ── `on_main` single-worker serializer (canonical template — task_7cb0d392) ──

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// The removed row's key (the FIRST, focused row).
const FOCUSED_KEY: u64 = 10;
/// A surviving sibling key (so the removal is a real diff, not an empty list).
const SURVIVOR_KEY: u64 = 20;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).expect("nz"))
}

/// The ROOT — fixed viewport so the dirty cascade stops here; holds the
/// `ForEach` node as its single child (mirrors the landed CrossFade witness's
/// `Root`).
struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}
// This standalone root has no transform or scrolling; native click coordinates
// therefore equal its canonical allocation center. This is a fixture oracle.

fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// The `ForEach<u64>` node id under `root_id` (its single child).
fn for_each_node_id(rt: &Runtime, root_id: WidgetId) -> WidgetId {
    let mut kids = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root present")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        1,
        "Root has exactly one child (the ForEach node)"
    );
    kids[0]
}

/// Drive the whole scenario for a given `preedit`, returning
/// `(machine ImeState, process-global facade ImeState, focused-row still present?)`.
fn compose_then_remove_focused_row(
    window: u64,
    preedit: &'static str,
) -> (ImeState, ImeState, bool) {
    openapp_text::install_default_text_model_registry_factory();

    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(wid(window));
        let mut painter = MockPainter::new();

        // Two rows: FOCUSED_KEY (focus + compose + remove) and a SURVIVOR_KEY
        // sibling. Keys live OUTSIDE the view closure so they survive the diff.
        let keys = Signal::new(vec![FOCUSED_KEY, SURVIVOR_KEY]);

        // Stash the focused row's live handle so we can address its widget id.
        let focused_handle: Rc<RefCell<Option<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>> =
            Rc::new(RefCell::new(None));

        let node: ForEach<u64> = for_each(
            {
                let keys = keys.clone();
                move || keys.get()
            },
            |k: &u64| *k,
            {
                let focused_handle = Rc::clone(&focused_handle);
                move |k: &u64| -> TextField<EditHistory<openapp_text::GapBuffer>> {
                    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
                    if *k == FOCUSED_KEY {
                        *focused_handle.borrow_mut() = Some(builder.handle());
                    }
                    builder.build()
                }
            },
        );

        let root = Root::new(node);
        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        rt.set_root(root_id);

        let node_id = for_each_node_id(&rt, root_id);

        // Install the keying trigger (the production app does this after mount).
        let queue = rt.reactive_rebuild_queue_clone_for_test();
        {
            let arena_ref = rt.arena();
            let w = arena_ref.get(node_id).expect("node resident");
            let node = (w as &dyn std::any::Any)
                .downcast_ref::<ForEach<u64>>()
                .expect("node is ForEach<u64>");
            node.finalize(queue);
        }

        // Settle the initial build (layout + bounds for the rows).
        rt.layout(VIEWPORT);
        pump(&mut rt, &mut painter, 2);

        let field_id = focused_handle
            .borrow()
            .as_ref()
            .expect("focused row built")
            .widget_id()
            .expect("focused row id stamped at insert");

        // Click to focus the FIRST row (the production click→focus seam).
        let rect = rt
            .bounds_for_test_support()
            .get(field_id)
            .expect("focused row must have post-layout bounds");
        for ev in { let __w606_input_0 = rect; let r: openapp_geo::space::Rect<openapp_geo::space::Committed> = __w606_input_0;

    let c = openapp_geo::space::Point::new (
         r.origin.x + r.size.width * 0.5,
         r.origin.y + r.size.height * 0.5,
    );
    [
        openapp_platform::input_recipe::MouseDown {
            pos: c,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }.build(),
        openapp_platform::input_recipe::MouseUp {
            pos: c,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }.build(),
    ]

} {
            let _ = rt.dispatch_event(&ev);
        }
        pump(&mut rt, &mut painter, 1);
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(field_id),
            "setup: the focused row's TextField must be focused before composing"
        );

        // Begin a real IME composition → machine + facade Composing.
        let _ = rt.dispatch_event(&ime_composition(preedit));
        pump(&mut rt, &mut painter, 1);
        assert!(
            matches!(rt.ime_state(), ImeState::Composing { .. }),
            "setup: the ImeComposition must transition the machine to Composing; got {:?}",
            rt.ime_state()
        );
        assert!(
            matches!(
                openapp_platform::ime_state_for(wid(window)).peek(),
                ImeState::Composing { .. }
            ),
            "setup: the process-global IME facade must reflect Composing before the removal; got {:?}",
            openapp_platform::ime_state_for(wid(window)).peek()
        );

        // ── THE REMOVAL: drop the FOCUSED, COMPOSING row from the list (keep the
        //    survivor). `for_each`'s remove loop must reach the teardown settle so
        //    the machine + facade return to Idle. Pump ≥2 frames (deferred removal
        //    lands 1 frame later + the drop queue drains at the next tick top). ────
        keys.set(vec![SURVIVOR_KEY]);
        pump(&mut rt, &mut painter, 3);

        let machine = rt.ime_state();
        let facade = openapp_platform::ime_state_for(wid(window)).peek();
        let row_present = rt.arena().get(field_id).is_some();

        (machine, facade, row_present)
    })
}

/// **#6 (CJK) — removing a focused composing `か` row settles the machine +
/// facade to Idle.**
#[test]
fn foreach_remove_focused_composing_row_settles_ime_cjk() {
    let (machine, facade, row_present) = on_main(|| compose_then_remove_focused_row(7131, "か"));

    assert!(
        !row_present,
        "#6 sanity: the focused row must actually be torn down by the for_each \
         removal (arena slot gone) — otherwise the settle assertions are vacuous"
    );
    assert!(
        matches!(machine, ImeState::Idle),
        "#6: removing a focused COMPOSING `for_each` row must settle the \
         ImeStateMachine back to Idle (like Dynamic does). Got {machine:?} — a \
         stuck-Composing machine means ForEach::rebuild's remove loop tore the row \
         down WITHOUT calling settle_focus_and_ime_for_teardown."
    );
    assert!(
        matches!(facade, ImeState::Idle),
        "#6: the process-global platform IME facade (ime_state_for) must NOT leak \
         the dead row's preedit — it must read Idle after the removal. Got \
         {facade:?}."
    );
}

/// **#6 (ASTRAL EMOJI) — removing a focused composing `😀` (surrogate-pair) row
/// settles the machine + facade to Idle.** Exercises the byte↔USV boundary
/// conversion through the teardown model-revert.
#[test]
fn foreach_remove_focused_composing_row_settles_ime_astral() {
    let (machine, facade, row_present) = on_main(|| compose_then_remove_focused_row(7132, "😀"));

    assert!(
        !row_present,
        "#6 sanity (astral): the focused row must actually be torn down"
    );
    assert!(
        matches!(machine, ImeState::Idle),
        "#6 (astral): removing a focused composing row whose preedit is an astral \
         emoji (UTF-16 surrogate pair) must still settle the machine to Idle. Got \
         {machine:?}."
    );
    assert!(
        matches!(facade, ImeState::Idle),
        "#6 (astral): the process-global IME facade must read Idle (no leaked \
         surrogate-pair preedit) after the removal. Got {facade:?}."
    );
}
