//! ══════════════════════════════════════════════════════════════════════════
//! Card X5 — A4-18. `RichDocAreaHandle::undo`/`redo` (the app-menu Edit▸Undo
//! seam) must leave the SAME observable state the widget's own ⌘Z keyboard
//! path (`RichDocArea::apply_history`) leaves — i.e. route through the widget's
//! `commit_edit` discipline.
//!
//! Band-aid-immune behavioral witnesses driving the REAL widget pipeline (a
//! `RichDocArea` mounted in a `HeadlessHarness`), mirroring the sibling handle
//! witnesses (`rich_doc_area_handle_history_shipgate.rs`).
//! ══════════════════════════════════════════════════════════════════════════
//!
//! ── The divergence this pins ────────────────────────────────────────────────
//! The widget's `apply_history` success arm clears the selected ATOMIC block
//! (`self.selected_block.set(None)`) — "a restore reshapes the block list, the
//! stored index is meaningless against it" — and the handle's OWN sibling
//! mutators (`set_caret`/`set_selection`) clear it too. The handle's
//! `apply_history` (behind `undo()`/`redo()`) forgot to: a whole-block
//! selection set by the app SURVIVES a handle undo/redo whenever the restore
//! does NOT invalidate the stored index (a text-only edit leaves the block list
//! intact), because the public `selected_block()` re-validation
//! (`idx < block_count && block(idx).is_atomic()`) then still passes. The
//! widget's ⌘Z clears it; the handle keeps it — an observable split.
//!
//! ── The oracle ──────────────────────────────────────────────────────────────
//! `widget_cmd_z_drops_block_selection` drives the SAME scenario through the
//! widget's ⌘Z and asserts `None` — the canonical behavior the handle path
//! must match (GREEN before and after the fix).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! `handle_undo_drops_block_selection` / `handle_redo_drops_block_selection`:
//! after a text-only edit + `select_block(1)` (the rule), a handle
//! `undo()`/`redo()` leaves `handle.selected_block() == Some(1)` at HEAD (the
//! widget's ⌘Z leaves `None`). Each test also asserts the edit was genuinely
//! (un)applied, so the RED is the missing selection-clear, not a no-op history.
//!
//! `handle_undo_drops_squiggle_overlay` pins the finding's spell half (already
//! resolved by p6-08: the handle's `apply_history` calls `spell.invalidate()`)
//! against regression.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the one-line `selected_block.set(None)` production hunk re-REDs the
//! two selection tests (they observe `Some(1)` again).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions.

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::{BytePos, DocCaret, MisspelledSpan, RichDocModel, RichStyle};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph (block 0).
const PAD: f32 = 16.0;

// ── fixture: [para "Alpha", rule, para "Bravo"] ─────────────────────────────────
//
// Block 0 = para "Alpha" (typing target), block 1 = an ATOMIC rule (the
// select_block target), block 2 = para "Bravo". A text-only edit in block 0
// leaves this block list intact, so the rule stays a valid atomic at index 1
// across an undo/redo — the re-validation net can NOT mask the divergence.
fn model_alpha_rule_bravo() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain()); // block 0
    m.push_paragraph("Bravo", RichStyle::plain()); // block 1 (pushed to 2 below)
                                                   // Insert a rule directly after block 0; "Bravo" shifts to block 2.
    m.insert_rule_after(DocCaret {
        block: 0,
        pos: BytePos(5), // end of "Alpha"
    });
    openapp_text::SharedRichDocModel::new(m)
}

// ── mount ───────────────────────────────────────────────────────────────────────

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
    // Focus + land the collapsed caret in the leading paragraph (block 0).
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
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

// ── model readers (independent of the surface under test) ────────────────────────

fn block_count(model: &openapp_text::SharedRichDocModel) -> usize {
    model.borrow().block_count()
}

fn is_rule(model: &openapp_text::SharedRichDocModel, block: usize) -> bool {
    model.borrow().block(block).is_rule()
}

/// The plain text of paragraph block `i`.
fn para_text(model: &openapp_text::SharedRichDocModel, i: usize) -> String {
    model.borrow().paragraph(i).text().as_str().to_string()
}

// ── input helpers ────────────────────────────────────────────────────────────────

/// Assert the fixture mounted with the expected structure (leading paragraph +
/// an atomic rule at block 1) before a test relies on it.
fn assert_fixture(model: &openapp_text::SharedRichDocModel) {
    assert_eq!(block_count(model), 3, "fixture: [para, rule, para]");
    assert!(is_rule(model, 1), "fixture: block 1 is the atomic rule");
    assert_eq!(
        para_text(model, 0),
        "Alpha",
        "fixture: block 0 == \"Alpha\""
    );
}

// ══════════════════════════════════════════════════════════════════════════
// ORACLE — the widget's ⌘Z drops the whole-block selection (canonical).
// GREEN before AND after the fix; establishes the state the handle must match.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn widget_cmd_z_drops_block_selection() {
    let model = model_alpha_rule_bravo();
    assert_fixture(&model);
    let (mut h, handle, _root) = mount(model.clone());

    // An undoable text-only edit (block list intact).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
    assert_ne!(para_text(&model, 0), "Alpha", "the edit landed in block 0");

    // Select the atomic rule as a unit.
    assert!(
        handle.select_block(handle.block_id_for_test(1)),
        "select_block(1) seats the rule selection"
    );
    assert_eq!(
        handle.selected_block(),
        Some(1),
        "precondition: the rule is selected before the undo"
    );

    // The WIDGET's own ⌘Z.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: primary(),
                    repeat: false,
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
        para_text(&model, 0),
        "Alpha",
        "⌘Z undid the text edit (block list still intact — rule at 1)"
    );
    assert!(
        is_rule(&model, 1),
        "the rule remains a valid atomic at index 1"
    );
    assert_eq!(
        handle.selected_block(),
        None,
        "the widget's ⌘Z DROPS the whole-block selection (the canonical behavior)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// RED at HEAD — handle undo/redo must match the widget's ⌘Z.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn handle_undo_drops_block_selection() {
    let model = model_alpha_rule_bravo();
    assert_fixture(&model);
    let (mut h, handle, _root) = mount(model.clone());

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
    assert_ne!(para_text(&model, 0), "Alpha", "the edit landed in block 0");

    assert!(
        handle.select_block(handle.block_id_for_test(1)),
        "select_block(1) seats the rule selection"
    );
    assert_eq!(
        handle.selected_block(),
        Some(1),
        "precondition: the rule is selected before the undo"
    );

    // The app-menu Edit▸Undo seam.
    assert!(handle.undo(), "a step applied");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The undo genuinely reversed the edit (RED here is the missing
    // selection-clear, not a no-op history restore).
    assert_eq!(
        para_text(&model, 0),
        "Alpha",
        "handle undo reversed the text edit"
    );
    assert!(
        is_rule(&model, 1),
        "the rule remains a valid atomic at index 1"
    );

    assert_eq!(
        handle.selected_block(),
        None,
        "handle undo must DROP the whole-block selection like the widget's ⌘Z \
         (A4-18: the handle's apply_history bypassed commit_edit and left it set)"
    );
}

#[test]
fn handle_redo_drops_block_selection() {
    let model = model_alpha_rule_bravo();
    assert_fixture(&model);
    let (mut h, handle, _root) = mount(model.clone());

    // Edit, then undo it so a redo is available.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
    assert!(handle.undo(), "undo the edit so a redo step exists");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(para_text(&model, 0), "Alpha", "undo reverted the edit");

    // Select the atomic rule (still valid at index 1 — block list intact).
    assert!(
        handle.select_block(handle.block_id_for_test(1)),
        "select_block(1) seats the rule selection"
    );
    assert_eq!(
        handle.selected_block(),
        Some(1),
        "precondition: the rule is selected before the redo"
    );

    assert!(handle.redo(), "a redo step applied");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_ne!(
        para_text(&model, 0),
        "Alpha",
        "handle redo re-applied the text edit"
    );
    assert!(
        is_rule(&model, 1),
        "the rule remains a valid atomic at index 1"
    );

    assert_eq!(
        handle.selected_block(),
        None,
        "handle redo must DROP the whole-block selection like the widget's ⌘Z (A4-18)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// EDGE — a STRUCTURAL restore (block removed) reads None on BOTH paths via the
// re-validation net. Documents why the divergence surfaces ONLY on the
// non-reshaping (text-only) case above. GREEN before and after.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn handle_undo_of_block_removal_clears_selection_via_revalidation() {
    let model = model_alpha_rule_bravo();
    assert_fixture(&model);
    let (_h, handle, _root) = mount(model.clone());

    // Insert a rule after block 0 — a NEW atomic lands at index 1 and shifts the
    // ORIGINAL rule forward (insert_rule guarantees a following paragraph).
    handle.set_caret(DocCaret {
        block: 0,
        pos: BytePos(0),
    });
    let created = handle.insert_rule().expect("insert_rule created a block");
    // Locate the ORIGINAL rule's current index (the one that is NOT the created
    // block) and select it.
    let original_idx = {
        let m = model.borrow();
        (0..m.block_count())
            .find(|&i| m.block(i).is_rule() && m.block(i).id() != created)
            .expect("original rule still present")
    };
    assert!(
        handle.select_block(handle.block_id_for_test(original_idx)),
        "select the original rule at its shifted index"
    );
    assert_eq!(handle.selected_block(), Some(original_idx));

    // Undo the insert — the created rule (and its guaranteed paragraph) vanish;
    // the stored index no longer addresses the original rule.
    assert!(handle.undo(), "undo the insert");
    assert_eq!(block_count(&model), 3, "back to [para, rule, para]");

    assert_eq!(
        handle.selected_block(),
        None,
        "a structural restore invalidates the stored index — the re-validation \
         net reads None on the handle path (matching the widget)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// SPELL regression arm (A4-18's other half — already resolved by p6-08). The
// handle's apply_history calls `spell.invalidate()`, which DROPS the squiggle
// overlay on undo. Pin it so a future refactor cannot silently re-break it.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn handle_undo_drops_squiggle_overlay() {
    let model = model_alpha_rule_bravo();
    assert_fixture(&model);
    let (mut h, handle, root) = mount(model.clone());

    // Type first (the edit itself invalidates the overlay), THEN seed squiggles
    // so the assertion isolates the UNDO's effect.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
    with_area(&h, root, |a| {
        a.set_squiggle_spans_for_test(vec![MisspelledSpan { start: 0, end: 1 }]);
    });
    assert!(
        !with_area(&h, root, |a| a.squiggle_spans_for_test().is_empty()),
        "precondition: a squiggle overlay is present before the undo"
    );

    assert!(handle.undo(), "a step applied");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        with_area(&h, root, |a| a.squiggle_spans_for_test().is_empty()),
        "handle undo DROPS the squiggle overlay (the restored bytes moved under it)"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
