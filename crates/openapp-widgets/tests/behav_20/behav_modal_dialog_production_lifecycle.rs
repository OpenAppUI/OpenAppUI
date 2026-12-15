//! **Production modal-dialog mount/unmount lifecycle — driven through a REAL
//! `Runtime` frame loop (NOT the `__p3_12_*` __test-support hooks).**
//!
//! # What this pins (the v0.2 GAP the reconcile closes)
//!
//! A widget's `layout(&self)` cannot mutate the runtime, so in production no
//! `ModalDialog` / `FormDialog` pushed onto the per-window `dialog_stack` →
//! production modals had NO Esc dismissal, NO outside-click dismissal, and NO
//! focus trap (the *consuming* dispatch arms existed, but nothing fed them).
//! The fix adds `Widget::as_modal_control` + an arena modal-id sidecar +
//! `Runtime::reconcile_modal_dialogs` (called in `tick`), which peeks each
//! registered modal's `visible` signal and mounts/unmounts it (push/pop focus
//! scope + dialog-stack entry) on the real frame loop, feeding the panel rect
//! after layout for the outside-click hit-test.
//!
//! Every witness drives an ACTUAL `runtime.tick(...)` (build arena → set root
//! → flip `visible` → tick → dispatch events) and asserts PRODUCTION state
//! (`dialog_stack_depth`, `focus().scope_stack_depth`, `visible.peek()`,
//! blocked/consumed clicks) — it NEVER calls `__p3_12_mount` /
//! `__p3_12_unmount`. So it is band-aid-immune to the __test-support path.
//!
//! # Why RED before the fix
//!
//! At the pre-implementation state neither dialog returns a `ModalControl`,
//! no arena sidecar records them, and `tick` runs no modal reconcile — so a
//! `visible=true` tick leaves `dialog_stack_depth == 0` (never mounts), Esc /
//! outside-click never dismiss, and no focus scope is pushed. Every assertion
//! that expects mount / dismissal / trap fails RED.
//!
//! # AP#18 revert-replay
//!
//! Reverting `reconcile_modal_dialogs` (or the `as_modal_control` overrides,
//! or the arena registration) re-REDs the mount assertions: no tick pushes a
//! dialog-stack entry, so depth stays 0 and no dismiss path resolves.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, UiEvent, Widget, WidgetHandle,
};
use openapp_widgets::{
    modal_dialog, text, FormDialog, FormError, FormField, FormFieldKind, FormFields, ModalDialog,
};
use openapp_widgets_testkit::{count_falling_edges, count_fires, FallingEdges, Fires};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};
// Full-viewport `dialog_content_rect` = centered 60% → 480×360 at (160,120).
const OUTSIDE_PANEL: Point = Point::new(10.0, 10.0);
const INSIDE_PANEL: Point = Point::new(400.0, 300.0);

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

// ─── A focusable "behind the scrim" widget that records MouseDown hits ──────

struct ClickSpy {
    clicked: Rc<Cell<bool>>,
}
impl Renderable for ClickSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ClickSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.clicked.set(true);
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "ClickSpy"
    }
}

// ─── A structural root that overlaps its children at the full viewport ──────
//
// Both children get the SAME full-viewport committed bounds (Stack-style
// overlap), children declared bottom-to-top so the LAST id is topmost for
// hit-testing. Lets a witness put a `ClickSpy` UNDER a modal and prove the
// modal blocks clicks from reaching it.

struct OverlapRoot {
    ids: Vec<WidgetId>,
}
impl Renderable for OverlapRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OverlapRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OverlapRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|id| StructuralChildPlacement::new(*id, rect))
                .collect(),
        ))
    }
}

// ─── FormDialog fixture ─────────────────────────────────────────────────────

struct TestFields {
    important: Signal<bool>,
}
impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Important",
            FormFieldKind::toggle(self.important.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

// ════════════════════════════════════════════════════════════════════════
// ModalDialog — the modal is the window ROOT (its committed bounds == the
// viewport, so the panel rect is the centered `dialog_content_rect`).
// ════════════════════════════════════════════════════════════════════════

/// Build a runtime rooted at a `ModalDialog` with `visible` initially false.
/// Returns (runtime, visible, dismiss_count).
fn modal_root_rig(esc_policy: bool, outside_policy: bool) -> (Runtime, Signal<bool>, FallingEdges) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Owner ruling #1: the close notification is `visible`'s falling edge.
    let dismiss_count = count_falling_edges(&visible);
    let dialog: ModalDialog = runtime.scope_run(|| {
        modal_dialog(visible.clone(), text("Body"))
            .title("Confirm")
            .dismiss_on_escape(esc_policy)
            .dismiss_on_outside_click(outside_policy)
    });

    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, dismiss_count)
}

/// Witness #1 — `visible=true` then tick → the modal MOUNTS (dialog stack
/// depth 1 + focus scope pushed). Witness #8 (tail) — `visible=false` then
/// tick → UNMOUNTS (stack empties, scope popped).
#[test]
fn modal_visible_true_tick_mounts_then_false_tick_unmounts() {
    on_main(|| {
        let (mut runtime, visible, _dc) = modal_root_rig(true, true);

        // Pre: closed → no tick yet.
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[#1 pre] a hidden modal must not be on the dialog stack"
        );

        // Flip visible → tick → mounts.
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "[#1] visible=true + tick must MOUNT the modal (dialog stack depth 1) via the \
             production reconcile"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[#1] mounting must push the focus-trap scope (depth 1)"
        );

        // Flip hidden → tick → unmounts (#8).
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[#8] visible=false + tick must UNMOUNT (dialog stack empty)"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[#8] unmounting must pop the focus scope (depth 0)"
        );
    });
}

/// Witness #2 — Esc closes a mounted modal (visible flips false, stack
/// empties) when `dismiss_on_escape=true`.
#[test]
fn modal_esc_dismisses_when_policy_on() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[#2 pre] mounted");

        let r = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "[#2] Esc must be consumed by the dialog-stack arm"
        );
        assert!(
            !visible.peek(),
            "[#2] Esc must write visible=false (single source of truth)"
        );
        assert_eq!(dc.get(), 1, "[#2] `visible` fell exactly once");

        // Next frame observes the flip → unmounts.
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[#2] the post-Esc tick must unmount the modal"
        );
    });
}

/// Witness #3 — an outside-click (a point on the scrim, OUTSIDE the panel
/// rect) closes the modal when `dismiss_on_outside_click=true`.
#[test]
fn modal_outside_click_dismisses_when_policy_on() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime); // mounts + feeds the panel rect

        let r = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "[#3] outside-click must be consumed by the dialog-stack arm"
        );
        assert!(
            !visible.peek(),
            "[#3] an outside-the-panel click must dismiss (visible=false)"
        );
        assert_eq!(dc.get(), 1, "[#3] `visible` fell once");

        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[#3] unmounted next frame");
    });
}

/// Witness #4 — an inside-click (a point INSIDE the panel) does NOT close the
/// modal.
#[test]
fn modal_inside_click_does_not_dismiss() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime);

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = INSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            visible.peek(),
            "[#4] a click INSIDE the panel must NOT dismiss the modal"
        );
        assert_eq!(
            dc.get(),
            0,
            "[#4] `visible` must not fall for an inside-click"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "[#4] the modal stays mounted after an inside-click"
        );
    });
}

/// Witness #7 — policy OFF swallows the input without closing:
/// `dismiss_on_escape(false)` + `dismiss_on_outside_click(false)`.
#[test]
fn modal_policy_off_swallows_without_closing() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(false, false);
        visible.set(true);
        tick(&mut runtime);

        // Esc — swallowed (modal blocks it) but NOT dismissed.
        let r_esc = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            r_esc,
            EventResult::Handled,
            "[#7] Esc must still be CONSUMED (modal blocks it from lower layers)"
        );
        assert!(
            visible.peek(),
            "[#7] dismiss_on_escape(false): Esc must NOT close the modal"
        );

        // Outside-click — swallowed but NOT dismissed.
        let r_click = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            r_click,
            EventResult::Handled,
            "[#7] outside-click must still be CONSUMED (modal input-blocking)"
        );
        assert!(
            visible.peek(),
            "[#7] dismiss_on_outside_click(false): outside-click must NOT close"
        );
        assert_eq!(dc.get(), 0, "[#7] `visible` never fell");
        assert_eq!(runtime.dialog_stack_depth(), 1, "[#7] still mounted");
    });
}

/// Witness #6 — focus trap + restore: the focus scope is pushed while open
/// (trap), and on close focus returns to the pre-dialog widget.
#[test]
fn modal_focus_trap_and_restore() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        // A pre-dialog focusable widget UNDER the modal in the live tree (so
        // it survives the post-unmount tab-ring rebuild — the production
        // shape), holds focus before the modal opens.
        let clicked = Rc::new(Cell::new(false));
        let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: clicked.clone(),
        }) as Box<dyn Widget>);
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![behind_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(behind_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(behind_id),
            "[#6 pre] the behind widget holds focus before the modal opens"
        );

        // Open → tick → focus scope pushed (trap) + pre-focus captured.
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[#6] the focus scope traps focus while the modal is open"
        );

        // Close → tick → scope popped, focus restored to the behind widget.
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[#6] the scope is popped on unmount"
        );
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(behind_id),
            "[#6] on close, focus must RESTORE to the pre-dialog widget"
        );
    });
}

/// Witness #5 — modal input-blocking: a focusable widget mounted BEHIND the
/// scrim does NOT receive an outside-click while the dialog is open.
///
/// Non-vacuous: with the modal CLOSED, the same click DOES reach the behind
/// widget (control); with the modal OPEN, it is blocked.
#[test]
fn modal_blocks_click_from_reaching_widget_behind() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));
        let clicked = Rc::new(Cell::new(false));

        // Insert the behind spy + the modal, overlap them at the viewport.
        let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: clicked.clone(),
        }) as Box<dyn Widget>);
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        // Children bottom-to-top: behind UNDER modal (modal topmost).
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![behind_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // CONTROL — modal CLOSED: the click reaches the behind spy.
        tick(&mut runtime);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            clicked.get(),
            "[#5 control] with the modal CLOSED the click must reach the behind widget \
             (else the test is vacuous)"
        );

        // Reset + open the modal.
        clicked.set(false);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[#5 pre] modal mounted");

        // BLOCKED — modal OPEN: the outside-click is consumed by the modal and
        // never reaches the behind widget.
        let r = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "[#5] the outside-click is consumed by the modal's dialog-stack arm"
        );
        assert!(
            !clicked.get(),
            "[#5] modal input-blocking: the widget BEHIND the scrim must NOT receive the \
             outside-click while the dialog is open"
        );
    });
}

/// Witness #9 (leak regression) — a modal REMOVED FROM THE ARENA while still
/// mounted must be UNMOUNTED by the next reconcile (dialog-stack entry + focus
/// scope reclaimed), not orphaned.
///
/// Root cause pinned: `reconcile_modal_dialogs` iterates ONLY the arena's
/// `modal_ids` sidecar, and `arena.remove` retains the removed id OUT of that
/// sidecar — so a still-mounted modal that vanished from the arena is never
/// revisited and `unmount_modal` never runs, leaving the window PERMANENTLY
/// modally blocking (Esc/every click swallowed) with a trapped focus scope and
/// nothing on screen. The post-loop sweep of `modal_mounts` for ids no longer
/// resident in the arena fixes it.
///
/// RED before the fix: both `dialog_stack_depth()` and `scope_stack_depth()`
/// stay 1 after the post-removal tick.
#[test]
fn modal_removed_from_arena_while_mounted_is_unmounted() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        // A behind widget keeps the OverlapRoot's live subtree non-empty after
        // the modal is severed, so post-removal layout has a valid child.
        let clicked = Rc::new(Cell::new(false));
        let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: clicked.clone(),
        }) as Box<dyn Widget>);
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![behind_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // Open → tick → mounts (dialog stack + focus scope).
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "[#9 pre] the modal mounts (dialog stack depth 1)"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[#9 pre] the focus-trap scope is pushed"
        );

        // Sever the modal from the arena WHILE it is still mounted (drops it
        // from the `modal_ids` sidecar; the `modal_mounts` entry survives).
        let removed = runtime.arena_mut().remove(modal_id);
        assert!(
            removed.is_some(),
            "[#9] the modal was resident before removal"
        );

        // The next reconcile must reclaim the orphaned mount.
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[#9] a modal removed from the arena while mounted must be UNMOUNTED \
             (dialog stack reclaimed) — else the window stays permanently modally blocking"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[#9] the trapped focus scope must be popped when the mounted modal vanishes"
        );
    });
}

/// Witness #10 (mid-stack leak regression) — unmounting a NON-topmost modal
/// (the bottom of two stacked open modals) must reclaim ITS focus scope +
/// dialog-stack entry by id, without disturbing the surviving topmost modal.
///
/// Root cause pinned: `unmount_modal` used strict-LIFO `pop_scope` / `pop_dialog`,
/// which no-op for a non-topmost id — so closing the bottom modal removed its
/// `modal_mounts` bookkeeping but ORPHANED its focus scope + dialog-stack entry
/// (a zombie that leaves the window permanently modally blocking). The fix uses
/// `remove_scope_by_id` + `remove_dialog_by_id` (by-id, mid-stack-safe).
///
/// Closes the NON-topmost modal explicitly (resolved from
/// `dialog_stack_topmost_id`) so the mid-stack path is exercised regardless of
/// mount order. RED before the fix: `dialog_stack_depth()` /
/// `scope_stack_depth()` stay 2 after closing the bottom modal.
#[test]
fn modal_midstack_unmount_reclaims_without_disturbing_topmost() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible_a = runtime.scope_run(|| Signal::<bool>::new(false));
        let visible_b = runtime.scope_run(|| Signal::<bool>::new(false));
        let dialog_a: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible_a.clone(), text("A")).title("A"));
        let dialog_b: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible_b.clone(), text("B")).title("B"));
        let (a_id, _) = runtime.insert_dyn_scoped(Box::new(dialog_a) as Box<dyn Widget>);
        let (b_id, _) = runtime.insert_dyn_scoped(Box::new(dialog_b) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![a_id, b_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // Open BOTH → tick → both mount (two dialog-stack entries + two scopes).
        visible_a.set(true);
        visible_b.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            2,
            "[#10 pre] both modals mount (dialog stack depth 2)"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            2,
            "[#10 pre] both focus-trap scopes are pushed"
        );

        // Resolve which is topmost, then close the OTHER (the bottom/non-topmost
        // modal) so we exercise the mid-stack removal path regardless of mount
        // order.
        let topmost = runtime
            .dialog_stack_topmost_id()
            .expect("[#10] a modal is on top");
        let (bottom_visible, surviving_top) = if topmost == b_id {
            (&visible_a, b_id)
        } else {
            (&visible_b, a_id)
        };

        // Close the BOTTOM modal → tick → its scope + entry reclaimed BY ID.
        bottom_visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "[#10] unmounting the BOTTOM (non-topmost) modal must remove ITS stack entry \
             by id — strict-LIFO pop_dialog no-ops for a non-topmost id → RED: stays 2 \
             (a zombie entry that leaves the window permanently modally blocking)"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[#10] the bottom modal's focus scope must be reclaimed by id \
             (remove_scope_by_id), leaving the surviving topmost scope intact"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            Some(surviving_top),
            "[#10] the surviving topmost modal is undisturbed"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// FormDialog — same lifecycle, dismissal reuses cancel semantics (`cancelled()`).
// ════════════════════════════════════════════════════════════════════════

fn form_root_rig(esc_policy: bool, outside_policy: bool) -> (Runtime, Signal<bool>, Fires) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Construct-then-MOUNT: build in the runtime's own session so every child
    // lands in the REAL arena (a `detached_build` throwaway arena's ids are
    // meaningless here — mounted, they alias whatever the real arena holds).
    let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
        FormDialog::new(
            visible.clone(),
            TestFields {
                important: Signal::new(false),
            },
        )
        .title("Edit")
        .dismiss_on_escape(esc_policy)
        .dismiss_on_outside_click(outside_policy)
    });
    // Owner ruling #1: a cancel-class close is the `cancelled()` one-shot —
    // the exact successor of the old `on_cancel` spy.
    let cancel_count = count_fires(&dialog.cancelled());

    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, cancel_count)
}

/// Witness #1/#8 for FormDialog — mount on `visible=true` tick, unmount on
/// `visible=false` tick.
#[test]
fn form_dialog_visible_toggle_mounts_and_unmounts() {
    on_main(|| {
        let (mut runtime, visible, _cc) = form_root_rig(true, true);

        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[form #1 pre] hidden");

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "[form #1] visible=true + tick must MOUNT the FormDialog"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[form #1] focus scope pushed"
        );

        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[form #8] visible=false + tick must UNMOUNT"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[form #8] scope popped"
        );
    });
}

/// Witness #2 for FormDialog — Esc dismisses (fires on_cancel, flips visible).
#[test]
fn form_dialog_esc_dismisses_via_on_cancel() {
    on_main(|| {
        let (mut runtime, visible, cc) = form_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[form #2 pre] mounted");

        let r = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "[form #2] Esc consumed");
        assert!(!visible.peek(), "[form #2] Esc flips visible=false");
        assert_eq!(
            cc.get(),
            1,
            "[form #2] Esc dismissal reuses on_cancel semantics (fired once)"
        );

        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[form #2] unmounted");
    });
}

/// Witness #3 for FormDialog — outside-click dismisses (on_cancel + visible).
#[test]
fn form_dialog_outside_click_dismisses() {
    on_main(|| {
        let (mut runtime, visible, cc) = form_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime);

        let r = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "[form #3] outside-click consumed");
        assert!(!visible.peek(), "[form #3] outside-click dismisses");
        assert_eq!(cc.get(), 1, "[form #3] on_cancel fired once");
    });
}

/// Witness #4 for FormDialog — inside-click does NOT dismiss.
#[test]
fn form_dialog_inside_click_does_not_dismiss() {
    on_main(|| {
        let (mut runtime, visible, cc) = form_root_rig(true, true);
        visible.set(true);
        tick(&mut runtime);

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = INSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            visible.peek(),
            "[form #4] inside-click keeps the dialog open"
        );
        assert_eq!(cc.get(), 0, "[form #4] on_cancel not fired");
        assert_eq!(runtime.dialog_stack_depth(), 1, "[form #4] still mounted");
    });
}

/// Witness #7 for FormDialog — policy OFF swallows without closing.
#[test]
fn form_dialog_policy_off_swallows() {
    on_main(|| {
        let (mut runtime, visible, cc) = form_root_rig(false, false);
        visible.set(true);
        tick(&mut runtime);

        let r_esc = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(r_esc, EventResult::Handled, "[form #7] Esc still consumed");
        assert!(visible.peek(), "[form #7] Esc(false) does not close");

        let r_click = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            r_click,
            EventResult::Handled,
            "[form #7] click still consumed"
        );
        assert!(visible.peek(), "[form #7] outside(false) does not close");
        assert_eq!(cc.get(), 0, "[form #7] on_cancel never fired");
        assert_eq!(runtime.dialog_stack_depth(), 1, "[form #7] still mounted");
    });
}

/// Build a runtime with a behind `ClickSpy` UNDER a `FormDialog` in an
/// `OverlapRoot` (FormDialog topmost). Returns (runtime, visible, behind_id,
/// clicked-flag). Shared by the FormDialog input-block + focus-trap witnesses.
fn form_overlap_rig() -> (Runtime, Signal<bool>, WidgetId, Rc<Cell<bool>>) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let clicked = Rc::new(Cell::new(false));
    let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
        clicked: clicked.clone(),
    }) as Box<dyn Widget>);
    // Construct-then-MOUNT in the runtime's own session (see `form_root_rig`).
    let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
        FormDialog::new(
            visible.clone(),
            TestFields {
                important: Signal::new(false),
            },
        )
        .title("Edit")
    });
    let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
        ids: vec![behind_id, form_id],
    }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, behind_id, clicked)
}

/// Witness #5 for FormDialog — modal input-blocking: a focusable widget behind
/// the scrim does NOT receive an outside-click while the FormDialog is open
/// (non-vacuous: with it CLOSED the same click reaches the behind widget).
#[test]
fn form_dialog_blocks_click_from_reaching_widget_behind() {
    on_main(|| {
        let (mut runtime, visible, _behind_id, clicked) = form_overlap_rig();

        // CONTROL — closed: the click reaches the behind spy.
        tick(&mut runtime);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            clicked.get(),
            "[form #5 control] with the FormDialog CLOSED the click must reach the behind \
             widget (else the test is vacuous)"
        );

        // Open the FormDialog.
        clicked.set(false);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[form #5 pre] mounted");

        // BLOCKED — open: the outside-click is consumed and never reaches behind.
        let r = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "[form #5] the outside-click is consumed by the FormDialog's dialog-stack arm"
        );
        assert!(
            !clicked.get(),
            "[form #5] modal input-blocking: the widget BEHIND the scrim must NOT receive the \
             outside-click while the FormDialog is open"
        );
    });
}

/// Witness #6 for FormDialog — focus trap + restore: the focus scope traps
/// focus while open, and on close focus returns to the pre-dialog widget.
#[test]
fn form_dialog_focus_trap_and_restore() {
    on_main(|| {
        let (mut runtime, visible, behind_id, _clicked) = form_overlap_rig();

        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(behind_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(behind_id),
            "[form #6 pre] the behind widget holds focus before the dialog opens"
        );

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[form #6] the focus scope traps focus while the FormDialog is open"
        );

        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[form #6] the scope is popped on unmount"
        );
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(behind_id),
            "[form #6] on close, focus must RESTORE to the pre-dialog widget"
        );
    });
}
