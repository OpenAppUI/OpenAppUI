//! dr-02 follow-up: zero inspector capture replaces the obsolete >=1 captured
//! paint per idle frame premise. Real inspector paint is guarded before tracing;
//! idle-skip may legitimately paint nothing. Retain no compounding observation
//! and no amplification as exact assertions over actual runtime draws.

use super::p4_26j_invariant_devtools_internal_tagging::{paint, paint_count, records, two_windows};
use openapp_platform::WindowId;

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=after a non-vacuous initial inspector paint, 60 further inspector frames add zero inspector-origin records to the inspected trace ring
#[test]
fn devtools_window_frames_do_not_compound_inspected_trace() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        assert!(
            paint(&mut app, inspector) > 0,
            "inspector must paint before steady-state measurement"
        );
        for _ in 0..60 {
            paint(&mut app, inspector);
            assert!(
                !records()
                    .iter()
                    .any(|r| r.origin_window.raw() == inspector.raw().get()),
                "no inspector frame may compound the observed ring, including idle-skip frames"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=60 actual inspector draws leave the already-observed inspected widget paint count unchanged, retaining positive baseline and exact isolation without demanding idle repaints
#[test]
fn devtools_draws_do_not_amplify_inspected_widget_paint() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        paint(&mut app, WindowId::MAIN);
        let before = paint_count(WindowId::MAIN);
        assert!(
            before > 0,
            "inspected paint baseline must be real and nonzero"
        );
        assert!(paint(&mut app, inspector) > 0, "inspector draw must run");
        for _ in 0..60 {
            paint(&mut app, inspector);
        }
        assert_eq!(
            paint_count(WindowId::MAIN),
            before,
            "observing via inspector draws must not cause additional inspected widget paint"
        );
        assert_eq!(
            paint_count(inspector),
            0,
            "inspector paint must remain suppressed"
        );
    });
}
