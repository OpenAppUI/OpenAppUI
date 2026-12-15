//! **w5-140 — no widget produces a widget-dirty mark without a window.**
//!
//! The pending widget-dirty queue is keyed by the window (owner) each entry
//! belongs to. The unattributed bucket (`None`: an entry enqueued outside any
//! owner scope) is owed by EVERY window, so a producer there marks every
//! window's widget of a colliding id. Its one known producer —
//! `SceneView::request_self_repaint`, a programmatic pan outside any widget
//! body — names its window since w5-140. This leg pins that no roster widget,
//! and no roster overlay opened as a user opens it, enqueues an unowned entry
//! across its frames.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_signals::SignalRuntime;
use openapp_style::Theme;

use crate::common::on_main;
use crate::style_support::overlay::{self as lane, overlay_cases};
use crate::style_support::roster::roster;

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=census; mechanism=every roster widget mounted and driven through frames, and every roster overlay opened as a user opens it: the count of pending widget-dirty entries enqueued with NO owner (the unattributed bucket) does not grow
#[test]
fn no_roster_widget_enqueues_a_mark_without_a_window() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::test_font::install_test_font();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let mut offenders = Vec::new();
        let mut ran = 0;
        for case in roster() {
            let before = SignalRuntime::unattributed_pending_enqueues_for_test();
            let mut h = lane::mount(&theme, case.build);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let after = SignalRuntime::unattributed_pending_enqueues_for_test();
            ran += 1;
            if after != before {
                offenders.push(format!(
                    "{}: {} unowned entries across its frames",
                    case.name,
                    after - before
                ));
            }
        }
        for case in overlay_cases() {
            let before = SignalRuntime::unattributed_pending_enqueues_for_test();
            let mut h = lane::mount_with(&theme, case.build, case.customize);
            if let Some(r) = lane::locate(&h, case.type_name) {
                (case.open)(&mut h, r);
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let after = SignalRuntime::unattributed_pending_enqueues_for_test();
            ran += 1;
            if after != before {
                offenders.push(format!(
                    "{} (opened): {} unowned entries across its frames",
                    case.name,
                    after - before
                ));
            }
        }
        assert!(ran > 0, "precondition: the roster ran");
        assert!(
            offenders.is_empty(),
            "[w5-140] a widget enqueued a widget-dirty mark with no window (the unattributed bucket every window \
             applies to its own colliding id):\n{}",
            offenders.join("\n")
        );
    });
}
