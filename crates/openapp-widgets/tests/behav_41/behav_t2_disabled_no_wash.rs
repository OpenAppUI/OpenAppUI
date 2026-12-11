//! **Card T2 · Auditor 2 — a `.disabled(true)` control shows ZERO
//! hover/press wash: its framebuffer under hover is byte-identical (MAE == 0)
//! to its idle-disabled framebuffer inside its bounds.** Pins A3-03
//! (Chip / SegmentedControl / Combobox fold the disabled signal into a local
//! but pass the UN-folded `PseudoStateRead` — `disabled=false, hovered=true`
//! — into `chrome_overlay`, so the hover wash paints on a disabled control;
//! Button/Checkbox/Switch/Slider seed the DISABLED arena bit via
//! `poll_disabled` and correctly suppress).
//!
//! Real stack: the disabled control is the arena root; the idle frame is
//! captured, a `MouseMove` hovers its center through the runtime, the hovered
//! frame is captured, and the two are compared pixel-for-pixel inside the
//! control's committed bounds. A disabled control MUST NOT change.
//!
//! ## Expected at bd20dafc7
//! * `disabled_button_no_wash` GREEN — Button seeds the DISABLED bit and does
//!   not wash (teeth control + the card's sabotage target: make
//!   `chrome_overlay` ignore `psr.disabled` -> Button washes -> RED).
//! * `disabled_chip_no_wash` / `disabled_segmented_no_wash` **RED** — the real
//!   A3-03 defect: the hover wash paints on the disabled control.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::WidgetId;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, chip, combobox, segmented_control};

use crate::behav_t2_common::*;

fn rooted<W: openapp_widget::Widget + 'static>(
    build: impl Fn() -> W + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widget::build_arena::paint_build(|| {
        let root = move || WidgetApp::root(build());
        let mut h = {
            let __w606_mount_app = WidgetApp::new(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.advance(std::time::Duration::from_millis(16));
        h
    })
}

/// Count pixels inside `id`'s committed bounds that CHANGE when the pointer
/// hovers the control's center (idle-disabled frame vs hovered frame). Zero =
/// no wash. The control is `.disabled(true)`, so any nonzero count is a
/// disabled-state wash defect.
fn wash_pixels(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> usize {
    let b = bounds(h, id);
    let (w, ph) = h.physical_size();
    let idle = h.framebuffer_rgba();
    move_to(h, center(b));
    let hovered = h.framebuffer_rgba();

    let row = w as usize * 4;
    let x0 = b.origin.x.floor().max(0.0) as usize;
    let y0 = b.origin.y.floor().max(0.0) as usize;
    let x1 = ((b.origin.x + b.size.width).ceil() as usize).min(w as usize);
    let y1 = ((b.origin.y + b.size.height).ceil() as usize).min(ph as usize);
    let mut changed = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = y * row + x * 4;
            if idle[o..o + 4] != hovered[o..o + 4] {
                changed += 1;
            }
        }
    }
    changed
}

// ── GREEN teeth control: disabled Button does not wash ────────────────────

#[test]
fn disabled_button_no_wash() {
    on_main(|| {
        let mut h = rooted(|| button("Go").disabled(true));
        let id = find_first_by_type(&h, "Button");
        let n = wash_pixels(&mut h, id);
        assert_eq!(
            n, 0,
            "a .disabled(true) Button must not paint a hover wash (it seeds the DISABLED \
             bit) — {n} pixels changed under hover. (Sabotage: make chrome_overlay ignore \
             psr.disabled -> this RED.)"
        );
    });
}

// ── A3-03 — disabled Chip / SegmentedControl wash on hover ────────────────

#[test]
fn disabled_chip_no_wash() {
    on_main(|| {
        let mut h = rooted(|| chip("Tag").disabled(true));
        let id = find_first_by_type(&h, "Chip");
        let n = wash_pixels(&mut h, id);
        assert_eq!(
            n, 0,
            "a .disabled(true) Chip must not paint a hover wash (A3-03) — {n} pixels \
             changed under hover because it passes an un-folded PseudoStateRead to \
             chrome_overlay"
        );
    });
}

#[test]
fn disabled_segmented_no_wash() {
    on_main(|| {
        let mut h = rooted(|| {
            let sel: Signal<i32> = Signal::new(0);
            segmented_control(sel)
                .segment(0, "A")
                .segment(1, "B")
                .segment(2, "C")
                .disabled(true)
        });
        let id = find_first_by_type(&h, "SegmentedControl");
        let n = wash_pixels(&mut h, id);
        assert_eq!(
            n, 0,
            "a .disabled(true) SegmentedControl must not paint a hover wash (A3-03) — \
             {n} pixels changed under hover"
        );
    });
}

#[test]
fn disabled_combobox_no_wash() {
    on_main(|| {
        let mut h = rooted(|| {
            let text: Signal<String> = Signal::new(String::new());
            let options: Signal<Vec<String>> =
                Signal::new(vec!["Alpha".to_string(), "Beta".to_string()]);
            combobox::<String>(text)
                .options(options)
                .option_label(|s: &String| s.clone())
                .disabled(true)
        });
        let id = find_first_by_type(&h, "Combobox");
        let n = wash_pixels(&mut h, id);
        assert_eq!(
            n, 0,
            "a .disabled(true) Combobox must not paint a hover wash (A3-03) — \
             {n} pixels changed under hover"
        );
    });
}
