//! **The DISABLED state is produced by the runtime, before paint** (card
//! `w3-05`).
//!
//! Before this card the arena's `pseudo::DISABLED` bit was written INSIDE
//! `paint` (`poll_disabled(id, self.is_disabled.get())` in 13 widgets, a seeded
//! edge in three more, and an unconditional `false` in ProgressBar /
//! ProgressSpinner), and nothing but paint read it. So a widget that had not
//! painted yet had no bit, and focus — which the runtime decides in `layout`,
//! before paint — never looked at it: a disabled Button stayed in the Tab ring
//! and kept keyboard focus.
//!
//! These probes pin the runtime behaviour against TODAY's API; they were RED
//! before the producer existed.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{pseudo, Runtime, Widget};
use openapp_widgets::{button, chip, column};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).expect("non-zero window id"))
}

/// Mount `root` (built inside the runtime's scope) and return the runtime and
/// the root's children, in order.
fn mount(window: u64, root: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, Vec<WidgetId>) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(wid(window));
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(root);
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let mut kids = Vec::new();
    rt.arena()
        .get(id)
        .expect("root in arena")
        .children(&mut kids);
    (rt, kids)
}

fn tick(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEW, &mut painter);
}

fn tab(rt: &mut Runtime) {
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build(),
    );
    tick(rt);
}

fn disabled_bit(rt: &Runtime, id: WidgetId) -> bool {
    rt.arena().pseudo_state_bits(id) & pseudo::DISABLED != 0
}

fn focused(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

/// P1 — the bit exists BEFORE any paint. `layout` is the pass that decides
/// focus; a bit that only paint produces is invisible to it (and to hit-testing
/// and AX before the first frame).
#[test]
fn a_disabled_button_carries_the_bit_before_any_paint() {
    on_main(|| {
        let (mut rt, kids) = mount(7501, || {
            Box::new(column().child(button("Disabled").disabled(true)))
        });
        rt.layout(VIEW);
        assert!(
            disabled_bit(&rt, kids[0]),
            "after `layout` alone a `.disabled(true)` Button must carry \
             `pseudo::DISABLED` — the runtime produces it, not the paint body"
        );
    });
}

/// P1b — the headless path counts: ONE `tick` is enough (it runs `layout`
/// before paint). A producer wired only to the platform event loop would make
/// every other probe vacuous.
#[test]
fn one_tick_sets_the_bit_on_the_headless_path() {
    on_main(|| {
        let (mut rt, kids) = mount(7502, || {
            Box::new(column().child(button("Disabled").disabled(true)))
        });
        tick(&mut rt);
        assert!(disabled_bit(&rt, kids[0]), "one tick sets DISABLED");
    });
}

/// P2 — disabling the FOCUSED control releases focus on the next frame.
#[test]
fn disabling_a_focused_button_releases_focus() {
    on_main(|| {
        let off = Signal::new(false);
        let o = off.clone();
        let (mut rt, kids) = mount(7503, move || {
            Box::new(column().child(button("Focus me").disabled(o)))
        });
        tick(&mut rt);
        tab(&mut rt);
        assert_eq!(
            focused(&rt),
            Some(kids[0]),
            "precondition: Tab focuses the Button"
        );
        off.set(true);
        tick(&mut rt);
        tick(&mut rt);
        assert_eq!(
            focused(&rt),
            None,
            "a Button disabled while focused must give focus up — a disabled \
             control holds no keyboard focus"
        );
    });
}

/// P2 control — a clickable Chip, whose `is_focusable` already consults its
/// disabled state, releases focus today. It proves the harness can observe the
/// release, so P2's RED is the Button's, not the probe's.
#[test]
fn control_disabling_a_focused_chip_releases_focus() {
    on_main(|| {
        let off = Signal::new(false);
        let o = off.clone();
        let (mut rt, kids) = mount(7504, move || {
            Box::new(column().child(chip("Tag").removable(true).disabled(o)))
        });
        tick(&mut rt);
        tab(&mut rt);
        assert_eq!(
            focused(&rt),
            Some(kids[0]),
            "precondition: Tab focuses the Chip"
        );
        off.set(true);
        tick(&mut rt);
        tick(&mut rt);
        assert_eq!(
            focused(&rt),
            None,
            "control: a disabled Chip gives focus up"
        );
    });
}

/// P3 — Tab skips a disabled control.
#[test]
fn tab_skips_a_disabled_button() {
    on_main(|| {
        let (mut rt, kids) = mount(7505, || {
            Box::new(
                column()
                    .child(button("Disabled").disabled(true))
                    .child(button("Enabled")),
            )
        });
        tick(&mut rt);
        tab(&mut rt);
        assert_eq!(
            focused(&rt),
            Some(kids[1]),
            "the first Tab must land on the ENABLED Button, not the disabled one"
        );
    });
}

fn focus_state(rt: &Runtime, id: WidgetId) -> openapp_widget::PseudoBits {
    rt.arena().pseudo_state_bits(id) & (pseudo::FOCUS | pseudo::FOCUS_POINTER)
}

/// w3-05 (pre-existing bug) — a per-frame ring rebuild that DROPS focus drops
/// the `:focus` pseudo-state with it. The rebuild cleared only the focus
/// manager's slot, so the node it dropped kept `pseudo::FOCUS`. Path: a
/// TRAPPING scope pushed over a focused control outside it.
#[test]
fn w3_05_a_trapping_scope_that_drops_focus_leaves_no_focus_state() {
    on_main(|| {
        let (mut rt, kids) = mount(7506, || {
            Box::new(
                column()
                    .child(button("Outside"))
                    .child(column().child(button("Inside"))),
            )
        });
        tick(&mut rt);
        tab(&mut rt);
        assert_eq!(
            focused(&rt),
            Some(kids[0]),
            "precondition: Tab focuses Outside"
        );
        assert_ne!(focus_state(&rt, kids[0]), 0, "precondition: FOCUS bit set");

        rt.focus_mut().push_scope(kids[1]);
        tick(&mut rt);
        assert_eq!(focused(&rt), None, "the trap drops the outside focus");
        assert_eq!(
            focus_state(&rt, kids[0]),
            0,
            "the dropped control must not keep its `:focus` state"
        );
    });
}

/// w3-05 — the same through the new drop path: disabling the focused control,
/// then re-enabling it, leaves it neither focused nor painted as focused.
#[test]
fn w3_05_a_disabled_then_re_enabled_control_is_not_left_looking_focused() {
    on_main(|| {
        let off = Signal::new(false);
        let o = off.clone();
        let (mut rt, kids) = mount(7507, move || {
            Box::new(column().child(button("Focus me").disabled(o)))
        });
        tick(&mut rt);
        tab(&mut rt);
        assert_eq!(focused(&rt), Some(kids[0]), "precondition: Tab focuses it");

        off.set(true);
        tick(&mut rt);
        tick(&mut rt);
        assert_eq!(focus_state(&rt, kids[0]), 0, "disabled: no `:focus` state");

        off.set(false);
        tick(&mut rt);
        tick(&mut rt);
        assert_eq!(
            focused(&rt),
            None,
            "re-enabled: focus is not restored by itself"
        );
        assert_eq!(
            focus_state(&rt, kids[0]),
            0,
            "re-enabled: the control must not paint as focused"
        );
    });
}
