//! P4.22-fix1 — V-22 PNG goldens for CommandPalette pseudo-states.
//!
//! Per §3.15: CommandPalette — all 4 states AP#11 (modal; spec silent).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

#[derive(Clone)]
struct Item {
    label: String,
}
impl std::fmt::Display for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The mounted palette's geometry and the body's actual pseudo bits, for the
/// CPU-side scene checks.
struct PaletteScene {
    host_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    controller_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    body_bounds: openapp_geo::space::Rect,
    actual_bits: openapp_widget::PseudoBits,
}

fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) -> PaletteScene
where
    W: Widget + 'static,
{
    use openapp_widget::{Sizable, Styled, WidgetApp};
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    // The declared host retains the original 10,10,200,80 allocation. The
    // palette is now installed, so its popup body uses the real 240x120 window.
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::container()
                .background(Color::rgba(0x80, 0x80, 0x80, 0xFF))
                .body(
                    openapp_widgets::column()
                        .child(openapp_widgets::spacer_of(10.0))
                        .child(
                            openapp_widgets::row()
                                .child(openapp_widgets::spacer_of(10.0))
                                .child(
                                    openapp_widgets::container()
                                        .width(200.0)
                                        .height(80.0)
                                        .body(widget),
                                ),
                        ),
                ),
        )
    })
    .theme(Signal::new(app_theme.clone()));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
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
    let window = harness.app().primary_window();
    let (body, controller_bounds, host_bounds) = {
        let runtime = harness.app().runtime(window).unwrap();
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "visible public palette must install its actual popup"
        );
        let popup_root = runtime
            .popup_stack_topmost_id()
            .expect("actual popup entry")
            .widget_id();
        let bodies = runtime
            .find(openapp_platform::query::Query::type_name("PaletteBody").in_subtree(popup_root));
        assert_eq!(
            bodies.len(),
            1,
            "exactly one body under the actual popup root, no inline fallback"
        );
        let controllers = runtime.find(openapp_platform::query::Query::type_name("CommandPalette"));
        assert_eq!(controllers.len(), 1);
        let controller = runtime
            .bounds_for_test_support()
            .get(controllers[0])
            .expect("controller allocation");
        let hosts: Vec<_> = runtime
            .find(openapp_platform::query::Query::type_name("Container"))
            .into_iter()
            .filter_map(|id| {
                let rect = runtime.bounds_for_test_support().get(id)?;
                ((rect.origin.x - 10.0).abs() < 0.01
                    && (rect.origin.y - 10.0).abs() < 0.01
                    && (rect.size.width - 200.0).abs() < 0.01
                    && (rect.size.height - 80.0).abs() < 0.01)
                    .then_some(rect)
            })
            .collect();
        assert_eq!(
            hosts.len(),
            1,
            "the original declared host allocation remains real"
        );
        (bodies[0], controller, hosts[0])
    };
    let body_bounds = harness
        .widget_bounds(body)
        .expect("installed body's actual native geometry");
    assert!(body_bounds.size.width > 0.0 && body_bounds.size.height > 0.0);
    // Pointer state belongs to the body; focus belongs to the real embedded
    // search field.
    let (recipient, produced_bit) = match bit {
        pseudo::HOVER => {
            openapp_widgets_testkit::drive::hover(&mut harness, body);
            (body, pseudo::HOVER)
        }
        pseudo::PRESSED => {
            openapp_widgets_testkit::drive::hold(&mut harness, body);
            (body, pseudo::ACTIVE)
        }
        pseudo::FOCUS => {
            // The legacy type lookup walks only the main root and misses this
            // detached popup. Its body declares exactly one real search child.
            let runtime = harness.app().runtime(window).unwrap();
            // w6-05b2-ii (F4): the body's children are the search field and
            // the results host; the field is its one FOCUSABLE child.
            let mut children = Vec::new();
            runtime.arena().get(body).unwrap().children(&mut children);
            let fields: Vec<_> = children
                .into_iter()
                .filter(|id| runtime.arena().get(*id).is_some_and(|w| w.is_focusable()))
                .collect();
            assert_eq!(
                fields.len(),
                1,
                "the installed palette has one real search field"
            );
            openapp_widgets_testkit::drive::focus(&mut harness, fields[0]);
            (fields[0], pseudo::FOCUS)
        }
        pseudo::DISABLED => (body, pseudo::DISABLED),
        0 => (body, 0),
        _ => panic!("unsupported palette state recipe {bit}"),
    };
    let actual_bits = {
        let runtime = harness.app_mut().runtime_mut(window).unwrap();
        assert_eq!(
            runtime.arena().pseudo_state_bits(recipient) & produced_bit,
            produced_bit,
            "the named input must reach its actual production recipient"
        );
        assert_eq!(
            runtime.arena().pseudo_state_bits(body) & pseudo::FOCUS,
            0,
            "a decorative palette body must never impersonate its search field's focus"
        );
        runtime.mark_root_paint_dirty_window_scoped();
        openapp_widgets_testkit::paint_prepared_fixture(&mut *runtime, painter);
        runtime.arena().pseudo_state_bits(body)
    };
    PaletteScene {
        host_bounds,
        controller_bounds,
        body_bounds,
        actual_bits,
    }
}

fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
    record_scene: bool,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    let PaletteScene {
        host_bounds,
        controller_bounds,
        body_bounds,
        actual_bits,
    } = paint_into(&mut painter, widget, bit, app_theme);
    let glyphs = painter.glyph_count_since_frame_start();
    // The en-US catalog's "Type a command…" (15) plus One/Two (6), each painted once.
    assert_eq!(
        glyphs, 21,
        "the installed body must submit its placeholder and both item labels exactly once"
    );
    let fills = painter.fill_pixel_count_since_frame_start();
    let mut surface = drain_test_painter(painter).expect("surface");
    let rgba_info = skia_safe::ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0u8; SURFACE_W as usize * SURFACE_H as usize * 4];
    assert!(surface.read_pixels(&rgba_info, &mut rgba, SURFACE_W as usize * 4, (0, 0)));
    let mut body_colors = std::collections::BTreeSet::new();
    for y in body_bounds.origin.y.max(0.0).ceil() as usize
        ..(body_bounds.origin.y + body_bounds.size.height)
            .min(SURFACE_H as f32)
            .floor() as usize
    {
        for x in body_bounds.origin.x.max(0.0).ceil() as usize
            ..(body_bounds.origin.x + body_bounds.size.width)
                .min(SURFACE_W as f32)
                .floor() as usize
        {
            let offset = (y * SURFACE_W as usize + x) * 4;
            body_colors.insert([
                rgba[offset],
                rgba[offset + 1],
                rgba[offset + 2],
                rgba[offset + 3],
            ]);
        }
    }
    assert!(
        body_colors.len() > 1,
        "actual body pixels cannot be a blank flat scrim"
    );
    if record_scene && openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
        capture_v22_scene("command_palette", bit, app_theme.is_dark(), &format!(
            "scene=mounted-public-controller-v1\nwindow={}x{}\nhost={host_bounds:?}\ncontroller={controller_bounds:?}\nbody_native={body_bounds:?}\nmodel=visible:true;items:One,Two\nticks=3\nrequested_pseudo={bit}\nactual_body_pseudo={actual_bits}\nglyph_count={glyphs}\nfill_pixel_count={fills}\nbody_distinct_rgba={}\n",
            SURFACE_W, SURFACE_H, body_colors.len()));
    }
    surface
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_command_palette_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let mut capture_findings = Vec::new();
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-11: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted chrome/ring mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let items: Signal<Vec<Item>> = Signal::new(vec![
                    Item {
                        label: "One".to_string(),
                    },
                    Item {
                        label: "Two".to_string(),
                    },
                ]);
                let visible: Signal<bool> = Signal::new(true);
                let build = |bit| {
                    openapp_widgets::command_palette(visible.clone())
                        .items(items.clone())
                        .disabled(bit == pseudo::DISABLED)
                };

                let mut idle_surface = paint_to_surface(build(0), 0, &app_theme, true);
                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/command_palette/idle_{tname}");
                capture_v22_surface(&name, &mut idle_surface);
                assert_painted_goldens(
                    &name,
                    (SURFACE_W as u32, SURFACE_H as u32),
                    GoldenMode::LocalChange,
                    |p| {
                        paint_into(p, build(0), 0, &app_theme);
                    },
                )
                .unwrap_or_else(|e| {
                    if openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
                        capture_findings.push(format!("{name}: {e}"));
                    } else {
                        panic!("{name}: {e}");
                    }
                });

                // All AP#11 per §3.11.
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    let mut surf = paint_to_surface(build(bit), bit, &app_theme, true);
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/command_palette/{state}_{tname}");
                    capture_v22_surface(&name, &mut surf);
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange,
                        |p| {
                            paint_into(p, build(bit), bit, &app_theme);
                        },
                    )
                    .unwrap_or_else(|e| {
                        if openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
                            capture_findings.push(format!("{name}: {e}"));
                        } else {
                            panic!("{name}: {e}");
                        }
                    });
                }
            }
            finish_v22_capture(&capture_findings);
        });
    });
}

// P4.9.1 pg-2 (B1): the installed public palette must paint its actual
// popup body. The shared producer asserts real ownership, 21 glyphs and
// nonuniform body ink; a controller-only scrim cannot satisfy this control.
// SEAM-TEST-TAXONOMY: mechanism-witness
// AP#18 revert-replay: remove mounted PaletteBody paint → missing glyphs/ink → RED.
#[test]
fn widget_paints_own_content_command_palette() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<Item>> = Signal::new(vec![
                Item {
                    label: "One".to_string(),
                },
                Item {
                    label: "Two".to_string(),
                },
            ]);
            let visible: Signal<bool> = Signal::new(true);
            let palette = openapp_widgets::command_palette(visible.clone()).items(items.clone());
            // The producer itself requires one actual mounted PaletteBody,
            // all 21 glyphs and nonuniform visible body ink. A controller-only
            // scrim cannot satisfy this positive-content control.
            let _surface = paint_to_surface(palette, 0, &Theme::light(), false);
        });
    });
}

// Evidence-only instrumentation. The normal test path stays fail-fast.
fn capture_v22_surface(name: &str, surface: &mut skia_safe::Surface) {
    let Some(root) = std::env::var_os("OPENAPP_V22_CAPTURE_DIR") else {
        return;
    };
    // The native unset precondition is exact; even 0 is refused.
    openapp_paint::test_support::golden::GoldenUpdate::require_unset();
    let info = skia_safe::ImageInfo::new(
        (240, 120),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut pixels = vec![0u8; 240 * 120 * 4];
    assert!(
        surface.read_pixels(&info, &mut pixels, 240 * 4, (0, 0)),
        "capture readback {name}"
    );
    let path = std::path::PathBuf::from(root).join(format!("{name}.rgba"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    use std::io::Write;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    output.write_all(&pixels).unwrap();
    drop(output);
    let stem =
        std::path::PathBuf::from(std::env::var_os("OPENAPP_V22_CAPTURE_DIR").unwrap()).join(name);
    let png_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("png"))
        .unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(png_file), 240, 120);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    drop(writer);
    let digest = |path: &std::path::Path| {
        let result = std::process::Command::new("/usr/bin/shasum")
            .arg("-a")
            .arg("256")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "hash actual candidate before comparison"
        );
        String::from_utf8(result.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_string()
    };
    let metadata = format!(
        "name={name}
width=240
height=120
scale=1
format=RGBA8888-Unpremul
reference={}
source_ref={}
source_manifest_sha256={}
raw_sha256={}
png_sha256={}
",
        std::env::var("OPENAPP_V22_REFERENCE").expect("capture reference"),
        std::env::var("OPENAPP_V22_SOURCE_REF").expect("capture source ref"),
        std::env::var("OPENAPP_V22_SOURCE_MANIFEST_SHA256").expect("capture source manifest"),
        digest(&stem.with_extension("rgba")),
        digest(&stem.with_extension("png"))
    );
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("meta.txt"))
        .unwrap()
        .write_all(metadata.as_bytes())
        .unwrap();
}
fn finish_v22_capture(findings: &[String]) {
    if let Some(root) = std::env::var_os("OPENAPP_V22_CAPTURE_DIR") {
        let family = if file!().contains("command_palette") {
            "command_palette"
        } else {
            "popup"
        };
        let path = std::path::PathBuf::from(root).join(format!("{family}-findings.txt"));
        use std::io::Write;
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        output.write_all(findings.join("\n").as_bytes()).unwrap();
    }
    assert!(
        findings.is_empty(),
        "v22 capture retained comparator failures: {findings:#?}"
    );
}

fn capture_v22_scene(family: &str, bit: openapp_widget::PseudoBits, dark: bool, metadata: &str) {
    let Some(root) = std::env::var_os("OPENAPP_V22_CAPTURE_DIR") else {
        return;
    };
    let state = if bit == 0 {
        "idle"
    } else if bit == pseudo::HOVER {
        "hover"
    } else if bit == pseudo::PRESSED {
        "pressed"
    } else if bit == pseudo::FOCUS {
        "focus"
    } else if bit == pseudo::DISABLED {
        "disabled"
    } else {
        panic!("unexpected capture bit")
    };
    let theme = if dark { "dark" } else { "light" };
    let path =
        std::path::PathBuf::from(root).join(format!("p4_22/{family}/{state}_{theme}.scene.txt"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap()
        .write_all(metadata.as_bytes())
        .unwrap();
}
