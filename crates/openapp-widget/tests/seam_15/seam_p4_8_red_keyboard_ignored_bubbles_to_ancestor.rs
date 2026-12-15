//! INTENTIONAL RED — Phase 4.8 AP#15 event-dispatch diagnostic (lands on
//! the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.8 card P4.8.2** (non-spatial dispatch
//! builds the root-first ancestor chain) lands. It pins the §5.6/INV4
//! non-spatial-bubble gap: a keyboard event the focused widget returns
//! `EventResult::Ignored` for never bubbles to its ancestor handlers,
//! because the non-spatial arm of `Runtime::dispatch_event_inner` builds a
//! SINGLE-element `target_path` containing only the focused widget id.
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 9 (Status: Active/confirmed/medium).
//! It flips GREEN ONLY when the production wiring genuinely lands.
//! Registry: `docs/build/phase4.8/INDEX.md` § RED-test registry (P4.8.2).
//!
//! # The gap (event-dispatch correctness — Entry 9)
//!
//! ARCHITECTURE.md §5.6 (`docs/ARCHITECTURE.md` L1842-1852), for events
//! WITHOUT a spatial target (keyboard / IME), mandates at **step 2**
//! (L1848-1849):
//!
//! ```text
//! 2. If the focused widget returns EventResult::Ignored, bubble up to
//!    ancestors following the bubble-phase rule above.
//! ```
//!
//! But the non-spatial (`None =>`) arm of `Runtime::dispatch_event_inner`
//! at `crates/openapp-widget/src/runtime.rs:3979-3982` builds the
//! `target_path` as:
//!
//! ```ignore
//! match self.focus.focused() {
//!     Some(handle) => vec![handle.id()], // :3980 — single-element path!
//!     None => Vec::new(),
//! }
//! ```
//!
//! A SINGLE-element path containing only the focused widget id — no
//! ancestor chain. The method's own rustdoc admits the gap at
//! `runtime.rs:2924-2928`:
//!
//! ```text
//! Phase 1 does not yet build the ancestor chain for keyboard events —
//! the focused widget receives the event directly with no capture or
//! bubble.
//! ```
//!
//! (NOTE: `architectural_debt.md` Entry 9 cites `runtime.rs:4000-4007` /
//! `2996-2999`; those citations have drifted — the live lines on this
//! worktree HEAD are `3979-3982` / `2924-2928` due to post-Phase-4.3 merge
//! growth. Gap and behavior are identical; this witness re-pins them.)
//!
//! This is a *partial-job* dispatch arm: it resolves the focus target but
//! skips the spec-mandated ancestor-chain construction. Both halves of the
//! seam already exist —
//!
//! * the three-phase dispatcher CAN bubble: `dispatch::dispatch`
//!   (`dispatch.rs:118-183`) calls `target_path.split_last()`
//!   (`dispatch.rs:128`) and runs the BUBBLE loop
//!   `for &ancestor_id in ancestors.iter().rev()` (`dispatch.rs:172`) over
//!   every ancestor — it does so today for spatial events whose `hit_test`
//!   path is multi-element; and
//! * the reverse-map source exists: `arena.parent_of` (`arena.rs:1249`),
//!   already consumed by `Runtime::ancestor_walk_for_layout`
//!   (`runtime.rs:2056-2062`) — but on the LAYOUT path, never the event
//!   path.
//!
//! ONLY the wiring in the non-spatial arm that turns the focused id into a
//! root-first ancestor chain is missing. With a 1-element path,
//! `split_last()` yields an EMPTY `ancestors`, so the BUBBLE loop iterates
//! over nothing and the ignored key never reaches any ancestor.
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Every symbol used here exists on the public surface now: `Runtime::new`,
//! `arena_mut`/`arena`, `insert_dyn`, `set_root`,
//! `focus_mut().focus(WidgetHandle::from_id(..))`, `focus().focused()`,
//! `dispatch_event(&UiEvent::KeyDown { .. })`. The witness drives the
//! PRODUCTION `Runtime::dispatch_event` path (through the `on_main`
//! HeadlessHarness discipline) with a REAL widget tree: a `RecordingAncestor`
//! container (mirroring `Container`'s `register_children` + `children`
//! discipline, so the arena stamps `parent_of(child) -> ancestor`
//! automatically) wrapping a focusable `IgnoringLeaf` that returns `Ignored`
//! for the key.
//!
//! It dispatches `KeyDown { key: Key::ArrowDown, modifiers: NONE, repeat:
//! false }` with focus seeded on the leaf. **ArrowDown is deliberate** — it
//! is NOT pre-dispatch-intercepted (unlike Tab / Esc / Space / Enter /
//! Cmd+F), so it reaches the generic non-spatial `target_path` construction
//! at `runtime.rs:3979-3982` — the exact seam under test.
//!
//! The GENUINE observable asserted is the ANCESTOR handler invocation — an
//! `Rc<Cell<bool>>` spy flipped to `true` inside the ancestor's
//! `Widget::handle`. Today the single-element path leaves `ancestors`
//! empty, the BUBBLE phase never visits the ancestor, and the spy stays
//! `false` → the ship-gate assertion FAILS (a runtime assertion failure,
//! never a build error). When P4.8.2 replaces `vec![handle.id()]` with the
//! root-first `arena.parent_of` chain, the ignored key bubbles to the
//! ancestor → the spy flips `true` → GREEN.
//!
//! **Band-aid-immune:** the dispatch RETURN VALUE stays
//! `EventResult::Ignored` both before and after the fix (no handler returns
//! `Handled`), so the genuine observable is the ancestor-handler
//! invocation, NOT the return value. A return-value tweak cannot satisfy
//! this gate; only genuinely routing the event through the ancestor's
//! `handle()` (i.e. the real ancestor-chain wiring) greens it.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: with the non-spatial arm built as the root-first
//! `arena.parent_of` chain → the ancestor lands in the BUBBLE phase and the
//! spy flips `true` (GREEN); revert it to the single-element
//! `vec![handle.id()]` → the ancestor never sees the key and the spy stays
//! `false` (RED). Mechanism proven: the bubble is driven by the real
//! ancestor chain construction in the non-spatial dispatch arm, not by a
//! proxy.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p48-cache
//! cargo test --release -p openapp-widget \
//!   --test seam_p4_8_red_keyboard_ignored_bubbles_to_ancestor
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena, WidgetHandle};

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread — `openapp-signals` enforces a process-global
// single-threaded contract (P0.3); `cargo test` runs tests in parallel.
// Mirror the established `on_main` HeadlessHarness discipline (see
// `tests/dispatch_three_phase.rs` /
// `tests/seam_gate_8_keyboard_bubbles_to_ancestor.rs`) and route every
// `SignalScope` / `Runtime` touch through one worker thread.
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────
// `IgnoringLeaf` — focusable leaf widget that records when it handles a
// `KeyDown` and ALWAYS returns `Ignored` (the §5.6 step-2 precondition:
// the focused widget ignored the key, so it MUST bubble).
// ───────────────────────────────────────────────────────────────────

struct IgnoringLeaf {
    saw_key: Rc<Cell<bool>>,
}

impl Renderable for IgnoringLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for IgnoringLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::KeyDown { .. }) {
            self.saw_key.set(true);
        }
        // The focused widget IGNORES the key — exactly the §5.6 step-2
        // precondition that MUST trigger the ancestor bubble.
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "IgnoringLeaf"
    }
}

// ───────────────────────────────────────────────────────────────────
// `RecordingAncestor` — single-child container. Mirrors the real
// `Container` (`crates/openapp-widgets/src/container.rs`) child-
// registration discipline:
//   * `register_children` drains the inline child into the arena via
//     `insert_dyn` and remembers its id, and
//   * `children(out)` reports that id post-registration,
// so the arena's parent-link stamping records
// `parent_of(child) -> ancestor` automatically. Its `handle` records
// whether it ever receives a `KeyDown` — the bubble witness (the
// ANCESTOR handler spy the §5.6 step-2 wiring must invoke).
// ───────────────────────────────────────────────────────────────────

struct RecordingAncestor {
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
    saw_key: Rc<Cell<bool>>,
}

impl Renderable for RecordingAncestor {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RecordingAncestor {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::KeyDown { .. }) {
            // THE ANCESTOR-HANDLER SPY. The focused child returned
            // `Ignored`, so §5.6 step 2 requires this ancestor's
            // `handle()` to be invoked in the BUBBLE phase. Today it
            // never runs because the non-spatial `target_path` is a
            // single element (the leaf), so `ancestors` is empty.
            self.saw_key.set(true);
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        // Structural container — not itself a focus target.
        false
    }

    fn type_name(&self) -> &'static str {
        "RecordingAncestor"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Post-registration: report the registered child id so the
        // runtime's traversal (and the arena parent-link stamping)
        // descends into the child. Mirrors `Container::children`.
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Drain the inline child into the arena. `insert_dyn` mints the
        // child's canonical id; we remember it so `children()` reports
        // it and the arena stamps `parent_of(child) -> self`. Mirrors
        // `Container::register_children`.
        if let Some(child_box) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child_box);
            self.child_id = Some(id);
        }
    }
}

/// Phase 4.8 P4.8.2 — a keyboard event IGNORED by the focused widget MUST
/// bubble to its ancestors (ARCHITECTURE.md §5.6 / INV4, L1842-1852, step 2
/// at L1848-1849; `architectural_debt.md` Entry 9).
///
/// RED today: the non-spatial arm at `runtime.rs:3979-3982` builds the
/// `target_path` as `vec![handle.id()]` (single element, no ancestor
/// chain), so the key the focused leaf ignores never reaches the ancestor.
/// GREEN when P4.8.2 builds the root-first ancestor chain via
/// `arena.parent_of` from the focused id.
#[test]
fn seam_p4_8_ignored_keydown_bubbles_from_focused_child_to_ancestor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let leaf_saw_key = Rc::new(Cell::new(false));
            let ancestor_saw_key = Rc::new(Cell::new(false));

            let leaf = IgnoringLeaf {
                saw_key: Rc::clone(&leaf_saw_key),
            };
            let ancestor = RecordingAncestor {
                child: Some(Box::new(leaf)),
                child_id: None,
                saw_key: Rc::clone(&ancestor_saw_key),
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(48).unwrap()));

            // Insert the ancestor as the root. `insert_dyn` runs the
            // ancestor's `register_children` (registering the leaf) and
            // then stamps `parent_of(leaf) -> ancestor`.
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(ancestor));
            runtime.set_root(root_id);

            // Recover the leaf's registered id through `children()`
            // (post-registration the ancestor reports exactly the leaf).
            let leaf_id = {
                let mut kids: Vec<WidgetId> = Vec::new();
                runtime
                    .arena()
                    .get(root_id)
                    .expect("root ancestor must be registered after set_root")
                    .children(&mut kids);
                assert_eq!(
                    kids.len(),
                    1,
                    "RecordingAncestor must report exactly its one registered child"
                );
                kids[0]
            };

            // PREMISE: the leaf and ancestor are distinct widgets — i.e.
            // the SOURCE of the ancestor chain the fix must walk is
            // present and well-formed. The missing piece is purely the
            // wiring that USES this `parent_of` link in the non-spatial
            // dispatch arm.
            assert_ne!(
                leaf_id, root_id,
                "PREMISE: leaf and ancestor must be distinct widgets"
            );

            // Seed keyboard focus on the LEAF (the focused widget that
            // will ignore the key). No spatial event needed — focus is set
            // programmatically via the public `FocusManager` API.
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(leaf_id));
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(leaf_id),
                "PREMISE: focus must be seeded on the leaf before dispatch"
            );

            // Drive the canonical non-spatial scenario through the
            // PRODUCTION dispatch path: a key the focused leaf ignores.
            // ArrowDown is chosen specifically because the runtime does
            // NOT intercept it before the three-phase walk (unlike Tab /
            // Space / Enter / Escape / Cmd+F), so it exercises the generic
            // non-spatial `target_path` construction at
            // runtime.rs:3979-3982 — the exact seam under test.
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );

            // PREMISE (§5.6 step 1 + the step-2 precondition): the focused
            // leaf DID receive the key and ignored it. Pins that the event
            // reached focus dispatch at all; immune to a regression that
            // drops non-spatial dispatch entirely.
            assert!(
                leaf_saw_key.get(),
                "PREMISE: the focused leaf must receive the KeyDown (§5.6 \
                 step 1: route directly to the focused widget's handler)"
            );

            // BAND-AID-IMMUNITY ANCHOR: no widget claimed the event, so
            // dispatch returns `Ignored` both today (single-element path)
            // and after the fix (the ancestor also ignores). Asserting it
            // documents that the BUBBLE itself — the ancestor-handler
            // invocation — not a `Handled` short-circuit or a return-value
            // tweak, is what changes. The genuine observable is the spy
            // below, never this return value.
            assert_eq!(
                result,
                EventResult::Ignored,
                "no handler returned Handled; dispatch returns Ignored \
                 (the observable under test is the ancestor-handler \
                 invocation, NOT the return value)"
            );

            // ── THE SHIP-GATE ASSERTION (band-aid-immune) ───────────────
            // §5.6 step 2: because the focused leaf returned `Ignored`, the
            // key MUST bubble to its ancestor — i.e. the ancestor's
            // `Widget::handle` MUST be invoked with the KeyDown. Today
            // this is FALSE: the non-spatial arm builds `vec![leaf_id]`
            // (single element), so `split_last()` yields an EMPTY
            // `ancestors` and the BUBBLE loop (dispatch.rs:172) never visits
            // the ancestor. When P4.8.2 wires the root-first
            // `arena.parent_of` chain (arena.rs:1249), the ancestor lands in
            // the BUBBLE phase and the spy flips `true` → GREEN.
            assert!(
                ancestor_saw_key.get(),
                "Phase 4.8 P4.8.2 (ARCH §5.6 / INV4, L1842-1852 step 2; \
                 architectural_debt.md Entry 9): a keyboard event IGNORED \
                 by the focused widget MUST bubble to its ancestors. The \
                 ANCESTOR never received the ignored ArrowDown — the \
                 non-spatial dispatch arm (runtime.rs:3979-3982) builds a \
                 single-element `target_path` (`vec![handle.id()]`) with no \
                 ancestor chain, so the BUBBLE phase iterates over nothing. \
                 RED until the wiring replaces it with a root-first chain \
                 via `arena.parent_of` (arena.rs:1249) from the focused id."
            );
        });
    });
}
