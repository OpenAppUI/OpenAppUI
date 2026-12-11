//! Phase 6.2-AppShellFoundations — coverage of `Form`'s thin structural-
//! container surface (the pass-through stubs the shared-label-column and
//! finitize suites do not reach): `Default`, the `form()` free fn,
//! `Renderable::layout` (the __test-support fallback), `Renderable::paint`
//! (no-op), `Widget::handle` (Ignored) / `is_focusable`, `type_name`,
//! `children`, and `taffy_style_contribution` (FillContainer).
//!
//! ADDITIVE — no production edit. Every assertion reads a GENUINE observable
//! (a resolved `Size`, an `EventResult`, the `children()` id vector, the
//! contribution variant) via the established bare-ctx idioms
//! (`behav_p62_group_box_coverage.rs`). All Runtime/Signal bodies run under
//! `common::on_main`.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget, WidgetArena};
use openapp_widgets::{form, Form};

use crate::common::{on_main, paint_into_mock, test_box};

#[test]
fn default_and_free_fn_build_an_empty_form() {
    on_main(|| {
        // `Default::default()` delegates to `Form::new()`; the `form()` free fn
        // likewise. An un-registered Form has no inner Grid child yet.
        let via_default = Form::default();
        let mut ids = Vec::new();
        via_default.children(&mut ids);
        assert!(
            ids.is_empty(),
            "an unregistered Form yields no children (grid_id is None), got {ids:?}"
        );

        let via_free_fn = form();
        let mut ids2 = Vec::new();
        via_free_fn.children(&mut ids2);
        assert!(ids2.is_empty(), "form() free fn builds the same empty Form");

        assert_eq!(via_default.type_name(), "Form");
    });
}

#[test]
fn paint_draws_no_chrome_of_its_own() {
    let calls = on_main(|| {
        // Form draws nothing itself (the inner Grid + leaves paint via
        // paint_subtree). A direct paint must emit ZERO ops.
        let f = form().row("Name", test_box(60.0, 20.0));
        let painter = paint_into_mock(
            &f,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 200.0,
                    height: 100.0,
                },
            },
        );
        painter.calls.len()
    });
    assert_eq!(calls, 0, "Form::paint must be a no-op (drew {calls} ops)");
}

#[test]
fn handle_ignores_events_and_is_not_focusable() {
    let (result, focus, focusable) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let f = form().row("Name", test_box(60.0, 20.0));
            let mut interception = InterceptionStack::default();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let event = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build();
            let r = f.handle(&mut ctx, &event);
            (r, focus_request.focus_request, f.is_focusable())
        })
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "Form is structural — handle must Ignore (events route to fields)"
    );
    assert_eq!(focus, None, "Form must not request focus");
    assert!(!focusable, "Form is never a focus target");
}

#[test]
fn taffy_contribution_is_a_fill_container() {
    on_main(|| {
        let f = form().row("Name", test_box(60.0, 20.0));
        let contrib = f.taffy_style_contribution();
        assert!(
            matches!(
                contrib,
                Some(openapp_widget::TaffyStyleContribution::FillContainer { .. })
            ),
            "Form contributes a FillContainer so the inner Grid Fr(1) field column \
             has width to expand into; got {contrib:?}"
        );
    });
}

#[test]
fn children_yields_the_inner_grid_after_registration() {
    on_main(|| {
        // After register_children drains the rows into the inner Grid, the
        // single child is that Grid (the `if let Some(grid_id)` true branch).
        let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
        let f = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
            form().row("Name", test_box(60.0, 20.0))
        });
        // p7-3-06a: keep the session live around the INSERT too — Form's
        // realize hook builds its inner Grid IN-FUNNEL (the §10.2 caveat-3
        // bridge needs a present cx; the funnel's own borrow forces the
        // pending path). Assertions unchanged.
        let ids = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
            let mut arena = arena_rc.borrow_mut();
            let (id, _h) = arena.insert_dyn(Box::new(f));
            let mut ids = Vec::new();
            arena.get(id).expect("form registered").children(&mut ids);
            ids
        });
        assert_eq!(
            ids.len(),
            1,
            "a registered Form yields exactly its inner Grid as the single child, got {ids:?}"
        );
    });
}
