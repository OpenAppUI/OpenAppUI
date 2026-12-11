//! **w13 (`with_theme` C1)** — `conf_styleable_builders_materialize_slots`.
//!
//! Pins the [`StyleSlots`] carrier + the [`Styleable`] consuming-builder trait
//! (`with_theme` SPEC §Q9 / §Public API `style_slots.rs`):
//!
//! - each of the five builders (`style` / `hover_style` / `focus_style` /
//!   `active_style` / `disabled_style`) sets EXACTLY its one slot and leaves the
//!   other four `None`;
//! - [`StyleSlots::any_explicit`] is `false` on the default carrier and `true`
//!   after ANY single builder (the `theme_default_styles` gate's successor).
//!
//! (CARD B1 removed `StyleSlots::from_palette` / `from_text_field_palette` — the
//! frame-palette fallback pack is now produced directly by
//! `openapp_style::defaults::button_slots` / `text_field_slots` from tokens, so
//! those two builder-materialization legs are retired.)
//!
//! # RED-first evidence (AP#18 revert-replay)
//!
//! These behaviors are NEW (the trait + carrier did not exist pre-C1). RED was
//! confirmed by revert-replay against the production lines:
//!
//! - Revert `Styleable::hover_style` to write `self.style_slots_mut().base`
//!   (the wrong slot) ⇒ `each_builder_sets_exactly_its_slot` RED at
//!   "hover_style must set ONLY the hover slot".
//! - Revert `StyleSlots::any_explicit` to `self.base.is_some()` (drop the
//!   other four disjuncts) ⇒ `any_explicit_is_false_by_default_true_after_any`
//!   RED at the `.disabled_style(..)` arm.
//! - Revert `StyleSlots::from_palette`'s `focus: Some(p.focus.clone())` to
//!   `focus: None` ⇒ `from_palette_is_all_some_and_matches` RED at the focus
//!   assertion.

use openapp_style::{Style, StyleProps, StyleSlots, StyleTarget, Styleable};

/// Minimal styleable fixture — the smallest thing that can carry a
/// `StyleSlots` and expose the two required accessors, so the five default
/// builders are exercised end-to-end.
#[derive(Default)]
struct Fixture {
    slots: StyleSlots<StyleProps>,
}

impl Styleable for Fixture {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    /// The fixture honours everything, so a builder write is never rejected
    /// for lack of support (the rejection rule has its own arms).
    fn supports(&self, _target: StyleTarget) -> bool {
        true
    }
}

fn probe() -> Style {
    Style::default().with_opacity(0.5)
}

#[test]
fn each_builder_sets_exactly_its_slot() {
    // .style() → base only.
    let f = Fixture::default().style(probe());
    assert!(
        f.style_slots().base.is_some(),
        "style() must set the base slot"
    );
    assert!(f.style_slots().hover.is_none());
    assert!(f.style_slots().focus.is_none());
    assert!(f.style_slots().active.is_none());
    assert!(f.style_slots().disabled.is_none());

    // .hover_style() → hover only.
    let f = Fixture::default().hover_style(probe());
    assert!(
        f.style_slots().hover.is_some(),
        "hover_style must set ONLY the hover slot"
    );
    assert!(f.style_slots().base.is_none());
    assert!(f.style_slots().focus.is_none());
    assert!(f.style_slots().active.is_none());
    assert!(f.style_slots().disabled.is_none());

    // .focus_style() → focus only.
    let f = Fixture::default().focus_style(probe());
    assert!(
        f.style_slots().focus.is_some(),
        "focus_style must set ONLY the focus slot"
    );
    assert!(f.style_slots().base.is_none());
    assert!(f.style_slots().hover.is_none());
    assert!(f.style_slots().active.is_none());
    assert!(f.style_slots().disabled.is_none());

    // .active_style() → active only.
    let f = Fixture::default().active_style(probe());
    assert!(
        f.style_slots().active.is_some(),
        "active_style must set ONLY the active slot"
    );
    assert!(f.style_slots().base.is_none());
    assert!(f.style_slots().hover.is_none());
    assert!(f.style_slots().focus.is_none());
    assert!(f.style_slots().disabled.is_none());

    // .disabled_style() → disabled only.
    let f = Fixture::default().disabled_style(probe());
    assert!(
        f.style_slots().disabled.is_some(),
        "disabled_style must set ONLY the disabled slot"
    );
    assert!(f.style_slots().base.is_none());
    assert!(f.style_slots().hover.is_none());
    assert!(f.style_slots().focus.is_none());
    assert!(f.style_slots().active.is_none());
}

#[test]
fn any_explicit_is_false_by_default_true_after_any() {
    assert!(
        !StyleSlots::<StyleProps>::default().any_explicit(),
        "a default carrier has no explicit override (the gate's `true`/themed-default state)"
    );
    // Each single builder flips it (one arm per slot — fences a
    // drop-a-disjunct revert of `any_explicit`).
    assert!(Fixture::default()
        .style(probe())
        .style_slots()
        .any_explicit());
    assert!(Fixture::default()
        .hover_style(probe())
        .style_slots()
        .any_explicit());
    assert!(Fixture::default()
        .focus_style(probe())
        .style_slots()
        .any_explicit());
    assert!(Fixture::default()
        .active_style(probe())
        .style_slots()
        .any_explicit());
    assert!(
        Fixture::default()
            .disabled_style(probe())
            .style_slots()
            .any_explicit(),
        "disabled_style alone must make any_explicit() true"
    );
}
