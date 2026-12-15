#[path = "../style_support/glyph_capture.rs"]
mod banner_glyph_capture;
// TabPanel owns one live geometry derivation, shared by actual paint/hit/AX readers.
#[test]
fn tab_geometry_has_no_independently_written_rectangle_fields() {
    use syn::visit::{self, Visit};
    struct Scan(Vec<String>);
    impl<'a> Visit<'a> for Scan {
        fn visit_field(&mut self, field: &'a syn::Field) {
            let name = field
                .ident
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            if ["prepared_bar", "header_rects", "close_rects"].contains(&name.as_str()) {
                self.0.push(name);
            }
            visit::visit_field(self, field);
        }
    }
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tab_panel.rs"),
    )
    .unwrap();
    let mut scan = Scan(Vec::new());
    scan.visit_file(&syn::parse_file(&text).unwrap());
    assert!(
        scan.0.is_empty(),
        "TabPanel stored geometry survives: {:?}",
        scan.0
    );
    assert!(
        squash(&text).contains(&squash("GeometryMount::derived(&self.prepared_geometry")),
        "real mount must bind the derivation"
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn tab_ax_header_tracks_current_direction_without_repreparation() {
    use openapp_geo::{space::Rect, LayoutDirection};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let tabs = openapp_widgets::tab_panel(Signal::new(0usize))
                .tab(0, "First", openapp_widgets::container())
                .tab(1, "Second", openapp_widgets::container());
            let initial = Rect::new(40.0, 60.0, 420.0, 180.0);
            let bounds = Signal::new(Some(initial));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let _binding = tabs
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            crate::common::refresh_widget_geometry(&tabs, initial);
            SignalRuntime::settle_derived();
            let before = tabs.accessibility_items().unwrap().items[0]
                .rect
                .expect("prepared header must be present");
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            let after = tabs.accessibility_items().unwrap().items[0]
                .rect
                .expect("live header must remain present");
            assert_ne!(
                before, after,
                "direction change must update the actual AX/hit geometry without preparation"
            );
            assert!((after[0] - (initial.size.width - before[0] - before[2])).abs() < 0.001);
            bounds.set(Some(Rect::new(80.0, 100.0, 620.0, 180.0)));
            SignalRuntime::settle_derived();
            let moved = tabs.accessibility_items().unwrap().items[0].rect.unwrap();
            assert!((moved[0]-after[0]-200.0).abs()<0.001,"RTL header follows current width; committed translation does not leak into local output");
        })
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn tab_geometry_resolves_once_per_change_and_never_on_repeated_reads() {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let tabs = openapp_widgets::tab_panel(Signal::new(0usize))
                .tab(0, "First", openapp_widgets::container())
                .tab(1, "Second", openapp_widgets::container());
            let bounds = Signal::new(Some(Rect::<Committed>::new(40.0, 60.0, 420.0, 180.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let _binding = tabs
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            SignalRuntime::settle_derived();
            let first = tabs.header_rects_for_test();
            let count = tabs.geometry_evaluations_for_test();
            for _ in 0..64 {
                let _ = tabs.header_rects_for_test();
                let _ = tabs.accessibility_items();
            }
            assert_eq!(tabs.geometry_evaluations_for_test(), count);
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            assert_ne!(tabs.header_rects_for_test(), first);
            assert_eq!(tabs.geometry_evaluations_for_test(), count + 1);
            let count = tabs.geometry_evaluations_for_test();
            tabs.detach_for_test(0);
            SignalRuntime::settle_derived();
            assert_eq!(tabs.geometry_evaluations_for_test(), count + 1);
            assert_eq!(tabs.header_rects_for_test()[0].size.width, 0.0);
            let count = tabs.geometry_evaluations_for_test();
            SignalRuntime::settle_derived();
            assert_eq!(
                tabs.geometry_evaluations_for_test(),
                count,
                "idle settle performs zero geometry work"
            );
        })
    });
}

#[test]
fn tab_actual_paint_cannot_read_first_solve_typography_bridge() {
    use syn::visit::{self, Visit};
    #[derive(Default)]
    struct OldPaint(Vec<String>);
    impl<'a> Visit<'a> for OldPaint {
        fn visit_expr_field(&mut self, field: &'a syn::ExprField) {
            if let syn::Member::Named(name) = &field.member {
                if name == "prepared_typography" || name == "prepared_label_font" {
                    self.0.push(name.to_string());
                }
            }
            visit::visit_expr_field(self, field);
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            if call.method == "tab_padding_x" {
                self.0.push(call.method.to_string());
            }
            visit::visit_expr_method_call(self, call);
        }
    }
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tab_panel.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&text).unwrap();
    let mut inspected = 0;
    for item in &ast.items {
        if let syn::Item::Impl(i) = item {
            for method in &i.items {
                if let syn::ImplItem::Fn(f) = method {
                    if f.sig.ident == "paint" {
                        inspected += 1;
                        let mut scan = OldPaint::default();
                        scan.visit_block(&f.block);
                        assert!(
                            scan.0.is_empty(),
                            "actual TabPanel paint reads stale first-solve typography: {:?}",
                            scan.0
                        );
                    }
                }
            }
        }
    }
    assert!(inspected > 0, "actual paint body must be inspected");
    let mut control = OldPaint::default();
    control.visit_expr(&syn::parse_str("self.prepared_typography.borrow()").unwrap());
    assert_eq!(control.0, vec!["prepared_typography"]);
    let mut clean = OldPaint::default();
    clean.visit_expr(&syn::parse_str("geometry.typography.spacing").unwrap());
    assert!(clean.0.is_empty());
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn actual_tab_paint_uses_live_font_and_padding_without_preparing_again() {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_paint::test_support::MockPainter;
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, GeometryCtx, Renderable, Widget, WidgetArena};
    use std::rc::Rc;
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let tabs = openapp_widgets::tab_panel(Signal::new(0usize))
                .tab(0, "First label", openapp_widgets::container())
                .tab(1, "Second", openapp_widgets::container());
            let initial = Rect::<Committed>::new(40.0, 60.0, 620.0, 180.0);
            let bounds = Signal::new(Some(initial));
            let direction = Signal::new(LayoutDirection::Ltr);
            let app = Rc::new(Theme::light());
            let base = ComputedStyle::from_theme(&app);
            let style = Signal::new(Some(base.clone()));
            let theme = Signal::new_shared_payload(Some(app.clone()));
            let bits = Signal::new(0);
            let _binding = tabs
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
            // Fixture id: explicit detached paint fixture, no live arena dispatch.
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
            // Exactly one initial preparation. Neither style update below calls it.
            tabs.prepare_geometry(&prep, initial);
            SignalRuntime::settle_derived();
            let paint = |computed: ComputedStyle| {
                let mut painter = MockPainter::new();
                let mut ctx =
                    openapp_widgets_testkit::themed_paint_ctx(&mut painter, &app, 1.0, id, &arena);
                ctx.theme = computed;
                tabs.paint(&mut ctx, initial);
                drop(ctx);
                painter.paragraph_calls().collect::<Vec<_>>()
            };
            let first = paint(base.clone());
            assert_eq!(first.len(), 2, "both real tab labels must draw");
            let old_header = tabs.header_rects_for_test()[0];
            let before = tabs.geometry_evaluations_for_test();
            let mut larger = base.clone();
            larger.font_size *= 1.75;
            style.set(Some(larger.clone()));
            SignalRuntime::settle_derived();
            let large = paint(larger.clone());
            assert_eq!(large.len(), 2);
            assert!(
                large[0].1.height > first[0].1.height,
                "actual paragraph must reshape from live font without prepare"
            );
            assert!(
                tabs.header_rects_for_test()[0].size.width > old_header.size.width,
                "hit geometry must use the same live font"
            );
            assert_eq!(tabs.geometry_evaluations_for_test(), before + 1);
            let before = tabs.geometry_evaluations_for_test();
            let mut spaced = larger;
            spaced.spacing.xs *= 2.0;
            spaced.spacing.sm *= 2.0;
            spaced.spacing.md *= 2.0;
            spaced.spacing.lg *= 2.0;
            spaced.spacing.xl *= 2.0;
            let padding_delta = openapp_style::defaults::tab_padding_x(&spaced.spacing)
                - openapp_style::defaults::tab_padding_x(&base.spacing);
            style.set(Some(spaced.clone()));
            SignalRuntime::settle_derived();
            let padded = paint(spaced.clone());
            assert_eq!(padded.len(), 2);
            assert!(
                (padded[0].0.x - large[0].0.x - padding_delta).abs() < 0.001,
                "actual label padding must track current spacing"
            );
            assert_eq!(tabs.geometry_evaluations_for_test(), before + 1);
            let before = tabs.geometry_evaluations_for_test();
            for _ in 0..8 {
                let _ = paint(spaced.clone());
                let _ = tabs.header_rects_for_test();
            }
            SignalRuntime::settle_derived();
            assert_eq!(
                tabs.geometry_evaluations_for_test(),
                before,
                "repeated paint/query and idle do no geometry work"
            );
        })
    });
}

mod transient_slice_c_source {
    fn dispatches_paint(source: &str) -> bool {
        use syn::visit::{self, Visit};
        struct Calls(bool);
        impl<'a> Visit<'a> for Calls {
            fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
                if let syn::Expr::Path(path) = &*call.func {
                    if path
                        .path
                        .segments
                        .iter()
                        .any(|s| s.ident == "prepared_paint")
                    {
                        self.0 = true;
                    }
                }
                visit::visit_expr_call(self, call);
            }
        }
        let file = syn::parse_file(source).unwrap();
        let mut calls = Calls(false);
        for item in file.items {
            if let syn::Item::Impl(implementation) = item {
                for item in implementation.items {
                    if let syn::ImplItem::Fn(method) = item {
                        if method.sig.ident == "paint" {
                            calls.visit_block(&method.block);
                        }
                    }
                }
            }
        }
        calls.0
    }
    #[test]
    fn seven_prepared_templates_select_the_real_mounted_or_transient_paint_door() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let missing = [
            "notification_banner",
            "disclosure_group",
            "splitter",
            "table_view",
            "date_time_picker",
            "tab_panel",
        ]
        .into_iter()
        .filter(|name| {
            !dispatches_paint(&std::fs::read_to_string(root.join(format!("{name}.rs"))).unwrap())
        })
        .collect::<Vec<_>>();
        assert!(
            missing.is_empty(),
            "prepared templates still require mounted-only paint geometry: {missing:?}"
        );
    }
    #[test]
    fn dispatch_source_control_rejects_comments_strings_and_unrelated_methods() {
        assert!(!dispatches_paint("impl X { fn paint(){ let s=\"crate::prepared_paint::rect(ctx)\"; } fn handle(){crate::prepared_paint::rect(ctx);} }"));
        assert!(dispatches_paint(
            "impl X { fn paint(){crate::prepared_paint::rect(ctx,owner,false,rect);} }"
        ));
    }
}

#[cfg(feature = "skia")]
mod transient_slice_c_pixels {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_signals::Signal;
    use openapp_widget::Widget;
    use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};
    struct Rows {
        columns: Vec<openapp_model::ColumnSpec<usize>>,
        notify: openapp_model::Notifier<openapp_model::TableChange>,
    }
    impl Rows {
        fn new() -> Self {
            Self {
                columns: vec![openapp_model::ColumnSpec::new(
                    0,
                    "Column",
                    openapp_model::ColumnWidth::Flex(1),
                )],
                notify: openapp_model::Notifier::<openapp_model::TableChange>::new(),
            }
        }
    }
    impl openapp_model::TableModel for Rows {
        type Item = String;
        type ColumnId = usize;
        fn row_count_untracked(&self) -> usize {
            2
        }
        fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<usize>] {
            &self.columns
        }
        fn cell_untracked(&self, row: usize, col: usize) -> Option<String> {
            (row < 2 && col == 0).then(|| format!("Body row {row}"))
        }
    }
    impl openapp_model::ModelPublisher for Rows {
        type Change = openapp_model::TableChange;
        fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
            self.notify.clone()
        }
    }
    struct RestoreMotion(openapp_style::AccessibilityPreferences);
    impl Drop for RestoreMotion {
        fn drop(&mut self) {
            openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
        }
    }
    fn stable_motion() -> RestoreMotion {
        let signal = openapp_style::AccessibilityPreferences::signal();
        let previous = signal.peek();
        let mut stable = previous;
        stable.reduce_motion = true;
        openapp_style::AccessibilityPreferences::set_system_for_test(stable);
        RestoreMotion(previous)
    }
    type TemplateBuilder = fn() -> Box<dyn Widget>;
    type Template = (&'static str, bool, TemplateBuilder);
    fn templates() -> Vec<Template> {
        use openapp_widgets::*;
        fn gutter() -> openapp_widget::HairlineStyle {
            openapp_widget::HairlineStyle::new()
                .thickness(3.0)
                .color(openapp_paint::Color::rgb(190, 30, 70))
        }
        fn allocated<W: Widget + openapp_widget::Sizable + 'static>(widget: W) -> Box<dyn Widget> {
            Box::new(widget.width(420.0).height(160.0))
        }
        vec![
            ("NotificationBanner", false, || {
                Box::new(
                    notification_banner("Prepared banner")
                        .visible(Signal::new(true))
                        .action("Action")
                        .dismissible(true),
                )
            }),
            ("DisclosureGroup", true, || {
                allocated(
                    DisclosureGroup::new("Prepared disclosure", Signal::new(true))
                        .header_widget(text("Template header"))
                        .body(text("Body")),
                )
            }),
            ("SplitView", true, || {
                allocated(
                    Splitter::new_boxed(vec![
                        (container()).into_boxed_widget(),
                        (container()).into_boxed_widget(),
                    ])
                    .divider_style(gutter()),
                )
            }),
            ("Splitter", true, || {
                allocated(
                    splitter(vec![container(), container(), container()]).divider_style(gutter()),
                )
            }),
            ("TableView", true, || {
                allocated(table_view(Rows::new()).cell_template(|_, _, value| text(value.clone())))
            }),
            ("DateTimePicker", true, || {
                allocated(date_time_picker(Signal::new(DateTime::new(
                    CalendarDate::from_ymd(2026, 9, 30),
                    Time::from_hms(14, 25, 0),
                ))))
            }),
            ("TabPanel", true, || {
                allocated(
                    tab_panel(Signal::new(0usize))
                        .tab(0, "First", container())
                        .tab(1, "Second", container()),
                )
            }),
        ]
    }
    fn paint_template(
        build: fn() -> Box<dyn Widget>,
        mounted: bool,
        fixture: &PaintFixture,
        direction: LayoutDirection,
        bounds: Rect<Committed>,
        painter: &mut dyn openapp_paint::Painter,
    ) {
        if !mounted {
            let widget = openapp_widget::build_arena::paint_build(build);
            paint_prepared_fixture((widget.as_ref(), bounds, fixture), painter);
            return;
        }
        let (mut harness, _theme) = mount_template(build, fixture, direction, bounds);
        openapp_widgets_testkit::paint_frame_into(&mut harness, painter);
    }
    fn mount_template(
        build: fn() -> Box<dyn Widget>,
        fixture: &PaintFixture,
        direction: LayoutDirection,
        bounds: Rect<Committed>,
    ) -> (
        openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
        openapp_style::platform_bridge::ForceSystemThemeGuard,
    ) {
        let theme =
            openapp_style::platform_bridge::force_system_theme_for_test(fixture.theme().clone());
        let size = openapp_geo::Size {
            width: 600.0,
            height: 400.0,
        };
        let spec = openapp_widgets_testkit::MountSpec::new(size)
            .unpainted()
            .configure(move |app: &mut openapp_widget::WidgetApp| {
                app.set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            });
        let mut harness = openapp_widgets_testkit::mount(spec, || {
            use openapp_widget::Styled as _;
            openapp_widgets::container()
                .padding(openapp_geo::Insets {
                    left: bounds.origin.x,
                    top: bounds.origin.y,
                    right: size.width - bounds.origin.x - bounds.size.width,
                    bottom: size.height - bounds.origin.y - bounds.size.height,
                })
                .body(build())
        });
        harness.tick_until_idle();
        if let Some(output) = std::env::var_os("U4_7B_TEMPLATE_CAPTURE_ROOT") {
            let name = {
                let runtime = harness.app().runtime(harness.window_id()).unwrap();
                let arena = runtime.arena();
                let mut children = Vec::new();
                arena
                    .get(runtime.root().unwrap())
                    .unwrap()
                    .children(&mut children);
                arena
                    .get(children[0])
                    .unwrap()
                    .type_name()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>()
            };
            let directory = std::path::PathBuf::from(output).join(format!(
                "{name}-{direction:?}-{}-{}",
                bounds.origin.x, bounds.origin.y
            ));
            openapp_widgets_testkit::dump::dump_with_traces(&mut harness, &directory, None)
                .unwrap();
        }
        (harness, theme)
    }
    fn capture_template(
        build: fn() -> Box<dyn Widget>,
        mounted: bool,
        fixture: &PaintFixture,
        direction: LayoutDirection,
        x: usize,
        y: usize,
    ) -> Vec<u8> {
        let surface = skia_safe::surfaces::raster_n32_premul((600, 400)).expect("surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        paint_template(
            build,
            mounted,
            fixture,
            direction,
            Rect::new(x as f32, y as f32, 420.0, 160.0),
            &mut painter,
        );
        cropped_surface(
            openapp_paint::test_support::drain_test_painter(painter).expect("surface"),
            x,
            y,
        )
    }
    fn cropped_surface(mut surface: skia_safe::Surface, x: usize, y: usize) -> Vec<u8> {
        let info = skia_safe::ImageInfo::new(
            (600, 400),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0u8; 600 * 400 * 4];
        assert!(surface.read_pixels(&info, &mut bytes, 600 * 4, (0, 0)));
        let mut crop = Vec::with_capacity(420 * 160 * 4);
        for row in y..y + 160 {
            crop.extend_from_slice(&bytes[(row * 600 + x) * 4..(row * 600 + x + 420) * 4]);
        }
        crop
    }
    fn capture(widget: &dyn Widget, fixture: &PaintFixture, x: usize, y: usize) -> Vec<u8> {
        let surface = skia_safe::surfaces::raster_n32_premul((600, 400)).expect("surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        let bounds = Rect::<Committed>::new(x as f32, y as f32, 420.0, 160.0);
        paint_prepared_fixture((widget, bounds, fixture), &mut painter);
        let mut surface =
            openapp_paint::test_support::drain_test_painter(painter).expect("surface");
        let info = skia_safe::ImageInfo::new(
            (600, 400),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0u8; 600 * 400 * 4];
        assert!(surface.read_pixels(&info, &mut bytes, 600 * 4, (0, 0)));
        let mut crop = Vec::with_capacity(420 * 160 * 4);
        for row in y..y + 160 {
            crop.extend_from_slice(&bytes[(row * 600 + x) * 4..(row * 600 + x + 420) * 4]);
        }
        crop
    }

    // Diagnostic only: the exact whole-widget byte oracle above remains intact.
    // Replays only recorded rounded fills, excluding paragraph/image operations.
    #[test]
    fn banner_translation_delta_isolated_to_recorded_rounded_chrome() {
        crate::common::on_main(|| {
            openapp_widget::build_arena::paint_build(|| {
                use openapp_paint::{test_support::PaintCall, Painter};
                let banner = openapp_widgets::notification_banner("Prepared banner")
                    .visible(Signal::new(true))
                    .action("Action")
                    .dismissible(true);
                let fixture = PaintFixture::new(&openapp_style::Theme::light());
                let mut recorded = Vec::new();
                let mut full = Vec::new();
                let mut chrome = Vec::new();
                for (x, y) in [(23usize, 31usize), (51, 47)] {
                    let mut mock = super::banner_glyph_capture::GlyphCapture::new();
                    paint_prepared_fixture(
                        (
                            &banner as &dyn Widget,
                            Rect::new(x as f32, y as f32, 420.0, 160.0),
                            &fixture,
                        ),
                        &mut mock,
                    );
                    // One canonical CloseX: its opaque pixels participate in the
                    // exact composite delta.
                    assert_eq!(mock.images.len(), 1, "one dismiss mark");
                    assert_eq!(mock.image_resources.len(), 1);
                    let image = &mock.images[0];
                    image.assert_canonical(
                        openapp_icons::OpenIcon::CloseX,
                        image.rect.size.width,
                        1.0,
                        fixture.theme().on_info,
                    );
                    let rounds = mock
                        .calls
                        .iter()
                        .filter_map(|call| match call {
                            PaintCall::FillRrect {
                                rect,
                                radius,
                                paint,
                            } => Some((*rect, *radius, paint.clone())),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(
                        rounds.len(),
                        2,
                        "card and action pill must both be recorded"
                    );
                    let local = banner.action_rect_for_test();
                    // Original baseline a2fb21aa5 used local_rect.offset(vbounds.origin).
                    // The declared detached allocation is this diagnostic's real authority.
                    let old_x = local.origin.x + x as f32;
                    let old_y = local.origin.y + y as f32;
                    assert_eq!(rounds[1].0.origin.x, old_x);
                    assert_eq!(rounds[1].0.origin.y, old_y);
                    assert_eq!(rounds[1].0.size, local.size);
                    assert_eq!(banner.slide_fraction_for_test(), 1.0);
                    eprintln!("banner allocation ({x},{y}), local action {local:?}, rounded operations {rounds:?}, paragraph operations {:?}",mock.paragraph_records);
                    let surface =
                        skia_safe::surfaces::raster_n32_premul((600, 400)).expect("surface");
                    let mut painter = openapp_paint::test_support::build_test_painter(surface);
                    for (rect, radius, paint) in &rounds {
                        painter.fill_rrect(*rect, *radius, paint);
                    }
                    for (image, rect) in mock.image_resources.iter().zip(&mock.image_rects) {
                        painter.draw_image(image, *rect);
                    }
                    let mut surface =
                        openapp_paint::test_support::drain_test_painter(painter).expect("surface");
                    let info = skia_safe::ImageInfo::new(
                        (600, 400),
                        skia_safe::ColorType::RGBA8888,
                        skia_safe::AlphaType::Premul,
                        None,
                    );
                    let mut bytes = vec![0u8; 600 * 400 * 4];
                    assert!(surface.read_pixels(&info, &mut bytes, 600 * 4, (0, 0)));
                    let mut crop = Vec::new();
                    for row in y..y + 160 {
                        crop.extend_from_slice(
                            &bytes[(row * 600 + x) * 4..(row * 600 + x + 420) * 4],
                        );
                    }
                    chrome.push(crop);
                    recorded.push(rounds);
                    full.push(capture(&banner, &fixture, x, y));
                }
                for (first, moved) in recorded[0].iter().zip(&recorded[1]) {
                    assert_eq!(first.0.size, moved.0.size);
                    assert_eq!(first.1, moved.1);
                    assert_eq!(first.0.origin.x + 28.0, moved.0.origin.x);
                    assert_eq!(first.0.origin.y + 16.0, moved.0.origin.y);
                }
                let differences = |a: &Vec<u8>, b: &Vec<u8>| {
                    a.chunks_exact(4)
                        .zip(b.chunks_exact(4))
                        .enumerate()
                        .filter(|(_, (a, b))| a != b)
                        .map(|(i, (a, b))| (i % 420, i / 420, a.to_vec(), b.to_vec()))
                        .collect::<Vec<_>>()
                };
                let full_delta = differences(&full[0], &full[1]);
                let chrome_delta = differences(&chrome[0], &chrome[1]);
                eprintln!("full widget delta {full_delta:?}; isolated rounded chrome delta {chrome_delta:?}");
                assert_eq!(full_delta,chrome_delta,"every changed byte must be reproduced by rounded chrome composited with actual CloseX");
            })
        });
    }

    type RoundedPrimitive = (Rect<Committed>, f32, openapp_paint::Paint);
    struct PrimitiveComposite {
        rounded: Vec<RoundedPrimitive>,
        images: Vec<(Rect<Committed>, openapp_paint::Image, Vec<u8>)>,
    }
    fn recorded_composite(
        build: fn() -> Box<dyn Widget>,
        mounted: bool,
        fixture: &PaintFixture,
        direction: LayoutDirection,
        x: usize,
        y: usize,
    ) -> PrimitiveComposite {
        use openapp_paint::test_support::PaintCall;
        let mut mock = super::banner_glyph_capture::GlyphCapture::new();
        paint_template(
            build,
            mounted,
            fixture,
            direction,
            Rect::new(x as f32, y as f32, 420.0, 160.0),
            &mut mock,
        );
        // This narrowly replayed substrate has no transforms; fail closed if a
        // future widget adds one rather than reinterpreting native coordinates.
        for (record, rect) in mock.images.iter().zip(&mock.image_rects) {
            assert_eq!(
                [
                    record.rect.origin.x,
                    record.rect.origin.y,
                    record.rect.size.width,
                    record.rect.size.height
                ],
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height
                ]
            );
            assert_eq!(
                record.local_quad,
                [
                    (0.0, 0.0),
                    (rect.size.width, 0.0),
                    (rect.size.width, rect.size.height),
                    (0.0, rect.size.height)
                ]
            );
        }
        let images = mock
            .image_rects
            .iter()
            .zip(&mock.image_resources)
            .zip(&mock.images)
            .map(|((rect, image), record)| (*rect, image.clone(), record.rgba.clone()))
            .collect();
        let rounded = mock
            .mock
            .calls
            .into_iter()
            .filter_map(|call| match call {
                PaintCall::FillRrect {
                    rect,
                    radius,
                    paint,
                } => Some((rect, radius, paint)),
                _ => None,
            })
            .collect();
        PrimitiveComposite { rounded, images }
    }
    fn exact_translated_images(
        first: &PrimitiveComposite,
        moved: &PrimitiveComposite,
        dx: f32,
        dy: f32,
    ) -> bool {
        first.images.len() == moved.images.len()
            && first.images.iter().zip(&moved.images).all(|(a, b)| {
                a.0.size == b.0.size
                    && a.0.origin.x + dx == b.0.origin.x
                    && a.0.origin.y + dy == b.0.origin.y
                    && a.1.width() == b.1.width()
                    && a.1.height() == b.1.height()
                    && a.2 == b.2
                    && a.2.chunks_exact(4).any(|pixel| pixel[3] != 0)
            })
    }
    fn exact_translated_primitives(
        first: &[RoundedPrimitive],
        moved: &[RoundedPrimitive],
        dx: f32,
        dy: f32,
    ) -> bool {
        // The measured backend control covers solid rounded fills. Other
        // materials fail closed; no inferred resource/gradient equality.
        !first.is_empty()&&first.len()==moved.len()&&first.iter().zip(moved).all(|(a,b)|
            a.0.size==b.0.size&&a.0.origin.x+dx==b.0.origin.x&&a.0.origin.y+dy==b.0.origin.y&&a.1==b.1
                &&matches!((&a.2,&b.2),(openapp_paint::Paint::Solid(a),openapp_paint::Paint::Solid(b)) if a==b))
    }
    fn replay_rounded_fills(operations: &PrimitiveComposite, x: usize, y: usize) -> Vec<u8> {
        use openapp_paint::Painter;
        let surface =
            skia_safe::surfaces::raster_n32_premul((600, 400)).expect("reference surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        for (rect, radius, paint) in &operations.rounded {
            painter.fill_rrect(*rect, *radius, paint);
        }
        for (rect, image, _) in &operations.images {
            painter.draw_image(image, *rect);
        }
        let mut surface =
            openapp_paint::test_support::drain_test_painter(painter).expect("reference surface");
        let info = skia_safe::ImageInfo::new(
            (600, 400),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0u8; 600 * 400 * 4];
        assert!(surface.read_pixels(&info, &mut bytes, 600 * 4, (0, 0)));
        let mut crop = Vec::with_capacity(420 * 160 * 4);
        for row in y..y + 160 {
            crop.extend_from_slice(&bytes[(row * 600 + x) * 4..(row * 600 + x + 420) * 4]);
        }
        crop
    }
    fn exact_byte_changes(first: &[u8], moved: &[u8]) -> Vec<(usize, u8, u8)> {
        assert_eq!(first.len(), moved.len());
        first
            .iter()
            .zip(moved)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some((i, *a, *b)))
            .collect()
    }
    fn primitive_reference_explains(
        first: &[u8],
        moved: &[u8],
        reference_first: &[u8],
        reference_moved: &[u8],
    ) -> bool {
        first.len() == reference_first.len()
            && moved.len() == reference_moved.len()
            && exact_byte_changes(first, moved)
                == exact_byte_changes(reference_first, reference_moved)
    }
    fn assert_exact_translation_or_primitive_reference(
        build: fn() -> Box<dyn Widget>,
        mounted: bool,
        fixture: &PaintFixture,
        direction: LayoutDirection,
        first: &[u8],
        moved: &[u8],
    ) {
        if first == moved {
            return;
        }
        // Independently replay the baseline renderer primitive whose exact
        // integer-translation variation has a measured control above. No
        // widget identity, region mask, epsilon or per-pixel allowance enters.
        let a = recorded_composite(build, mounted, fixture, direction, 23, 31);
        let b = recorded_composite(build, mounted, fixture, direction, 51, 47);
        assert!(exact_translated_primitives(&a.rounded,&b.rounded,28.0,16.0)&&exact_translated_images(&a,&b,28.0,16.0),"reference requires exact typed primitive translation, unchanged paint/size/radius and operation count");
        let ra = replay_rounded_fills(&a, 23, 31);
        let rb = replay_rounded_fills(&b, 51, 47);
        let actual = exact_byte_changes(first, moved);
        let reference = exact_byte_changes(&ra, &rb);
        assert!(primitive_reference_explains(first,moved,&ra,&rb),"unexplained translation bytes: actual {actual:?}; independently replayed primitive reference {reference:?}");
    }
    #[test]
    fn exact_primitive_reference_rejects_wrong_geometry_missing_artwork_and_unexplained_bytes() {
        let paint = openapp_paint::Paint::Solid(openapp_paint::Color::rgb(10, 20, 30));
        let a = vec![(Rect::new(23.0, 31.0, 40.0, 20.0), 10.0, paint.clone())];
        let mut b = vec![(Rect::new(51.0, 47.0, 40.0, 20.0), 10.0, paint)];
        assert!(exact_translated_primitives(&a, &b, 28.0, 16.0));
        b[0].0.origin.x += 1.0;
        assert!(!exact_translated_primitives(&a, &b, 28.0, 16.0));
        b[0].0.origin.x -= 1.0;
        b[0].1 += 1.0;
        assert!(!exact_translated_primitives(&a, &b, 28.0, 16.0));
        b[0].1 -= 1.0;
        assert!(
            !exact_translated_primitives(&a, &[], 28.0, 16.0),
            "missing primitive must fail"
        );
        let image = openapp_icons::shared_icon(openapp_icons::OpenIcon::CloseX)
            .rasterized_image_or_tinted(
                16.0,
                16.0,
                1.0,
                openapp_paint::IconInk::inherited(openapp_paint::Color::rgb(10, 20, 30)),
            )
            .unwrap();
        let bytes = super::banner_glyph_capture::image_bytes(&image);
        let first = PrimitiveComposite {
            rounded: Vec::new(),
            images: vec![(
                Rect::new(23.0, 31.0, 16.0, 16.0),
                image.clone(),
                bytes.clone(),
            )],
        };
        let mut moved = PrimitiveComposite {
            rounded: Vec::new(),
            images: vec![(Rect::new(51.0, 47.0, 16.0, 16.0), image, bytes)],
        };
        assert!(exact_translated_images(&first, &moved, 28.0, 16.0));
        moved.images[0].2[0] ^= 1;
        assert!(!exact_translated_images(&first, &moved, 28.0, 16.0));
        moved.images[0].2[0] ^= 1;
        moved.images[0].0.origin.x += 1.0;
        assert!(!exact_translated_images(&first, &moved, 28.0, 16.0));
        moved.images.clear();
        assert!(
            !exact_translated_images(&first, &moved, 28.0, 16.0),
            "missing image must fail"
        );
        let before = vec![10u8; 16];
        let mut after = before.clone();
        after[3] = 11;
        assert!(primitive_reference_explains(
            &before, &after, &before, &after
        ));
        let mut extra = after.clone();
        extra[12] = 11;
        assert!(
            !primitive_reference_explains(&before, &extra, &before, &after),
            "unexplained extra byte must fail"
        );
        assert!(
            !primitive_reference_explains(&before, &before, &before, &after),
            "missing changed artwork must fail"
        );
        let mut wrong_value = after.clone();
        wrong_value[3] = 12;
        assert!(
            !primitive_reference_explains(&before, &wrong_value, &before, &after),
            "same coordinate with different delta must fail"
        );
    }

    fn panic_text(error: Box<dyn std::any::Any + Send>) -> String {
        if let Some(s) = error.downcast_ref::<String>() {
            s.clone()
        } else if let Some(s) = error.downcast_ref::<&str>() {
            s.to_string()
        } else {
            "non-text panic".into()
        }
    }
    #[test]
    fn seven_templates_render_at_actual_allocations_in_both_directions_without_binding() {
        crate::common::on_main(|| {
            openapp_widget::build_arena::paint_build(|| {
                let _motion = stable_motion();
                let mut failures = Vec::new();
                for (name, mounted, build) in templates() {
                    for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let fixture = PaintFixture::new(&openapp_style::Theme::light())
                                .direction(direction);
                            let first =
                                capture_template(build, mounted, &fixture, direction, 23, 31);
                            assert!(
                                first.chunks_exact(4).any(|pixel| pixel[3] != 0),
                                "prepared template must emit real ink"
                            );
                            let moved =
                                capture_template(build, mounted, &fixture, direction, 51, 47);
                            assert_exact_translation_or_primitive_reference(
                                build, mounted, &fixture, direction, &first, &moved,
                            );
                        }));
                        if let Err(error) = result {
                            failures.push(format!("{name}/{direction:?}: {}", panic_text(error)));
                        }
                    }
                }
                assert!(
                    failures.is_empty(),
                    "properly prepared template failures: {failures:#?}"
                );
            })
        });
    }
    #[test]
    fn banner_translation_fixture_is_at_the_same_resting_animation_value() {
        crate::common::on_main(|| {
            openapp_widget::build_arena::paint_build(|| {
                let _motion = stable_motion();
                let banner = openapp_widgets::notification_banner("Prepared banner")
                    .visible(Signal::new(true))
                    .action("Action")
                    .dismissible(true);
                let fixture = PaintFixture::new(&openapp_style::Theme::light());
                assert_eq!(banner.slide_fraction_for_test(), 1.0);
                let _ = capture(&banner, &fixture, 23, 31);
                assert_eq!(banner.slide_fraction_for_test(), 1.0);
                let _ = capture(&banner, &fixture, 51, 47);
                assert_eq!(banner.slide_fraction_for_test(), 1.0);
            })
        });
    }
    fn assert_raw_refused(name: &str, widget: &dyn Widget, fixture: &PaintFixture) {
        let arena = openapp_widget::WidgetArena::new();
        let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        let mut painter = openapp_paint::test_support::MockPainter::new();
        let mut ctx = fixture.context(&mut painter, id, &arena);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            widget.paint(&mut ctx, Rect::new(23.0, 31.0, 420.0, 160.0))
        }));
        let error = result.expect_err("cached prepared output must not mint paint authority");
        assert!(
            panic_text(error).contains(openapp_widget::UNPREPARED_GEOMETRY_MSG),
            "{name}: wrong raw-paint refusal"
        );
    }
    #[test]
    fn prepared_outputs_do_not_authorize_raw_paint_without_an_allocation_frame() {
        crate::common::on_main(|| {
            openapp_widget::build_arena::paint_build(|| {
                let _motion = stable_motion();
                for (name, _, build) in templates() {
                    let fixture = PaintFixture::new(&openapp_style::Theme::light());
                    let widget = openapp_widget::build_arena::paint_build(build);
                    let arena = openapp_widget::WidgetArena::new();
                    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
                    // Cache geometry without binding it. Mounted geometry carries
                    // a live owner; this negative control concerns unbound caches.
                    let geometry = openapp_widget::GeometryCtx::new_detached(
                        fixture.computed_style(),
                        fixture.theme(),
                        &arena,
                        id,
                        openapp_geo::Rect::new(0.0, 0.0, 600.0, 400.0),
                        1.0,
                        LayoutDirection::Ltr,
                    );
                    geometry.prepare_detached(widget.as_ref(), Rect::new(23.0, 31.0, 420.0, 160.0));
                    openapp_signals::SignalRuntime::settle_derived();
                    assert_raw_refused(name, widget.as_ref(), &fixture);
                }
            })
        });
    }
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
