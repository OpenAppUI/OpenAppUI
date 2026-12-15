//! ══════════════════════════════════════════════════════════════════════════
//! Card K5 / G47 — `RichDocAreaHandle` PROGRAMMATIC caret + selection placement
//! (the WRITE half of the CoWriter caret gap).
//!
//! Before this card the handle had the READ half — [`RichDocAreaHandle::caret`],
//! [`RichDocAreaHandle::selection`], [`RichDocAreaHandle::caret_signal`],
//! [`RichDocAreaHandle::selection_signal`] — and mutating ops (`select_all`,
//! `cut`, `insert_object`), but NO way to PLACE the caret or arm a selection:
//! an app driving a find-result focus or positioning the caret after an
//! app-driven insert had to synthesize a pointer gesture. This card adds:
//!   * `handle.set_caret(caret)` — clamp through the model, COLLAPSE any
//!     selection, clear any atomic-block selection, damage-correct;
//!   * `handle.set_selection(anchor, focus)` — clamp both endpoints, arm the
//!     text selection (anchor = fixed end, focus = caret), damage-correct.
//!
//! Witnesses map to the card:
//!   (1) OUT-OF-BOUNDS clamp — a past-end byte offset, an out-of-range block
//!       index, and a caret addressing an ATOMIC block (park-forward) all clamp
//!       through [`RichDocModel::clamp`];
//!   (2) DAMAGE — after `set_caret` the widget REPAINTS: the published caret bar
//!       rect physically moves to the new position and the last paint ran under
//!       whole-widget damage (a handle op has no `EventCtx` band — it must bump
//!       `full_damage` or the peek-only paint never re-runs);
//!   (3) SIGNALS — `caret_signal` / `selection_signal` fire with the CLAMPED
//!       values (collapsed → `None`; armed → normalized `Some(min, max)`);
//!   (4) GESTURE PARITY — `set_caret(p)` leaves the SAME observable state
//!       (caret + selection + selected_block) as a synthetic click that lands
//!       the caret at `p`;
//!   (5) END-TO-END — `set_selection` over a word then `handle.cut()` removes
//!       EXACTLY that word (the find-result-focus proof).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `set_caret` / `set_selection` methods, so
//! this file is COMPILE-RED (the AP#15 source-presence idiom for a
//! not-yet-existing additive API). It greens ONLY when K5 lands those methods in
//! `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K5 production diff re-REDs this file (it stops compiling — the
//! two placement methods vanish). With the methods present, dropping the
//! `full_damage` bump re-REDs witness (2) (the caret bar never moves — the
//! peek-only paint is not re-run); dropping the model `clamp` re-REDs witness
//! (1); clearing the anchor in the wrong order / not at all diverges witness (4).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K5 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

// ── caret ctor ──────────────────────────────────────────────────────────────
fn dc(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

// ── mount ───────────────────────────────────────────────────────────────────

/// Mount `model` and return the harness plus a handle sharing its state (grabbed
/// BEFORE the builder moves the area into the app closure) and the root id.
fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    (h, handle, root)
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

/// The last paint's damage rects (window-LOGICAL).
fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

/// The RichDocArea IS the root and fills the window: whole-widget damage is one
/// rect ≈ the window.
fn has_full_widget_rect(rects: &[Rect]) -> bool {
    rects
        .iter()
        .any(|r| r.size.width >= WIN.width - 2.0 && r.size.height >= WIN.height - 2.0)
}

// ── model fixtures ──────────────────────────────────────────────────────────

/// One long plain paragraph (block 0) — the clamp / repaint / parity fixture.
fn model_one_long_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha the quick brown fox jumps over", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// `[paragraph, rule, paragraph]` — the atomic-block park-forward fixture.
fn model_para_rule_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("First paragraph", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("Third paragraph", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// One paragraph "the quick brown fox" — the cut-exactly-the-word fixture.
fn model_word_doc() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("the quick brown fox", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// The byte length of block 0's paragraph.
fn para0_len(model: &openapp_text::SharedRichDocModel) -> usize {
    model.borrow().paragraph(0).len().0
}

// ══════════════════════════════════════════════════════════════════════════
// (1) OUT-OF-BOUNDS clamp — past-end offset, invalid block index, atomic park
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_caret_clamps_out_of_bounds_offsets_and_block_indices() {
    on_main(|| {
        let model = model_one_long_para();
        let len = para0_len(&model);
        let (h, handle, root) = mount(model);

        // A past-end byte offset in an out-of-range block index → the last
        // block, paragraph end.
        handle.set_caret(dc(99, 9_999));
        assert_eq!(
            with_area(&h, root, |a| a.probe().doc_caret()),
            dc(0, len),
            "an out-of-range block + past-end offset clamps to the last block's end"
        );
        // The public getter agrees (it re-clamps a raw peek).
        assert_eq!(handle.caret(), dc(0, len));
    });
}

#[test]
fn set_caret_on_an_atomic_block_parks_forward() {
    on_main(|| {
        let model = model_para_rule_para();
        let (h, handle, root) = mount(model);

        // Block 1 is the RULE (atomic — no caret positions). A caret addressing
        // it parks FORWARD onto the next paragraph (block 2, pos 0) per the K7R
        // park-forward clamp — the stored caret never sits on a rule.
        handle.set_caret(dc(1, 0));
        assert_eq!(
            with_area(&h, root, |a| a.probe().doc_caret()),
            dc(2, 0),
            "a caret on the atomic rule parks forward onto the next paragraph"
        );
        // Placing a text caret does NOT select the atomic (contrast a click,
        // which selects a rule as a unit).
        assert_eq!(
            with_area(&h, root, |a| a.selected_block_for_test()),
            None,
            "set_caret places a text caret — it selects no atomic block"
        );
    });
}

#[test]
fn set_selection_clamps_both_endpoints() {
    on_main(|| {
        let model = model_one_long_para();
        let len = para0_len(&model);
        let (_h, handle, _root) = mount(model);

        // A past-end focus clamps to the paragraph end; the reported pair is
        // normalized (min, max).
        handle.select(dc(0, 0)..dc(0, 9_999));
        assert_eq!(
            handle.selection(),
            Some(dc(0, 0)..dc(0, len)),
            "the past-end selection endpoint clamps to the paragraph end"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (2) DAMAGE — set_caret repaints the caret bar + runs under whole-widget damage
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_caret_repaints_the_caret_bar_and_damages() {
    on_main(|| {
        let model = model_one_long_para();
        let len = para0_len(&model);
        let (mut h, handle, root) = mount(model);

        // Land + paint a caret near the START (a small x).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0);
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
        let rect0 = with_area(&h, root, |a| a.probe().caret_local_rect())
            .expect("a collapsed caret publishes a bar rect");

        // Programmatically jump the caret to the paragraph END (a far-right x).
        // The paint peeks the caret — WITHOUT the full_damage bump the widget is
        // never re-run and the bar rect stays at rect0.
        handle.set_caret(dc(0, len));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rect1 = with_area(&h, root, |a| a.probe().caret_local_rect())
            .expect("the moved caret still publishes a bar rect");
        assert!(
            (rect1.origin.x - rect0.origin.x).abs() > 1.0,
            "the repaint moved the caret bar to the new position \
             (rect0.x={}, rect1.x={}) — RED without the full_damage bump",
            rect0.origin.x,
            rect1.origin.x
        );
        assert!(
            has_full_widget_rect(&damage_rects(&h)),
            "the set_caret frame ran under whole-widget damage (a handle op has \
             no EventCtx band)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (3) SIGNALS — caret_signal / selection_signal fire with the CLAMPED values
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_caret_and_set_selection_fire_signals_with_clamped_values() {
    on_main(|| {
        let model = model_one_long_para();
        let len = para0_len(&model);
        let (_h, handle, _root) = mount(model);

        let caret_sig = handle.caret_signal();
        let last_caret: Rc<RefCell<Option<DocCaret>>> = Rc::default();
        let last_caret_c = Rc::clone(&last_caret);
        let caret_for_effect = caret_sig.clone();
        let _c = guarded_effect(move || {
            *last_caret_c.borrow_mut() = Some(caret_for_effect.get());
        });

        let sel_sig = handle.selection_signal();
        let last_sel: Rc<RefCell<Option<core::ops::Range<DocCaret>>>> = Rc::default();
        let last_sel_c = Rc::clone(&last_sel);
        let sel_for_effect = sel_sig.clone();
        let _s = guarded_effect(move || {
            *last_sel_c.borrow_mut() = sel_for_effect.get();
        });
        SignalRuntime::flush();

        // set_caret with a past-end offset → the signal carries the CLAMPED
        // caret, and the selection collapses to None.
        handle.set_caret(dc(0, 9_999));
        SignalRuntime::flush();
        assert_eq!(
            *last_caret.borrow(),
            Some(dc(0, len)),
            "caret_signal fires with the clamped caret"
        );
        assert_eq!(
            *last_sel.borrow(),
            None,
            "a collapsed caret reports no selection"
        );

        // set_selection over the first 5 bytes → both signals fire with the
        // clamped, normalized pair; caret_signal carries the focus.
        handle.select(dc(0, 0)..dc(0, 5));
        SignalRuntime::flush();
        assert_eq!(
            *last_caret.borrow(),
            Some(dc(0, 5)),
            "caret_signal carries the selection's focus endpoint"
        );
        assert_eq!(
            *last_sel.borrow(),
            Some(dc(0, 0)..dc(0, 5)),
            "selection_signal fires with the normalized clamped pair"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (4) GESTURE PARITY — set_caret(p) == a synthetic click landing the caret at p
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_caret_matches_a_synthetic_click_observable_state() {
    on_main(|| {
        // A point genuinely into the paragraph (not the leading edge).
        let target = openapp_geo::space::Point::new(180.0, PAD + 8.0);

        // Arm A: a real pointer click places the caret.
        let (mut ha, _handle_a, root_a) = mount(model_one_long_para());
        {
            let __w606_input_0 = &mut ha;
            let __w606_input_1 = target;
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
        let click_caret = with_area(&ha, root_a, |a| a.probe().doc_caret());
        let click_sel = with_area(&ha, root_a, |a| a.selection_for_test());
        let click_block = with_area(&ha, root_a, |a| a.selected_block_for_test());
        assert_ne!(
            click_caret,
            dc(0, 0),
            "the click landed the caret INTO the paragraph (test precondition)"
        );

        // Arm B: resolve the SAME target to a caret and place it programmatically.
        let (mut hb, handle_b, root_b) = mount(model_one_long_para());
        // Focus the widget the way the click arm does, without moving the caret
        // off its resolved target afterwards.
        let native_owner = hb.widget_bounds(root_b).expect("native editor allocation");
        let canonical_owner = hb
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .bounds_for_test_support()
            .get(root_b)
            .unwrap();
        assert_eq!(
            native_owner.size, canonical_owner.size,
            "translation-only fixture"
        );
        let committed_target = openapp_geo::space::Point::new(
            canonical_owner.origin.x + (target.x - native_owner.origin.x),
            canonical_owner.origin.y + (target.y - native_owner.origin.y),
        );
        let resolved = with_area(&hb, root_b, |a| a.caret_at_point_for_test(committed_target))
            .expect("the target resolves to a document caret");
        assert_eq!(
            resolved, click_caret,
            "both arms resolve the SAME target point to the SAME caret"
        );
        handle_b.set_caret(resolved);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hb.now();
            for _ in 0..__w606_frame_count {
                let _ = hb.tick();
            }
        };

        let set_caret_caret = with_area(&hb, root_b, |a| a.probe().doc_caret());
        let set_caret_sel = with_area(&hb, root_b, |a| a.selection_for_test());
        let set_caret_block = with_area(&hb, root_b, |a| a.selected_block_for_test());

        assert_eq!(
            set_caret_caret, click_caret,
            "set_caret leaves the SAME caret as the click"
        );
        assert_eq!(
            set_caret_sel, click_sel,
            "set_caret leaves the SAME (empty) selection as the click"
        );
        assert_eq!(
            set_caret_block, click_block,
            "set_caret leaves the SAME (absent) block selection as the click"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (5) END-TO-END — set_selection over a word, then cut() removes exactly it
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_selection_then_cut_removes_exactly_the_word() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            // "the quick brown fox" — "brown" is bytes [10, 15).
            let model = model_word_doc();
            let (_h, handle, _root) = mount(model.clone());

            // The find-result focus: arm the selection over exactly the match.
            handle.select(dc(0, 10)..dc(0, 15));
            assert_eq!(
                handle.selection(),
                Some(dc(0, 10)..dc(0, 15)),
                "the selection covers exactly the match range"
            );
            assert_eq!(
                handle.selected_text().map(|t| t.to_string()).as_deref(),
                Some("brown"),
                "the armed selection spans exactly the word 'brown'"
            );

            // Cut removes exactly that word.
            // Fail before cut can publish if the thread-local mock is absent.
            let _ = openapp_platform::clipboard::take_mock_decode_calls();
            assert!(handle.cut(), "cut removes the armed selection");
            assert_eq!(
                openapp_platform::Clipboard::get_text().as_deref(),
                Some("brown"),
                "the production cut must publish the exact word to the isolated mock"
            );
            assert_eq!(
                model.borrow().full_text(),
                "the quick  fox",
                "cut removed EXACTLY 'brown' (the find-result-focus proof)"
            );
            assert_eq!(
                handle.selection(),
                None,
                "after the cut the caret is collapsed"
            );
        })
    });
}
