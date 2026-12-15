//! Card TD-teardown-ime-settle-foreach-crossfade (#7) — **swapping AWAY from a
//! focused composing subtree via `CrossFade` must SETTLE the IME (state machine
//! + the process-global platform IME facade), on BOTH the fade and the
//! reduce-motion instant-swap paths — exactly like `Dynamic` does.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `CrossFade::rebuild` promotes the prior incoming to OUTGOING and tears it down
//! two ways: instantly (`remove_widget(outgoing)` in `rebuild`) under
//! reduce-motion, or DEFERRED to the `paint` completion poll (`ctx.queue_drop`)
//! on the fade path. Neither called `settle_focus_and_ime_for_teardown`, so
//! swapping away from a FOCUSED, COMPOSING subtree:
//!   - stranded the `ImeStateMachine` in `Composing` (`Runtime::ime_state()`
//!     never returned to `Idle`), and
//!   - left the outgoing subtree's preedit leaked into the process-global
//!     platform IME facade (`openapp_platform::ime_state_for(window)` stuck at
//!     `Composing { preedit_text, .. }`).
//! The FADE path's actual teardown site (`paint` completion poll) holds only a
//! `&PaintCtx` — no `&mut Runtime` — so the settle MUST run at swap time in
//! `rebuild`, BEFORE the reduce-motion branch, covering BOTH paths with one call
//! (the fix this card lands). This witness drives the swap through the
//! production `drive_reactive_rebuilds` path and reads the settle observables
//! for reduce_motion = false (fade) AND reduce_motion = true (instant).
//!
//! # The observables (NOT source strings, NOT return values)
//!
//!   1. `Runtime::ime_state()` — the REAL `ImeStateMachine` state.
//!   2. `openapp_platform::ime_state_for(window).peek()` — the REAL
//!      process-global per-window IME-state facade signal.
//! Both must read `ImeState::Idle` immediately after the swap rebuild.
//!
//! # AP#18 revert-replay
//!
//! Neuter the `CrossFade::rebuild` `settle_focus_and_ime_for_teardown` call →
//! the outgoing composing subtree again strands the machine + facade at
//! `Composing` → both assertions re-RED on BOTH paths. DO NOT delete /
//! `#[ignore]` / weaken / invert.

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
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena,
};
use openapp_widgets::{text_field, TextFieldHandle};

// ── `on_main` single-worker serializer (canonical template — task_7cb0d392) ──

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// Key 0 mounts the IME-capable TextField (the subtree we focus + compose in +
/// swap away from); key 1 mounts an inert leaf.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Panel {
    Editable,
    Inert,
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).expect("nz"))
}

/// An inert leaf (no model, no IME) for the `Inert` branch.
struct InertLeaf;
impl Renderable for InertLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertLeaf"
    }
}

/// The ROOT — fixed viewport so the dirty cascade stops here; holds the
/// `CrossFade` node as its single child (verbatim shape from the landed
/// `behav_p58_crossfade_reduce_motion_instant_swap.rs` witness).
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

/// The CrossFade node id (Root's single child).
fn crossfade_node_id(rt: &Runtime, root_id: WidgetId) -> WidgetId {
    let mut kids = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root present")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        1,
        "Root has exactly one child (the CrossFade node)"
    );
    kids[0]
}

/// Drive: mount a CrossFade whose `Editable` panel is a focused, composing
/// TextField; swap the key to `Inert`; return the post-swap
/// `(machine ImeState, process-global facade ImeState)`.
///
/// `reduce_motion` selects the teardown path: `true` = instant-swap
/// (`remove_widget(outgoing)` in `rebuild`), `false` = fade (deferred teardown).
/// The settle runs at swap time in `rebuild` regardless, so BOTH must settle.
fn compose_then_swap_away(
    window: u64,
    preedit: &'static str,
    reduce_motion: bool,
) -> (ImeState, ImeState) {
    openapp_text::install_default_text_model_registry_factory();

    let scope = SignalScope::new();
    let out = scope.run(|| {
        openapp_widget::animation::set_reduce_motion_for_test(reduce_motion);

        let mut rt = Runtime::new(wid(window));
        let mut painter = MockPainter::new();

        // Keying signal OUTSIDE `build`; start on the editable panel.
        let key = Signal::new(Panel::Editable);

        // Stash the editable panel's live handle so we can address + focus it.
        let handle_cell: Rc<
            RefCell<Option<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>,
        > = Rc::new(RefCell::new(None));

        let node: CrossFade<Panel> = crossfade_from(key.clone(), {
            let handle_cell = Rc::clone(&handle_cell);
            move |k: &Panel| -> Box<dyn Widget> {
                match k {
                    Panel::Editable => {
                        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
                        *handle_cell.borrow_mut() = Some(builder.handle());
                        Box::new(builder.build())
                    }
                    Panel::Inert => Box::new(InertLeaf),
                }
            }
        });

        let root = Root::new(node);
        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        rt.set_root(root_id);

        let node_id = crossfade_node_id(&rt, root_id);

        // Install the keying trigger (the production app does this after mount).
        let queue = rt.reactive_rebuild_queue_clone_for_test();
        {
            let arena_ref = rt.arena();
            let w = arena_ref.get(node_id).expect("node resident");
            let node = (w as &dyn std::any::Any)
                .downcast_ref::<CrossFade<Panel>>()
                .expect("node is CrossFade<Panel>");
            node.finalize(queue);
        }

        // Settle the initial build (layout + bounds for the field).
        rt.layout(VIEWPORT);
        pump(&mut rt, &mut painter, 2);

        let field_id = handle_cell
            .borrow()
            .as_ref()
            .expect("editable panel built")
            .widget_id()
            .expect("field id stamped at insert");

        // Click to focus the editable panel.
        let rect = rt
            .bounds_for_test_support()
            .get(field_id)
            .expect("editable panel must have post-layout bounds");
        for ev in {
            let __w606_input_0 = rect;
            let r: openapp_geo::space::Rect<openapp_geo::space::Committed> = __w606_input_0;

            let c = openapp_geo::space::Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            );
            [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ]
        } {
            let _ = rt.dispatch_event(&ev);
        }
        pump(&mut rt, &mut painter, 1);
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(field_id),
            "setup: the editable panel must be focused before composing"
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
            "setup: the process-global IME facade must reflect Composing before the swap; got {:?}",
            openapp_platform::ime_state_for(wid(window)).peek()
        );

        // ── THE SWAP: fade/instant AWAY from the composing panel. Drive the
        //    reactive rebuild through the EXACT Step-4 flush + Step-5 drain the
        //    tick performs (the `behav_p58_crossfade_reduce_motion_instant_swap`
        //    idiom) — the settle runs at swap time in `rebuild` on BOTH paths, so
        //    the observable is read immediately after the rebuild. ──────────────
        key.set(Panel::Inert);
        rt.drive_reactive_rebuilds_for_test_support();

        let machine = rt.ime_state();
        let facade = openapp_platform::ime_state_for(wid(window)).peek();
        (machine, facade)
    });

    // Cleanup for the next test on the shared worker thread.
    openapp_widget::animation::set_reduce_motion_for_test(false);
    out
}

/// **#7 (FADE path) — swapping away from a focused composing panel settles the
/// machine + facade to Idle (reduce_motion = false).**
#[test]
fn crossfade_fade_swap_away_from_composing_settles_ime() {
    let (machine, facade) = on_main(|| compose_then_swap_away(7141, "か", false));

    assert!(
        matches!(machine, ImeState::Idle),
        "#7 (fade): a CrossFade swap AWAY from a focused composing panel must \
         settle the ImeStateMachine to Idle (like Dynamic does). Got {machine:?} — \
         a stuck-Composing machine means CrossFade::rebuild tore the outgoing panel \
         down WITHOUT calling settle_focus_and_ime_for_teardown (the fade path \
         defers teardown to the paint completion poll, which has no &mut Runtime to \
         settle through — so the swap-time settle is the only fix)."
    );
    assert!(
        matches!(facade, ImeState::Idle),
        "#7 (fade): the process-global IME facade must NOT leak the outgoing \
         panel's preedit — it must read Idle after the swap. Got {facade:?}."
    );
}

/// **#7 (INSTANT / reduce-motion path) — same, with reduce_motion = true so the
/// outgoing panel is `remove_widget`'d in `rebuild`.**
#[test]
fn crossfade_reduce_motion_swap_away_from_composing_settles_ime() {
    let (machine, facade) = on_main(|| compose_then_swap_away(7142, "か", true));

    assert!(
        matches!(machine, ImeState::Idle),
        "#7 (instant): a reduce-motion CrossFade swap away from a focused composing \
         panel must settle the ImeStateMachine to Idle. Got {machine:?}."
    );
    assert!(
        matches!(facade, ImeState::Idle),
        "#7 (instant): the process-global IME facade must read Idle after the \
         instant swap. Got {facade:?}."
    );
}
