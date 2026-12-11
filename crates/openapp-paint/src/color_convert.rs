//! HSV<->RGB conversion for the packed-sRGB [`Color`] value type (the
//! pure-math half of the color picker), plus
//! the HSL shade-derivation surface (`lighten`/`darken`).
//!
//! The `ColorPicker` widget (`openapp-widgets`) decomposes
//! `color.get()` into HSV every `paint()` to position its SV-field, hue-strip and
//! alpha thumbs, and recomposes a [`Color`] via [`Color::from_hsv`] on every drag
//! step. So these conversions are the load-bearing primitive beneath the picker.
//!
//! A SEPARATE rgb↔HSL path (HSL lightness `L = (max + min) / 2`,
//! genuinely distinct from HSV value `V = max`): [`Color::lightness`],
//! `Color::from_hsl`, and the [`Color::lighten`]/[`Color::darken`] shade-nudge
//! methods theme authors use for hover/pressed/disabled derivation.
//!
//! All math is pure, total, allocation-free `f32` arithmetic on the packed
//! newtype — there is no widget, runtime, Signal, Painter, or a11y in scope here.
//! [`Color::from_hsv`] is `const`: the sextant algorithm is branchy `f32`
//! arithmetic with no heap and no non-const intrinsics. The HSL path uses
//! `f32::clamp`/`f32::abs` (not const) so it is non-`const`.

use crate::Color;

/// Quantize a normalized `[0, 1]` channel intensity to a packed `u8`, rounding to
/// nearest (the `+ 0.5` then truncate idiom — `f32::round` is not `const`).
const fn channel_u8(x: f32) -> u8 {
    // Clamp into the representable range before quantizing so a slightly
    // out-of-range float (e.g. from a `v` argument above 1.0) saturates instead
    // of wrapping when cast to `u8`.
    let clamped = if x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    };
    (clamped * 255.0 + 0.5) as u8
}

impl Color {
    /// Construct a packed-sRGB [`Color`] from HSV components.
    ///
    /// `h` is the hue in **degrees** (canonically `[0, 360)`, but any finite value
    /// is wrapped into that range); `s` (saturation), `v` (value/brightness) and
    /// `a` (alpha) are normalized `[0, 1]` (values outside the range saturate).
    /// Mapped to packed sRGB via the standard six-sextant algorithm.
    ///
    /// Pinned spot values: `from_hsv(0, 1, 1, 1) == #FF0000`,
    /// `from_hsv(120, 1, 1, 1) == #00FF00`, `from_hsv(240, 1, 1, 1) == #0000FF`;
    /// at `s == 0` every channel is the grey ramp `(v * 255).round()`.
    pub const fn from_hsv(h: f32, s: f32, v: f32, a: f32) -> Color {
        // Clamp saturation/value/alpha into [0, 1].
        let s = if s < 0.0 {
            0.0
        } else if s > 1.0 {
            1.0
        } else {
            s
        };
        let v = if v < 0.0 {
            0.0
        } else if v > 1.0 {
            1.0
        } else {
            v
        };

        // Wrap hue into [0, 360). `%` on f32 is const-stable and returns a value
        // with the sign of the dividend, so add 360 once and wrap again to map a
        // negative hue back into range.
        let mut h = h % 360.0;
        if h < 0.0 {
            h += 360.0;
        }

        // Sextant decomposition: `c` is chroma, `x` the second-largest component,
        // `m` the per-channel offset that lifts the triple to the requested value.
        let c = v * s;
        let h6 = h / 60.0;
        // Fractional position within the current sextant: `h6 - 2*floor(h6/2)`
        // expressed without `f32::floor` (not const) — `h6 % 2.0` is const-stable.
        let h_mod2 = h6 % 2.0;
        let x = c
            * (1.0
                - if h_mod2 - 1.0 < 0.0 {
                    -(h_mod2 - 1.0)
                } else {
                    h_mod2 - 1.0
                });
        let m = v - c;

        // Select the (r', g', b') primaries by sextant index 0..=5.
        let (r1, g1, b1) = if h6 < 1.0 {
            (c, x, 0.0)
        } else if h6 < 2.0 {
            (x, c, 0.0)
        } else if h6 < 3.0 {
            (0.0, c, x)
        } else if h6 < 4.0 {
            (0.0, x, c)
        } else if h6 < 5.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };

        let r = channel_u8(r1 + m);
        let g = channel_u8(g1 + m);
        let b = channel_u8(b1 + m);
        let alpha = channel_u8(a);
        Color::rgba(r, g, b, alpha)
    }

    /// The hue of this color in **degrees** `[0, 360)` (the inverse RGB->HSV hue
    /// the `ColorPicker` reads each paint to position the hue thumb).
    ///
    /// For an achromatic color (`max == min`, i.e. a grey) the hue is undefined;
    /// this returns `0.0`.
    pub fn hue(self) -> f32 {
        let r = self.r() as f32 / 255.0;
        let g = self.g() as f32 / 255.0;
        let b = self.b() as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        if delta <= 0.0 {
            return 0.0;
        }
        let h = if max == r {
            60.0 * (((g - b) / delta) % 6.0)
        } else if max == g {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        if h < 0.0 {
            h + 360.0
        } else {
            h
        }
    }

    /// The saturation of this color, normalized `[0, 1]` (positions the SV-field
    /// thumb horizontally).
    pub fn saturation(self) -> f32 {
        let r = self.r() as f32 / 255.0;
        let g = self.g() as f32 / 255.0;
        let b = self.b() as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max <= 0.0 {
            0.0
        } else {
            (max - min) / max
        }
    }

    /// The value (brightness) of this color, normalized `[0, 1]` (positions the
    /// SV-field thumb vertically).
    pub fn value(self) -> f32 {
        let r = self.r() as f32 / 255.0;
        let g = self.g() as f32 / 255.0;
        let b = self.b() as f32 / 255.0;
        r.max(g).max(b)
    }

    /// The **HSL lightness** `L = (max + min) / 2` of this color, normalized
    /// `[0, 1]`.
    ///
    /// This is a genuinely different quantity from the HSV [`value`](Self::value)
    /// (`V = max`): for a saturated primary like pure red HSV `V == 1.0` but HSL
    /// `L == 0.5`. It is the perceptual "how light" axis the [`lighten`](Self::lighten)
    /// / [`darken`](Self::darken) shade-derivation methods nudge.
    pub fn lightness(self) -> f32 {
        let r = self.r() as f32 / 255.0;
        let g = self.g() as f32 / 255.0;
        let b = self.b() as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        (max + min) / 2.0
    }

    /// The **HSL saturation** `S = delta / (1 - |2L - 1|)` of this color,
    /// normalized `[0, 1]`.
    ///
    /// Distinct from the HSV [`saturation`](Self::saturation) (`delta / max`): the
    /// HSL denominator shrinks toward the light/dark extremes, so a near-white or
    /// near-black color is reported as low-saturation. Achromatic (`max == min`)
    /// and the degenerate `L == 0` / `L == 1` cases return `0.0`.
    fn hsl_saturation(self) -> f32 {
        let r = self.r() as f32 / 255.0;
        let g = self.g() as f32 / 255.0;
        let b = self.b() as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        if delta <= 0.0 {
            return 0.0;
        }
        let l = (max + min) / 2.0;
        // denom = 1 - |2L - 1|; zero only at L == 0 or L == 1, where delta is
        // already 0 (handled above), so this is safe — but guard anyway so a
        // future regression can never divide by zero.
        let two_l_minus_1 = 2.0 * l - 1.0;
        let denom = 1.0
            - if two_l_minus_1 < 0.0 {
                -two_l_minus_1
            } else {
                two_l_minus_1
            };
        if denom <= 0.0 {
            0.0
        } else {
            delta / denom
        }
    }

    /// Construct a packed-sRGB [`Color`] from **HSL** components — the inverse of
    /// the [`hue`](Self::hue)/[`hsl_saturation`]/[`lightness`](Self::lightness)
    /// decomposition, distinct from the HSV [`from_hsv`](Self::from_hsv).
    ///
    /// `h` is the hue in **degrees** (any finite value is wrapped into `[0, 360)`);
    /// `s` (HSL saturation), `l` (lightness) and `a` (alpha) are normalized
    /// `[0, 1]` (values outside the range saturate). Mapped to packed sRGB via the
    /// standard HSL chroma/sextant reconstruction:
    /// `C = (1 - |2L - 1|) * S`, `X = C * (1 - |(H/60) mod 2 - 1|)`, `m = L - C/2`.
    fn from_hsl(h: f32, s: f32, l: f32, a: f32) -> Color {
        // Clamp saturation/lightness into [0, 1]. The branchy comparison form
        // (NOT `f32::clamp`) is deliberate, mirroring `from_hsv`: `f32::clamp`
        // returns NaN when the value is NaN, whereas these comparisons saturate a
        // NaN to `s`/`l` unchanged and the downstream `channel_u8` then floors it
        // to 0 — keeping the path TOTAL (no NaN-poisoned channel) for any caller.
        // The totality proptest pins this. Hence the `manual_clamp` allow.
        #[allow(clippy::manual_clamp)]
        let s = if s < 0.0 {
            0.0
        } else if s > 1.0 {
            1.0
        } else {
            s
        };
        #[allow(clippy::manual_clamp)]
        let l = if l < 0.0 {
            0.0
        } else if l > 1.0 {
            1.0
        } else {
            l
        };

        // Wrap hue into [0, 360).
        let mut h = h % 360.0;
        if h < 0.0 {
            h += 360.0;
        }

        // HSL chroma: `C = (1 - |2L - 1|) * S` (peaks at L = 0.5, vanishes at the
        // light/dark extremes — the key structural difference from HSV chroma
        // `v * s`).
        let two_l_minus_1 = 2.0 * l - 1.0;
        let c =
            (1.0 - if two_l_minus_1 < 0.0 {
                -two_l_minus_1
            } else {
                two_l_minus_1
            }) * s;
        let h6 = h / 60.0;
        let h_mod2 = h6 % 2.0;
        let x = c
            * (1.0
                - if h_mod2 - 1.0 < 0.0 {
                    -(h_mod2 - 1.0)
                } else {
                    h_mod2 - 1.0
                });
        // HSL per-channel offset: `m = L - C/2` (lifts the (r', g', b') triple so
        // its midpoint is the requested lightness).
        let m = l - c / 2.0;

        // Select the (r', g', b') primaries by sextant index 0..=5 (same sextant
        // table as the HSV path).
        let (r1, g1, b1) = if h6 < 1.0 {
            (c, x, 0.0)
        } else if h6 < 2.0 {
            (x, c, 0.0)
        } else if h6 < 3.0 {
            (0.0, c, x)
        } else if h6 < 4.0 {
            (0.0, x, c)
        } else if h6 < 5.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };

        let r = channel_u8(r1 + m);
        let g = channel_u8(g1 + m);
        let b = channel_u8(b1 + m);
        let alpha = channel_u8(a);
        Color::rgba(r, g, b, alpha)
    }

    /// Return a lighter shade of this color by raising its **HSL lightness**
    /// toward `1.0` by the clamped fraction `f`: `L' = L + (1 - L) * f`.
    ///
    /// `f` is clamped into `[0, 1]` (so `lighten(2.0) == lighten(1.0)`); hue, HSL
    /// saturation and alpha are preserved exactly. `lighten(0.0)` is the identity
    /// (within u8 quantization); `lighten(1.0)` drives `L'` to `1.0` → white
    /// (`#FFFFFF`, alpha preserved).
    ///
    /// A **NaN** fraction is treated as the identity (`lighten(NaN) == self`):
    /// `f32::clamp` returns the VALUE unchanged when it is NaN (it only finitizes
    /// a NaN BOUND, never a NaN value), so a NaN `f` would otherwise propagate to
    /// `from_hsl` and collapse every channel to black via `channel_u8`'s
    /// saturating NaN→0 cast. Finitizing `f` here makes a buggy 0/0 caller a true
    /// no-op — the least-surprising behavior, consistent with the "clamped into
    /// `[0, 1]`" contract.
    ///
    /// This rides a real rgb↔HSL path (`L = (max + min) / 2`), NOT the HSV
    /// [`from_hsv`](Self::from_hsv) (`V = max`), so the extreme genuinely reaches
    /// white rather than the HSV-value plateau.
    pub fn lighten(self, f: f32) -> Color {
        // NaN → identity (see doc above); otherwise clamp into [0, 1].
        let f = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
        let h = self.hue();
        let s = self.hsl_saturation();
        let l = self.lightness();
        let l_prime = (l + (1.0 - l) * f).clamp(0.0, 1.0);
        Color::from_hsl(h, s, l_prime, self.a() as f32 / 255.0)
    }

    /// Return a darker shade of this color by lowering its **HSL lightness**
    /// toward `0.0` by the clamped fraction `f`: `L' = L - L * f`.
    ///
    /// `f` is clamped into `[0, 1]` (so `darken(-0.5) == darken(0.0)`); hue, HSL
    /// saturation and alpha are preserved exactly. `darken(0.0)` is the identity
    /// (within u8 quantization); `darken(1.0)` drives `L'` to `0.0` → black
    /// (`#000000`, alpha preserved).
    ///
    /// A **NaN** fraction is treated as the identity (`darken(NaN) == self`),
    /// symmetric to [`lighten`](Self::lighten) — see its doc for why `f.clamp`
    /// does not finitize a NaN value and the explicit `is_nan` guard is needed.
    ///
    /// Mirrors [`lighten`](Self::lighten) on the same rgb↔HSL path.
    pub fn darken(self, f: f32) -> Color {
        // NaN → identity (see `lighten`); otherwise clamp into [0, 1].
        let f = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
        let h = self.hue();
        let s = self.hsl_saturation();
        let l = self.lightness();
        let l_prime = (l - l * f).clamp(0.0, 1.0);
        Color::from_hsl(h, s, l_prime, self.a() as f32 / 255.0)
    }
}
