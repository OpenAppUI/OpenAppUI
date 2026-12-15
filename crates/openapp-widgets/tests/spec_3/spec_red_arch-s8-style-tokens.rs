//! Pseudo-state reads remain live and paint never writes its DISABLED input.
//! E08 intentionally shares model-editor style preparation in editor/metrics;
//! the shared owner must read the canonical geometry pseudo-state, and each
//! host must call it. Button keeps its local preparation. The original C100
//! prohibition on moving poll_disabled into pseudo_state_paint remains pinned.

#[path = "../support/editor_source_calls.rs"]
mod editor_delegation;
use std::fs;

fn widgets_src(rel: &str) -> String {
    fs::read_to_string(format!("{}/src/{rel}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|e| panic!("openapp-widgets: src/{rel} must be readable: {e}"))
}

fn pseudo_state_paint_src() -> String {
    widgets_src("pseudo_state_paint.rs")
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; cell=c100-1 × arch-s8; mechanism=actual editor style delegation reaches the canonical geometry pseudo-state read; paint never writes its DISABLED input
#[test]
fn pseudo_state_paint_owns_poll_disabled_arch_s8_4_1() {
    let shared = widgets_src("editor/metrics.rs");
    assert!(!shared.contains("poll_disabled"));
    assert!(editor_delegation::function_calls(
        &shared,
        "style",
        &["crate", "pseudo_state_paint", "read_pseudo_state_geometry"]
    ));
    for widget in ["button.rs", "text_field.rs", "text_area.rs"] {
        let src = widgets_src(widget);
        if widget == "button.rs" {
            assert!(src.contains("read_pseudo_state"));
        } else {
            assert!(
                editor_delegation::method_calls(
                    &src,
                    "",
                    "prepare_text_geometry",
                    &["crate", "editor", "metrics", "style"]
                ),
                "{widget}: actual preparation must consume the shared live pseudo-state owner"
            );
        }
        assert!(
            !src.contains("poll_disabled"),
            "[card w3-05] {widget} writes the DISABLED bit from its paint body \
             (`poll_disabled`) — the runtime produces it before paint; paint only reads."
        );
    }
    // (b) And is ABSENT from pseudo_state_paint.rs (the spec-violating
    //     extraction the old guard demanded must NOT have been performed).
    //     `pseudo_state_paint.rs` owns only the tint helpers + is_dark_cascade.
    let psp = pseudo_state_paint_src();
    assert!(
        !psp.contains("poll_disabled"),
        "[P4.9.9 T4 / c100-1] PHASE3_GAP_RESOLUTION C100 (binding `not_a_defect`): \
         `poll_disabled` MUST NOT appear in pseudo_state_paint.rs — extracting the \
         canonical preamble there is the spec VIOLATION the binding decision forbids. \
         This inverted guard now DEFENDS the binding decision: it fires RED if anyone \
         performs the forbidden extraction. pseudo_state_paint.rs owns only the tint \
         helper + is_dark_cascade."
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; cell=c100-1 × arch-s8; mechanism=the cascade_with_accessibility preamble step reaches widget paint bodies (button/text_field/text_area) through the ONE resolver resolve_style_slots (card style-one-storage) and is ABSENT from pseudo_state_paint.rs — C100 binding not_a_defect, inverted from the spec-violating extraction direction; AP18=re-implementing the preamble in pseudo_state_paint.rs re-REDs
/// **T4b — the preamble reaches the widget through the ONE resolver, not through
/// a `pseudo_state_paint.rs` copy.**
///
/// INVERTED from the pre-P4.9.9 guard
/// `pseudo_state_paint_owns_cascade_with_accessibility_arch_s8_4_1`.
#[test]
fn pseudo_state_paint_owns_cascade_with_accessibility_arch_s8_4_1() {
    assert!(widgets_src("button.rs").contains("resolve_style_slots"));
    let shared = widgets_src("editor/metrics.rs");
    assert!(editor_delegation::function_calls(
        &shared,
        "style",
        &["openapp_style", "resolve_style_slots"]
    ));
    for widget in ["text_field.rs", "text_area.rs"] {
        assert!(
            editor_delegation::method_calls(
                &widgets_src(widget),
                "",
                "prepare_text_geometry",
                &["crate", "editor", "metrics", "style"]
            ),
            "{widget}: preparation must reach the single style resolver through its shared owner"
        );
    }
    let psp = pseudo_state_paint_src();
    assert!(
        !psp.contains("cascade_with_accessibility"),
        "[P4.9.9 T4 / c100-1] PHASE3_GAP_RESOLUTION C100 (binding `not_a_defect`): \
         `cascade_with_accessibility` MUST NOT appear in pseudo_state_paint.rs — \
         extracting the canonical preamble there is the spec VIOLATION the binding \
         decision forbids. This inverted guard now DEFENDS the binding decision: it \
         fires RED if anyone performs the forbidden extraction."
    );
}

#[test]
fn editor_style_owner_detector_rejects_unwired_or_fake_reads() {
    let path = &["crate", "pseudo_state_paint", "read_pseudo_state_geometry"];
    assert!(editor_delegation::function_calls(
        "fn style() { crate::pseudo_state_paint::read_pseudo_state_geometry(ctx); }",
        "style",
        path
    ));
    for source in [
        "fn other() { crate::pseudo_state_paint::read_pseudo_state_geometry(ctx); }",
        "fn style() { /* crate::pseudo_state_paint::read_pseudo_state_geometry(ctx); */ }",
        "fn style() { let _ = \"crate::pseudo_state_paint::read_pseudo_state_geometry(ctx)\"; }",
        "fn style() { other::read_pseudo_state_geometry(ctx); }",
    ] {
        assert!(!editor_delegation::function_calls(source, "style", path));
    }
}
