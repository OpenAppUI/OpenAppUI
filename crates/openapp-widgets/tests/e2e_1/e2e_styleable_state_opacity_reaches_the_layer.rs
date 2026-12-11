//! **A declared state-slot opacity reaches the runtime's layer** (card `w3-03`).
//!
//! Since w3-03 a rung's opacity — `.hover_style(Style { opacity, .. })`, the
//! stock disabled dim, a caller's `.disabled_style(..)` — is not painted by the
//! widget. The runtime composites the node in ONE layer at
//! [`openapp_widget::node_layer_opacity`]: its group opacity × its state rung,
//! which the widget answers through `Widget::state_opacity`. That function is
//! the one `paint_subtree` pushes, so a widget whose hook ignores a state it
//! resolves drops that slot's opacity without a trace.
//!
//! This sweep mounts every widget of the `e2e_styleable_slots_reach_paint`
//! roster with a DISTINCT probe opacity in every state slot it supports
//! (`Cfg::OpacityProbe`), produces each state through the REAL runtime path —
//! pointer onto the centre, a held press, Tab from a parked pointer,
//! `.disabled(true)` at construction — reads the bits the runtime produced off
//! the arena, and requires the alpha the widget's pixels composite at — the
//! product of every node layer on its path from the root, so a compound
//! widget whose slots live on a wrapper (SplitButton) is read where they
//! apply — to be exactly the probe value of the LAST live, supported rung of
//! the ladder hover → focus → active → disabled (the resolver's order).
//!
//! A HANDLE-scoped widget (`StateScope::Handle`, RangeSlider — family 2's
//! per-handle contract) is read where its transient rungs apply instead: the
//! node stays at rest and its paint pushes exactly ONE inline layer, the
//! participating thumb's, at that rung. Its disabled rung is the node's.
//!
//! # Discriminator controls
//!
//! * `control_a_widget_without_the_hook_is_reported` — the same check over a
//!   wrapper that paints the widget but does not forward `state_opacity`
//!   reports it, while the widget itself passes.
//! * `control_an_undeclared_slot_never_shows_a_probe_value` — with no slot
//!   declared (`Cfg::Plain`) a hovered node's layer is never a probe value, so
//!   a match can only come from the declared slot.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_style::{Style, StyleTarget, Styleable, Theme};
use openapp_widget::{pseudo, PaintCtx, Renderable, Widget, WidgetApp, WidgetArena};

use super::e2e_styleable_slots_reach_paint::{
    center, locate_hit, mount, probe_opacity, roster, Case, Cfg, StateScope, OUTSIDE, STATES,
};
use crate::common::on_main;

/// The pseudo bits that make each state slot's rung live.
fn state_bits(target: StyleTarget) -> openapp_widget::PseudoBits {
    match target {
        StyleTarget::Hover => pseudo::HOVER,
        // Family 3 (ruling A): a composite whose focus holder is an internal
        // part (NumberField's embedded field, a picker's open popup) resolves
        // its focus rung on focus INSIDE it — the runtime's FOCUS_WITHIN.
        StyleTarget::Focus => pseudo::FOCUS | pseudo::FOCUS_WITHIN,
        StyleTarget::Active => pseudo::ACTIVE | pseudo::PRESSED | pseudo::ACTIVE_WITHIN,
        _ => pseudo::DISABLED,
    }
}

/// The layer a node declaring the probe in every supported slot must be
/// composited at for `bits`: the probe of the LAST live supported rung, else
/// `1.0`. (A disabled node's pointer / focus bits are not its look — the
/// disabled rung is last and wins.)
fn expected_layer(supports: &dyn Fn(StyleTarget) -> bool, bits: openapp_widget::PseudoBits) -> f32 {
    STATES
        .into_iter()
        .filter(|t| bits & state_bits(*t) != 0 && supports(*t))
        .last()
        .map_or(1.0, probe_opacity)
}

/// `None` when `got` — the alpha the widget composites at for `bits` — is the
/// expected one, else the offender line.
fn check(
    name: &str,
    what: &str,
    got: f32,
    supports: &dyn Fn(StyleTarget) -> bool,
    bits: openapp_widget::PseudoBits,
) -> Option<String> {
    let want = expected_layer(supports, bits);
    ((got - want).abs() > 1e-6).then(|| {
        format!(
            "{name}: after {what} (bits {bits:#010b}) the widget composites at {got}, \
             not at the declared rung's {want} — its `Widget::state_opacity` does not \
             answer the slot it resolves"
        )
    })
}

/// The path from `from` down to `id` through `Widget::children`.
fn path_to(arena: &WidgetArena, from: WidgetId, id: WidgetId) -> Option<Vec<WidgetId>> {
    if from == id {
        return Some(vec![id]);
    }
    let mut kids = Vec::new();
    arena.get(from)?.children(&mut kids);
    kids.into_iter().find_map(|kid| {
        path_to(arena, kid, id).map(|mut path| {
            path.insert(0, from);
            path
        })
    })
}

/// The alpha node `id`'s pixels composite at: every node layer on its path
/// from the root (`paint_subtree` nests them), each
/// [`openapp_widget::node_layer_opacity`] for that node's own bits.
fn composite_alpha(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> f32 {
    let rt = crate::common::main_runtime(h);
    let arena = rt.arena();
    let root = rt.root().expect("a mounted window has a root");
    let bounds = rt.bounds_for_test_support();
    let path = bounds
        .overlay_z_topmost_first()
        .chain(std::iter::once(root))
        .find_map(|root| path_to(&arena, root, id))
        .expect("the located node is reachable from a published paint root");
    path.into_iter()
        .map(|node| {
            let widget = arena.get(node).expect("a path node is in the arena");
            openapp_widget::node_layer_opacity(
                widget,
                &Theme::light(),
                arena.pseudo_state_bits(node),
            )
        })
        .product()
}

/// Drive `target`'s state on a fresh mount; the node's bits and the check.
fn drive(case: &Case, target: StyleTarget) -> Option<String> {
    let name = case.name;
    let cfg = if target == StyleTarget::Disabled {
        Cfg::OpacityProbeDisabled
    } else {
        Cfg::OpacityProbe
    };
    let mut h = mount(case.build, cfg);
    let (r, id) = locate_hit(&h, case);
    let Some(id) = id else {
        return Some(format!("{name}: the probe node carries no arena id"));
    };
    {
        let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(OUTSIDE).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let what = match target {
        StyleTarget::Hover => {
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(center(r)).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            "the pointer was moved onto its centre"
        }
        StyleTarget::Active => {
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(center(r)).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            {
                let __w606_h = &mut h;
                let __w606_pos = center(r);
                let __w606_button = openapp_platform::MouseButton::Left;
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: __w606_pos,
                        button: __w606_button,
                        modifiers: openapp_platform::Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_h.tick();
                    }
                };
            };
            "the primary button was held down on its centre"
        }
        StyleTarget::Focus => {
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            "Tab from a fresh mount with the pointer parked outside"
        }
        _ => "it was built with `.disabled(true)`",
    };
    read_and_check(&mut h, case, id, target, what)
}

fn read_and_check(
    h: &mut HeadlessHarness<WidgetApp>,
    case: &Case,
    id: WidgetId,
    target: StyleTarget,
    what: &str,
) -> Option<String> {
    // A node whose content owns the leaf `:hover` bit reads the runtime's
    // HOVER_WITHIN (SelectableRow, family 4 C2b; card w5-56: one channel), so
    // it counts as the Hover state here.
    let own = crate::common::main_runtime(h).arena().pseudo_state_bits(id);
    let hovered_within = target == StyleTarget::Hover && own & pseudo::HOVER_WITHIN != 0;
    let bits = own | if hovered_within { pseudo::HOVER } else { 0 };
    if bits & state_bits(target) == 0 {
        return Some(format!(
            "{}: {what}, yet the runtime produced no {target:?} bit ({bits:#010b}) — \
             the state could not be read",
            case.name
        ));
    }
    if case.state_scope == StateScope::Handle && target != StyleTarget::Disabled {
        return check_handle(h, case, id, what, bits);
    }
    check(
        case.name,
        what,
        composite_alpha(h, id),
        &case.supports,
        bits,
    )
}

/// A handle-scoped widget (`StateScope::Handle`): the node stays at rest and
/// its paint carries exactly ONE inline layer — the participating handle's —
/// at the declared rung. Each driven state has exactly one participant: the
/// pointer hovers the nearest thumb, a press grabs (hovers, activates and
/// focuses) the nearest thumb, Tab focuses the keyboard thumb.
fn check_handle(
    h: &mut HeadlessHarness<WidgetApp>,
    case: &Case,
    id: WidgetId,
    what: &str,
    bits: openapp_widget::PseudoBits,
) -> Option<String> {
    let name = case.name;
    let node = composite_alpha(h, id);
    if (node - 1.0).abs() > 1e-6 {
        return Some(format!(
            "{name}: after {what} (bits {bits:#010b}) the NODE composites at {node} — a \
             handle-scoped rung must stay on the participating handle, not dim the \
             whole control"
        ));
    }
    // The runtime's mounted paint of the window (the node composites at 1.0,
    // checked above, so the only layer is the participating handle's).
    let mut painter = openapp_paint::test_support::mock::MockPainter::default();
    {
        let window = h.window_id();
        let runtime = h
            .app_mut()
            .runtime_mut(window)
            .expect("the primary runtime");
        runtime.mark_root_paint_dirty_window_scoped();
        runtime.paint(&mut painter);
    }
    let layers: Vec<f32> = painter
        .calls
        .iter()
        .filter_map(|c| match c {
            openapp_paint::test_support::mock::PaintCall::PushLayer { opacity } => Some(*opacity),
            _ => None,
        })
        .collect();
    let want = expected_layer(&case.supports, bits);
    (layers.len() != 1 || (layers[0] - want).abs() > 1e-6).then(|| {
        format!(
            "{name}: after {what} (bits {bits:#010b}) its paint pushed layers {layers:?}, \
             not exactly the participating handle's one layer at the declared rung's {want}"
        )
    })
}

#[test]
fn every_declared_state_opacity_is_the_nodes_layer_under_real_input() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for case in roster() {
            for target in STATES {
                if !(case.supports)(target)
                    || (target == StyleTarget::Disabled && case.no_disabled_builder)
                {
                    continue;
                }
                out.extend(drive(&case, target));
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} state slot(s) whose declared opacity does not reach the runtime's layer:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// A widget that paints and measures like its inner one but answers no
/// `state_opacity` (the trait default) — what a Styleable widget without the
/// hook looks like to the runtime.
struct Hookless(Box<dyn Widget>);

impl Renderable for Hookless {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paint(ctx, bounds);
    }
}

impl Widget for Hookless {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.0.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.0.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.0.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
        self.0.style_properties()
    }
}

#[test]
fn control_a_widget_without_the_hook_is_reported() {
    on_main(|| {
        let probe = || {
            openapp_widgets::button("OK")
                .hover_style(Style::default().with_opacity(probe_opacity(StyleTarget::Hover)))
        };
        let supports = |t: StyleTarget| openapp_widgets::button("OK").supports(t);
        let real = openapp_widget::build_arena::detached_build(probe);
        let layer =
            |w: &dyn Widget| openapp_widget::node_layer_opacity(w, &Theme::light(), pseudo::HOVER);
        assert_eq!(
            check(
                "Button",
                "a stamped hover",
                layer(&real),
                &supports,
                pseudo::HOVER
            ),
            None,
            "control: the hooked widget passes"
        );
        let hookless = openapp_widget::build_arena::detached_build(|| Hookless(Box::new(probe())));
        assert!(
            check(
                "Hookless",
                "a stamped hover",
                layer(&hookless),
                &supports,
                pseudo::HOVER
            )
            .is_some(),
            "control: the check must report a widget whose hook is missing"
        );
    });
}

#[test]
fn control_an_undeclared_slot_never_shows_a_probe_value() {
    let seen: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for case in roster() {
            if !(case.supports)(StyleTarget::Hover) {
                continue;
            }
            let mut h = mount(case.build, Cfg::Plain);
            let (r, id) = locate_hit(&h, &case);
            let Some(id) = id else { continue };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(OUTSIDE).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(center(r)).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            let layer = composite_alpha(&h, id);
            if STATES
                .into_iter()
                .any(|t| (layer - probe_opacity(t)).abs() < 1e-6)
            {
                out.push(format!("{}: {layer}", case.name));
            }
        }
        out
    });
    assert!(
        seen.is_empty(),
        "control: an undeclared slot showed a probe value, so a match would not prove \
         the slot: {seen:?}"
    );
}
