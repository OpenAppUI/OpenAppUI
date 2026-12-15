//! Prepared inline templates must use the same geometry as a bound owner.
#![cfg(feature = "__test-support")]
use openapp_geo::space::{Committed, Rect};
use openapp_geo::{LayoutDirection, Rect as WindowRect};
use openapp_paint::test_support::MockPainter;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{DetachedPaintFixture, GeometryBinding, GeometryCtx, Widget};
use std::rc::Rc;

// Path's Debug includes Skia's allocation-specific generation_id: keep every
// other operation/material/order field and additionally rasterize each actual
// path at 4x, so distinct paths with equal bounds cannot compare equal.
fn stable_operations(painter: &MockPainter) -> String {
    let mut debug = format!("{:?}", painter.calls);
    let token = "generation_id: ";
    let mut from = 0;
    while let Some(relative) = debug[from..].find(token) {
        let start = from + relative + token.len();
        let end = start
            + debug[start..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
        assert!(end > start, "unexpected Skia generation-id debug shape");
        debug.replace_range(start..end, "identity");
        from = start + "identity".len();
    }
    for call in &painter.calls {
        if let openapp_paint::test_support::PaintCall::StrokePath { path, stroke, .. } = call {
            debug.push_str(&format!("\npath-raster={:?}", stroke_raster(path, stroke)));
        }
    }
    debug
}
fn stroke_raster(path: &openapp_paint::Path, stroke: &openapp_paint::Stroke) -> Vec<u8> {
    use openapp_paint::Painter;
    let rect = path.bounds().expect("recorded stroke has geometry");
    let pad = stroke.width.max(1.0) * 2.0 + 2.0;
    let width = ((rect.size.width + pad * 2.0) * 4.0).ceil() as u32;
    let height = ((rect.size.height + pad * 2.0) * 4.0).ceil() as u32;
    let mut surface = openapp_widgets_testkit::new_skia_surface(width, height);
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.scale(4.0, 4.0);
    painter.translate(pad - rect.origin.x, pad - rect.origin.y);
    painter.stroke_path(
        path,
        &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(255, 255, 255)),
        stroke,
    );
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0; (width * height * 4) as usize];
    assert!(surface.read_pixels(&info, &mut rgba, width as usize * 4, (0, 0)));
    assert!(
        rgba.chunks_exact(4).any(|pixel| pixel[3] != 0),
        "stroke must contribute actual ink"
    );
    rgba
}
#[test]
fn transient_path_oracle_ignores_identity_but_detects_same_bounds_different_shape() {
    use openapp_paint::Painter;
    crate::common::on_main(|| {
        let record = |middle| {
            let path = openapp_paint::PathBuilder::new()
                .move_to(openapp_geo::space::Point::new(0.0, 0.0))
                .line_to(openapp_geo::space::Point::new(5.0, middle))
                .line_to(openapp_geo::space::Point::new(10.0, 10.0))
                .build();
            let mut painter = MockPainter::new();
            painter.stroke_path(
                &path,
                &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(10, 20, 30)),
                &openapp_paint::Stroke::default(),
            );
            stable_operations(&painter)
        };
        assert_eq!(
            record(2.0),
            record(2.0),
            "fresh path identity is not geometry"
        );
        assert_ne!(
            record(2.0),
            record(8.0),
            "same bounds cannot hide a different path"
        );
    });
}

fn record(
    widget: &dyn Widget,
    fixture: &DetachedPaintFixture,
    theme: &Rc<Theme>,
    style: &ComputedStyle,
    direction: LayoutDirection,
) -> String {
    let (arena, id) = crate::common::detached_arena(widget);
    let mut painter = MockPainter::new();
    {
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, theme, 1.0, id, &arena);
        ctx.theme = style.clone();
        ctx.direction = direction;
        fixture.paint(&mut ctx, widget);
    }
    assert!(
        !painter.calls.is_empty(),
        "a missing template cannot pass parity"
    );
    // Compare geometry/materials/order plus additive text identity and circle,
    // image destination, effect and stroke records. This is an operation oracle,
    // not a claim of raster-image equivalence.
    format!(
        "{}\n{:?}\n{:?}\n{:?}\n{:?}\n{:?}",
        stable_operations(&painter),
        painter.paragraph_records,
        painter.image_rects,
        painter.effect_calls,
        painter.stroke_rects,
        painter.circles
    )
}

fn record_measured(
    widget: &dyn Widget,
    fixture: &DetachedPaintFixture,
    theme: &Rc<Theme>,
    style: &ComputedStyle,
    direction: LayoutDirection,
    factory_cells: &std::cell::Cell<usize>,
) -> String {
    let before = (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    );
    let factory_before = factory_cells.get();
    let output = record(widget, fixture, theme, style, direction);
    assert_eq!(
        (
            SignalRuntime::signal_count(),
            SignalRuntime::computation_count()
        ),
        (before.0 + factory_cells.get() - factory_before, before.1),
        "paint may construct existing factory declarations, never geometry ownership"
    );
    output
}

pub(super) fn check(build: fn() -> Box<dyn Widget>, bounds: Rect<Committed>) {
    check_factory(move |_| build(), bounds);
}

// Factory-owned declarations are measured separately from geometry work. This
// does not change the row lifetime policy owned by w6-05b.
pub(super) fn check_factory(
    build: impl Fn(Rc<std::cell::Cell<usize>>) -> Box<dyn Widget> + Send + 'static,
    bounds: Rect<Committed>,
) {
    crate::common::on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_widget::build_arena::detached_build(|| {
                for dark in [false, true] {
                    for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                        let theme = Rc::new(if dark { Theme::dark() } else { Theme::light() });
                        let mut style = ComputedStyle::from_theme(&theme);
                        // Exercise actual typography inputs, beyond stock defaults.
                        style.font_size *= 1.25;
                        style.line_height *= 1.125;
                        let factory_cells = Rc::new(std::cell::Cell::new(0));
                        let transient = build(factory_cells.clone());
                        let bound = build(factory_cells.clone());
                        let allocation = Signal::new(Some(bounds));
                        let direction_source = Signal::new(direction);
                        let style_source = Signal::new(Some(style.clone()));
                        let theme_source = Signal::new_shared_payload(Some(theme.clone()));
                        let pseudo = Signal::new(0);
                        let fixture =
                            DetachedPaintFixture::new(GeometryBinding::detached_with_theme(
                                allocation.read_only(),
                                direction_source.read_only(),
                                style_source.read_only(),
                                theme_source.read_only(),
                                pseudo.read_only(),
                            ));
                        let _bound = bound
                            .geometry()
                            .expect("fixture must exercise a real derived declaration")
                            .bind(fixture.binding());
                        // The transient declaration is deliberately never bound.
                        assert!(
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                record_measured(
                                    &*transient,
                                    &fixture,
                                    &theme,
                                    &style,
                                    direction,
                                    &factory_cells,
                                )
                            }))
                            .is_err(),
                            "painting without preparation must remain loud"
                        );
                        SignalRuntime::settle_derived();
                        for widget in [&*transient, &*bound] {
                            let (arena, id) = crate::common::detached_arena(widget);
                            // Native viewport is the explicit fixture canvas, not a
                            // conversion of this widget's committed allocation.
                            let ctx = GeometryCtx::new_detached(
                                &style,
                                &theme,
                                &arena,
                                id,
                                WindowRect::new(0.0, 0.0, 900.0, 700.0),
                                1.0,
                                direction,
                            );
                            ctx.prepare_detached(widget, bounds);
                        }
                        // First paint may initialize existing animation/service state.
                        // Steady paints below retain exact allocation-work checks.
                        let expected = record(&*bound, &fixture, &theme, &style, direction);
                        let actual = record(&*transient, &fixture, &theme, &style, direction);
                        assert_eq!(
                            actual, expected,
                            "transient vs bound: dark={dark}, direction={direction:?}"
                        );
                        for _ in 0..8 {
                            assert_eq!(
                                record_measured(
                                    &*transient,
                                    &fixture,
                                    &theme,
                                    &style,
                                    direction,
                                    &factory_cells
                                ),
                                actual
                            );
                        }
                        // Re-prepare at a different allocation using the same template
                        // and same fixture authority. No geometry binding is installed.
                        let moved = Rect::new(
                            bounds.origin.x + 29.0,
                            bounds.origin.y + 17.0,
                            bounds.size.width,
                            bounds.size.height,
                        );
                        allocation.set(Some(moved));
                        SignalRuntime::settle_derived();
                        // Settle reclaims old factory declarations. Measure this
                        // exact preparation interval, not cumulative allocations
                        // against the graph's live-cell cardinality across a flush.
                        let cells = (
                            SignalRuntime::signal_count(),
                            SignalRuntime::computation_count(),
                        );
                        let factory_before = factory_cells.get();
                        for widget in [&*transient, &*bound] {
                            let (arena, id) = crate::common::detached_arena(widget);
                            GeometryCtx::new_detached(
                                &style,
                                &theme,
                                &arena,
                                id,
                                WindowRect::new(0.0, 0.0, 900.0, 700.0),
                                1.0,
                                direction,
                            )
                            .prepare_detached(widget, moved);
                        }
                        assert_eq!(
                            (
                                SignalRuntime::signal_count(),
                                SignalRuntime::computation_count()
                            ),
                            (cells.0 + factory_cells.get() - factory_before, cells.1),
                            "repeat preparation must not mint geometry ownership"
                        );
                        let moved_actual = record_measured(
                            &*transient,
                            &fixture,
                            &theme,
                            &style,
                            direction,
                            &factory_cells,
                        );
                        assert_ne!(
                            moved_actual, actual,
                            "offset control must move recorded geometry"
                        );
                        assert_eq!(
                            moved_actual,
                            record_measured(
                                &*bound,
                                &fixture,
                                &theme,
                                &style,
                                direction,
                                &factory_cells
                            )
                        );
                    }
                }
            })
        });
    });
}

#[test]
fn prepared_transient_number_matches_bound_offset_and_rtl() {
    check(
        || Box::new(openapp_widgets::number_field(Signal::new(Some(42i32)))),
        Rect::new(43.0, 61.0, 200.0, 48.0),
    );
}
#[test]
fn prepared_transient_calendar_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(openapp_widgets::calendar_view(Signal::new(
                openapp_widgets::CalendarDate::from_ymd(2026, 9, 17),
            )))
        },
        Rect::new(43.0, 61.0, 330.0, 300.0),
    );
}
#[test]
fn prepared_transient_color_picker_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(openapp_widgets::color_picker(Signal::new(
                openapp_paint::Color::rgba(80, 120, 220, 190),
            )))
        },
        Rect::new(43.0, 61.0, 240.0, 240.0),
    );
}
#[test]
fn prepared_transient_breadcrumb_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(openapp_widgets::breadcrumb(
                Signal::new(vec!["Home", "Work", "Report"]),
                |item| (*item).to_owned(),
            ))
        },
        Rect::new(43.0, 61.0, 450.0, 44.0),
    );
}
#[test]
fn prepared_transient_radio_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(
                openapp_widgets::radio_group(Signal::new(1usize))
                    .option(0, "First")
                    .option(1, "Second"),
            )
        },
        Rect::new(43.0, 61.0, 240.0, 90.0),
    );
}

#[test]
fn collection_and_menu_paint_regions_match_explicit_transient_and_bound_owners() {
    crate::common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_widget::build_arena::detached_build(|| {
                // Menu rows resolve their actions while painting, and the
                // action registry creates its per-thread revision signal on
                // the first tracked read. That signal is created once and
                // outlives every widget, so it is not paint ownership. Create
                // it here; the measured paints below then count only what
                // each widget itself mints.
                let _ = openapp_platform_services::registered_actions();
                let cases = crate::style_support::census::geometry();
                for name in [
                    "ColumnView",
                    "Tree",
                    "Menu",
                    "Menu (checked)",
                    "Menu (submenu)",
                    "MenuButton",
                    "Dropdown",
                ] {
                    let case = cases
                        .iter()
                        .find(|case| case.name == name)
                        .expect("canonical nonempty fixture");
                    for dark in [false, true] {
                        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                            let theme = Rc::new(if dark { Theme::dark() } else { Theme::light() });
                            let style = ComputedStyle::from_theme(&theme);
                            let transient = (case.build)();
                            let bound = (case.build)();
                            let allocation = Signal::new(Some(Rect::new(43.0, 61.0, 330.0, 220.0)));
                            let fixture =
                                DetachedPaintFixture::new(GeometryBinding::detached_with_theme(
                                    allocation.read_only(),
                                    Signal::new(direction).read_only(),
                                    Signal::new(Some(style.clone())).read_only(),
                                    Signal::new_shared_payload(Some(theme.clone())).read_only(),
                                    Signal::new(0).read_only(),
                                ));
                            let _binding = bound
                                .geometry()
                                .expect("actual owner declaration")
                                .bind(fixture.binding());
                            for bounds in [
                                Rect::new(43.0, 61.0, 330.0, 220.0),
                                Rect::new(67.0, 85.0, 330.0, 220.0),
                            ] {
                                allocation.set(Some(bounds));
                                SignalRuntime::settle_derived();
                                for widget in [&*transient, &*bound] {
                                    let (arena, id) = crate::common::detached_arena(widget);
                                    GeometryCtx::new_detached(
                                        &style,
                                        &theme,
                                        &arena,
                                        id,
                                        WindowRect::new(0.0, 0.0, 900.0, 700.0),
                                        1.0,
                                        direction,
                                    )
                                    .prepare_detached(widget, bounds);
                                }
                                let before = (
                                    SignalRuntime::signal_count(),
                                    SignalRuntime::computation_count(),
                                );
                                let actual =
                                    record(&*transient, &fixture, &theme, &style, direction);
                                assert_eq!(
                                    actual,
                                    record(&*bound, &fixture, &theme, &style, direction),
                                    "{name} dark={dark} {direction:?} {bounds:?}"
                                );
                                assert_eq!(
                                    (
                                        SignalRuntime::signal_count(),
                                        SignalRuntime::computation_count()
                                    ),
                                    before,
                                    "paint geometry must not mint ownership for {name}"
                                );
                            }
                        }
                    }
                }
            })
        });
    });
}

#[test]
fn decorative_row_and_avatar_match_explicit_transient_and_bound_owners() {
    crate::common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_widget::build_arena::detached_build(|| {
                for name in ["SelectableRow", "Avatar status"] {
                    let build = || -> Box<dyn Widget> {
                        match name {
                            "SelectableRow" => Box::new(
                                openapp_widgets::selectable_row(openapp_widgets::spacer_of(0.0))
                                    .selected(Signal::new(true)),
                            ),
                            _ => Box::new(
                                openapp_widgets::avatar("JS")
                                    .status(openapp_widgets::AvatarStatus::Online),
                            ),
                        }
                    };
                    for dark in [false, true] {
                        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                            let theme = Rc::new(if dark { Theme::dark() } else { Theme::light() });
                            let style = ComputedStyle::from_theme(&theme);
                            let transient = build();
                            let bound = build();
                            let allocation = Signal::new(Some(Rect::new(43.0, 61.0, 330.0, 220.0)));
                            let fixture =
                                DetachedPaintFixture::new(GeometryBinding::detached_with_theme(
                                    allocation.read_only(),
                                    Signal::new(direction).read_only(),
                                    Signal::new(Some(style.clone())).read_only(),
                                    Signal::new_shared_payload(Some(theme.clone())).read_only(),
                                    Signal::new(0).read_only(),
                                ));
                            let _binding = bound
                                .geometry()
                                .expect("actual owner declaration")
                                .bind(fixture.binding());
                            for bounds in [
                                Rect::new(43.0, 61.0, 330.0, 220.0),
                                Rect::new(67.0, 85.0, 330.0, 220.0),
                            ] {
                                allocation.set(Some(bounds));
                                SignalRuntime::settle_derived();
                                for widget in [&*transient, &*bound] {
                                    let (arena, id) = crate::common::detached_arena(widget);
                                    GeometryCtx::new_detached(
                                        &style,
                                        &theme,
                                        &arena,
                                        id,
                                        WindowRect::new(0.0, 0.0, 900.0, 700.0),
                                        1.0,
                                        direction,
                                    )
                                    .prepare_detached(widget, bounds);
                                }
                                let before = (
                                    SignalRuntime::signal_count(),
                                    SignalRuntime::computation_count(),
                                );
                                let actual =
                                    record(&*transient, &fixture, &theme, &style, direction);
                                assert_eq!(
                                    actual,
                                    record(&*bound, &fixture, &theme, &style, direction),
                                    "{name} dark={dark} {direction:?} {bounds:?}"
                                );
                                assert_eq!(
                                    (
                                        SignalRuntime::signal_count(),
                                        SignalRuntime::computation_count()
                                    ),
                                    before,
                                    "paint geometry must not mint ownership for {name}"
                                );
                            }
                        }
                    }
                }
            })
        });
    });
}
