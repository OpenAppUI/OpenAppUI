//! Ship-gate for the **CodeArea scaffold** (code-editor tier, two-tier
//! text-surface architecture — see `openapp_widgets::code_area` module docs).
//!
//! Behavioral gates over the production widget through `HeadlessHarness`,
//! in the CoWriterOA ship-gate idiom (shared-model seam + painted-pixel
//! observation, no isolated-widget frame dumps). Coverage: paint (text,
//! gutter GLYPHS vs band, decorations w/ negative control, caret bar
//! presence + movement), virtualization (painted-line probe over a 5k
//! buffer), wheel scroll (frame changes + restores), editing (click line +
//! column resolution, typing, selection via shift-arrows and cross-line
//! drag, ⌘C/⌘V/⌘X/⌘A OS-clipboard roundtrips with save/restore).
//! Hardened per the wf_207f4ada audit: the previous gutter assert was
//! satisfiable by the band fill alone, virtualization was asserted only in
//! unit tests, decorations/caret had no pixel gate, and test y's were
//! line-height-coupled magic numbers.

use openapp_widgets_testkit::carrier_probe::CodeAreaProbe as _;

// Home/End gestures are declared off macOS; the boundary assertions stay.
#[path = "../support/boundary_input.rs"]
mod boundary_input;

use openapp_widget::Styled as _;
#[path = "../support/codearea_strip_damage.rs"]
mod strip_damage;

use std::rc::Rc;

use openapp_geo::{Platform, Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::{caret_nav_platform_for_test, code_area_shared};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The editor ground (`defaults::code_area(..).background`, the
/// `surface` role) — computed from the token, never a literal.
fn editor_bg() -> [u8; 4] {
    rgba_of(openapp_style::defaults::code_area(&openapp_style::Theme::light()).background)
}
/// The scaffold's gutter band fill (`code_area::GUTTER_BG`) — probing
/// against THIS (not the editor white) is what distinguishes "line numbers
/// render" from "the grey band painted" (audit: vacuous-gutter-assert).
fn gutter_bg() -> [u8; 4] {
    rgba_of(openapp_style::defaults::code_area(&openapp_style::Theme::light()).gutter_background)
}
/// The widget's line grid: `font_size 13 × 1.5` (deriving test y's from
/// this kills the hardcoded-y/line-height coupling the audit flagged).
const LH: f32 = 13.0 * 1.5;

/// `Color` → the harness's `[r, g, b, a]` pixel.
fn rgba_of(c: openapp_paint::Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

/// Whether the caret bar paints inside the physical region. Card `w3-04`:
/// the caret is the TEXT INK (as in every editor), so its colour no longer
/// tells it from a glyph — the caret is what the BLINK changes. The region is
/// read in the shown phase and in the hidden phase (the runtime's own blink,
/// stepped on the synthetic clock), then the caret is shown again; any pixel
/// that differs is the bar.
fn caret_in(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
) -> bool {
    fn grab(
        h: &mut HeadlessHarness<WidgetApp>,
        (x0, y0): (u32, u32),
        (x1, y1): (u32, u32),
    ) -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                out.push(h.pixel_at(x, y));
            }
        }
        out
    }
    if !caret_phase(h, true) {
        return false; // nothing caret-bearing is focused: no bar anywhere
    }
    let shown = grab(h, (x0, y0), (x1, y1));
    if !caret_phase(h, false) {
        return false;
    }
    let hidden = grab(h, (x0, y0), (x1, y1));
    caret_phase(h, true);
    shown != hidden
}

/// Advance the synthetic clock one blink phase at a time until the focused
/// caret's blink phase is `want` (a fresh edit holds the first toggle, so it
/// may take two). `false` when nothing caret-bearing is focused.
fn caret_phase(h: &mut HeadlessHarness<WidgetApp>, want: bool) -> bool {
    fn phase(h: &HeadlessHarness<WidgetApp>) -> Option<bool> {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)?
            .focused_caret_visible_for_test()
    }
    for _ in 0..8 {
        match phase(h) {
            None => return false,
            Some(v) if v == want => return true,
            Some(_) => {
                let _ = h.advance(std::time::Duration::from_millis(600));
            }
        }
    }
    phase(h) == Some(want)
}

/// Line-0-centered y for line `n`.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

/// Any pixel in the physical rect within `tol` per channel of `target`.
fn region_has_pixel_like(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
    target: [u8; 4],
    tol: u8,
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            if p.iter()
                .zip(target.iter())
                .all(|(a, b)| a.abs_diff(*b) <= tol)
            {
                return true;
            }
        }
    }
    false
}

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn harness_over(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Row of physical pixels at `y`, for frame-difference assertions.
fn strip(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Vec<[u8; 4]> {
    (0..(WIN.width as u32))
        .step_by(8)
        .map(|x| h.pixel_at(x, y))
        .collect()
}

#[test]
fn paints_text_and_gutter_over_a_5k_line_buffer() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5000)));
    let mut h = harness_over(model);

    // Glyph pixels in the text band (right of the gutter).
    assert!(
        h.region_has_non_background_pixel(120, 0, 880, 200, editor_bg(), 8),
        "text band must contain glyph pixels over the editor background"
    );
    // Line NUMBERS paint glyph ink inside the gutter — probed against the
    // gutter's own grey, so the band fill alone cannot satisfy it.
    assert!(
        h.region_has_non_background_pixel(2, 2, 30, 200, gutter_bg(), 8),
        "gutter must contain line-number glyph pixels, not just the grey band"
    );
}

/// The real Skia paragraph accounting must distinguish body text, gutter
/// numerals, and a filled background. Reverting either paragraph draw entry
/// makes its isolated positive arm report zero; no mock painter is involved.
#[test]
fn paragraph_accounting_matches_body_gutter_and_background_controls() {
    use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};

    fn counter(record: &TraceRecord, name: &str) -> u64 {
        record
            .fields
            .iter()
            .find_map(|(key, value)| match value {
                OwnedFieldValue::U64(value) if key == name => Some(*value),
                _ => None,
            })
            .unwrap_or_else(|| panic!("frame::complete must carry {name}"))
    }

    // Subscriber installation, real widget construction and Skia emission
    // share the canonical signals worker; the guard never crosses threads.
    crate::common::on_main(|| {
        for (label, text, gutter, expected) in [
            ("body only", "abc", false, 3_u64),
            ("gutter only", "", true, 1_u64),
            ("background only", "", false, 0_u64),
        ] {
            let area = code_area_shared(openapp_text::SharedTextModel::new(
                openapp_text::GapBuffer::from(text),
            ))
            .gutter(gutter)
            .font_size(13.0);
            // Bare root: unrelated labels cannot contribute paragraph glyphs.
            let mut h = {
                let app = WidgetApp::new_once(move || WidgetApp::root(area));
                openapp_widgets_testkit::MountSpec::new(WIN)
                    .unpainted()
                    .install(app)
            };
            let trace = TestSubscriber::install();
            h.tick();
            let records = trace.subscriber().records();
            let frame = records
                .iter()
                .find(|record| record.kind == TraceKind::Event && record.name == "frame::complete")
                .expect("the fresh bare-root frame must really paint, not idle-skip");
            assert_eq!(counter(frame, "glyph_count"), expected, "{label}");
            assert!(
                counter(frame, "fill_pixel_count") > 0,
                "{label}: background must paint"
            );
            assert_eq!(
                h.pixel_at(450, 300),
                editor_bg(),
                "{label}: real raster background"
            );

            if !text.is_empty() {
                assert!(
                    h.region_has_non_background_pixel(2, 2, 80, LH.ceil() as u32, editor_bg(), 8),
                    "body-only counter must accompany real text ink"
                );
            } else if gutter {
                // Exclude BOTH grounds: a single-digit gutter is narrower
                // than the 5k-buffer gutter, so crossing its edge cannot pass.
                let differs = |pixel: [u8; 4], ground: [u8; 4]| {
                    pixel.iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 8)
                };
                let mut ink = false;
                for y in 2..LH.ceil() as u32 {
                    for x in 2..48 {
                        let pixel = h.pixel_at(x, y);
                        ink |= differs(pixel, gutter_bg()) && differs(pixel, editor_bg());
                    }
                }
                assert!(
                    ink,
                    "gutter-only counter must accompany numeral ink, not either ground"
                );
            }
        }
    });
}

#[test]
fn virtualization_paints_only_the_visible_window() {
    use openapp_signals::Signal;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5000)));
    let probe: Signal<usize> = Signal::new(0);
    let area = openapp_widgets::code_area_shared(model).probe_painted_lines(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let painted = probe.get();
    // 600px viewport / 19.5px lines ≈ 31 + overscan. A non-virtualizing
    // regression paints 5000.
    assert!(
        painted > 0 && painted <= 40,
        "must paint only the visible window (~32 lines), painted {painted} of 5000"
    );
}

#[test]
fn typing_reindexes_only_the_edited_lines_not_the_buffer() {
    // The per-edit-cost gate: a keystroke must splice the line index
    // (re-scanning ~1 line), not rebuild it over the whole buffer. A
    // regression to per-keystroke `from_text` publishes 5000 here.
    use openapp_signals::Signal;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5000)));
    let probe: Signal<usize> = Signal::new(0);
    let area =
        openapp_widgets::code_area_shared(model.clone()).probe_reindexed_lines(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        probe.get(),
        5000,
        "the initial snapshot build is the one full index"
    );

    h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let reindexed = probe.get();
    assert!(
        reindexed <= 4,
        "one keystroke must reindex ~1 line, not the buffer (reindexed {reindexed} of 5000)"
    );
    assert!(
        model
            .borrow()
            .to_string()
            .lines()
            .nth(2)
            .unwrap()
            .contains('x'),
        "the edit landed"
    );

    // Backspace (a removal) and Enter (a line split) also stay incremental.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(probe.get() <= 4, "backspace must splice, not rebuild");
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        probe.get() <= 4,
        "Enter must splice (re-scanning the split lines only)"
    );
}

#[test]
fn managed_splices_stay_incremental_while_opaque_and_batched_edits_rebuild() {
    use openapp_signals::Signal;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5000)));
    let line_count = model.borrow().to_string().lines().count();
    let probe: Signal<usize> = Signal::new(0);
    let area =
        openapp_widgets::code_area_shared(model.clone()).probe_reindexed_lines(probe.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // A handle edit carries its shape → the refresh splices.
    assert!(handle.replace(0..4, "EDIT").is_ok());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        probe.get() <= 4,
        "handle.edit must splice (reindexed {})",
        probe.get()
    );
    assert!(handle.text().with(str::to_owned).starts_with("EDIT"));

    // A managed model mutation → the refresh splices, and
    // the painted frame picks up the change (the snapshot really moved).
    let before = strip(&mut h, 8);
    {
        let mut m = model.borrow_mut();
        let _ = openapp_text::TextModel::replace(
            &mut m,
            openapp_text::BytePos(0)..openapp_text::BytePos(4),
            "☃☃",
        );
    }

    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        probe.get() <= 4,
        "managed edit must splice (reindexed {})",
        probe.get()
    );
    let after = strip(&mut h, 8);
    assert_ne!(
        before, after,
        "the spliced snapshot must repaint the changed line"
    );

    // Opaque storage edits have no splice shape and rebuild safely.
    model.edit_storage(|m| {
        openapp_text::TextModel::replace(
            m,
            openapp_text::BytePos(0)..openapp_text::BytePos(3),
            "zz",
        )
        .unwrap();
    });

    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        probe.get(),
        line_count,
        "an opaque storage edit must take the full-rebuild fallback"
    );

    // Two edits before refresh require a reset rather than using stale coordinates.
    model
        .replace(openapp_text::BytePos(0)..openapp_text::BytePos(2), "X")
        .unwrap();
    model
        .replace(openapp_text::BytePos(0)..openapp_text::BytePos(1), "Y")
        .unwrap();

    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        probe.get(),
        line_count,
        "multiple unconsumed edits must fall back to the full rebuild"
    );
    assert!(handle.text().with(str::to_owned).starts_with('Y'));
}

#[test]
fn decorations_paint_a_background_highlight() {
    use openapp_signals::Signal;
    use openapp_text::{Decoration, DecorationKind};
    let deco_color = openapp_paint::Color::from_rgba_u32(0xFF00_00FF); // pure red
    let make = |decorated: bool| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
        let mut area = openapp_widgets::code_area_shared(model);
        if decorated {
            area = area.decorations(Signal::new(vec![Decoration::new(
                0..4, // "line" on line 0
                DecorationKind::Background(deco_color.into()),
            )]));
        }
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h
    };

    let mut with = make(true);
    assert!(
        region_has_pixel_like(&mut with, (30, 2), (120, 18), [0xFF, 0, 0, 0xFF], 12),
        "a Background decoration on line 0 must paint red pixels in the text band"
    );
    // Negative control: the identical undecorated widget has NO red pixel —
    // the probe can only be satisfied by the decoration path.
    let mut without = make(false);
    assert!(
        !region_has_pixel_like(&mut without, (30, 2), (120, 18), [0xFF, 0, 0, 0xFF], 12),
        "control: no red pixels without the decoration"
    );
}

#[test]
fn caret_paints_when_focused_and_moves_with_the_caret() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let mut h = harness_over(model);

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Caret bar at column 0 of line 0: just right of the gutter
    // (gutter ≈ 24px for 1-digit counts, text_x ≈ 32).
    assert!(
        caret_in(&mut h, (24, 0), (48, 20)),
        "a focused CodeArea must paint the caret bar at the line-0 start"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !caret_in(&mut h, (24, 0), (44, 20)),
        "after End the caret bar must leave the line-start region"
    );
}

#[test]
fn click_at_line_end_places_the_caret_at_the_end_column() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let mut h = harness_over(model.clone());

    // Far right of line 1 → caret at the END of line 1, not merely ON it.
    h.click_at(Point::new(800.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let text = model.borrow().to_string();
    assert_eq!(
        text.lines().nth(1).unwrap(),
        "line 1 of the demo bufferZ",
        "the x→byte hit-test must resolve the click to the end column"
    );
}

// ── slice-3 gates: CodeAreaHandle + word ops ───────────────────────────

#[test]
fn handle_set_text_and_edit_render_and_read_back() {
    let area = openapp_widgets::code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(3)),
    ));
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let before = strip(&mut h, 8);
    handle.set_text("replaced everything");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.text().with(str::to_owned), "replaced everything");
    assert_eq!(handle.caret(), 0, "set_text resets the caret");
    let after = strip(&mut h, 8);
    assert_ne!(before, after, "a handle set_text must repaint the view");

    assert!(
        handle.replace(0..8, "written").is_ok(),
        "in-bounds edit succeeds"
    );
    assert_eq!(handle.text().with(str::to_owned), "written everything");
    assert_eq!(handle.caret(), 7, "caret lands at the end of the insertion");
    assert!(
        handle.replace(500..600, "x").is_err(),
        "out-of-bounds edit is a rejected no-op"
    );
    assert_eq!(handle.text().with(str::to_owned), "written everything");
}

#[test]
fn external_mutation_plus_notify_renders_without_panicking() {
    // The wf_207f4ada CRITICAL scenario, now first-class: shrink the buffer
    // to a 2-byte multi-byte scalar UNDER a caret parked at the old end.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let area = openapp_widgets::code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    h.click_at(Point::new(800.0, line_y(2))); // caret deep in the buffer
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let full = model.borrow().to_string().len();
    {
        let mut m = model.borrow_mut();
        let _ = openapp_text::TextModel::replace(
            &mut m,
            openapp_text::BytePos(0)..openapp_text::BytePos(full),
            "é",
        );
    }

    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // paint: must refresh coherently, clamp the caret, not panic

    assert_eq!(handle.text().with(str::to_owned), "é");
    assert!(
        handle.caret() <= "é".len(),
        "caret must re-clamp onto the shrunk buffer"
    );
}

#[test]
fn alt_arrow_word_motion_and_alt_backspace_delete_words() {
    // The macOS word map (⌥ = word) on every host; the Ctrl arm off macOS is
    // witnessed in behav_46 (plat-09, linux-port lplat-09).
    caret_nav_platform_for_test(Some(Platform::MacOs));
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
    let mut h = harness_over(model.clone());

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    // "line 0 of the demo buffer" — ⌥⌫ from the end eats exactly "buffer".
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::NONE.with_alt(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().to_string().lines().next().unwrap(),
        "line 0 of the demo ",
        "⌥⌫ must delete the previous UAX-29 word"
    );

    // ⌥⇧← twice selects "demo " backwards; typing replaces it.
    for _ in 0..2 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowLeft;
                let __w606_input_1 = Modifiers::NONE.with_alt(true).with_shift(true);
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().to_string().lines().next().unwrap(),
        "line 0 of the X",
        "⌥⇧← selection must be replaced by typing"
    );
}

#[test]
fn double_click_selects_the_word_triple_click_the_line() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let area = openapp_widgets::code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Double-click over "line" at the head of line 1.
    let pos = Point::new(40.0, line_y(1));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let sel = handle.selection().expect("double-click selects a word");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "line",
        "double-click must select the UAX-29 word"
    );

    // Triple-click selects the whole line's content.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 3;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let sel = handle.selection().expect("triple-click selects the line");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "line 1 of the demo buffer"
    );
}

#[test]
fn caret_hides_while_a_selection_is_active() {
    // Live smoke: the caret bar stayed visible at the selection edge; the
    // native convention is that the selection band REPLACES the caret.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let mut h = harness_over(model);

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "precondition: bare caret paints"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // select the line
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !caret_in(&mut h, (24, 0), (899, 20)),
        "no caret bar may paint while a selection is active"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // collapse
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "collapsing the selection brings the caret back"
    );
}

#[test]
fn decorations_follow_their_text_across_edits() {
    use openapp_signals::Signal;
    use openapp_text::{Decoration, DecorationKind};
    // Live smoke: deleting bytes ABOVE `unsafe` slid its highlight onto
    // ` targe`. Decorations must remap across widget edits.
    let text = String::from("delete me\nkeep unsafe here");
    let word = text.find("unsafe").unwrap();
    let decos = Signal::new(vec![Decoration::new(
        word..word + 6,
        DecorationKind::Background(openapp_paint::Color::from_rgba_u32(0xFF00_00FF).into()),
    )]);
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text));
    let area = openapp_widgets::code_area_shared(model.clone()).decorations(decos.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Delete 4 bytes at the head of line 0 (above the decoration).
    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..4 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Delete;
                let __w606_input_1 = Modifiers::default();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let new_word = handle
        .text()
        .with(str::to_owned)
        .find("unsafe")
        .expect("word survives");
    assert_eq!(
        decos.get()[0].range,
        new_word..new_word + 6,
        "the decoration must follow 'unsafe' across the upstream deletion"
    );
    // And typing INSIDE the decorated word grows it (word stays styled).
    let sel_start = decos.get()[0].range.start;
    handle.set_caret(sel_start + 3);
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XX".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        decos.get()[0].range.len(),
        8,
        "typing inside the decorated word must keep the whole word decorated"
    );
}

#[test]
fn double_click_selects_a_word_after_an_em_dash() {
    // Live-smoke suspicion: the em-dash (3 UTF-8 bytes, 1 UTF-16 unit,
    // 1 visual column) shifting click math. The byte-unit contract is
    // pinned in openapp-text's spec_hit_test_multibyte_roundtrip; this
    // gates it END-TO-END through the widget's double-click path.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "/// Item 3 — generated demo content.",
    ));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // 'g' of "generated" sits at visual column 13; click mid-word
    // (column ~16 ≈ text_x + 16 × ~7.8px).
    let pos = Point::new(32.0 + 16.0 * 7.8, line_y(0));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let sel = handle.selection().expect("double-click selects a word");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "generated",
        "double-click after an em-dash must select the whole word, not a shifted slice"
    );
}

#[test]
fn double_click_on_the_glued_em_dash_line_selects_and_paints_the_exact_word() {
    // Live smoke round 3: on "/// Item 4 —erated demo content." (em-dash
    // GLUED to the word after an edit), double-clicking "content" showed
    // "ontent." — the whole range shifted +1. Gate both layers: the LOGICAL
    // selection text and the PAINTED band's left edge, with the click x
    // derived from shaped geometry (no column arithmetic).
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};
    let line = "/// Item 4 \u{2014}erated demo content.";
    let w = line.find("content").unwrap();
    let (x_mid, x_left) = {
        let eng = TextLayoutEngine::new();
        let style = TextStyle::plain(13.0, openapp_paint::Color::rgb(0, 0, 0))
            .with_font_family("Menlo".to_string());
        let para = eng.layout(
            line,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        (
            para.caret_rect(BytePos(w + 3)).origin.x,
            para.caret_rect(BytePos(w)).origin.x,
        )
    };

    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(line));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // text_x = gutter (1-digit ≈ 24) + PAD_X 8 = 32.
    let pos = Point::new(32.0 + x_mid + 1.0, line_y(0));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let sel = handle.selection().expect("double-click selects a word");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "content",
        "logical selection must be exactly the clicked word"
    );

    // Painted band: the leftmost selection-blue pixel must sit at the
    // word's left caret x (±2px), not one column over.
    let mut leftmost: Option<u32> = None;
    for x in 24..899u32 {
        for y in 2..18u32 {
            if is_selection_blue(h.pixel_at(x, y)) {
                leftmost = Some(x);
                break;
            }
        }
        if leftmost.is_some() {
            break;
        }
    }
    let leftmost = leftmost.expect("a selection band must paint") as f32;
    let expected = 32.0 + x_left;
    assert!(
        (leftmost - expected).abs() <= 2.0,
        "selection band left edge at x={leftmost}, expected ≈{expected} \
         (a +1-column shift indicates a rect/byte mismatch)"
    );
}

#[test]
fn double_click_selection_survives_press_release_jitter() {
    // User-reported: double-click "great" at gr|eat selected the word for a
    // split second, then a jitter MouseMove (char-drag still armed) yanked
    // the caret back to the click column — selection collapsed to "gr".
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Double-press mid-word, jitter 1px, release — the real event order.
    let press = Point::new(40.0, line_y(1));
    let jitter = Point::new(41.0, line_y(1));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = press;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: jitter,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = jitter;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let sel = handle
        .selection()
        .expect("the word selection must survive the jitter");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "line",
        "double-click + jitter must keep the WHOLE word selected"
    );
}

#[test]
fn handle_select_and_scroll_to_line_drive_the_view() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    handle.select(5..9);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.selection(), Some(5..9));

    let before = strip(&mut h, 8);
    handle.scroll_to_line(150);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = strip(&mut h, 8);
    assert_ne!(
        before, after,
        "scroll_to_line must move the painted content"
    );

    // Audit v2: a grossly out-of-range target must exercise the paint-time
    // self-healing clamp — content still renders (not a blank over-scroll).
    handle.scroll_to_line(10_000);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        h.region_has_non_background_pixel(120, 0, 880, 200, editor_bg(), 8),
        "scroll_to_line past the end must clamp and keep painting content"
    );
}

#[test]
fn ime_candidate_window_follows_the_caret() {
    // Seam #2, IME half: CodeArea registers a CaretView + caret-position
    // signal (register_drop_targets), paint publishes the widget-local
    // caret rect, and the runtime's post-paint step-7 publisher composes
    // it to window coordinates — captured here through the SAME production
    // slot `WindowHandle::set_ime_cursor_area` hangs off (the framework's
    // hunt712 idiom). Pre-adoption, the OS candidate window sat at the
    // window origin for custom widgets (CoWriterOA G18's known bug).
    use std::cell::Cell;
    let captured: Rc<Cell<Option<openapp_geo::Rect>>> = Rc::new(Cell::new(None));
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let area = openapp_widgets::code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let c = Rc::clone(&captured);
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("registered window")
            .bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                        Rc::new(move |r| c.set(Some(r)));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let _ = h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let at_start = captured
        .get()
        .expect("focused caret must publish an IME cursor area");
    assert!(
        (at_start.origin.y - 2.0 * LH).abs() < LH,
        "published rect must sit on line 2's band (y={})",
        at_start.origin.y
    );
    assert!(
        at_start.origin.x < 60.0,
        "column-0 x expected, got {}",
        at_start.origin.x
    );

    captured.set(None);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let at_end = captured
        .get()
        .expect("a caret move must re-fire the publisher");
    assert!(
        at_end.origin.x > at_start.origin.x + 100.0,
        "End must move the published rect right ({} -> {})",
        at_start.origin.x,
        at_end.origin.x
    );
}

#[test]
fn wheel_scroll_moves_the_painted_content() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5000)));
    let mut h = harness_over(model);

    let scroll = |dy: f32| UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos: Point::new(400.0, 300.0),
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::default(),
    };
    // Net-zero wheel wiggle FIRST: the overlay thumb is (correctly) visible
    // after wheel activity, so all three snapshots must share it — the
    // gate compares CONTENT restoration, not bar visibility.
    {
        let _ = h.dispatch_event(&scroll(1.0));
        h.tick()
    };
    {
        let _ = h.dispatch_event(&scroll(-1.0));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let before = strip(&mut h, 40);

    {
        let _ = h.dispatch_event(&scroll(500.0));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = strip(&mut h, 40);
    assert_ne!(
        before, after,
        "scrolling 500px must change the painted frame"
    );

    {
        let _ = h.dispatch_event(&scroll(-500.0));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let back = strip(&mut h, 40);
    assert_eq!(
        before, back,
        "scrolling back must restore the original frame"
    );
}

/// Not a gate — a debugging affordance (the CoWriterOA `framedump` idiom):
/// `cargo nextest run -E 'test(dump_code_area_frame)' --run-ignored all`
/// writes a PNG of the painted scaffold to the system temp dir.
#[test]
#[ignore = "manual frame-dump helper, not a gate"]
fn dump_code_area_frame() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);
    let path = openapp_platform::headless::dump_dir("code_area_scaffold_shipgate")
        .join("code_area_scaffold.png");
    openapp_widgets_testkit::dump(&mut h, "code_area_scaffold_shipgate/code_area_scaffold")
        .expect("scenario dump");
    eprintln!("frame dumped to {}", path.display());
}

/// the temp dir. `cargo nextest run -E 'test(dump_code_area_features)'
/// --run-ignored all`.
#[test]
#[ignore = "manual frame-dump helper, not a gate"]
fn dump_code_area_features() {
    use openapp_signals::Signal;
    use openapp_text::{Decoration, DecorationKind, UnderlineStyle};
    let tmp = openapp_platform::headless::dump_dir("code_area_scaffold_shipgate");

    // 1) Rust-ish buffer with decorations: TODO squiggles + unsafe
    //    highlight + a deprecated strikethrough.
    let mut code = String::new();
    for i in 0..300 {
        code.push_str(&format!("/// Item {i} — generated demo content.\n"));
        if i % 7 == 3 {
            code.push_str("// TODO: revisit this bound once the iterator lands.\n");
        }
        code.push_str(&format!("pub fn item_{i}(input: &str) -> usize {{\n"));
        if i % 11 == 5 {
            code.push_str("    // unsafe: demo highlight target.\n");
        }
        code.push_str(&format!("    deprecated_helper(input) + {i}\n}}\n\n"));
    }
    let mut decos = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("TODO") {
        let s = from + at;
        decos.push(Decoration::new(
            s..s + 4,
            DecorationKind::underline(
                openapp_paint::Color::rgb(0xD1, 0x24, 0x2F),
                UnderlineStyle::Squiggle,
            ),
        ));
        from = s + 4;
    }
    from = 0;
    while let Some(at) = code[from..].find("unsafe") {
        let s = from + at;
        decos.push(Decoration::new(
            s..s + 6,
            DecorationKind::Background(openapp_paint::Color::rgba(0xFF, 0xD6, 0x0A, 0x66).into()),
        ));
        from = s + 6;
    }
    from = 0;
    while let Some(at) = code[from..].find("deprecated_helper") {
        let s = from + at;
        decos.push(Decoration::new(
            s..s + 17,
            DecorationKind::Strikethrough(openapp_paint::Color::rgb(0x6E, 0x77, 0x81).into()),
        ));
        from = s + 17;
    }
    // Compact Rust-ish highlighter (the demo binary carries the full one):
    // keywords bold purple, // comments green italic, digits blue.
    let highlight = |text: &str, _: usize, _: &openapp_style::Theme| {
        use openapp_text::{HighlightSpan, ResolvedRunStyle};
        const KW: &[&str] = &["pub", "fn", "let", "use", "return", "unsafe"];
        let mut spans = Vec::new();
        // The line's comments, as the one lexer (`xtask::walk`) finds them (a
        // line that does not lex — an open string or block — gets none).
        for comment in xtask::walk::lex(text)
            .iter()
            .flat_map(|lexed| lexed.comments())
        {
            spans.push(HighlightSpan::new(
                comment.range,
                ResolvedRunStyle::default()
                    .with_color(Some(openapp_paint::Color::rgb(0x2E, 0x7D, 0x32)))
                    .with_italic(true),
            ));
        }
        for kw in KW {
            let mut from = 0;
            while let Some(at) = text[from..].find(kw) {
                let s = from + at;
                spans.push(HighlightSpan::new(
                    s..s + kw.len(),
                    ResolvedRunStyle::default()
                        .with_color(Some(openapp_paint::Color::rgb(0x8E, 0x2E, 0xB8)))
                        .with_bold(true),
                ));
                from = s + kw.len();
            }
        }
        spans
    };
    let area = openapp_widgets::code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(code),
    ))
    .decorations(Signal::new(decos))
    .highlighter(highlight);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(&mut h, "code_area_scaffold_shipgate/codearea_1_decorations")
        .expect("scenario dump");

    // 2) Selection + caret: select most of line 2 on a plain buffer.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(40)));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(&mut h, "code_area_scaffold_shipgate/codearea_2_selection")
        .expect("scenario dump");

    // 3) H-scrolled long line: End on a long line, gutter pinned.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(format!(
        "{}\n{}",
        long_line_buffer(),
        buffer(30)
    )));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(&mut h, "code_area_scaffold_shipgate/codearea_3_hscroll")
        .expect("scenario dump");

    // 4) Deep scroll: line ~2480 of 5000 (4-digit gutter).
    let area = openapp_widgets::code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(5000)),
    ));
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.scroll_to_line(2480);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(&mut h, "code_area_scaffold_shipgate/codearea_4_deep_scroll")
        .expect("scenario dump");

    eprintln!("feature frames dumped to {}", tmp.display());
}

// ── slice-2 event helpers ──────────────────────────────────────────────

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

fn cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

// w5-198: the local `caret_to_line_start` (click on the line, Home) is gone — callers use the harness's `click_at` + `press_key`.

#[test]
fn shift_arrows_select_and_typing_replaces_the_selection() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..4 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let text = model.borrow().to_string();
    assert_eq!(
        text.lines().next().unwrap(),
        "Q 0 of the demo buffer",
        "shift+→×4 must select the 4 bytes 'line'; typing must replace exactly them"
    );
}

/// A pixel that can ONLY be the selection band: light blue — much bluer
/// than red/green (excludes white/greys/glyph antialiasing), with high
/// green (excludes the deep-blue caret bar, g≈105).
fn is_selection_blue(p: [u8; 4]) -> bool {
    p[2] > 235 && p[2] as i16 - p[0] as i16 > 20 && p[1] > 205
}

fn region_has_selection_blue(h: &mut HeadlessHarness<WidgetApp>, y0: u32, y1: u32) -> bool {
    (y0..y1).any(|y| {
        (24..880)
            .step_by(2)
            .any(|x| is_selection_blue(h.pixel_at(x, y)))
    })
}

#[test]
fn selection_paints_the_selection_color_not_just_any_change() {
    // Audit v2: the previous strip-diff was satisfiable by the caret bar
    // relocating alone. This gate demands the SELECTION color itself, with
    // a plain-End negative control.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // caret moves, NO selection
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !region_has_selection_blue(&mut h, 0, 19),
        "control: caret motion alone must not produce selection-colored pixels"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // select the whole line
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        region_has_selection_blue(&mut h, 0, 19),
        "shift+Home must paint the selection band in the selection color"
    );
}

#[test]
fn ime_commit_inserts_at_the_caret_and_replaces_a_selection() {
    // Audit v2: the ImeCommit arm (the ONLY route for CJK + dead-key
    // accents) had no gate — a regression to Ignored shipped silently.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
    let mut h = harness_over(model.clone());

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "é".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().to_string().lines().next().unwrap(),
        "éline 0 of the demo buffer",
        "ImeCommit must insert committed text at the caret"
    );

    // From line start, select "éline" (5 shift-rights = é l i n e) and
    // commit over it.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "字".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().to_string().lines().next().unwrap(),
        "字 0 of the demo buffer",
        "ImeCommit must replace a live selection"
    );
}

#[test]
fn unclamped_handle_selection_consumed_by_cmd_c_is_total() {
    // Audit v2 CRITICAL: handle.select defers clamping to the next paint;
    // ⌘C/⌘X in the same event burst consumed it unclamped → panic. Now
    // selected_text refreshes + slices defensively.
    with_mock_backend(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
        let area = openapp_widgets::code_area_shared(model);
        let handle = area.handle();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.click_at(Point::new(60.0, line_y(0))); // focus
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        handle.select(0..999_999); // grossly out of bounds
                                   // NO tick — ⌘C lands before any paint could clamp.
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("c".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        let copied = Clipboard::get_text().unwrap_or_default();
        assert_eq!(
            copied,
            handle.text().with(str::to_owned),
            "⌘C on an unclamped whole-buffer selection must copy the clamped buffer, not panic"
        );
    })
}

#[test]
fn word_op_boundary_cases() {
    // The macOS word map (⌥ = word) on every host; the Ctrl arm off macOS is
    // witnessed in behav_46 (plat-09, linux-port lplat-09).
    caret_nav_platform_for_test(Some(Platform::MacOs));
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
    let area = openapp_widgets::code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // ⌥⌫ at line START deletes just the newline — the lines join.
    let _ = h.click_at(Point::new(60.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::NONE.with_alt(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned).lines().count(),
        1,
        "⌥⌫ at line start joins the lines"
    );

    // Multibyte word ops through the handle.
    handle.set_text("héllo wörld");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_caret("héllo wörld".len());
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::NONE.with_alt(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "héllo ",
        "⌥⌫ deletes a multibyte word"
    );

    handle.set_caret(0);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Delete;
            let __w606_input_1 = Modifiers::NONE.with_alt(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        " ",
        "⌥Del deletes the next word forward"
    );

    // Double-click on an EMPTY line: no panic, no phantom selection.
    handle.set_text("a\n\nb");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let pos = Point::new(40.0, line_y(1));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        None,
        "double-click on an empty line selects nothing"
    );
}

// ── slice-4 gates: undo/redo + horizontal scroll ───────────────────────

#[test]
fn cmd_z_undoes_and_shift_cmd_z_redoes_over_edit_history() {
    use openapp_text::EditHistory;
    let model =
        openapp_text::SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::from("base")));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    h.click_at(Point::new(800.0, line_y(0))); // focus, caret at end
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XYZ".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.text().with(str::to_owned), "baseXYZ");

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "base",
        "⌘Z must undo the insertion"
    );
    // Audit v3: text-only asserts masked undo teleporting the caret to
    // byte 0 (the caret-unaware `replace` recorded a sentinel CaretPos(0)).
    assert_eq!(
        handle.caret(),
        4,
        "⌘Z must restore the PRE-edit caret, not byte 0"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary().with_shift(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "baseXYZ",
        "⇧⌘Z must redo it"
    );
    assert_eq!(handle.caret(), 7, "⇧⌘Z must restore the POST-edit caret");
}

#[test]
fn cmd_z_on_a_plain_string_model_is_a_quiet_noop() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(800.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after_type = model.borrow().to_string();
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        after_type,
        "⌘Z on a non-EditHistory model must change nothing (and not panic)"
    );
}

/// A single very long line (well past the 900px window at ~7.8px/char).
fn long_line_buffer() -> String {
    let mut s = (0..40).map(|i| format!("word{i} ")).collect::<String>();
    s.push_str("SENTINEL_END");
    s
}

#[test]
fn caret_follow_scrolls_horizontally_so_end_stays_visible() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long_line_buffer()));
    let mut h = harness_over(model);

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (48, 20)),
        "precondition: caret bar visible at line start"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // caret-follow sets scroll_x; paint self-heals the clamp
       // The caret must be somewhere in the viewport after End — on an
       // unscrolled view its x (~2000px) would be clipped out entirely.
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "End on a long line must h-scroll so the caret stays visible"
    );
}

#[test]
fn wheel_delta_x_scrolls_text_but_the_gutter_stays_pinned() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long_line_buffer()));
    let mut h = harness_over(model);

    // Learn the width bound (one paint), then wheel right.
    let gutter_before: Vec<[u8; 4]> = (0..22).map(|x| h.pixel_at(x, 9)).collect();
    let text_before = strip(&mut h, 9);
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(400.0, 9.0),
            delta_x: 300.0,
            delta_y: 0.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let text_after = strip(&mut h, 9);
    assert_ne!(
        text_before, text_after,
        "wheel delta_x must scroll the text band"
    );
    let gutter_after: Vec<[u8; 4]> = (0..22).map(|x| h.pixel_at(x, 9)).collect();
    assert_eq!(
        gutter_before, gutter_after,
        "the gutter must stay pinned under h-scroll"
    );
}

#[test]
fn click_after_h_scroll_maps_to_the_scrolled_column() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long_line_buffer()));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Scroll right, then click at the LEFT edge of the text band: the
    // caret must land deep in the line, not at byte 0.
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(400.0, 9.0),
            delta_x: 400.0,
            delta_y: 0.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(34.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // scroll_x 400 + click ~2px into the band ≈ 402px / ~7.8px-per-Menlo-13
    // glyph ≈ byte 51. A generous-but-honest window (audit v3: `> 20` was
    // satisfiable by mappings off by half the line).
    assert!(
        (40..=70).contains(&handle.caret()),
        "the x→byte hit-test must map through scroll_x (caret at byte {}, expected ≈51)",
        handle.caret()
    );

    // A click IN THE GUTTER of the h-scrolled view addresses the LINE:
    // caret to its start, not a scroll_x-offset column.
    h.click_at(Point::new(10.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        0,
        "a gutter click must place the caret at line start"
    );
}

#[test]
fn typing_at_the_end_of_a_long_line_keeps_the_view_scrolled() {
    // Audit v3: THE clamp-reorder regression (self-heal before the text
    // loop re-learns widths would snap every keystroke to column 0) had no
    // gate. Type at the scrolled end; the caret must stay visible and the
    // view scrolled.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long_line_buffer()));
    let mut h = harness_over(model.clone());

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for ch in ["a", "b", "c"] {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        }; // paint between keystrokes — each resets + relearns seen_max_w
    }
    assert!(model.borrow().to_string().ends_with("SENTINEL_ENDabc"));
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "after typing at a long line's end the caret must STILL be visible \
         (a pre-loop clamp would have snapped the view to column 0, \
         clipping the end-of-line caret out of the viewport)"
    );
}

#[test]
fn shrinking_the_buffer_self_heals_scroll_x_home() {
    // Audit v3: the reset→relearn→self-heal path had no shrink coverage.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long_line_buffer()));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    h.click_at(Point::new(800.0, line_y(0)));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // scrolled far right

    handle.set_text("short");
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // reset + relearn + self-heal converge
       // The short buffer fits: the view must be back at column 0 — its text
       // paints at the band's left edge.
    assert!(
        h.region_has_non_background_pixel(26, 0, 120, 20, editor_bg(), 8),
        "after shrinking the buffer, scroll_x must self-heal to 0 (text visible at the left edge)"
    );
}

#[test]
fn selection_paints_over_a_background_decoration() {
    use openapp_signals::Signal;
    use openapp_text::{Decoration, DecorationKind};
    // Audit v2: the bg-deco → selection → glyphs layering was unverified
    // when both are present. Selection (semi-transparent blue) OVER the
    // red deco must blend: pure red disappears from the range.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(2)));
    let area =
        openapp_widgets::code_area_shared(model).decorations(Signal::new(vec![Decoration::new(
            0..4,
            DecorationKind::Background(openapp_paint::Color::from_rgba_u32(0xFF00_00FF).into()),
        )]));
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        region_has_pixel_like(&mut h, (30, 2), (120, 18), [0xFF, 0, 0, 0xFF], 12),
        "precondition: the red decoration paints before any selection"
    );

    handle.select(0..4);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !region_has_pixel_like(&mut h, (30, 2), (120, 18), [0xFF, 0, 0, 0xFF], 12),
        "the selection band must paint OVER the decoration (pure red blended away)"
    );
}

#[test]
fn cmd_c_copies_and_cmd_v_pastes_through_the_clipboard() {
    // Mock backend (__test-mock-os): the REAL pasteboard is machine-global,
    // and nextest runs sibling clipboard tests in parallel processes — a
    // save/restore dance still races (observed live: a concurrent test's
    // write landed between this test's ⌘C and ⌘V). The per-thread mock is
    // the sanctioned isolation (same pattern as text_field_default_menu).
    with_mock_backend(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
        let mut h = harness_over(model.clone());

        let _ = h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Home);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for _ in 0..4 {
            {
                let _ = h.dispatch_event(&{
                    let __w606_input_0 = Key::ArrowRight;
                    let __w606_input_1 = shift();
                    let k: Key = __w606_input_0;
                    let modifiers: Modifiers = __w606_input_1;
                    boundary_input::boundary_event(k, modifiers)
                });
                h.tick()
            };
        }
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("c".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some("line"),
            "⌘C must write the selection to the clipboard"
        );

        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::End;
                let __w606_input_1 = Modifiers::default();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("v".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            model.borrow().to_string().lines().next().unwrap(),
            "line 0 of the demo bufferline",
            "⌘V must insert the clipboard at the caret"
        );
    })
}

#[test]
fn drag_across_lines_selects_and_backspace_merges_them() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let mut h = harness_over(model.clone());

    // Press at the far right of line 0 (caret → line end), drag to the far
    // right of line 1, release: selection spans the newline.
    let down = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(800.0, line_y(0)),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    {
        let _ = h.dispatch_event(&down);
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(800.0, line_y(1)),
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(800.0, line_y(1)),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let text = model.borrow().to_string();
    assert_eq!(
        text.lines().count(),
        2,
        "deleting a cross-line selection must merge the lines; text: {text:?}"
    );
    assert_eq!(text.lines().next().unwrap(), "line 0 of the demo buffer");
}

#[test]
fn cmd_a_then_cmd_x_cuts_the_whole_buffer() {
    with_mock_backend(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
        let all = model.borrow().to_string();
        let mut h = harness_over(model.clone());

        h.click_at(Point::new(60.0, line_y(0))); // focus
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("a".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("x".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            model.borrow().to_string(),
            "",
            "⌘A + ⌘X must empty the buffer"
        );
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some(all.as_str()),
            "the cut text must land on the clipboard"
        );
    })
}

#[test]
fn click_places_the_caret_and_typing_mutates_the_model_there() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model.clone());

    // Click at the left edge of the text band on the THIRD line
    // (line_height = 13 * 1.5 = 19.5 → y ≈ 2.5 * 19.5).
    h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XYZ".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let text = model.borrow().to_string();
    let line2 = text.lines().nth(2).unwrap_or_default().to_string();
    assert!(
        line2.contains("XYZ"),
        "typed text must land on the clicked line; line 2 was: {line2:?}"
    );
    assert!(
        text.lines().nth(1).is_none_or(|l| !l.contains("XYZ")),
        "typed text must not leak onto other lines"
    );
}

// ── syntax-highlighting gates ──────────────────────────────────────────

/// Token color used by the gates' highlighter — loud and absent from the
/// scaffold palette, so a pixel probe for it is unambiguous.
const TOKEN_MAGENTA: [u8; 4] = [0xE0, 0x10, 0xA0, 0xFF];

#[test]
fn highlighter_paints_token_colors_with_negative_control() {
    use openapp_text::{HighlightSpan, ResolvedRunStyle};
    let line = "keyword rest of the line";

    // Negative control first: WITHOUT a highlighter, no magenta anywhere.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(line));
    let mut h = harness_over(model);
    assert!(
        !region_has_pixel_like(&mut h, (0, 0), (880, 40), TOKEN_MAGENTA, 24),
        "control: the token color must not appear without a highlighter"
    );
    drop(h);

    // With a highlighter coloring "keyword": magenta glyph ink paints.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(line));
    let area = openapp_widgets::code_area_shared(model).highlighter(|text, _, _| {
        match text.find("keyword") {
            Some(at) => vec![HighlightSpan::new(
                at..at + "keyword".len(),
                ResolvedRunStyle::default()
                    .with_color(Some(openapp_paint::Color::rgb(0xE0, 0x10, 0xA0))),
            )],
            None => vec![],
        }
    });
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        region_has_pixel_like(&mut h, (0, 0), (880, 40), TOKEN_MAGENTA, 24),
        "the highlighted token must paint glyph ink in the token color"
    );
}

#[test]
fn highlighter_metric_changing_tokens_do_not_drift_click_geometry() {
    // THE coherence gate: a metric-changing token means the plain and
    // highlighted shapings disagree on glyph advances. If any geometry
    // path (here the click→byte hit-test) shaped WITHOUT the spans while
    // paint shaped WITH them, a click computed from the true (highlighted)
    // geometry would resolve to a shifted byte. The metric change is a
    // per-run SIZE override (not bold: the widget font is Menlo, a
    // monospace face whose Bold advances are identical — bold cannot
    // drift a monospace editor). Guard the gate against a fake pass: the
    // two shapings must measurably disagree.
    use openapp_text::{BytePos, HighlightSpan, LineShapeCache, ResolvedRunStyle, TextStyle};
    let line = "pub fn generated_demo(input: &str) -> usize";
    let w = line.find("input").unwrap();
    let big_head = |text: &str, _: usize, _: &openapp_style::Theme| {
        // Oversize the leading "pub fn" — every later byte's x shifts.
        vec![HighlightSpan::new(
            0..6.min(text.len()),
            ResolvedRunStyle::default().with_size(Some(20.0)),
        )]
    };

    let style = TextStyle::plain(13.0, openapp_paint::Color::rgb(0, 0, 0))
        .with_font_family("Menlo".to_string());
    let (x_mid_big, x_mid_plain) = {
        let mut cache = LineShapeCache::new(8);
        let spans = big_head(line, 0, &openapp_style::Theme::light());
        let big = cache.shape_highlighted(line, &spans, &style, openapp_geo::LayoutDirection::Ltr);
        let plain = cache.shape(line, &style, openapp_geo::LayoutDirection::Ltr);
        (
            big.caret_rect(BytePos(w + 3)).origin.x,
            plain.caret_rect(BytePos(w + 3)).origin.x,
        )
    };
    assert!(
        (x_mid_big - x_mid_plain).abs() > 1.0,
        "gate self-check: the size override must change advances (big \
         {x_mid_big} vs plain {x_mid_plain}) or this gate can't detect drift"
    );

    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(line));
    let area = openapp_widgets::code_area_shared(model).highlighter(big_head);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Double-click mid-"input" at the HIGHLIGHTED-shaping x.
    // text_x = 24 + 8 (1-digit gutter).
    let pos = Point::new(32.0 + x_mid_big + 1.0, line_y(0));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let sel = handle.selection().expect("double-click selects a word");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "input",
        "click→byte must resolve against the HIGHLIGHTED shaping; a shifted \
         word means a geometry path shaped without the spans"
    );
}

// ── seam #4 gates: line-granular damage ────────────────────────────────

/// The last paint's damage rects (window-LOGICAL) — the seam-#4 observable
/// (the `behav_caret_move_damages_only_sliver` idiom).
fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<openapp_geo::Rect> {
    use openapp_platform::WindowId;
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

#[test]
fn typing_damages_only_the_edited_line_band() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model);
    // Focus + caret on line 10. The click's focus transition repaints the
    // whole widget; settle so the probe frame is the keystroke's own.
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "the keystroke frame must damage something"
    );
    // The edit band is line 10 ± one line of overscan (plus the caret
    // sliver, which lies inside it). Whole-widget damage = regression.
    let band_top = 9.0 * LH;
    let band_bot = 12.0 * LH;
    for r in &rects {
        assert!(
            r.size.height <= 4.0 * LH,
            "damage rect {r:?} is {} px tall — typing regressed toward whole-widget damage",
            r.size.height
        );
        assert!(
            r.origin.y >= band_top - 2.0 && r.origin.y + r.size.height <= band_bot + 2.0,
            "damage rect {r:?} lies outside the edited line-10 band"
        );
    }
}

#[test]
fn newline_extends_the_damage_band_to_the_widget_bottom() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let (mut h, handle) = strip_damage::harness_with_handle(model, WIN);
    // Split LOW in the viewport: a to-bottom band from a top line covers
    // >80% of the window area, and the DamageSet's threshold correctly
    // promotes that to a full repaint (observed: a line-5 split produced
    // the full-window rect). Line 20's band (~38% of the window) stays
    // partial, which is what this gate pins.
    h.click_at(Point::new(60.0, line_y(20)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    strip_damage::isolate_keyboard_damage(&mut h, &handle);

    let before_strip_edit = strip_damage::before(&mut h);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(!rects.is_empty(), "the Enter frame must damage something");
    // A line split shifts every following line: some rect must reach the
    // widget bottom, and none may reach above the split line's band.
    let deepest = rects
        .iter()
        .map(|r| r.origin.y + r.size.height)
        .fold(0.0f32, f32::max);
    assert!(
        deepest >= WIN.height - 2.0,
        "a line split must damage to the widget bottom (deepest rect edge {deepest})"
    );
    // A visible runtime scrollbar also changes its thumb; only its actual
    // strips are allowed.
    strip_damage::verify(&mut h, before_strip_edit, &rects, 19.0 * LH - 2.0);
}

#[test]
fn caret_arrow_damages_only_a_sliver() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let (mut h, handle) = strip_damage::harness_with_handle(model, WIN);
    h.click_at(Point::new(60.0, line_y(3)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    strip_damage::isolate_keyboard_damage(&mut h, &handle);

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "an arrow move must damage the caret sliver"
    );
    for r in &rects {
        assert!(
            r.size.width <= 60.0 && r.size.height <= 2.0 * LH,
            "damage rect {r:?} is no caret sliver — arrows regressed toward \
             whole-widget damage"
        );
    }
}

#[test]
fn partial_frames_render_the_edit_and_preserve_distant_lines() {
    // End-to-end pixel proof that the narrowed band both PAINTS the edit
    // and leaves distant lines' pixels byte-identical (no stale ink, no
    // spurious repaint).
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let line0_before = strip(&mut h, (0.5 * LH) as u32);
    let line10_before = strip(&mut h, (10.5 * LH) as u32);

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "W".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        line0_before,
        strip(&mut h, (0.5 * LH) as u32),
        "a line-10 edit must leave line 0's pixels untouched"
    );
    assert_ne!(
        line10_before,
        strip(&mut h, (10.5 * LH) as u32),
        "the edited line must actually repaint under the narrow band"
    );
    assert!(
        model.borrow().to_string().contains('W'),
        "the edit must land in the model"
    );
}

#[test]
fn typing_paints_only_the_damaged_lines_probe() {
    // The paint-side half of seam #4: the walk narrows to the damage band,
    // so the painted-lines probe drops from the visible window (~31) to
    // the band (≤ ~5) on a keystroke frame.
    use openapp_signals::Signal;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let probe: Signal<usize> = Signal::new(0);
    let area = openapp_widgets::code_area_shared(model).probe_painted_lines(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Control BEFORE focus exists: the initial all-dirty frames paint the
    // whole visible window, and no blink timer runs unfocused (once
    // focused, blink fires paint caret-sliver frames that also narrow the
    // probe — which is seam #4 working, not a control).
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let full = probe.peek();
    assert!(
        full > 20,
        "control: a full frame paints the visible window (got {full})"
    );

    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    let narrowed = probe.peek();
    assert!(
        (1..=6).contains(&narrowed),
        "a keystroke frame must shape/paint only the edited band, painted {narrowed}"
    );
}

#[test]
fn programmatic_select_then_collapse_erases_the_highlight() {
    // Audit (damage slice): `refresh_selection_cache` was reachable only
    // from the post-dispatch tail, so a PROGRAMMATIC `handle.select()`
    // painted the highlight while the `CaretView::selection_rect` resolver
    // still reported the stale rect — the runtime's end-of-paint
    // `last_selection_rect` snapshot under-covered it, and the next
    // collapse's `damage_selection` erased nothing (ghost highlight).
    // Paint now recomputes the cache on full-walk frames.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let area = openapp_widgets::code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Focus without creating an event-driven selection.
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Programmatic multi-line selection (a find-result / go-to-symbol
    // highlight): full_damage repaints it, but no dispatch tail runs.
    let start = model
        .borrow()
        .to_string()
        .lines()
        .take(3)
        .map(|l| l.len() + 1)
        .sum::<usize>();
    let end = start
        + model.borrow().to_string()[start..]
            .lines()
            .take(3)
            .map(|l| l.len() + 1)
            .sum::<usize>();
    handle.select(start..end);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let band = (3.5 * LH) as u32..(5.5 * LH) as u32;
    assert!(
        region_has_selection_blue(&mut h, band.start, band.end),
        "handle.select must paint the selection band"
    );

    // Collapse via a real key event — the drain must erase lines 3..6.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        None,
        "ArrowLeft must collapse the programmatic selection"
    );
    assert!(
        !region_has_selection_blue(&mut h, band.start, band.end),
        "collapsing a programmatic selection must erase the highlight (ghost ink)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Keyboard completeness: ⌘-arrows, PageUp/Down, block indent/outdent,
// Enter auto-indent.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn cmd_arrows_jump_line_and_document_extents() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(30)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(5)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // line end
    let line5_end: usize = model
        .borrow()
        .to_string()
        .lines()
        .take(6)
        .map(|l| l.len() + 1)
        .sum::<usize>()
        - 1;
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "E".into() }.build(),
        );
        h.tick()
    };
    assert!(
        model
            .borrow()
            .to_string()
            .lines()
            .nth(5)
            .unwrap()
            .ends_with('E'),
        "⌘→ must land at line end (byte {line5_end})"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // doc start
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "S".into() }.build(),
        );
        h.tick()
    };
    assert!(
        model.borrow().to_string().starts_with('S'),
        "⌘↑ must land at document start"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // doc end
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    assert!(
        model.borrow().to_string().ends_with('Z'),
        "⌘↓ must land at document end"
    );
}

#[test]
fn shift_cmd_left_extends_to_line_start() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());
    h.dispatch_event(&{
        let __w606_input_0 = Key::End;
        let __w606_input_1 = Modifiers::default();
        let k: Key = __w606_input_0;
        let modifiers: Modifiers = __w606_input_1;
        boundary_input::boundary_event(k, modifiers)
    });
    h.click_at(Point::new(60.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let __w606_input_1 = Modifiers::NONE.with_accelerator(true).with_shift(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    assert_eq!(
        model.borrow().to_string().lines().nth(1).unwrap(),
        "X",
        "⇧⌘← selects to line start; typing replaces the whole line"
    );
}

#[test]
fn page_down_and_up_stride_the_viewport() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // 600px / 19.5 lh ⇒ 30-line stride.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "@".into() }.build(),
        );
        h.tick()
    };
    let hit_line = model
        .borrow()
        .to_string()
        .lines()
        .position(|l| l.contains('@'))
        .unwrap();
    assert!(
        (25..=35).contains(&hit_line),
        "PageDown must stride ~one viewport of lines, landed on {hit_line}"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageUp;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "%".into() }.build(),
        );
        h.tick()
    };
    assert!(
        model
            .borrow()
            .to_string()
            .lines()
            .next()
            .unwrap()
            .contains('%'),
        "PageUp from one page down must return to line 0"
    );
}

#[test]
fn multi_line_tab_indents_block_and_shift_tab_outdents() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "aaa\nbbb\nccc".to_string(),
    ));
    let area = code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.select(1..6); // spans lines 0-1
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    assert_eq!(
        &*model.borrow(),
        "    aaa\n    bbb\nccc",
        "Tab on a multi-line selection block-indents, not replaces"
    );
    let sel = handle.selection().expect("block re-selected after indent");
    assert_eq!(sel, 0..15, "selection covers the indented block");

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    assert_eq!(
        &*model.borrow(),
        "aaa\nbbb\nccc",
        "⇧Tab outdents the block back"
    );
}

#[test]
fn shift_tab_on_unindented_caret_line_stays_ignored_for_focus_escape() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("plain".to_string()));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(30.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // The WIDGET must Ignore (nothing to outdent) so the runtime's
    // reverse focus-traversal consumes the key — the dispatch-level
    // result is therefore Handled (the escape WORKING); the widget-level
    // contract observable here is that no edit happened.
    let _ = h.dispatch_event(&{
        let __w606_input_0 = Key::Tab;
        let __w606_input_1 = shift();
        let k: Key = __w606_input_0;
        let modifiers: Modifiers = __w606_input_1;
        boundary_input::boundary_event(k, modifiers)
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        &*model.borrow(),
        "plain",
        "bare ⇧Tab with nothing to outdent must not edit"
    );
    // Control: an INDENTED line consumes ⇧Tab as an outdent instead.
    let model2 =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("    dent".to_string()));
    let mut h2 = harness_over(model2.clone());
    h2.click_at(Point::new(30.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    let _ = h2.dispatch_event(&{
        let __w606_input_0 = Key::Tab;
        let __w606_input_1 = shift();
        let k: Key = __w606_input_0;
        let modifiers: Modifiers = __w606_input_1;
        boundary_input::boundary_event(k, modifiers)
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    assert_eq!(&*model2.borrow(), "dent", "indented line outdents");
}

#[test]
fn enter_auto_indents_with_the_current_lines_leading_whitespace() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "    indented".to_string(),
    ));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(400.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    assert_eq!(
        model.borrow().to_string().lines().nth(1).unwrap(),
        "    x",
        "Enter at line end carries the leading whitespace"
    );
    // Caret INSIDE the indent carries only what precedes it.
    let model2 =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("    y".to_string()));
    let mut h2 = harness_over(model2.clone());
    h2.click_at(Point::new(30.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    let _ = h2.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    let _ = h2.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h2.tick()
    };
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h2.tick()
    };
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h2.tick()
    };
    assert_eq!(
        &*model2.borrow(),
        "  \n    y",
        "Enter inside the indent carries only the prefix before the caret"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Findable (⌘F pipeline) integration.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn findable_find_highlight_replace_and_scroll() {
    use openapp_widget::FindOptions;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(100)));
    let area = code_area_shared(model.clone());
    let handle = area.handle();
    let _ = handle; // keep the widget's shared state alive alongside the harness
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let area_ref = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(area_ref.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();

    // find: anchors in document order, through the arena's as_findable view.
    let arena_probe = |q: &str| -> Vec<core::ops::Range<usize>> {
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let w = arena.get(root).unwrap();
        let f = w.as_findable().expect("CodeArea is findable");
        f.find(q, FindOptions::default())
            .into_iter()
            .map(|m| m.byte_range().unwrap())
            .collect()
    };
    let matches = arena_probe("line 42");
    assert_eq!(matches.len(), 1, "exactly one 'line 42' in the buffer");

    // highlight paints the find color on the match's line once scrolled to.
    {
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let w = arena.get(root).unwrap();
        let f = w.as_findable().unwrap();
        let m = f.find("line 42", FindOptions::default()).remove(0);
        f.scroll_to(m.clone());
        f.highlight_match(m);
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Match line is now in view; the find-yellow band must be present.
    let is_find_yellow = |p: [u8; 4]| p[0] > 240 && p[1] > 210 && (p[0] as i16 - p[2] as i16) > 55;
    let found = (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    });
    assert!(
        found,
        "the current-match highlight must paint in the find color"
    );

    // replace mutates the model through the caret-recording path.
    {
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let w = arena.get(root).unwrap();
        let f = w.as_findable().unwrap();
        let m = f.find("line 42", FindOptions::default()).remove(0);
        assert!(f.replace(m, "LINE FORTY-TWO"));
    }
    assert!(model
        .borrow()
        .to_string()
        .contains("LINE FORTY-TWO of the demo buffer"));
    assert!(!model.borrow().to_string().contains("line 42 of"));

    // clear removes the band.
    {
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        arena
            .get(root)
            .unwrap()
            .as_findable()
            .unwrap()
            .clear_find_highlights();
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let still = (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    });
    assert!(!still, "clear_find_highlights must erase the band");
}

#[test]
fn findable_scroll_to_brings_offscreen_match_into_view_without_moving_caret() {
    use openapp_widget::FindOptions;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(500)));
    let area = code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let area_ref = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(area_ref.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let caret_before = handle.caret();
    let root = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();
    {
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let w = arena.get(root).unwrap();
        let f = w.as_findable().unwrap();
        let m = f.find("line 400 ", FindOptions::default()).remove(0);
        f.scroll_to(m.clone());
        f.highlight_match(m);
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        caret_before,
        "find navigation must not move the caret"
    );
    // Line 400's text is now on-screen: the find band paints somewhere.
    let is_find_yellow = |p: [u8; 4]| p[0] > 240 && p[1] > 210 && (p[0] as i16 - p[2] as i16) > 55;
    let found = (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    });
    assert!(
        found,
        "scroll_to must bring the highlighted match into the viewport"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Inline IME preedit rendering.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn ime_composition_renders_inline_without_touching_the_model() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let before = strip(&mut h, (1.5 * LH) as u32);

    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "にほん".to_string(),
            cursor: Some((9, 9)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let composing = strip(&mut h, (1.5 * LH) as u32);
    assert_ne!(
        before, composing,
        "the preedit must render inline on the caret line"
    );
    assert!(
        !model.borrow().to_string().contains("にほん"),
        "composition must NOT touch the model (commit does)"
    );

    // Empty preedit = composition reset → the line repaints back.
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        before,
        strip(&mut h, (1.5 * LH) as u32),
        "clearing the composition must restore the line's pixels"
    );
}

#[test]
fn ime_commit_replaces_preedit_with_real_text() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "n".to_string(),
            cursor: Some((1, 1)),
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "日本".to_string(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        model.borrow().to_string().contains("日本"),
        "commit inserts the real text"
    );
    // A fresh composition after commit still renders (preedit state was
    // cleared, not wedged).
    let quiet = strip(&mut h, (0.5 * LH) as u32);
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "x".to_string(),
            cursor: None,
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_ne!(
        quiet,
        strip(&mut h, (0.5 * LH) as u32),
        "post-commit composition renders"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Overlay scrollbars.
// ─────────────────────────────────────────────────────────────────────

/// The thumb as it lands on screen — `defaults::scroll_thumb` composited over
/// the track (`defaults::scroll_track`) or straight over the editor ground,
/// all read from `defaults::code_area(&Theme::light())`: COMPUTED from the
/// tokens (card w3-04 put the thumb on the shared `scroll_thumb` alpha), so a
/// retune moves the probe with it. The bare track and ground are excluded by
/// the tolerance.
fn is_thumb_gray(p: [u8; 4]) -> bool {
    let ca = openapp_style::defaults::code_area(&openapp_style::Theme::light());
    let over = |top: openapp_paint::Color, under: [f32; 3]| -> [f32; 3] {
        let a = top.a() as f32 / 255.0;
        let c = [top.r() as f32, top.g() as f32, top.b() as f32];
        [0, 1, 2].map(|i| c[i] * a + under[i] * (1.0 - a))
    };
    let ground = [
        ca.background.r() as f32,
        ca.background.g() as f32,
        ca.background.b() as f32,
    ];
    // w5-14c — the bar's inks are the runtime's stock box (the scroll roles).
    let light = openapp_style::Theme::light();
    let (track, thumb) = (
        openapp_style::defaults::scroll_track(&light),
        openapp_style::defaults::scroll_thumb(&light),
    );
    let on_track = over(thumb, over(track, ground));
    let on_ground = over(thumb, ground);
    let near = |want: [f32; 3]| (0..3).all(|i| (p[i] as f32 - want[i]).abs() <= 8.0);
    near(on_track) || near(on_ground)
}

fn right_band_has_thumb(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    (0..600u32)
        .step_by(4)
        .any(|y| (890..898u32).any(|x| is_thumb_gray(h.pixel_at(x, y))))
}

#[test]
fn v_scrollbar_thumb_paints_iff_content_overflows() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // w5-81 — an overflowing Auto bar flashes on appearance, then hides.
    assert!(
        right_band_has_thumb(&mut h),
        "an overflowing viewport's bar flashes on appearance"
    );
    let _ = h.advance(std::time::Duration::from_secs(3));
    assert!(
        !right_band_has_thumb(&mut h),
        "bars are hidden after the appearance window (overlay convention)"
    );
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        right_band_has_thumb(&mut h),
        "scroll activity shows the thumb on overflow"
    );

    let model2 = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h2 = harness_over(model2);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    {
        let __w606_input_0 = &mut h2;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        !right_band_has_thumb(&mut h2),
        "fitting content paints NO thumb even when active"
    );
}

#[test]
fn v_thumb_drag_scrolls_without_moving_the_caret() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let area = code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // show the bars (and scroll a hair)
    let caret_before = handle.caret();
    let line0_before = strip(&mut h, (0.5 * LH) as u32);

    // Press ON the thumb (content 200×19.5=3900 vs 600 viewport → thumb
    // ~92px tall at the top), drag it well down, release.
    let press = Point::new(894.0, 40.0);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: press,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(894.0, 300.0),
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(894.0, 300.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        handle.caret(),
        caret_before,
        "a scrollbar drag must not move the caret"
    );
    assert_ne!(
        line0_before,
        strip(&mut h, (0.5 * LH) as u32),
        "the view must have scrolled (line 0 replaced by a mid-buffer line)"
    );
}

#[test]
fn v_track_press_jumps_the_view() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // show the bars
    let top_before = strip(&mut h, (0.5 * LH) as u32);
    // Press the TRACK near the bottom (well below the top-anchored thumb).
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(894.0, 550.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(894.0, 550.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_ne!(
        top_before,
        strip(&mut h, (0.5 * LH) as u32),
        "a track press must jump the view toward the pressed spot"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Theming + read-only + font family.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn dark_theme_flips_the_editor_palette() {
    use openapp_platform::app::App as _;
    use openapp_platform::window::{empty_window_handle_for_test_support, WindowConfig, WindowId};
    use openapp_style::platform_bridge::force_system_theme_for_test;
    use openapp_style::Theme;
    // Guard BEFORE window_created — that call is where the app resolves
    // the system theme (the p7-2 dark-chrome idiom; a bare harness_over
    // never runs window_created and stays light).
    let _guard = force_system_theme_for_test(Theme::dark());
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let area = code_area_shared(model);
    let mut app = WidgetApp::new_once({
        let a = std::cell::RefCell::new(Some(area));
        move || WidgetApp::root(a.borrow_mut().take().unwrap())
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("code-area-dark");
    app.window_created(WindowId::MAIN, &cfg, &handle);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Editor background must be DARK (light theme paints 0xFFFFFF here).
    let bg = h.pixel_at(600, (0.5 * LH) as u32);
    assert!(
        bg[0] < 60 && bg[1] < 60 && bg[2] < 60,
        "dark theme must paint a dark editor background, got {bg:?}"
    );
    // And glyphs must be LIGHT ink: some pixel in the text region is bright.
    let bright = (30..300u32).step_by(2).any(|x| {
        (0..((3.0 * LH) as u32))
            .step_by(2)
            .any(|y| h.pixel_at(x, y)[0] > 180)
    });
    assert!(bright, "dark theme must paint light glyphs");
}

#[test]
fn read_only_blocks_user_edits_but_keeps_navigation_and_copy() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("locked".to_string()));
    let area = code_area_shared(model.clone()).read_only(true);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(30.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    assert_eq!(
        &*model.borrow(),
        "locked",
        "read-only must reject every user edit path"
    );

    // Navigation + selection + copy still work.
    with_mock_backend(|| {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::End;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("c".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
        assert_eq!(
            Clipboard::get_text().unwrap_or_default(),
            "locked",
            "copy works in read-only"
        );
    });

    // Programmatic handle edits remain allowed (the app owns its buffer).
    assert!(
        handle.replace(0..0, ">> ").is_ok(),
        "handle edits bypass the user read-only gate"
    );
    assert!(model.borrow().to_string().starts_with(">> "));
}

#[test]
fn font_family_builder_changes_shaping_metrics() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
                                                  // Menlo vs Times: monospace vs proportional — the same line must
                                                  // shape to a different width, proving the family plumbs through the
                                                  // ONE shared TextStyle (geometry + paint).
                                                  // All-'i': monospace advances ≈2x a proportional serif's narrow 'i',
                                                  // so the widths separate decisively (mixed i/W strings average out).
    let text = "iiiiiiiiiiiiiiiiiiiiiiiiiiiiii";
    let menlo = openapp_widgets::code_area(openapp_text::GapBuffer::from(text.to_string()));
    let times = openapp_widgets::code_area(openapp_text::GapBuffer::from(text.to_string()))
        .font_family("Times New Roman");
    let mut hm = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(menlo));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = hm.now();
        for _ in 0..__w606_frame_count {
            let _ = hm.tick();
        }
    };
    let mut ht = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(times));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = ht.now();
        for _ in 0..__w606_frame_count {
            let _ = ht.tick();
        }
    };
    // Compare painted ink extents on line 0: rightmost non-background x.
    let rightmost = |h: &mut HeadlessHarness<WidgetApp>| -> u32 {
        let y = (0.5 * LH) as u32;
        (24..880u32)
            .rev()
            .find(|&x| {
                let p = h.pixel_at(x, y);
                p[0] < 200 || p[1] < 200 || p[2] < 200
            })
            .unwrap_or(0)
    };
    let m = rightmost(&mut hm);
    let t = rightmost(&mut ht);
    assert!(
        m.abs_diff(t) > 8,
        "different families must shape different widths (menlo {m}px vs times {t}px)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Polish: undo-grouped block indent, scrollbar auto-hide, ⌘F end-to-end.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn block_indent_is_one_undo_transaction() {
    let model = openapp_text::SharedTextModel::new(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("aaa\nbbb\nccc".to_string()),
    ));
    let area = code_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.select(1..6); // spans lines 0-1
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    assert!(
        handle
            .text()
            .with(str::to_owned)
            .starts_with("    aaa\n    bbb"),
        "block indented"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "aaa\nbbb\nccc",
        "ONE ⌘Z must revert the whole block indent (grouped transaction)"
    );
}

#[test]
fn scrollbars_auto_hide_after_two_seconds_and_rearm_on_scroll() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(right_band_has_thumb(&mut h), "scroll shows the bars");

    // Let the 2s autohide deadline fire (advance drives interval timers;
    // the timer fire — not a wall-clock compare — is the hider).
    h.advance(std::time::Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !right_band_has_thumb(&mut h),
        "bars must hide after 2s of inactivity"
    );

    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        right_band_has_thumb(&mut h),
        "scroll activity must re-show the bars"
    );
}

#[test]
fn hidden_bar_band_is_not_pressable() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let area = code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // w5-81 — past the appearance flash's window the bars are hidden and
    // nothing has scrolled.
    let _ = h.advance(std::time::Duration::from_secs(3));
    let scroll_strip_before = strip(&mut h, (0.5 * LH) as u32);
    // Press where the (hidden) track would be: must fall through to text
    // placement, NOT jump the scroll (paint/hit agree — the scroll.rs
    // "secretly draggable" lesson).
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(894.0, 550.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(894.0, 550.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        scroll_strip_before,
        strip(&mut h, (0.5 * LH) as u32),
        "a press on a HIDDEN band must not scroll"
    );
    let _ = handle;
}

// ─────────────────────────────────────────────────────────────────────
// Hard tab stops (openapp-text ParagraphOptions::tab_width adoption).
// ─────────────────────────────────────────────────────────────────────

/// The behavioral proof with zero internals: at tab_columns(4), a line
/// starting with one hard tab and a line starting with four spaces must
/// paint their first glyph at the SAME x; without tab_columns they
/// differ (Skia's default tab ≈ one space).
#[test]
fn tab_columns_aligns_hard_tabs_to_space_columns() {
    let ink_start = |h: &mut HeadlessHarness<WidgetApp>, row: u32| -> u32 {
        (24..600u32)
            .find(|&x| {
                let p = h.pixel_at(x, row);
                p[0] < 180 && p[1] < 180 && p[2] < 180
            })
            .unwrap_or(0)
    };
    let text = "\tX\n    X".to_string();

    let tabbed =
        openapp_widgets::code_area(openapp_text::GapBuffer::from(text.clone())).tab_columns(4);
    let mut ht = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(tabbed));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = ht.now();
        for _ in 0..__w606_frame_count {
            let _ = ht.tick();
        }
    };
    let tab_x = ink_start(&mut ht, (0.5 * LH) as u32);
    let spaces_x = ink_start(&mut ht, (1.5 * LH) as u32);
    assert!(
        tab_x.abs_diff(spaces_x) <= 1,
        "tab_columns(4): \\t must align with 4 spaces (tab {tab_x}px vs spaces {spaces_x}px)"
    );

    let plain = openapp_widgets::code_area(openapp_text::GapBuffer::from(text));
    let mut hp = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(plain));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = hp.now();
        for _ in 0..__w606_frame_count {
            let _ = hp.tick();
        }
    };
    let tab_x_p = ink_start(&mut hp, (0.5 * LH) as u32);
    let spaces_x_p = ink_start(&mut hp, (1.5 * LH) as u32);
    assert!(
        tab_x_p.abs_diff(spaces_x_p) > 4,
        "control: without tab_columns, Skia's default tab must NOT align \
         with 4 spaces (tab {tab_x_p}px vs spaces {spaces_x_p}px)"
    );
}

/// Geometry truth through the widget: clicking exactly where the glyph
/// after a tab painted must place the caret AT that glyph (byte 1 = the
/// 'X' after '\t'), proving paint and hit-test share the tabbed shaping.
#[test]
fn click_after_hard_tab_maps_to_the_tabbed_column() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tXYZ".to_string()));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Find the painted 'X' and click a hair left of its ink start.
    let x_ink = (24..600u32)
        .find(|&x| {
            let p = h.pixel_at(x, (0.5 * LH) as u32);
            p[0] < 180 && p[1] < 180 && p[2] < 180
        })
        .expect("glyph after tab painted");
    h.click_at(Point::new(x_ink as f32 - 1.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        1,
        "a click at the tabbed glyph's left edge lands the caret after the tab byte"
    );
    // And typing there lands between the tab and 'X'.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "!".into() }.build(),
        );
        h.tick()
    };
    assert_eq!(&*model.borrow(), "\t!XYZ");
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `accelerator: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
