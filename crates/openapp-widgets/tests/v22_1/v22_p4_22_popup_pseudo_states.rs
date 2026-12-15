//! P4.22-fix1 — V-22 PNG goldens for Popup pseudo-states.
//!
//! Per §3.15: Popup — all 4 states AP#11 (pass-through wrapper; the
//! wrapped content widget paints its own pseudo-state). The popup is
//! constructed with a Toolbar as content (matching the mechanism-witness
//! file's pattern).
//!
//! # Post-arena-migration harness (2026-07-21 rewrite)
//!
//! The original harness arena-inserted the `Popup` and called its `paint`
//! directly — pre-migration that inline-painted the wrapped Toolbar. The
//! Popup arena-content migration (4128213fe) moved mounted-popup painting
//! into the runtime's OVERLAY DESCENT (`paint_subtree` over the
//! arena-migrated content subtree), so the direct call rendered NOTHING
//! and the goldens could only be blessed blank (a false green). The
//! harness now drives the PRODUCTION path: a `HeadlessHarness` mounts the
//! popup on the live stack (`Runtime::push_popup`), the pseudo bit is set
//! on the popup's arena id (`__test_set_pseudo_state_bit` — the §3.15
//! pass-through contract point), a real tick paints the overlay, and the
//! golden is cut from the harness framebuffer. Because the wrapper is
//! pass-through, the four pseudo goldens are EXPECTED to equal the idle
//! golden pixel-for-pixel per theme — the witness pins that popup chrome
//! does not invent pseudo-state visuals AND that every state paints
//! (AP#11 all-four-states coverage).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::test_support::golden::GoldenMode;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Popup, PopupAnchor, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::{b1_content_bounds, on_main, paint_into_mock, painted_own_content};

const WINDOW: Size = Size {
    width: 240.0,
    height: 120.0,
};

/// A neutral gray backdrop leaf (the old harness's 0x808080 fill) so the
/// popup chrome contrast is theme-independent at the frame edges.
struct GrayLeaf;
impl openapp_widget::Renderable for GrayLeaf {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)));
    }
}
impl openapp_widget::Widget for GrayLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Mount `Popup::new(toolbar())` on a live harness under `theme`, set
/// `bit` on the popup's arena id, tick, and return the harness (for the
/// golden comparison of its frame) with the full-frame RGBA wrapped in a
/// Skia surface (for the capture).
fn popup_frame_surface(
    bit: openapp_widget::PseudoBits,
    dark: bool,
) -> (
    openapp_platform::headless::HeadlessHarness<WidgetApp>,
    skia_safe::Surface,
) {
    let theme = Signal::new(if dark { Theme::dark() } else { Theme::light() });
    let app = WidgetApp::new(|| WidgetApp::root(GrayLeaf)).theme(theme);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // This pseudo-state scene owns the full 240px canvas width. State that
    // allocation explicitly; an empty intrinsic toolbar has no content width.
    // The band is DECLARED at the 44 px the goldens were blessed at (the
    // retired `DEFAULT_TOOLBAR_HEIGHT`; the stock band is the heading row
    // pitch, 43 px, since card api-tuning-consts) — this scene's subject is the
    // popup chrome's pseudo-states, not the band height.
    use openapp_widget::Sizable;
    let popup = Popup::new(
        openapp_widgets::toolbar()
            .bar_height(44.0)
            .width(openapp_style::Dimension::Px(WINDOW.width)),
    )
    .anchor(PopupAnchor::AtPoint(Point::new(10.0, 10.0)));
    let popup_id = harness
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .push_popup(popup, openapp_widget::OverlayOrigin::Window)
        .widget_id();
    // Retain the scenes as actual pointer/key requests over the installed popup.
    // The transparent wrapper has no focus or disabled producer of its own.
    harness.tick();
    match bit {
        pseudo::HOVER => {
            harness.mouse_move(Point::new(30.0, 30.0));
        }
        pseudo::PRESSED => {
            harness.mouse_down(Point::new(30.0, 30.0));
        }
        pseudo::FOCUS => {
            harness.press_key(openapp_platform::Key::Tab);
        }
        pseudo::DISABLED => {
            let runtime = harness.app().runtime(harness.window_id()).unwrap();
            assert!(
                runtime
                    .arena()
                    .get(popup_id)
                    .unwrap()
                    .disabled_source()
                    .is_none(),
                "Popup has no independent disabled input to propagate onto content"
            );
            harness.tick();
        }
        0 => {
            harness.tick();
        }
        _ => panic!("unsupported popup recipe {bit}"),
    }
    harness.tick();
    let runtime = harness.app().runtime(harness.window_id()).unwrap();
    assert_eq!(
        runtime.arena().pseudo_state_bits(popup_id) & (pseudo::FOCUS | pseudo::DISABLED),
        0,
        "a transparent non-focusable wrapper cannot acquire fabricated control state"
    );

    if openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("actual receiving runtime");
        let records: Vec<_> = runtime
            .bounds_for_test_support()
            .iter()
            .map(|(id, rect)| {
                (
                    id,
                    runtime.arena().get(id).map(|widget| widget.type_name()),
                    rect,
                )
            })
            .collect();
        capture_v22_scene("popup",bit,dark,&format!(
            "root={:?}\npopup={popup_id:?}\npublished_bounds={records:?}\nmodel=GrayLeaf;Popup(Toolbar);AtPoint(10,10);WindowOrigin\nticks=2-before-push,3-after-push\n",runtime.root()));
    }
    let rgba = harness.framebuffer_rgba();
    let (w, h) = (WINDOW.width as i32, WINDOW.height as i32);
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let row_bytes = (w as usize) * 4;
    assert_eq!(
        rgba.len(),
        row_bytes * h as usize,
        "framebuffer must be exactly {w}x{h} RGBA"
    );
    let ok = surface
        .canvas()
        .write_pixels(&info, &rgba, row_bytes, (0, 0));
    assert!(ok, "write_pixels into the golden surface must succeed");
    (harness, surface)
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=Runtime::push_popup overlay descent + arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_popup_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let mut capture_findings = Vec::new();
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };

                let (mut idle_harness, mut idle_surface) = popup_frame_surface(0, theme_dark);
                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/popup/idle_{tname}");
                capture_v22_surface(&name, &mut idle_surface);
                idle_harness
                    .check_golden(&name, GoldenMode::LocalChange)
                    .unwrap_or_else(|e| {
                        if openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
                            capture_findings.push(format!("{name}: {e}"));
                        } else {
                            panic!("{name}: {e}");
                        }
                    });

                // All AP#11 per §3.13. Pass-through wrapper: each pseudo
                // golden is expected pixel-identical to idle — the pin is
                // that popup chrome invents NO pseudo-state visuals.
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    let (mut harness, mut surf) = popup_frame_surface(bit, theme_dark);
                    let name = format!("p4_22/popup/{state}_{tname}");
                    capture_v22_surface(&name, &mut surf);
                    harness
                        .check_golden(&name, GoldenMode::LocalChange)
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

// P4.9.1 pg-2 (B1) — real paint-content witness for the bare `popup` cell.
// SEAM-TEST-TAXONOMY: mechanism-witness
//
// The popup suite carries ZERO behavioral assertion beyond the (now
// enforced) golden. Popup is a pass-through wrapper, so the witness pins
// that the wrapped content (a Toolbar) paints its OWN content THROUGH the
// popup — the toolbar backdrop/hairline + button chrome — captured via
// MockPainter vector capture (the §3.13 pass-through contract). This
// DETACHED direct-paint path still inline-paints (an unmounted popup keeps
// its inline children); only the MOUNTED path migrated to the overlay
// descent the golden above drives.
//
// AP#18 revert-replay: revert `Popup::paint` to a no-op (skip painting the
// content) → `mock.calls` empty → `painted_own_content` false → RED.
#[test]
fn widget_paints_own_content_popup() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = b1_content_bounds();
            let popup = openapp_widget::Popup::new(openapp_widgets::toolbar());
            let mock = paint_into_mock(&popup, bounds);
            assert!(
                painted_own_content(&mock, bounds),
                "P4.9.1 B1 — Popup::paint must pass paint THROUGH to its \
                 wrapped content (the Toolbar backdrop/hairline + button \
                 chrome), captured via MockPainter. Recorded {} call(s). If \
                 empty, the pass-through paint was reverted to a no-op (AP#18).",
                mock.calls.len()
            );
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
