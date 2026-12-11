//! P4.22-fix1 — V-22 PNG goldens for ChipGroup pseudo-states.
//!
//! B#27: real child nodes paint pointer states; the group remains layout-only.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Sizable, Widget};

#[allow(unused_imports)]
use crate::common;
use common::{b1_content_bounds, on_main, painted_own_content};

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) where
    W: Widget + Sizable + 'static,
{
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    // Actual child paint/state comes from the receiving mounted runtime.
    let disabled = bit & pseudo::DISABLED != 0;
    let mut runtime = openapp_widgets_testkit::strip_fixture::strip_state_runtime_built(
        move || openapp_widgets::container().disabled(disabled).body(widget),
        bit,
        app_theme,
        bounds,
        Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
        openapp_geo::space::Point::new(25.0, 24.0),
        Color::rgba(0x80, 0x80, 0x80, 0xFF),
    );
    openapp_widgets_testkit::paint_prepared_fixture(&mut runtime, painter);
}

fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + Sizable + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    paint_into(&mut painter, widget, bit, app_theme);
    drain_test_painter(painter).expect("surface")
}

// Observer-only LOOK receiver. The binding golden test remains asserting.
fn record_comparison(name: &str, surface: &mut skia_safe::Surface) {
    let Some(directory) = std::env::var_os("OPENAPP_CHIP_GROUP_LOOK") else {
        return;
    };
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/goldens")
        .join(format!("{name}.png"));
    let path = std::path::PathBuf::from(directory).join(format!("{name}.new.png"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    openapp_paint::test_support::golden::write_surface_png(surface, &path).unwrap();
    let (ow, oh, rgba_old) = openapp_paint::test_support::golden::read_png(&old).unwrap();
    let (nw, nh, rgba_new) = openapp_paint::test_support::golden::read_png(&path).unwrap();
    openapp_widgets_testkit::sheet::compare(
        openapp_widgets_testkit::sheet::Image {
            name,
            kind: openapp_widgets_testkit::sheet::ImageKind::Component,
            width: ow,
            height: oh,
            rgba: &rgba_old,
        },
        openapp_widgets_testkit::sheet::Image {
            name,
            kind: openapp_widgets_testkit::sheet::ImageKind::Component,
            width: nw,
            height: nh,
            rgba: &rgba_new,
        },
        &path.with_extension("sheet.png"),
        4,
    )
    .unwrap();
}
#[test]
fn chip_group_state_reference_capture() {
    on_main(|| {
        if !openapp_env::configured("OPENAPP_CHIP_GROUP_LOOK") {
            return;
        }
        openapp_text::test_font::install_test_font();
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let theme = if dark { Theme::dark() } else { Theme::light() };
                let mode = if dark { "dark" } else { "light" };
                for (bit, state) in [
                    (0, "idle"),
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    let group = openapp_widgets::chip_group(Signal::new(vec!["a", "b"]))
                        .chip_builder(|label| openapp_widgets::chip(*label));
                    let mut surface = paint_to_surface(group, bit, &theme);
                    record_comparison(&format!("p4_22/chip_group/{state}_{mode}"), &mut surface);
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_chip_group_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-10: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted `ctx.app_theme().is_dark()` mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let build = || {
                    openapp_widgets::ChipGroup::<&'static str>::new(Signal::new(vec!["a", "b"]))
                        .chip_builder(|s: &&'static str| openapp_widgets::chip((*s).to_string()))
                };

                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/chip_group/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W as u32, SURFACE_H as u32),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, build(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // Actual child pointer states; focus stays idle for inert chips.
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/chip_group/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, build(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}

// P4.9.1 pg-2 (B1) — real paint-content witness for the bare `chip_group`
// cell.
// SEAM-TEST-TAXONOMY: mechanism-witness
//
// The chip_group suite carries ZERO behavioral assertion beyond the (now
// enforced) golden. B1 pins that the mounted Chip children emitted their content —
// the per-chip pill rrects + chip-label glyphs — through MockPainter vector
// capture.
//
// AP#18 revert-replay: remove the mounted Chip children (early
// `return`) → `mock.calls` empty → `painted_own_content` false → RED.
#[test]
fn widget_paints_own_content_chip_group() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = b1_content_bounds();
            let group =
                openapp_widgets::ChipGroup::<&'static str>::new(Signal::new(vec!["a", "b"]))
                    .chip_builder(|s: &&'static str| openapp_widgets::chip((*s).to_string()));
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount_placed(
                group,
                openapp_geo::Rect::new(
                    bounds.origin.x,
                    bounds.origin.y,
                    bounds.size.width,
                    bounds.size.height,
                ),
                Size {
                    width: bounds.origin.x + bounds.size.width,
                    height: bounds.origin.y + bounds.size.height,
                },
                Theme::light(),
            );
            probe.harness_mut().tick_until_idle();
            let mut mock = openapp_paint::test_support::mock::MockPainter::new();
            openapp_widgets_testkit::paint_frame_into(probe.harness_mut(), &mut mock);
            assert!(
                painted_own_content(&mock, bounds),
                "P4.9.1 B1 — ChipGroup children must emit their content (the \
                 chip pill rrects + chip-label glyphs), captured via \
                 MockPainter. Recorded {} call(s). If empty, the child paint \
                 was reverted to a no-op (AP#18).",
                mock.calls.len()
            );
        });
    });
}
