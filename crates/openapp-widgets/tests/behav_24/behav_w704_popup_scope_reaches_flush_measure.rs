//! A detached popup's flush remeasure resolves the same scope as its solve.
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_platform::{query::Query, App as _};
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{OverlayOrigin, PaintCtx, Popup, Renderable, Widget, WidgetApp};
use std::{cell::RefCell, rc::Rc};

struct MeasureProbe {
    value: Signal<u32>,
    seen: Rc<RefCell<Vec<f32>>>,
}
impl Renderable for MeasureProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MeasureProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W704MeasureProbe"
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let font = theme.font_size;
        let value = self.value.clone();
        let seen = self.seen.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = {
                {
                    let _ = value.get();
                    seen.borrow_mut().push(font);
                    Size {
                        width: 80.0,
                        height: font,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}
#[derive(Clone, Copy)]
enum Case {
    Anchored,
    Window,
    Local,
    Nested,
}
fn exercise(case: Case) {
    crate::common::on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let host = Theme::light();
        let _host = openapp_style::platform_bridge::force_system_theme_for_test(host.clone());
        let mut scoped = host.clone();
        scoped.type_scale.body = 37.0;
        let spec = ThemeSpec::from(scoped);
        let app = WidgetApp::new(move || {
            WidgetApp::root(openapp_widgets::with_theme(
                spec.clone(),
                openapp_widgets::button("anchor"),
            ))
        });
        let mut h = crate::common::MountSpec::new(Size {
            width: 400.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        let window = h.window_id();
        let anchor = h
            .app()
            .runtime(window)
            .unwrap()
            .find(Query::type_name("Button"))[0];
        let value = Signal::new(0u32);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let anchor = if matches!(case, Case::Nested) {
            let first =
                Popup::new(openapp_widgets::button("nested anchor")).anchor_target(Some(anchor));
            let first = h
                .app_mut()
                .runtime_mut(window)
                .unwrap()
                .push_popup(first, OverlayOrigin::Node(anchor));
            h.tick_until_idle();
            h.app()
                .runtime(window)
                .unwrap()
                .find(Query::type_name("Button").in_subtree(first.widget_id()))[0]
        } else {
            anchor
        };
        let probe = MeasureProbe {
            value: value.clone(),
            seen: seen.clone(),
        };
        let (content, expected): (Box<dyn Widget>, f32) = if matches!(case, Case::Local) {
            let mut local = host.clone();
            local.type_scale.body = 31.0;
            (
                Box::new(openapp_widgets::with_theme(ThemeSpec::from(local), probe)),
                31.0,
            )
        } else {
            (
                Box::new(probe),
                if matches!(case, Case::Window) {
                    host.type_scale.body
                } else {
                    37.0
                },
            )
        };
        let popup = Popup::new(content).anchor_target(Some(anchor));
        let origin = if matches!(case, Case::Window) {
            OverlayOrigin::Window
        } else {
            OverlayOrigin::Node(anchor)
        };
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .push_popup(popup, origin);
        h.tick_until_idle();
        assert!(
            !seen.borrow().is_empty(),
            "the actual popup solve must measure its content"
        );
        assert!(
            seen.borrow().iter().all(|font| *font == expected),
            "initial popup solve must already use its declared recipe: {:?}",
            seen.borrow()
        );
        seen.borrow_mut().clear();
        value.set(1);
        let _ = h.app_mut().about_to_wait();
        h.tick();
        assert!(
            !seen.borrow().is_empty(),
            "the source edit must invoke the actual remeasure"
        );
        assert!(
            seen.borrow().iter().all(|font| *font == expected),
            "w7-04: flush remeasure escaped the anchor scope; window body={}, reads={:?}",
            host.type_scale.body,
            seen.borrow()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME-REACH × POPUP; kind=mechanism-witness; mechanism=the real flush remeasure follows an anchored popup's declaring scope, including every intermediate read
#[test]
fn an_anchored_popup_remeasure_reads_its_declaring_scope() {
    exercise(Case::Anchored);
}
// SEAM-TEST-TAXONOMY: cell=THEME-REACH × POPUP; kind=control; mechanism=a Window origin stops anchor-scope inheritance even when a geometric anchor target is present
#[test]
fn a_window_origin_stops_the_anchor_scope_at_the_popup_root() {
    exercise(Case::Window);
}
// SEAM-TEST-TAXONOMY: cell=THEME-REACH × POPUP; kind=control; mechanism=a scope declared inside popup content takes precedence over its anchor scope on both solve and flush reads
#[test]
fn a_nearer_popup_content_scope_wins_over_its_anchor_scope() {
    exercise(Case::Local);
}
// SEAM-TEST-TAXONOMY: cell=THEME-REACH × POPUP; kind=control; mechanism=a nested popup's flush lookup crosses both live overlay origins to the original declaring scope
#[test]
fn a_nested_popup_remeasure_crosses_each_declaring_origin() {
    exercise(Case::Nested);
}
