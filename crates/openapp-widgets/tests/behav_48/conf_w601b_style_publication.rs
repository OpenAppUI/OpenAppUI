//! Canonical style publication follows the public application's reactive wake.
#[test]
#[cfg(feature = "__test-support")]
fn widget_app_theme_flip_publishes_live_geometry_style_at_fixed_bounds() {
    use openapp_geo::Size;
    use std::{cell::Cell, rc::Rc};

    use openapp_signals::Signal;
    use openapp_style::Theme;
    use openapp_widget::{
        GeometryBounds, GeometryCtx, GeometryMount, PaintCtx, Renderable, StyleProps, Widget,
        WidgetApp,
    };
    struct Probe {
        bounds: GeometryBounds,
        prepared_font: Rc<Cell<f32>>,
        prepares: Rc<Cell<u64>>,
    }
    impl Renderable for Probe {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Probe {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&StyleProps> {
            None
        }
        fn geometry(&self) -> Option<GeometryMount> {
            Some(GeometryMount::bounds(&self.bounds))
        }
        fn prepare_geometry(
            &self,
            ctx: &GeometryCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            self.prepared_font.set(ctx.theme.font_size);
            self.prepares.set(self.prepares.get() + 1);
        }
    }
    crate::common::on_main(|| {
        let theme = Signal::new(Theme::light());
        let bounds = GeometryBounds::default();
        let prepared_font = Rc::new(Cell::new(0.0));
        let prepares = Rc::new(Cell::new(0));
        let (handle, font, work) = (bounds.clone(), prepared_font.clone(), prepares.clone());
        let app = WidgetApp::new(move || {
            WidgetApp::root(Probe {
                bounds: handle.clone(),
                prepared_font: font.clone(),
                prepares: work.clone(),
            })
        })
        .theme(theme.clone());
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 80.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let initial_bounds = bounds.get().expect("mounted fixed root");
        let initial_font = bounds.style().expect("published initial cascade").font_size;
        assert_eq!(initial_font, prepared_font.get());
        let initial_app_theme = bounds
            .app_theme()
            .expect("same canonical application theme publication");
        let initial_work = prepares.get();
        let mut changed = theme.peek();
        changed.type_scale.body += 7.0;
        theme.set(changed);
        // Only ordinary public frame progression: no private force_prepare or
        // direct prepare/paint/layout calls manufacture the publication.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let published = bounds.style().expect("published changed cascade");
        assert_eq!(bounds.get(), Some(initial_bounds));
        assert_ne!(published.font_size, initial_font);
        assert_eq!(published.font_size, prepared_font.get());
        assert!(
            !Rc::ptr_eq(&bounds.app_theme().unwrap(), &initial_app_theme),
            "application theme travels in the same changed publication"
        );
        assert!(
            prepares.get() > initial_work,
            "reactive theme API must wake the actual preparation path"
        );
        let stable = prepares.get();
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            prepares.get(),
            stable,
            "unchanged frames perform no preparation"
        );
        drop(harness);
        assert!(
            bounds.style().is_none(),
            "real app teardown retires the same style reader"
        );
    });
}
