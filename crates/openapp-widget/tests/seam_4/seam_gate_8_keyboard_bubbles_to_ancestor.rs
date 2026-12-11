// SEAM-GATE #8: Keyboard events do not bubble to ancestors (§5.6/INV4) — ARCH docs/ARCHITECTURE.md §5.6 L1830-1839 — RED until migration (architectural_debt.md).
//
//! BEHAVIORAL ship-gate for the incomplete non-spatial-dispatch migration.
//!
//! # The canonical path (ARCHITECTURE.md §5.6 / INV4, L1830-1839)
//!
//! For events without a spatial target (keyboard, IME):
//!
//! > 1. Focus check: if a widget has keyboard focus, route directly to
//! >    that widget's `event()` handler.
//! > 2. **If the focused widget returns `EventResult::Ignored`, bubble up
//! >    to ancestors following the bubble-phase rule above.**
//! > 3. If no widget has focus, events are dropped.
//!
//! Step 2 — bubbling a keyboard event the focused widget *ignored* up to
//! its ancestors — is the wired behavior this gate pins.
//!
//! # What ships today (UNWIRED — the migration is incomplete)
//!
//! `crates/openapp-widget/src/runtime.rs:4000-4007` builds the non-spatial
//! `target_path` as `vec![handle.id()]` — a **single-element** path
//! containing only the focused widget id, with no ancestor chain. The
//! method's own rustdoc (runtime.rs:2996-2999) admits:
//!
//! > "Phase 1 does not yet build the ancestor chain for keyboard events —
//! >  the focused widget receives the event directly with no capture or
//! >  bubble."
//!
//! The three-phase dispatcher (`dispatch::dispatch`, exercised by
//! `tests/dispatch_three_phase.rs`) ALREADY bubbles correctly when handed a
//! multi-element root→leaf path — see
//! `three_phase_capture_target_bubble_order`. So both halves of the seam
//! exist: the dispatcher (sink) bubbles, and `parent_of` (the source of the
//! ancestor chain) is populated for every registered child. ONLY the wiring
//! in the non-spatial arm — turning the focused id into a root-first
//! ancestor chain via `arena.parent_of` — is missing.
//!
//! # Why this COMPILES today and FAILS today, GREENs on migration
//!
//! Every symbol used here exists now: `Runtime::new`, `arena_mut`,
//! `insert_dyn`, `set_root`, `focus_mut().focus(WidgetHandle::from_id(..))`,
//! `dispatch_event(&UiEvent::KeyDown { .. })`. The widget tree is a real
//! `RecordingAncestor` (a container mirroring `Container`'s
//! `register_children` + `children` discipline, so the runtime stamps the
//! `parent_of(child) -> ancestor` link automatically) wrapping a focusable
//! `IgnoringLeaf` that returns `Ignored` for the key.
//!
//! The gate drives `KeyDown { ArrowDown }` (deliberately NOT Tab / Space /
//! Enter / Escape, which the runtime intercepts BEFORE the three-phase walk)
//! with focus on the leaf. Today the single-element path means the ancestor
//! NEVER sees the event → `ancestor_saw_key` stays `false` → the final
//! assertion FAILS. When the migration replaces `vec![handle.id()]` with the
//! root-first `parent_of` chain, the ignored key bubbles to the ancestor →
//! `ancestor_saw_key` flips `true` → GREEN.
//!
//! Run: `cargo test -p openapp-widget --test seam_gate_8_keyboard_bubbles_to_ancestor`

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
// Mirror the established pattern (see `tests/dispatch_three_phase.rs`)
// and route every `SignalScope` / `Runtime` touch through one worker.
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────
// `IgnoringLeaf` — focusable leaf widget that records when it handles a
// `KeyDown` and ALWAYS returns `Ignored` (the §5.6 step-2 precondition:
// the focused widget ignored the key, so it must bubble).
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
        // The focused widget IGNORES the key — this is exactly the
        // §5.6 step-2 precondition that must trigger ancestor bubble.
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
// `Container` (`crates/openapp-widgets/src/container.rs:408-441`)
// child-registration discipline:
//   * `register_children` drains the inline child into the arena via
//     `insert_dyn` and remembers its id, and
//   * `children(out)` reports that id post-registration,
// so the arena's `record_parent_links_for` stamps
// `parent_of(child) -> ancestor` automatically (arena.rs:883-893). Its
// `handle` records whether it ever receives a `KeyDown` — the bubble
// witness.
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
            // The bubble witness: this is the ancestor, and the focused
            // child returned `Ignored`. Under the WIRED migration this
            // runs in the BUBBLE phase; today it never runs because the
            // non-spatial `target_path` is a single element (the leaf).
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
        // runtime's traversal (and `record_parent_links_for`) descends
        // into the child. Mirrors `Container::children`.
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

/// SEAM-GATE #8 — keyboard ignored by the focused widget MUST bubble to
/// its ancestors (ARCHITECTURE.md §5.6 / INV4, L1830-1839).
///
/// RED today: `runtime.rs:4000-4007` builds the non-spatial `target_path`
/// as `vec![handle.id()]` (single element, no ancestor chain), so the key
/// the focused leaf ignores never reaches the ancestor. GREEN when the
/// migration builds the root-first ancestor chain via `arena.parent_of`.
#[test]
fn seam_gate_8_ignored_keydown_bubbles_from_focused_child_to_ancestor() {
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

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(8).unwrap()));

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

            // Sanity: the runtime knows leaf's parent is the ancestor —
            // i.e. the SOURCE of the ancestor chain the migration must
            // walk is present. (Public confirmation that the test tree is
            // well-formed; the missing piece is purely the wiring that
            // USES this link in the non-spatial dispatch arm.)
            assert_ne!(
                leaf_id, root_id,
                "leaf and ancestor must be distinct widgets"
            );

            // Seed keyboard focus on the LEAF (the focused widget that
            // will ignore the key). No spatial event needed — focus is
            // set programmatically via the public FocusManager API.
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(leaf_id));
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(leaf_id),
                "focus must be seeded on the leaf before dispatch"
            );

            // Drive the canonical non-spatial scenario: a key the focused
            // leaf ignores. ArrowDown is chosen specifically because the
            // runtime does NOT intercept it before the three-phase walk
            // (unlike Tab / Space / Enter / Escape), so it exercises the
            // generic non-spatial `target_path` construction at
            // runtime.rs:4000-4007 — the exact seam under test.
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );

            // The focused leaf DID receive the key and ignored it — this
            // is §5.6 step 1 + the step-2 precondition. (Pins that the
            // event reached focus dispatch at all; immune to a regression
            // that drops non-spatial dispatch entirely.)
            assert!(
                leaf_saw_key.get(),
                "the focused leaf must receive the KeyDown (§5.6 step 1: \
                 route directly to the focused widget's handler)"
            );

            // No widget claimed the event, so dispatch returns Ignored
            // both today (single-element path) and after the migration
            // (ancestor also ignores) — asserting it documents that the
            // bubble itself, not a Handled short-circuit, is what changes.
            assert_eq!(
                result,
                EventResult::Ignored,
                "no handler returned Handled; dispatch returns Ignored"
            );

            // ── THE SHIP-GATE ASSERTION ──────────────────────────────
            // §5.6 step 2: because the focused leaf returned `Ignored`,
            // the key MUST bubble to its ancestor. Today this is FALSE —
            // the non-spatial arm builds `vec![leaf_id]` (single element),
            // so the ancestor is never in the dispatch path. When the
            // migration wires the root-first `arena.parent_of` chain, the
            // ancestor lands in the BUBBLE phase and observes the key.
            assert!(
                ancestor_saw_key.get(),
                "SEAM-GATE #8 (ARCH §5.6 / INV4, L1830-1839): a keyboard \
                 event IGNORED by the focused widget MUST bubble to its \
                 ancestors. The ancestor never received the ignored \
                 ArrowDown — the non-spatial dispatch arm \
                 (runtime.rs:4000-4007) builds a single-element \
                 `target_path` (`vec![handle.id()]`) with no ancestor \
                 chain. RED until the migration replaces it with a \
                 root-first chain via `arena.parent_of` from the focused \
                 id (architectural_debt.md)."
            );
        });
    });
}
