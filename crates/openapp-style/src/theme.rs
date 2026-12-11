//! [`Theme`] — the typed, `#[non_exhaustive]` TOKEN set (color roles + the
//! type / spacing / radius / elevation ramps + the mode bit). Each widget's
//! stock appearance is a pure function of these tokens, resolved on read by
//! [`crate::defaults`].
//!
//! [`Theme::system`] reads the OS appearance once; [`Theme::system_signal`]
//! follows it. Both are served by the appearance reader and observer the
//! platform layer registers on macOS, Windows and Linux; with no reader
//! registered (a test process, or before the app starts) they
//! answer [`Theme::light`].

use openapp_paint::{Color, Shadow};
use openapp_signals::ReadSignal;

use std::time::Duration;

use crate::palette;

/// The framework's default BODY type face in logical pixels — the size
/// [`ComputedStyle::root_default`](crate::ComputedStyle::root_default) starts
/// the cascade at and the size [`Theme::light`] / [`Theme::dark`] carry as
/// [`Theme::font_size_body`].
///
/// **It is the DENOMINATOR of every widget-intrinsic type ratio** (see the
/// sub-theme rule on [`Theme`]). A widget whose type ramp differs from body
/// text expresses that as an exact integer ratio of the cascaded size —
/// e.g. the menu row's `13/14` — so the ratio reproduces the historic absolute
/// EXACTLY at this face while still tracking a themed or scoped body face.
/// Welding the two constants here is what makes "exactly" a property of the
/// code rather than a coincidence of two literals.
pub const DEFAULT_FONT_SIZE_BODY: f32 = 14.0;

// ─────────────────────────────────────────────────────────────────────────
// Token scales (CARD A1) — WHERE the framework's type / spacing / radius /
// elevation values live, gathered off the scattered literals into named
// ramps on [`Theme`]. **Every step below carries TODAY'S number.** This wave
// RESTRUCTURES; it does not REDESIGN — the modular type scale, the 4px grid,
// the single surface grey are a deliberately LATER design pass. A widget that
// still restates a literal is migrated onto these steps in Wave B, byte for
// byte; naming the value here is the prerequisite, not the migration.
//
// Card `w3-26` — each scale is ONE `theme_scale!` invocation: a sub-key is a
// line (`name: Type = slot_kind(registry_sample)`), and its `MemoEq` row, its
// theme-file key and its registry sample are generated from that line.
// ─────────────────────────────────────────────────────────────────────────

crate::theme_tokens::theme_scale! {
    /// The framework's TYPE-SIZE ramp in logical pixels — the distinct faces the
    /// widgets resolve today, named as steps.
    ///
    /// - [`Self::caption`] `= 11.0` — the FormDialog help / macOS-HIG caption tier
    ///   (`openapp_widgets`' `HELP_TEXT_FONT_SIZE`).
    /// - [`Self::small`] `= 13.0` — the NSMenu row face ([`MENU_ROW_FONT_SIZE`]);
    ///   A5 replaces the menu's `13/14` ratio stand-in with this named step.
    /// - [`Self::body`] `= 14.0` — the cascade-root body face
    ///   ([`DEFAULT_FONT_SIZE_BODY`]); [`Theme::font_size_body`] reads it.
    /// - [`Self::title`] `= 16.0` — the one-step-up emphasis face the command
    ///   palette's search input resolves (`8/7` of the band).
    /// - [`Self::heading`] `= 24.0` — the default heading;
    ///   [`Theme::font_size_heading`] reads it.
    ///
    /// The ramp is MODE-INDEPENDENT — [`Theme::light`] and [`Theme::dark`] carry
    /// the byte-identical [`Self::baseline`] (a themed body face is a per-app role
    /// choice, not a light/dark distinction).
    #[derive(Clone, Debug, PartialEq)]
    pub struct TypeScale {
        /// Caption / secondary-label face (`11.0`).
        caption: f32 = positive(12.0),
        /// Small / menu-row face (`13.0`, [`MENU_ROW_FONT_SIZE`]).
        small: f32 = positive(13.5),
        /// Body face (`14.0`, [`DEFAULT_FONT_SIZE_BODY`]) — the cascade root.
        body: f32 = positive(15.0),
        /// Title / emphasis face (`16.0`).
        title: f32 = positive(17.0),
        /// Heading face (`24.0`).
        heading: f32 = positive(25.0),
    }
}

impl TypeScale {
    /// The framework baseline ramp — TODAY'S faces. Both built-in modes use it.
    pub fn baseline() -> Self {
        Self {
            caption: 11.0,
            small: MENU_ROW_FONT_SIZE,
            body: DEFAULT_FONT_SIZE_BODY,
            title: 16.0,
            heading: 24.0,
        }
    }

    /// This scale with [`Self::caption`] set to `caption`.
    pub fn with_caption(mut self, caption: f32) -> Self {
        self.caption = caption;
        self
    }

    /// This scale with [`Self::small`] set to `small`.
    pub fn with_small(mut self, small: f32) -> Self {
        self.small = small;
        self
    }

    /// This scale with [`Self::body`] set to `body`.
    pub fn with_body(mut self, body: f32) -> Self {
        self.body = body;
        self
    }

    /// This scale with [`Self::title`] set to `title`.
    pub fn with_title(mut self, title: f32) -> Self {
        self.title = title;
        self
    }

    /// This scale with [`Self::heading`] set to `heading`.
    pub fn with_heading(mut self, heading: f32) -> Self {
        self.heading = heading;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// The framework's SPACING ramp in logical pixels — the inset / gap / padding
    /// steps every control's stock look is built from. Mode-independent.
    ///
    /// A control's stock padding and gaps come from its
    /// default pack in [`crate::defaults`], and the pack derives them from this
    /// ramp, so a theme that changes `spacing` changes every stock inset. The ramp
    /// reaches layout through the cascade root ([`crate::ComputedStyle::spacing`]).
    /// An inset that is exactly half or twice a step is spelled ONLY through
    /// [`Self::half`] / [`Self::double`], so it has one spelling and scales with
    /// the ramp.
    #[derive(Clone, Debug, PartialEq)]
    pub struct SpacingScale {
        /// `2.0` — hairline / tightest inset.
        xs: f32 = nonneg(3.0),
        /// `4.0`.
        sm: f32 = nonneg(5.0),
        /// `8.0` — the framework's most common inset (panel / palette padding).
        md: f32 = nonneg(9.0),
        /// `12.0`.
        lg: f32 = nonneg(13.0),
        /// `16.0`.
        xl: f32 = nonneg(17.0),
    }
}

impl SpacingScale {
    /// The framework baseline spacing ramp — TODAY'S recurring values.
    pub fn baseline() -> Self {
        Self {
            xs: 2.0,
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
            xl: 16.0,
        }
    }

    /// Half of one ramp step — the ONE spelling of an inset that is exactly
    /// half a step (the stock `6` is `half(lg)`). A non-finite or negative step
    /// counts as `0`, so the result is always finite and non-negative.
    pub fn half(step: f32) -> f32 {
        finite_step(step) * 0.5
    }

    /// Twice one ramp step — the ONE spelling of an inset that is exactly two
    /// steps (the stock `24` is `double(lg)`). A non-finite or negative step
    /// counts as `0`; the result saturates at `f32::MAX`, so it stays finite.
    pub fn double(step: f32) -> f32 {
        (finite_step(step) * 2.0).min(f32::MAX)
    }

    /// This ramp with every step finite and non-negative: a step that is NaN,
    /// infinite or negative falls back to its [`Self::baseline`] value. The
    /// cascade root seeds from this ([`crate::ComputedStyle::from_theme`]), so
    /// no widget ever lays out with a malformed inset.
    pub fn sanitized(&self) -> Self {
        let base = Self::baseline();
        let pick = |v: f32, fallback: f32| {
            if v.is_finite() && v >= 0.0 {
                v
            } else {
                fallback
            }
        };
        Self {
            xs: pick(self.xs, base.xs),
            sm: pick(self.sm, base.sm),
            md: pick(self.md, base.md),
            lg: pick(self.lg, base.lg),
            xl: pick(self.xl, base.xl),
        }
    }

    /// This scale with [`Self::xs`] set to `xs`.
    pub fn with_xs(mut self, xs: f32) -> Self {
        self.xs = xs;
        self
    }

    /// This scale with [`Self::sm`] set to `sm`.
    pub fn with_sm(mut self, sm: f32) -> Self {
        self.sm = sm;
        self
    }

    /// This scale with [`Self::md`] set to `md`.
    pub fn with_md(mut self, md: f32) -> Self {
        self.md = md;
        self
    }

    /// This scale with [`Self::lg`] set to `lg`.
    pub fn with_lg(mut self, lg: f32) -> Self {
        self.lg = lg;
        self
    }

    /// This scale with [`Self::xl`] set to `xl`.
    pub fn with_xl(mut self, xl: f32) -> Self {
        self.xl = xl;
        self
    }
}

fn finite_step(step: f32) -> f32 {
    if step.is_finite() && step > 0.0 {
        step
    } else {
        0.0
    }
}

/// One named step of the [`SpacingScale`] — a spacing TOKEN a builder can take
/// at build time, when no theme exists yet. It resolves against the covering
/// cascade's ramp at layout, so a themed or `with_theme`-scoped ramp moves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpacingStep {
    /// [`SpacingScale::xs`].
    Xs,
    /// [`SpacingScale::sm`].
    Sm,
    /// [`SpacingScale::md`].
    Md,
    /// [`SpacingScale::lg`].
    Lg,
    /// [`SpacingScale::xl`].
    Xl,
}

impl SpacingStep {
    /// This step's value on `ramp`.
    pub fn of(self, ramp: &SpacingScale) -> f32 {
        match self {
            SpacingStep::Xs => ramp.xs,
            SpacingStep::Sm => ramp.sm,
            SpacingStep::Md => ramp.md,
            SpacingStep::Lg => ramp.lg,
            SpacingStep::Xl => ramp.xl,
        }
    }

    /// Half of this step, as a [`Spacing`] — resolved through
    /// [`SpacingScale::half`], the one spelling of a half-step inset.
    pub fn half(self) -> Spacing {
        Spacing::Half(self)
    }

    /// Twice this step, as a [`Spacing`] — resolved through
    /// [`SpacingScale::double`].
    pub fn double(self) -> Spacing {
        Spacing::Double(self)
    }
}

/// A fixed logical-pixel length or a spacing-ramp token for gaps and insets.
/// Tokens resolve against the consuming node's covering cascade at layout.
///
/// A px gap stays a px gap — it does NOT scale with the ramp. A token gap
/// ([`SpacingStep`], or its [`SpacingStep::half`] / [`SpacingStep::double`])
/// follows the theme's ramp and a `with_theme` scope's. Both resolve to a
/// finite, non-negative length ([`Spacing::resolve`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Spacing {
    /// A fixed length in logical pixels (a non-finite or negative value
    /// resolves to `0`).
    Px(f32),
    /// One ramp step.
    Step(SpacingStep),
    /// Half a ramp step ([`SpacingScale::half`]).
    Half(SpacingStep),
    /// Twice a ramp step ([`SpacingScale::double`]).
    Double(SpacingStep),
}

impl Spacing {
    /// No gap.
    pub const ZERO: Spacing = Spacing::Px(0.0);

    /// The gap in logical pixels against `ramp` — always finite and
    /// non-negative.
    pub fn resolve(self, ramp: &SpacingScale) -> f32 {
        match self {
            Spacing::Px(v) => finite_step(v),
            Spacing::Step(step) => finite_step(step.of(ramp)),
            Spacing::Half(step) => SpacingScale::half(step.of(ramp)),
            Spacing::Double(step) => SpacingScale::double(step.of(ramp)),
        }
    }
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing::ZERO
    }
}

impl From<f32> for Spacing {
    fn from(px: f32) -> Self {
        Spacing::Px(finite_step(px))
    }
}

impl From<SpacingStep> for Spacing {
    fn from(step: SpacingStep) -> Self {
        Spacing::Step(step)
    }
}

crate::theme_tokens::theme_scale! {
    /// The framework's CORNER-RADIUS ramp in logical pixels — the distinct radii the
    /// built-in sub-themes carry today, named. Each step is the radius one existing
    /// surface resolves: [`Self::sm`] the document page, [`Self::md`] the text
    /// field / toolbar button, [`Self::lg`] the button / menu panel, [`Self::xl`]
    /// the dialog / find bar.
    /// Mode-independent.
    #[derive(Clone, Debug, PartialEq)]
    pub struct RadiusScale {
        // The number in each `nonneg(..)` is the registry's off-stock sample
        // (see `theme_scale!`), not the stock value: stock is `baseline()`,
        // and it is the value each field's doc names.
        /// Stock `2.0` — the document page. (NOT the slider track: that is a
        /// CAPSULE, `Rect::capsule_radius` on a strip whose thickness happens to
        /// make it `2.0`.)
        sm: f32 = nonneg(3.0),
        /// Stock `4.0` — text field / toolbar button.
        md: f32 = nonneg(5.0),
        /// Stock `6.0` — button / menu panel.
        lg: f32 = nonneg(7.0),
        /// Stock `8.0` — dialog / find bar / notification banner.
        xl: f32 = nonneg(9.0),
    }
}

/// One named step of the [`RadiusScale`] — a radius TOKEN a builder can take
/// at build time, when no theme exists yet. It resolves against the covering
/// cascade's ramp, so a themed or `with_theme`-scoped ramp moves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RadiusStep {
    /// [`RadiusScale::sm`].
    Sm,
    /// [`RadiusScale::md`].
    Md,
    /// [`RadiusScale::lg`].
    Lg,
    /// [`RadiusScale::xl`].
    Xl,
}

impl RadiusStep {
    /// This step's value on `ramp`.
    pub fn of(self, ramp: &RadiusScale) -> f32 {
        match self {
            RadiusStep::Sm => ramp.sm,
            RadiusStep::Md => ramp.md,
            RadiusStep::Lg => ramp.lg,
            RadiusStep::Xl => ramp.xl,
        }
    }
}

/// A corner radius: a length in logical pixels, or a step of the radius ramp.
///
/// A px radius stays a px radius — it does NOT follow the ramp. A token
/// radius ([`RadiusStep`]) follows the theme's ramp and a `with_theme`
/// scope's. Both resolve to a finite, non-negative length ([`Radius::resolve`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Radius {
    /// A fixed radius in logical pixels (a non-finite or negative value
    /// resolves to `0`).
    Px(f32),
    /// One ramp step.
    Step(RadiusStep),
}

impl Radius {
    /// Square corners.
    pub const ZERO: Radius = Radius::Px(0.0);

    /// The radius in logical pixels against `ramp` — always finite and
    /// non-negative.
    pub fn resolve(self, ramp: &RadiusScale) -> f32 {
        let value = match self {
            Radius::Px(v) => v,
            Radius::Step(step) => step.of(ramp),
        };
        if value.is_finite() && value > 0.0 {
            value
        } else {
            0.0
        }
    }
}

impl From<f32> for Radius {
    fn from(px: f32) -> Self {
        Radius::Px(px)
    }
}

impl From<RadiusStep> for Radius {
    fn from(step: RadiusStep) -> Self {
        Radius::Step(step)
    }
}

impl RadiusScale {
    /// The framework baseline radius ramp, the stock value of each step:
    /// `sm` 2.0, `md` 4.0, `lg` 6.0, `xl` 8.0.
    pub fn baseline() -> Self {
        Self {
            sm: 2.0,
            md: 4.0,
            lg: 6.0,
            xl: 8.0,
        }
    }

    /// This scale with [`Self::sm`] set to `sm`.
    pub fn with_sm(mut self, sm: f32) -> Self {
        self.sm = sm;
        self
    }

    /// This scale with [`Self::md`] set to `md`.
    pub fn with_md(mut self, md: f32) -> Self {
        self.md = md;
        self
    }

    /// This scale with [`Self::lg`] set to `lg`.
    pub fn with_lg(mut self, lg: f32) -> Self {
        self.lg = lg;
        self
    }

    /// This scale with [`Self::xl`] set to `xl`.
    pub fn with_xl(mut self, xl: f32) -> Self {
        self.xl = xl;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// The framework's ELEVATION presets — the drop shadows the built-in themes
    /// carry, named by what is lifted: [`Self::page`] (a document page resting on
    /// its workspace), [`Self::drag`] (an item picked up by a drag),
    /// [`Self::floating`] (a non-modal pane floating over the content),
    /// [`Self::menu`] (the tight `Popup<Menu>` panel) and [`Self::dialog`] (the soft
    /// modal surface). Every stock shadow a widget casts reads one of them, so a theme
    /// that softens, tints or removes its shadows reaches all of them.
    ///
    /// Unlike the type / spacing / radius ramps, elevation MAY tint per mode (a
    /// dark surface can want a heavier shadow); the built-in themes happen to share
    /// [`Self::baseline`] today.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ElevationScale {
        /// A document page resting on its workspace — `RichDocArea`'s default
        /// page ([`palette::PAGE_SHADOW`]).
        page: Shadow = shadow(crate::theme_tokens::TOKEN_SAMPLE_SHADOW),
        /// An item picked up by a drag — `ReorderableColumn`'s lifted row
        /// ([`palette::DRAG_SHADOW`]).
        drag: Shadow = shadow(crate::theme_tokens::TOKEN_SAMPLE_SHADOW),
        /// A non-modal pane floating over the content — the find bar's glass pane
        /// ([`palette::FLOATING_SHADOW`]).
        floating: Shadow = shadow(crate::theme_tokens::TOKEN_SAMPLE_SHADOW),
        /// The `Popup<Menu>` panel shadow ([`palette::MENU_PANEL_SHADOW`]).
        menu: Shadow = shadow(crate::theme_tokens::TOKEN_SAMPLE_SHADOW),
        /// The modal dialog / `FormDialog` panel shadow ([`palette::DIALOG_SHADOW_SOFT`]).
        dialog: Shadow = shadow(crate::theme_tokens::TOKEN_SAMPLE_SHADOW),
    }
}

impl ElevationScale {
    /// The framework baseline elevation presets.
    pub fn baseline() -> Self {
        Self {
            page: palette::PAGE_SHADOW,
            drag: palette::DRAG_SHADOW,
            floating: palette::FLOATING_SHADOW,
            menu: palette::MENU_PANEL_SHADOW,
            dialog: palette::DIALOG_SHADOW_SOFT,
        }
    }

    /// This scale with [`Self::page`] set to `page`.
    pub fn with_page(mut self, page: Shadow) -> Self {
        self.page = page;
        self
    }

    /// This scale with [`Self::drag`] set to `drag`.
    pub fn with_drag(mut self, drag: Shadow) -> Self {
        self.drag = drag;
        self
    }

    /// This scale with [`Self::floating`] set to `floating`.
    pub fn with_floating(mut self, floating: Shadow) -> Self {
        self.floating = floating;
        self
    }

    /// This scale with [`Self::menu`] set to `menu`.
    pub fn with_menu(mut self, menu: Shadow) -> Self {
        self.menu = menu;
        self
    }

    /// This scale with [`Self::dialog`] set to `dialog`.
    pub fn with_dialog(mut self, dialog: Shadow) -> Self {
        self.dialog = dialog;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// The FOCUS RING tokens — the geometry of the keyboard focus indicator every
    /// stock focus slot paints ([`crate::defaults::focus_outline`]). The ring's
    /// COLOR is not a token: it derives from [`Theme::primary`], adjusted to stay
    /// visible against [`Theme::background`] and [`Theme::surface`].
    ///
    /// Hostile values are hardened where the ring is drawn
    /// ([`crate::Outline`]): a non-finite or negative width draws no ring, a
    /// non-finite offset is `0.0`.
    #[derive(Clone, Debug, PartialEq)]
    pub struct FocusRing {
        /// Ring stroke width in logical pixels. Stock `2.0`;
        /// increase-contrast raises it to at least `3.0`.
        width: f32 = nonneg(1.0),
        /// Spacing between the control's edge and the ring, in logical pixels.
        /// Stock `2.0`.
        offset: f32 = finite(1.0),
    }
}

impl FocusRing {
    /// The framework baseline focus ring: 2 px wide, 2 px outside the box.
    pub fn baseline() -> Self {
        Self {
            width: 2.0,
            offset: 2.0,
        }
    }

    /// This scale with [`Self::width`] set to `width`.
    pub fn with_width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// This scale with [`Self::offset`] set to `offset`.
    pub fn with_offset(mut self, offset: f32) -> Self {
        self.offset = offset;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// **Chart heat, lane B — the CHART PALETTE**: every colour a chart paints
    /// data with, as theme roles (owner ruling: palettes are theme roles, light
    /// and dark SELECTED separately and each validated against its own
    /// grounds). Charts read it through one door
    /// (`openapp_widgets::chart`'s `palette::series_color`); nothing paints a
    /// palette constant.
    ///
    /// - **categorical** (8, a FIXED order — the order is the CVD-safety
    ///   mechanism): a series' identity, assigned in key-insertion order and
    ///   never cycled;
    /// - **other**: one neutral grey for every series past the eighth (a
    ///   line / bar / scatter basket) and a pie's fold slice — never a ninth
    ///   hue;
    /// - **sequential** (7 steps, low → high magnitude, one hue): magnitude; the
    ///   low end recedes toward the ground (light → dark on a light theme, the
    ///   anchor flipped on a dark one);
    /// - **diverging**: polarity — two opposite-temperature poles around a grey
    ///   midpoint;
    /// - **status** (Success / Warning / Serious / Error): a fixed, reserved
    ///   scale, always shown with an icon + label ([`ChartStatus`]);
    /// - **texture**: the accessibility channel — one directional line fill
    ///   (45° and its 135° mirror) inked tone-on-tone, a darker step of the
    ///   fill: the lines' width and spacing in logical px and how much darker
    ///   (`texture_shade`, the OKLab lightness fraction removed).
    ///
    /// A brand overrides it per mode through [`crate::ThemeSpec`]'s
    /// `with_chart`; the conformance arm `misc_4::conf_chart_palette_validates`
    /// runs the ported palette validator over every built-in theme.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ChartPalette {
        /// Categorical slot 1 (blue).
        categorical_1: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 2 (orange).
        categorical_2: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 3 (aqua).
        categorical_3: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 4 (yellow).
        categorical_4: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 5 (magenta).
        categorical_5: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 6 (green).
        categorical_6: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 7 (violet).
        categorical_7: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Categorical slot 8 (red).
        categorical_8: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 1 (lowest magnitude).
        sequential_1: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 2 (rising magnitude).
        sequential_2: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 3 (rising magnitude).
        sequential_3: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 4 (rising magnitude).
        sequential_4: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 5 (rising magnitude).
        sequential_5: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 6 (rising magnitude).
        sequential_6: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Sequential step 7 (highest magnitude).
        sequential_7: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// The diverging negative pole (cool).
        diverging_negative: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// The diverging midpoint (a grey that reads as "nothing").
        diverging_midpoint: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// The diverging positive pole (warm).
        diverging_positive: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// "Other": the one neutral grey of every series past the eighth (and
        /// of a pie's fold slice). Never a ninth hue.
        other: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Status: success (good).
        status_success: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Status: warning.
        status_warning: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Status: serious.
        status_serious: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Status: error (critical).
        status_error: Color = colour(crate::theme_tokens::TOKEN_SAMPLE_COLOUR),
        /// Texture: the distance between two lines, logical px. Stock `6.0`.
        texture_spacing: f32 = positive(9.0),
        /// Texture: a line's width, logical px. Stock `1.5`.
        texture_width: f32 = positive(2.5),
        /// Texture: how much darker a line is than its fill (the OKLab
        /// lightness fraction removed). Stock `0.35`.
        texture_shade: f32 = unit(0.5),
    }
}

/// A status on the chart palette's fixed scale ([`ChartPalette::status`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChartStatus {
    /// Good.
    Success,
    /// Needs attention.
    Warning,
    /// Close to failing.
    Serious,
    /// Failing.
    Error,
}

impl ChartPalette {
    /// This palette with [`Self::categorical_1`] set to `categorical_1`.
    pub fn with_categorical_1(mut self, categorical_1: Color) -> Self {
        self.categorical_1 = categorical_1;
        self
    }

    /// This palette with [`Self::categorical_2`] set to `categorical_2`.
    pub fn with_categorical_2(mut self, categorical_2: Color) -> Self {
        self.categorical_2 = categorical_2;
        self
    }

    /// This palette with [`Self::categorical_3`] set to `categorical_3`.
    pub fn with_categorical_3(mut self, categorical_3: Color) -> Self {
        self.categorical_3 = categorical_3;
        self
    }

    /// This palette with [`Self::categorical_4`] set to `categorical_4`.
    pub fn with_categorical_4(mut self, categorical_4: Color) -> Self {
        self.categorical_4 = categorical_4;
        self
    }

    /// This palette with [`Self::categorical_5`] set to `categorical_5`.
    pub fn with_categorical_5(mut self, categorical_5: Color) -> Self {
        self.categorical_5 = categorical_5;
        self
    }

    /// This palette with [`Self::categorical_6`] set to `categorical_6`.
    pub fn with_categorical_6(mut self, categorical_6: Color) -> Self {
        self.categorical_6 = categorical_6;
        self
    }

    /// This palette with [`Self::categorical_7`] set to `categorical_7`.
    pub fn with_categorical_7(mut self, categorical_7: Color) -> Self {
        self.categorical_7 = categorical_7;
        self
    }

    /// This palette with [`Self::categorical_8`] set to `categorical_8`.
    pub fn with_categorical_8(mut self, categorical_8: Color) -> Self {
        self.categorical_8 = categorical_8;
        self
    }

    /// This palette with [`Self::sequential_1`] set to `sequential_1`.
    pub fn with_sequential_1(mut self, sequential_1: Color) -> Self {
        self.sequential_1 = sequential_1;
        self
    }

    /// This palette with [`Self::sequential_2`] set to `sequential_2`.
    pub fn with_sequential_2(mut self, sequential_2: Color) -> Self {
        self.sequential_2 = sequential_2;
        self
    }

    /// This palette with [`Self::sequential_3`] set to `sequential_3`.
    pub fn with_sequential_3(mut self, sequential_3: Color) -> Self {
        self.sequential_3 = sequential_3;
        self
    }

    /// This palette with [`Self::sequential_4`] set to `sequential_4`.
    pub fn with_sequential_4(mut self, sequential_4: Color) -> Self {
        self.sequential_4 = sequential_4;
        self
    }

    /// This palette with [`Self::sequential_5`] set to `sequential_5`.
    pub fn with_sequential_5(mut self, sequential_5: Color) -> Self {
        self.sequential_5 = sequential_5;
        self
    }

    /// This palette with [`Self::sequential_6`] set to `sequential_6`.
    pub fn with_sequential_6(mut self, sequential_6: Color) -> Self {
        self.sequential_6 = sequential_6;
        self
    }

    /// This palette with [`Self::sequential_7`] set to `sequential_7`.
    pub fn with_sequential_7(mut self, sequential_7: Color) -> Self {
        self.sequential_7 = sequential_7;
        self
    }

    /// This palette with [`Self::diverging_negative`] set to `diverging_negative`.
    pub fn with_diverging_negative(mut self, diverging_negative: Color) -> Self {
        self.diverging_negative = diverging_negative;
        self
    }

    /// This palette with [`Self::diverging_midpoint`] set to `diverging_midpoint`.
    pub fn with_diverging_midpoint(mut self, diverging_midpoint: Color) -> Self {
        self.diverging_midpoint = diverging_midpoint;
        self
    }

    /// This palette with [`Self::diverging_positive`] set to `diverging_positive`.
    pub fn with_diverging_positive(mut self, diverging_positive: Color) -> Self {
        self.diverging_positive = diverging_positive;
        self
    }

    /// This palette with [`Self::other`] set to `other`.
    pub fn with_other(mut self, other: Color) -> Self {
        self.other = other;
        self
    }

    /// This palette with [`Self::status_success`] set to `status_success`.
    pub fn with_status_success(mut self, status_success: Color) -> Self {
        self.status_success = status_success;
        self
    }

    /// This palette with [`Self::status_warning`] set to `status_warning`.
    pub fn with_status_warning(mut self, status_warning: Color) -> Self {
        self.status_warning = status_warning;
        self
    }

    /// This palette with [`Self::status_serious`] set to `status_serious`.
    pub fn with_status_serious(mut self, status_serious: Color) -> Self {
        self.status_serious = status_serious;
        self
    }

    /// This palette with [`Self::status_error`] set to `status_error`.
    pub fn with_status_error(mut self, status_error: Color) -> Self {
        self.status_error = status_error;
        self
    }

    /// This palette with [`Self::texture_spacing`] set to `texture_spacing`.
    pub fn with_texture_spacing(mut self, texture_spacing: f32) -> Self {
        self.texture_spacing = texture_spacing;
        self
    }

    /// This palette with [`Self::texture_width`] set to `texture_width`.
    pub fn with_texture_width(mut self, texture_width: f32) -> Self {
        self.texture_width = texture_width;
        self
    }

    /// This palette with [`Self::texture_shade`] set to `texture_shade`.
    pub fn with_texture_shade(mut self, texture_shade: f32) -> Self {
        self.texture_shade = texture_shade;
        self
    }

    fn stock(
        categorical: [Color; 8],
        sequential: [Color; 7],
        diverging: [Color; 3],
        other: Color,
    ) -> Self {
        let [c1, c2, c3, c4, c5, c6, c7, c8] = categorical;
        let [s1, s2, s3, s4, s5, s6, s7] = sequential;
        let [neg, mid, pos] = diverging;
        let [ok, warn, serious, error] = palette::CHART_STATUS;
        Self {
            categorical_1: c1,
            categorical_2: c2,
            categorical_3: c3,
            categorical_4: c4,
            categorical_5: c5,
            categorical_6: c6,
            categorical_7: c7,
            categorical_8: c8,
            sequential_1: s1,
            sequential_2: s2,
            sequential_3: s3,
            sequential_4: s4,
            sequential_5: s5,
            sequential_6: s6,
            sequential_7: s7,
            diverging_negative: neg,
            diverging_midpoint: mid,
            diverging_positive: pos,
            other,
            status_success: ok,
            status_warning: warn,
            status_serious: serious,
            status_error: error,
            texture_spacing: 6.0,
            texture_width: 1.5,
            texture_shade: 0.35,
        }
    }

    /// The light theme's chart palette (selected for the light grounds).
    pub fn light() -> Self {
        Self::stock(
            palette::CHART_CATEGORICAL_LIGHT,
            palette::CHART_SEQUENTIAL,
            palette::CHART_DIVERGING_LIGHT,
            palette::CHART_OTHER_LIGHT,
        )
    }

    /// The dark theme's chart palette: the same hue families stepped for the
    /// dark grounds, the sequential anchor flipped (low magnitude dark).
    pub fn dark() -> Self {
        let mut ramp = palette::CHART_SEQUENTIAL;
        ramp.reverse();
        Self::stock(
            palette::CHART_CATEGORICAL_DARK,
            ramp,
            palette::CHART_DIVERGING_DARK,
            palette::CHART_OTHER_DARK,
        )
    }

    /// The eight categorical slots, in their fixed order.
    pub fn categorical(&self) -> [Color; 8] {
        [
            self.categorical_1,
            self.categorical_2,
            self.categorical_3,
            self.categorical_4,
            self.categorical_5,
            self.categorical_6,
            self.categorical_7,
            self.categorical_8,
        ]
    }

    /// The sequential ramp, low → high magnitude.
    pub fn sequential(&self) -> [Color; 7] {
        [
            self.sequential_1,
            self.sequential_2,
            self.sequential_3,
            self.sequential_4,
            self.sequential_5,
            self.sequential_6,
            self.sequential_7,
        ]
    }

    /// The diverging scale `[negative, midpoint, positive]`.
    pub fn diverging(&self) -> [Color; 3] {
        [
            self.diverging_negative,
            self.diverging_midpoint,
            self.diverging_positive,
        ]
    }

    /// The texture's line ink over `fill`: the same colour, darker by
    /// [`Self::texture_shade`] of its OKLab lightness (tone-on-tone: the hue
    /// held — chroma gives way only where the shade leaves sRGB — so the line
    /// reads as a pattern of the series, not a new colour). Alpha is the
    /// fill's.
    pub fn texture_ink(&self, fill: Color) -> Color {
        fill.scale_oklab_lightness(1.0 - self.texture_shade)
    }

    /// The colour of a status on the fixed scale.
    pub fn status(&self, status: ChartStatus) -> Color {
        match status {
            ChartStatus::Success => self.status_success,
            ChartStatus::Warning => self.status_warning,
            ChartStatus::Serious => self.status_serious,
            ChartStatus::Error => self.status_error,
        }
    }
}

/// **The easing curve of a motion role.** The four monotone
/// curves the animation engine interpolates with (`openapp_widget::Easing`
/// maps from this one, through [`crate::__private::MotionEasingTable`]); a
/// spring is a widget's own physics, not a theme token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MotionEasing {
    /// Constant speed — a fade, a shake.
    Linear,
    /// Slow start.
    EaseIn,
    /// Slow end — the framework's default for a transition.
    EaseOut,
    /// Slow start and end.
    EaseInOut,
}

impl MotionEasing {
    /// This curve's theme-file name (`[motion] easing = "…"`).
    pub(crate) fn toml_name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease-in",
            Self::EaseOut => "ease-out",
            Self::EaseInOut => "ease-in-out",
        }
    }

    /// The curve a theme-file name names, or `None` — the inverse of
    /// [`Self::toml_name`], over every curve.
    #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
    pub(crate) fn from_toml_name(name: &str) -> Option<Self> {
        [Self::Linear, Self::EaseIn, Self::EaseOut, Self::EaseInOut]
            .into_iter()
            .find(|e| e.toml_name() == name)
    }
}

crate::theme_tokens::theme_scale! {
    /// **The density**: how tall a ROW is for its type. Every
    /// stock row host — a list's, a table's, a tree's, a column browser's, a
    /// sheet's rows, a menu's and a popup's rows, the command palette's results,
    /// the bars (MenuBar, SegmentedControl) — lays a row out at
    /// [`crate::defaults::row_pitch`]`(its resolved row type, density)` =
    /// round(row type × [`Self::row`]) logical px. A theme scope with its own
    /// density moves every row under it; text scaling grows the type and with it
    /// the row. The owner's stock arms (2026-10-02): [`Self::compact`] 1.6,
    /// [`Self::regular`] 1.8 (the default), [`Self::comfortable`] 2.0.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Density {
        /// A row's height as a multiple of its resolved type size.
        row: f32 = positive(1.7),
    }
}

impl Density {
    /// `1.6` — denser lists (Small 13 → 21, Body 14 → 22).
    pub fn compact() -> Self {
        Self { row: 1.6 }
    }

    /// `1.8` — the framework default (Small 13 → 23, Body 14 → 25).
    pub fn regular() -> Self {
        Self { row: 1.8 }
    }

    /// `2.0` — roomier lists (Small 13 → 26, Body 14 → 28).
    pub fn comfortable() -> Self {
        Self { row: 2.0 }
    }

    /// This scale with [`Self::row`] set to `row`.
    pub fn with_row(mut self, row: f32) -> Self {
        self.row = row;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// **The motion scale**: every transition's duration, as
    /// named steps, and the default easing. Widgets read a ROLE through
    /// [`crate::defaults::motion`] (`Feedback` → `quick`, `ExpandCollapse` →
    /// `standard`, `SlideIn` → `emphasized`, `CrossFade` / `ErrorShake` → `slow`),
    /// never a step or a literal. A theme scope with its own scale moves every
    /// animation under it; reduce motion collapses it to [`Self::instant`] in ONE
    /// place, [`crate::Theme::adapted_for_accessibility`]. A DWELL — a wait before
    /// something happens (a tooltip's delay, a scrollbar's autohide, a
    /// submenu's hover intent) — is not motion and is not on this scale; the
    /// submenu dwells are [`DwellScale`].
    ///
    /// `instant` is a SCALE, not a step: [`Self::instant`] sets every step to `0`
    /// (reduce motion, an app's "no animation"). A step no role reads would move
    /// no pixel, so there is none.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct MotionScale {
        /// `150 ms` — hover / press / selection feedback.
        quick: Duration = millis(Duration::from_millis(151)),
        /// `200 ms` — expand / collapse.
        standard: Duration = millis(Duration::from_millis(201)),
        /// `250 ms` — a slide in (a toast, a banner).
        emphasized: Duration = millis(Duration::from_millis(251)),
        /// `300 ms` — a cross-fade, an error shake.
        slow: Duration = millis(Duration::from_millis(301)),
        /// The default curve of a transition (`EaseOut`); the fade and the
        /// shake roles are `Linear` by nature.
        easing: MotionEasing = easing(MotionEasing::Linear),
    }
}

impl MotionScale {
    /// The framework baseline — TODAY'S durations, byte for byte (the roles
    /// map onto them: the radio pop 140 → `quick`, the
    /// reorder settle 180 and the sidebar ≈116.55 → `standard`).
    pub fn baseline() -> Self {
        Self {
            quick: Duration::from_millis(150),
            standard: Duration::from_millis(200),
            emphasized: Duration::from_millis(250),
            slow: Duration::from_millis(300),
            easing: MotionEasing::EaseOut,
        }
    }

    /// Every step `0`: reduce motion's scale (and an app's "no animation").
    pub fn instant() -> Self {
        Self {
            quick: Duration::ZERO,
            standard: Duration::ZERO,
            emphasized: Duration::ZERO,
            slow: Duration::ZERO,
            easing: MotionEasing::EaseOut,
        }
    }

    /// This scale with [`Self::quick`] set to `quick`.
    pub fn with_quick(mut self, quick: Duration) -> Self {
        self.quick = quick;
        self
    }

    /// This scale with [`Self::standard`] set to `standard`.
    pub fn with_standard(mut self, standard: Duration) -> Self {
        self.standard = standard;
        self
    }

    /// This scale with [`Self::emphasized`] set to `emphasized`.
    pub fn with_emphasized(mut self, emphasized: Duration) -> Self {
        self.emphasized = emphasized;
        self
    }

    /// This scale with [`Self::slow`] set to `slow`.
    pub fn with_slow(mut self, slow: Duration) -> Self {
        self.slow = slow;
        self
    }

    /// This scale with [`Self::easing`] set to `easing`.
    pub fn with_easing(mut self, easing: MotionEasing) -> Self {
        self.easing = easing;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// **The dwell scale**: the WAITS before something
    /// happens, as named theme tokens. A dwell is not motion: nothing moves
    /// during it, so reduce motion leaves this scale exactly as it is (a reach
    /// toward a submenu needs its grace whatever the user's motion setting).
    /// A theme scope with its own scale moves every dwell under it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct DwellScale {
        /// `300 ms` — how long an open submenu stays after the highlight moves to
        /// a plain sibling, so a diagonal reach toward it is not snatched away
        /// (the safe-triangle grace).
        submenu_grace: Duration = millis(Duration::from_millis(301)),
    }
}

impl DwellScale {
    /// The framework baseline — the retired `MENU_SUBMENU_CLOSE_GRACE`, byte
    /// for byte.
    pub fn baseline() -> Self {
        Self {
            submenu_grace: Duration::from_millis(300),
        }
    }

    /// This scale with [`Self::submenu_grace`] set to `submenu_grace`.
    pub fn with_submenu_grace(mut self, submenu_grace: Duration) -> Self {
        self.submenu_grace = submenu_grace;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// The STATE-LAYER alphas — how strongly a pointer state washes the surface
    /// beneath it.
    ///
    /// A pointer state is not a replacement look; it is ink at low alpha laid over
    /// whatever the widget already resolved, so that a selected fill, a latched
    /// toggle and a caller's own `.selected_style(..)` all keep answering the
    /// pointer. These two numbers are the only thing that varies between the two
    /// states: the INK comes from the ground's own role pair
    /// ([`crate::GroundRole::ink`]), so light and dark, and a branded button,
    /// all work with no mode logic.
    ///
    /// A token, not a constant, because it is the tuning knob for the whole
    /// framework's pointer feedback — the owner adjusts the feel here, once.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct WashScale {
        /// Alpha of the wash a HOVERED surface takes. Stock `24` (~9 %).
        hover: u8 = alpha(10),
        /// Alpha of the wash a PRESSED surface takes — a touch heavier, so a press
        /// reads as "pushed in" against the hover. Stock `40` (~16 %).
        pressed: u8 = alpha(20),
    }
}

impl WashScale {
    /// The framework baseline state layers — the two alphas the stock packs
    /// have used since they were literals (`HOVER_WASH_ALPHA` /
    /// `PRESSED_WASH_ALPHA`), now a token.
    pub fn baseline() -> Self {
        Self {
            hover: 24,
            pressed: 40,
        }
    }

    /// This scale with [`Self::hover`] set to `hover`.
    pub fn with_hover(mut self, hover: u8) -> Self {
        self.hover = hover;
        self
    }

    /// This scale with [`Self::pressed`] set to `pressed`.
    pub fn with_pressed(mut self, pressed: u8) -> Self {
        self.pressed = pressed;
        self
    }
}

crate::theme_tokens::theme_scale! {
    /// The LINE alphas — how strongly the two derived line inks
    /// show: [`crate::defaults::rule`] (a line between things, a decorative
    /// frame) and [`crate::defaults::border`] / [`crate::defaults::handle`] (a
    /// control's only silhouette, a part of a control). Both inks are
    /// `on_background` at these alphas, so they follow the text role, a scope
    /// and dark mode; increase-contrast raises each one WCAG bar
    /// (`crate::accessibility_adapt::floor_lines`).
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct LineScale {
        /// Alpha of the rule ink. Stock `0x40` ([`LineScale::baseline`]).
        rule: u8 = alpha(30),
        /// Alpha of the border (and handle) ink. Stock `0x73`
        /// ([`LineScale::baseline`]) — the WCAG 1.4.11 floor.
        border: u8 = alpha(50),
    }
}

impl LineScale {
    /// The framework baseline — the two alphas the line inks have used since
    /// they were constants.
    pub fn baseline() -> Self {
        Self {
            rule: crate::defaults::RULE_ALPHA,
            border: crate::defaults::BORDER_ALPHA,
        }
    }

    /// This scale with [`Self::rule`] set to `rule`.
    pub fn with_rule(mut self, rule: u8) -> Self {
        self.rule = rule;
        self
    }

    /// This scale with [`Self::border`] set to `border`.
    pub fn with_border(mut self, border: u8) -> Self {
        self.border = border;
        self
    }
}

// Every `Theme` token is ONE line of the `theme_tokens!` table
// (`theme_tokens.rs`), which generates the struct, its stock values, its
// builders, its `MemoEq` row, its diff, the colour roles and the role
// adaptation. Add a token THERE.
pub use crate::theme_tokens::Theme;

impl Theme {
    /// **THE selection derivation** — ONE rule for every
    /// theme, stock and brand ([`crate::ThemeSpec`] calls it for a brand
    /// `primary`, every stock constructor for its own): the smallest step of
    /// `primary` toward `on_background` that clears 3:1 on `background` AND
    /// `surface` while `ink` keeps
    /// [`crate::contrast::selection_pair_nominal_target`] on it. Where no
    /// colour clears both, the pair wins and [`crate::ThemeSpec::diagnostics`]
    /// names the graphic bar given up.
    pub(crate) fn derived_selection(&self, ink: Color) -> Color {
        crate::contrast::derive_selection_fill(
            self.primary,
            ink,
            self.on_background,
            self.background,
            self.surface,
            crate::contrast::selection_pair_nominal_target(ink),
        )
    }

    /// **THE disabled dim** of this theme — the smallest layer
    /// opacity at which its body ink (`on_background`) composited over its
    /// `surface` keeps [`crate::stock_literals::DISABLED_TARGET_CONTRAST`]: one
    /// solver ([`crate::contrast::min_opacity_clearing`]) for every theme.
    pub fn derived_disabled_opacity(&self) -> f32 {
        crate::contrast::min_opacity_clearing(
            self.on_background,
            self.surface,
            crate::stock_literals::DISABLED_TARGET_CONTRAST,
        )
        .unwrap_or(1.0)
    }

    /// `self` with its disabled dim DERIVED — how every stock theme gets it.
    fn with_derived_disabled_opacity(mut self) -> Self {
        self.disabled_opacity = self.derived_disabled_opacity();
        self
    }

    /// **THE quiet (inactive) selection fill** — the selected
    /// row of a collection WITHOUT keyboard focus: the page ink
    /// (`on_background`) at [`crate::stock_literals::SELECTION_INACTIVE_ALPHA`],
    /// TRANSLUCENT, so it reads as a quiet tint over whatever ground the
    /// collection sits on. One rule for every theme, stock and brand.
    pub fn derived_selection_inactive(&self) -> crate::ThemeColor {
        crate::ThemeColor::RoleAlpha(
            crate::ColorRole::OnBackground,
            crate::stock_literals::SELECTION_INACTIVE_ALPHA,
        )
    }

    /// **THE quiet resting fill** —
    /// the neutral fill (`secondary`) stepped toward the page ink until it
    /// clears [`crate::contrast::QUIET_FILL_TARGET`] against BOTH grounds a
    /// resting chip sits on (`background`, `surface`). A theme whose
    /// `secondary` already clears keeps it byte for byte (stock dark,
    /// graphite); stock light lifts `#EFEFF0` (1.06:1 on the page) to
    /// `#E3E3E4`. Consumer: the Breadcrumb segment chip.
    pub fn derived_quiet_fill(&self) -> Color {
        crate::contrast::seek_contrast(
            self.secondary,
            self.on_background,
            &[self.background, self.surface],
            crate::contrast::QUIET_FILL_TARGET,
        )
    }

    /// `self` with its selection DERIVED from its `primary` under its own
    /// `on_selection` — how every stock theme gets its selection (there is no
    /// stock selection literal to drift from the rule).
    fn with_derived_selection(mut self) -> Self {
        self.selection = self.derived_selection(self.on_selection);
        self
    }

    /// Light-mode default — macOS-flavored palette.
    ///
    /// Background `#F5F5F7` (NSWindowBackgroundColor light), surface
    /// `#FFFFFF`, primary `#0069DB` (AA system blue under white ink), text
    /// `#000000`, error `#C80014` (white ink). Heading 24pt; body 14pt; system UI
    /// font family.
    pub fn light() -> Self {
        // TOKENS ONLY (CARD B1) — the light token set (the `light` column of the
        // `theme_tokens!` table, card w3-26). Every widget's default appearance
        // is a pure function of these tokens, resolved on read by
        // `crate::defaults`.
        Self::stock_light()
            .with_derived_selection()
            .with_derived_disabled_opacity()
    }

    /// Dark-mode default — macOS-flavored palette.
    ///
    /// Background `#1E1E1E` (NSWindowBackgroundColor dark), surface
    /// `#2C2C2E`, primary `#0070E8` (AA system blue under white ink), text
    /// `#FFFFFF`, error `#EB0014` (white ink — the ONE stock red; thin graphics
    /// and the badge glyph use its derivations, see [`palette::ERROR_FILL`]).
    ///
    /// # Dark apps MUST install this theme
    ///
    /// Widgets read their ink from the CASCADED theme — there is no
    /// luminance-guessing at paint time. An app that paints dark
    /// panels but leaves the default [`Theme::light`] installed gets
    /// light-mode chrome on dark surfaces: near-black text, sliders, and
    /// tree/column labels that vanish against the panels. Install the dark
    /// family at app construction:
    ///
    /// ```ignore
    /// let app = WidgetApp::new(root).theme(Signal::new(Theme::dark()));
    /// ```
    ///
    /// To BRAND the dark family, mutate the token roles before installing it —
    /// the `primary`/`on_primary` roles feed every accented paint (Dial
    /// indicator, accented controls, the derived Primary button fill, the
    /// derived selection):
    ///
    /// ```ignore
    /// let mut theme = Theme::dark();
    /// theme.primary = BRAND;                       // the accent fill
    /// theme.on_primary = ON_BRAND;                 // ink drawn on it
    /// let app = WidgetApp::new(root).theme(Signal::new(theme));
    /// ```
    pub fn dark() -> Self {
        // TOKENS ONLY (CARD B1) — the dark token set (the table's `dark`
        // column). See `light()`.
        Self::stock_dark()
            .with_derived_selection()
            .with_derived_disabled_opacity()
    }

    /// The framework's self-contained dark **instrument chrome** theme — the
    /// palette every `openapp_platform::WindowKind::FrameworkChrome` window
    /// (canonically the DevTools inspector) resolves to.
    ///
    /// # Why a dedicated chrome theme, not `Theme::dark()` / the system theme
    ///
    /// Framework chrome (DevTools) is a SELF-CONTAINED dark tool surface — the
    /// Chrome / Figma-devtools model — that must read as one cohesive
    /// "instrument" regardless of whether the inspected app (or the host OS) is
    /// in light or dark mode. Routing chrome windows to `Theme::system_signal()`
    /// made the cascade root follow the OS appearance, so on a LIGHT host the
    /// shared widgets inside the chrome (e.g. `TabPanel`, which derives its bar
    /// from `ctx.app_theme().surface`) rendered LIGHT and clashed with the chrome's
    /// own fixed-dark panes. This theme fixes the chrome's cascade root to a
    /// single dark "Graphite" palette so EVERY descendant — including the shared
    /// widgets — inherits coherent dark chrome.
    ///
    /// # Palette (kept in lockstep with the DevTools `devtools_palette` tokens)
    ///
    /// The ground roles are the DevTools Graphite tokens (the
    /// `openapp-devtools::inner::devtools_palette` module is the human-readable
    /// home of the full token set; this theme mirrors the THREE that shared
    /// widgets paint as ground and body ink):
    ///
    /// - `background` = `#07080B` (the window GROUND — `dp::BG`).
    /// - `surface`    = `#1A1E26` (the pane / bar surface — `dp::SURFACE`); this
    ///   is the value `TabPanel` blends its bar from.
    /// - `on_background` = `#F3F4F6` (primary chrome text — `dp::TEXT_PRIMARY`).
    ///
    /// The FILL roles are the stock ones, not the Graphite text tokens: a fill
    /// must clear 4.5:1 under its `on_*` ink (the contrast contract every stock
    /// theme meets), while `dp::DANGER` / `dp::ACCENT` are a text red and an
    /// affordance blue on dark chrome — a different job.
    ///
    /// - `error`   = `#EB0014` ([`palette::ERROR_FILL`], white ink; the flame
    ///   graph's budget line reads `defaults::error_graphic`, ≥ 3:1 on
    ///   `dp::BG` and `dp::SURFACE`).
    /// - `primary` = `#0070E8` ([`palette::PRIMARY_FILL_DARK`], white ink).
    ///
    /// The ground lockstep and the fill-role contrast are pinned by the
    /// `crates/openapp-devtools` `devtools_palette` tests.
    ///
    /// Built ON TOP OF [`Self::dark`] (so the token ramps + the dark mode bit
    /// are inherited, and every widget's token-driven default — resolved on read
    /// by [`crate::defaults`] — reads as coherent dark chrome) with the role
    /// colors overridden to the Graphite tokens. The derived Primary button
    /// fill / the cascaded accent follow the overridden `primary` role.
    ///
    /// DevTools' own chrome theme, not app theme API: hidden from the
    /// documented surface (the umbrella's API baseline does not carry it).
    #[doc(hidden)]
    pub fn devtools_graphite() -> Self {
        // Graphite tokens — mirror `openapp-devtools::inner::devtools_palette`.
        const GRAPHITE_BG: Color = Color::from_rgba_u32(0x07080BFF);
        const GRAPHITE_SURFACE: Color = Color::from_rgba_u32(0x1A1E26FF);
        const GRAPHITE_TEXT_PRIMARY: Color = Color::from_rgba_u32(0xF3F4F6FF);
        Self {
            background: GRAPHITE_BG,
            surface: GRAPHITE_SURFACE,
            on_background: GRAPHITE_TEXT_PRIMARY,
            // Inherit the rest (the fill roles + their inks, fonts, token
            // ramps, mode bit) from the dark theme so the chrome is internally
            // coherent.
            ..Self::dark()
        }
        // Its grounds differ from the dark theme's, so it derives its own.
        .with_derived_selection()
        .with_derived_disabled_opacity()
    }

    /// Read the current OS appearance preference and return the matching
    /// theme.
    ///
    /// The platform layer registers an appearance reader when the app starts:
    ///
    /// - **macOS** reads `NSApp.effectiveAppearance` on the main thread.
    /// - **Windows** reads the "apps use light theme" personalization
    ///   setting.
    /// - **Linux** reads the desktop portal's color-scheme preference (with a
    ///   GTK theme-name fallback) and supplies the whole palette, so a desktop
    ///   that asks for increased contrast gets high-contrast roles.
    ///
    /// The answer is [`Theme::dark`] when the host is in dark mode and
    /// [`Theme::light`] otherwise (or the reader's palette, where the host
    /// supplies one). Until a reader is registered — in a test process, or
    /// before the app has started — this returns [`Theme::light`].
    pub fn system() -> Self {
        // Test support: a theme forced by `force_system_theme_for_test` is
        // returned VERBATIM (branded roles included, not just its mode bit).
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(forced) = crate::platform_bridge::forced_system_theme() {
            return forced;
        }
        if let Some(palette) = crate::platform_bridge::system_palette() {
            return palette;
        }
        {
            if crate::platform_bridge::system_appearance_is_dark() {
                return Self::dark();
            }
        }
        // An absent native reader hook answers false; the bridge owns host availability.
        Self::light()
    }

    /// Share the read-only OS appearance source. Repeated calls and new
    /// windows reuse one signal and one native observation; each window keeps
    /// its independent theme intent and subscription. Returns a
    /// [`ReadSignal<Theme>`] that updates whenever the OS appearance
    /// changes.
    ///
    /// `WidgetApp::new(build).appearance(Appearance::Auto)` installs this
    /// signal as the app theme, and every window subscribes to it.
    ///
    /// # Platform behavior
    ///
    /// The signal starts at [`Theme::system`] and is updated by the appearance
    /// observer the platform layer installs on macOS, Windows and Linux. A
    /// signal created before the app starts is
    /// queued and picks up the observer once it is installed. Without an
    /// observer (a test process) it stays at [`Theme::system`].
    ///
    /// # Example
    ///
    /// ```ignore
    /// // The canonical "auto-follow" idiom:
    /// run_app(WindowConfig::default(), WidgetApp::new(build).appearance(Appearance::Auto))?;
    ///
    /// // The explicit form (same shape under the hood):
    /// run_app(WindowConfig::default(), WidgetApp::new(build).theme(Theme::system_signal()))?;
    /// ```
    ///
    /// # Read-only
    ///
    /// The appearance bridge is the ONE writer: it holds the writable handle
    /// and sets it on every observed appearance change. The caller gets a
    /// read-only view of the same cell.
    pub fn system_signal() -> ReadSignal<Theme> {
        crate::platform_bridge::system_theme_source()
    }

    /// The AUTHORITATIVE light/dark mode of this theme.
    ///
    /// Returns the explicit [`Self::is_dark`] mode bit set ONCE at
    /// construction/resolution by whichever producer built this theme
    /// (`Theme::light` → `false`, `Theme::dark` → `true`, `Theme::system`
    /// inherits, `ThemeSpec::resolve` copies its `is_dark` selector). It is a
    /// **pure function of WHICH constructor produced the theme**, NOT of the
    /// theme's [`Self::background`] color — mutating `background` after
    /// construction does NOT change this answer.
    ///
    /// It is not a background compare: matching against the built-in dark
    /// `#1E1E1E` would mis-classify a custom dark theme rebranded to e.g.
    /// `#202022` as light, and a light theme with a dark-ish background as
    /// dark. For the built-in light/dark themes the two AGREE (the dark theme
    /// carries the dark background).
    ///
    /// Used by the seam tests + `crate::platform_bridge` to discriminate the
    /// received palette without a [`openapp_paint::Paint`] value compare:
    /// `Paint` is deliberately kept non-`PartialEq` (the C1 cut point — a
    /// permanent design cut, not a deferral), while [`Style`](crate::Style) carries a
    /// hand-written `PartialEq` impl and the [`Theme`] value tree derives
    /// `PartialEq` on top of it (C2). The
    /// light/dark backgrounds remain distinct (the `dark_palette_differs_from_light`
    /// unit test pins that invariant), but this accessor no longer DEPENDS on it.
    pub fn is_dark(&self) -> bool {
        self.is_dark
    }

    /// The default BODY face in logical pixels — a pure accessor over
    /// [`TypeScale::body`] (CARD A1). The type scale is the SINGLE home of the
    /// value; this is READ sugar, not a second field, so it can never diverge
    /// from the token (no dual path). The size
    /// [`crate::ComputedStyle::from_theme`] seeds the cascade root from.
    pub fn font_size_body(&self) -> f32 {
        self.type_scale.body
    }

    /// The default HEADING face in logical pixels — a pure accessor over
    /// [`TypeScale::heading`] (CARD A1). See [`Self::font_size_body`].
    pub fn font_size_heading(&self) -> f32 {
        self.type_scale.heading
    }
}

/// The `CodeArea`'s RESOLVED palette (the editor paints its own surfaces:
/// gutter, selection, find band, caret, scrollbars). Plain colors, not `Style`
/// overlays.
///
/// **A RETURN type, not `Theme` storage, and every field a role.**
/// Produced on read by [`crate::defaults::code_area`] from
/// the painting node's theme: `surface` ground, `on_background` ink and caret,
/// `background` / `on_background_muted` gutter, the shared scroll and find
/// helpers. No app sets one, and it carries no syntax colours — those are per
/// span, from the app's `CodeArea::highlighter`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CodeAreaTheme {
    /// Editor background.
    pub background: Color,
    /// Glyph foreground.
    pub foreground: Color,
    /// Selection band (semi-transparent; paints under glyphs).
    pub selection: Color,
    /// FindBar current-match band.
    pub find_highlight: Color,
    /// Line-number gutter band.
    pub gutter_background: Color,
    /// Line-number digits.
    pub gutter_foreground: Color,
    /// Caret bar.
    pub caret: Color,
}

/// The `RichDocArea`'s RESOLVED palette (the document-tier text surface), the
/// [`CodeAreaTheme`] mirror one tier up.
///
/// **A RETURN type, not `Theme` storage, and every field a role.**
/// Produced on read by [`crate::defaults::rich_doc_area`]
/// from the painting node's theme.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RichDocAreaTheme {
    /// Document surface.
    pub background: Color,
    /// Base glyph foreground (per-run `RichStyle` colors override it
    /// run-wise; list markers inherit it).
    pub foreground: Color,
    /// Selection band (paints under glyphs).
    pub selection: Color,
    /// Caret bar.
    pub caret: Color,
    /// Selected-block outline + resize handle.
    pub block_outline: Color,
    /// Horizontal-rule line.
    pub rule: Color,
    /// Table grid line — the `rule` role; the `RichDocArea::table_rule_style`
    /// part's `color` overrides it.
    pub table_rule: Color,
    /// Placeholder row for an embed with no renderer installed.
    pub embed_placeholder: Color,
    /// CURRENT find-match band (⌘F), painted under the glyphs —
    /// [`CodeAreaTheme::find_highlight`]'s document-tier mirror.
    pub find_highlight: Color,
}

/// The menu-row type size in logical pixels **at the default body face** — the
/// NSMenu ramp, deliberately one step under [`DEFAULT_FONT_SIZE_BODY`].
///
/// **This is the NUMERATOR of the menu row's type ratio, not an absolute the
/// widget reads.** The widget layer resolves every menu text run as
/// `cascaded_font_size × MENU_ROW_FONT_SIZE / `[`DEFAULT_FONT_SIZE_BODY`]
/// (`openapp_widgets`' `menu_chrome::menu_item_font_size`), so:
///
/// - at the default cascade the ratio is `14 × 13 / 14`, which is exactly
///   `13.0` in `f32` — the value `menu_widget.rs` used to restate as a bare
///   literal at NINE paint sites;
/// - a themed body face, a `with_theme` scope, or an ancestor that scaled the
///   subtree moves the row PROPORTIONALLY, which an absolute could not do.
///
/// GAPS G83 carried this onto `MenuTheme::item.font_size` as an absolute slot
/// that outranked the cascade. That slot is retired — see THE SUB-THEME RULE
/// on [`Theme`] for why an INHERITED property does not belong in a sub-theme.
pub const MENU_ROW_FONT_SIZE: f32 = 13.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_construct() {
        let _ = Theme::light();
        let _ = Theme::dark();
    }

    #[test]
    fn system_returns_light_palette_under_fallback() {
        // **P4-theme-fix3 Sub-A0 (2026-05-25).** Updated semantics:
        // `Theme::system()` now consults the cross-crate
        // `SystemAppearanceReader` hook (registered by
        // `openapp-platform`'s `register_appearance_observer_hook`).
        // In unit-test context this hook is NEVER registered (no
        // `run_app` boot, no __test-support helper installed), so the
        // hook stays `None` and `Theme::system()` falls back to
        // `Theme::light()` per the documented NSApp-not-yet-
        // initialized fallback. The byte-identical light palette is
        // therefore observable here; the post-Sub-A0 change is
        // invisible in this test environment by design.
        //
        // The forced-reader path (`force_system_theme_for_test`) and
        // the orthogonality with the signal-side observer hook are
        // pinned in
        // `tests/ap15_diagnostic_theme_system_returns_dark_when_nsappearance_is_dark.rs`.
        let t = Theme::system();
        assert_eq!(t.primary, Theme::light().primary);
        assert_eq!(t.background, Color::rgb(0xF5, 0xF5, 0xF7));
    }

    #[test]
    fn dark_palette_differs_from_light() {
        let l = Theme::light();
        let d = Theme::dark();
        assert_ne!(l.background, d.background);
        assert_ne!(l.surface, d.surface);
        assert_ne!(l.on_background, d.on_background);
    }

    #[test]
    fn system_signal_returns_a_signal() {
        // P3.1 acceptance criterion #1: the body no longer panics. The
        // initial signal value is `Theme::system()` — Light on every
        // target in v0.1; the dark-mode dispatcher fires through the
        // macOS NSAppearance observer on the signal-side path (see
        // `crate::platform_bridge`).
        let signal = Theme::system_signal();
        // Discriminate via the explicit `is_dark` mode bit rather than a
        // palette value compare: `is_dark` is a fact of WHICH constructor
        // built the theme, not a background guess (see `Theme::is_dark`).
        let theme = signal.peek();
        assert!(!theme.is_dark(), "Theme::system_signal starts at light");
    }

    #[test]
    fn is_dark_discriminates_palettes() {
        // Pin the invariant the seam tests depend on:
        // `Theme::dark().is_dark() == true`, `Theme::light().is_dark() == false`.
        assert!(Theme::dark().is_dark(), "dark palette reports is_dark=true");
        assert!(
            !Theme::light().is_dark(),
            "light palette reports is_dark=false"
        );
    }
}
