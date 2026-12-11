//! **NumberField value-repaint pixel witness — an EXTERNAL `value.set(..)`
//! must re-render the digit under engaged partial repaint.**
//!
//! # The bug this pins (bughunt-58 #11)
//!
//! `NumberField::paint` read the bound value with `self.value.peek().unwrap()`
//! (number/mod.rs) — a NON-tracking read. `layout()` reads no signals
//! either, and the only `.get()`s in the file are on `is_disabled`. So
//! the field established NO reactive subscription to its own bound
//! value. The primary write path is an EXTERNAL `value.set(n)` on an
//! idle frame (a sibling widget, a model update, a form reset) — with
//! no subscription there is no reactive edge, hence no damage under
//! engaged partial repaint, hence a STALE painted number: the signal
//! holds `7` while the pixels still read `1`.
//!
//! Sibling widgets get this right: `time_picker.rs` reads
//! `self.value.get().unwrap()`, `progress.rs` reads `self.progress.get()`. The
//! fix is the one-token `peek()` -> `get()` at the paint-body read.
//!
//! # The witness
//!
//! Mount a `number_field(value=1)` (`.min(0).max(100)`), settle idle
//! under the ENGAGED partial-repaint path, snapshot the digit's ink in
//! the text region; then EXTERNALLY `value.set(7)` with NO event
//! dispatch (the idle-frame model-write path), pump, and assert the ink
//! CHANGED (the '1' glyph became the '7' glyph). Then `value.set(1)`,
//! pump, and assert it RESTORES — proving the repaint is driven by the
//! value edge, not a one-shot fluke.
//!
//! Pre-fix: the `.peek()` read subscribes to nothing, the external set
//! marks no widget dirty, the engaged frame repaints nothing in the
//! field region, and the ink stays the stale '1' -> `assert_ne!` fails.

#![forbid(unsafe_code)]

use openapp::{column, number_field, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

// The field mounts at the window top-left as the first (and only) child
// of a `column`, so its bounds are `(0, 0, 120, 28)` (the NumberField
// intrinsic size). Its text region begins at `x = 8` (the left pad) and
// the digit ink is vertically centered in the 28px field. This window
// spans the digit glyph and a little slack around it — comfortably to
// the LEFT of the 18px stepper strip on the right edge.
const INK_X0: f32 = 6.0;
const INK_X1: f32 = 32.0;
const INK_Y0: f32 = 4.0;
const INK_Y1: f32 = 24.0;

/// Snapshot every pixel in the digit-ink window as a flat RGBA vector.
/// Two DIFFERENT glyphs ('1' vs '7') produce different ink — different
/// covered pixels AND different coverage counts — so equal vectors mean
/// the region did not re-render.
fn ink_snapshot(harness: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    let mut y = INK_Y0;
    while y < INK_Y1 {
        let mut x = INK_X0;
        while x < INK_X1 {
            out.push(harness.pixel_at_logical(x, y));
            x += 1.0;
        }
        y += 1.0;
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=external value.set on an idle frame re-renders the NumberField digit under engaged partial repaint (paint-body value read must be a tracking .get(), establishing the value subscription that damages the field on an off-event write)
#[test]
fn external_value_set_repaints_the_number_field_digit() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(1));
        let field = number_field(value.clone())
            .min(0)
            .max(100)
            .step(1)
            // Steppers OFF so the whole 120px width is the field chrome +
            // text; the ink window stays clear of any stepper glyph.
            .show_steppers(false);

        let body = || WidgetApp::root(column().child(field));
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // The '1' glyph must actually have inked the region — otherwise
        // the whole comparison is vacuous (a blank-vs-blank pass).
        let bg = harness.pixel_at_logical(60.0, 14.0);
        let ink_one = ink_snapshot(&mut harness);
        assert!(
            ink_one.iter().any(|p| *p != bg),
            "fixture guard: the initial value '1' must paint SOME ink into the \
             text region ({},{})..({},{}); got a uniform region equal to the \
             field background {:?} — the probe window is misplaced.",
            INK_X0 as i32,
            INK_Y0 as i32,
            INK_X1 as i32,
            INK_Y1 as i32,
            bg
        );

        // EXTERNAL write, NO event dispatch — the idle-frame model-update
        // path (a form reset / sibling-driven set). Under a correct
        // tracking paint read this marks the field dirty and the engaged
        // frame repaints the digit.
        value.set(Some(7));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            value.peek().unwrap(),
            7,
            "fixture guard: external set landed on the signal"
        );

        let ink_seven = ink_snapshot(&mut harness);
        assert_ne!(
            ink_seven, ink_one,
            "external value.set(7) must REPAINT the field: the digit ink must \
             change from '1' to '7'. If equal, the paint body read the value \
             with a non-tracking .peek() — the external set established no \
             reactive edge, produced no damage under engaged partial repaint, \
             and the painted number is STALE (still '1')."
        );

        // Restore to '1' — the repaint must be value-edge-driven, not a
        // one-shot; the ink must return to the original '1' snapshot.
        value.set(Some(1));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            value.peek().unwrap(),
            1,
            "fixture guard: restore set landed"
        );

        let ink_restored = ink_snapshot(&mut harness);
        assert_eq!(
            ink_restored, ink_one,
            "restoring value.set(1) must repaint back to the original '1' ink — \
             the field must track the bound value on EVERY edge, not once."
        );
    });
}
