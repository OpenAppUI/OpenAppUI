//! Private field schema for the shared style declarations and projections.
//!
//! Rows preserve public declaration order and each declaration's own rustdoc.
//! Resolution hooks and read filters are explicit policies; theme tokens and
//! field invalidation classification remain with their existing owners.

macro_rules! with_style_fields {
    ($callback:ident; $($context:tt)*) => {
        $callback! {
            context { $($context)* }
            fields {
                (color: $crate::ThemeColor => $crate::ThemeColor;
                    tag Color; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Foreground/text color. Inherited. Carried unresolved, so a declared
                        /// [`ColorRole`](crate::ColorRole) resolves against the theme of the node
                        /// that READS it.
                    ];
                    props_docs [
                        /// Foreground / text color. Inherited. See [`ThemeColor`] for what a
                        /// declaration may say; [`IntoThemeColor`](crate::IntoThemeColor) is the
                        /// door every colour builder accepts.
                    ])
                (background: $crate::Background => $crate::Background;
                    tag Background; cascade [reset $crate::Background::TRANSPARENT]; resolve clone;
                    read any; painted widget;
                    style_docs [
                        /// Background fill. Reset (does not inherit; defaults to
                        /// [`Background::TRANSPARENT`]). Carried unresolved, so a declared
                        /// [`ColorRole`](crate::ColorRole) resolves against the theme of the node
                        /// that PAINTS it.
                    ];
                    props_docs [
                        /// Background fill. Reset. See [`Background`] for what a declaration may
                        /// say; [`IntoBackground`](crate::IntoBackground) is the door every
                        /// background builder accepts.
                    ])
                (font_family: ::std::string::String => ::std::string::String;
                    tag FontFamily; cascade [inherit]; resolve clone;
                    read any; painted widget;
                    style_docs [
                        /// Font family name. Inherited.
                    ];
                    props_docs [
                        /// Font family name. Inherited.
                    ])
                (font_size: $crate::FontSize => f32;
                    tag FontSize; cascade [inherit]; resolve font_size;
                    read valid_font_size; painted widget;
                    style_docs [
                        /// Font size: logical pixels, or a step of the type ramp
                        /// ([`FontSize`](crate::FontSize)). Inherited.
                    ];
                    props_docs [
                        /// Font size: logical pixels, or a step of the type ramp
                        /// ([`FontSize`](crate::FontSize)). Inherited.
                    ])
                (font_weight: $crate::FontWeight => $crate::FontWeight;
                    tag FontWeight; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Logical font weight. Inherited.
                    ];
                    props_docs [
                        /// Logical font weight. Inherited.
                    ])
                (font_style: $crate::FontStyle => $crate::FontStyle;
                    tag FontStyle; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Italic vs upright. Inherited.
                    ];
                    props_docs [
                        /// Italic vs upright. Inherited.
                    ])
                (text_align: $crate::TextAlign => $crate::TextAlign;
                    tag TextAlign; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Horizontal text alignment within the widget's content rect.
                        /// Inherited.
                    ];
                    props_docs [
                        /// Horizontal text alignment. Inherited.
                    ])
                (line_height: f32 => f32;
                    tag LineHeight; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Line height as a multiplier of `font_size`. Inherited.
                    ];
                    props_docs [
                        /// Line height as a multiplier of `font_size`. Inherited.
                    ])
                (letter_spacing: f32 => f32;
                    tag LetterSpacing; cascade [inherit]; resolve copy;
                    read finite; painted widget;
                    style_docs [
                        /// Extra tracking added after every glyph cluster, in logical pixels.
                        /// Inherited. `None` inherits; the cascade-reset default is `0.0` (no
                        /// extra tracking — byte-identical to un-tracked text).
                    ];
                    props_docs [
                        /// Extra tracking after every glyph cluster (logical px). Inherited.
                    ])
                (word_spacing: f32 => f32;
                    tag WordSpacing; cascade [inherit]; resolve copy;
                    read finite; painted widget;
                    style_docs [
                        /// Extra advance added to every inter-word space, in logical pixels.
                        /// Inherited. `None` inherits; the cascade default is `0.0`.
                    ];
                    props_docs [
                        /// Extra advance on every inter-word space (logical px). Inherited.
                    ])
                (text_decoration: $crate::TextDecoration => $crate::TextDecoration;
                    tag TextDecoration; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Text decoration (underline / strikethrough). Inherited. `None`
                        /// inherits; the cascade default is [`TextDecoration::None`].
                    ];
                    props_docs [
                        /// Underline / strikethrough decoration. Inherited.
                    ])
                (text_transform: $crate::TextTransform => $crate::TextTransform;
                    tag TextTransform; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Case transform applied to the **display** string (the model value is
                        /// untouched — see [`TextTransform`]). Inherited. `None` inherits; the
                        /// cascade default is [`TextTransform::None`] (display == model).
                    ];
                    props_docs [
                        /// Display-string case transform. Inherited.
                    ])
                (text_kind: ::openapp_paint::TextKind => ::openapp_paint::TextKind;
                    tag TextKind; cascade [inherit]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// **The text classification**: whether the text
                        /// under this node is chrome ([`TextKind::Label`](::openapp_paint::TextKind),
                        /// the cascade default) or a value from a host's model
                        /// ([`TextKind::Content`](::openapp_paint::TextKind)). Inherited. A
                        /// collection's mounted row declares `Content`; a `Content` text does
                        /// not take its ancestors' chrome `text_transform` / `text_decoration`
                        /// (its own declarations still apply). A TEXT fact only — it masks no
                        /// interaction state.
                    ];
                    props_docs [
                        /// Text classification (chrome `Label` / model `Content`). Inherited.
                    ])
                (padding: $crate::SpacingInsets => ::openapp_geo::Insets;
                    tag Padding; cascade [reset ::openapp_geo::Insets::default()]; resolve padding;
                    read any; painted widget;
                    style_docs [
                        /// Inner padding. Reset.
                    ];
                    props_docs [
                        /// Inner padding. Reset.
                    ])
                (border: $crate::Border => $crate::Border;
                    tag Border; cascade [reset $crate::Border::NONE]; resolve clone;
                    read any; painted widget;
                    style_docs [
                        /// Border around the widget's content rect. Reset.
                    ];
                    props_docs [
                        /// Border stroke. Reset.
                    ])
                (corner_radius: $crate::Radius => f32;
                    tag CornerRadius; cascade [reset 0.0]; resolve radius;
                    read any; painted widget;
                    style_docs [
                        /// Corner radius: logical pixels, or a step of the radius ramp
                        /// ([`Radius`](crate::Radius)). Reset.
                    ];
                    props_docs [
                        /// Uniform corner radius: logical pixels, or a step of the
                        /// radius ramp ([`Radius`](crate::Radius)). Reset.
                    ])
                (shadow: $crate::ShadowStyle => $crate::ShadowStyle;
                    tag Shadow; cascade [reset $crate::ShadowStyle::NONE]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Drop shadow — its colour may name a theme role. Reset.
                    ];
                    props_docs [
                        /// Drop shadow — its colour may name a theme role. Reset.
                    ])
                (outline: $crate::Outline => $crate::Outline;
                    tag Outline; cascade [reset $crate::Outline::NONE]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// Ring OUTSIDE the box ([`Outline`]); never affects measure or layout.
                        /// Reset.
                        ///
                        /// The stock focus indicator lives here: every stock pack's `focus` slot
                        /// carries [`crate::defaults::focus_outline`], and it paints only for
                        /// keyboard (focus-visible) focus ([`crate::PseudoStates::focus_visible`]).
                        ///
                        /// A user `focus` slot overlays the stock one per field like every state
                        /// slot, so one that leaves `outline` `None` KEEPS the stock focus ring —
                        /// styling focus never silently removes the keyboard focus indicator.
                        /// `Some(Outline::NONE)` removes it. See [`crate::resolve_style_slots`].
                    ];
                    props_docs [
                        /// Ring outside the box ([`Outline`]). Reset.
                    ])
                (wash: $crate::ThemeColor => $crate::ThemeColor;
                    tag Wash; cascade [reset $crate::ThemeColor::TRANSPARENT]; resolve copy;
                    read any; painted widget;
                    style_docs [
                        /// **The STATE LAYER** — ink laid OVER this surface's fill rather than
                        /// replacing it. Reset.
                        ///
                        /// This is the one field that COMPOSES. `background` always replaces:
                        /// declaring it in a `hover` slot means "while hovered, the fill IS this",
                        /// which is what a caller who writes `.hover_style(background)` means.
                        /// `wash` always composes: declaring it means "lay this over whatever is
                        /// beneath", which is what a pointer state means. Two fields, two laws,
                        /// each the same in every slot — as opposed to inferring the law from a
                        /// background's alpha, where a caller nudging a wash from 100 % to 99 %
                        /// would silently flip the semantics.
                        ///
                        /// The stock packs declare it in their `hover` / `active` slots and
                        /// NOTHING else, so a pointer state can never erase the ON look resolved
                        /// beneath it (`conf_style_composing_washes`). In the base slot it is a
                        /// permanent tint of the widget's own fill, which is the same law again.
                        ///
                        /// Carried unresolved like every colour, so a wash that names a
                        /// [`ColorRole`](crate::ColorRole) follows the READING scope's theme.
                    ];
                    props_docs [
                        /// **The STATE LAYER** — ink laid OVER the fill rather than replacing it;
                        /// see [`crate::Style::wash`] for the law. Reset.
                    ])
                (opacity: f32 => f32;
                    tag Opacity; cascade [reset 1.0]; resolve copy;
                    read any; painted runtime;
                    style_docs [
                        /// Opacity multiplier in `[0.0, 1.0]`. Reset.
                    ];
                    props_docs [
                        /// Opacity multiplier in `[0.0, 1.0]` (clamped at resolution). Reset.
                    ])
                (backdrop_material: $crate::BackdropMaterial => $crate::BackdropMaterial;
                    tag BackdropMaterial; cascade [reset $crate::BackdropMaterial::NONE]; resolve copy;
                    read any; painted runtime;
                    style_docs [
                        /// Compositor backdrop material. Reset; does not inherit.
                    ];
                    props_docs [
                        /// Reactive compositor backdrop material. Paint-only; reset.
                    ])
                (composition_isolation: $crate::CompositionIsolation => $crate::CompositionIsolation;
                    tag CompositionIsolation; cascade [reset $crate::CompositionIsolation::Auto]; resolve copy;
                    read any; painted runtime;
                    style_docs [
                        /// Compositor backdrop scope. Reset; does not inherit.
                    ];
                    props_docs [
                        /// Reactive compositor isolation. Paint-only; reset.
                    ])
            }
            computed_companions {
                (type_scale: $crate::TypeScale; equality memo)
                (spacing: $crate::SpacingScale; equality memo)
                // The radius ramp, a theme token like the spacing ramp.
                (radius: $crate::RadiusScale; equality memo)
                // Card `w3-25` — the motion scale, a theme token like the two ramps.
                (motion: $crate::MotionScale; equality memo)
                // Card api-tuning-consts — the dwell scale, the motion scale's twin for waits.
                (dwell: $crate::DwellScale; equality memo)
                // Card `w3-24` — the row density, a theme token like the motion scale.
                (density: $crate::Density; equality memo)
                (line_height_declared: bool; equality plain)
            }
            props_only {
                (cursor: $crate::CursorIcon;
                    props_docs [
                        /// Explicit cursor for this node; absence inherits along the hit-test
                        /// path. [`Style`] has no cursor: it is read by the runtime, not the
                        /// cascade.
                    ])
            }
        }
    };
}
pub(crate) use with_style_fields;
