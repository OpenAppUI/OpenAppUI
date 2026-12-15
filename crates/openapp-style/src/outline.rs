//! [`Outline`] — a ring drawn OUTSIDE a widget's box that never moves layout
//! (the CSS `outline`), and the ONE geometry function every painter reads
//! ([`Outline::ring_rect`] / [`ResolvedOutline::ring_rect`], one shared body).
//!
//! The stock focus indicator is an outline: every stock pack's `focus` slot
//! carries [`crate::defaults::focus_outline`], sized by the
//! [`crate::FocusRing`] theme tokens. An outline is RESET (not inherited),
//! like `border`, and PAINT-ONLY: it is never read by measure or layout, so a
//! focused widget solves to the same bounds as an unfocused one.

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Insets, Size};
use openapp_paint::Color;

use crate::{Theme, ThemeColor};

/// A ring DECLARATION around a widget's box: `color` (which may name a theme
/// role), stroke `width`, and the `offset` gap between the box edge and the
/// ring's inner edge.
///
/// # Why the declaration keeps the name
///
/// Same arrangement as [`Border`](crate::Border): what an app author types
/// keeps the friendly name, and [`ResolvedOutline`] — produced only by
/// [`Self::resolve`] — is what painters take. `Shadow` is the one deliberate
/// exception in the family (its resolved type lives in the theme-ignorant
/// paint crate, so there the declaration takes the new name, `ShadowStyle`).
///
/// # What a declaration can and cannot answer
///
/// The geometry is colour-free and answerable here: [`Self::stroke_width`],
/// [`Self::ring_rect`], [`Self::inside`]. Whether
/// the ring puts ink on the screen is NOT — a role's alpha belongs to a theme
/// the declaration has not met — so `is_visible()` and the exact `reach()`
/// live on [`ResolvedOutline`]. A caller with no theme (damage arithmetic)
/// asks [`Self::declared_reach`], which answers conservatively.
///
/// Build one with [`Self::new`] (or start from [`Self::NONE`]); the fields
/// stay public for reading and in-place edits. Every reader goes
/// through the hardened accessors, so hostile values degrade to "no ring"
/// rather than to non-finite geometry:
///
/// * a non-finite or negative `width` paints nothing;
/// * a non-finite `offset` is `0.0`; a negative `offset` draws the ring
///   INSIDE the box (the CSS `outline-offset` meaning), and the ring never
///   inverts past the box centre.
///
/// [`Outline::NONE`] is the cascade-reset default. In a `focus` state slot,
/// `Some(Outline::NONE)` is the explicit way to remove the stock focus ring
/// (see [`crate::Style::outline`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Outline {
    /// Ring colour, carried UNRESOLVED. Alpha governs visibility — but only
    /// once it has met a theme, which is why visibility is asked of
    /// [`ResolvedOutline`] and not here.
    pub color: ThemeColor,
    /// Ring stroke width in logical pixels.
    pub width: f32,
    /// Gap between the box edge and the ring's inner edge, in logical pixels.
    pub offset: f32,
}

/// A ring with its colour RESOLVED against the theme that paints it.
///
/// Produced only by [`Outline::resolve`] (reached from a computed style
/// through `ComputedStyle::outline(theme)`). The painter and the exact damage
/// reach take this, so "can this be asked without a theme?" is a question the
/// types answer rather than a convention.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ResolvedOutline {
    /// Ring colour. Alpha governs visibility.
    pub color: Color,
    /// Ring stroke width in logical pixels.
    pub width: f32,
    /// Gap between the box edge and the ring's inner edge, in logical pixels.
    pub offset: f32,
}

impl Outline {
    /// No ring: zero width, transparent, no offset. The cascade-reset default.
    pub const NONE: Outline = Outline {
        color: ThemeColor::Literal(Color::from_rgba_u32(0x00_00_00_00)),
        width: 0.0,
        offset: 0.0,
    };

    /// A ring of `width`, `offset` outside the box, in `color` (a literal or
    /// a theme role).
    pub fn new(width: f32, offset: f32, color: impl Into<ThemeColor>) -> Self {
        Self {
            color: color.into(),
            width,
            offset,
        }
    }

    /// This ring with its colour resolved against `theme`.
    pub fn resolve(&self, theme: &Theme) -> ResolvedOutline {
        ResolvedOutline {
            color: self.color.resolve(theme),
            width: self.width,
            offset: self.offset,
        }
    }

    /// The hardened stroke width: a non-finite or negative width is `0.0`.
    pub fn stroke_width(&self) -> f32 {
        stroke_width_of(self.width)
    }

    /// **THE ring geometry** — see [`ResolvedOutline::ring_rect`]; one shared
    /// body, colour-free, so the declaration and the resolved ring can never
    /// disagree about where the ring sits.
    /// The ring stays in the input rectangle's coordinate space; this operation
    /// expands a shape and performs no coordinate-frame crossing.
    ///
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Rect, Window};
    /// use openapp_style::Outline;
    /// let committed = Rect::<Committed>::new(10.0, 20.0, 80.0, 40.0);
    /// let _: Rect<Window> = Outline::NONE.ring_rect(committed, 4.0).0;
    /// ```
    pub fn ring_rect<S>(&self, bounds: Rect<S>, corner_radius: f32) -> (Rect<S>, f32) {
        ring_rect_of(self.width, self.offset, bounds, corner_radius)
    }

    /// The same ring mirrored INSIDE the box — see
    /// [`ResolvedOutline::inside`].
    #[must_use]
    pub fn inside(self) -> Outline {
        Outline {
            offset: inside_offset(self.width, self.offset),
            ..self
        }
    }

    /// How far this ring's ink COULD reach outside the box, per edge,
    /// answered without a theme: the reach ASSUMING the ring is visible.
    ///
    /// For damage arithmetic that has no theme and must not grow one (the
    /// armed reach a widget adds to its `paint_overflow` every frame). It is
    /// conservative by construction: a declared ring whose colour resolves
    /// transparent still reports its reach. Over-reporting only widens damage;
    /// under-reporting would clip a ring. Where a theme IS in hand, resolve
    /// and ask the exact [`ResolvedOutline::reach`].
    pub fn declared_reach(&self) -> Insets {
        reach_of(self.width, self.offset)
    }
}

impl ResolvedOutline {
    /// A resolved ring of `width`, `offset` outside the box, in the concrete
    /// `color`. The framework produces these through [`Outline::resolve`];
    /// this is the spelling for a test or a painter that already holds a
    /// concrete colour.
    pub fn new(width: f32, offset: f32, color: Color) -> Self {
        Self {
            color,
            width,
            offset,
        }
    }

    /// No ring: zero width, transparent, no offset.
    pub const NONE: ResolvedOutline = ResolvedOutline {
        color: Color::from_rgba_u32(0x00_00_00_00),
        width: 0.0,
        offset: 0.0,
    };

    /// The hardened stroke width: a non-finite or negative width is `0.0`.
    pub fn stroke_width(&self) -> f32 {
        stroke_width_of(self.width)
    }

    /// Whether this ring paints any pixel: a positive finite width and a
    /// non-transparent colour. Only answerable once resolved.
    pub fn is_visible(&self) -> bool {
        self.stroke_width() > 0.0 && self.color.a() != 0
    }

    /// **THE ring geometry** — the stroke CENTRE-LINE rect and its corner
    /// radius for a ring around `bounds` whose own corner radius is
    /// `corner_radius`.
    ///
    /// The centre line sits `offset + width / 2` outside `bounds`, so the
    /// ring's inner edge is exactly `offset` away from the box. The radius
    /// grows by the same distance, so a rounded box gets a concentric ring, a
    /// pill stays a pill and a circle stays a circle; a square box (radius
    /// `0.0`) keeps square ring corners. A negative distance (an inset ring)
    /// never inverts the rect: it stops at the box centre.
    pub fn ring_rect<S>(&self, bounds: Rect<S>, corner_radius: f32) -> (Rect<S>, f32) {
        ring_rect_of(self.width, self.offset, bounds, corner_radius)
    }

    /// The same ring MIRRORED inside the box: its outer edge lies `offset`
    /// inside the box edge, as its inner edge lies `offset` outside it when
    /// drawn outside (`offset' = -(offset + width)`). Never outside the box.
    /// For full-bleed widgets — a toolbar, a tree, a list, a header row —
    /// whose outside edge is clipped by the window or a scroll viewport, or
    /// would overlap the neighbouring row. The gap is the SAME token either
    /// way (one mechanism, one token — a theme that moves its
    /// ring moves the inside ring too). Geometry still comes from
    /// [`Self::ring_rect`].
    #[must_use]
    pub fn inside(self) -> ResolvedOutline {
        ResolvedOutline {
            offset: inside_offset(self.width, self.offset),
            ..self
        }
    }

    /// How far the ring's ink reaches outside the box, per edge — the
    /// outset a widget adds to its `paint_overflow` so partial repaint
    /// both draws a new ring and erases an old one. Includes one logical
    /// pixel of antialiasing; an invisible ring, or a ring that lies
    /// entirely inside the box ([`Self::inside`]), reaches nothing.
    pub fn reach(&self) -> Insets {
        if !self.is_visible() {
            return Insets::ZERO;
        }
        reach_of(self.width, self.offset)
    }
}

impl Default for Outline {
    fn default() -> Self {
        Self::NONE
    }
}

impl Default for ResolvedOutline {
    fn default() -> Self {
        Self::NONE
    }
}

// The colour-free half, shared by the declaration and the resolved ring so
// the two can never disagree about geometry.

fn stroke_width_of(width: f32) -> f32 {
    openapp_geo::finitize_length(width)
}

fn offset_of(offset: f32) -> f32 {
    openapp_geo::finite_or(offset, 0.0)
}

/// The inside ring's offset: the outside gap mirrored inward (a negative
/// declared gap counts as none, so the ring never leaves the box).
fn inside_offset(width: f32, offset: f32) -> f32 {
    -(offset_of(offset).max(0.0) + stroke_width_of(width))
}

fn ring_rect_of<S>(width: f32, offset: f32, bounds: Rect<S>, corner_radius: f32) -> (Rect<S>, f32) {
    let d = offset_of(offset) + stroke_width_of(width) * 0.5;
    let half_w = bounds.size.width * 0.5;
    let half_h = bounds.size.height * 0.5;
    // An inset ring stops at the centre on each axis independently.
    let dx = d.max(-half_w);
    let dy = d.max(-half_h);
    let rect = Rect {
        origin: Point::new(bounds.origin.x - dx, bounds.origin.y - dy),
        size: Size {
            width: (bounds.size.width + 2.0 * dx).max(0.0),
            height: (bounds.size.height + 2.0 * dy).max(0.0),
        },
    };
    let r = bounds.normalized_corner_radius(openapp_geo::finitize_length(corner_radius));
    let radius = if r > 0.0 { (r + d).max(0.0) } else { 0.0 };
    (rect, rect.normalized_corner_radius(radius))
}

/// The reach of a ring ASSUMING it inks: its outer edge plus one logical
/// pixel of antialiasing; nothing for a zero-width ring or one lying entirely
/// inside the box.
fn reach_of(width: f32, offset: f32) -> Insets {
    let w = stroke_width_of(width);
    if w <= 0.0 {
        return Insets::ZERO;
    }
    let outer = offset_of(offset) + w;
    if outer <= 0.0 {
        return Insets::ZERO;
    }
    Insets::uniform(outer + 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(x, y),
            size: Size {
                width: w,
                height: h,
            },
        }
    }

    fn ring(width: f32, offset: f32) -> ResolvedOutline {
        Outline::new(width, offset, Color::rgb(0, 0, 0xFF)).resolve(&Theme::light())
    }

    #[test]
    fn ring_expansion_preserves_local_and_committed_spaces() {
        use openapp_geo::space::{Committed, Local};
        let declaration = Outline::new(2.0, 2.0, Color::rgb(0, 0, 255));
        let local: Rect<Local> = Rect::new(10.0, 20.0, 40.0, 20.0);
        let committed: Rect<Committed> = Rect::new(70.0, 90.0, 40.0, 20.0);
        let (local_ring, local_radius): (Rect<Local>, f32) = declaration.ring_rect(local, 4.0);
        let (committed_ring, committed_radius): (Rect<Committed>, f32) = declaration
            .resolve(&Theme::light())
            .ring_rect(committed, 4.0);
        assert_eq!(local_ring, Rect::<Local>::new(7.0, 17.0, 46.0, 26.0));
        assert_eq!(
            committed_ring,
            Rect::<Committed>::new(67.0, 87.0, 46.0, 26.0)
        );
        assert_eq!((local_radius, committed_radius), (7.0, 7.0));
    }

    #[test]
    fn none_is_invisible_and_reaches_nothing() {
        let none = Outline::NONE.resolve(&Theme::light());
        assert!(!none.is_visible());
        assert_eq!(none.reach(), Insets::ZERO);
        assert_eq!(none, ResolvedOutline::NONE);
        assert_eq!(Outline::NONE.declared_reach(), Insets::ZERO);
        assert_eq!(Outline::default(), Outline::NONE);
        // `NONE` is a `const` at every reset site, so the role-capable colour
        // staying const-constructible is load-bearing.
        const _: Outline = Outline::NONE;
    }

    #[test]
    fn centre_line_sits_offset_plus_half_width_outside() {
        let (r, radius) = ring(2.0, 2.0).ring_rect(rect(10.0, 10.0, 40.0, 20.0), 4.0);
        assert_eq!(r, rect(7.0, 7.0, 46.0, 26.0));
        assert_eq!(radius, 7.0);
    }

    #[test]
    fn pill_stays_pill_and_square_stays_square() {
        let (r, radius) = ring(2.0, 2.0).ring_rect(rect(0.0, 0.0, 60.0, 20.0), 10.0);
        assert_eq!(radius, r.size.height * 0.5);
        let (_, square) = ring(2.0, 2.0).ring_rect(rect(0.0, 0.0, 60.0, 20.0), 0.0);
        assert_eq!(square, 0.0);
    }

    #[test]
    fn hostile_values_degrade_to_no_ring_or_zero_offset() {
        for w in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            assert!(!ring(w, 2.0).is_visible(), "width {w}");
            assert_eq!(ring(w, 2.0).reach(), Insets::ZERO);
            assert_eq!(
                Outline::new(w, 2.0, Color::rgb(0, 0, 0xFF)).declared_reach(),
                Insets::ZERO
            );
        }
        let (r, radius) = ring(2.0, f32::NAN).ring_rect(rect(0.0, 0.0, 10.0, 10.0), f32::NAN);
        assert_eq!(r, rect(-1.0, -1.0, 12.0, 12.0));
        assert_eq!(radius, 0.0);
    }

    #[test]
    fn an_inset_ring_never_inverts() {
        let (r, _) = ring(2.0, -100.0).ring_rect(rect(0.0, 0.0, 40.0, 20.0), 4.0);
        assert!(r.size.width >= 0.0 && r.size.height >= 0.0);
        assert_eq!(r.origin, Point::new(20.0, 10.0));
    }

    #[test]
    fn an_inside_ring_stays_within_the_box() {
        let b = rect(0.0, 0.0, 100.0, 24.0);
        let (r, _) = ring(2.0, 2.0).inside().ring_rect(b, 0.0);
        // The 2px gap mirrored inward: centre line 3px inside, so the 2px
        // stroke spans [2, 4] from each edge.
        assert_eq!(r, rect(3.0, 3.0, 94.0, 18.0));
        assert_eq!(ring(2.0, 2.0).inside().reach(), Insets::ZERO);
        // The declaration's `inside()` is the same geometry.
        let decl = Outline::new(2.0, 2.0, Color::rgb(0, 0, 0xFF)).inside();
        assert_eq!(decl.ring_rect(b, 0.0), (r, 0.0));
        assert_eq!(decl.declared_reach(), Insets::ZERO);
    }

    /// The inside ring follows the ring token: a larger gap moves it
    /// further in, as it moves the outside ring further out.
    #[test]
    fn an_inside_ring_follows_the_offset_token() {
        let b = rect(0.0, 0.0, 100.0, 24.0);
        let (near, _) = ring(2.0, 2.0).inside().ring_rect(b, 0.0);
        let (far, _) = ring(2.0, 4.0).inside().ring_rect(b, 0.0);
        assert_eq!(far, rect(5.0, 5.0, 90.0, 14.0));
        assert_ne!(near, far);
        // A negative declared gap never pushes the ring out of the box.
        assert_eq!(ring(2.0, -3.0).inside().reach(), Insets::ZERO);
    }

    #[test]
    fn reach_covers_the_outer_edge_plus_antialiasing() {
        assert_eq!(ring(2.0, 2.0).reach(), Insets::uniform(5.0));
        assert_eq!(ring(2.0, -10.0).reach(), Insets::ZERO);
    }

    #[test]
    fn a_role_valued_ring_resolves_to_the_reading_theme() {
        let o = Outline::new(2.0, 1.0, crate::ColorRole::Primary);
        assert_ne!(
            o.resolve(&Theme::light()).color,
            o.resolve(&Theme::dark()).color,
            "a role-valued ring must resolve to the theme that paints it"
        );
        assert_eq!(
            o.ring_rect(rect(0.0, 0.0, 40.0, 20.0), 4.0),
            o.resolve(&Theme::light())
                .ring_rect(rect(0.0, 0.0, 40.0, 20.0), 4.0)
        );
    }

    #[test]
    fn declared_reach_is_conservative_and_the_resolved_one_exact() {
        // A ring whose colour resolves transparent: the declaration cannot
        // know that without a theme, so it reports the reach (widens damage,
        // never clips); the resolved ring knows, and reaches nothing.
        let clear = Outline::new(2.0, 2.0, Color::from_rgba_u32(0x00_00_00_00));
        assert_eq!(clear.declared_reach(), Insets::uniform(5.0));
        assert_eq!(clear.resolve(&Theme::light()).reach(), Insets::ZERO);
        // For a visible ring the two agree exactly: conservative, not loose.
        let blue = Outline::new(2.0, 2.0, Color::rgb(0, 0, 0xFF));
        assert_eq!(blue.declared_reach(), blue.resolve(&Theme::light()).reach());
    }
}
