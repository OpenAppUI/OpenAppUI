//! **A disabled container disables its whole subtree** (card `w3-05`).
//!
//! `container().disabled(..)` (and Column / Row / Stack / GroupBox) declare
//! ONE input for the subtree; the runtime produces `pseudo::DISABLED` +
//! `pseudo::DISABLED_INHERITED` on every descendant before paint, and every
//! consumer reads that bit:
//!
//! - P4: the bit survives the descendants' own paints (ProgressBar used to
//!   write `false` every frame);
//! - a descendant is not Tab-reachable, a click fires nothing, AX announces it
//!   unavailable, and re-enabling restores all of it;
//! - a SECONDARY click on it reaches the nearest ENABLED ancestor (its context
//!   menu), while a primary press does not;
//! - a tooltip still shows over a disabled button (hover is not activation);
//! - an assistive-technology action that would change a disabled control is
//!   refused like a pointer press is.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{
    pseudo, AxRole, EventCtx, PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{
    button, column, container, progress_bar, radio_group, slider, text_field, Button,
    TooltipOverlay,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn bits(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> openapp_widget::PseudoBits {
    common::main_runtime(h).arena().pseudo_state_bits(id)
}

fn centre(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Point {
    let r = h.widget_bounds(id).expect("mounted bounds");
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

fn button_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.find(openapp_platform::query::Query::role(AxRole::Button, None))
        .unique_ax()
        .and_then(|hit| hit.widget_id())
        .expect("the button's AX node")
}

/// P4 — every descendant of a disabled container carries DISABLED (and
/// DISABLED_INHERITED) after several painted frames, including the controls
/// with no `.disabled` of their own that used to CLEAR the bit in paint.
#[test]
fn a_disabled_container_disables_every_descendant_across_their_paints() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = common::mount(WIN, || {
            column().child(
                container().disabled(true).body(
                    column()
                        .child(button("Save"))
                        .child(slider(Signal::new(0.5)))
                        .child(text_field(openapp_text::GapBuffer::new()).build())
                        .child(progress_bar(Signal::new(0.4))),
                ),
            )
        });
        let rt = common::main_runtime(&h);
        let arena = rt.arena();
        let roots: Vec<WidgetId> = rt
            .descendants(rt.root().expect("root"))
            .into_iter()
            .filter(|id| {
                let b = arena.pseudo_state_bits(*id);
                b & pseudo::DISABLED != 0 && b & pseudo::DISABLED_INHERITED == 0
            })
            .collect();
        assert_eq!(
            roots.len(),
            1,
            "exactly one node — the container — is disabled by its OWN input"
        );
        let subtree: Vec<WidgetId> = rt
            .descendants(roots[0])
            .into_iter()
            .filter(|id| *id != roots[0])
            .collect();
        let mut kinds = Vec::new();
        for id in &subtree {
            let w = arena.get(*id).expect("descendant");
            let b = arena.pseudo_state_bits(*id);
            assert!(
                b & pseudo::DISABLED != 0 && b & pseudo::DISABLED_INHERITED != 0,
                "{} inside a disabled container must carry DISABLED + \
                 DISABLED_INHERITED after three painted frames (bits {b:#010b})",
                w.type_name()
            );
            kinds.push(w.type_name());
        }
        for kind in ["Button", "Slider", "TextField", "ProgressBar"] {
            assert!(
                kinds.iter().any(|k| k.contains(kind)),
                "precondition: the subtree holds a {kind} ({kinds:?})"
            );
        }
    });
}

/// A descendant of a disabled container: not Tab-reachable, a click fires
/// nothing, AX says unavailable — and re-enabling the CONTAINER restores all
/// three.
#[test]
fn a_descendant_of_a_disabled_container_is_inert_until_re_enabled() {
    on_main(|| {
        let off = Signal::new(true);
        let fired = Signal::new(0_u32);
        let (o, f) = (off.clone(), fired.clone());
        let mut h = common::mount(WIN, move || {
            let save = button("Save");
            let f = f.clone();
            save.clicked().listen(move |_| f.set(f.peek() + 1));
            column().child(container().disabled(o.clone()).body(save))
        });
        let id = button_id(&h);

        assert!(
            bits(&h, id) & pseudo::DISABLED != 0,
            "the button inherits DISABLED"
        );
        assert!(
            !h.tab_order().contains(&id),
            "not Tab-reachable while disabled"
        );
        assert!(
            h.find(openapp_platform::query::Query::role(AxRole::Button, None))
                .unique_ax()
                .expect("button node")
                .node
                .state
                .disabled,
            "AX announces the button unavailable"
        );
        let _ = h.click(id);
        assert_eq!(
            fired.peek(),
            0,
            "a click on a disabled descendant fires nothing"
        );

        off.set(false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            bits(&h, id) & pseudo::DISABLED,
            0,
            "re-enabled: the bit clears"
        );
        assert!(
            h.tab_order().contains(&id),
            "re-enabled: Tab-reachable again"
        );
        assert!(
            !h.find(openapp_platform::query::Query::role(AxRole::Button, None))
                .unique_ax()
                .expect("button node")
                .node
                .state
                .disabled,
            "re-enabled: AX announces it available"
        );
        let _ = h.click(id);
        assert_eq!(fired.peek(), 1, "re-enabled: the click fires");
    });
}

/// Disabling the FOCUSED control releases focus AND its `:focus` state — a
/// re-enabled control must not come back looking focused.
#[test]
fn disabling_the_focused_control_clears_its_focus_state_too() {
    on_main(|| {
        let off = Signal::new(false);
        let o = off.clone();
        let mut h = common::mount(WIN, move || {
            column().child(container().disabled(o.clone()).body(button("Save")))
        });
        let id = button_id(&h);
        let _ = h.press_key(openapp_platform::Key::Tab);
        assert_eq!(h.focused_widget(), Some(id), "precondition: Tab focuses it");
        assert!(
            bits(&h, id) & pseudo::FOCUS != 0,
            "precondition: FOCUS bit set"
        );

        off.set(true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.focused_widget(),
            None,
            "a disabled control holds no focus"
        );
        assert_eq!(
            bits(&h, id) & (pseudo::FOCUS | pseudo::FOCUS_POINTER),
            0,
            "the focus the runtime dropped is dropped from the pseudo-state too"
        );
        off.set(false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            bits(&h, id) & pseudo::FOCUS,
            0,
            "re-enabled, the control is not focused and must not paint as focused"
        );
    });
}

/// The mouse buttons of every press a [`PressHost`] was offered.
type PressLog = Rc<RefCell<Vec<MouseButton>>>;

/// An ENABLED ancestor that records every mouse press reaching it — the
/// stand-in for a widget with a context menu.
struct PressHost {
    inner: RefCell<Option<Box<dyn Widget>>>,
    child: RefCell<Vec<WidgetId>>,
    log: PressLog,
}
impl Renderable for PressHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PressHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "PressHost"
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Logs unhandled descendant presses during bubble; never consumes.
        if let UiEvent::MouseDown { button, .. } = event {
            self.log.borrow_mut().push(*button);
        }
        EventResult::Ignored
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft))
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

fn press_host_app(disabled: bool) -> (HeadlessHarness<WidgetApp>, PressLog, Signal<u32>) {
    let log: PressLog = Rc::new(RefCell::new(Vec::new()));
    let right = Signal::new(0_u32);
    let (l, r) = (Rc::clone(&log), right.clone());
    let h = common::mount(WIN, move || {
        let target = button("Target");
        let r = r.clone();
        target.right_clicked().listen(move |_| r.set(r.peek() + 1));
        PressHost {
            inner: RefCell::new(Some(Box::new(container().disabled(disabled).body(target)))),
            child: RefCell::new(Vec::new()),
            log: Rc::clone(&l),
        }
    });
    (h, log, right)
}

/// A SECONDARY click on a disabled descendant is delivered to the nearest
/// ENABLED ancestor (its context menu); primary activation ignores disabled
/// receivers and bubbles to enabled ancestors. Enabled secondary lands on the button.
#[test]
fn a_secondary_click_on_a_disabled_descendant_reaches_the_enabled_ancestor() {
    on_main(|| {
        let (mut h, log, right) = press_host_app(true);
        let at = centre(&h, button_id(&h));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = at;
            let __w606_input_2 = MouseButton::Right;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let at: Point = __w606_input_1;
            let button: MouseButton = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        assert_eq!(
            right.peek(),
            0,
            "the disabled button's own right-click never fires"
        );
        assert_eq!(
            log.borrow().as_slice(),
            &[MouseButton::Right],
            "the secondary press reaches the nearest enabled ancestor"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = at;
            let __w606_input_2 = MouseButton::Left;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let at: Point = __w606_input_1;
            let button: MouseButton = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        assert_eq!(
            log.borrow().as_slice(),
            &[MouseButton::Right, MouseButton::Left],
            "a PRIMARY press ignores disabled receivers and reaches the enabled ancestor"
        );

        let (mut h, _log, right) = press_host_app(false);
        let at = centre(&h, button_id(&h));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = at;
            let __w606_input_2 = MouseButton::Right;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let at: Point = __w606_input_1;
            let button: MouseButton = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        assert_eq!(
            right.peek(),
            1,
            "control: enabled, the secondary press is the button's own"
        );
    });
}

/// A tooltip still shows over a disabled button: hover is not activation.
#[test]
fn a_tooltip_still_shows_over_a_disabled_button() {
    on_main(|| {
        let mut app = {
            let detached_app = WidgetApp::new(|| {
                WidgetApp::root(
                    container()
                        .disabled(true)
                        .body(Button::new("Save").tooltip("Save changes")),
                )
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                || {
                    let mut tooltip = TooltipOverlay::new();
                    tooltip.set_delay(Duration::ZERO);
                    tooltip
                },
            )
        };
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime.layout(Size {
            width: 240.,
            height: 100.,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10., 10.),
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        runtime.flush_signals();
        runtime.layout(Size {
            width: 240.0,
            height: 100.0,
        });
        let tooltip = runtime
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite));
        assert_eq!(
            tooltip.as_ref().and_then(|hit| hit.node.name.as_deref()),
            Some("Save changes"),
            "hovering a disabled button still shows its tooltip"
        );
    });
}

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    for_test
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

fn node_id(
    update: &accesskit::TreeUpdate,
    role: accesskit::Role,
    label: Option<&str>,
) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role && (label.is_none() || n.label() == label))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("a {role:?} node {label:?} must be published"))
}

/// An AT action that would CHANGE a control inside a disabled container is
/// refused: a radio option's press, a slider's increment. Control: the same
/// actions work once the container is re-enabled.
#[test]
fn an_assistive_action_on_a_disabled_descendant_is_refused() {
    on_main(|| {
        let off = Signal::new(true);
        let choice = Signal::new(0_u8);
        let level = Signal::new(0.5_f32);
        let (o, c, l) = (off.clone(), choice.clone(), level.clone());
        let mut h = common::mount(WIN, move || {
            column().child(
                container().disabled(o.clone()).body(
                    column()
                        .child(radio_group(c.clone()).option(0, "A").option(1, "B"))
                        .child(slider(l.clone())),
                ),
            )
        });
        let router = install_at(&mut h);
        let tree = common::main_runtime(&h)
            .publish_full_ax_tree()
            .into_accesskit();
        let b = node_id(&tree, accesskit::Role::RadioButton, Some("B"));
        let s = node_id(&tree, accesskit::Role::Slider, None);

        send(&router, accesskit::Action::Click, b);
        send(&router, accesskit::Action::Increment, s);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            choice.peek(),
            0,
            "a disabled radio option refuses the AT press"
        );
        assert_eq!(
            level.peek(),
            0.5,
            "a disabled slider refuses the AT increment"
        );

        off.set(false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        send(&router, accesskit::Action::Click, b);
        send(&router, accesskit::Action::Increment, s);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            choice.peek(),
            1,
            "control: re-enabled, the AT press selects B"
        );
        assert!(
            level.peek() > 0.5,
            "control: re-enabled, the AT increment steps"
        );
    });
}
