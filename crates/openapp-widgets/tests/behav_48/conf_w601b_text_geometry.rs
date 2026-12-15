#[test]
fn text_has_no_stored_origin_and_publishes_the_paragraph_with_geometry() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/text.rs"),
    )
    .unwrap();
    let syntax = syn::parse_file(&source).unwrap();
    for item in syntax.items {
        if let syn::Item::Struct(s) = item {
            if s.ident == "Text" {
                assert!(
                    !s.fields
                        .iter()
                        .any(|f| f.ident.as_ref().is_some_and(|id| id == "prepared_origin")),
                    "Text still stores an independently stamped origin"
                );
            }
        }
    }
    assert!(
        source.contains("GeometryMount::derived(&self.prepared_ink"),
        "actual Text mount must derive ink geometry"
    );
    assert!(
        source.contains("Arc::ptr_eq(&self.paragraph, &other.paragraph)"),
        "unchanged trim must not swallow a changed paragraph publication"
    );
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn actual_text_paint_follows_bound_translation_and_optical_style_without_prepare() {
    use openapp_geo::space::{Committed, Rect as SpaceRect};
    use openapp_geo::{LayoutDirection, Rect, Size};
    use openapp_paint::test_support::MockPainter;
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, GeometryCtx, Widget, WidgetArena};
    use std::rc::Rc;
    crate::common::on_main(|| {
        let label = openapp_widgets::text("Optical H").text_box_trim();
        let initial = SpaceRect::<Committed>::new(40.0, 60.0, 300.0, 80.0);
        let bounds = Signal::new(Some(initial));
        let direction = Signal::new(LayoutDirection::Ltr);
        let app = Rc::new(Theme::light());
        let base = ComputedStyle::from_theme(&app);
        let style = Signal::new(Some(base.clone()));
        let theme = Signal::new_shared_payload(Some(app.clone()));
        let bits = Signal::new(0);
        let paint_owner =
            openapp_widget::DetachedPaintFixture::new(GeometryBinding::detached_with_theme(
                bounds.read_only(),
                direction.read_only(),
                style.read_only(),
                theme.read_only(),
                bits.read_only(),
            ));
        let _binding = label.geometry().unwrap().bind(paint_owner.binding());
        let arena = WidgetArena::new();
        // Fixture id: explicit detached text paint fixture, no live arena routing.
        let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        let prep = {
            let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                openapp_geo::space::Window,
            > = Rect::new(0.0, 0.0, 800.0, 600.0);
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
        label.prepare_geometry(&prep, initial);
        SignalRuntime::settle_derived();
        let paint = |rect, computed: ComputedStyle| {
            let mut painter = MockPainter::new();
            let mut ctx =
                openapp_widgets_testkit::themed_paint_ctx(&mut painter, &app, 1.0, id, &arena);
            ctx.theme = computed;
            assert_eq!(
                bounds.peek(),
                Some(rect),
                "paint consumes the current fixture allocation"
            );
            paint_owner.paint(&mut ctx, &label);
            drop(ctx);
            painter
                .paragraph_calls()
                .next()
                .expect("actual paragraph draw")
        };
        let (first, first_size) = paint(initial, base.clone());
        assert!(
            first.y < initial.origin.y,
            "optical trim must be exercised by this fixture"
        );
        let moved = SpaceRect::<Committed>::new(110.0, 150.0, 300.0, 80.0);
        bounds.set(Some(moved));
        SignalRuntime::settle_derived();
        let (next, _) = paint(moved, base.clone());
        assert!(
            (next.x - first.x - 70.0).abs() < 0.001 && (next.y - first.y - 90.0).abs() < 0.001,
            "bound movement must update actual paint without preparing again"
        );
        let mut larger = base;
        larger.font_size *= 1.75;
        style.set(Some(larger.clone()));
        SignalRuntime::settle_derived();
        let (large, large_size) = paint(moved, larger);
        assert!(
            large_size.height > first_size.height,
            "same cache must reshape for the live style"
        );
        assert!(
            large.y < next.y,
            "larger optical trim must be read from the new cached paragraph"
        );
        let _: Size = large_size;
    });
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn text_geometry_reuses_one_cache_and_publishes_changed_ink_at_equal_origin() {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_signals::{guarded_effect, Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    use std::{cell::Cell, rc::Rc};
    crate::common::on_main(|| {
        let content = Signal::new(String::from("One"));
        let label = openapp_widgets::text(content.clone()); // no trim: origin remains equal on reshape
        let bounds = Signal::new(Some(Rect::<Committed>::new(40.0, 60.0, 300.0, 80.0)));
        let app = Rc::new(Theme::light());
        let base = ComputedStyle::from_theme(&app);
        let style = Signal::new(Some(base));
        let theme = Signal::new_shared_payload(Some(app));
        let direction = Signal::new(LayoutDirection::Ltr);
        let bits = Signal::new(0);
        let _binding = label
            .geometry()
            .unwrap()
            .bind(GeometryBinding::detached_with_theme(
                bounds.read_only(),
                direction.read_only(),
                style.read_only(),
                theme.read_only(),
                bits.read_only(),
            ));
        SignalRuntime::settle_derived();
        let label = Rc::new(label);
        let reader = label.clone();
        let calls = Rc::new(Cell::new(0));
        let read_calls = calls.clone();
        let _observer = guarded_effect(move || {
            let _ = reader.prepared_ink_origin_for_test();
            read_calls.set(read_calls.get() + 1);
        });
        let geometry = label.geometry_evaluations_for_test();
        let builds = label.paragraph_builds_for_test();
        for _ in 0..64 {
            let _ = label.prepared_ink_origin_for_test();
        }
        SignalRuntime::settle_derived();
        assert_eq!(label.geometry_evaluations_for_test(), geometry);
        assert_eq!(label.paragraph_builds_for_test(), builds);
        let calls_before_move = calls.get();
        bounds.set(Some(Rect::new(90.0, 110.0, 300.0, 80.0)));
        SignalRuntime::flush();
        assert_eq!(
            calls.get(),
            calls_before_move + 1,
            "committed origin readers track bound translation even when local geometry is equal"
        );
        assert_eq!(label.geometry_evaluations_for_test(), geometry + 1);
        assert_eq!(
            label.paragraph_builds_for_test(),
            builds,
            "translation must reuse the identical paragraph cache entry"
        );
        let origin = label.prepared_ink_origin_for_test();
        let calls_before = calls.get();
        content.set(String::from("Two different words"));
        SignalRuntime::flush();
        assert_eq!(label.prepared_ink_origin_for_test(), origin);
        assert_eq!(
            label.paragraph_builds_for_test(),
            builds + 1,
            "one content change builds exactly one paragraph"
        );
        assert_eq!(
            calls.get(),
            calls_before + 1,
            "equal origin must still publish the new paragraph to paint readers"
        );
        let before_width = label.paragraph_builds_for_test();
        bounds.set(Some(Rect::new(90.0, 110.0, 180.0, 80.0)));
        SignalRuntime::flush();
        assert_eq!(
            label.paragraph_builds_for_test(),
            before_width + 1,
            "one width change reshapes once through the same cache"
        );
        let geometry = label.geometry_evaluations_for_test();
        let builds = label.paragraph_builds_for_test();
        SignalRuntime::settle_derived();
        assert_eq!(label.geometry_evaluations_for_test(), geometry);
        assert_eq!(label.paragraph_builds_for_test(), builds);
    });
}
