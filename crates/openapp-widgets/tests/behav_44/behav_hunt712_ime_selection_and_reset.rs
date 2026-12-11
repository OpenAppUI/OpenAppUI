//! hunt712 C2 — **IME pre-dispatch: selection-replace + spurious-reset**.
//!
//! Two confirmed P1 defects in the runtime's IME pre-dispatch path
//! (`crates/openapp-widget/src/runtime.rs`):
//!
//! **(a) SELECTION-REPLACE.** `dispatch_ime_composition` builds its edit range
//! as `caret_byte..caret_byte` from `caret_position_signal` only — the selection
//! anchor is ignored; `dispatch_ime_commit`'s no-active-composition fallback is
//! the same. Normal ASCII typing replaces an active selection
//! (`edit_span_for_insert` → `selection_byte_range` in
//! `crates/openapp-widgets/src/editor/caret_edit.rs`); the IME path must mirror that:
//! "hello" + Cmd+A + IME-commit "か" must yield exactly "か", not "helloか".
//!
//! **(b) SPURIOUS RESET.** `settle_focus_and_ime_for_teardown` runs on a
//! reactive TEARDOWN (`reactive.rs` step 3c) with `old_ids` = that node's dying
//! subtree — every `Dynamic` swap, a `ForEach` rebuild that removes rows, or a
//! `CrossFade` swap that promotes an outgoing (Card
//! TD-teardown-ime-settle-foreach-crossfade). Its D5 defensive block is gated
//! only on the machine being `Composing`: when the composing widget is UNRELATED
//! to the rebuild,
//! the `dying_composing` scan finds nothing and the else-arm hard-resets the
//! machine to `Idle` — while the focused field still holds its marked preedit.
//! An unrelated subtree rebuild must NOT clobber an in-flight composition; the
//! reset is owed only when the composition is genuinely stranded.
//!
//! Band-aid-immune: every arm drives real `UiEvent`s through the production
//! dispatch path (`Runtime::dispatch_event` / `HeadlessHarness::dispatch_event`)
//! and asserts the USER-OBSERVABLE outcomes — the model plaintext read back
//! through the public `TextFieldHandle::text()` and the real machine state via
//! `Runtime::ime_state()`. AP#18: reverting the fix re-REDs arms (a1)/(a2)/(a3)
//! (content shows the append-at-caret defect) and arm (b1) (machine reads
//! `Idle` mid-composition). Arm (b2) is the CONTROL — the existing D4/D5
//! stranded-composition cleanup must stay GREEN before AND after the fix.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{ImeState, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::{
    dynamic, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
    WidgetId,
};
use openapp_widgets::{column, text_field, TextFieldHandle};

// ── `on_main` single-worker serializer (canonical template — task_7cb0d392) ──

use openapp_widgets_testkit::on_main;

// ── Shared fixture pieces ─────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).expect("nz"))
}

/// An IME pre-edit (in-progress composition) of `preedit`, caret at its end.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// An IME commit of `text`.
fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

/// Mount a single root TextField with `content`; return the runtime + the
/// field's arena id + a live handle sharing the model. (Raw per-window
/// `Runtime` — a single leaf insert needs no build session.)
fn single_field_runtime(
    window: u64,
    content: &str,
    painter: &mut MockPainter,
) -> (
    Runtime,
    WidgetId,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = Runtime::new(wid(window));
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        content.to_string(),
    )));
    let handle = builder.handle();
    let (id, _h) = rt.insert_dyn_scoped(Box::new(builder.build()));
    rt.set_root(id);
    pump(&mut rt, painter, 2);
    (rt, id, handle)
}

// ══════════════════════════════════════════════════════════════════════════════
// (a) SELECTION-REPLACE arms
// ══════════════════════════════════════════════════════════════════════════════

/// **(a1) Compose-then-commit over a select-all replaces the whole content.**
///
/// "hello" + Cmd+A + ImeComposition("か") + ImeCommit("か") ⇒ exactly "か".
/// RED at pre-fix HEAD: the composition splices at the caret byte and the
/// selection survives untouched — final content "helloか".
#[test]
fn a1_ime_over_select_all_replaces_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(7121, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;
                {
                    let __w606_closure = &mut (|| -> () {
                        let r = rt
                            .bounds_for_test_support()
                            .get(id)
                            .expect("widget must have post-layout bounds");
                        for ev in {
                            let c = Point::new(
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
                        pump(rt, painter, 1);
                        assert_eq!(
                            rt.focus().focused().map(|h| h.id()),
                            Some(id),
                            "setup: the TextField must be focused before driving IME events"
                        );
                    });
                    __w606_closure()
                }
            };

            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let _ = rt.dispatch_event(&ime_composition("か"));
            let _ = rt.dispatch_event(&ime_commit("か"));
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "か",
                "C2(a1): an IME compose+commit over a Cmd+A select-all must \
                 REPLACE the selection (edit_span_for_insert parity with plain \
                 typing) — 'helloか' means the IME edit range ignored the \
                 selection anchor and spliced at the caret byte"
            );
            // The selection must have collapsed (caret after the commit text).
            assert_eq!(
                handle.caret().expect("caret installed").selection(),
                None,
                "C2(a1): the replaced selection must collapse after the commit"
            );
        });
    });
}

/// **(a2) EDGE — compose-then-commit over a PARTIAL selection replaces only
/// the selected span.**
///
/// "hello" with USV selection 3..5 ("lo") + compose+commit "か" ⇒ "helか".
/// RED at pre-fix HEAD: final content "helloか" (splice-at-caret).
#[test]
fn a2_ime_over_partial_selection_replaces_only_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(7122, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = Point::new(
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
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            // Select "lo" (USV 3..5) through the public Caret selection API.
            handle
                .caret()
                .expect("caret installed post-registration")
                .set_selection(CaretPos(3)..CaretPos(5));

            let _ = rt.dispatch_event(&ime_composition("か"));
            let _ = rt.dispatch_event(&ime_commit("か"));
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "helか",
                "C2(a2): an IME compose+commit over a PARTIAL selection must \
                 replace exactly the selected span"
            );
        });
    });
}

/// **(a3) EDGE — a bare ImeCommit (no prior preedit) over a selection replaces
/// it.** The no-active-composition commit fallback must also be
/// selection-aware. RED at pre-fix HEAD: "helloか".
#[test]
fn a3_bare_commit_over_selection_replaces_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(7123, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = Point::new(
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
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            // Commit with NO prior composition (Cmd+key commit shape).
            let _ = rt.dispatch_event(&ime_commit("か"));
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "か",
                "C2(a3): a bare IME commit (no active composition) over a \
                 select-all must replace the selection, not splice at the caret"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════════
// (b) SPURIOUS-RESET arms — full WidgetApp + HeadlessHarness mounts (reactive
// subtrees require a build session; phase7.3 ADR §3.1).
// ══════════════════════════════════════════════════════════════════════════════

/// An inert leaf (no model, no IME) for the Dynamic branches.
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
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertLeaf"
    }
}

const HARNESS_WIN: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Focus a widget in the harness via the production click seam.
fn harness_click_focus(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    let snap = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .bounds_snapshot_for_test();
    let rect = snap
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, r)| *r)
        .expect("field must be laid out");
    for ev in {
        let __w606_input_0 = rect;
        let r: openapp_geo::space::Rect<openapp_geo::space::Committed> = __w606_input_0;

        let c = Point::new(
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
        let _ = h.dispatch_event(&ev);
    }
    h.tick();
    assert_eq!(
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .focus()
            .focused()
            .map(|f| f.id()),
        Some(id),
        "setup: the TextField must be focused before driving IME events"
    );
}

fn harness_ime_state(h: &HeadlessHarness<WidgetApp>) -> ImeState {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .ime_state()
}

/// **(b1) An UNRELATED Dynamic rebuild must NOT reset an in-flight
/// composition.**
///
/// Tree: `column[ TextField, Dynamic<u32>(InertLeaf) ]`. Focus the field,
/// begin a composition, then flip the Dynamic's key signal (rebuilding ONLY
/// the inert leaf). RED at pre-fix HEAD: the D5 else-arm hard-resets the
/// machine to `Idle` even though the focused field (outside `old_ids`) still
/// holds its marked preedit. After the guard lands, the machine stays
/// `Composing`, the preedit survives, and a subsequent commit lands correctly.
#[test]
fn b1_unrelated_dynamic_rebuild_preserves_active_composition() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let key = Signal::new(1_u32);
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();

        let app = WidgetApp::new_once({
            let key = key.clone();
            move || {
                let unrelated = dynamic(key.clone(), (), |_k: &u32, _| -> InertLeaf { InertLeaf });
                WidgetApp::root(column().child(field).child(unrelated))
            }
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = HARNESS_WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle.widget_id().expect("field id stamped at insert");
        harness_click_focus(&mut h, field_id);

        // Begin a real composition in the (unrelated-to-the-Dynamic) field.
        let _ = h.dispatch_event(&ime_composition("か"));
        assert!(
            matches!(harness_ime_state(&h), ImeState::Composing { .. }),
            "setup: the machine must be Composing after the preedit; got {:?}",
            harness_ime_state(&h)
        );
        assert_eq!(handle.text(), "か", "setup: preedit is in the model");

        // ── Rebuild the UNRELATED Dynamic (its dying subtree owns no
        //    composition). ────────────────────────────────────────────────────
        key.set(2);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert!(
            matches!(harness_ime_state(&h), ImeState::Composing { .. }),
            "C2(b1): an UNRELATED Dynamic rebuild must not force-reset the IME \
             state machine mid-composition — the focused field (outside old_ids) \
             still holds its marked preedit. Got {:?} — the D5 else-arm \
             hard-reset a non-stranded composition.",
            harness_ime_state(&h)
        );
        assert_eq!(
            handle.text(),
            "か",
            "C2(b1): the marked preedit must survive the unrelated rebuild"
        );
        assert_eq!(
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .focus()
                .focused()
                .map(|f| f.id()),
            Some(field_id),
            "C2(b1): focus must stay on the composing field across the rebuild"
        );

        // The composition then commits normally (replaces the preedit).
        let _ = h.dispatch_event(&ime_commit("が"));
        h.tick();
        assert_eq!(
            handle.text(),
            "が",
            "C2(b1): the commit must replace the surviving preedit"
        );
        assert!(
            matches!(harness_ime_state(&h), ImeState::Idle),
            "C2(b1): post-commit the machine settles to Idle; got {:?}",
            harness_ime_state(&h)
        );
    });
}

/// Single concrete host wrapping a heterogeneous branch for the raw-Runtime
/// control arm (the `phase1_dynamic_four_state_pixel.rs` `BoxedHost` shape, as
/// in the landed B10 teardown witness `behav_p5_3_teardown_ime_reset.rs`).
struct BoxedHost {
    inner: RefCell<Option<Box<dyn Widget>>>,
    child: RefCell<Vec<WidgetId>>,
}
impl BoxedHost {
    fn new(inner: Box<dyn Widget>) -> Self {
        Self {
            inner: RefCell::new(Some(inner)),
            child: RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for BoxedHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoxedHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoxedHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

/// **(b2) CONTROL — a rebuild that DOES tear down the composing field still
/// cancels + resets (the existing D4/D5 stranded-composition cleanup must
/// survive the guard).** GREEN before AND after the fix. Raw per-window
/// `Runtime` + `BoxedHost` (the landed B10 shape) so the observable is the
/// teardown settle itself.
#[test]
fn b2_control_rebuild_tearing_down_composing_field_still_resets() {
    assert_rebuild_cancels_composing_descendant(false);
}

#[test]
fn rebuild_cancels_composing_descendant_after_focus_was_cleared() {
    assert_rebuild_cancels_composing_descendant(true);
}

fn assert_rebuild_cancels_composing_descendant(clear_focus: bool) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(wid(7125));
            let mut painter = MockPainter::new();

            let state = Signal::new(0_i32); // 0 = field mounted, 1 = torn down
            let model: Rc<RefCell<Option<EditHistory<openapp_text::GapBuffer>>>> =
                Rc::new(RefCell::new(Some(EditHistory::new(
                    openapp_text::GapBuffer::from("hello".to_string()),
                ))));
            let handle_cell: Rc<
                RefCell<Option<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>,
            > = Rc::new(RefCell::new(None));

            let node = dynamic(state.clone(), (), {
                let model = Rc::clone(&model);
                let handle_cell = Rc::clone(&handle_cell);
                move |k: &i32, _| -> BoxedHost {
                    let inner: Box<dyn Widget> = if *k == 0 {
                        let m = model
                            .borrow_mut()
                            .take()
                            .expect("mounted branch built exactly once");
                        let builder = text_field(m);
                        *handle_cell.borrow_mut() = Some(builder.handle());
                        Box::new(builder.build())
                    } else {
                        Box::new(InertLeaf)
                    };
                    BoxedHost::new(inner)
                }
            });

            let (node_id, _h) = rt.insert_dyn_scoped(Box::new(node));
            rt.set_root(node_id);

            // Finalize the Dynamic against the runtime's rebuild queue
            // (idempotent — the landed B10 witness idiom).
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<openapp_widget::Dynamic<i32>>()
                    .expect("node is Dynamic<i32>");
                node.finalize(queue);
            }

            pump(&mut rt, &mut painter, 2);

            let handle = handle_cell
                .borrow()
                .clone()
                .expect("mounted branch built the field");
            let field_id = handle.widget_id().expect("field id stamped");
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = field_id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = Point::new(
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
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            let _ = rt.dispatch_event(&ime_composition("か"));
            assert!(
                matches!(rt.ime_state(), ImeState::Composing { .. }),
                "setup: Composing before the teardown swap; got {:?}",
                rt.ime_state()
            );

            if clear_focus {
                // Model an already-cleared focus identity with a still-marked
                // descendant. Delivering an ordinary queued blur would instead
                // COMMIT composition before teardown, a different valid path.
                rt.focus_mut().blur();
                let notifications = rt.focus_mut().drain_focus_events_for_test_support();
                assert!(notifications
                    .iter()
                    .any(|(target, event)| target.id() == field_id
                        && matches!(event, UiEvent::FocusLost)));
                assert!(rt.focus().focused().is_none());
                let arena = rt.arena();
                let token = arena
                    .ime_text_model_for(field_id)
                    .expect("nested editor token stays registered");
                assert!(
                    arena.text_registry().ime_composition_range(token).is_some(),
                    "precondition: focus is gone but outgoing model is still marked"
                );
                assert!(matches!(rt.ime_state(), ImeState::Composing { .. }));
            }
            // ── THE SWAP tears down the composing focused field. ─────────────
            state.set(1);
            pump(&mut rt, &mut painter, 2);

            assert!(
                matches!(rt.ime_state(), ImeState::Idle),
                "C2(b2) CONTROL: tearing down the composing field must still \
                 settle the machine to Idle (D4/D5 cleanup preserved); got {:?}",
                rt.ime_state()
            );
            assert_eq!(
                handle.text(),
                "hello",
                "C2(b2) CONTROL: the orphaned preedit is CANCELLED (dropped), \
                 not committed — the model reverts to its pre-composition text"
            );
        });
    });
}
