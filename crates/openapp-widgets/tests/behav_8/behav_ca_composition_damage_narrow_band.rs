//! BEHAVIORAL witness — Card **CA-codearea-scroll-rtl-a11y**, defect #14 (the
//! REPUBLISH CARRIER's shape). `code_area`'s `ImeComposition` arm repaints the
//! composed line AND republishes AccessKit off ONE narrow caret-line damage band
//! (`damage_edit_band` → `ctx.damage_rect` → Seam #5), NOT a whole-widget
//! `full_damage` bump.
//!
//! An earlier draft of the fix used `self.full_damage.update(...)` on every
//! `ImeComposition`. That works (the widget still repaints + republishes), but it
//! re-inflates EVERY IME-preedit keystroke to a whole-widget repaint — violating
//! the `code_area` narrow-band damage doctrine that `opus_codearea_damage` pins
//! for typing / backspace / paste. The AX republish rides the SAME content-damage
//! band via the runtime's content-damage→AX seam
//! (`Runtime::drain_content_damage`, Seam #5), so a whole-widget bump buys nothing
//! but the perf regression.
//!
//! ## What this pins (band-aid-immune — real `last_damage_rects_for_test`)
//!
//! A `code_area` filling the window, caret parked mid-buffer (line 10, on-screen
//! so no scroll fires). One `ImeComposition` (CJK preedit — a historical bug
//! trigger). The frame's damage rects must be:
//!   * NON-EMPTY — the composition must repaint (else the inline preedit never
//!     paints AND Seam #5 never dirties the AX node); and
//!   * a NARROW caret-line band — NO whole-widget rect, and confined to the
//!     line-10 vertical band (± one overscan line).
//!
//! Band-aid-immune in BOTH directions:
//!   * arm does NOTHING → no damage rect → RED (empty);
//!   * arm regresses to whole-widget `full_damage.update` → a full-window rect →
//!     RED (`has_full_widget_rect`);
//!   * arm raises the caret-line `damage_edit_band` → narrow band → GREEN.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, delete, or weaken. Do NOT force a full clear.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

// ── donor helpers (copied from opus_codearea_damage.rs) ──
const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Line-`n`-centered y.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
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

/// The last paint's damage rects (window-LOGICAL) — the seam-#4 observable.
fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

/// The CodeArea IS the root and fills the window, so its whole-widget damage is a
/// single rect ≈ `(0,0,WIN.width,WIN.height)`.
fn has_full_widget_rect(rects: &[Rect]) -> bool {
    rects
        .iter()
        .any(|r| r.size.width >= WIN.width - 2.0 && r.size.height >= WIN.height - 2.0)
}

#[test]
fn composition_repaints_a_narrow_caret_line_band_not_the_whole_widget() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model.clone());

    // Focus + park the caret on a visible mid-buffer line (line 10 — well inside
    // the ~30-line viewport, so `scroll_caret_into_view` writes no scroll signal
    // and the ONLY damage is the composition's caret-line band).
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // let the focus-transition full frame settle

    // One composition — CJK preedit (historical bug trigger), cursor at end.
    let preedit = "にほ".to_string();
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
        });
        h.tick()
    };

    let rects = damage_rects(&h);

    // NON-EMPTY: the composition must repaint (preedit paint + Seam #5 republish
    // both ride this band). An arm that does nothing damages nothing → RED here.
    assert!(
        !rects.is_empty(),
        "an ImeComposition must damage the caret-line band (the preedit paint AND \
         the Seam #5 AX republish both ride the raised content rect); got no rects — \
         the ImeComposition arm's damage_edit_band is missing/neutered"
    );

    // NARROW: no whole-widget rect — regressing to `full_damage.update` on every
    // preedit keystroke re-inflates to a full-window repaint (the perf regression
    // this pins against).
    assert!(
        !has_full_widget_rect(&rects),
        "the composition frame must stay a NARROW caret-line band — a whole-window \
         rect means the arm regressed to a whole-widget full_damage bump: {rects:?}"
    );

    // CONFINED to the line-10 band (± one overscan line): every damage rect sits
    // inside the caret line's vertical band.
    let band_top = 9.0 * LH;
    let band_bot = 12.0 * LH;
    for r in &rects {
        assert!(
            r.origin.y >= band_top - 2.0 && r.origin.y + r.size.height <= band_bot + 2.0,
            "composition damage rect {r:?} escaped the line-10 caret band \
             [{band_top}, {band_bot}] — the band is not the caret line"
        );
    }

    // The model never carries the provisional preedit.
    assert!(
        !model.borrow().to_string().contains(&preedit),
        "composition must not touch the model"
    );
}
