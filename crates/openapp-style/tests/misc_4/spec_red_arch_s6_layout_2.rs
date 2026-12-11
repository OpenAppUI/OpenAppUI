//! ARCH §6.5 anti-drift guards — `gap` is a layout-CONTAINER argument, NOT a
//! per-widget cascade `Style` / `StyleField`.
//!
//! (Filename retains the historical `spec_red_arch_s6_layout_2` name — it is
//! cross-referenced by `spec_red_p57_theme_spec.rs` and predates this flip, so
//! renaming would churn that reference for no benefit. These are GREEN
//! anti-drift guards now, no longer RED spec-backlog.)
//!
//! ## History — why these were RED, and why they are now GREEN
//!
//! These two guards were authored 2026-05-31 (`f64f0846`, "red-spec backlog
//! for missing Phase 0-4 architecture features") against an EARLIER
//! `docs/ARCHITECTURE.md` §6.5 gloss that listed `gap` among the
//! layout-invalidation triggers — *"(size, gap, padding)"* — and so they
//! RED-pinned a then-"missing" `StyleField::Gap`.
//!
//! Three days later, **commit `e146efde` [C61] CORRECTED §6.5** to remove that
//! gloss, stating explicitly: *"there is no `Style::gap` StyleField; `gap` is a
//! `LayoutCtx::flex(direction, gap)` argument, not a cascade-resolved
//! StyleField."* The code was always right — the §6.5 prose was the drift, and
//! C61 fixed it. The backlog guards were never updated, leaving them as STALE
//! RED tests asserting a requirement the authoritative doc now DENIES (it was
//! re-affirmed by the P4.15 Taffy rewrite of §6.5, which kept the C61 note).
//!
//! The style-airtight campaign (WF-1 adjudication) flips them to their CORRECT
//! polarity: GREEN anti-drift guards pinning the C61-corrected contract. `gap`
//! is set on the flex/grid CONTAINER (`FlexBuilder::gap` / `GridBuilder::gap`
//! in `openapp-layout`, stamped into `taffy` and finitized there) — a property
//! of the layout ALGORITHM a container runs. That is distinct from the
//! per-widget box-model field (`padding`) which DOES cascade because it
//! describes a single widget's OWN box. (`margin` / `min`/`max` were retired
//! from `Style` to the layout-native `Widget::layout_style()` path — they are
//! sourced per-widget, not cascaded.) Neither `Style` nor its 1:1 mirror
//! `StyleField` carries `gap`.
//!
//! If a future architecture genuinely makes `gap` a cascade field, BOTH §6.5
//! and these guards must change together (the guards go RED, forcing the
//! reconcile) — that is exactly the anti-drift they now provide.

use std::fs;

use super::style_schema_source;

/// Read a source file relative to this crate's manifest dir.
fn read_src(rel: &str) -> String {
    fs::read_to_string(format!("{}/{rel}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|e| panic!("{rel} must be readable from openapp-style/: {e}"))
}

/// §6.5 (C61-corrected): `StyleField` has NO `Gap` variant and `classify` has
/// no `Gap` arm — `gap` is a layout-container argument, not a cascade field.
///
/// Anti-drift: introducing `StyleField::Gap` (or a `Gap => ...` classify arm)
/// flips this RED, forcing a reconcile with §6.5 (and it would also break
/// `field_tag_exhaustive.rs`'s `assert_eq!(all_variants.len(), 18)`). The check
/// is deliberately strict — `field_tag.rs` is the tiny, machine-mirror dirty-bit
/// classifier, so ANY `gap` token (variant, arm, or a comment drifting toward
/// adding one) is worth surfacing.
#[test]
fn style_field_has_no_gap_variant_gap_is_a_flex_arg_not_a_cascade_field() {
    let src = read_src("src/field_tag.rs");
    assert!(
        !src.to_lowercase().contains("gap"),
        "ARCH §6.5 (C61-corrected, commit e146efde) states there is NO \
         `Style::gap` StyleField — `gap` is a `LayoutCtx::flex(direction, gap)` \
         container argument, not a cascade-resolved field. `field_tag.rs` must \
         declare no `Gap` variant and no `Gap` classify arm. If you are \
         intentionally moving gap into the cascade, update §6.5 + this guard \
         together (and `field_tag_exhaustive.rs`'s 18-variant count)."
    );
}

/// Companion (the source-of-truth side): the `Style` struct — which
/// `StyleField` mirrors 1:1 — carries no `gap` field either, unlike its
/// box-model sibling `padding`. Pins the FIELD-TAG INVARIANT
/// Gap-free at its root per the C61-corrected §6.5.
#[test]
fn style_struct_has_no_gap_field_per_corrected_arch_6_5() {
    let fields = style_schema_source::generated_fields(
        &read_src("src/style.rs"),
        &read_src("src/style_fields.rs"),
        "Style",
    )
    .expect("real generated Style declaration and equality");
    assert!(
        fields.iter().any(|(name, _, _)| name == "padding"),
        "positive box-field premise"
    );
    assert!(
        !fields.iter().any(|(name, _, _)| name == "gap"),
        "ARCH §6.5 (C61-corrected) — `gap` is not a per-widget cascade property: \
         the `Style` struct must carry no `gap` field (unlike `padding`, \
         which describes a single widget's own box and DOES cascade). `gap` lives on \
         the flex/grid CONTAINER builder. Adding `Style::gap` must reconcile §6.5 \
         + this guard."
    );
}
