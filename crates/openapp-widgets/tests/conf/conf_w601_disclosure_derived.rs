//! Disclosure owns one derived current header; animation and natural-height state remain.
#[test]
fn disclosure_has_no_mutable_header_geometry_or_style_bridge() {
    use syn::visit::{self, Visit};
    struct Fields(Vec<String>);
    impl<'a> Visit<'a> for Fields {
        fn visit_field(&mut self, f: &'a syn::Field) {
            if let Some(id) = &f.ident {
                if id == "header_bounds" || id == "header_metrics" {
                    self.0.push(id.to_string());
                }
            }
            visit::visit_field(self, f);
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/disclosure_group.rs");
    let text = std::fs::read_to_string(path).unwrap();
    let mut fields = Fields(Vec::new());
    fields.visit_file(&syn::parse_file(&text).unwrap());
    assert!(
        fields.0.is_empty(),
        "second current header geometry survives: {:?}",
        fields.0
    );
    let mut negative = Fields(Vec::new());
    negative.visit_file(
        &syn::parse_file(
            "struct Old { header_metrics: Cell<M>, header_bounds: Cell<Option<Rect>> }",
        )
        .unwrap(),
    );
    assert_eq!(negative.0.len(), 2);
    let mut control = Fields(Vec::new());
    control.visit_file(
        &syn::parse_file(
            "struct State { animated_height: Cell<f32>, measured_body_height: Cell<f32> }",
        )
        .unwrap(),
    );
    assert!(
        control.0.is_empty(),
        "animation and natural measurement state are not geometry snapshots"
    );
}

#[cfg(all(feature = "__test-support", feature = "skia"))]
mod actual {
    use openapp_geo::{
        space::{Committed, Point, Rect},
        LayoutDirection,
    };
    use openapp_paint::test_support::MockPainter;
    use openapp_signals::{Signal, SignalRuntime, SignalScope};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{
        DispatchEffects, EventCtx, GeometryBinding, GeometryCtx, InterceptionStack, Renderable,
        Widget, WidgetArena,
    };
    use std::rc::Rc;
    #[test]
    fn changed_font_updates_actual_header_hit_and_paint_without_prepare() {
        crate::common::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                openapp_widget::build_arena::detached_build(|| {
                    let expanded = Signal::new(false);
                    let group = openapp_widgets::DisclosureGroup::new("Header", expanded.clone())
                        .animate(false)
                        .body(openapp_widgets::container());
                    let rect = Rect::<Committed>::new(40.0, 60.0, 320.0, 200.0);
                    let bounds = Signal::new(Some(rect));
                    let direction = Signal::new(LayoutDirection::Ltr);
                    let app = Rc::new(Theme::light());
                    let base = ComputedStyle::from_theme(&app);
                    let style = Signal::new(Some(base.clone()));
                    let theme = Signal::new_shared_payload(Some(app.clone()));
                    let bits = Signal::new(0);
                    let _binding =
                        group
                            .geometry()
                            .unwrap()
                            .bind(GeometryBinding::detached_with_theme(
                                bounds.read_only(),
                                direction.read_only(),
                                style.read_only(),
                                theme.read_only(),
                                bits.read_only(),
                            ));
                    let arena = WidgetArena::new();
                    // Fixture id: explicit detached geometry/paint fixture, no live arena dispatch.
                    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
                    let prep = {
                        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                            openapp_geo::space::Window,
                        > = openapp_geo::Rect::new(0.0, 0.0, 800.0, 600.0);
                        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &base;
                        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app;
                        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
                        let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = id;
                        let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
                        let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
                            LayoutDirection::Ltr;
                        GeometryCtx::new_detached(
                            __geometry_ctx_migration_0_theme,
                            __geometry_ctx_migration_0_app_theme,
                            __geometry_ctx_migration_0_arena,
                            __geometry_ctx_migration_0_widget_id,
                            __geometry_ctx_migration_0_viewport,
                            __geometry_ctx_migration_0_scale_factor,
                            __geometry_ctx_migration_0_direction,
                        )
                    };
                    group.prepare_geometry(&prep, rect);
                    SignalRuntime::settle_derived();
                    let mapping = group.mapping();
                    assert!(
                        mapping.resolve(LayoutDirection::Ltr, rect).clip.is_none(),
                        "the group cannot clip header siblings"
                    );
                    let openapp_widget::Dimension::Px(first_height) =
                        group.layout_style_resolved(&base).min_height.unwrap()
                    else {
                        panic!("header floor")
                    };
                    let first_bottom = rect.origin.y + first_height;
                    let paint = |style: ComputedStyle| {
                        let mut painter = MockPainter::new();
                        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                            &mut painter,
                            &app,
                            1.0,
                            id,
                            &arena,
                        );
                        ctx.theme = style;
                        group.paint(&mut ctx, rect);
                        drop(ctx);
                        painter.paragraph_calls().collect::<Vec<_>>()
                    };
                    let first = paint(base.clone());
                    assert_eq!(first.len(), 1, "real default header paragraph");
                    let mut larger = base;
                    larger.font_size = 48.0;
                    larger.spacing.md *= 1.5;
                    style.set(Some(larger.clone()));
                    SignalRuntime::settle_derived();
                    // No prepare or paint occurs between publication and these actual consumers.
                    assert!(mapping.resolve(LayoutDirection::Ltr, rect).clip.is_none());
                    let openapp_widget::Dimension::Px(current_height) =
                        group.layout_style_resolved(&larger).min_height.unwrap()
                    else {
                        panic!("current header floor")
                    };
                    let current_bottom = rect.origin.y + current_height;
                    assert!(
                        current_bottom > first_bottom,
                        "the header floor uses current metrics before paint"
                    );
                    let mut interception = InterceptionStack::default();
                    let mut effects = DispatchEffects::default();
                    let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
                    let event = openapp_platform::input_recipe::MouseUp {
                        pos: Point::new(
                            rect.origin.x + 20.0,
                            (first_bottom + current_bottom) * 0.5,
                        ),
                        button: openapp_platform::MouseButton::Left,
                        modifiers: openapp_platform::Modifiers::default(),
                    }
                    .build();
                    assert_eq!(
                        group.handle(&mut ctx, &event),
                        openapp_platform::EventResult::Handled,
                        "newly enlarged header must receive this release without reprepare"
                    );
                    assert!(expanded.peek(), "actual toggle must fire");
                    let after = paint(larger);
                    assert_eq!(after.len(), 1);
                    assert!(
                        after[0].1.height > first[0].1.height,
                        "actual paragraph uses current typography"
                    );
                })
            });
        });
    }
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn first_runtime_solve_uses_scoped_header_type_before_any_prepare() {
    use openapp_geo::Size;
    use openapp_signals::Signal;
    use openapp_style::ThemeSpec;
    use openapp_widget::{Runtime, Styled, Widget};
    crate::common::on_main(|| {
        for scroll in [false, true] {
            let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
            let mut ramp = ThemeSpec::light().resolve().type_scale.clone();
            ramp.body = 48.0;
            let root = rt.scope_run(|| {
                let group =
                    openapp_widgets::DisclosureGroup::new("Scoped header", Signal::new(false))
                        .animate(false)
                        .font_size(openapp_style::TypeStep::Body)
                        .body(openapp_widgets::container());
                let body =
                    openapp_widgets::with_theme(ThemeSpec::light().with_type_scale(ramp), group);
                if scroll {
                    Box::new(openapp_widgets::scroll_area(body)) as Box<dyn Widget>
                } else {
                    Box::new(body) as Box<dyn Widget>
                }
            });
            let (root, _) = rt.insert_dyn_scoped(root);
            rt.set_root(root);
            // One first tick, with no caller preparation or pre-layout mutation.
            rt.tick(
                &[],
                Size {
                    width: 400.0,
                    height: 300.0,
                },
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            let mut todo = vec![root];
            let arena = rt.arena();
            let mut found = false;
            while let Some(id) = todo.pop() {
                let widget = arena.get(id).unwrap();
                if widget.type_name() == "DisclosureGroup" {
                    let b = rt
                        .bounds_for_test_support()
                        .get(id)
                        .expect("first-frame disclosure bounds");
                    assert!(b.size.height>50.0,"48px scoped type cannot use the stock 32px header bridge: scroll={scroll}, bounds={b:?}");
                    found = true;
                }
                widget.children(&mut todo);
            }
            assert!(found, "actual disclosure must mount in both root kinds");
        }
    });
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn disclosure_header_paint_queries_share_one_derive_and_idle_does_none() {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Renderable, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let group = openapp_widgets::DisclosureGroup::new("Header", Signal::new(false))
                .body(openapp_widgets::container());
            let rect = Rect::<Committed>::new(40.0, 60.0, 320.0, 200.0);
            let bounds = Signal::new(Some(rect));
            let direction = Signal::new(LayoutDirection::Ltr);
            let app = std::rc::Rc::new(Theme::light());
            let base = ComputedStyle::from_theme(&app);
            let style = Signal::new(Some(base.clone()));
            let _binding = group
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            let arena = openapp_widget::WidgetArena::new();
            // Fixture id: explicit detached paint fixture, no live arena dispatch.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let query = || {
                let mut painter = openapp_paint::test_support::MockPainter::new();
                let mut ctx =
                    openapp_widgets_testkit::themed_paint_ctx(&mut painter, &app, 1.0, id, &arena);
                ctx.theme = style.peek().unwrap();
                group.paint(&mut ctx, rect);
                drop(ctx);
                painter.paragraph_calls().collect::<Vec<_>>()
            };
            SignalRuntime::settle_derived();
            let original = query();
            assert_eq!(original.len(), 1);
            assert!(group
                .mapping()
                .resolve(LayoutDirection::Ltr, rect)
                .clip
                .is_none());
            let before = group.geometry_evaluations_for_test();
            for _ in 0..64 {
                assert_eq!(query(), original);
            }
            assert_eq!(group.geometry_evaluations_for_test(), before);
            let mut larger = base;
            larger.font_size = 48.0;
            style.set(Some(larger));
            SignalRuntime::settle_derived();
            assert!(query()[0].1.height > original[0].1.height);
            assert_eq!(group.geometry_evaluations_for_test(), before + 1);
            let before = group.geometry_evaluations_for_test();
            for _ in 0..64 {
                let _ = query();
            }
            SignalRuntime::settle_derived();
            assert_eq!(group.geometry_evaluations_for_test(), before);
        })
    });
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn disclosure_header_floor_holds_under_a_declared_height_and_a_declared_minimum_wins() {
    use openapp_signals::Signal;
    use openapp_style::{ComputedStyle, Dimension, Theme, TypeStep};
    use openapp_widget::{Sizable, Styled, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let mut cascade = ComputedStyle::from_theme(&Theme::light());
            cascade.type_scale.body = 48.0;
            let make = || {
                openapp_widgets::DisclosureGroup::new("Scoped header", Signal::new(false))
                    .font_size(TypeStep::Body)
            };
            let natural = make().layout_style_resolved(&cascade);
            let Some(Dimension::Px(header)) = natural.min_height else {
                panic!("header chrome needs an intrinsic pixel floor")
            };
            assert!(
                header > 50.0,
                "the floor must resolve the 48px Body token before first prepare"
            );
            let explicit = make().height(20.0).layout_style_resolved(&cascade);
            assert_eq!(explicit.height, Some(Dimension::Px(20.0)));
            // w3-34b (ruled; the coordinator at the wave-4 reconcile): the header is a
            // FLOOR and a preference — a declared height below it gets the floor.
            assert_eq!(
                explicit.min_height,
                Some(Dimension::Px(header)),
                "a declared height below the header gets the floor"
            );
            let low = make().min_height(12.0).layout_style_resolved(&cascade);
            // w3-34b: a declared minimum wins (the floor fills only an absent one).
            assert_eq!(
                low.min_height,
                Some(Dimension::Px(12.0)),
                "a declared minimum wins"
            );
            let high = make().min_height(200.0).layout_style_resolved(&cascade);
            assert_eq!(
                high.min_height,
                Some(Dimension::Px(200.0)),
                "never lower a caller pixel minimum"
            );
            let relative = make()
                .min_height(Dimension::Percent(0.5))
                .layout_style_resolved(&cascade);
            assert_eq!(relative.min_height, Some(Dimension::Percent(0.5)));
        })
    });
}
