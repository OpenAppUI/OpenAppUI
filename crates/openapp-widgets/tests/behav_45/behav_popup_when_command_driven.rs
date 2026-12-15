//! BEHAVIORAL witness — `popup_when` opens a focus-scoped modal from a COMMAND
//! (a `Signal<bool>` flip) with NO triggering widget and NO `EventCtx`.
//!
//! This is the gap `EventCtx::mount_popup` cannot fill: a menu command
//! (`MenuItem::action(.., || …)` — a bare `Fn()`) / keyboard shortcut / any
//! non-widget code path never holds an `EventCtx`, so it can only write a
//! signal. These pin that a `popup_when` host placed in the laid-out tree turns
//! `open.set(true)` — issued from OUTSIDE any widget's `handle` — into a real
//! focus-scoped popup, and `open.set(false)` / Escape back into a dismissal.
//!
//! Observables (all band-aid-immune — real `Runtime` popup stack + focus scope):
//!   1. `open.set(true)` + a layout pass mounts a popup AND pushes a focus
//!      scope (`popup_stack_depth` 0→1 AND `scope_stack_depth` 0→1) — the
//!      focus-scoping a plain `dynamic` overlay structurally lacks.
//!   2. `open.set(false)` + layout dismisses it (both depths back to 0).
//!   3. Escape through the runtime popup-stack arm dismisses AND resets
//!      `open` to `false` (two-way binding; no re-mount / double-dismiss next
//!      frame).
//!   4. Content is rebuilt fresh on each open (a new popup widget id + a
//!      bumped build counter per open).
//!   5. The trapping focus scope blurs a widget focused BEHIND the popup — so a
//!      keystroke can no longer route to the editor underneath (the exact
//!      correctness bug a pointer-only overlay leaves open).
//!
//! AP#18 revert-replay: reverting the `push_popup(popup)` call in
//! `PopupWhen::reconcile` (or the `open.set(false)` reset in its `on_dismiss`)
//! re-REDs obs 1 / obs 3 respectively.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{
    popup_when, EventCtx, PaintCtx, Popup, PopupAnchor, PopupDismissReason, Renderable, Runtime,
    Widget, WidgetHandle,
};

// The composed-body gap witness builds real `column().child(text(..))` content
// inside a `popup_when` closure — the normal composed style. `openapp-widgets`
// is a dev-dependency of this crate (the P1.8.7 `column`/`text` seam-test
// precedent); the build graph stays acyclic (dev-deps are not transitive).
use openapp_widgets::{column, text};

// ─── main-thread worker (signals runtime is main-thread-pinned) ────────────

use openapp_widgets_testkit::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xB0B_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ─── leaves + a minimal container ──────────────────────────────────────────

/// Non-focusable popup content.
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// A focusable "editor" behind the popup that records every `KeyDown` it sees.
struct FocusableLeaf {
    keys: Rc<Cell<u32>>,
}
impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusableLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::KeyDown { .. }) {
            self.keys.set(self.keys.get() + 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

/// Minimal multi-child structural container (mirrors the real `Container`
/// child-registration discipline so the arena parents each child).
struct Container {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Container {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
    fn type_name(&self) -> &'static str {
        "Container"
    }
}

/// Stand up a runtime rooted on a `Container` over `children`, run one layout
/// pass (so the reactive subscriptions register), and return `(runtime,
/// child_ids)`.
fn build(children: Vec<Box<dyn Widget>>) -> (Runtime, Vec<WidgetId>) {
    let mut runtime = fresh_runtime();
    let container = Container {
        inline: Some(children),
        ids: Vec::new(),
    };
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(container));
    runtime.set_root(root_id);
    runtime.layout(SIZE);
    let mut ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root registered")
        .children(&mut ids);
    (runtime, ids)
}

fn layout(runtime: &mut Runtime) {
    SignalRuntime::flush();
    runtime.layout(SIZE);
}

/// The mounted popup's anchor, read by downcasting the arena node.
fn topmost_popup_anchor(runtime: &Runtime) -> PopupAnchor {
    let id = runtime
        .popup_stack_topmost_id()
        .expect("a popup is mounted")
        .widget_id();
    let arena = runtime.arena();
    let w = arena.get(id).expect("popup widget resident");
    let popup = (w as &dyn std::any::Any)
        .downcast_ref::<Popup>()
        .expect("topmost popup widget is a Popup");
    popup.anchor_source().peek()
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 1 + 2 — a command-driven open mounts a FOCUS-SCOPED popup; close dismisses.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn command_signal_mounts_and_dismisses_focus_scoped_popup() {
    on_main(|| {
        let open = Signal::new(false);
        // The host is the whole tree; nothing else drives it — the `open` flip
        // below stands in for a menu command with no `EventCtx`.
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);

        assert_eq!(runtime.popup_stack_depth(), 0, "closed: no popup");
        assert_eq!(runtime.focus().scope_stack_depth(), 0, "closed: no scope");

        // OPEN from outside any widget handler.
        open.set(true);
        layout(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "open.set(true) + layout mounts the popup with NO EventCtx"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "the mounted popup pushed a FOCUS SCOPE — the trap a plain \
             dynamic overlay structurally lacks"
        );

        // CLOSE from outside any widget handler.
        open.set(false);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 0, "open.set(false) dismisses");
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "the focus scope is popped on dismiss"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 3 — Escape dismisses AND resets `open` (two-way); reconcile stays consistent.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn escape_dismisses_and_resets_open_signal() {
    on_main(|| {
        let open = Signal::new(false);
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);

        open.set(true);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "mounted");

        // Escape through the real runtime popup-stack dismiss arm.
        runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "Escape dismissed the popup through the Popup primitive"
        );
        assert!(
            !open.peek(),
            "the popup on_dismiss drove open=false — the signal reflects reality"
        );

        // Next reconcile must NOT re-mount (open=false) or double-dismiss
        // (mount tracking cleared by on_dismiss).
        layout(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "reconcile stays consistent after a runtime-side dismiss"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 4 — content is rebuilt FRESH each open (new popup id + bumped counter).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn content_rebuilt_fresh_each_open() {
    on_main(|| {
        let open = Signal::new(false);
        let builds = Rc::new(Cell::new(0u32));
        let builds_c = builds.clone();
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), move || {
            builds_c.set(builds_c.get() + 1);
            EmptyLeaf
        }))]);

        // Open #1.
        open.set(true);
        layout(&mut runtime);
        assert_eq!(builds.get(), 1, "first open built content once");
        let id1 = runtime
            .popup_stack_topmost_id()
            .expect("open #1 popup")
            .widget_id();

        // Close.
        open.set(false);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 0, "closed between opens");

        // Open #2.
        open.set(true);
        layout(&mut runtime);
        assert_eq!(builds.get(), 2, "second open rebuilt content afresh");
        let id2 = runtime
            .popup_stack_topmost_id()
            .expect("open #2 popup")
            .widget_id();

        assert_ne!(
            id1, id2,
            "each open mounts a FRESH popup widget (rebuilt per open, not reused)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 5 — a keystroke can no longer reach the widget BEHIND the modal
//   (end-to-end through the real dispatch path — the headline correctness bug).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn trapping_scope_stops_keystrokes_reaching_widget_behind() {
    on_main(|| {
        let open = Signal::new(false);
        let keys = Rc::new(Cell::new(0u32));
        // Tree: [editor (focusable), popup_when host]. The editor stands in for
        // the document field the plain-overlay workaround leaves keyboard-live.
        let (mut runtime, ids) = build(vec![
            Box::new(FocusableLeaf { keys: keys.clone() }),
            Box::new(popup_when(open.clone(), || EmptyLeaf)),
        ]);
        let editor = ids[0];

        // BASELINE — the editor behind holds focus and a real KeyDown reaches it
        // (proves the routing + counter are live, so a later "still 1" is real).
        runtime.rebuild_focus_tab_ring_for_test_support();
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(editor));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(editor),
            "precondition: the editor behind holds focus"
        );
        runtime.dispatch_event(&{
            let __w606_input_0 = "a";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            keys.get(),
            1,
            "baseline: a keystroke routes to the focused editor"
        );

        // Open the modal from a command; apply the trap (ring rebuild filters to
        // the topmost trapping scope — non-focusable content ⇒ empty ring ⇒ the
        // out-of-scope editor is blurred).
        open.set(true);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "modal mounted");
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "a trapping focus scope is on the stack"
        );
        runtime.rebuild_focus_tab_ring_for_test_support();
        assert!(
            runtime.focus().focused().is_none(),
            "the trapping scope blurred the editor behind"
        );

        // END-TO-END: a keystroke through the real dispatch path no longer
        // reaches the document behind the modal (counter stays at the baseline).
        runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            keys.get(),
            1,
            "the trap holds: no keystroke routes to the editor behind the modal \
             (still 1, not 2) — the exact pointer-only-overlay leak, fixed"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 6 — idempotence: repeated layout passes while open do not double-mount.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn steady_state_open_does_not_double_mount() {
    on_main(|| {
        let open = Signal::new(false);
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);
        open.set(true);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "mounted once");
        // Several more layout passes with `open` still true must NOT stack a
        // second copy (the `mounted` guard in reconcile).
        layout(&mut runtime);
        layout(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "still exactly one popup after repeated layout passes while open"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 7 — builder forwardings: dismiss policy, on_dismiss reason+order, anchor.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn dismiss_on_escape_false_disables_the_escape_dismiss() {
    on_main(|| {
        let open = Signal::new(false);
        let (mut runtime, _ids) = build(vec![Box::new(
            popup_when(open.clone(), || EmptyLeaf).dismiss_on_escape(false),
        )]);
        open.set(true);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "mounted");

        // Escape must NOT dismiss (the builder disabled it).
        runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "dismiss_on_escape(false) keeps the popup on Escape"
        );
        assert!(open.peek(), "and leaves the open signal true");

        // The signal path still dismisses.
        open.set(false);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 0, "signal dismiss still works");
    });
}

#[test]
fn custom_on_dismiss_fires_after_reset_with_reason() {
    on_main(|| {
        let open = Signal::new(false);
        // Record (fired, reason, open-as-seen-by-the-callback).
        let seen: Rc<Cell<Option<(PopupDismissReason, bool)>>> = Rc::new(Cell::new(None));
        let seen_c = seen.clone();
        let host = popup_when(open.clone(), || EmptyLeaf);
        host.dismissed().listen({
            let open = open.clone();
            move |reason| {
                // The internal two-way reset (open.set(false)) runs BEFORE the fire.
                seen_c.set(Some((*reason, open.peek())));
            }
        });
        let (mut runtime, _ids) = build(vec![Box::new(host)]);
        open.set(true);
        layout(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "mounted");

        // Programmatic dismiss via the signal.
        open.set(false);
        layout(&mut runtime);
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        let (reason, open_at_call) = seen.get().expect("user on_dismiss fired");
        assert!(
            matches!(reason, PopupDismissReason::Programmatic),
            "the user callback receives the runtime-computed reason (Programmatic)"
        );
        assert!(
            !open_at_call,
            "the user callback runs AFTER the internal reset (open already false)"
        );
    });
}

#[test]
fn custom_anchor_propagates_to_the_mounted_popup() {
    on_main(|| {
        let open = Signal::new(false);
        let at = PopupAnchor::at_point(openapp_geo::Point::new(12.0, 34.0));
        let (mut runtime, _ids) = build(vec![Box::new(
            popup_when(open.clone(), || EmptyLeaf).anchor(at),
        )]);
        open.set(true);
        layout(&mut runtime);
        assert_eq!(
            topmost_popup_anchor(&runtime),
            at,
            "a non-default .anchor(..) must propagate through build_popup to the \
             mounted popup (default is WindowCenter)"
        );
    });
}

/// Card `w3-33` — a DIRECTIONAL anchor (`Below` / `Above` / `Left` / `Right`)
/// The default target is the live host parent, the node that declares it; without a
/// target the overlay pass would fall back to the window origin and paint the popup at
/// (0, 0). A non-directional anchor stays target-free.
#[test]
fn a_directional_anchor_is_anchored_to_its_live_host_parent() {
    on_main(|| {
        let open = Signal::new(false);
        let (mut runtime, _ids) = build(vec![Box::new(
            popup_when(open.clone(), || EmptyLeaf).anchor(PopupAnchor::below()),
        )]);
        open.set(true);
        layout(&mut runtime);
        let id = runtime
            .popup_stack_topmost_id()
            .expect("a popup is mounted")
            .widget_id();
        let target = {
            let arena = runtime.arena();
            let w = arena.get(id).expect("popup widget resident");
            (w as &dyn std::any::Any)
                .downcast_ref::<Popup>()
                .expect("topmost popup widget is a Popup")
                .anchor_target_id()
        };
        assert_eq!(
            target,
            runtime.root(),
            "a `Below` popup_when popup uses its live host parent as the default target"
        );

        let open = Signal::new(false);
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);
        open.set(true);
        layout(&mut runtime);
        let id = runtime
            .popup_stack_topmost_id()
            .expect("a popup is mounted")
            .widget_id();
        let arena = runtime.arena();
        let w = arena.get(id).expect("popup widget resident");
        let target = (w as &dyn std::any::Any)
            .downcast_ref::<Popup>()
            .expect("topmost popup widget is a Popup")
            .anchor_target_id();
        assert_eq!(
            target, None,
            "the default window-centred anchor needs no target"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// GAP witness — a COMPOSED build body (`column().child(text(..))`) must mount
// WITHOUT panic AND drain its children into the REAL window arena.
//
// `popup_when`'s signature `build: impl Fn() -> W` reads as "return any widget",
// inviting the normal composed style used everywhere else (`dynamic`,
// `for_each`, view fns). But `PopupWhen::build_popup` runs `(self.build)()` from
// `layout` (via `reconcile`), where there is NO ambient build arena — so a
// composed body's ambient-adoption `.child(..)` primitive hit the ADR §3.1
// outside-a-session panic. The other `popup_when` witnesses above all use
// hand-written `Widget` leaves (`EmptyLeaf`), which never touch the build cx, so
// this path was untested (and `popup_when` had ZERO real callers).
//
// This pins TWO distinct fixes at once (each with its own AP#18 revert):
//   * BUILD SESSION — `(self.build)()` runs under `paint_build`, so
//     `.child(..)` sees the cx present-but-unborrowable and takes the value-box
//     pending path (no id resolved against the dropped throwaway); the nested
//     pending values drain into the REAL arena at the popup's own `push_popup`
//     → `insert_dyn_scoped` mount. WITHOUT it, `column().child(text(..))`
//     PANICS at layout below.
//   * SINGLE-BOX — the erased `Box<dyn Widget>` content reaches the arena WITHOUT
//     being re-boxed (`Popup::new` routes it through `into_boxed_widget`, not
//     `Box::new`). A re-boxed `Box<Box<dyn Widget>>` binds the `impl Widget for
//     Box<dyn Widget>` blanket NO-OP `register_children`, so the Column's
//     children never drain — a mounted-but-EMPTY popup (SEVERANCE). WITHOUT it,
//     the arena walk below finds the Column resident but childless.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn composed_build_body_mounts_and_resolves_children_in_the_arena() {
    on_main(|| {
        let open = Signal::new(false);
        // The normal composed style — a `column().child(text(..))` built INSIDE
        // the popup's build closure, NOT a hand-written `Widget` impl.
        let (mut runtime, _ids) = build(vec![Box::new(popup_when(open.clone(), || {
            column().child(text("hi"))
        }))]);

        // OPEN — this runs `(self.build)()` for the FIRST time (the closure, and
        // thus `column()`/`text()`, is only invoked on the false→true edge).
        // Without a build session it panics HERE; the panic unwinds through
        // `on_main`'s catch and fails the test.
        open.set(true);
        layout(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "a composed `column().child(text(..))` body mounts without panic"
        );

        // The content must be a FIRST-CLASS arena subtree, not a severed value
        // box: Popup → Column → Text, every id resident in the REAL window arena.
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("a popup is mounted")
            .widget_id();
        let arena = runtime.arena();

        let mut popup_kids = Vec::new();
        arena
            .get(popup_id)
            .expect("popup widget resident")
            .children(&mut popup_kids);
        assert_eq!(
            popup_kids.len(),
            1,
            "the popup drained its single content child (the Column) into the arena"
        );
        let column_id = popup_kids[0];

        let mut column_kids = Vec::new();
        arena
            .get(column_id)
            .expect("the composed Column content is resident in the arena")
            .children(&mut column_kids);
        assert_eq!(
            column_kids.len(),
            1,
            "the Column's `.child(text(..))` resolved to a REAL arena id — a \
             re-boxed `Box<dyn Widget>` content binds the blanket no-op \
             `register_children` and leaves the Column childless (severance)"
        );
        let text_id = column_kids[0];
        assert_eq!(
            arena
                .get(text_id)
                .expect("the Text leaf is resident in the arena")
                .type_name(),
            "Text",
            "the composed leaf mounted as a first-class Text node"
        );
    });
}
