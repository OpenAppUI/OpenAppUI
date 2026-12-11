//! Prepared inline callback engines retain their parent's explicit paint owner.
#![cfg(all(feature = "__test-support", feature = "skia"))]
use openapp_geo::{
    space::{Committed, Local, Rect},
    Size,
};
use openapp_paint::{test_support::MockPainter, Color, Paint};
use openapp_widget::{GeometryCtx, GeometryMount, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets_testkit::EditorProbeExt as _;
use std::{cell::Cell, rc::Rc};

struct InlineHost {
    child: Box<dyn Widget>,
    prepared: Rc<Cell<usize>>,
}
impl InlineHost {
    fn allocation() -> Rect<Committed> {
        Rect::new(37.0, 53.0, 200.0, 140.0)
    }
}
impl Renderable for InlineHost {
    fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect<Committed>) {
        assert!(
            self.prepared.get() > 0,
            "real detached preparation precedes paint"
        );
        ctx.paint_explicit_allocation(self.child.as_ref(), Self::allocation());
    }
}
impl Widget for InlineHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<GeometryMount> {
        Some(GeometryMount::prepare())
    }
    fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, _: Rect<Committed>) {
        ctx.prepare_detached(self.child.as_ref(), Self::allocation());
        self.prepared.set(self.prepared.get() + 1);
    }
}
struct AllocationProbe(Box<dyn Widget>);
impl Renderable for AllocationProbe {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        assert_eq!(bounds, InlineHost::allocation());
        self.0.paint(ctx, bounds);
    }
}
impl Widget for AllocationProbe {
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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, b: Rect<Committed>) {
        self.0.prepare_geometry(ctx, b);
    }
}
fn run(build: impl FnOnce() -> Box<dyn Widget>) -> MockPainter {
    let mut rt = Runtime::new(openapp_platform::WindowId::from_raw(
        std::num::NonZeroU64::new(40903).unwrap(),
    ));
    let child = rt.scope_run(build);
    let host = InlineHost {
        child: Box::new(AllocationProbe(child)),
        prepared: Rc::new(Cell::new(0)),
    };
    let (id, _) = rt.insert_dyn_scoped(Box::new(host));
    rt.set_root(id);
    let mut painter = MockPainter::new();
    rt.tick(
        &[],
        Size {
            width: 400.0,
            height: 300.0,
        },
        &mut painter,
    );
    painter
}
#[test]
fn prepared_offset_custom_paint_and_rich_doc_callbacks_draw_in_explicit_transient_scope() {
    crate::common::on_main(|| {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let painter = run(|| {
            Box::new(openapp_widgets::custom_paint(
                Size {
                    width: 200.0,
                    height: 140.0,
                },
                move |p, size| {
                    assert_eq!(
                        size,
                        Size {
                            width: 200.0,
                            height: 140.0
                        }
                    );
                    count.set(count.get() + 1);
                    p.fill_rect(
                        Rect::<Local>::new(7.0, 11.0, 13.0, 17.0),
                        &Paint::Solid(Color::rgb(1, 2, 3)),
                    );
                },
            ))
        });
        assert_eq!(calls.get(), 1);
        assert!(!painter.calls.is_empty());
        for paged in [false, true] {
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let painter = run(|| {
                Box::new(
                    openapp_widgets::rich_doc_area()
                        .paged(paged)
                        // w7-21b: a NAMED paint-only chrome layer.
                        .chrome_layer(CountingLayer(count))
                        .workspace_style(
                            openapp_widget::SurfaceStyle::new().background(Color::rgb(7, 8, 9)),
                        ),
                )
            });
            let workspace: Vec<_> = painter
                .calls
                .iter()
                .filter_map(|call| match call {
                    openapp_paint::test_support::PaintCall::FillRect { rect, paint }
                    | openapp_paint::test_support::PaintCall::FillRrect { rect, paint, .. }
                        if matches!(paint,Paint::Solid(color) if *color==Color::rgb(7,8,9)) =>
                    {
                        Some(*rect)
                    }
                    _ => None,
                })
                .collect();
            if paged {
                assert_eq!(
                    workspace,
                    [Rect::<Committed>::new(37.0, 53.0, 200.0, 140.0)],
                    "styled workspace uses the actual explicit committed allocation"
                );
            } else {
                assert!(
                    workspace.is_empty(),
                    "paged workspace part is absent in continuous mode"
                );
            }
            assert!(calls.get() > 0, "mode {paged} must execute a real callback");
            assert!(!painter.calls.is_empty());
        }
    });
}
#[test]
fn bound_unpublished_and_foreign_fixture_callbacks_never_use_transient_owner() {
    crate::common::on_main(|| {
        for published in [false, true] {
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(|| {
                    use openapp_signals::Signal;
                    let child = openapp_widgets::custom_paint(
                        Size {
                            width: 200.0,
                            height: 140.0,
                        },
                        move |_, _| count.set(count.get() + 1),
                    );
                    let fixture = openapp_widget::DetachedPaintFixture::new(
                        openapp_widget::GeometryBinding::detached(
                            Signal::new(published.then(InlineHost::allocation)).read_only(),
                            Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                        ),
                    );
                    let _bound = child.geometry().unwrap().bind(fixture.binding());
                    Box::new(child)
                })
            }));
            assert!(
                result.is_err(),
                "bound unpublished/foreign geometry cannot become unbound transient geometry"
            );
            assert_eq!(calls.get(), 0, "wrong-owner callback never executes");
        }
    });
}
#[test]
fn unbound_callback_outside_detached_paint_is_still_rejected() {
    crate::common::on_main(|| {
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let child = rt.scope_run(|| {
            openapp_widgets::custom_paint(
                Size {
                    width: 200.0,
                    height: 140.0,
                },
                move |_, _| count.set(count.get() + 1),
            )
        });
        let host = rt.scope_run(openapp_widgets::container);
        let (id, _) = rt.insert_dyn_scoped(Box::new(host));
        rt.set_root(id);
        let mut painter = MockPainter::new();
        let arena = rt.arena();
        let theme = openapp_style::Theme::light();
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || child.paint(&mut ctx, InlineHost::allocation())
        ))
        .is_err());
        assert_eq!(calls.get(), 0);
    });
}

struct DialogAllocationProbe {
    bounds: openapp_widget::GeometryBounds,
    prepared: Rc<Cell<Option<Rect<Committed>>>>,
    painted: Rc<Cell<Option<Rect<Committed>>>>,
}
impl Renderable for DialogAllocationProbe {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        assert_eq!(
            self.prepared.get(),
            Some(bounds),
            "actual child allocation must be prepared before paint"
        );
        if let Some(frame) = ctx.detached_frame() {
            assert_eq!(
                frame.to_committed_rect(frame.local()),
                bounds,
                "the child must not inherit the parent's allocation frame"
            );
        } else {
            assert!(
                ctx.arena.get(ctx.widget_id()).is_some(),
                "mounted content must own an arena node"
            );
            assert_eq!(
                self.bounds.peek(),
                Some(bounds),
                "paint reads this child's own committed allocation"
            );
        }
        self.painted.set(Some(bounds));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(20, 40, 60)));
    }
}
impl Widget for DialogAllocationProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(100.0),
                height: input.height.unwrap_or(60.0),
            })
        }))
    }
    fn geometry(&self) -> Option<GeometryMount> {
        Some(GeometryMount::prepare().also_bounds(&self.bounds))
    }
    fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, bounds: Rect<Committed>) {
        if let Some(frame) = ctx.detached_frame() {
            assert_eq!(frame.to_committed_rect(frame.local()), bounds);
        } else {
            assert!(
                ctx.arena.get(ctx.widget_id()).is_some(),
                "preparation belongs to the registered child"
            );
            assert_eq!(self.bounds.peek(), Some(bounds));
        }
        self.prepared.set(Some(bounds));
    }
}

#[test]
fn mounted_dialog_content_prepares_and_paints_the_same_actual_child_frame() {
    crate::common::on_main(|| {
        for (x, y) in [(31.0, 47.0), (59.0, 63.0)] {
            let prepared = Rc::new(Cell::new(None));
            let painted = Rc::new(Cell::new(None));
            let dialog = openapp_widget::build_arena::paint_build(|| {
                openapp_widgets::Dialog::new(DialogAllocationProbe {
                    bounds: Default::default(),
                    prepared: prepared.clone(),
                    painted: painted.clone(),
                })
            });
            let bounds = openapp_geo::Rect::new(x, y, 240.0, 160.0);
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount_placed(
                dialog,
                bounds,
                Size {
                    width: 400.0,
                    height: 300.0,
                },
                openapp_style::Theme::light(),
            );
            let mut painter = MockPainter::new();
            openapp_widgets_testkit::paint_frame_into(probe.harness_mut(), &mut painter);
            let child = painted.get().expect("actual content must paint");
            assert_eq!(prepared.get(), Some(child));
            assert!(child.origin.x > bounds.origin.x && child.origin.y > bounds.origin.y);
            assert!(
                child.size.width > 0.0 && child.size.height > 0.0,
                "the child must have a visible allocation"
            );
            assert!(child.size.width < bounds.size.width && child.size.height < bounds.size.height);
        }
    });
}

#[test]
fn pending_dialog_never_traverses_content_and_dispatch_still_requires_authority() {
    crate::common::on_main(|| {
        let prepared = Rc::new(Cell::new(None));
        let painted = Rc::new(Cell::new(None));
        let dialog = openapp_widget::build_arena::paint_build(|| {
            openapp_widgets::Dialog::new(DialogAllocationProbe {
                bounds: Default::default(),
                prepared: prepared.clone(),
                painted: painted.clone(),
            })
        });
        let bounds = Rect::new(31.0, 47.0, 240.0, 160.0);
        let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
        let arena = openapp_widget::WidgetArena::new();
        let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        let mut painter = MockPainter::new();
        let mut ctx = fixture.context(&mut painter, id, &arena);
        let geometry = GeometryCtx::new_detached(
            &ctx.theme,
            ctx.app_theme(),
            &arena,
            id,
            openapp_geo::Rect::new(0.0, 0.0, 400.0, 300.0),
            ctx.scale_factor,
            ctx.direction,
        );
        geometry.prepare_detached(&dialog, bounds);
        assert!(
            prepared.get().is_none(),
            "own-node preparation does not visit pending content"
        );
        dialog.paint(&mut ctx, bounds);
        assert!(
            painted.get().is_none(),
            "own-node paint does not visit pending content"
        );
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ctx.dispatch_paint(&dialog, bounds)
        }));
        assert!(
            result.is_err(),
            "preparation is not authority for arbitrary direct painting"
        );
        assert!(painted.get().is_none(), "unowned child must not draw");
    });
}

fn textfield_frame_pixels(bounds: Rect<Committed>, bound: bool, owned: bool) -> Vec<u8> {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_signals::Signal;
    openapp_text::install_default_text_model_registry_factory();
    let field = openapp_widgets::text_field(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("typed field".to_string()),
    ))
    .build();
    let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    field
        .probe()
        .caret()
        .expect("real caret")
        .set_position(openapp_text::CaretPos(3));
    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = openapp_widget::WidgetArena::for_detached_paint(id, openapp_widget::pseudo::FOCUS);
    let theme = openapp_style::Theme::light();
    let style = openapp_style::ComputedStyle::from_theme(&theme);
    let native = openapp_geo::Rect::new(0.0, 0.0, 360.0, 160.0);
    let mut retained = openapp_widgets_testkit::FixtureGeometry::default();
    if bound {
        retained.publish_with_theme(
            &field,
            bounds,
            style.clone(),
            Rc::new(theme.clone()),
            openapp_geo::LayoutDirection::Ltr,
            openapp_widget::pseudo::FOCUS,
        );
    }
    let geometry = GeometryCtx::new_detached(
        &style,
        &theme,
        &arena,
        id,
        native,
        1.0,
        openapp_geo::LayoutDirection::Ltr,
    );
    geometry.prepare_detached(&field, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    let info = skia_safe::ImageInfo::new_n32_premul((360, 160), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::WHITE);
    let mut painter = build_test_painter(surface);
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
    if !owned {
        field.paint(&mut ctx, bounds);
    } else if bound {
        retained.paint_body(&mut ctx, &field);
    } else {
        let owner =
            openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
                Signal::new(Some(bounds)).read_only(),
                Signal::new(ctx.direction).read_only(),
            ));
        owner.paint_body(&mut ctx, &field);
    }
    let mut surface = drain_test_painter(painter).unwrap();
    let rgba = skia_safe::ImageInfo::new(
        (360, 160),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0; 360 * 160 * 4];
    assert!(surface.read_pixels(&rgba, &mut bytes, 360 * 4, (0, 0)));
    bytes
}

#[test]
fn textfield_transient_and_bound_paint_have_exact_same_pixels_at_each_origin() {
    crate::common::on_main(|| {
        for bounds in [
            Rect::new(0.0, 0.0, 240.0, 40.0),
            Rect::new(37.0, 53.0, 240.0, 40.0),
        ] {
            let transient = textfield_frame_pixels(bounds, false, true);
            let bound = textfield_frame_pixels(bounds, true, true);
            assert!(
                transient
                    .chunks_exact(4)
                    .any(|pixel| pixel != [255, 255, 255, 255]),
                "actual field/caret ink required"
            );
            assert!(
                transient == bound,
                "transient and bound field pixels differ at {bounds:?}"
            );
        }
    });
}

#[test]
fn prepared_textfield_still_rejects_unowned_paint() {
    crate::common::on_main(|| {
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| textfield_frame_pixels(
                Rect::new(37.0, 53.0, 240.0, 40.0),
                false,
                false
            )))
            .is_err(),
            "explicit preparation cannot authorize arbitrary direct painting"
        );
    });
}

/// w7-21b — a paint-only chrome layer that counts its paints.
struct CountingLayer(Rc<Cell<u32>>);

impl openapp_widgets::DocChromeLayer for CountingLayer {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<Rect<Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        Some(ctx.rect)
    }
    fn paint(
        &self,
        p: &mut openapp_paint::LocalPaintScope<'_>,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: Rect<Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return;
        };
        self.0.set(self.0.get() + 1);
        p.fill_rect(
            Rect::<Local>::new(2.0, 3.0, 4.0, 5.0),
            &Paint::Solid(Color::rgb(4, 5, 6)),
        );
    }
    fn begin(
        &self,
        _req: &openapp_widgets::DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: Rect<Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}
