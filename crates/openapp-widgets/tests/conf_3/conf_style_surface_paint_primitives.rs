//! **The list of "paints a surface" calls is DERIVED from the `Painter`
//! trait, never hand-picked** (card `styleable-adoption`, family 1).
//!
//! `surface_painters_without_any_style_axis` asks which widgets paint a look
//! nobody can override. It asked it of two needles — `fill_rect` /
//! `fill_rrect` — and a widget that paints its whole control out of CIRCLES
//! walked past: RadioGroup draws its ring, its dot and its hover halo with
//! `fill_circle` and was never asked for a style axis at all.
//!
//! A longer hand-picked list would only move the hole. So the arm below
//! reconciles `style_support::surface_primitives::CLASSIFICATION` against the
//! methods `pub trait Painter` actually declares: a primitive added to the
//! painter fails this arm until someone classifies it — "paints a surface", or
//! "not a surface" WITH the reason — and the axis roster then sees it for
//! free.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use crate::style_support::surface_primitives::{
    line_paints_a_surface, painter_methods_in, painter_trait_methods, Primitive, CLASSIFICATION,
};

#[test]
fn painter_method_census_does_not_select_the_private_sealing_trait() {
    let source = "mod sealed { pub trait Painter { fn private_record(&mut self); } }\n\
        pub trait Painter: sealed::Painter { fn save(&mut self); fn fill_rect(&mut self) {} }";
    assert_eq!(painter_methods_in(source), ["save", "fill_rect"]);
}

#[test]
fn every_painter_method_is_classified_surface_or_not() {
    let declared: BTreeSet<String> = painter_trait_methods().into_iter().collect();
    assert!(
        declared.len() > 20,
        "harness control: the `Painter` trait scan found {} methods — the reader is \
         broken, not the trait",
        declared.len()
    );
    let classified: BTreeSet<String> = CLASSIFICATION
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    let unclassified: Vec<_> = declared.difference(&classified).collect();
    let stale: Vec<_> = classified.difference(&declared).collect();
    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "the surface-primitive table and `Painter` have drifted — a primitive nobody \
         classified is a hole in `surface_painters_without_any_style_axis` (that is how \
         a widget painted out of circles walked past it):\n  declared by the painter, \
         not classified: {unclassified:?}\n  classified, no longer on the painter: \
         {stale:?}"
    );
}

/// Every classification carries its REASON when it is not a surface — a bare
/// "not a surface" is the exemption list this card refuses to keep.
#[test]
fn a_not_a_surface_answer_states_why() {
    let mute: Vec<&str> = CLASSIFICATION
        .iter()
        .filter_map(|(name, kind)| match kind {
            Primitive::NotSurface(reason) if reason.trim().len() < 8 => Some(*name),
            _ => None,
        })
        .collect();
    assert!(
        mute.is_empty(),
        "these primitives are excused from the surface scan without saying why: {mute:?}"
    );
}

/// Discriminator control: the derived needles see the call shapes the arm is
/// meant to see — including the circle that opened the hole — and do not fire
/// on a method classified as no surface.
#[test]
fn control_the_derived_needles_match_real_call_sites() {
    assert!(line_paints_a_surface(
        "ctx.painter.fill_circle(dot_center, outer_r, &Paint::Solid(ring_color));"
    ));
    assert!(line_paints_a_surface(
        "        ctx.painter.fill_rrect(rect, radius, &fill);"
    ));
    assert!(line_paints_a_surface(
        "ctx.painter.stroke_rrect(track_rect, r, &Paint::Solid(hairline), &Stroke::default());"
    ));
    assert!(!line_paints_a_surface(
        "ctx.painter.draw_paragraph(&para, origin);"
    ));
    assert!(!line_paints_a_surface("ctx.painter.push_layer(opacity);"));
}
