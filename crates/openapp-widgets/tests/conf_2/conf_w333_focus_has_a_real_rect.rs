//! **Focus never sits on a widget without a real rect** (card `w3-33`,
//! measured in `w3-16`).
//!
//! The ⌘K palette and the Combobox dropdown each embed their search
//! `TextField` as a 0×0 "headless" node: it holds focus, the caret model and
//! IME, while the palette body (or the combobox trigger) draws a lookalike
//! query + caret + preedit of its own. Focus then sits on a widget with no
//! rect: its focus ring draws around nothing (a 6×6 accent square at the
//! row's corner, framedumped in the support-desk app), accessibility reports
//! a focused node of zero bounds, and the caret's blink damage cannot be
//! scoped to the caret.
//!
//! For every case opened with focus:
//!
//! 1. the focused widget's committed rect has a real area;
//! 2. the ink that typing produces lands (at least partly) inside it;
//! 3. the node AT is told has focus — the focused widget's own, else its
//!    nearest ancestor that publishes one (a control made of parts publishes
//!    one node and suppresses the part holding focus: NumberField, Combobox;
//!    card `w3-33`) — reports a real rect that holds the focused widget
//!    (exactly the focused widget's rect when it publishes its own node).
//!
//! Positive control: a plain `TextField` focused by Tab satisfies all three.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, command_palette, text_field};

use crate::common::on_main;
use crate::style_support::overlay::{locate, mount_with, overlay_cases, WIN};

/// The bounding box, in LOGICAL px, of every pixel that differs between two
/// frames of the `WIN`-sized window (the backing scale read off the buffer).
fn changed_bbox(a: &[u8], b: &[u8]) -> Option<Rect> {
    let scale = ((a.len() / 4) as f32 / (WIN.width * WIN.height)).sqrt();
    let width = (WIN.width * scale).round() as u32;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if pa != pb {
            let (x, y) = (i as u32 % width, i as u32 / width);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x0 != u32::MAX).then(|| {
        Rect::new(
            x0 as f32 / scale,
            y0 as f32 / scale,
            (x1 - x0) as f32 / scale,
            (y1 - y0) as f32 / scale,
        )
    })
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// The offender lines for a harness whose case has just been opened.
fn verdict(name: &str, h: &mut HeadlessHarness<WidgetApp>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(focused) = h.focused_widget() else {
        return vec![format!("{name}: opening it focused nothing")];
    };
    let Some(rect) = h.widget_bounds(focused) else {
        return vec![format!(
            "{name}: the focused widget {focused:?} has no committed rect"
        )];
    };
    if !(rect.size.width >= 1.0 && rect.size.height >= 1.0) {
        out.push(format!(
            "{name}: focus sits on a widget of {}×{} at ({}, {}) — its focus ring and caret \
             have nothing to be drawn around",
            rect.size.width, rect.size.height, rect.origin.x, rect.origin.y
        ));
    }
    // The node AT is told has focus: the activation snapshot's focus.
    let ax_focus = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
        .focus;
    match h.ax_hits().into_iter().find(|hit| {
        hit.widget_id()
            .is_some_and(|id| accesskit::NodeId(id.raw().get()) == ax_focus)
    }) {
        None => out.push(format!(
            "{name}: AT is told nothing has focus ({ax_focus:?}) — neither the focused widget \
             nor any ancestor publishes a node"
        )),
        Some(hit) => {
            let own = hit.widget_id() == Some(focused);
            match hit.bounds {
                Some(b) if own => {
                    let off = (b.origin.x - rect.origin.x).abs()
                        + (b.origin.y - rect.origin.y).abs()
                        + (b.size.width - rect.size.width).abs()
                        + (b.size.height - rect.size.height).abs();
                    if off > 1.0 {
                        out.push(format!(
                            "{name}: the focused node's accessibility bounds {b:?} are not its \
                             rect {rect:?}"
                        ));
                    }
                }
                Some(b) => {
                    let holds = rect.origin.x >= b.origin.x - 1.0
                        && rect.origin.y >= b.origin.y - 1.0
                        && rect.origin.x + rect.size.width <= b.origin.x + b.size.width + 1.0
                        && rect.origin.y + rect.size.height <= b.origin.y + b.size.height + 1.0;
                    if !(b.size.width >= 1.0 && b.size.height >= 1.0 && holds) {
                        out.push(format!(
                            "{name}: the node AT is told has focus ({b:?}, the focused part's \
                             publishing ancestor) does not hold the focused part {rect:?}"
                        ));
                    }
                }
                None => out.push(format!(
                    "{name}: the node AT is told has focus has no bounds"
                )),
            }
        }
    }
    let before = h.framebuffer_rgba();
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::TextInput {
            text: "WW".to_string(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = h.framebuffer_rgba();
    match changed_bbox(&before, &after) {
        None => out.push(format!(
            "{name}: typing into the focused widget painted nothing"
        )),
        Some(ink) => {
            if !intersects(ink, rect) {
                out.push(format!(
                    "{name}: the ink typing produced ({ink:?}) lies entirely outside the \
                     focused widget ({rect:?}) — the visible field is not the focused one"
                ));
            }
        }
    }
    out
}

#[test]
fn focus_never_sits_on_a_widget_without_a_real_rect() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = Theme::light();
        let mut out = Vec::new();

        // Positive control: a plain field, focused by Tab.
        {
            let build: fn() -> Box<dyn Widget> = || {
                Box::new(
                    column().child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            "control".to_string(),
                        )))
                        .build(),
                    ),
                )
            };
            let mut h = mount_with(&theme, build, |app| app);
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let control = verdict("TextField (control)", &mut h);
            assert!(
                control.is_empty(),
                "the control failed:\n  {}",
                control.join("\n  ")
            );
        }

        // The command palette, open from its first frame (it autofocuses).
        {
            let build: fn() -> Box<dyn Widget> = || {
                Box::new(command_palette(Signal::new(true)).items(Signal::new(vec![
                    "zero".to_owned(),
                    "one".to_owned(),
                    "two".to_owned(),
                ])))
            };
            let mut h = mount_with(&theme, build, |app| app);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            out.extend(verdict("CommandPalette", &mut h));
        }

        // The combobox dropdown, opened the way the overlay roster opens it.
        let mut opened = false;
        for case in overlay_cases().into_iter().filter(|c| c.name == "Combobox") {
            let mut h = mount_with(&theme, case.build, case.customize);
            let Some(r) = locate(&h, case.type_name) else {
                out.push("Combobox: the host was not found".to_string());
                continue;
            };
            (case.open)(&mut h, r);
            opened = true;
            out.extend(verdict("Combobox", &mut h));
        }
        assert!(opened, "the overlay roster lost its Combobox case");
        out
    });
    assert!(
        offenders.is_empty(),
        "focus sits on a widget without a real rect:\n  {}",
        offenders.join("\n  ")
    );
}
