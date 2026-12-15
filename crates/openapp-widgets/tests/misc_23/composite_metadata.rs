use super::composite_child_readiness::{Counts, Probe};
use openapp_signals::Signal;
use openapp_widget::build_arena::with_build_arena_scope;
use openapp_widget::{TaffyStyleContribution, Widget, WidgetArena};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn grid_removal_keeps_surviving_spans_attached_to_their_child() {
    on_main(|| {
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena, || {
            let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
            let mut grid = openapp_widgets::grid()
                .child_at_span(0, 0, 2, 1, Probe(counts[0].clone()))
                .child_at_span(2, 1, 1, 3, Probe(counts[1].clone()))
                .child_at_span(3, 4, 4, 2, Probe(counts[2].clone()));
            grid.forget_child(counts[1].id.read_only().peek().unwrap());
            let Some(TaffyStyleContribution::GridContainer { placements, .. }) =
                grid.taffy_style_contribution()
            else {
                panic!("grid contribution")
            };
            assert_eq!(placements.len(), 2);
            assert_eq!(placements[1].id, counts[2].id.read_only().peek().unwrap());
            assert_eq!(
                (
                    placements[1].column,
                    placements[1].row,
                    placements[1].col_span,
                    placements[1].row_span
                ),
                (3, 4, 4, 2)
            );
        });
    });
}

#[test]
fn splitter_removal_updates_the_callers_weight_signal() {
    on_main(|| {
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena, || {
            let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
            let weights = Signal::new(vec![1., 2., 3.]);
            let mut splitter =
                openapp_widgets::splitter(counts.iter().cloned().map(Probe).collect())
                    .sizes(weights.clone());
            splitter.forget_child(counts[1].id.read_only().peek().unwrap());
            assert_eq!(weights.peek(), vec![1., 3.]);
            splitter.forget_child(counts[1].id.read_only().peek().unwrap());
            assert_eq!(weights.peek(), vec![1., 3.], "forget is idempotent");
        });
    });
}

#[test]
fn tab_removal_preserves_selection_to_body_mapping() {
    on_main(|| {
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena, || {
            let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
            let selected = Signal::new(2usize);
            let mut tabs = openapp_widgets::tab_panel(selected.clone());
            for (i, count) in counts.iter().enumerate() {
                tabs = tabs.tab(i, format!("{i}"), Probe(count.clone()));
            }
            tabs.forget_child(counts[1].id.read_only().peek().unwrap());
            let mut children = vec![];
            tabs.children(&mut children);
            // w3-32 — every surviving body is reported (an unreported body is
            // never torn down); the selection still maps to ITS body, which is
            // the one the placement shows.
            assert_eq!(
                children,
                vec![
                    counts[0].id.read_only().peek().unwrap(),
                    counts[2].id.read_only().peek().unwrap()
                ]
            );
            assert_eq!(selected.peek(), 2);
            let placement = openapp_widget::Widget::structural_placement(
                &tabs,
                openapp_geo::LayoutDirection::Ltr,
                &openapp_style::ComputedStyle::root_default(),
                openapp_geo::Size {
                    width: 200.0,
                    height: 100.0,
                },
                &[],
            )
            .expect("the surviving bodies are placed");
            let shown: Vec<_> = placement
                .children
                .iter()
                .filter(|c| !c.hidden)
                .map(|c| c.id)
                .collect();
            assert_eq!(shown, vec![counts[2].id.read_only().peek().unwrap()]);
        });
    });
}

#[test]
fn wizard_removal_preserves_the_surviving_pages_validator() {
    on_main(|| {
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena, || {
            let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
            let step = Signal::new(0usize);
            let valid = Signal::new(false);
            let mut wizard = openapp_widgets::wizard(step.clone())
                .page(openapp_widgets::WizardPage::new(
                    "removed",
                    Probe(counts[0].clone()),
                ))
                .page(
                    openapp_widgets::WizardPage::new("blocked", Probe(counts[1].clone()))
                        .valid(valid.clone()),
                )
                .page(openapp_widgets::WizardPage::new(
                    "last",
                    Probe(counts[2].clone()),
                ));
            wizard.register_children(&mut arena.borrow_mut());
            wizard.forget_child(counts[0].id.read_only().peek().unwrap());
            wizard.__try_advance_for_test();
            assert_eq!(step.peek(), 0, "surviving first page is still invalid");
            valid.set(true);
            wizard.__try_advance_for_test();
            assert_eq!(step.peek(), 1);
            wizard.forget_child(counts[2].id.read_only().peek().unwrap());
            assert_eq!(step.peek(), 0, "removing current last page clamps step");
            wizard.__try_advance_for_test();
            assert_eq!(step.peek(), 0, "cannot advance beyond remaining pages");
        });
    });
}

#[test]
fn wizard_existing_footer_observes_removal_and_finishes_at_the_new_last_page() {
    on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let arena = Rc::new(RefCell::new(WidgetArena::new()));
            with_build_arena_scope(&arena, || {
                let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
                let step = Signal::new(0usize);
                let valid = Signal::new(false);
                let finished = Rc::new(std::cell::Cell::new(0usize));
                let mut wizard = openapp_widgets::wizard(step.clone())
                    .page(openapp_widgets::WizardPage::new(
                        "removed",
                        Probe(counts[0].clone()),
                    ))
                    .page(
                        openapp_widgets::WizardPage::new("remaining", Probe(counts[1].clone()))
                            .valid(valid.clone()),
                    )
                    .page(openapp_widgets::WizardPage::new(
                        "removed last",
                        Probe(counts[2].clone()),
                    ));
                let spy = finished.clone();
                let _subscription = wizard.finished().subscribe(move |_| spy.set(spy.get() + 1));
                wizard.register_children(&mut arena.borrow_mut());
                let mut ids = vec![];
                wizard.children(&mut ids);
                let primary = *ids.last().unwrap();
                wizard.forget_child(counts[0].id.read_only().peek().unwrap());
                wizard.forget_child(counts[2].id.read_only().peek().unwrap());
                let click = || {
                    let mut interception = openapp_widget::InterceptionStack::new();
                    let mut effects = openapp_widget::DispatchEffects::default();
                    let mut ctx =
                        openapp_widget::EventCtx::new(&scope, &mut interception, &mut effects);
                    arena.borrow().get(primary).unwrap().handle(
                        &mut ctx,
                        &openapp_platform::input_recipe::MouseUp {
                            pos: openapp_geo::space::Point::new(0., 0.),
                            button: openapp_platform::MouseButton::Left,
                            modifiers: openapp_platform::Modifiers::default(),
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                };
                openapp_signals::SignalRuntime::flush();
                click();
                assert_eq!(finished.get(), 0, "remaining page blocks completion");
                valid.set(true);
                openapp_signals::SignalRuntime::flush();
                click();
                assert_eq!(
                    finished.get(),
                    1,
                    "existing footer knows the new final page"
                );
                assert_eq!(step.peek(), 0);
            });
        });
    });
}
