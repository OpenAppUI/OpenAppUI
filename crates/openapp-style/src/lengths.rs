//! Unresolved typography and per-edge spacing declarations. Values retain their
//! source until the consuming node supplies its scoped ramps.
use crate::{Radius, RadiusStep, Spacing, SpacingScale, SpacingStep, TypeScale};
use openapp_geo::Insets;
use openapp_signals::{MaybeSignal, ReadSignal, Signal};

/// A named face in the consuming node's [`TypeScale`]. Each variant reads its
/// matching ramp field when a font declaration is resolved, so scoped themes
/// and live ramp changes apply without rebuilding the declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TypeStep {
    /// Secondary caption face.
    Caption,
    /// Small/menu-row face.
    Small,
    /// Body face.
    Body,
    /// Title face.
    Title,
    /// Heading face.
    Heading,
}
impl TypeStep {
    /// Resolve this face against the node's ramp, before accessibility scaling.
    pub fn of(self, type_scale: &TypeScale) -> f32 {
        match self {
            Self::Caption => type_scale.caption,
            Self::Small => type_scale.small,
            Self::Body => type_scale.body,
            Self::Title => type_scale.title,
            Self::Heading => type_scale.heading,
        }
    }
}
/// Font-size declaration resolved against the consuming node's [`TypeScale`],
/// before its single accessibility multiplier. Pixels retain an absolute size;
/// a [`TypeStep`] follows the scoped ramp.
///
/// ```
/// use openapp_style::{FontSize, TypeStep, TypeScale};
/// let size = FontSize::from(TypeStep::Heading);
/// assert_eq!(size.resolve(&TypeScale::baseline()), Some(TypeScale::baseline().heading));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum FontSize {
    /// Logical pixels; independent of the type ramp.
    Px(f32),
    /// A face of the consuming node's type ramp.
    Step(TypeStep),
}
impl FontSize {
    /// Whether this declaration can contribute a size. Invalid pixels inherit.
    pub fn is_valid(self) -> bool {
        match self {
            Self::Px(v) => v.is_finite() && v > 0.0,
            Self::Step(_) => true,
        }
    }
    /// Resolve an unscaled size; invalid pixels/ramp values declare nothing.
    pub fn resolve(self, ramp: &TypeScale) -> Option<f32> {
        let value = self.raw(ramp);
        (value.is_finite() && value > 0.0).then_some(value)
    }
    // Raw Style overlays retain the cascade’s existing finitize fallback.
    pub(crate) fn raw(self, ramp: &TypeScale) -> f32 {
        match self {
            Self::Px(v) => v,
            Self::Step(s) => s.of(ramp),
        }
    }
}
impl From<f32> for FontSize {
    fn from(v: f32) -> Self {
        Self::Px(v)
    }
}
impl From<TypeStep> for FontSize {
    fn from(v: TypeStep) -> Self {
        Self::Step(v)
    }
}

/// Four physical spacing edges, each independently declared as pixels or a
/// [`SpacingStep`]. Use [`Self::resolve`] at the consuming node's scoped ramp;
/// top/right/bottom/left remain physical edges in both text directions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SpacingInsets {
    /// Top edge.
    pub top: Spacing,
    /// Right edge.
    pub right: Spacing,
    /// Bottom edge.
    pub bottom: Spacing,
    /// Left edge.
    pub left: Spacing,
}
impl SpacingInsets {
    /// Empty insets.
    pub const ZERO: Self = Self {
        top: Spacing::ZERO,
        right: Spacing::ZERO,
        bottom: Spacing::ZERO,
        left: Spacing::ZERO,
    };
    /// Independently declared physical edges, in clockwise order.
    pub fn new(
        top: impl Into<Spacing>,
        right: impl Into<Spacing>,
        bottom: impl Into<Spacing>,
        left: impl Into<Spacing>,
    ) -> Self {
        Self {
            top: top.into(),
            right: right.into(),
            bottom: bottom.into(),
            left: left.into(),
        }
    }
    /// The same declaration on every edge.
    pub fn uniform(value: impl Into<Spacing>) -> Self {
        let value = value.into();
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
    /// Vertical and horizontal declarations, matching Insets::symmetric.
    pub fn symmetric(vertical: impl Into<Spacing>, horizontal: impl Into<Spacing>) -> Self {
        let v = vertical.into();
        let h = horizontal.into();
        Self {
            top: v,
            right: h,
            bottom: v,
            left: h,
        }
    }
    /// Resolve each edge to finite non-negative logical pixels.
    pub fn resolve(self, ramp: &SpacingScale) -> Insets {
        Insets {
            top: self.top.resolve(ramp),
            right: self.right.resolve(ramp),
            bottom: self.bottom.resolve(ramp),
            left: self.left.resolve(ramp),
        }
    }
}
impl From<Insets> for SpacingInsets {
    fn from(v: Insets) -> Self {
        Self::new(v.top, v.right, v.bottom, v.left)
    }
}
impl From<f32> for SpacingInsets {
    fn from(v: f32) -> Self {
        Self::uniform(v)
    }
}
impl From<SpacingStep> for SpacingInsets {
    fn from(v: SpacingStep) -> Self {
        Self::uniform(v)
    }
}
impl From<Spacing> for SpacingInsets {
    fn from(v: Spacing) -> Self {
        Self::uniform(v)
    }
}

/// Conversion door for literal or reactive [`FontSize`] declarations. Existing
/// pixel sources and [`TypeStep`] sources are mapped lazily with
/// [`MaybeSignal::map`], preserving the caller's signal and subscriptions.
///
/// Sealed: the framework owns the accepted source types.
pub trait IntoFontSize: door_sealed::FontSize {
    /// Map the source to the shared declaration type without a second signal.
    fn into_font_size(self) -> MaybeSignal<FontSize>;
}
/// Conversion door for literal or reactive [`SpacingInsets`] declarations.
/// Pixel insets and spacing-step sources are mapped with [`MaybeSignal::map`],
/// preserving reactivity until the consuming node resolves its scoped ramp.
///
/// Sealed: the framework owns the accepted source types.
pub trait IntoSpacingInsets: door_sealed::SpacingInsets {
    /// Map the source to the shared declaration type without a second signal.
    fn into_spacing_insets(self) -> MaybeSignal<SpacingInsets>;
}
/// Typed sources accepted by corner-radius builders: logical pixels, a
/// [`RadiusStep`], a [`Radius`], or a reactive source of one of them.
///
/// Sealed: the framework owns the accepted source types.
pub trait IntoRadius: door_sealed::Radius {
    /// Map the source to the shared declaration type without a second signal.
    fn into_radius(self) -> MaybeSignal<Radius>;
}
mod door_sealed {
    /// The seal of [`super::IntoFontSize`].
    pub trait FontSize {}
    /// The seal of [`super::IntoSpacingInsets`].
    pub trait SpacingInsets {}
    /// The seal of [`super::IntoRadius`].
    pub trait Radius {}
}
macro_rules! literal_door {
    ($door:ident, $seal:ident, $method:ident, $output:ty; $($input:ty),+ $(,)?) => {$ (
        impl door_sealed::$seal for $input {}
        impl $door for $input {
            fn $method(self) -> MaybeSignal<$output> { MaybeSignal::value(self.into()) }
        }
    )+};
}
literal_door!(IntoFontSize, FontSize, into_font_size, FontSize; f32, TypeStep, FontSize);
literal_door!(IntoSpacingInsets, SpacingInsets, into_spacing_insets, SpacingInsets; f32, Insets, SpacingStep, Spacing, SpacingInsets);
literal_door!(IntoRadius, Radius, into_radius, Radius; f32, RadiusStep, Radius);
macro_rules! reactive_door {
    ($door:ident, $seal:ident, $method:ident, $output:ty; $($input:ty),+ $(,)?) => {$ (
        impl door_sealed::$seal for MaybeSignal<$input> {}
        impl door_sealed::$seal for ReadSignal<$input> {}
        impl door_sealed::$seal for Signal<$input> {}
        impl $door for MaybeSignal<$input> {
            fn $method(self) -> MaybeSignal<$output> { self.map(Into::into) }
        }
        impl $door for ReadSignal<$input> {
            fn $method(self) -> MaybeSignal<$output> { MaybeSignal::signal(self).map(Into::into) }
        }
        impl $door for Signal<$input> {
            fn $method(self) -> MaybeSignal<$output> { MaybeSignal::signal(self.read_only()).map(Into::into) }
        }
    )+};
}
// Accept only the declared source types. Ambiguous MaybeSignal::from calls
// may require their payload type to be written explicitly.
reactive_door!(IntoFontSize, FontSize, into_font_size, FontSize; f32, TypeStep, FontSize);
reactive_door!(IntoSpacingInsets, SpacingInsets, into_spacing_insets, SpacingInsets; f32, Insets, SpacingStep, Spacing, SpacingInsets);
reactive_door!(IntoRadius, Radius, into_radius, Radius; f32, RadiusStep, Radius);
