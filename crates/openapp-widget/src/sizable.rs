//! The per-widget sizing surface, authored ONCE.
//!
//! This module is a **pure new public surface**: it adds the [`LayoutStyle`] carrier
//! alias and the [`Sizable`] trait, and rewires NO existing code. A participating
//! widget embeds a single `sizing: LayoutStyle` field, writes a 2-line `impl Sizable`
//! (the two required accessors), and adds a 1-line delegate
//! `fn layout_style(&self) -> LayoutStyle { Sizable::into_layout_style(self) }`
//! that reuses the EXISTING [`crate::Widget::layout_style`] hook — so this trait
//! adds **zero** new runtime-dispatched `Widget` methods (cross-cutting
//! constraint (a)). The 6 size builders + the sole runtime read point are authored
//! ONCE here as trait defaults atop the two accessors.

use crate::{LayoutStyle, SelfAlign};
use openapp_style::Dimension;

// A caller-supplied flex `grow` /
// `shrink` factor is finitized at the builder boundary (audit A2-04): taffy
// sums a line's factors and gates redistribution on `sum > 0.0`, so one `NaN`
// factor freezes the whole line, a negative one steals space, and `+inf`
// makes the per-child ratio `NaN`.

/// Authored ONCE: the 6 size builders + the SOLE runtime read point.
///
/// A participating widget embeds one `sizing: LayoutStyle` field, a 2-line
/// `impl Sizable` (the two accessors [`sizing`](Sizable::sizing) /
/// [`sizing_mut`](Sizable::sizing_mut)), and a 1-line
/// `fn layout_style(&self) -> LayoutStyle { Sizable::into_layout_style(self) }`
/// delegate — reusing the EXISTING [`crate::Widget::layout_style`] hook (no new
/// runtime-dispatched trait method; cross-cutting constraint (a)).
///
/// # The fill/hug/grow-by-default model surprises people
///
/// [`fill`](Sizable::fill) / [`hug`](Sizable::hug) and the family-dependent
/// grow-by-default rule are powerful but repeatedly catch callers out (a bare
/// `spacer()` that absorbs nothing, a header that fights the body for a
/// `Column`'s height, a bare `text` that lands top-left in a sized box). The
/// [`fill`](Sizable::fill) and [`hug`](Sizable::hug) docs spell out the
/// common cases.
///
/// User-implementable: required `sizing`, `sizing_mut`; every other item has a default.
pub trait Sizable {
    // --- the 2 REQUIRED accessors (the ONLY per-widget cost beyond the field) ---

    /// Read-only borrow of the widget's [`LayoutStyle`] carrier.
    fn sizing(&self) -> &LayoutStyle;

    /// Mutable borrow of the widget's [`LayoutStyle`] carrier — the write target the
    /// 6 default builders below funnel through.
    fn sizing_mut(&mut self) -> &mut LayoutStyle;

    // --- 6 default builders, each `impl Into<Dimension>` (Self-consuming) ---

    /// Set the declarative preferred width. A bare number is pixels (via the A1
    /// `From<f32>`/`From<i32>` impls), e.g. `.width(300.0)`.
    fn width(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().width = Some(value.into());
        self
    }

    /// Set the declarative preferred height.
    fn height(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().height = Some(value.into());
        self
    }

    /// Set the minimum-width clamp.
    fn min_width(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().min_width = Some(value.into());
        self
    }

    /// Set the minimum-height clamp.
    fn min_height(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().min_height = Some(value.into());
        self
    }

    /// Set the maximum-width clamp.
    fn max_width(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().max_width = Some(value.into());
        self
    }

    /// Set the maximum-height clamp.
    fn max_height(mut self, value: impl Into<Dimension>) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().max_height = Some(value.into());
        self
    }

    // --- 4 default FLEX-CHILD builders (F2a), funnel through `sizing_mut()` ---

    /// Set the declarative flex-GROW factor — how much of the parent's free
    /// main-axis extent this node absorbs as a flex child (CSS `flex-grow`).
    ///
    /// Live since CARD F2b — see [`LayoutStyle::flex_grow`] for where the
    /// reconciler reads it, the per-family defaults, and the CSZ-1 caveat.
    ///
    /// The default is family-dependent, which catches people out: a `Container`
    /// or `ScrollArea` already grows (`flex_grow: 1`), so `.flex_grow(0.0)` is
    /// how you PIN one at its content size — the move that stops a header from
    /// fighting the body for a `Column`'s free height. [`hug`](Sizable::hug) is
    /// that move under a name (`self.flex_grow(0.0)`); prefer it at call sites.
    ///
    /// A non-finite (`NaN`/`±inf`) or NEGATIVE `n` is sanitized to `0.0` at this
    /// builder — a poisoned factor on one child must not freeze or
    /// negatively steal the whole flex line's growth. See
    /// [`openapp_geo::finitize_length`].
    fn flex_grow(mut self, n: f32) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().flex_grow = Some(openapp_geo::finitize_length(n));
        self
    }

    /// Set the declarative flex-SHRINK factor (CSS `flex-shrink`) — how much this
    /// node yields below its basis when the line overflows. Live since F2b; same
    /// read points and same CSZ-1 caveat as [`flex_grow`](Sizable::flex_grow).
    ///
    /// A non-finite (`NaN`/`±inf`) or NEGATIVE `n` is sanitized to `0.0` at this
    /// builder, symmetric with [`flex_grow`](Sizable::flex_grow).
    fn flex_shrink(mut self, n: f32) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().flex_shrink = Some(openapp_geo::finitize_length(n));
        self
    }

    /// Set the declarative cross-axis self-alignment (CSS `align-self`) — how
    /// this node is placed on the axis ACROSS its parent's flex direction. Live
    /// since F2b (see [`flex_grow`](Sizable::flex_grow) for the read points); NOT
    /// subject to the CSZ-1 main-axis zeroing.
    ///
    /// **This aligns the node ITSELF inside its parent.** To align or stretch a
    /// node's CHILDREN, set that node's own `align`/`align_items` instead —
    /// reaching for this when you meant that is the classic mistake, and it fails
    /// silently (children stay content-sized, so `Text` leaves measure at their
    /// natural unwrapped width and paragraphs run off the edge instead of
    /// wrapping).
    ///
    /// `.align_self(SelfAlign::Stretch)` is the ONE channel that cross-fills a
    /// node — including a `Row`/`Column`. [`fill_cross`](Sizable::fill_cross)
    /// is that exact write under its square-vocabulary name (same single
    /// channel).
    fn align_self(mut self, a: SelfAlign) -> Self
    where
        Self: Sized,
    {
        self.sizing_mut().align_self = Some(a);
        self
    }

    /// Grow-and-fill this node as a flex child: `flex_grow 1` + `flex_shrink 1`
    /// + `align_self Stretch` — it absorbs the parent's free main extent AND
    /// stretches to fill the cross axis (the intrinsic-fill law).
    ///
    /// Live since CARD F2b (`390232394`) — see
    /// [`flex_grow`](Sizable::flex_grow) for the read points.
    ///
    /// # It works inside a `Container`/`Dynamic` too
    ///
    /// A `Container` or `Dynamic` contributes a `FillContainer`, which the
    /// reconciler builds as a `Row` FLEX parent (`display: Flex`), and
    /// `parent_flex_main_axis` names it as such. So `.fill()` on their single
    /// child spans them on BOTH axes. Prefer it to `.width(Dimension::Percent(1.0))`
    /// there — and prefer it to threading `.width(Dimension::Percent(1.0))
    /// .height(Dimension::Percent(1.0))` by hand: a percent covers only the axis
    /// you name, and — being a declared extent — trips CSZ-1 on the main axis,
    /// zeroing the very grow you wanted. `.fill()` is the single blessed spelling.
    ///
    /// The opposite intent — pin one of these grow-by-default nodes at its
    /// content size on the parent's main axis instead of spanning — is
    /// [`hug`](Sizable::hug).
    ///
    /// # Combining with a declared extent (CSZ-1)
    ///
    /// CSZ-1 zeroes `flex_grow`/`flex_shrink` on the parent's MAIN axis but
    /// leaves `align_self` alone, so a declared extent + `.fill()` composes into
    /// the two idiomatic app frames:
    ///
    /// ```text
    /// container().width(248).fill()   in a Row     ⇒ fixed 248 wide, full height  (sidebar)
    /// container().height(52).fill()   in a Column  ⇒ fixed 52 tall, full width     (toolbar)
    /// ```
    ///
    /// To actually ABSORB free space, declare no extent on that axis — `.fill()`
    /// alone.
    fn fill(self) -> Self
    where
        Self: Sized,
    {
        self.flex_grow(1.0)
            .flex_shrink(1.0)
            .align_self(SelfAlign::Stretch)
    }

    /// Size to content on the parent's MAIN axis: pin a grow-by-default family
    /// node (`Container` / `ScrollArea` / a `Dynamic`'s `FillContainer`) at its
    /// content size in a flex line — `self.flex_grow(0.0)` under a name.
    ///
    /// This is the header/footer/pill/bubble idiom. Those families are stamped
    /// `flex_grow: 1` by the reconciler (see [`flex_grow`](Sizable::flex_grow)),
    /// so a bare header fights the body for a `Column`'s free main extent; the
    /// pin move reads `.flex_grow(0.0)` with a paragraph of comment at every
    /// site, which `.hug()` replaces:
    ///
    /// ```text
    /// column()
    ///     .child(container().hug().body(header))  // pinned to its content height
    ///     .child(container().body(body))          // grows into the free height
    /// ```
    ///
    /// # It is the inverse of [`fill`](Sizable::fill) — for the GROW half ONLY
    ///
    /// Naming what it does NOT do is what keeps it non-error-prone:
    ///
    /// * **It does NOT touch `flex_shrink`.** A hugged header still COMPRESSES
    ///   under overflow pressure — `.hug()` pins the content size as the *basis*,
    ///   not a floor. Add `.flex_shrink(0.0)` if you also want it incompressible.
    /// * **It does NOT touch `align_self`.** Cross-axis placement is a separate,
    ///   orthogonal decision: a hugged `Container` still cross-STRETCHES (its
    ///   `align_self: Stretch` default is untouched). To shrink-wrap a chip on
    ///   both axes, compose them — `.hug().align_self(SelfAlign::Center)` pins
    ///   the main axis to content AND lets the cross axis wrap to content.
    ///
    /// # It is only needed when NO main extent is declared (CSZ-1)
    ///
    /// A declared MAIN-axis extent (`.height(52)` in a `Column`, `.width(248)`
    /// in a `Row`) ALREADY zeroes `flex_grow` via CSZ-1 — that node is pinned to
    /// the declared size and does not also absorb free space. So `.hug()` is the
    /// tool for the case where you want the content size *without* naming a
    /// pixel value; reach for it only when you have not declared a main extent.
    fn hug(self) -> Self
    where
        Self: Sized,
    {
        self.flex_grow(0.0)
    }

    // --- 3 per-axis SQUARE builders (sizing-ssot-42) ---------------------------
    //
    // The sizing model is a SQUARE — Hug | Fill | Fixed(n) × main | cross
    // (docs/openapp-sizing-ssot-deficiency.md entry S4). `.hug()` is main-only
    // and `.fill()` is the both-axes aggregate; these three give the remaining
    // cells their one obvious spelling. Each is a trait default delegating
    // through the EXISTING single-channel builders above, so every square cell
    // writes the ONE `LayoutStyle` channel the reconciler's composition point
    // (`resolve_child_sizing`, sizing-ssot-40) consumes — no new channel, no
    // new precedence path. Main/cross are PARENT-axis-relative (flexbox
    // parity); `Fixed(n)` keeps the physical spellings `.width(n)`/`.height(n)`.

    /// Fill on the parent's MAIN axis only: `flex_grow 1` + `flex_shrink 1`,
    /// with NO cross-axis opinion — the main-axis half of
    /// [`fill`](Sizable::fill), for when you want to absorb the parent's free
    /// main extent without also forcing cross-`Stretch`.
    ///
    /// Square cell: **main-Fill**. The symmetric main-axis partner is
    /// [`hug`](Sizable::hug) (`flex_grow 0`); the cross-axis fills/hugs are
    /// [`fill_cross`](Sizable::fill_cross) / [`hug_cross`](Sizable::hug_cross).
    ///
    /// Same CSZ-1 caveat as [`fill`](Sizable::fill): a DECLARED main-axis
    /// extent (`.width(n)` in a `Row`, `.height(n)` in a `Column`) zeroes
    /// `flex_grow`/`flex_shrink` on that axis, so `.fill_main()` absorbs free
    /// space only when no main extent is declared.
    fn fill_main(self) -> Self
    where
        Self: Sized,
    {
        self.flex_grow(1.0).flex_shrink(1.0)
    }

    /// Size to content on the parent's CROSS axis:
    /// `align_self(SelfAlign::Start)` under a name — the symmetric cross-axis
    /// partner [`hug`](Sizable::hug) (main-only) cannot spell.
    ///
    /// Square cell: **cross-Hug**. The declared `align_self` rides the
    /// Some-gated overlay, so it DEFEATS a family or parent `Stretch` default
    /// (a hugged-cross `Container` stops cross-stretching and wraps to its
    /// content's cross extent). Compose per axis: `.hug().hug_cross()`
    /// shrink-wraps both axes at the flow position; `.fill_main().hug_cross()`
    /// spans the main axis while wrapping the cross.
    fn hug_cross(self) -> Self
    where
        Self: Sized,
    {
        self.align_self(SelfAlign::Start)
    }

    /// Stretch to fill the parent's CROSS axis:
    /// `align_self(SelfAlign::Stretch)` under a name — the cross-axis half of
    /// [`fill`](Sizable::fill).
    ///
    /// Square cell: **cross-Fill**. NOT subject to the CSZ-1 main-axis
    /// zeroing; a DECLARED cross extent (`.height(n)` in a `Row`, `.width(n)`
    /// in a `Column`) still defeats `Stretch` (taffy honors a definite size).
    ///
    /// # One channel
    ///
    /// This trait default writes the same single `LayoutStyle::align_self`
    /// channel that [`fill`](Sizable::fill) and a hand-written
    /// `.align_self(SelfAlign::Stretch)` already write — one channel, one
    /// obvious per-axis spelling. It is not a second contribution channel.
    fn fill_cross(self) -> Self
    where
        Self: Sized,
    {
        self.align_self(SelfAlign::Stretch)
    }

    // --- the SOLE runtime read point, delegated from `Widget::layout_style` ---

    /// The single point the runtime reads the resolved sizing through. A
    /// participating widget's 1-line [`crate::Widget::layout_style`] override
    /// calls this, so **no new runtime hook is added** (constraint (a)).
    ///
    /// [`LayoutStyle`] is `Copy` (`layout.rs`), so `*self.sizing()` returns an
    /// owned snapshot without a clone.
    //
    // `clippy::wrong_self_convention` fires because an `into_*` method usually
    // takes `self` by value. Here `&self` is load-bearing and NOT a mistake: the
    // method is the SOLE runtime read point, delegated from
    // `Widget::layout_style(&self)` (a borrowing hook) on every frame, so it must
    // borrow rather than consume the widget. The `into_` name is the spec'd /
    // witness-pinned signature (it produces a `LayoutStyle` from the carrier).
    #[allow(clippy::wrong_self_convention)]
    fn into_layout_style(&self) -> LayoutStyle {
        *self.sizing()
    }
}
