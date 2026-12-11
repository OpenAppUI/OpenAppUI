//! Authored original-cell properties and one import/command normalization.
use openapp_paint::Color;

/// The vertical position of the original cell content inside its original row.
/// The choice moves the measured content stack within the padded row; it does not rewrite source
/// text or create a new cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocCellVerticalAlign {
    /// Start the original content stack at the top padding.
    #[default]
    Top,
    /// Center the original content stack inside the padded original row.
    Center,
    /// Align the original content stack with the bottom padding.
    Bottom,
}

/// One physical side's authored policy. The default retains the theme grid.
/// Each edge can retain themed grid behavior, hide it, or supply explicit color and width without
/// changing cell geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DocCellBorder {
    /// Retain the existing theme grid policy for this physical side.
    #[default]
    Inherit,
    /// Suppress an inherited edge unless the neighboring side specifies Solid.
    None,
    /// Request an explicit cosmetic stroke within the existing grid geometry.
    Solid {
        /// Authored stroke color, independent of the current text direction.
        color: Color,
        /// Logical-pixel width: finite values clamp to 0..32; zero becomes None.
        /// Nonfinite widths reject the entire property write or raw cell import.
        width: f32,
    },
}
impl DocCellBorder {
    pub(super) fn normalized(self) -> Option<Self> {
        match self {
            Self::Solid { color, width } => {
                if !width.is_finite() {
                    return Option::None;
                }
                let width = width.clamp(0.0, 32.0);
                Some(if width == 0.0 {
                    Self::None
                } else {
                    Self::Solid { color, width }
                })
            }
            side => Some(side),
        }
    }
}

/// Physical sides: they keep their authored side when text direction changes.
/// Top, right, bottom and left are stored independently, so RTL layout does not exchange authored
/// edge policies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct DocCellBorders {
    /// Physical top edge; it remains the top edge under RTL text.
    pub top: DocCellBorder,
    /// Physical right edge; it remains the right edge under RTL text.
    pub right: DocCellBorder,
    /// Physical bottom edge; it remains the bottom edge under RTL text.
    pub bottom: DocCellBorder,
    /// Physical left edge; it remains the left edge under RTL text.
    pub left: DocCellBorder,
}

impl DocCellBorders {
    /// This value with [`Self::top`] set to `top`.
    #[must_use]
    pub fn with_top(mut self, top: DocCellBorder) -> Self {
        self.top = top;
        self
    }

    /// This value with [`Self::right`] set to `right`.
    #[must_use]
    pub fn with_right(mut self, right: DocCellBorder) -> Self {
        self.right = right;
        self
    }

    /// This value with [`Self::bottom`] set to `bottom`.
    #[must_use]
    pub fn with_bottom(mut self, bottom: DocCellBorder) -> Self {
        self.bottom = bottom;
        self
    }

    /// This value with [`Self::left`] set to `left`.
    #[must_use]
    pub fn with_left(mut self, left: DocCellBorder) -> Self {
        self.left = left;
        self
    }
}
impl DocCellBorders {
    fn normalized(self) -> Option<Self> {
        Some(Self {
            top: self.top.normalized()?,
            right: self.right.normalized()?,
            bottom: self.bottom.normalized()?,
            left: self.left.normalized()?,
        })
    }
}

/// One independently authored original-cell appearance property. Neutral values
/// retain direct intent through the existing mask; clearing the value and its
/// bit restores named-style inheritance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocCellStyleField {
    /// Background, including explicit no fill.
    Fill,
    /// Vertical alignment, including explicit Top.
    VerticalAlign,
    /// Physical top policy, including explicit theme inheritance.
    TopBorder,
    /// Physical right policy.
    RightBorder,
    /// Physical bottom policy.
    BottomBorder,
    /// Physical left policy.
    LeftBorder,
}
/// Explicit neutral intent on the EXISTING cell property carrier.
/// Nonneutral legacy values also override; an absent bit and default raw value
/// inherit. Clearing a property means clearing both its value and its bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DocCellStyleFields(u8);
impl DocCellStyleFields {
    /// No explicit neutral overrides.
    pub const EMPTY: Self = Self(0);
    /// All six appearance properties.
    pub const ALL: Self = Self(63);
    /// Whether a property was explicitly authored.
    pub const fn contains(self, field: DocCellStyleField) -> bool {
        self.0 & (1 << field as u8) != 0
    }
    /// Return this set with one explicit property.
    pub const fn with(self, field: DocCellStyleField) -> Self {
        Self(self.0 | (1 << field as u8))
    }
    /// Mark a property explicitly authored.
    pub fn insert(&mut self, field: DocCellStyleField) {
        self.0 |= 1 << field as u8;
    }
    /// Clear one explicit bit; clear its raw value too to restore inheritance.
    pub fn remove(&mut self, field: DocCellStyleField) {
        self.0 &= !(1 << field as u8);
    }
}
openapp_geo::reflexive_eq!(DocCellStyleField);
openapp_geo::reflexive_eq!(DocCellStyleFields);

/// Independently authored physical content insets. `None` inherits the next
/// native table/style layer; `Some(0.0)` explicitly removes that side. Stored
/// physical sides never swap under RTL. Values use native document units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DocCellInsets {
    /// Space above the original cell's content on each physical fragment.
    pub top: Option<f32>,
    /// Space to the physical right of the original content.
    pub right: Option<f32>,
    /// Space below the original content on each physical fragment.
    pub bottom: Option<f32>,
    /// Space to the physical left of the original content.
    pub left: Option<f32>,
}
impl DocCellInsets {
    /// Author all physical sides, including explicit zero.
    pub fn all(value: f32) -> Self {
        Self {
            top: Some(value),
            right: Some(value),
            bottom: Some(value),
            left: Some(value),
        }
    }
    /// The native fallback remains six units on each unowned side. Prepared
    /// cell properties have already passed through the sole table resolver.
    pub fn resolved(self) -> openapp_geo::Insets {
        openapp_geo::Insets {
            top: self.top.unwrap_or(crate::TABLE_CELL_PADDING),
            right: self.right.unwrap_or(crate::TABLE_CELL_PADDING),
            bottom: self.bottom.unwrap_or(crate::TABLE_CELL_PADDING),
            left: self.left.unwrap_or(crate::TABLE_CELL_PADDING),
        }
    }
    pub(super) fn normalized(self) -> Option<Self> {
        if [self.top, self.right, self.bottom, self.left]
            .into_iter()
            .flatten()
            .any(|v| !v.is_finite() || v < 0.0)
        {
            return None;
        }
        let v = self.resolved();
        ((v.top + v.bottom).is_finite() && (v.left + v.right).is_finite()).then_some(self)
    }
    pub(super) fn overlay(self, base: &mut Self) {
        if self.top.is_some() {
            base.top = self.top;
        }
        if self.right.is_some() {
            base.right = self.right;
        }
        if self.bottom.is_some() {
            base.bottom = self.bottom;
        }
        if self.left.is_some() {
            base.left = self.left;
        }
    }
}

/// Authored properties travel with the existing original cell story.
/// Text-only edits preserve these values; a whole-table clone carries them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct DocCellProps {
    /// Sparse physical content insets, independent of cosmetic edge ownership.
    pub insets: DocCellInsets,
    /// Explicit neutral intent, below no further authored cell layer.
    pub direct: DocCellStyleFields,
    /// Authored solid background; None leaves the existing background visible.
    pub fill: Option<Color>,
    /// Extended two-color background source under the SAME Fill ownership bit.
    /// Legacy solid fill and shading are alternative encodings of one property;
    /// normalized admission refuses both together. Builder writes clear the other.
    pub shading: Option<openapp_paint::Shading>,
    /// Position of the original cell content stack within its original row.
    pub vertical_align: DocCellVerticalAlign,
    /// Authored policies for the four physical sides of the original cell.
    pub borders: DocCellBorders,
}

impl DocCellProps {
    /// This value with [`Self::insets`] set to `insets`.
    #[must_use]
    pub fn with_insets(mut self, insets: DocCellInsets) -> Self {
        self.insets = insets;
        self
    }

    /// This value with [`Self::direct`] set to `direct`.
    #[must_use]
    pub fn with_direct(mut self, direct: DocCellStyleFields) -> Self {
        self.direct = direct;
        self
    }

    /// This value with [`Self::fill`] set to `fill`.
    #[must_use]
    pub fn with_fill(mut self, fill: Option<Color>) -> Self {
        self.fill = fill;
        self.shading = None;
        self
    }

    /// Replace the single native fill property with retained two-color shading.
    /// For explicit neutral None use the existing direct Fill ownership bit;
    /// without that bit None inherits from named table/cell source as before.
    #[must_use]
    pub fn with_shading(mut self, shading: Option<openapp_paint::Shading>) -> Self {
        self.shading = shading;
        self.fill = None;
        self
    }
    /// This value with [`Self::vertical_align`] set to `vertical_align`.
    #[must_use]
    pub fn with_vertical_align(mut self, vertical_align: DocCellVerticalAlign) -> Self {
        self.vertical_align = vertical_align;
        self
    }

    /// This value with [`Self::borders`] set to `borders`.
    #[must_use]
    pub fn with_borders(mut self, borders: DocCellBorders) -> Self {
        self.borders = borders;
        self
    }
}
impl DocCellProps {
    /// The same validation for raw/public cell imports and property commands.
    /// Reject a nonfinite solid width before any anchor, model or history write.
    pub fn normalized(self) -> Option<Self> {
        if self.fill.is_some() && self.shading.is_some() {
            return None;
        }
        Some(Self {
            borders: self.borders.normalized()?,
            insets: self.insets.normalized()?,
            ..self
        })
    }
}

impl DocCellProps {
    /// Shared native layering for conditional definitions and authored cells.
    pub(super) fn overlay(self, base: &mut Self) {
        use DocCellStyleField as Field;
        self.insets.overlay(&mut base.insets);
        if self.fill.is_some() || self.shading.is_some() || self.direct.contains(Field::Fill) {
            base.fill = self.fill;
            base.shading = self.shading;
        }
        if self.vertical_align != DocCellVerticalAlign::Top
            || self.direct.contains(Field::VerticalAlign)
        {
            base.vertical_align = self.vertical_align;
        }
        for (field, value, target) in [
            (Field::TopBorder, self.borders.top, &mut base.borders.top),
            (
                Field::RightBorder,
                self.borders.right,
                &mut base.borders.right,
            ),
            (
                Field::BottomBorder,
                self.borders.bottom,
                &mut base.borders.bottom,
            ),
            (Field::LeftBorder, self.borders.left, &mut base.borders.left),
        ] {
            if self.owns_border(field, value) {
                *target = value;
            }
        }
    }
}

impl DocCellProps {
    pub(super) fn owns_border(self, field: DocCellStyleField, value: DocCellBorder) -> bool {
        value != DocCellBorder::Inherit || self.direct.contains(field)
    }
}
