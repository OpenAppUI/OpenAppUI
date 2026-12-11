//! Regression gate: dialog radius tokens must reach mounted card chrome.
//! Runs initial and live-updated themes through Runtime.
#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Paint, Path};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{dialog, form_dialog, modal_dialog, FormError, FormField, FormFields};
use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};
struct Empty;
impl Renderable for Empty {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Empty {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl FormFields for Empty {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

use crate::surface_recorder::{silhouette_pixels, Recorder};

#[derive(Clone, Copy, Debug)]
enum Family {
    Dialog,
    ModalDialog,
    FormDialog,
}

fn probe(family: Family, radii: &[f32]) {
    let radii = radii.to_vec();
    on_main(move || {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let widget: Box<dyn Widget> = runtime.scope_run(|| -> Box<dyn Widget> {
            match family {
                Family::Dialog => Box::new(dialog(Empty)),
                // w5-62 (R1): an empty card FITS to its padding (32×32), which
                // would clamp the radius under test — the fixture declares its
                // card size through the size door.
                Family::ModalDialog => Box::new(openapp_widget::Sizable::height(
                    openapp_widget::Sizable::width(modal_dialog(Signal::new(true), Empty), 200.0),
                    160.0,
                )),
                Family::FormDialog => Box::new(form_dialog(Signal::new(true), Empty)),
            }
        });
        let (root, _) = runtime.insert_dyn_scoped(widget);
        runtime.set_root(root);
        let mut theme = Theme::light();
        let theme_signal = Signal::new(theme.clone());
        runtime.subscribe_theme(theme_signal.clone());
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        let mut failures = Vec::new();
        // Includes baseline, conspicuous custom radius, and square opt-out.
        // Collect all failures so a broken first frame cannot hide live-update debt.
        for radius in radii {
            theme.radius.xl = radius;
            theme_signal.set(theme.clone());
            SignalRuntime::flush();
            let mut painter = Recorder::default();
            runtime.paint(&mut painter);
            let fills: Vec<_> = painter
                .mock
                .calls
                .iter()
                .filter_map(|call| match call {
                    PaintCall::FillRrect {
                        rect,
                        radius,
                        paint: Paint::Solid(color),
                    } if *color == theme.surface => Some((*rect, *radius)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                fills.len(),
                1,
                "{family:?}: expected exactly one card surface; {fills:?}"
            );
            let (card, actual_radius) = fills[0];
            assert!(
                card.size.width > 48.0 && card.size.height > 48.0,
                "fixture must not clamp the custom radius: {card:?}"
            );
            assert_eq!(
                painter.silhouettes.len(),
                1,
                "{family:?}: missing/ambiguous shadow"
            );
            let expected_radius = openapp_geo::finitize_length(radius);
            if actual_radius != expected_radius {
                failures.push(format!(
                    "radius.xl={radius}: card fill radius={actual_radius}"
                ));
            }
            let expected = silhouette_pixels(&Path::rounded_rect(card, expected_radius));
            let actual = silhouette_pixels(&painter.silhouettes[0]);
            let different = actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            if different != 0 {
                failures.push(format!(
                    "radius.xl={radius}: shadow silhouette differs at {different} pixels"
                ));
            }
        }
        drop(runtime);
        SignalRuntime::flush();
        assert!(
            failures.is_empty(),
            "{family:?} token-consumption debt:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=mechanism-witness; mechanism=mounted theme radius reaches card fill and shadow silhouette, including live updates
#[test]
fn dialog_radius_token_reaches_mounted_chrome() {
    probe(
        Family::Dialog,
        &[
            Theme::light().radius.xl,
            24.0,
            0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
        ],
    );
}
#[test]
fn modal_dialog_radius_token_reaches_mounted_chrome() {
    probe(
        Family::ModalDialog,
        &[
            Theme::light().radius.xl,
            24.0,
            0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
        ],
    );
}
#[test]
fn form_dialog_radius_token_reaches_mounted_chrome() {
    probe(
        Family::FormDialog,
        &[
            Theme::light().radius.xl,
            24.0,
            0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
        ],
    );
}

// Positive control: the same mounted probes accept matching fill and shadow geometry.
#[test]
fn dialog_radius_probe_accepts_matching_geometry() {
    for family in [Family::Dialog, Family::ModalDialog, Family::FormDialog] {
        probe(family, &[12.0]);
    }
}
