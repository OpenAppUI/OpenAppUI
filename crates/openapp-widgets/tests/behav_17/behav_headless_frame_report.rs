//! hu-01 — `HeadlessHarness::last_frame()` frame report.
//!
//! The report describes what a frame ACTUALLY did, collected into one value
//! instead of a scattered `*_for_test` counter at a time. Three frames pin the
//! six probe fields against INDEPENDENT facts (the field handle's own
//! `WidgetId`, `last_damage_rects()`, `layout_node_count()`), never the
//! report's own bookkeeping:
//!
//! 1. A keystroke into a focused `text_field` — a PAINT-ONLY frame: exactly
//!    one `TextInput` event the FIELD claimed (`Handled`), >=1 signal write,
//!    >=1 effect, a non-empty damage set equal to `last_damage_rects()`, >=1
//!    paint op, and — because a same-width edit is downgraded to paint-only by
//!    the measure-memo — ZERO layout re-solves.
//! 2. A reactive text change that grows the label's height — a LAYOUT frame:
//!    a SELECTIVE re-solve (`1 <= layout_solved < layout_node_count()`: the
//!    label's subtree, not the whole tree, and not the untouched field).
//! 3. A controlled `tick()` whose returned `NextWake` must equal the report's
//!    `wake`, and a settled BARE tick that reports a quiet frame (no events,
//!    no signal writes, no layout solves, no damage, no full clear).
//!
//! AP#18: reverting the production probe wiring (`WidgetApp::take_frame_report`
//! + the runtime record sites) turns `last_frame()` back to `None`, so this
//! witness goes RED at `.expect("a frame was reported")`.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_platform::event::EventResult;
use openapp_signals::Signal;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widgets::{column, text, text_field};

const SIZE: Size = Size {
    width: 320.0,
    height: 140.0,
};

#[test]
fn frame_report_describes_what_each_frame_did() {
    on_main(|| {
        install_default_text_model_registry_factory();

        // Mount `column[ text(label_signal), text_field("ab") ]`. The label is
        // a REACTIVE `text` so a later signal write drives a genuine (and
        // selective) layout re-solve. Keep the field's handle so its id is an
        // INDEPENDENT fact to cross-check `claimed_by`.
        let label: Signal<String> = Signal::new("l".to_string());
        let label_body = label.clone();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "ab".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let mut h = common::mount(SIZE, move || column().child(text(label_body)).child(field));

        let field_id = handle.widget_id().expect("the field minted a WidgetId");

        // Focus the field, then settle the reactive cascade the click left.
        h.click(field_id);
        h.tick_until_idle();

        // ── Frame 1 — the keystroke (a paint-only frame) ───────────────
        h.type_str("c");
        let r = h
            .last_frame()
            .expect("a frame was reported after the keystroke");
        // Read the independent damage fact NOW, before any further tick can
        // overwrite the runtime's last-damage snapshot.
        let damage = h.last_damage_rects();

        // Exactly one event, the TextInput, claimed by the FIELD, Handled.
        assert_eq!(
            r.events.len(),
            1,
            "the keystroke frame dispatched exactly one event; got {:?}",
            r.events
        );
        let ev = &r.events[0];
        // The runtime's canonical `UiEvent::TextInput` kind tag.
        assert_eq!(
            ev.kind, "text_input",
            "the dispatched event was a TextInput"
        );
        assert_eq!(
            ev.claimed_by,
            Some(field_id),
            "the TextInput was delivered to the focused field (its own id)"
        );
        assert_eq!(
            ev.result,
            EventResult::Handled,
            "the focused field claimed the keystroke"
        );

        // The edit wrote + flushed reactive state (a signal write and a
        // subscriber re-run).
        assert!(
            r.signal_writes >= 1,
            "the keystroke flushed at least one signal write; got {}",
            r.signal_writes
        );
        assert!(
            r.effects_run >= 1,
            "the keystroke re-ran at least one subscriber; got {}",
            r.effects_run
        );

        // Damage equals the independent `last_damage_rects()` and is non-empty.
        assert!(!damage.is_empty(), "the keystroke produced damage rects");
        assert_eq!(
            r.damage, damage,
            "the report's damage equals last_damage_rects()"
        );

        // The frame painted something.
        assert!(
            r.paint_ops > 0,
            "the keystroke frame issued at least one drawing op; got {}",
            r.paint_ops
        );

        // A same-width text edit is downgraded to PAINT-ONLY by the
        // measure-memo, so the frame re-solves NO layout subtree — the report
        // faithfully shows zero layout work (it never fabricates a re-solve).
        assert_eq!(
            r.layout_solved, 0,
            "a same-width keystroke is paint-only: no layout re-solve; got {}",
            r.layout_solved
        );

        // ── Frame 2 — a reactive change that re-solves layout SELECTIVELY ──
        h.tick_until_idle();
        // Grow the label from one line to four: its height changes, so its
        // subtree genuinely re-solves — but the sibling field does not.
        label.set("line1\nline2\nline3\nline4".to_string());
        let _ = h.tick();
        let r2 = h
            .last_frame()
            .expect("a frame was reported after the reactive change");
        let total_nodes = h.layout_node_count();
        assert!(
            total_nodes > 1,
            "sanity: the tree has more than one layout node; got {total_nodes}"
        );
        assert!(
            r2.layout_solved >= 1 && r2.layout_solved < total_nodes,
            "the label re-solved but the field did not: expected 1..{total_nodes}, \
             got {}",
            r2.layout_solved
        );

        // ── Frame 3 — wake fidelity + a settled quiet frame ────────────
        // The report's `wake` is the SAME decision the tick returned (not a
        // fabricated value): compare variants (the `At` payload is a live
        // Instant).
        h.tick_until_idle();
        let returned = h.tick();
        let after = h
            .last_frame()
            .expect("a frame was reported after the bare tick");
        assert_eq!(
            std::mem::discriminant(&after.wake),
            std::mem::discriminant(&returned),
            "the report's wake is the tick's real NextWake: report {:?} vs tick {:?}",
            after.wake,
            returned
        );

        // A settled bare tick is quiet on every probe axis.
        assert!(
            after.events.is_empty(),
            "a bare tick dispatched no events; got {:?}",
            after.events
        );
        assert_eq!(
            after.signal_writes, 0,
            "a bare tick flushed no signal writes; got {}",
            after.signal_writes
        );
        assert_eq!(
            after.layout_solved, 0,
            "a bare tick re-solved no layout subtrees; got {}",
            after.layout_solved
        );
        assert!(
            after.damage.is_empty(),
            "a settled bare tick produced no damage; got {:?}",
            after.damage
        );
        assert!(
            !after.full_clear,
            "a steady-state bare tick does not whole-clear the canvas"
        );
    });
}
