//! **G39(a) — RichDocAreaHandle selected-block exposure witnesses.**
//!
//! The widget owns atomic block selection (`selected_atomic` — click a
//! rule/embed/table/break and it selects as a unit), but before this card the
//! identity was only reachable as a `_for_test` accessor on the WIDGET: an
//! app could not know what to outline outside a paint callback, so the
//! CoWriter port's `render_block_overlays` chrome (outline + eight handles)
//! had nothing to key off. This card projects it onto the handle in K2 form:
//! [`RichDocAreaHandle::selected_block`] (re-validated getter) +
//! [`RichDocAreaHandle::selected_block_signal`] (a reactive `derived` the
//! overlay chrome re-renders from).
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are the handle's REAL reads after REAL dispatched clicks: the
//! getter flips `None → Some(rule)` on an atomic click and back on a
//! paragraph click; the signal is observed through a live `effect` (re-runs
//! iff the derived value actually changed); and the stale-index arm proves
//! the RE-VALIDATION — after `undo()` removes the selected block out from
//! under the stored index, the signal reads `None` even though the raw
//! stored index may still be `Some`.
//!
//! # AP#18 revert-replay
//!
//! Removing the getter's re-validation (returning the raw peek) re-REDs the
//! stale-index arm; dropping the `version.get()` track from the derived
//! re-REDs the same arm (the derived would never recompute on undo);
//! removing the `is_atomic` check re-REDs the arm where the index survives
//! but addresses a paragraph after the reshape.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::RichDocModel;
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(rich_doc_area_shared(model.clone()).font_size(16.0))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

/// Center of `block`'s painted band.
fn block_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, block: usize) -> Point {
    let id = with_area(h, root, |a| {
        a.model_rc_for_test().borrow().block(block).id()
    });
    let rects = with_area(h, root, |a| a.handle().block_rects(id));
    let band = rects.first().expect("block places a fragment").rect;
    Point::new(
        band.origin.x + band.size.width * 0.5,
        band.origin.y + band.size.height * 0.5,
    )
}

/// Mount an area over a doc shaped `[paragraph, rule, paragraph]` (the
/// handle's `insert_rule` at a caret parked in the seed paragraph), and
/// return the rule's block index.
fn mount_with_rule() -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    openapp_text::SharedRichDocModel,
    usize,
) {
    let model = openapp_text::SharedRichDocModel::new(RichDocModel::new());
    let (mut h, root) = harness(model.clone());
    // Focus + park the caret in the seed paragraph, then insert the rule
    // through the HANDLE (one undo step — the stale-index arm undoes it).
    let p = block_center(&h, root, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = p;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let handle = with_area(&h, root, |a| a.handle());
    let rule_id = handle.insert_rule().expect("rule inserted");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rule_block = {
        let m = model.borrow();
        (0..m.block_count())
            .find(|&i| m.block(i).id() == rule_id)
            .expect("the inserted rule is in the block list")
    };
    (h, root, model, rule_block)
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — the getter: None → Some(rule) on an atomic click, back to
// None on a paragraph click; parity with the widget's own validated read.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn clicking_an_atomic_flips_the_handle_selected_block() {
    on_main(|| {
        let (mut h, root, _model, rule_block) = mount_with_rule();
        let handle = with_area(&h, root, |a| a.handle());
        assert_eq!(handle.selected_block(), None, "nothing selected initially");

        let p = block_center(&h, root, rule_block);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            handle.selected_block(),
            Some(rule_block),
            "clicking the rule selects it as a unit — the handle reports it"
        );
        assert_eq!(
            with_area(&h, root, |a| a.selected_block_for_test()),
            handle.selected_block(),
            "handle and widget report the SAME validated selection"
        );

        let p = block_center(&h, root, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            handle.selected_block(),
            None,
            "a paragraph click deselects — the handle follows"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — the signal: a live effect tracks select/deselect, and the
// re-validation survives an undo that removes the block under the index.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn selected_block_signal_tracks_selection_and_revalidates_on_undo() {
    on_main(|| {
        let (mut h, root, _model, rule_block) = mount_with_rule();
        let handle = with_area(&h, root, |a| a.handle());
        let sig = handle.selected_block_signal();

        let seen: Rc<RefCell<Vec<Option<usize>>>> = Rc::default();
        let runs = Rc::new(Cell::new(0_u32));
        let (seen_c, runs_c, sig_c) = (Rc::clone(&seen), Rc::clone(&runs), sig.clone());
        let _sub = guarded_effect(move || {
            seen_c.borrow_mut().push(sig_c.get());
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        assert_eq!(seen.borrow().last(), Some(&None), "initially None");

        let p = block_center(&h, root, rule_block);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().last(),
            Some(&Some(rule_block)),
            "the signal publishes the selected rule"
        );

        // Undo the rule INSERT out from under the live selection: the stored
        // index no longer addresses an atomic (the block list reshaped), so
        // the derived re-validates to None — the version track keeps the
        // recomputation live even if the raw selection signal never moved.
        assert!(handle.undo(), "the insert undoes");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::flush();
        assert_eq!(
            sig.get(),
            None,
            "after the undo the signal re-validates to None (stale index)"
        );
        assert_eq!(
            handle.selected_block(),
            None,
            "the getter agrees (same re-validation)"
        );
    });
}
