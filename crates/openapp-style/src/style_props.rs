//! [`StyleProps`] — the per-instance style DECLARATION a widget stores: one
//! reactive `Option<`[`MaybeSignal<T>`]`>` per [`Style`] field, plus
//! `cursor`.
//!
//! [`Style`] is the static overlay the stock packs, themes and the cascade are
//! made of; it is deliberately not reactive (it is load-bearing in theme TOML,
//! `theme_diff` and value equality). `StyleProps` is its reactive twin for
//! what a WIDGET declares: a bound `Signal`'s `set()` repaints or re-measures
//! exactly the widget that reads it. [`From<Style>`](StyleProps#impl-From<Style>-for-StyleProps)
//! lifts a static overlay into a declaration and [`StyleProps::get`] reads a
//! declaration back into one; both destructure exhaustively, so a field added
//! to one struct and not the other fails the build.
//!
//! It lives in this crate, `outline` included, so the one resolver here can
//! read it.

use openapp_signals::MaybeSignal;

use crate::{classify, ComputedStyle, FieldTag, Style, StyleField};
// The preserved field rustdocs refer to these local names; executable row
// types are crate-qualified in the private schema.
#[cfg(doc)]
use crate::{Background, Outline, ThemeColor};

// The single field table emits complete items/expressions; these callbacks
// contain projection policy, never another list of field names.
macro_rules! declare_style_props {
    (context { $(#[$outer:meta])* }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        $(#[$outer])*
        #[derive(Clone, Default)]
        #[non_exhaustive]
        pub struct StyleProps {
            $($($props_docs)* pub $field: Option<MaybeSignal<$decl>>,)*
            $($($only_docs)* pub $only: Option<MaybeSignal<$only_ty>>,)*
        }
    };
}

macro_rules! style_props_from {
    (context { $style:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        {
            let Style { $($field,)* } = $style;
            StyleProps {
                $($field: $field.map(MaybeSignal::value),)*
                $($only: None,)*
            }
        }
    };
}

macro_rules! valid_style_read {
    (any, $value:expr) => {
        $value
    };
    (valid_font_size, $value:expr) => {
        $value.filter(|v| v.is_valid())
    };
    (finite, $value:expr) => {
        $value.filter(|v| v.is_finite())
    };
}
macro_rules! inherited_style_read {
    ([inherit], $filter:ident, $source:expr, $tag:ident, $mode:expr) => {
        valid_style_read!($filter, read($source, StyleField::$tag, $mode))
    };
    ([reset $reset:expr], $filter:ident, $source:expr, $tag:ident, $mode:expr) => {
        None
    };
}
macro_rules! painted_declaration {
    (widget, $source:expr) => {
        $source.is_some()
    };
    (runtime, $source:expr) => {
        false
    };
}
macro_rules! inherited_declaration {
    ([inherit], $source:expr) => {
        $source.is_some()
    };
    ([reset $reset:expr], $source:expr) => {
        false
    };
}

macro_rules! read_style_props {
    (context { $source:expr, $mode:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        {
            let StyleProps { $($field,)* $($only: _,)* } = $source;
            Style { $($field: valid_style_read!($read, read($field, StyleField::$tag, $mode)),)* }
        }
    };
}

macro_rules! style_props_empty {
    (context { $source:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        {
            let StyleProps { $($field,)* $($only,)* } = $source;
            $( $field.is_none() )&&* $(&& $only.is_none())*
        }
    };
}

macro_rules! overlay_style_props {
    (context { $into:expr, $later:expr, $take:ident }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        {
            let StyleProps { $($field,)* $($only,)* } = $later;
            $($take(&mut $into.$field, $field);)*
            $($take(&mut $into.$only, $only);)*
        }
    };
}

macro_rules! declared_style_fields {
    (context { $source:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        [$(($source.$field.is_some(), StyleField::$tag),)*]
    };
}

macro_rules! inherited_style_props {
    (context { $source:expr, $mode:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        Style { $($field: inherited_style_read!($cascade, $read, &$source.$field, $tag, $mode),)* }
    };
}

macro_rules! painted_style_props {
    (context { $source:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        $( painted_declaration!($painted, $source.$field) )||*
    };
}

macro_rules! inherited_style_declared {
    (context { $source:expr }
        fields { $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
        computed_companions $companions:tt
        props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }) => {
        $( inherited_declaration!($cascade, $source.$field) )||*
    };
}

crate::style_fields::with_style_fields!(declare_style_props;
/// The per-instance, per-property reactive style declaration — one
/// `Option<`[`MaybeSignal<T>`]`>` for every [`Style`] field, plus `cursor`.
///
/// `None` on a field means "this widget declares nothing for this property";
/// `Some(v)` is the declared value, static or reactive. Reads go through
/// [`MaybeSignal::get`], so a declared field subscribes the reading scope
/// (paint → repaint, layout → re-measure) and an undeclared one subscribes
/// nothing.
///
/// # No `Copy`, derived `Default`
///
/// [`MaybeSignal<T>`] is not `Copy` (its `Signal` / `Computed` arms are
/// ref-counted handles), so neither is `StyleProps`; it is `Clone` (each field
/// clones a value or bumps a handle — cheap, still reactive). `Default` is
/// every field `None`.
///
/// # Construction
///
/// `#[non_exhaustive]` (API policy P1): build one from
/// [`StyleProps::default`] (or [`From<Style>`]) and the `with_*` setters,
/// one per field, each taking a value or a signal. The fields stay public
/// for reading.
);

/// One chainable setter per declared field: each DECLARES the field
/// (`Some(value)`), static or reactive. A field left unset stays `None`.
impl StyleProps {
    /// Declares [`Self::color`], static or reactive.
    pub fn with_color(mut self, color: impl Into<MaybeSignal<crate::ThemeColor>>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// Declares [`Self::background`], static or reactive.
    pub fn with_background(
        mut self,
        background: impl Into<MaybeSignal<crate::Background>>,
    ) -> Self {
        self.background = Some(background.into());
        self
    }
    /// Declares [`Self::font_family`], static or reactive.
    pub fn with_font_family(mut self, font_family: impl Into<MaybeSignal<String>>) -> Self {
        self.font_family = Some(font_family.into());
        self
    }
    /// Declares [`Self::font_size`], static or reactive.
    pub fn with_font_size(mut self, font_size: impl Into<MaybeSignal<crate::FontSize>>) -> Self {
        self.font_size = Some(font_size.into());
        self
    }
    /// Declares [`Self::font_weight`], static or reactive.
    pub fn with_font_weight(
        mut self,
        font_weight: impl Into<MaybeSignal<crate::FontWeight>>,
    ) -> Self {
        self.font_weight = Some(font_weight.into());
        self
    }
    /// Declares [`Self::font_style`], static or reactive.
    pub fn with_font_style(mut self, font_style: impl Into<MaybeSignal<crate::FontStyle>>) -> Self {
        self.font_style = Some(font_style.into());
        self
    }
    /// Declares [`Self::text_align`], static or reactive.
    pub fn with_text_align(mut self, text_align: impl Into<MaybeSignal<crate::TextAlign>>) -> Self {
        self.text_align = Some(text_align.into());
        self
    }
    /// Declares [`Self::line_height`], static or reactive.
    pub fn with_line_height(mut self, line_height: impl Into<MaybeSignal<f32>>) -> Self {
        self.line_height = Some(line_height.into());
        self
    }
    /// Declares [`Self::letter_spacing`], static or reactive.
    pub fn with_letter_spacing(mut self, letter_spacing: impl Into<MaybeSignal<f32>>) -> Self {
        self.letter_spacing = Some(letter_spacing.into());
        self
    }
    /// Declares [`Self::word_spacing`], static or reactive.
    pub fn with_word_spacing(mut self, word_spacing: impl Into<MaybeSignal<f32>>) -> Self {
        self.word_spacing = Some(word_spacing.into());
        self
    }
    /// Declares [`Self::text_decoration`], static or reactive.
    pub fn with_text_decoration(
        mut self,
        text_decoration: impl Into<MaybeSignal<crate::TextDecoration>>,
    ) -> Self {
        self.text_decoration = Some(text_decoration.into());
        self
    }
    /// Declares [`Self::text_transform`], static or reactive.
    pub fn with_text_transform(
        mut self,
        text_transform: impl Into<MaybeSignal<crate::TextTransform>>,
    ) -> Self {
        self.text_transform = Some(text_transform.into());
        self
    }
    /// Declares [`Self::text_kind`], static or reactive.
    pub fn with_text_kind(
        mut self,
        text_kind: impl Into<MaybeSignal<openapp_paint::TextKind>>,
    ) -> Self {
        self.text_kind = Some(text_kind.into());
        self
    }
    /// Declares [`Self::padding`], static or reactive.
    pub fn with_padding(mut self, padding: impl Into<MaybeSignal<crate::SpacingInsets>>) -> Self {
        self.padding = Some(padding.into());
        self
    }
    /// Declares [`Self::border`], static or reactive.
    pub fn with_border(mut self, border: impl Into<MaybeSignal<crate::Border>>) -> Self {
        self.border = Some(border.into());
        self
    }
    /// Declares [`Self::corner_radius`], static or reactive.
    pub fn with_corner_radius(mut self, corner_radius: impl crate::IntoRadius) -> Self {
        self.corner_radius = Some(corner_radius.into_radius());
        self
    }
    /// Declares [`Self::shadow`], static or reactive.
    pub fn with_shadow(mut self, shadow: impl Into<MaybeSignal<crate::ShadowStyle>>) -> Self {
        self.shadow = Some(shadow.into());
        self
    }
    /// Declares [`Self::outline`], static or reactive.
    pub fn with_outline(mut self, outline: impl Into<MaybeSignal<crate::Outline>>) -> Self {
        self.outline = Some(outline.into());
        self
    }
    /// Declares [`Self::wash`], static or reactive.
    pub fn with_wash(mut self, wash: impl Into<MaybeSignal<crate::ThemeColor>>) -> Self {
        self.wash = Some(wash.into());
        self
    }
    /// Declares [`Self::opacity`], static or reactive.
    pub fn with_opacity(mut self, opacity: impl Into<MaybeSignal<f32>>) -> Self {
        self.opacity = Some(opacity.into());
        self
    }
    /// Declare a static or reactive compositor backdrop material.
    pub fn with_backdrop_material(
        mut self,
        value: impl Into<MaybeSignal<crate::BackdropMaterial>>,
    ) -> Self {
        self.backdrop_material = Some(value.into());
        self
    }
    /// Declare a static or reactive compositor backdrop scope.
    pub fn with_composition_isolation(
        mut self,
        value: impl Into<MaybeSignal<crate::CompositionIsolation>>,
    ) -> Self {
        self.composition_isolation = Some(value.into());
        self
    }
    /// Declares [`Self::cursor`], static or reactive.
    pub fn with_cursor(mut self, cursor: impl Into<MaybeSignal<crate::CursorIcon>>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}

/// A static overlay as a declaration: every `Some` field becomes a
/// [`MaybeSignal::value`] of it (`cursor` stays `None` — [`Style`] has none).
impl From<Style> for StyleProps {
    fn from(style: Style) -> Self {
        crate::style_fields::with_style_fields!(style_props_from; style)
    }
}

/// How a resolve reads a declaration's reactive fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    /// Paint: every declared field through [`MaybeSignal::get`] (the paint
    /// scope's edge repaints on a write).
    Paint,
    /// Layout / measure: a [`FieldTag::LayoutAffecting`] field through
    /// [`MaybeSignal::get`] (a write re-measures), a [`FieldTag::PaintOnly`]
    /// one through [`MaybeSignal::peek`] (a colour write must not relayout).
    Layout,
    /// No subscription at all ([`MaybeSignal::peek`]).
    Peek,
}

fn read<T: Clone>(field: &Option<MaybeSignal<T>>, tag: StyleField, mode: Read) -> Option<T> {
    let tracked = match mode {
        Read::Paint => true,
        Read::Peek => false,
        Read::Layout => matches!(classify(tag), FieldTag::LayoutAffecting),
    };
    field
        .as_ref()
        .map(|v| if tracked { v.get() } else { v.peek() })
}

impl StyleProps {
    /// The declaration as a static [`Style`] overlay, read through
    /// [`MaybeSignal::get`] (subscribing the current scope for every declared
    /// field). `cursor` has no `Style` field and is not read.
    ///
    /// A declared value that cannot be honoured declares nothing: a
    /// non-finite or non-positive `font_size` and a non-finite
    /// `letter_spacing` / `word_spacing` read as `None`, so the field
    /// inherits as if it were never set.
    pub fn get(&self) -> Style {
        self.read(Read::Paint)
    }

    /// [`Self::get`] without subscribing ([`MaybeSignal::peek`]).
    pub fn peek(&self) -> Style {
        self.read(Read::Peek)
    }

    pub(crate) fn read(&self, mode: Read) -> Style {
        crate::style_fields::with_style_fields!(read_style_props; self, mode)
    }

    /// Whether the declaration sets no field at all (an empty declaration is a
    /// no-op overlay).
    pub fn is_empty(&self) -> bool {
        crate::style_fields::with_style_fields!(style_props_empty; self)
    }

    /// Overlay `later` on this declaration PER FIELD: every field `later`
    /// declares replaces this one's, every field it leaves `None` keeps this
    /// one's. This is how a later builder call wins over an earlier one on the
    /// same slot (`.style(..)` and the property builders alike).
    pub fn overlay(&mut self, later: StyleProps) {
        fn take<T>(into: &mut Option<T>, later: Option<T>) {
            if later.is_some() {
                *into = later;
            }
        }
        crate::style_fields::with_style_fields!(overlay_style_props; self, later, take);
    }

    /// Whether the declaration sets any LAYOUT-affecting field
    /// (`crate::classify` → [`FieldTag::LayoutAffecting`]).
    pub fn declares_layout_affecting(&self) -> bool {
        self.read_declared().into_iter().any(|(declared, field)| {
            declared && matches!(classify(field), FieldTag::LayoutAffecting)
        })
    }

    /// `(declared, field)` for every `Style` field (cursor excluded).
    fn read_declared(&self) -> [(bool, StyleField); 22] {
        crate::style_fields::with_style_fields!(declared_style_fields; self)
    }

    /// The declaration's INHERITED fields only (colour and typography — what
    /// the structural cascade hands to descendants), read for `for_layout`:
    /// a measure subscribes the LAYOUT-AFFECTING ones (the fonts, the
    /// alignment, the transform) and PEEKS the paint-only ones (colour,
    /// decoration), so a colour write repaints without re-measuring; a paint
    /// read subscribes them all. The reset box fields are not read at all.
    pub fn inherited(&self, for_layout: bool) -> Style {
        let mode = if for_layout {
            Read::Layout
        } else {
            Read::Paint
        };
        crate::style_fields::with_style_fields!(inherited_style_props; self, mode)
    }

    /// **The ONE overlay of a node's own inherited declarations** onto the
    /// style it inherits: `parent` with this declaration's `color` / `font_*`
    /// / `text_*` / spacing / `line_height` layered on, every box field
    /// untouched.
    ///
    /// A second full [`crate::cascade`] would RESET the node's box —
    /// background, padding, border — even for a carrier that declares nothing,
    /// changing unrelated widget chrome; [`crate::cascade_inherited`] is the
    /// inherited-only step, so this is the one place both callers reach it.
    ///
    /// Two callers, one rule: the runtime's per-node cascade step applies it to
    /// every arena node, and a widget that paints an INLINE part carrying its
    /// own declaration (a Chip inside a ChipGroup, a Badge on a BadgedWidget —
    /// neither has an arena node of its own) applies it itself.
    ///
    /// `for_layout` is the reading walk, exactly as in [`Self::inherited`]: a
    /// measure subscribes only the layout-affecting declarations and PEEKS the
    /// paint-only ones, so a colour write never re-measures.
    pub fn overlay_inherited(&self, parent: &ComputedStyle, for_layout: bool) -> ComputedStyle {
        crate::cascade_inherited(parent, &self.inherited(for_layout))
    }

    /// Whether the declaration sets a field the WIDGET ITSELF paints —
    /// anything except the two the RUNTIME owns: `opacity` (the node's group
    /// layer, composited around the widget's whole subtree) and `cursor` (the
    /// hit-test path). See [`crate::StyleSlots::declares_painted_style`].
    pub fn declares_painted_style(&self) -> bool {
        crate::style_fields::with_style_fields!(painted_style_props; self)
    }

    /// Whether the declaration sets any INHERITED (typography / color)
    /// property — the fields the structural cascade hands to descendants.
    pub fn declares_inherited(&self) -> bool {
        crate::style_fields::with_style_fields!(inherited_style_declared; self)
    }
}
