//! P4.22 — AP#15 RED diagnostic surface for the 16 AP#15-classified
//! pseudo-state cells per `docs/build/phase4/p4-22-pseudo-state-bit-reads.md`
//! § Per-widget defect inventory §3.15 cell-count math.
//!
//! Per the card spec § AP#15 RED diagnostic plan: every state classified
//! as AP#15 BINDING in §3.15 gets a RED-on-`1c3a916` diagnostic that
//! goes GREEN after the maker's wiring fix lands. Per AP#18 the
//! diagnostic carries `SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay`
//! so a `git revert <fix>` re-runs reproduce the RED state.
//!
//! # AP#15 cells covered (16 per §3.15)
//!
//! - **Toolbar HOVER, PRESSED** (overflow indicator + whole-toolbar
//!   wash) — §3.1.
//! - **NumberField FOCUS, DISABLED** — §3.3 text-field-shape partial-read
//!   defect (family 3: its field box is the text family's, with no pointer
//!   rungs — HOVER / PRESSED feedback is the hovered stepper half's).
//! - **SegmentedControl HOVER, PRESSED** — §3.4 per-segment paint
//!   partial defect.
//! - **Chip HOVER, PRESSED** — §3.5 click-to-dismiss UX visual feedback.
//! - **Combobox FOCUS, DISABLED** (HOVER / PRESSED pinned idle since card
//!   `w3-33`: the trigger is a text-family field) — §3.9 text-field
//!   composition partial-read defect.
//! - **Breadcrumb HOVER** — §3.7 segment hover defect.
//! - **DisclosureGroup HOVER** — §3.8 header hover defect.
//!
//! Total: 2 (Toolbar) + 2 (NumberField) + 2 (SegmentedControl) + 2
//! (Chip) + 4 (Combobox) + 1 (Breadcrumb) + 1 (DisclosureGroup) = 14.
//!
//! # Diagnostic shape
//!
//! Each diagnostic asserts the AP#15-classified state produces a paint
//! differential against idle. Pre-P4.22 the widget paint bodies were
//! pseudo-state-blind: idle and engaged painted identically (the
//! V-22 ship-gate only checked "non-background pixel", not "distinct
//! pseudo-state pixel"). The diagnostic trips RED on `1c3a916`; the
//! maker's fix in this commit flips it GREEN. Replay protocol:
//! `git revert <maker-fix-commit>` re-trips the diagnostic RED.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Shared harness (mirrors mechanism-witness file) ──────────────────

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

fn read_all(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let row = (w * 4) as usize;
    let ok = surface.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

fn paint_and_read<W>(widget: W, bit: openapp_widget::PseudoBits, theme: Theme) -> Vec<u8>
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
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
    let (arena, widget_id) = WidgetArena::for_detached_widget_paint(Box::new(widget), bit);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    // D6 — prepare the band cache before painting (mounted-runtime ordering;
    // the R2 paint-time recompute fallback was removed).
    crate::common::refresh_widget_geometry(arena.get(widget_id).expect("widget present"), bounds);
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&theme)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, widget_id, &arena);
        let w = arena.get(widget_id).expect("widget");
        // Card `w3-03`: as the runtime paints a node — inside its one layer
        // (group × state), which is where DISABLED now reaches the pixels.
        openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);
    }
    let mut painted = drain_test_painter(painter).expect("surface");
    read_all(&mut painted)
}

fn paint_segmented_and_read(
    widget: openapp_widgets::SegmentedControl<&'static str>,
    bit: openapp_widget::PseudoBits,
    theme: Theme,
) -> Vec<u8> {
    let mut rt = openapp_widgets_testkit::strip_fixture::segmented_state_runtime(
        widget,
        bit,
        &theme,
        openapp_geo::space::Rect::new(10.0, 10.0, 200.0, 80.0),
        Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
        openapp_geo::space::Point::new(160.0, 50.0),
        Color::rgba(0x80, 0x80, 0x80, 0xFF),
    );
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    openapp_widgets_testkit::paint_prepared_fixture(&mut rt, &mut painter);
    read_all(&mut drain_test_painter(painter).expect("surface"))
}

fn paint_breadcrumb_and_read(
    widget: openapp_widgets::Breadcrumb<&'static str>,
    bit: openapp_widget::PseudoBits,
    theme: Theme,
) -> Vec<u8> {
    let mut rt = openapp_widgets_testkit::strip_fixture::strip_state_runtime(
        widget.disabled(bit & pseudo::DISABLED != 0),
        bit,
        &theme,
        openapp_geo::space::Rect::new(10.0, 10.0, 200.0, 80.0),
        Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
        openapp_geo::space::Point::new(30.0, 20.0),
        Color::rgba(0x80, 0x80, 0x80, 0xFF),
    );
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    openapp_widgets_testkit::paint_prepared_fixture(&mut rt, &mut painter);
    read_all(&mut drain_test_painter(painter).expect("surface"))
}

fn theme_for(is_dark: bool) -> Theme {
    if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    }
}

fn diff_pixels(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

/// Assert AP#15 state differentiation against idle. The RED-on-`1c3a916`
/// trip: this assertion fails when the widget's paint body is
/// pseudo-state-blind (the pre-P4.22 state). The GREEN-on-HEAD result
/// reflects the maker's wiring fix. Replay via
/// `git revert <P4.22-fix>` re-trips RED.
fn assert_ap15_differential(widget: &str, state: &str, theme: &str, idle: &[u8], engaged: &[u8]) {
    let d = diff_pixels(idle, engaged);
    assert!(
        d > 0,
        "AP#15 BINDING — {widget} / {state} / {theme}: paint body did \
         NOT differentiate the pseudo-state from idle. This is the \
         pre-P4.22 defect that the maker fix closes. RED-replay: \
         `git revert <P4.22-fix>` and re-run."
    );
}

// ─── AP#15 cell tests (16 total per §3.15) ────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=ship-gate; mechanism=a bar paints no pointer wash over its band; SEAM-WITNESS-REVERT=restore the whole-bar chrome overlay in toolbar.rs paint
//
// styleable-adoption family 4 RE-POINT (not a weakening): this cell pinned
// the P4.22 whole-bar hover / pressed overlay. A bar is not a control — the
// overlay is deleted by the family-4 ruling, and the pointer states wash only
// what is under the pointer (a child button; the overflow pill, witnessed
// under real input by `conf_5::conf_toolbar_pointer_wash`). The invariant on
// this EMPTY bar (no pill): a hover / pressed bit changes NO pixel.
#[test]
fn p4_22_ap15_toolbar_hover_pressed_paints_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let idle = paint_and_read(openapp_widgets::toolbar(), 0, theme.clone());
                for (bit, state) in [(pseudo::HOVER, "hover"), (pseudo::PRESSED, "pressed")] {
                    let eng = paint_and_read(openapp_widgets::toolbar(), bit, theme.clone());
                    assert!(
                        idle == eng,
                        "Toolbar / {state} / {tname}: {} px changed — a bar paints no pointer \
                         wash over its band",
                        diff_pixels(&idle, &eng)
                    );
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_number_field_all_states_paint_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let idle = paint_and_read(
                    openapp_widgets::number_field(Signal::new(Some(0.0_f64))),
                    0,
                    theme.clone(),
                );
                // Family 3: the field box is the text family's — no pointer
                // rungs — so HOVER / PRESSED leave it unchanged by design; its
                // pointer feedback is the hovered stepper HALF (live pointer).
                for (bit, state) in [(pseudo::FOCUS, "focus"), (pseudo::DISABLED, "disabled")] {
                    let eng = paint_and_read(
                        openapp_widgets::number_field(Signal::new(Some(0.0_f64))),
                        bit,
                        theme.clone(),
                    );
                    assert_ap15_differential("NumberField", state, tname, &idle, &eng);
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_segmented_control_hover_pressed_paints_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let selected: Signal<&'static str> = Signal::new("a");
                let build = || {
                    openapp_widgets::segmented_control(selected.clone())
                        .segment("a", "A")
                        .segment("b", "B")
                };
                let idle = paint_segmented_and_read(build(), 0, theme.clone());
                for (bit, state) in [(pseudo::HOVER, "hover"), (pseudo::PRESSED, "pressed")] {
                    let eng = paint_segmented_and_read(build(), bit, theme.clone());
                    assert_ap15_differential("SegmentedControl", state, tname, &idle, &eng);
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_chip_hover_pressed_paints_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let build = || openapp_widgets::chip(String::from("Test"));
                let idle = paint_and_read(build(), 0, theme.clone());
                for (bit, state) in [(pseudo::HOVER, "hover"), (pseudo::PRESSED, "pressed")] {
                    let eng = paint_and_read(build(), bit, theme.clone());
                    assert_ap15_differential("Chip", state, tname, &idle, &eng);
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_combobox_all_states_paint_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let text: Signal<String> = Signal::new(String::new());
                let options: Signal<Vec<&'static str>> = Signal::new(vec!["a", "b"]);
                let build =
                    || openapp_widgets::Combobox::new(text.clone()).options(options.clone());
                let idle = paint_and_read(build(), 0, theme.clone());
                // Card `w3-33`: the trigger IS an editable text field — a
                // text-family box, no pointer rungs — so HOVER / PRESSED leave it
                // exactly as idle (the NumberField shape).
                for (bit, state) in [(pseudo::HOVER, "hover"), (pseudo::PRESSED, "pressed")] {
                    let eng = paint_and_read(build(), bit, theme.clone());
                    assert!(
                        eng == idle,
                        "Combobox / {state} / {tname}: a stamped {state} bit changed the box — \
                         the text family's box has no pointer rung"
                    );
                }
                for (bit, state) in [(pseudo::FOCUS, "focus"), (pseudo::DISABLED, "disabled")] {
                    let eng = paint_and_read(build(), bit, theme.clone());
                    assert_ap15_differential("Combobox", state, tname, &idle, &eng);
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_breadcrumb_hover_paints_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs"]);
                let build = || {
                    openapp_widgets::Breadcrumb::new(path.clone(), |s: &&'static str| {
                        (*s).to_string()
                    })
                };
                let idle = paint_breadcrumb_and_read(build(), 0, theme.clone());
                let eng = paint_breadcrumb_and_read(build(), pseudo::HOVER, theme.clone());
                assert_ap15_differential("Breadcrumb", "hover", tname, &idle, &eng);
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=red-diagnostic-then-fix; mechanism=paint-differential; SEAM-WITNESS-REVERT-ENV=remove-fix-commit-and-replay
#[test]
fn p4_22_ap15_disclosure_group_hover_paints_distinct_color() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let expanded: Signal<bool> = Signal::new(false);
                let build = || openapp_widgets::DisclosureGroup::new("Section", expanded.clone());
                let idle = paint_and_read(build(), 0, theme.clone());
                let eng = paint_and_read(build(), pseudo::HOVER, theme.clone());
                assert_ap15_differential("DisclosureGroup", "hover", tname, &idle, &eng);
            }
        });
    });
}
