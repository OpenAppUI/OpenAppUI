//! **ONE definition per theme token.**
//!
//! Every [`Theme`] token is ONE line of the [`theme_tokens!`] table below: its
//! field and doc, its stock values, its [`crate::ThemeSpec`] builder, its theme
//! file address, its diff class, its colour-role variant and ground, and its
//! accessibility rules. Everything else is GENERATED from that line — the
//! struct, `Theme::stock_light` / `stock_dark`, the builders, the `MemoEq` row,
//! the diff, [`ColorRole`] / [`GroundRole`], the theme file's colour setters
//! and the role adaptation. Adding a token is adding a line; there is no second
//! place to forget (the arm `misc_2::conf_w326_one_definition_per_token`
//! is RED on any hand-written enumeration outside this file).
//!
//! The ACCESSIBILITY rules a line names are the ONLY ones that run: the
//! increase-contrast phases run in a fixed order — `pole` (the backdrop and its
//! ink), then `pair` (a fill against its own ink, the ink snapped to a pole
//! first; the ink's own line says `by_pair`), then `derive` (a role derived
//! from the adapted ones) — and reduce-transparency runs each line's
//! `transparency` rule. The bespoke rules are hand-written functions in
//! `accessibility_adapt.rs` that a line NAMES; a function no line names never
//! runs.

use std::time::Duration;

use openapp_paint::{Color, Shadow};

use crate::field_tag::{classify, StyleField};
use crate::palette;
use crate::FieldTag;
use crate::{
    ChartPalette, Density, DwellScale, ElevationScale, FocusRing, LineScale, MotionEasing,
    MotionScale, RadiusScale, SpacingScale, TypeScale, WashScale,
};

/// One theme-file slot of a VALUE token: a place in the [`Theme`] and the kind
/// of value the theme file may write there. The table's value
/// lines and the `theme_scale!` sub-key lines produce these; the theme-file
/// parser validates by KIND and writes — it names no token.
#[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
pub(crate) enum TokenSlot<'a> {
    /// A finite, strictly positive number (a type size, a density ratio).
    Positive(&'a mut f32),
    /// A finite, non-negative number (a spacing / radius step, a ring width).
    NonNeg(&'a mut f32),
    /// Any finite number (an offset, a spread).
    Finite(&'a mut f32),
    /// A number within `0..=1` (an opacity).
    Unit(&'a mut f32),
    /// A duration, written in milliseconds (finite, non-negative).
    Millis(&'a mut Duration),
    /// A motion easing, by name.
    Easing(&'a mut MotionEasing),
    /// An integer alpha within `0..=255` (a wash).
    Alpha(&'a mut u8),
    /// A hex colour (a shadow's colour).
    Colour(&'a mut Color),
    /// A string (the font family).
    Text(&'a mut String),
    /// A drop shadow — a sub-table `[section.key]` of the shadow keys.
    Shadow(&'a mut Shadow),
}

/// A shadow sub-table's keys (`[elevation.<preset>]`).
const SHADOW_KEYS: [&str; 5] = ["color", "offset_x", "offset_y", "blur", "spread"];

impl<'a> TokenSlot<'a> {
    /// The slot of one shadow sub-table key, or `None` for a key a shadow lacks.
    pub(crate) fn shadow_slot(shadow: &'a mut Shadow, key: &str) -> Option<Self> {
        Some(match key {
            "color" => Self::Colour(&mut shadow.color),
            "offset_x" => Self::Finite(&mut shadow.offset.x),
            "offset_y" => Self::Finite(&mut shadow.offset.y),
            "blur" => Self::NonNeg(&mut shadow.blur),
            "spread" => Self::Finite(&mut shadow.spread),
            _ => return None,
        })
    }

    /// This slot's value as theme-file text: a `key = value` line into
    /// `flat`, a shadow as its own `[section.key]` sub-table into `tables`
    /// (the registry's theme-file samples, `Theme::TOKENS`).
    pub(crate) fn render_toml(
        self,
        section: &str,
        key: &str,
        flat: &mut String,
        tables: &mut String,
    ) {
        let value = match self {
            Self::Positive(v) | Self::NonNeg(v) | Self::Finite(v) | Self::Unit(v) => {
                format!("{v:?}")
            }
            Self::Millis(d) => d.as_millis().to_string(),
            Self::Easing(e) => format!("\"{}\"", e.toml_name()),
            Self::Alpha(a) => a.to_string(),
            Self::Colour(c) => format!("\"#{:02X}{:02X}{:02X}{:02X}\"", c.r(), c.g(), c.b(), c.a()),
            Self::Text(s) => format!("\"{s}\""),
            Self::Shadow(shadow) => {
                tables.push_str(&format!("[{section}.{key}]\n"));
                for sub in SHADOW_KEYS {
                    if let Some(slot) = TokenSlot::shadow_slot(shadow, sub) {
                        slot.render_toml(section, sub, tables, &mut String::new());
                    }
                }
                return;
            }
        };
        flat.push_str(&format!("{key} = {value}\n"));
    }
}

/// One SCALE's sub-keys, from ONE line each: the struct and
/// its field docs, its `MemoEq` row, its theme-file keys (validated by the
/// line's slot kind) and its registry sample. A sub-key added to the scale is
/// a line in its invocation; the theme file and the registry follow.
///
/// Line grammar: `$(#[doc])* name: Type = kind(sample),` where `kind` is a
/// [`TokenSlot`] kind (`positive` / `nonneg` / `finite` / `unit` / `millis` /
/// `easing` / `alpha` / `colour` / `text` / `shadow`) and `sample` a non-stock
/// value the registry writes through both doors.
///
/// The generated struct is `#[non_exhaustive]` (API policy P1): apps build a
/// scale from its `baseline()` and the `with_*` setters written next to it,
/// so a sub-key added here also gets its setter there.
macro_rules! theme_scale {
    (
        $(#[$attr:meta])*
        pub struct $T:ident {
            $(
                $(#[$fdoc:meta])*
                $f:ident: $fty:ty = $kind:ident($sample:expr),
            )*
        }
    ) => {
        $(#[$attr])*
        #[non_exhaustive]
        pub struct $T {
            $( $(#[$fdoc])* pub $f: $fty, )*
        }

        // Field-wise `MemoEq` — every sub-key, from the lines above.
        openapp_geo::memo_eq_fields!($T { $( $f ),* });

        impl $T {
            /// The theme-file sub-keys, and whether each is a sub-table
            /// (`[section.key]`, a shadow) rather than a `key = value` line.
            #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
            pub(crate) const TOML_KEYS: &'static [(&'static str, bool)] =
                &[ $( (stringify!($f), $crate::theme_tokens::theme_scale!(@is_table $kind)), )* ];

            /// The theme-file slot of sub-key `key`, or `None` for a key the
            /// scale lacks.
            pub(crate) fn token_slot(&mut self, key: &str) -> Option<$crate::theme_tokens::TokenSlot<'_>> {
                match key {
                    $( stringify!($f) => Some($crate::theme_tokens::theme_scale!(@slot $kind, &mut self.$f)), )*
                    _ => None,
                }
            }

            /// The registry sample: every sub-key off stock.
            pub(crate) fn token_sample() -> Self {
                Self { $( $f: $sample, )* }
            }

            /// This scale as theme-file text under `[section]` (and its
            /// sub-tables) — the registry's theme-file sample.
            pub(crate) fn render_toml(&mut self, section: &str) -> String {
                let (mut flat, mut tables) = (String::new(), String::new());
                for (key, _) in Self::TOML_KEYS {
                    if let Some(slot) = self.token_slot(key) {
                        slot.render_toml(section, key, &mut flat, &mut tables);
                    }
                }
                let head = if flat.is_empty() { String::new() } else { format!("[{section}]\n{flat}") };
                head + &tables
            }
        }
    };

    (@is_table shadow) => { true };
    (@is_table $kind:ident) => { false };

    (@slot positive, $p:expr) => { $crate::theme_tokens::TokenSlot::Positive($p) };
    (@slot nonneg, $p:expr) => { $crate::theme_tokens::TokenSlot::NonNeg($p) };
    (@slot finite, $p:expr) => { $crate::theme_tokens::TokenSlot::Finite($p) };
    (@slot unit, $p:expr) => { $crate::theme_tokens::TokenSlot::Unit($p) };
    (@slot millis, $p:expr) => { $crate::theme_tokens::TokenSlot::Millis($p) };
    (@slot easing, $p:expr) => { $crate::theme_tokens::TokenSlot::Easing($p) };
    (@slot alpha, $p:expr) => { $crate::theme_tokens::TokenSlot::Alpha($p) };
    (@slot colour, $p:expr) => { $crate::theme_tokens::TokenSlot::Colour($p) };
    (@slot text, $p:expr) => { $crate::theme_tokens::TokenSlot::Text($p) };
    (@slot shadow, $p:expr) => { $crate::theme_tokens::TokenSlot::Shadow($p) };
    (@slot $other:ident, $p:expr) => {
        compile_error!(concat!("theme_scale!: unknown slot kind `", stringify!($other), "`"))
    };
}
pub(crate) use theme_scale;

/// The sample colour the registry's role doors write (`#0A0B0C`): no stock
/// role is this colour, so a door that reached the field shows.
// PALETTE-EXEMPT: a test-registry sample, never painted by a stock theme.
pub(crate) const TOKEN_SAMPLE_COLOUR: Color = Color::rgb(0x0A, 0x0B, 0x0C);

/// The sample shadow the registry's elevation doors write: every field off
/// every stock preset.
// PALETTE-EXEMPT: a test-registry sample, never painted by a stock theme.
pub(crate) const TOKEN_SAMPLE_SHADOW: Shadow = Shadow::new(
    openapp_geo::Point::new(1.0, 2.0),
    3.0,
    Color::rgba(0x0A, 0x0B, 0x0C, 0x40),
)
.with_spread(0.5);

/// What kind of token a table line defines. Each descriptor distinguishes a
/// colour role from an ordinary value or the light/dark mode bit, so theme-file
/// readers and token audits interpret the same table entry consistently.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// A colour role (a [`ColorRole`] variant).
    Role,
    /// A value token: the font family, a scale, a scalar.
    Value,
    /// The light / dark mode bit.
    Mode,
}

/// One table line, as data — [`Theme::TOKENS`].
#[doc(hidden)]
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct TokenDesc {
    /// The field name.
    pub name: &'static str,
    /// The field's type, as written in the table.
    pub ty: &'static str,
    /// The line's kind.
    pub kind: TokenKind,
    /// The [`crate::ThemeSpec`] builder's name.
    pub builder: &'static str,
    /// The theme file address `(section, key)`, if the file can set it (a
    /// scale's key is `*`: every sub-key of its `theme_scale!` lines).
    pub toml: Option<(&'static str, &'static str)>,
    /// The colour-role variant (roles only).
    pub role: Option<ColorRole>,
    /// Write a colour into this role's field (roles only).
    pub set_role_colour: Option<fn(&mut Theme, Color)>,
    /// The builder door with a non-stock sample value (`None`: the line has
    /// no sample yet — the door is unproven).
    pub spec_sample: Option<fn(crate::ThemeSpec) -> crate::ThemeSpec>,
    /// A theme file setting this token to the same sample value.
    pub toml_sample: Option<fn() -> String>,
    /// Whether this token differs between two themes (`MemoEq`).
    pub differs: fn(&Theme, &Theme) -> bool,
    /// The increase-contrast rules the line names.
    pub contrast: &'static [&'static str],
    /// The reduce-transparency rule the line names.
    pub transparency: &'static str,
    /// The reduce-motion rules the line names.
    pub motion: &'static [&'static str],
}

/// The table's grammar. See the module doc; one invocation, below.
macro_rules! theme_tokens {
    (
        $(#[$theme_attr:meta])*
        pub struct Theme;
        $(#[$role_attr:meta])*
        pub enum ColorRole;
        $(#[$ground_attr:meta])*
        pub enum GroundRole;

        roles {
            $(
                $(#[$doc:meta])*
                $name:ident: $variant:ident {
                    role_doc: { $(#[$vdoc:meta])* },
                    ground: [ $( $(#[$gdoc:meta])* ink $ink:ident )? ],
                    light: $light:expr,
                    dark: $dark:expr,
                    builder: $builder:ident $(then $flag:ident)? { $(#[$bdoc:meta])* },
                    toml: $toml:literal,
                    diff: $diff:expr,
                    contrast: [ $( $ckind:ident ( $($carg:tt)* ) ),* ],
                    transparency: $trans:ident,
                    system_color: $system_color:expr,
                }
            )*
        }

        values {
            $(
                $(#[$vdoc2:meta])*
                $vname:ident: $vty:ty {
                    light: $vlight:expr,
                    dark: $vdark:expr,
                    builder: $vbuilder:ident { $(#[$vbdoc:meta])* },
                    toml: $tsection:literal $( . $tkey:literal as $tslot:ident )?,
                    sample: $vsample:expr,
                    diff: $vdiff:expr,
                    contrast: [ $( $vck:ident ( $($vcarg:tt)* ) ),* ],
                    motion: [ $( $vmk:ident ( $($vmarg:tt)* ) ),* ],
                }
            )*
        }

        mode {
            $(#[$mdoc:meta])*
            $mname:ident: bool {
                light: $mlight:expr,
                dark: $mdark:expr,
                builder: $mbuilder:ident { $(#[$mbdoc:meta])* },
            }
        }
    ) => {
        $(#[$theme_attr])*
        pub struct Theme {
            $( $(#[$doc])* pub $name: Color, )*
            $( $(#[$vdoc2])* pub $vname: $vty, )*
            $(#[$mdoc])* pub(crate) $mname: bool,
            pub(crate) app_roles: std::collections::BTreeMap<&'static str, Color>,
        }

        impl Theme {
            /// Install a colour for an app key. Last write for the same key wins.
            /// A role-only change uses the existing paint-only theme delivery path.
            pub fn with_role(mut self, role: crate::AppColorRole, colour: Color) -> Self {
                self.app_roles.insert(role.name(), colour); self
            }
            /// The colour installed for this key, or None in an unbranded scope.
            pub fn app_role(&self, role: crate::AppColorRole) -> Option<Color> {
                self.app_roles.get(role.name()).copied()
            }
            /// Apply a brand template's changes from its stock family to this appearance.
            /// The receiving mode stays selected by the app; default template values
            /// inherit that mode's stock values. Explicit changed tokens stay branded.
            pub fn with_overrides_from(mut self, template: &Theme) -> Self {
                fn copy<T: openapp_geo::MemoEq + Clone>(target: &mut T, value: &T, stock: &T) {
                    if !value.memo_eq(stock) { *target = value.clone(); }
                }
                let stock = if template.$mname { Self::dark() } else { Self::light() };
                $( copy(&mut self.$name, &template.$name, &stock.$name); )*
                $( copy(&mut self.$vname, &template.$vname, &stock.$vname); )*
                self.app_roles.extend(template.app_roles.iter().map(|(key, value)| (*key, *value)));
                self
            }
            /// The light stock token set, before the derived roles
            /// (`Theme::light` derives the selection and the disabled dim on it).
            pub(crate) fn stock_light() -> Self {
                Self {
                    $( $name: $light, )*
                    $( $vname: $vlight, )*
                    $mname: $mlight,
                    app_roles: Default::default(),
                }
            }

            /// The dark stock token set, before the derived roles.
            pub(crate) fn stock_dark() -> Self {
                Self {
                    $( $name: $dark, )*
                    $( $vname: $vdark, )*
                    $mname: $mdark,
                    app_roles: Default::default(),
                }
            }
        }

        // Field-wise `MemoEq` — every token, from the table.
        openapp_geo::memo_eq_fields!(Theme {
            $( $name, )*
            $( $vname, )*
            $mname,
            app_roles
        });

        impl crate::ThemeSpec {
            $(
                $(#[$bdoc])*
                pub fn $builder(mut self, value: Color) -> Self {
                    self.roles.$name = value;
                    $( self.$flag = true; )?
                    self
                }
            )*
            $(
                $(#[$vbdoc])*
                pub fn $vbuilder(mut self, value: $vty) -> Self {
                    self.roles.$vname = value;
                    self
                }
            )*
            $(#[$mbdoc])*
            pub fn $mbuilder(mut self, value: bool) -> Self {
                self.$mname = value;
                self
            }
        }

        /// Report the diff class of every token that differs between `a` and
        /// `b` (compared by `MemoEq`, so a NaN step compares reflexively). The
        /// mode bit is metadata — a real mode flip co-changes the roles, which
        /// are diffed.
        pub(crate) fn token_diff_tags(a: &Theme, b: &Theme, mut report: impl FnMut(Option<FieldTag>)) {
            use openapp_geo::MemoEq as _;
            if !a.app_roles.memo_eq(&b.app_roles) { report(Some(FieldTag::PaintOnly)); }
            $( if !a.$name.memo_eq(&b.$name) { report($diff); } )*
            $( if !a.$vname.memo_eq(&b.$vname) { report($vdiff); } )*
        }

        $(#[$role_attr])*
        pub enum ColorRole {
            $( $(#[$vdoc])* $variant, )*
        }

        impl ColorRole {
            /// Every role, in table order — for the rosters that sweep them.
            /// Complete by construction: the enum and this slice are generated
            /// from the same lines of `theme_tokens!`. A slice, not an array:
            /// its length is not API, so a new role is not a break (A13).
            pub const fn all() -> &'static [ColorRole] {
                const ALL: &[ColorRole] = &[ $( ColorRole::$variant, )* ];
                ALL
            }

            /// This role's colour in `theme`.
            ///
            /// `theme` is the theme of the node being painted — already
            /// accessibility-adapted and already scoped, because a `with_theme`
            /// scope resolves its own. That is the entire reason a role beats a
            /// literal.
            pub fn resolve(self, theme: &Theme) -> Color {
                match self {
                    $( Self::$variant => theme.$name, )*
                }
            }
        }

        $(#[$ground_attr])*
        pub enum GroundRole {
            $( $(
                $(#[$gdoc])*
                #[doc = ""]
                #[doc = concat!("Inked by [`ColorRole::", stringify!($ink), "`] ([`Self::ink`]).")]
                $variant,
            )? )*
        }

        impl GroundRole {
            /// Every ground, in table order, for rosters that sweep them.
            /// Complete by construction (generated from the role lines that
            /// name an ink). A slice: its length is not API (A13).
            pub const fn all() -> &'static [GroundRole] {
                const ALL: &[GroundRole] = &[ $( $( { let _ = ColorRole::$ink; GroundRole::$variant }, )? )* ];
                ALL
            }

            /// The ink that reads ON this ground — the role a wash laid on it
            /// takes (the line's `ground: [ink …]` column).
            pub fn ink(self) -> ColorRole {
                match self {
                    $( $( Self::$variant => ColorRole::$ink, )? )*
                }
            }

            /// This ground as a plain colour role.
            pub fn role(self) -> ColorRole {
                match self {
                    $( $( Self::$variant => { let _ = ColorRole::$ink; ColorRole::$variant } )? )*
                }
            }
        }

        /// The theme file's colour setter for `key` (`[colors] key = "#…"`), or
        /// `None` for a key no role answers to.
        #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
        pub(crate) fn color_setter(key: &str) -> Option<fn(&mut Theme, Color)> {
            match key {
                $( $toml => Some(|theme: &mut Theme, value: Color| theme.$name = value), )*
                _ => None,
            }
        }

        /// Increase-contrast, the role phases (`pole` → `pair` → `derive`),
        /// each line's named rules in table order.
        pub(crate) fn adapt_roles_for_contrast(t: &mut Theme, backdrop: Color) {
            $( $( theme_tokens!(@contrast pole, t, backdrop, $name, $ckind($($carg)*)); )* )*
            $( $( theme_tokens!(@contrast pair, t, backdrop, $name, $ckind($($carg)*)); )* )*
            $( $( theme_tokens!(@contrast derive, t, backdrop, $name, $ckind($($carg)*)); )* )*
        }

        /// Chosen system colors, mapped by each role's metadata in this table.
        /// These opaque OS choices bypass portable pole/pair/derive adaptation.
        pub(crate) fn adapt_roles_for_system_colors(t: &mut Theme, colors: &[[u8; 3]; 6]) {
            $(
                let [r, g, b] = colors[$system_color];
                t.$name = Color::rgb(r, g, b);
            )*
        }

        /// Reduce-transparency, each role line's `transparency` rule.
        pub(crate) fn adapt_roles_for_transparency(t: &mut Theme) {
            $( theme_tokens!(@transparency t, $name, $trans); )*
        }

        /// Increase-contrast, each VALUE line's named rules (the floors) in
        /// table order. Independent of the roles, so the phase order is moot.
        pub(crate) fn adapt_values_for_contrast(t: &mut Theme) {
            $( $( theme_tokens!(@value_rule contrast, t, $vck($($vcarg)*)); )* )*
        }

        /// Reduce-motion, each VALUE line's named rules.
        pub(crate) fn adapt_values_for_motion(t: &mut Theme) {
            $( $( theme_tokens!(@value_rule motion, t, $vmk($($vmarg)*)); )* )*
        }

        /// The theme file's slot for `[table] key` among the VALUE tokens —
        /// each line's `toml` column: a scalar's one key, or every sub-key of a
        /// scale's `theme_scale!` lines (a shadow sub-key as its own
        /// `[section.key]` sub-table). `None` for an address no line answers to.
        #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
        pub(crate) fn value_slot<'a>(theme: &'a mut Theme, table: &str, key: &str) -> Option<TokenSlot<'a>> {
            $( theme_tokens!(@value_slot theme, $vname, table, key, $tsection $(, $tkey, $tslot)?); )*
            None
        }

        /// Whether `[header]` is a table some VALUE line addresses.
        #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
        pub(crate) fn is_value_table(header: &str) -> bool {
            $( if theme_tokens!(@value_table header, $vty, $tsection $(, $tkey)?) { return true; } )*
            false
        }

        impl Theme {
            /// Every token of the `theme_tokens!` table, in
            /// table order: the registry the arms sweep (a token added to the
            /// table is swept the day it lands). Not a second definition: it
            /// is generated from the same lines.
            #[doc(hidden)]
            pub const TOKENS: &'static [TokenDesc] = &[
                $( TokenDesc {
                    name: stringify!($name),
                    ty: "Color",
                    kind: TokenKind::Role,
                    builder: stringify!($builder),
                    toml: Some(("colors", $toml)),
                    role: Some(ColorRole::$variant),
                    set_role_colour: Some(|theme: &mut Theme, value: Color| theme.$name = value),
                    spec_sample: Some(|spec: crate::ThemeSpec| spec.$builder(TOKEN_SAMPLE_COLOUR)),
                    toml_sample: Some(|| String::from(concat!("[colors]\n", $toml, " = \"#0A0B0C\"\n"))),
                    differs: |a: &Theme, b: &Theme| {
                        use openapp_geo::MemoEq as _;
                        !a.$name.memo_eq(&b.$name)
                    },
                    contrast: &[ $( stringify!($ckind), )* ],
                    transparency: stringify!($trans),
                    motion: &[],
                }, )*
                $( TokenDesc {
                    name: stringify!($vname),
                    ty: stringify!($vty),
                    kind: TokenKind::Value,
                    builder: stringify!($vbuilder),
                    toml: Some(($tsection, theme_tokens!(@key_or_star $($tkey)?))),
                    role: None,
                    set_role_colour: None,
                    spec_sample: Some(|spec: crate::ThemeSpec| spec.$vbuilder($vsample)),
                    toml_sample: Some(|| {
                        let mut sample: $vty = $vsample;
                        theme_tokens!(@render sample, $tsection $(, $tkey, $tslot)?)
                    }),
                    differs: |a: &Theme, b: &Theme| {
                        use openapp_geo::MemoEq as _;
                        !a.$vname.memo_eq(&b.$vname)
                    },
                    contrast: &[ $( stringify!($vck), )* ],
                    transparency: "keep",
                    motion: &[ $( stringify!($vmk), )* ],
                }, )*
                TokenDesc {
                    name: stringify!($mname),
                    ty: "bool",
                    kind: TokenKind::Mode,
                    builder: stringify!($mbuilder),
                    toml: Some(("theme", "dark")),
                    role: None,
                    set_role_colour: None,
                    spec_sample: Some(|spec: crate::ThemeSpec| spec.$mbuilder(true)),
                    toml_sample: Some(|| String::from("[theme]\ndark = true\n")),
                    differs: |a: &Theme, b: &Theme| a.$mname != b.$mname,
                    contrast: &[],
                    transparency: "keep",
                    motion: &[],
                },
            ];
        }

        // Every rule a line names is one the grammar knows (a typo is a compile
        // error, never a rule that silently does not run).
        $( $( theme_tokens!(@known_contrast $ckind); )* )*
        $( theme_tokens!(@known_transparency $trans); )*
        $( $( theme_tokens!(@known_value_rule contrast $vck); )* )*
        $( $( theme_tokens!(@known_value_rule motion $vmk); )* )*
    };

    (@contrast pole, $t:ident, $b:ident, $name:ident, pole($rule:path)) => { $rule($t, $b); };
    (@contrast pair, $t:ident, $b:ident, $name:ident, pair($ink:ident)) => {{
        let ink = crate::accessibility_adapt::forced_backdrop($t.$ink);
        $t.$ink = ink;
        $t.$name = crate::accessibility_adapt::strengthen_accent_for_label($t.$name, ink);
    }};
    (@contrast derive, $t:ident, $b:ident, $name:ident, derive($rule:path)) => { $rule($t, $b); };
    (@contrast $phase:ident, $t:ident, $b:ident, $name:ident, $kind:ident($($arg:tt)*)) => {};

    (@transparency $t:ident, $name:ident, opacify) => {
        $t.$name = crate::accessibility_adapt::opacify_color($t.$name);
    };
    (@transparency $t:ident, $name:ident, keep) => {};

    (@value_rule contrast, $t:ident, floor($rule:path)) => { $rule($t); };
    (@value_rule motion, $t:ident, instant($rule:path)) => { $rule($t); };

    (@value_slot $theme:ident, $f:ident, $table:ident, $key:ident, $sec:literal, $tkey:literal, $slot:ident) => {
        if $table == $sec && $key == $tkey {
            return Some(theme_scale!(@slot $slot, &mut $theme.$f));
        }
    };
    (@value_slot $theme:ident, $f:ident, $table:ident, $key:ident, $sec:literal) => {
        if $table == $sec {
            return $theme.$f.token_slot($key).filter(|slot| !matches!(slot, TokenSlot::Shadow(_)));
        }
        if let Some(sub) = $table.strip_prefix(concat!($sec, ".")) {
            return match $theme.$f.token_slot(sub) {
                Some(TokenSlot::Shadow(shadow)) => TokenSlot::shadow_slot(shadow, $key),
                _ => None,
            };
        }
    };

    (@value_table $h:ident, $ty:ty, $sec:literal, $tkey:literal) => { $h == $sec };
    (@value_table $h:ident, $ty:ty, $sec:literal) => {
        ($h == $sec && <$ty>::TOML_KEYS.iter().any(|(_, table)| !table))
            || $h.strip_prefix(concat!($sec, ".")).is_some_and(|sub| {
                <$ty>::TOML_KEYS.iter().any(|(key, table)| *table && *key == sub)
            })
    };

    (@key_or_star $tkey:literal) => { $tkey };
    (@key_or_star) => { "*" };

    (@render $v:ident, $sec:literal, $tkey:literal, $slot:ident) => {{
        let (mut flat, mut tables) = (String::new(), String::new());
        theme_scale!(@slot $slot, &mut $v).render_toml($sec, $tkey, &mut flat, &mut tables);
        format!("[{}]\n{flat}{tables}", $sec)
    }};
    (@render $v:ident, $sec:literal) => { $v.render_toml($sec) };

    (@known_value_rule contrast floor) => {};
    (@known_value_rule motion instant) => {};
    (@known_value_rule $leg:ident $other:ident) => {
        compile_error!(concat!("theme_tokens!: unknown ", stringify!($leg), " rule `", stringify!($other), "` on a value line"));
    };

    (@count $($x:ident)*) => { <[()]>::len(&[ $( theme_tokens!(@unit $x), )* ]) };
    (@unit $x:ident) => { () };

    (@known_contrast pole) => {};
    (@known_contrast pair) => {};
    (@known_contrast derive) => {};
    (@known_contrast by_pair) => {};
    (@known_contrast none) => {};
    (@known_contrast $other:ident) => {
        compile_error!(concat!("theme_tokens!: unknown contrast rule `", stringify!($other), "`"));
    };
    (@known_transparency opacify) => {};
    (@known_transparency keep) => {};
    (@known_transparency $other:ident) => {
        compile_error!(concat!("theme_tokens!: unknown transparency rule `", stringify!($other), "`"));
    };
}

theme_tokens! {
    /// Application-wide palette + per-widget-kind sub-themes.
    ///
    /// `#[non_exhaustive]` so the palette can grow further tokens without
    /// breaking apps that pattern-match on `Theme`. The struct itself is
    /// intentionally `Clone + Debug` — `Theme` is small and infrequently
    /// constructed.
    ///
    /// # Adding a token
    ///
    /// A token is ONE line of this table (`theme_tokens.rs`): the field, its
    /// stock values, its builder, its theme file address, its diff class and
    /// its accessibility rules. Everything else is generated from that line.
    ///
    /// # TOKENS ONLY (CARD B1 — read this before adding a field)
    ///
    /// `Theme` carries **TOKENS ONLY**: the semantic color roles + the type /
    /// spacing / radius / elevation ramps + the mode bit. It does NOT carry
    /// per-widget-kind sub-theme structs. Each widget's stock (unadapted,
    /// unoverridden) appearance is a pure FUNCTION of these tokens, computed on
    /// read by the [`crate::defaults`] module (`defaults::button_slots`,
    /// `defaults::text_field_slots`, `defaults::dialog_surface`, `defaults::code_area`,
    /// `defaults::rich_doc_area`, `defaults::menu_row` / `menu_separator` /
    /// `menu_panel`). This gives ONE home for every default (the token), and no
    /// second, cascade-outranking override path.
    ///
    /// # THE SUB-THEME RULE (the discipline the token layer keeps)
    ///
    /// An INHERITED property (`color`, `font_family`, `font_size`, `font_weight`,
    /// `font_style`, `text_align`, `line_height`, `letter_spacing`,
    /// `word_spacing`, `text_decoration`, `text_transform`) reaches a
    /// widget through the cascade, whose root is built from this very `Theme`
    /// ([`crate::ComputedStyle::from_theme`]). A widget whose type ramp differs
    /// from body text expresses that by reading a NAMED [`TypeScale`] step off the
    /// cascade — never by carrying an absolute size on a per-instance slot, which
    /// would be a second, competing path that could outrank an ancestor that
    /// deliberately restyled its subtree. RESET properties (`background`,
    /// `padding`, `border`, `corner_radius`, `shadow`, `opacity`) do not inherit,
    /// so a widget's default for them is the token-driven pack ([`crate::defaults`])
    /// and a per-instance override is a [`crate::Styleable`] slot / a part builder.
    #[non_exhaustive]
    #[derive(Clone, Debug, PartialEq)]
    pub struct Theme;
    /// A named colour in a [`Theme`] — the vocabulary an app can use at build
    /// time, before any theme exists.
    ///
    /// Every variant maps 1:1 to a field of [`Theme`]; the mapping is the whole
    /// definition, and [`Self::resolve`] is its only reader.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[non_exhaustive]
    pub enum ColorRole;
    /// A role a surface is PAINTED WITH — the grounds a state wash can be laid on.
    ///
    /// A wash is ink at low alpha laid over a ground, so its colour has to come
    /// from the ground's own ink pair: a 9 %-black wash reads on a light panel and
    /// vanishes on a `primary` button. The parameter therefore cannot be an
    /// arbitrary [`ColorRole`] — `wash(theme, OnPrimary, Hover)` would compile and
    /// quietly paint ink on ink. This enum makes that unrepresentable: it names
    /// exactly the roles that HAVE an `on_*` partner, and [`Self::ink`] is total by
    /// exhaustive match with no fallback arm.
    ///
    /// `#[non_exhaustive]`: an app names a ground and the framework reads it;
    /// a new role with an `on_*` partner adds a ground.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[non_exhaustive]
    pub enum GroundRole;

    roles {
        /// Primary brand color (typically buttons, focus rings, links).
        primary: Primary {
            role_doc: {
                /// The brand's primary fill.
            },
            ground: [
                /// The brand's primary fill.
                ink OnPrimary
            ],
            light: palette::PRIMARY_FILL_LIGHT,
            dark: palette::PRIMARY_FILL_DARK,
            builder: with_primary then derive_selection {
                /// Set the `primary` role (drives the derived Primary button fill + focus
                /// rings). By-value `self` for chaining.
            },
            toml: "primary",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_primary)],
            transparency: opacify,
            system_color: 4,
        }
        /// THE neutral control fill: the resting surface of the Secondary button,
        /// chip, segmented-control track, sidebar, slider / dial track and
        /// number-field stepper ([`crate::defaults::neutral_fill`]).
        secondary: Secondary {
            role_doc: {
                /// The brand's secondary fill.
            },
            ground: [
                /// The brand's secondary fill — THE neutral control fill.
                ink OnSecondary
            ],
            light: palette::NEUTRAL_FILL_LIGHT,
            dark: palette::NEUTRAL_FILL_DARK,
            builder: with_secondary {
                /// Set the `secondary` role — THE neutral control fill (Secondary button,
                /// chip, segmented-control track, sidebar, slider / dial track, stepper).
            },
            toml: "secondary",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_secondary)],
            transparency: opacify,
            system_color: 2,
        }
        /// App-window background color.
        background: Background {
            role_doc: {
                /// The window's base surface.
            },
            ground: [
                /// The window's base surface.
                ink OnBackground
            ],
            light: palette::NEUTRAL_BACKDROP_LIGHT,
            dark: palette::NEUTRAL_BACKDROP_DARK,
            builder: with_background {
                /// Set the `background` role (the app-window / band backdrop color, seeds
                /// [`crate::ComputedStyle::from_theme`]'s `background`). By-value `self` for
                /// chaining. `ThemeSpec::for_surface` composes over it.
            },
            toml: "background",
            diff: Some(classify(StyleField::Background)),
            contrast: [pole(crate::accessibility_adapt::pole_background)],
            transparency: opacify,
            system_color: 0,
        }
        /// Panel / input surface (slightly elevated above background).
        surface: Surface {
            role_doc: {
                /// An elevated pane over the background (popovers, menus, panels).
            },
            ground: [
                /// An elevated pane over the background (popovers, menus, panels).
                ink OnBackground
            ],
            light: palette::NEUTRAL_SURFACE_WHITE,
            dark: palette::NEUTRAL_SURFACE_DARK,
            builder: with_surface {
                /// Set the `surface` role (the elevated panel / input surface,
                /// seeds [`crate::ComputedStyle::from_theme`]'s `surface`).
            },
            toml: "surface",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pole(crate::accessibility_adapt::pole_surface)],
            transparency: opacify,
            system_color: 0,
        }
        /// Text color used on top of [`Self::primary`] (e.g. button labels).
        on_primary: OnPrimary {
            role_doc: {
                /// Ink that reads on [`Self::Primary`].
            },
            ground: [],
            light: palette::NEUTRAL_SURFACE_WHITE,
            dark: palette::NEUTRAL_SURFACE_WHITE,
            builder: with_on_primary then derive_selection {
                /// Set the `on_primary` role (the on-accent text color for the derived
                /// Primary/Destructive variants).
            },
            toml: "on_primary",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
        /// Ink on top of [`Self::secondary`] (Secondary button label, chip label,
        /// stepper chevrons, segmented-control labels).
        on_secondary: OnSecondary {
            role_doc: {
                /// Ink that reads on [`Self::Secondary`].
            },
            ground: [],
            light: palette::NEUTRAL_TEXT_BLACK,
            dark: palette::NEUTRAL_SURFACE_WHITE,
            builder: with_on_secondary {
                /// Set the `on_secondary` role (the ink drawn on [`Self::with_secondary`]).
            },
            toml: "on_secondary",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 3,
        }
        /// Text color used on top of [`Self::background`] (default text).
        on_background: OnBackground {
            role_doc: {
                /// The default ink on [`Self::Background`] — the cascade's starting ink.
            },
            ground: [],
            light: palette::NEUTRAL_TEXT_BLACK,
            dark: palette::NEUTRAL_SURFACE_WHITE,
            builder: with_on_background {
                /// Set the `on_background` role (the default text color on top of
                /// [`Self::with_background`], seeds
                /// [`crate::ComputedStyle::from_theme`]'s `color`). NEW.
            },
            toml: "on_background",
            diff: Some(classify(StyleField::Color)),
            contrast: [pole(crate::accessibility_adapt::pole_on_background)],
            transparency: opacify,
            system_color: 1,
        }
        /// Subdued text on [`Self::background`] / [`Self::surface`]: placeholders,
        /// captions, notes, inactive labels. Still clears 4.5:1 on both.
        on_background_muted: OnBackgroundMuted {
            role_doc: {
                /// Secondary ink on [`Self::Background`]: captions, placeholders, the
                /// "muted" every app reaches for first.
            },
            ground: [],
            light: palette::NEUTRAL_TEXT_MUTED_LIGHT,
            dark: palette::NEUTRAL_TEXT_MUTED_DARK,
            builder: with_on_background_muted {
                /// Set the `on_background_muted` role (subdued text on the background /
                /// surface: placeholders, captions, notes).
            },
            toml: "on_background_muted",
            diff: Some(FieldTag::PaintOnly),
            contrast: [derive(crate::accessibility_adapt::derive_muted_ink)],
            transparency: opacify,
            system_color: 1,
        }
        /// Error / destructive-action fill (Destructive button, default badge,
        /// error toast / banner) and the error graphic (spell squiggle). Clears
        /// 3:1 as a graphic on [`Self::background`].
        error: Error {
            role_doc: {
                /// The error fill.
            },
            ground: [
                /// The error fill.
                ink OnError
            ],
            light: palette::ERROR_FILL,
            dark: palette::ERROR_FILL,
            builder: with_error {
                /// Set the `error` role (drives the derived Destructive button fill).
            },
            toml: "error",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_error)],
            transparency: opacify,
            system_color: 4,
        }
        /// Ink on top of [`Self::error`] (Destructive button label, error badge /
        /// toast / banner text).
        on_error: OnError {
            role_doc: {
                /// Ink that reads on [`Self::Error`].
            },
            ground: [],
            light: palette::ON_ERROR,
            dark: palette::ON_ERROR,
            builder: with_on_error {
                /// Set the `on_error` role (the ink drawn on [`Self::with_error`]).
            },
            toml: "on_error",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
        /// Success severity fill (success toast / badge / banner).
        success: Success {
            role_doc: {
                /// The success fill.
            },
            ground: [
                /// The success fill.
                ink OnSuccess
            ],
            light: palette::SUCCESS_FILL,
            dark: palette::SUCCESS_FILL,
            builder: with_success {
                /// Set the `success` severity fill.
            },
            toml: "success",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_success)],
            transparency: opacify,
            system_color: 4,
        }
        /// Ink on top of [`Self::success`].
        on_success: OnSuccess {
            role_doc: {
                /// Ink that reads on [`Self::Success`].
            },
            ground: [],
            light: palette::NEUTRAL_TEXT_BLACK,
            dark: palette::NEUTRAL_TEXT_BLACK,
            builder: with_on_success {
                /// Set the `on_success` role (the ink drawn on [`Self::with_success`]).
            },
            toml: "on_success",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
        /// Warning severity fill (warning toast / badge / banner).
        warning: Warning {
            role_doc: {
                /// The warning fill.
            },
            ground: [
                /// The warning fill.
                ink OnWarning
            ],
            light: palette::WARNING_FILL,
            dark: palette::WARNING_FILL,
            builder: with_warning {
                /// Set the `warning` severity fill.
            },
            toml: "warning",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_warning)],
            transparency: opacify,
            system_color: 4,
        }
        /// Ink on top of [`Self::warning`].
        on_warning: OnWarning {
            role_doc: {
                /// Ink that reads on [`Self::Warning`].
            },
            ground: [],
            light: palette::NEUTRAL_TEXT_BLACK,
            dark: palette::NEUTRAL_TEXT_BLACK,
            builder: with_on_warning {
                /// Set the `on_warning` role (the ink drawn on [`Self::with_warning`]).
            },
            toml: "on_warning",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
        /// Info severity fill (info toast / badge / banner).
        info: Info {
            role_doc: {
                /// The informational fill.
            },
            ground: [
                /// The informational fill.
                ink OnInfo
            ],
            light: palette::INFO_FILL,
            dark: palette::INFO_FILL,
            builder: with_info {
                /// Set the `info` severity fill.
            },
            toml: "info",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_info)],
            transparency: opacify,
            system_color: 4,
        }
        /// Ink on top of [`Self::info`].
        on_info: OnInfo {
            role_doc: {
                /// Ink that reads on [`Self::Info`].
            },
            ground: [],
            light: palette::NEUTRAL_SURFACE_WHITE,
            dark: palette::NEUTRAL_SURFACE_WHITE,
            builder: with_on_info {
                /// Set the `on_info` role (the ink drawn on [`Self::with_info`]).
            },
            toml: "on_info",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
        /// The SELECTION fill: the selected row / item of a focused
        /// collection and the highlighted menu / popup row. [`Self::on_selection`]
        /// on it renders at 4.5:1 (the pair aims at
        /// [`crate::contrast::selection_pair_nominal_target`] for that); as a
        /// state indicator it clears 3:1 as a
        /// graphic on [`Self::background`] and [`Self::surface`] wherever a colour
        /// can do both — where none can, the pair wins and
        /// [`crate::ThemeSpec::diagnostics`] names the bar given up (the stock dark
        /// surface). Every stock theme DERIVES it from its `primary`, and
        /// [`crate::ThemeSpec`] from a brand `primary` unless it is set — one
        /// rule.
        selection: Selection {
            role_doc: {
                /// The SELECTION fill: the selected row / item of a focused collection,
                /// the highlighted menu and popup row. Clears 3:1 as a
                /// graphic on the background and the surface (stock themes).
            },
            ground: [
                /// The selection fill — a GROUND: a hover wash lands on a
                /// selected row.
                ink OnSelection
            ],
            light: palette::PRIMARY_FILL_LIGHT,
            dark: palette::PRIMARY_FILL_DARK,
            builder: with_selection then selection_set {
                /// Set the `selection` role — the selected row / item and
                /// the highlighted menu row. Unset, it is derived from `primary` when the
                /// brand fill is set (see [`crate::ThemeSpec::resolve`]).
            },
            toml: "selection",
            diff: Some(FieldTag::PaintOnly),
            contrast: [pair(on_selection), derive(crate::accessibility_adapt::derive_selection_graphic)],
            transparency: opacify,
            system_color: 4,
        }
        /// Ink on top of [`Self::selection`].
        on_selection: OnSelection {
            role_doc: {
                /// Ink that reads on [`Self::Selection`].
            },
            ground: [],
            light: palette::NEUTRAL_SURFACE_WHITE,
            dark: palette::NEUTRAL_SURFACE_WHITE,
            builder: with_on_selection then on_selection_set {
                /// Set the `on_selection` role (the ink drawn on [`Self::with_selection`]).
                /// Unset, it follows `on_primary` when the brand fill is set.
            },
            toml: "on_selection",
            diff: Some(FieldTag::PaintOnly),
            contrast: [by_pair()],
            transparency: opacify,
            system_color: 5,
        }
    }

    values {
        /// Default font family for body text.
        font_family: String {
            light: String::from(crate::SYSTEM_UI_FAMILY),
            dark: String::from(crate::SYSTEM_UI_FAMILY),
            builder: with_font_family {
                /// Set the body font family (the cascade root's `font_family`). Flows onto
                /// the resolved [`Theme::font_family`].
            },
            toml: "typography" . "font_family" as text,
            sample: String::from("Sample Sans"),
            diff: Some(classify(StyleField::FontFamily)),
            contrast: [],
            motion: [],
        }
        /// **The family code text is shaped in** (CodeArea's stock
        /// family, read through the painting node's live theme, so a scoped
        /// theme declaring it reaches the editors under it; a widget's own
        /// `.font_family(..)` still wins). Stock [`crate::SYSTEM_MONOSPACE_FAMILY`]:
        /// code stays monospace under any scope.
        code_font_family: String {
            light: String::from(crate::SYSTEM_MONOSPACE_FAMILY),
            dark: String::from(crate::SYSTEM_MONOSPACE_FAMILY),
            builder: with_code_font_family {
                /// Set the code font family (CodeArea's stock family). Flows onto the
                /// resolved [`Theme::code_font_family`].
            },
            toml: "font" . "code" as text,
            sample: String::from("Sample Mono"),
            diff: Some(classify(StyleField::FontFamily)),
            contrast: [],
            motion: [],
        }
        /// The type-size ramp (CARD A1). The SINGLE home of the body / heading
        /// faces — [`Self::font_size_body`] / [`Self::font_size_heading`] are pure
        /// accessors over [`TypeScale::body`] / [`TypeScale::heading`], not a
        /// second field (no dual path). [`crate::ComputedStyle::from_theme`] seeds
        /// the cascade-root font size from [`TypeScale::body`].
        type_scale: TypeScale {
            light: TypeScale::baseline(),
            dark: TypeScale::baseline(),
            builder: with_type_scale {
                /// Set the type-size ramp (CARD A1). Flows onto the resolved
                /// [`Theme::type_scale`] — and therefore the cascade-root body face
                /// [`crate::ComputedStyle::from_theme`] seeds — like any other role.
            },
            toml: "type_scale",
            sample: TypeScale::token_sample(),
            diff: Some(classify(StyleField::FontSize)),
            contrast: [],
            motion: [],
        }
        /// The spacing ramp: the recurring inset/gap steps, named; the stock
        /// control packs derive their spacing from it.
        spacing: SpacingScale {
            light: SpacingScale::baseline(),
            dark: SpacingScale::baseline(),
            builder: with_spacing {
                /// Set the spacing ramp (CARD A1). Flows onto the resolved
                /// [`Theme::spacing`].
            },
            toml: "spacing",
            sample: SpacingScale::token_sample(),
            diff: Some(FieldTag::LayoutAffecting),
            contrast: [],
            motion: [],
        }
        /// The corner-radius ramp (CARD A1). The radii the built-in sub-themes
        /// carry today, named as steps.
        radius: RadiusScale {
            light: RadiusScale::baseline(),
            dark: RadiusScale::baseline(),
            builder: with_radius {
                /// Set the corner-radius ramp (CARD A1). Flows onto the resolved
                /// [`Theme::radius`].
            },
            toml: "radius",
            sample: RadiusScale::token_sample(),
            diff: Some(classify(StyleField::CornerRadius)),
            contrast: [],
            motion: [],
        }
        /// The elevation (drop-shadow) presets (CARD A1) — the dialog / menu
        /// shadows the built-in themes carry today, plus [`Shadow::NONE`].
        elevation: ElevationScale {
            light: ElevationScale::baseline(),
            dark: ElevationScale::baseline(),
            builder: with_elevation {
                /// Set the elevation presets (CARD A1). Flows onto the resolved
                /// [`Theme::elevation`].
            },
            toml: "elevation",
            sample: ElevationScale::token_sample(),
            diff: Some(classify(StyleField::Shadow)),
            contrast: [],
            motion: [],
        }
        /// The focus-ring geometry (width / offset) every stock focus slot paints
        /// ([`crate::defaults::focus_outline`]).
        focus_ring: FocusRing {
            light: FocusRing::baseline(),
            dark: FocusRing::baseline(),
            builder: with_focus_ring {
                /// Set the focus-ring geometry (width / offset). Flows onto the resolved
                /// [`Theme::focus_ring`]; the ring color follows `primary`.
            },
            toml: "focus_ring",
            sample: FocusRing::token_sample(),
            diff: Some(classify(StyleField::Outline)),
            contrast: [floor(crate::accessibility_adapt::floor_focus_ring_width)],
            motion: [],
        }
        /// The state-layer alphas — how strongly a pointer state washes the
        /// surface beneath it.
        wash: WashScale {
            light: WashScale::baseline(),
            dark: WashScale::baseline(),
            builder: with_wash {
                /// Set the state-layer alphas — how strongly a HOVERED / PRESSED surface
                /// washes. Flows onto the resolved [`Theme::wash`]; the
                /// wash's INK is not set here, because it is not a colour of its own: it
                /// is the `on_*` partner of whichever ground the wash is laid on.
            },
            toml: "wash",
            sample: WashScale::token_sample(),
            diff: Some(classify(StyleField::Wash)),
            contrast: [floor(crate::accessibility_adapt::floor_wash)],
            motion: [],
        }
        /// The chart palette — every colour a chart paints data with
        /// (categorical / sequential / diverging / status) plus the texture
        /// fill, light and dark each selected for its own grounds (chart heat,
        /// lane B).
        chart: ChartPalette {
            light: ChartPalette::light(),
            dark: ChartPalette::dark(),
            builder: with_chart {
                /// Set the chart palette (a brand's series colours). Flows onto the
                /// resolved [`Theme::chart`]; charts read it through one door, so
                /// every series, wedge and point follows it.
            },
            toml: "chart",
            sample: ChartPalette::token_sample(),
            diff: Some(classify(StyleField::Color)),
            contrast: [],
            motion: [],
        }
        /// The LINE weights — the alphas of the rule ink (a line
        /// between things, a decorative frame) and the border / handle ink (a
        /// control's silhouette, a part of a control). Increase-contrast raises
        /// each one WCAG bar, derived against the adapted grounds.
        lines: LineScale {
            light: LineScale::baseline(),
            dark: LineScale::baseline(),
            builder: with_lines {
                /// Set the line alphas — how strongly the rule ink
                /// (a line between things) and the border / handle ink (a control's
                /// silhouette, a part of a control) show. Flows onto the resolved
                /// [`Theme::lines`]; the INK is `on_background`, read through
                /// [`crate::defaults::rule`] / [`crate::defaults::border`].
            },
            toml: "lines",
            sample: LineScale::token_sample(),
            diff: Some(FieldTag::PaintOnly),
            contrast: [floor(crate::accessibility_adapt::floor_lines)],
            motion: [],
        }
        /// The motion scale — every transition's duration and the
        /// default easing; read by role through [`crate::defaults::motion`].
        motion: MotionScale {
            light: MotionScale::baseline(),
            dark: MotionScale::baseline(),
            builder: with_motion {
                /// Set the motion scale. Flows onto the resolved
                /// [`Theme::motion`].
            },
            toml: "motion",
            sample: MotionScale::token_sample(),
            diff: Some(FieldTag::LayoutAffecting),
            contrast: [],
            motion: [instant(crate::accessibility_adapt::instant_motion)],
        }
        /// The dwell scale — the waits before something
        /// happens (the submenu hover intent). Not motion: no reduce-motion rule
        /// touches it.
        dwell: DwellScale {
            light: DwellScale::baseline(),
            dark: DwellScale::baseline(),
            builder: with_dwell {
                /// Set the dwell scale. Flows onto the
                /// resolved [`Theme::dwell`]; reduce motion leaves it as set.
            },
            toml: "dwell",
            sample: DwellScale::token_sample(),
            diff: Some(FieldTag::LayoutAffecting),
            contrast: [],
            motion: [],
        }
        /// The density — a row's height for its type, read through
        /// [`crate::defaults::row_pitch`] by every row host.
        density: Density {
            light: Density::regular(),
            dark: Density::regular(),
            builder: with_density {
                /// Set the density: how tall a row is for its type —
                /// [`crate::Density::compact`] / [`crate::Density::regular`] /
                /// [`crate::Density::comfortable`], or a theme's own ratio. Flows onto the
                /// resolved [`Theme::density`]; a `with_theme` scope moves every row host
                /// under it.
            },
            toml: "density",
            sample: Density::token_sample(),
            diff: Some(FieldTag::LayoutAffecting),
            contrast: [],
            motion: [],
        }
        /// The ONE disabled dim: the opacity at which the runtime
        /// composites a disabled SUBTREE — once, at its root (a control's own
        /// `.disabled(..)` or a container's). Every stock pack's `disabled` rung
        /// declares it; read it through [`crate::defaults::disabled_opacity`].
        /// Increase-contrast raises it to a floor. Tweakable per app (this token),
        /// per subtree (a `with_theme` scope) and per widget (its
        /// `.disabled_style(Style::default().with_opacity(..))`).
        disabled_opacity: f32 {
            light: 1.0,
            dark: 1.0,
            builder: with_disabled_opacity {
                /// Set the ONE disabled dim — the opacity a disabled
                /// subtree composites at, once, at its root. Flows onto the resolved
                /// [`Theme::disabled_opacity`]; read through
                /// [`crate::defaults::disabled_opacity`], which clamps it to `[0, 1]`.
            },
            toml: "disabled" . "opacity" as unit,
            sample: 0.25,
            diff: Some(classify(StyleField::Opacity)),
            contrast: [floor(crate::accessibility_adapt::floor_disabled_opacity)],
            motion: [],
        }
        /// How strongly a SECONDARY ink shows on a brand / selection ground:
        /// a chevron, a shortcut hint or an idle label on a `primary`,
        /// status or selection fill is that ground's own ink at this opacity. On
        /// the page and on surfaces the muted ink is the `on_background_muted`
        /// ROLE instead; read both through [`crate::defaults::muted_ink`].
        /// Increase-contrast raises it to a floor.
        muted_opacity: f32 {
            light: crate::stock_literals::STOCK_MUTED_OPACITY,
            dark: crate::stock_literals::STOCK_MUTED_OPACITY,
            builder: with_muted_opacity {
                /// Set how strongly a secondary ink shows on a brand / selection ground.
                /// Flows onto the resolved [`Theme::muted_opacity`]; read
                /// through [`crate::defaults::muted_ink`], which clamps it to `[0, 1]`.
            },
            toml: "muted" . "opacity" as unit,
            sample: 0.25,
            diff: Some(classify(StyleField::Color)),
            contrast: [floor(crate::accessibility_adapt::floor_muted_opacity)],
            motion: [],
        }
        /// The text caret's width in logical px:
        /// every editor's insertion bar — TextField, TextArea, RichTextField,
        /// RichTextArea, CodeArea, RichDocArea and the FindBar's fields — is this
        /// wide, scaled with the window like every logical length. Read through
        /// [`crate::defaults::caret_width`].
        caret_width: f32 {
            light: crate::stock_literals::STOCK_CARET_WIDTH,
            dark: crate::stock_literals::STOCK_CARET_WIDTH,
            builder: with_caret_width {
                /// Set the text caret's width in logical px. Flows
                /// onto the resolved [`Theme::caret_width`]; read through
                /// [`crate::defaults::caret_width`], which keeps it positive.
            },
            toml: "caret" . "width" as positive,
            sample: 2.0,
            diff: Some(FieldTag::PaintOnly),
            contrast: [],
            motion: [],
        }
    }

    mode {
        /// Authoritative light/dark mode bit.
        ///
        /// Set ONCE by whichever constructor or resolver produced this theme —
        /// `Theme::light()` writes `false`, `Theme::dark()` writes `true`,
        /// `Theme::system()` inherits whichever it returned, and
        /// `ThemeSpec::resolve()` copies its own `is_dark` selector here. It is the
        /// single source of truth [`Theme::is_dark`] reads — that accessor NEVER
        /// re-derives the mode from [`Self::background`], so mutating `background`
        /// after construction does NOT change [`Theme::is_dark`] (avoiding the
        /// mis-classification a background compare would make: a custom dark theme
        /// whose background is not the exact built-in `#1E1E1E` pin still reports
        /// dark). There is no public setter — the mode is metadata fixed at
        /// construction/resolution, never a second mutable source.
        is_dark: bool {
            light: false,
            dark: true,
            builder: with_dark {
                /// Set the authoritative light/dark mode (selects the baked neutral
                /// Secondary/Toolbar constants). Does NOT swap the roles — pass a base
                /// `Theme` via [`crate::ThemeSpec::from_roles`] for that.
            },
        }
    }
}
