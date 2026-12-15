//! **w5-73 — a virtualizing editor inside a scrolled parent repaints what it
//! was damaged for.**
//!
//! CodeArea and RichDocArea cull their paint walk to the frame's damage band
//! (CodeArea's lines, RichDocArea's blocks). They compared the WINDOW-space
//! damage rect with their committed bounds, which under a scrolled parent
//! are CONTENT-space: on a narrow damage frame (a keystroke, a drag-extended
//! selection) the band fell outside the bounds and the editor painted
//! NOTHING — the w5-68 translation sweep's "CodeArea: Scrolled: … its pixels
//! differ" red. Measured on the pre-(d) base too (not a dispatch regression).
//! The band now comes through `PaintCtx::repaint_rect`, the one door, in the
//! bounds' own space (its unit legs: openapp-widget seam_11
//! `seam_w573_repaint_rect_door`).
//!
//! The invariant: each editor is mounted in a 300×200 box at the same window
//! position, once in flow and once inside a `scroll_area` scrolled 260 px;
//! after a click and every keystroke of "Hello", Enter, "world", "x" the box
//! shows the SAME pixels in both. TextArea (which does not cull by damage)
//! rides along as the control.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_text::EditHistory;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer_of};

const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};
const BOX: Size = Size {
    width: 300.0,
    height: 200.0,
};
/// The box's window position in both placements.
const AT: Point = Point::new(150.0, 110.0);
/// How far the scrolled placement's content scrolls.
const SCROLL: f32 = 260.0;
/// Differing pixels (per-channel sum > 24) tolerated per comparison.
const PIXEL_SLACK: usize = 8;

type Build = fn() -> Box<dyn Widget>;

fn mount(build: Build, scrolled: bool) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let controller = openapp_widgets::ScrollController::new();
    let scroller = controller.clone();
    let app = WidgetApp::new(move || {
        let boxed = container()
            .width(BOX.width)
            .height(BOX.height)
            .body(build());
        let placed = row().child(spacer_of(AT.x)).child(boxed);
        if scrolled {
            WidgetApp::root(
                openapp_widgets::scroll_area(
                    column()
                        .child(spacer_of(SCROLL + AT.y))
                        .child(placed)
                        .child(spacer_of(WIN.height)),
                )
                .with_controller(scroller.clone()),
            )
        } else {
            WidgetApp::root(column().child(spacer_of(AT.y)).child(placed))
        }
    });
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
    if scrolled {
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The box's pixels, less the bottom band a scroll bar may cover.
fn pixels(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let (w, _) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    for y in AT.y as usize..(AT.y + BOX.height) as usize - 24 {
        for x in AT.x as usize..(AT.x + BOX.width) as usize {
            let o = (y * w as usize + x) * 4;
            out.push([fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]);
        }
    }
    out
}

/// The box's pixels after the click and after each keystroke.
fn frames(build: Build, scrolled: bool) -> Vec<Vec<[u8; 4]>> {
    let mut h = mount(build, scrolled);
    let at = Point::new(AT.x + 30.0, AT.y + 10.0);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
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
    let mut out = vec![pixels(&mut h)];
    for step in ["Hello", "\n", "world", "x"] {
        if step == "\n" {
            let _ = h.press_key(Key::Enter);
        } else {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: step.to_string(),
                }
                .build(),
            );
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        out.push(pixels(&mut h));
    }
    out
}

fn differing(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(p, q)| {
            p.iter()
                .zip(q.iter())
                .map(|(s, t)| s.abs_diff(*t) as u32)
                .sum::<u32>()
                > 24
        })
        .count()
}

fn editors() -> [(&'static str, Build); 3] {
    [
        ("CodeArea", || {
            Box::new(openapp_widgets::code_area(EditHistory::new(
                openapp_text::GapBuffer::new(),
            )))
        }),
        ("RichDocArea", || Box::new(openapp_widgets::rich_doc_area())),
        ("TextArea", || {
            Box::new(
                openapp_widgets::text_area(EditHistory::new(openapp_text::GapBuffer::new()))
                    .build(),
            )
        }),
    ]
}

// SEAM-TEST-TAXONOMY: cell=D6 × L4; kind=pixel-witness; mechanism=a damage-culling editor (CodeArea lines, RichDocArea blocks) inside a scroll area scrolled 260 px shows the same pixels as in flow after a click and every keystroke — its paint band comes through PaintCtx::repaint_rect in the bounds' own space, not the raw window-space damage rect
#[test]
fn a_scrolled_editor_repaints_its_damage_like_one_in_flow() {
    crate::common::on_main(|| {
        let steps = ["click", "Hello", "Enter", "world", "x"];
        let mut failures = Vec::new();
        for (name, build) in editors() {
            let (flow, scrolled) = (frames(build, false), frames(build, true));
            let bad: Vec<&str> = steps
                .iter()
                .zip(flow.iter().zip(&scrolled))
                .filter(|(_, (a, b))| differing(a, b) > PIXEL_SLACK)
                .map(|(step, _)| *step)
                .collect();
            if !bad.is_empty() {
                failures.push(format!(
                    "{name}: scrolled 260 px, the box's pixels differ from the in-flow box's after: {}",
                    bad.join(", ")
                ));
            }
        }
        assert!(failures.is_empty(), "[w5-73]\n{}", failures.join("\n"));
    });
}
