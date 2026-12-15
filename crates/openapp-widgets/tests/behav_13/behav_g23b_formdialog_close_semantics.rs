//! **G23b — FormDialog close-notification semantics: `on_cancel` fires only
//! for CANCEL-class closes, exactly once.**
//!
//! `FormDialog` maps [`openapp_widget::ModalControl::on_dismiss`] onto CANCEL
//! semantics (clear the validation error + fire the installed `on_cancel`),
//! and the runtime's every-close contract (api-next-wave nw2) fires
//! `on_dismiss` on EVERY `visible=false` unmount. Composed naively, the
//! dialog's OWN action paths mis-notify at HEAD:
//!
//! * a SUCCESSFUL Apply's own `visible.set(false)` close fires `on_cancel`
//!   right after `on_apply` — an Apply is not a Cancel;
//! * a Cancel-button click fires the installed `on_cancel` TWICE (once from
//!   the button closure, once from the unmount's every-close notification).
//!
//! The fix: the dialog's own action paths (Apply-success + Cancel button +
//! `try_apply` + `trigger_cancel`) mark their own close on the dialog's
//! `ModalCloseNotice` before their `visible.set(false)`; the notice consumes
//! the mark and skips the cancelled Event for such closes (the dialog's
//! cancelled subscription still clears the error on every cancel). FOREIGN
//! closes — Esc, outside-click, an app writing
//! `visible.set(false)` — carry no latch and keep notifying exactly once
//! (the nw2 contract, unchanged; the Esc/outside dedup was already carried
//! by the runtime's `dismiss_notified` latch).
//!
//! AP#18 revert-replay: dropping the latch consumption in `as_modal_control`
//! re-REDs W1/W2/W6; the foreign-close pins W3–W5 stay green either way.

#![allow(clippy::bool_assert_comparison)]
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Alignment, Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{EventSubscription, Signal, SignalScope};

use openapp_widget::{dynamic, Runtime, Sizable, Widget};
use openapp_widgets::{
    container, stack, FormDialog, FormError, FormField, FormFieldKind, FormFields,
};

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

const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 800.0,
};

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9700));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

struct TwoFields {
    name: Signal<String>,
    important: Signal<bool>,
}

impl FormFields for TwoFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Name", FormFieldKind::text(self.name.clone()), false),
            FormField::new(
                "Important",
                FormFieldKind::toggle(self.important.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Mounted consumer-shaped rig (dialog OPEN + settled). Returns
/// `(runtime, visible, applied, cancelled, root_id)`.
#[allow(clippy::type_complexity)]
/// Owner ruling #1 — an OUTER-lived home for the one-shot subscriptions of a
/// `dynamic(visible)`-mounted dialog. A `EventSubscription` is anchored in an
/// effect owned by the scope that was current at `subscribe()`; the dynamic's
/// per-build scope dies with the very close it reports (scope drop disposes
/// its effects before the flush delivers — the programmatic-close arm pins
/// exactly this), so the subscriptions are registered under THIS scope, which
/// outlives every rebuild, and their handles are kept here too.
struct OuterSubs {
    scope: SignalScope,
    subs: RefCell<Vec<EventSubscription>>,
}

impl OuterSubs {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            scope: SignalScope::new(),
            subs: RefCell::new(Vec::new()),
        })
    }
}

/// `(runtime, visible, applied_count, cancelled_count, root_id, outer_subs)`.
type Rig = (
    Runtime,
    Signal<bool>,
    Rc<Cell<u32>>,
    Rc<Cell<u32>>,
    WidgetId,
    Rc<OuterSubs>,
);

fn open_rig() -> Rig {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let applied = Rc::new(Cell::new(0u32));
    let cancelled = Rc::new(Cell::new(0u32));
    let subs = OuterSubs::new();

    let body = {
        let visible_for_dyn = visible.clone();
        let applied = applied.clone();
        let cancelled = cancelled.clone();
        let subs = Rc::clone(&subs);
        runtime.scope_run(move || {
            let dialog_holder = dynamic(
                visible_for_dyn.clone(),
                (),
                move |open: &bool, _| -> Box<dyn Widget> {
                    if *open {
                        let applied = applied.clone();
                        let cancelled = cancelled.clone();
                        let subs = Rc::clone(&subs);
                        let dialog = FormDialog::new(
                            visible_for_dyn.clone(),
                            TwoFields {
                                name: Signal::new(String::new()),
                                important: Signal::new(false),
                            },
                        )
                        .title("Edit");
                        // Owner ruling #1: the one-shots are Events; subscribe
                        // under the OUTER scope (see `OuterSubs`).
                        subs.scope.run(|| {
                            let mut stash = subs.subs.borrow_mut();
                            stash.push(
                                dialog
                                    .applied()
                                    .subscribe(move |_| applied.set(applied.get() + 1)),
                            );
                            stash.push(
                                dialog
                                    .cancelled()
                                    .subscribe(move |_| cancelled.set(cancelled.get() + 1)),
                            );
                        });
                        dialog.into_boxed_widget()
                    } else {
                        container().width(0.0).height(0.0).into_boxed_widget()
                    }
                },
            )
            .hug();
            stack()
                .align(Alignment::Center)
                .child(container().fill())
                .child(dialog_holder)
        })
    };
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(body) as Box<dyn Widget>);
    runtime.set_root(root_id);

    tick(&mut runtime);
    visible.set(true);
    for _ in 0..4 {
        tick(&mut runtime);
    }
    assert_eq!(runtime.dialog_stack_depth(), 1, "[rig] dialog mounted");
    (runtime, visible, applied, cancelled, root_id, subs)
}

fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
}

/// `(cancel, apply)` — the LAST two Buttons under the dialog.
fn action_buttons(runtime: &Runtime, root: WidgetId) -> (WidgetId, WidgetId) {
    let mut forms = Vec::new();
    {
        forms.extend(
            (runtime)
                .find(openapp_platform::query::Query::type_name("FormDialog").in_subtree(root)),
        );
    };
    let mut buttons = Vec::new();
    {
        buttons.extend(
            (runtime)
                .find(openapp_platform::query::Query::type_name("Button").in_subtree(forms[0])),
        );
    };
    assert!(buttons.len() >= 2, "Cancel + Apply present");
    (buttons[buttons.len() - 2], buttons[buttons.len() - 1])
}

/// Drive the close through unmount + a few settle frames so the every-close
/// notification (if any) has fired before the counters are read.
fn settle(runtime: &mut Runtime) {
    for _ in 0..3 {
        tick(runtime);
    }
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — a successful Apply does NOT fire on_cancel.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w1_apply_click_fires_apply_not_cancel() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, root_id, _subs) = open_rig();
        let (_cancel, apply) = action_buttons(&runtime, root_id);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = apply;
            let runtime: &mut Runtime = __w606_input_0;
            let id: WidgetId = __w606_input_1;

            let r = bounds_of(runtime, id).expect("button committed bounds");
            let center = openapp_geo::space::Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            );
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
        };
        settle(&mut runtime);
        assert!(!visible.peek(), "[W1] Apply closed the dialog");
        assert_eq!(applied.get(), 1, "[W1] `applied` fired once");
        assert_eq!(
            cancelled.get(),
            0,
            "[W1] a SUCCESSFUL Apply must not fire on_cancel — at HEAD the \
             every-close unmount notification relays through the dialog's \
             cancel semantics and on_cancel fires right after on_apply"
        );
        assert_eq!(runtime.dialog_stack_depth(), 0, "[W1] unmounted");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — the Cancel button fires on_cancel EXACTLY once.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w2_cancel_click_fires_cancel_exactly_once() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, root_id, _subs) = open_rig();
        let (cancel, _apply) = action_buttons(&runtime, root_id);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = cancel;
            let runtime: &mut Runtime = __w606_input_0;
            let id: WidgetId = __w606_input_1;

            let r = bounds_of(runtime, id).expect("button committed bounds");
            let center = openapp_geo::space::Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            );
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
        };
        settle(&mut runtime);
        assert!(!visible.peek(), "[W2] Cancel closed the dialog");
        assert_eq!(applied.get(), 0, "[W2] no apply");
        assert_eq!(
            cancelled.get(),
            1,
            "[W2] the Cancel button must fire on_cancel EXACTLY once — at HEAD \
             it fires twice (button closure + the every-close unmount relay)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W3 — Esc still fires on_cancel exactly once (foreign close, unchanged).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w3_escape_fires_cancel_exactly_once() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, _root_id, _subs) = open_rig();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        settle(&mut runtime);
        assert!(!visible.peek(), "[W3] Esc closed the dialog");
        assert_eq!(applied.get(), 0, "[W3] no apply");
        assert_eq!(
            cancelled.get(),
            1,
            "[W3] Esc fires `cancelled` exactly once"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W4 — an outside (scrim) click still fires on_cancel exactly once.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w4_outside_click_fires_cancel_exactly_once() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, _root_id, _subs) = open_rig();
        let far = openapp_geo::space::Point::new(15.0, 15.0);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = far;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = far;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        settle(&mut runtime);
        assert!(!visible.peek(), "[W4] outside click closed the dialog");
        assert_eq!(applied.get(), 0, "[W4] no apply");
        assert_eq!(
            cancelled.get(),
            1,
            "[W4] an outside click fires on_cancel exactly once"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W5 — a PROGRAMMATIC app-side close still notifies exactly once (the nw2
//        every-close contract — must survive the latch fix).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w5_programmatic_external_close_fires_cancel_exactly_once() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, _root_id, _subs) = open_rig();
        visible.set(false); // app-side controller close — no dialog action ran
        settle(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[W5] unmounted");
        assert_eq!(applied.get(), 0, "[W5] no apply");
        assert_eq!(
            cancelled.get(),
            1,
            "[W5] an app-side visible.set(false) close must still notify \
             exactly once (nw2 every-close contract)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W6 — DIRECT-mounted (dialog as the window root, no dynamic wrapper):
//        a foreign programmatic close still notifies exactly once. The
//        direct-call `try_apply` / `trigger_cancel` twins are covered
//        detached by behav_adv_c3_c2 (T3) — a mounted dialog is owned by
//        the arena as `dyn Widget`, so the concrete methods are not
//        reachable there; the button paths (W1/W2) ARE those twins live.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w6_direct_mounted_foreign_close_fires_cancel_exactly_once() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(true));
        let applied = Rc::new(Cell::new(0u32));
        let cancelled = Rc::new(Cell::new(0u32));
        let dialog: FormDialog<TwoFields> = {
            let applied = applied.clone();
            let cancelled = cancelled.clone();
            runtime.scope_run(|| {
                let dialog = FormDialog::new(
                    visible.clone(),
                    TwoFields {
                        name: Signal::new(String::new()),
                        important: Signal::new(false),
                    },
                )
                .title("Edit");
                dialog
                    .applied()
                    .listen(move |_| applied.set(applied.get() + 1));
                dialog
                    .cancelled()
                    .listen(move |_| cancelled.set(cancelled.get() + 1));
                dialog
            })
        };
        let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        runtime.set_root(form_id);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W6] mounted");

        visible.set(false); // foreign close — no dialog action ran
        settle(&mut runtime);
        assert_eq!(
            cancelled.get(),
            1,
            "[W6] a direct-mounted foreign close notifies exactly once"
        );
        assert_eq!(applied.get(), 0, "[W6] no apply ran");
    });
}
