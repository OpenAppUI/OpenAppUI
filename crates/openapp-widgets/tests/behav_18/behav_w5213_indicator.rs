//! W5-213: mounted stock progress pixels match the prescribed derived ink.
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{container, ProgressBar, ProgressSpinner};
use openapp_widgets_testkit::{on_main, Capture, MountSpec};

// SEAM-TEST-TAXONOMY: cell=THEME×ProgressIndicator; kind=ship-gate; mechanism=both mounted stock progress painters submit the smallest prescribed contrast-seeking ink on every ring ground, with exact native observations before/after
#[test]
fn stock_progress_pixels_follow_the_prescribed_indicator() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        let _system = openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
        let output = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/style-axes-evidence/codex-batch11/w5213-current")
            });
        let mut failures = Vec::new();
        let mut measurements = Vec::new();
        for (name, ctor) in [
            ("light", Theme::light as fn() -> Theme),
            ("dark", Theme::dark),
            ("graphite", Theme::devtools_graphite),
            ("system", Theme::system),
        ] {
            for increase in [false, true] {
                let mut prefs = AccessibilityPreferences::default();
                prefs.increase_contrast = increase;
                AccessibilityPreferences::set_system_for_test(prefs);
                let original = ctor();
                let t = original.adapted_for_accessibility(&prefs);
                let grounds = [t.background, t.surface, t.secondary];
                let pole = t.background.pole();
                let mut expected = t.primary;
                for _ in 0..64 {
                    if grounds.iter().all(|g| {
                        expected.over(*g).contrast_against(*g) >= Color::AA_GRAPHIC_CONTRAST
                    }) {
                        break;
                    }
                    expected = expected.mix(pole, 0.05).with_alpha(255);
                }
                for (ground, g) in [
                    ("background", t.background),
                    ("surface", t.surface),
                    ("secondary", t.secondary),
                ] {
                    for spinner in [false, true] {
                        let theme = original.clone();
                        let app = WidgetApp::new_once(move || {
                            let child: Box<dyn Widget> = if spinner {
                                Box::new(ProgressSpinner::new().size(40.0))
                            } else {
                                Box::new(
                                    ProgressBar::new(Signal::new(0.5))
                                        .bar_height(12.0)
                                        .width(200.0),
                                )
                            };
                            WidgetApp::root(container().background(Paint::Solid(g)).body(child))
                        })
                        .theme(Signal::new(theme));
                        let mut h = MountSpec::new(Size {
                            width: 220.0,
                            height: 48.0,
                        })
                        .capture(Capture::Unpainted)
                        .install(app);
                        h.tick();
                        let frame = h.snapshot();
                        let kind = if spinner { "spinner" } else { "bar" };
                        let stem = format!("{name}-ic{increase}-{ground}-{kind}");
                        frame.write_png(&output.join(format!("{stem}.png")));
                        if let Some(before) = std::env::var_os("OPENAPP_REFERENCE_BEFORE") {
                            let (width, height, rgba) =
                                openapp_paint::test_support::golden::read_png(
                                    &std::path::PathBuf::from(before).join(format!("{stem}.png")),
                                )
                                .unwrap();
                            openapp_widgets_testkit::sheet::compare(
                                openapp_widgets_testkit::sheet::Image {
                                    name: &stem,
                                    kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
                                    width,
                                    height,
                                    rgba: &rgba,
                                },
                                openapp_widgets_testkit::sheet::Image {
                                    name: &stem,
                                    kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
                                    width: frame.width(),
                                    height: frame.height(),
                                    rgba: frame.rgba(),
                                },
                                &output.join("review").join(format!("{stem}.png")),
                                4,
                            )
                            .unwrap();
                        }
                        let wanted = [expected.r(), expected.g(), expected.b(), 255];
                        let pixels = frame
                            .rgba()
                            .chunks_exact(4)
                            .filter(|p| *p == wanted)
                            .count();
                        measurements.push(serde_json::json!({"case":stem,"primary":[t.primary.r(),t.primary.g(),t.primary.b(),t.primary.a()],"expected":wanted,"indicator_pixels":pixels,"ground":[g.r(),g.g(),g.b(),g.a()]}));
                        if pixels == 0 {
                            failures.push(format!("{stem}: prescribed indicator {expected:?} absent from mounted native pixels"));
                        }
                    }
                }
            }
        }
        std::fs::write(
            output.join("measurements.json"),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
