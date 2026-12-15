//! **w5-179 — removing an owned root runs its owner's one ending.**
//!
//! A popup removed through `Runtime::remove_widget` instead of its dismissal
//! kept its focus scope registered: the next focus walk hit a scope whose root
//! was gone and debug-panicked "focus scope … refers to missing root" (in
//! release it dangled silently), and the popup-stack entry, the owner's resets
//! and its `dismissed()` stayed behind with it. The same bypass held for every
//! owner of a root: the modal mount, the grid editor, the find bar and the
//! __test-support hook dialog.
//!
//! Ruled (w7-17, one sentence): **a removal of an owned root runs its owner's
//! one ending** — the popup's `dismiss_popup(.., Removed)`, the modal's
//! unmount, the grid editor's unmount, the find bar's dismissal, the hook
//! dialog's unmount — and nothing else; and **no focus scope outlives its
//! root**: a scope whose root dies with no owner to end it is removed by the
//! teardown, one `focus::scope_removed_with_its_root` event each.
//!
//! Real runtime, real widgets. Every arm is RED with the exact reason on the
//! base.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    AlignItems, FlexDirection, FocusManager, GridEditControl, OverlayOrigin, PaintCtx, Popup,
    Renderable, Runtime, TaffyStyleContribution, Widget,
};
use openapp_widgets::{modal_dialog, text, ModalDialog};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const SCOPE_REMOVED: &str = "focus::scope_removed_with_its_root";

fn runtime() -> Runtime {
    static NEXT: AtomicU64 = AtomicU64::new(51_790);
    openapp_text::caret::install_default_text_model_registry_factory();
    let raw = NEXT.fetch_add(1, Ordering::Relaxed);
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(raw).expect("non-zero window id"),
    ))
}

fn tick(rt: &mut Runtime) {
    rt.tick(&[], VIEW, &mut MockPainter::new());
}

fn focused(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

fn insert(rt: &mut Runtime, w: impl Widget + 'static) -> WidgetId {
    rt.insert_dyn_scoped(Box::new(w) as Box<dyn Widget>).0
}

/// A 40×20 leaf, focusable or not.
struct Leaf {
    focusable: bool,
}

impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Leaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}

/// A column of already-inserted children.
struct Stack {
    ids: Vec<WidgetId>,
}

impl Renderable for Stack {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Stack {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

/// A popup's content that borrows `lend` at its mount (the w7-01b2b door).
struct Borrower {
    lend: Vec<WidgetId>,
}

impl Renderable for Borrower {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Borrower {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 60.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let refused = mount.borrow_children(&self.lend);
        assert!(
            refused.is_empty(),
            "fixture: every loan is legal ({refused:?})"
        );
    }
}

/// The window: a column of `P` (focusable, focused) and `extra` leaves.
/// Returns (root, P, the extra leaves).
fn window(rt: &mut Runtime, extra: usize) -> (WidgetId, WidgetId, Vec<WidgetId>) {
    let p = insert(rt, Leaf { focusable: true });
    let extras: Vec<WidgetId> = (0..extra)
        .map(|_| insert(rt, Leaf { focusable: false }))
        .collect();
    let mut ids = vec![p];
    ids.extend(extras.iter().copied());
    let root = insert(rt, Stack { ids });
    rt.set_root(root);
    tick(rt);
    rt.set_focus(Some(p));
    tick(rt);
    (root, p, extras)
}

/// `lifecycle::loan_returned` events by their `by`.
fn returns(sub: &openapp_trace::InstalledTestSubscriber, by: &str) -> usize {
    sub.subscriber()
        .records()
        .iter()
        .filter(|r| {
            r.name == "lifecycle::loan_returned"
                && r.fields.iter().any(|(k, v)| {
                    k == "by" && *v == openapp_trace::OwnedFieldValue::Str(by.to_string())
                })
        })
        .count()
}

/// The `reason` field of every event named `name`.
fn reasons(sub: &openapp_trace::InstalledTestSubscriber, name: &str) -> Vec<String> {
    sub.subscriber()
        .records()
        .into_iter()
        .filter(|r| r.name == name)
        .filter_map(|r| {
            r.fields
                .into_iter()
                .find(|(k, _)| k == "reason")
                .map(|(_, v)| match v {
                    openapp_trace::OwnedFieldValue::Str(s) => s,
                    other => format!("{other:?}"),
                })
        })
        .collect()
}

/// The popup: `remove_widget` of its root runs `dismiss_popup(.., Removed)` —
/// the entry and the scope go, focus returns to the node focused before it
/// opened (or is released when there was none), the owner's DATA resets and
/// `dismissed()` fires once with `Removed`. No scope is left to the backstop.
///
/// The door is asked TWICE for this root — at `remove_widget`'s call and again
/// by the next tick's drain — and is idempotent by construction (the second
/// ask finds no owner): `dismissed()` is exactly `["removed"]`, one ending.
#[test]
fn removing_a_popup_root_runs_the_popups_one_ending() {
    on_main(|| {
        let mut findings = Vec::new();
        for prior in [true, false] {
            let mut rt = runtime();
            let (_root, p, _) = window(&mut rt, 0);
            if !prior {
                rt.set_focus(None);
                tick(&mut rt);
            }
            let scopes = rt.focus().scope_stack_depth();
            let reset = Signal::new(9_u32);
            let popup = Popup::new(Leaf { focusable: true }).reset_on_dismiss(reset.clone(), 0);
            let seen = Rc::new(RefCell::new(Vec::<&'static str>::new()));
            let sink = seen.clone();
            let _dismissed = popup
                .dismissed()
                .subscribe(move |r| sink.borrow_mut().push(r.as_str()));
            let pid = rt.push_popup(popup, OverlayOrigin::Window);
            tick(&mut rt);
            let inside = FocusManager::focus_stops_in(&rt.arena(), pid.widget_id());
            let Some(&stop) = inside.first() else {
                findings.push(format!(
                    "prior={prior}: precondition — the popup has no focus stop"
                ));
                continue;
            };
            rt.set_focus(Some(stop));
            tick(&mut rt);
            assert_eq!(
                (
                    rt.popup_stack_depth(),
                    rt.focus().scope_stack_depth(),
                    focused(&rt)
                ),
                (1, scopes + 1, Some(stop)),
                "prior={prior}: precondition — one popup, its scope, focus inside"
            );
            let sub = openapp_trace::TestSubscriber::install();
            rt.remove_widget(pid.widget_id());
            tick(&mut rt);
            tick(&mut rt);
            openapp_signals::SignalRuntime::flush();
            let want_focus = if prior { Some(p) } else { None };
            if rt.popup_stack_depth() != 0 {
                findings.push(format!(
                    "prior={prior}: the popup-stack entry stays ({} open)",
                    rt.popup_stack_depth()
                ));
            }
            if rt.focus().scope_stack_depth() != scopes {
                findings.push(format!(
                    "prior={prior}: the popup's focus scope stays ({} scopes, want {scopes})",
                    rt.focus().scope_stack_depth()
                ));
            }
            if focused(&rt) != want_focus {
                findings.push(format!(
                    "prior={prior}: focus is {:?}, want {want_focus:?}",
                    focused(&rt)
                ));
            }
            if reset.peek() != 0 {
                findings.push(format!(
                    "prior={prior}: the owner's reset_on_dismiss did not run ({})",
                    reset.peek()
                ));
            }
            if *seen.borrow() != ["removed"] {
                findings.push(format!(
                    "prior={prior}: dismissed() fired {:?}, want [\"removed\"]",
                    seen.borrow()
                ));
            }
            if sub.subscriber().count_events_named(SCOPE_REMOVED) != 0 {
                findings.push(format!(
                    "prior={prior}: the backstop removed a scope the owner's ending owns"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "remove_widget(popup root) runs dismiss_popup:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// The popup's loans come back BY DISMISS on this route — the one funnel —
/// and the writer's backstop returns none; the lent children are the
/// lender's again.
#[test]
fn removing_a_borrowing_popup_returns_its_loans_by_dismiss() {
    on_main(|| {
        let mut rt = runtime();
        let (root, _p, lent) = window(&mut rt, 2);
        let pid = rt.push_popup(
            Popup::new(Borrower { lend: lent.clone() }),
            OverlayOrigin::Window,
        );
        tick(&mut rt);
        let mut view = Vec::new();
        rt.arena().structural_children(root, &mut view);
        assert!(
            lent.iter().all(|l| !view.contains(l)),
            "precondition — both leaves are lent to the popup"
        );
        let sub = openapp_trace::TestSubscriber::install();
        rt.remove_widget(pid.widget_id());
        tick(&mut rt);
        tick(&mut rt);
        view.clear();
        rt.arena().structural_children(root, &mut view);
        let back = lent.iter().filter(|l| view.contains(l)).count();
        assert_eq!((returns(&sub, "dismiss"), returns(&sub, "writer_backstop"), back), (2, 0, 2),
            "remove_widget(popup root) returns its 2 loans by dismiss (the funnel), none by the backstop, and \
             both leaves are the window's again (dismiss, backstop, back)");
    });
}

/// The modal mount: `remove_widget` of a mounted modal runs its unmount
/// (reason `removed`) — the dialog-stack entry and the scope go and focus
/// returns to the node focused before it mounted. No close notification:
/// a structural removal is not a close (the modal's callback carries no
/// reason), so `visible` is not written.
#[test]
fn removing_a_mounted_modal_runs_its_unmount() {
    on_main(|| {
        let mut rt = runtime();
        let visible = rt.scope_run(|| Signal::new(false));
        let dialog: ModalDialog = rt.scope_run(|| modal_dialog(visible.clone(), text("Body")));
        let modal = insert(&mut rt, dialog);
        let p = insert(&mut rt, Leaf { focusable: true });
        let root = insert(
            &mut rt,
            Stack {
                ids: vec![p, modal],
            },
        );
        rt.set_root(root);
        tick(&mut rt);
        rt.set_focus(Some(p));
        tick(&mut rt);
        let scopes = rt.focus().scope_stack_depth();
        visible.set(true);
        tick(&mut rt);
        assert_eq!(
            (rt.dialog_stack_depth(), rt.focus().scope_stack_depth()),
            (1, scopes + 1),
            "precondition — the modal is mounted with its scope"
        );
        let sub = openapp_trace::TestSubscriber::install();
        rt.remove_widget(modal);
        tick(&mut rt);
        tick(&mut rt);
        let got = (
            rt.dialog_stack_depth(),
            rt.focus().scope_stack_depth(),
            focused(&rt),
            reasons(&sub, "dialog::unmount"),
            sub.subscriber().count_events_named(SCOPE_REMOVED),
            visible.peek(),
        );
        assert_eq!(got, (0, scopes, Some(p), vec!["removed".to_string()], 0, true),
            "remove_widget(modal) runs unmount_modal(.., \"removed\"): (dialog stack, scopes, focus, unmount \
             reasons, backstop scope events, visible untouched)");
    });
}

/// The find bar — a popup-stack entry with its OWN scope — ends through
/// `dismiss_find_bar`, not the generic popup arm: the entry, its scope and
/// its surfaced state go, so ⌘F surfaces it again.
#[test]
fn removing_the_find_bar_runs_its_dismissal() {
    on_main(|| {
        let mut rt = runtime();
        let model =
            openapp_text::EditHistory::new(openapp_text::GapBuffer::from("find me".to_string()));
        let field = insert(&mut rt, openapp_widgets::text_field(model).build());
        rt.set_find_bar(openapp_widgets::find_bar_surface);
        rt.set_root(field);
        tick(&mut rt);
        let scopes = rt.focus().scope_stack_depth();
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        tick(&mut rt);
        let bar = rt.popup_stack_topmost_id().map(|pid| pid.widget_id());
        assert!(
            bar.is_some()
                && rt.find_bar_view().is_some()
                && rt.focus().scope_stack_depth() == scopes + 1,
            "precondition — ⌘F surfaced the find bar with its scope"
        );
        let sub = openapp_trace::TestSubscriber::install();
        rt.remove_widget(bar.unwrap());
        tick(&mut rt);
        tick(&mut rt);
        let got = (
            rt.find_bar_view().is_some(),
            rt.popup_stack_depth(),
            rt.focus().scope_stack_depth(),
            sub.subscriber().count_events_named(SCOPE_REMOVED),
        );
        assert_eq!(got, (false, 0, scopes, 0),
            "remove_widget(find bar) runs dismiss_find_bar: (surfaced, popups, scopes, backstop scope events)");
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        tick(&mut rt);
        assert!(
            rt.find_bar_view().is_some(),
            "after the removal ⌘F surfaces the find bar again"
        );
    });
}

/// A grid host whose edit token is the caller's.
struct EditHost {
    token: Signal<Option<u64>>,
}

impl Renderable for EditHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EditHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        Some(GridEditControl::new(
            self.token.read_only(),
            Rc::new(|| Box::new(Leaf { focusable: true }) as Box<dyn Widget>),
            Rc::new(|| {
                Some(openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(10.0, 20.0),
                    size: Size {
                        width: 80.0,
                        height: 20.0,
                    },
                })
            }),
        ))
    }
}

/// The grid editor is RUNTIME-owned; its truth is the host's `edit_token`.
/// `remove_widget(editor)` runs the editor's unmount (reason
/// `editor_removed`): the old editor and its scope go and nothing is left to
/// the backstop. The token is still `Some`, so the next reconcile mounts a
/// FRESH editor — the owner's own fact, ruled (Q4). Any uncommitted text of
/// the removed editor is lost: that is the consequence of the app removing
/// the editor node, not a bug.
#[test]
fn removing_the_grid_editor_runs_its_unmount_and_the_token_remounts_it() {
    on_main(|| {
        let mut rt = runtime();
        let token = Signal::new(Some(0x0001_0002_u64));
        let host = insert(
            &mut rt,
            EditHost {
                token: token.clone(),
            },
        );
        rt.set_root(host);
        tick(&mut rt);
        rt.set_focus(Some(host));
        tick(&mut rt);
        let old = rt.grid_editor_id_for_host(host);
        let scopes = rt.focus().scope_stack_depth();
        assert!(
            old.is_some() && rt.grid_editor_mount_count() == 1,
            "precondition — the editor is mounted"
        );
        let old = old.unwrap();
        let sub = openapp_trace::TestSubscriber::install();
        rt.remove_widget(old);
        tick(&mut rt);
        tick(&mut rt);
        let fresh = rt.grid_editor_id_for_host(host);
        let got = (
            rt.arena().get(old).is_some(),
            fresh.is_some() && fresh != Some(old),
            rt.focus().scope_stack_depth(),
            reasons(&sub, "grid_editor::unmount"),
            sub.subscriber().count_events_named(SCOPE_REMOVED),
        );
        assert_eq!(got, (false, true, scopes, vec!["editor_removed".to_string()], 0),
            "remove_widget(editor) runs unmount_grid_editor(.., \"editor_removed\") and the live token remounts \
             a fresh editor: (old resident, fresh editor, scopes, unmount reasons, backstop scope events)");
    });
}

/// The __test-support hook dialog (`ModalDialog::__p3_12_mount`): its root's
/// removal runs its unmount — the dialog-stack entry and the scope go, focus
/// returns to the node focused before it mounted.
#[test]
fn removing_a_hook_dialogs_root_runs_its_unmount() {
    on_main(|| {
        let mut rt = runtime();
        let visible = rt.scope_run(|| Signal::new(true));
        let dialog: ModalDialog = rt.scope_run(|| modal_dialog(visible, text("Body")));
        let inner = insert(&mut rt, Leaf { focusable: true });
        let droot = insert(&mut rt, Stack { ids: vec![inner] });
        let p = insert(&mut rt, Leaf { focusable: true });
        let root = insert(
            &mut rt,
            Stack {
                ids: vec![p, droot],
            },
        );
        rt.set_root(root);
        tick(&mut rt);
        rt.set_focus(Some(p));
        tick(&mut rt);
        let scopes = rt.focus().scope_stack_depth();
        dialog.__p3_12_mount(&mut rt, droot);
        rt.set_focus(Some(inner));
        tick(&mut rt);
        assert_eq!(
            (
                rt.dialog_stack_depth(),
                rt.focus().scope_stack_depth(),
                focused(&rt)
            ),
            (1, scopes + 1, Some(inner)),
            "precondition — the hook dialog is mounted, focus inside"
        );
        let sub = openapp_trace::TestSubscriber::install();
        rt.remove_widget(droot);
        tick(&mut rt);
        tick(&mut rt);
        let got = (
            rt.dialog_stack_depth(),
            rt.focus().scope_stack_depth(),
            focused(&rt),
            sub.subscriber().count_events_named(SCOPE_REMOVED),
        );
        assert_eq!(got, (0, scopes, Some(p), 0),
            "remove_widget(hook dialog root) runs its unmount: (dialog stack, scopes, focus, backstop scope events)");
        dialog.__p3_12_unmount(&mut rt);
        assert_eq!(
            rt.dialog_stack_depth(),
            0,
            "a later __p3_12_unmount is a no-op"
        );
    });
}

/// A leaf that queues its own drop at its first paint.
struct SelfDropper {
    id: Rc<Cell<Option<WidgetId>>>,
    queued: Cell<bool>,
}

impl Renderable for SelfDropper {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if let Some(id) = self.id.get() {
            if !self.queued.replace(true) {
                ctx.queue_drop(id);
            }
        }
    }
}

impl Widget for SelfDropper {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}

/// The backstop — no focus scope outlives its root. A scope pushed on a node
/// no owner ends (the public `push_scope`) dies with it on every removal
/// route the door does not see — `remove_widget` and `PaintCtx::queue_drop`
/// — with exactly one `focus::scope_removed_with_its_root`, and no panic.
#[test]
fn a_scope_whose_root_dies_unowned_is_removed_by_the_teardown() {
    on_main(|| {
        let mut findings = Vec::new();
        for route in ["remove_widget", "queue_drop"] {
            let mut rt = runtime();
            let cell = Rc::new(Cell::new(None));
            let n = insert(
                &mut rt,
                SelfDropper {
                    id: cell.clone(),
                    queued: Cell::new(false),
                },
            );
            let p = insert(&mut rt, Leaf { focusable: true });
            let root = insert(&mut rt, Stack { ids: vec![p, n] });
            rt.set_root(root);
            let scopes = rt.focus().scope_stack_depth();
            if route == "queue_drop" {
                // Its first paint queues the drop; the scope is pushed
                // between that paint and the next tick's drain.
                cell.set(Some(n));
            }
            tick(&mut rt);
            let _scope = rt.focus_mut().push_scope_non_trapping(n);
            let sub = openapp_trace::TestSubscriber::install();
            if route == "remove_widget" {
                rt.remove_widget(n);
            }
            for _ in 0..3 {
                tick(&mut rt);
            }
            let got = (
                rt.arena().get(n).is_some(),
                rt.focus().scope_stack_depth(),
                sub.subscriber().count_events_named(SCOPE_REMOVED),
            );
            if got != (false, scopes, 1) {
                findings.push(format!("{route}: (resident, scopes, scope events) = {got:?}, want (false, {scopes}, 1)"));
            }
        }
        assert!(
            findings.is_empty(),
            "no focus scope outlives its root:\n  {}",
            findings.join("\n  ")
        );
    });
}
