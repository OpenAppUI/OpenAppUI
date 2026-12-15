//! Every rejection has its own nextest identity for RED-before-helper evidence.
#[expect(
    unused_imports,
    reason = "the native frame exports are exercised by conf_4"
)]
#[path = "../support/canonical_outline_reference.rs"]
mod canonical_outline_reference;
#[path = "../support/outline_reference_control_fixtures.rs"]
mod fixtures;
use fixtures::Mutation;

#[test]
fn outline_rejects_one_pixel_target_translation() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Translation));
}
#[test]
fn outline_rejects_changed_radius() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Radius));
}
#[test]
fn outline_rejects_changed_stroke_width() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Width));
}
#[test]
fn outline_rejects_changed_paint() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Paint));
}
#[test]
fn outline_rejects_changed_paint_alpha() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Alpha));
}
#[test]
fn outline_rejects_incorrect_ctm_scroll() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Ctm));
}
#[test]
fn outline_rejects_wrong_window_clip() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Clip));
}
#[test]
fn outline_rejects_missing_candidate_stroke() {
    crate::common::on_main(|| fixtures::rejects(Mutation::Missing));
}
#[test]
fn outline_rejects_both_captures_missing_declared_stroke() {
    crate::common::on_main(fixtures::rejects_both_missing);
}
#[test]
fn outline_rejects_extra_candidate_stroke() {
    crate::common::on_main(|| fixtures::rejects(Mutation::ExtraStroke));
}
#[test]
fn outline_rejects_extra_noncandidate_ink_over_ring() {
    crate::common::on_main(|| fixtures::rejects(Mutation::ExtraNoncandidateInk));
}
#[test]
fn outline_rejects_naive_overlay_after_later_occluding_border() {
    crate::common::on_main(fixtures::ordered_occlusion);
}
#[test]
fn outline_fully_contained_reference_is_byte_identical() {
    crate::common::on_main(fixtures::contained_positive);
}

#[test]
fn outline_rejects_changed_active_layer_alpha() {
    crate::common::on_main(|| fixtures::rejects(Mutation::LayerAlpha));
}
#[test]
fn outline_rejects_foreign_owner_later_border_replayed_as_final_overlay() {
    crate::common::on_main(fixtures::foreign_ordered_occlusion);
}

#[test]
fn outline_declared_clips_and_layer_save_restore_match_native_bytes() {
    crate::common::on_main(fixtures::declared_clips_and_layers_match_native);
}

#[test]
fn outline_rejects_fully_occluded_extra_owned_rect_stroke() {
    crate::common::on_main(|| fixtures::rejects_occluded_stroke(fixtures::OccludedStroke::Rect));
}
#[test]
fn outline_rejects_fully_occluded_extra_owned_path_stroke() {
    crate::common::on_main(|| fixtures::rejects_occluded_stroke(fixtures::OccludedStroke::Path));
}
#[test]
fn outline_rejects_fully_occluded_extra_owned_glyph_stroke() {
    crate::common::on_main(|| fixtures::rejects_occluded_stroke(fixtures::OccludedStroke::Glyph));
}

#[test]
fn outline_rejects_compensating_foreign_ink_reordered_across_ring() {
    crate::common::on_main(fixtures::rejects_compensating_foreign_reorder);
}
#[test]
fn outline_rejects_native_damage_clip_installed_after_ring() {
    crate::common::on_main(fixtures::rejects_damage_clip_installed_after_stroke);
}

#[test]
fn outline_integral_ink_uses_exact_declared_raster_basis() {
    crate::common::on_main(fixtures::integral_ink_uses_exact_declared_raster_basis);
}
#[test]
fn outline_integral_ink_one_pixel_translation_stays_visible() {
    crate::common::on_main(fixtures::integral_ink_one_pixel_translation_stays_visible);
}
