//! **G75 / Card P1 — BEHAVIORAL witness: the headless harness models the
//! production AccessKit demand, and surfaces its own damage set.**
//!
//! ## What this pins
//!
//! GAPS G75 (`CoWriterOA/docs/GAPS.md`): a `HeadlessHarness` installs no live
//! AccessKit adapter, and a runtime with no installed handle historically read
//! the missing handle as the always-consuming `Incremental` phase — so every
//! headless keystroke built (and dropped) a document-scale `TreeUpdate`,
//! inflating perf numbers 2.3× over the VoiceOver-off frame the shipped app
//! actually runs (a consumer measured 5.25 ms headless vs 2.29 ms production
//! for the same keystroke). The fix flips the harness default to
//! [`HeadlessAxDemand::Inactive`] (production parity — VoiceOver off is the
//! shipped default) and lets an AX witness opt explicitly INTO the publishing
//! phase via `with_ax_demand(Incremental)`; it also surfaces
//! `HeadlessHarness::last_damage_rects()` so a damage-shape test reads the
//! frame's damage directly instead of spying on the painter.
//!
//! ## Band-aid-immune observables
//!
//! - `ax_publish_count()` counts REAL `TreeUpdate` forwards through the
//!   production `Runtime::tick` publish step into the harness's
//!   demand-modelling adapter — it is `0` under `Inactive` (the runtime builds
//!   nothing to forward — exactly the per-keystroke cost the default removes)
//!   and climbs per frame under `Incremental`. It is NOT a timing assertion.
//!   Each arm also proves the keystroke genuinely mutated the field, so
//!   "no publish" cannot pass by the frame having been a silent no-op.
//! - `last_damage_rects()` is asserted EQUAL to the runtime's own
//!   `last_damage_rects_for_test()` pass-through, and discriminated by
//!   bounding-box coverage: a narrow caret sliver (partial arm) vs a
//!   whole-window rect (full-repaint arm).
//!
//! ## AP#18 load-bearing
//!
//! Reverting the `set_headless_ax_demand(MAIN, Inactive)` default install in
//! `HeadlessHarness::with_scale_factor` reverts the MAIN runtime to the
//! no-adapter → implicit-`Incremental` HEAD behavior, so
//! `default_harness_performs_no_ax_build_across_keystrokes` goes RED
//! (`ax_publish_count()` climbs). Reverting the `WidgetApp::last_damage_rects`
//! forwarding body reds the two damage arms.
//!
//! ## DO NOT WEAKEN
//!
//! Do not drop the "field actually changed" cross-checks (they are what makes
//! the zero-publish assertion honest), do not relax the count arms to `>= 0`,
//! and do not delete the pass-through equality on the damage arms.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{HeadlessAxDemand, Key, Modifiers, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim house idiom). ─────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};

type FieldHandle = openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>;

/// Build a one-field app + return `(WidgetApp, field handle)`. The caller wraps
/// the returned `WidgetApp` in a harness (default or demand-chained) so both
/// demand arms share the identical widget tree.
fn build_app() -> (WidgetApp, FieldHandle) {
    set_reduce_motion_for_test(false);
    openapp_text::install_default_text_model_registry_factory();
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "seed".to_string(),
    )));
    let handle = builder.handle();
    let field = builder.build();
    let body = || WidgetApp::root(column().child(text("label")).child(field));
    (WidgetApp::new_once(body), handle)
}

fn field_value(handle: &FieldHandle) -> String {
    handle.text().with(str::to_owned)
}

/// Union bounding box of a damage rect list (logical px), or `None` when empty.
fn bbox(rects: &[Rect]) -> Option<Rect> {
    rects.iter().copied().reduce(|a, b| {
        let min_x = a.origin.x.min(b.origin.x);
        let min_y = a.origin.y.min(b.origin.y);
        let max_x = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
        let max_y = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
        Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    })
}

fn window_area() -> f32 {
    WIN.width * WIN.height
}

// ════════════════════════════════════════════════════════════════════════

/// **The DEFAULT harness performs NO AX tree build on a keystroke** — the
/// VoiceOver-off production steady state. `ax_publish_count()` stays flat at
/// `0` across several real keystrokes, even though each keystroke genuinely
/// mutated the field (so the zero is "built nothing", not "did nothing").
#[test]
fn default_harness_performs_no_ax_build_across_keystrokes() {
    on_main(|| {
        let (app, handle) = build_app();
        let mut h = HeadlessHarness::new(app, WIN);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let _ = h.click(field_id);

        assert_eq!(
            h.ax_publish_count(),
            0,
            "G75: the default (Inactive) harness must build no AccessKit tree \
             through mount + focus — the VoiceOver-off production steady state"
        );

        let before = field_value(&handle);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "abc";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick();
            }
        };
        let after = field_value(&handle);

        assert_ne!(
            before, after,
            "precondition: the keystrokes must have really mutated the field, \
             so 'no publish' is 'built nothing', not 'nothing happened'"
        );
        assert_eq!(
            h.ax_publish_count(),
            0,
            "G75 CORE: a default-harness keystroke must build NO document-scale \
             TreeUpdate (the 2.3× headless perf inflation this card removes); \
             ax_publish_count climbed to {}",
            h.ax_publish_count()
        );
    });
}

/// **`with_ax_demand(Incremental)` restores publishing** — the phase every AX
/// witness authored before G75 implicitly relied on. The build count climbs
/// once the demand is stated, and keeps climbing across keystrokes.
#[test]
fn with_ax_demand_incremental_restores_ax_publishing() {
    on_main(|| {
        let (app, handle) = build_app();
        let mut h = HeadlessHarness::new(app, WIN).with_ax_demand(HeadlessAxDemand::Incremental);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let _ = h.click(field_id);

        // Warmup + focus already forwarded updates under the active phase.
        let base = h.ax_publish_count();
        assert!(
            base > 0,
            "G75: with an Incremental demand the runtime builds + forwards a \
             TreeUpdate every frame; warmup should have published at least once"
        );

        let before = field_value(&handle);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "xyz";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick();
            }
        };
        let after = field_value(&handle);
        assert_ne!(before, after, "precondition: keystrokes mutated the field");

        assert!(
            h.ax_publish_count() > base,
            "G75: each keystroke frame under Incremental must build + forward a \
             fresh TreeUpdate; count did not climb past the warmup base {base}"
        );
    });
}

/// **`last_damage_rects()` surfaces a NARROW partial damage** — a caret-blink
/// sliver, equal to the runtime's own damage set, and far smaller than the
/// whole window.
#[test]
fn last_damage_rects_surfaces_partial_caret_sliver() {
    on_main(|| {
        let (app, handle) = build_app();
        let mut h = HeadlessHarness::new(app, WIN);
        assert!(
            h.partial_repaint_engaged(),
            "precondition: the partial-repaint gate must be engaged for a \
             sliver to be observable (else every frame is a full repaint)"
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let _ = h.click(field_id);

        // Advance ~one blink period so the focus-gated caret toggles: that
        // frame damages ONLY the caret sliver.
        let mut saw_sliver = false;
        for _ in 0..8 {
            h.advance(Duration::from_millis(300));
            let rects = h.last_damage_rects();
            // Pass-through fidelity: the harness method mirrors the runtime.
            let runtime_rects = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .last_damage_rects_for_test();
            assert_eq!(
                rects, runtime_rects,
                "HeadlessHarness::last_damage_rects must be a faithful \
                 pass-through of Runtime::last_damage_rects_for_test"
            );
            if let Some(b) = bbox(&rects) {
                let area = b.size.width * b.size.height;
                if !rects.is_empty() && area < 0.25 * window_area() {
                    saw_sliver = true;
                    break;
                }
            }
        }
        assert!(
            saw_sliver,
            "expected a partial-damage frame whose damage covers a sub-region \
             (a caret sliver) far smaller than the whole window"
        );
    });
}

/// **`last_damage_rects()` surfaces a WHOLE-WINDOW full repaint** — a resize
/// re-arms the full clear; that frame's damage set is a single window-covering
/// rect, again equal to the runtime pass-through.
#[test]
fn last_damage_rects_surfaces_full_window_repaint() {
    on_main(|| {
        let (app, handle) = build_app();
        let mut h = HeadlessHarness::new(app, WIN);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let _ = h.click(field_id);

        // Force a full repaint: resize the window + re-lay-out, then tick.
        let grown = Size {
            width: WIN.width + 120.0,
            height: WIN.height + 80.0,
        };
        h.resize(grown);
        let _ = h.dispatch_event(&UiEvent::Resize { new_size: grown });
        h.tick();

        let rects = h.last_damage_rects();
        let runtime_rects = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .last_damage_rects_for_test();
        assert_eq!(
            rects, runtime_rects,
            "HeadlessHarness::last_damage_rects must mirror the runtime damage set"
        );
        assert!(
            h.last_frame_was_full_clear(),
            "precondition: the post-resize frame must take the full-clear path"
        );
        let b = bbox(&rects).expect("a full-repaint frame has a non-empty damage set");
        let grown_area = grown.width * grown.height;
        let area = b.size.width * b.size.height;
        assert!(
            area >= 0.8 * grown_area,
            "a full-repaint damage set must cover ~the whole (grown) window; \
             covered {area} of {grown_area}"
        );
    });
}
