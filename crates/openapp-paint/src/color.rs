//! Packed sRGB color type.

/// Packed sRGB color: `0xRRGGBBAA`.
///
/// `Color` wraps a packed `u32`; the high byte holds the red channel and the
/// low byte holds alpha. The field is private (api-residue, A26): the packed
/// value is read with [`to_rgba_u32`](Self::to_rgba_u32) and built with
/// [`from_rgba_u32`](Self::from_rgba_u32), so the representation can change
/// without breaking callers. All construction methods are `const`, so paint
/// constants can live in `const` slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color(u32);

impl Color {
    /// Construct from RGB; alpha defaults to `0xFF` (fully opaque).
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | 0xFF)
    }

    /// Construct from RGBA components.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32))
    }

    /// Construct from a packed `0xRRGGBBAA` `u32`.
    ///
    /// The one constructor from the packed value; [`to_rgba_u32`](Self::to_rgba_u32)
    /// is its inverse.
    pub const fn from_rgba_u32(v: u32) -> Self {
        Self(v)
    }

    /// The packed `0xRRGGBBAA` value (red in the high byte, alpha in the low
    /// byte); the inverse of [`from_rgba_u32`](Self::from_rgba_u32).
    pub const fn to_rgba_u32(self) -> u32 {
        self.0
    }

    /// Replace the alpha component, returning a new `Color`.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self((self.0 & 0xFFFF_FF00) | (a as u32))
    }

    /// Red component.
    pub const fn r(self) -> u8 {
        (self.0 >> 24) as u8
    }

    /// Green component.
    pub const fn g(self) -> u8 {
        (self.0 >> 16) as u8
    }

    /// Blue component.
    pub const fn b(self) -> u8 {
        (self.0 >> 8) as u8
    }

    /// Alpha component.
    pub const fn a(self) -> u8 {
        self.0 as u8
    }

    /// WCAG AA contrast floor for normal text (unrounded ratio).
    pub const AA_TEXT_CONTRAST: f64 = 4.5;
    /// WCAG AA contrast floor for large text and non-text graphics.
    pub const AA_GRAPHIC_CONTRAST: f64 = 3.0;

    /// Mix straight sRGB bytes, including alpha, with round-to-nearest channels.
    /// The amount is clamped to 0..=1; NaN selects the first endpoint.
    pub fn mix(self, other: Self, amount: f32) -> Self {
        let t = if amount.is_nan() {
            0.0
        } else {
            amount.clamp(0.0, 1.0)
        };
        let channel = |a: u8, b: u8| {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self::rgba(
            channel(self.r(), other.r()),
            channel(self.g(), other.g()),
            channel(self.b(), other.b()),
            channel(self.a(), other.a()),
        )
    }

    /// Straight-alpha source-over in sRGB byte space, rounding each output byte.
    /// Transparent source is identity; two empty layers preserve the ground.
    pub fn over(self, ground: Self) -> Self {
        if self.a() == 0 {
            return ground;
        }
        if self.a() == 255 {
            return self;
        }
        let sa = f32::from(self.a()) / 255.0;
        let ga = f32::from(ground.a()) / 255.0;
        let alpha = sa + ga * (1.0 - sa);
        if alpha <= 0.0 {
            return ground;
        }
        let channel = |s: u8, g: u8| {
            ((f32::from(s) * sa + f32::from(g) * ga * (1.0 - sa)) / alpha)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self::rgba(
            channel(self.r(), ground.r()),
            channel(self.g(), ground.g()),
            channel(self.b(), ground.b()),
            (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }

    /// WCAG relative luminance of the sRGB channels, ignoring alpha.
    /// Composite translucent colors onto their actual ground with `over` first.
    /// Uses W3C's 0.04045 sRGB cutoff; it equals the old cutoff for 8-bit inputs.
    pub fn luminance(self) -> f64 {
        // Every channel is an 8-bit sRGB byte. Compute its exact linear value
        // once instead of repeating powf for every rendered cell/contrast query.
        static LINEAR: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
        let linear = LINEAR.get_or_init(|| {
            std::array::from_fn(|byte| {
                let channel = byte as f64 / 255.0;
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            })
        });
        0.2126 * linear[self.r() as usize]
            + 0.7152 * linear[self.g() as usize]
            + 0.0722 * linear[self.b() as usize]
    }

    /// Symmetric WCAG ratio of two resolved opaque colors, without rounding.
    /// Alpha is ignored; compose onto the actual ground before comparing.
    pub fn contrast_against(self, other: Self) -> f64 {
        let a = self.luminance();
        let b = other.luminance();
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The opaque black/white pole with the higher WCAG ratio against this color.
    /// A tie selects black. Resolve translucent grounds before choosing a pole.
    pub fn pole(self) -> Self {
        let black = Self::rgb(0, 0, 0);
        let white = Self::rgb(255, 255, 255);
        let luminance = self.luminance();
        if (luminance + 0.05) / 0.05 >= 1.05 / (luminance + 0.05) {
            black
        } else {
            white
        }
    }

    /// This color with its OKLab lightness scaled by `factor` (clamped to
    /// `0..=1`; NaN keeps the color) and its hue held: a darker shade of the
    /// same color. A shade of a saturated color can leave sRGB; it then keeps
    /// its lightness and hue and gives up chroma (gamut mapping), so the hue
    /// never shifts the way a per-channel clamp shifts it. Alpha is kept.
    pub fn scale_oklab_lightness(self, factor: f32) -> Self {
        if factor.is_nan() {
            return self;
        }
        let [l, a, b] = oklab_of(self);
        let l = l * f64::from(factor.clamp(0.0, 1.0));
        let at = |k: f64| linear_from_oklab([l, a * k, b * k]);
        let fits = |k: f64| at(k).iter().all(|c| (-1e-7..=1.0 + 1e-7).contains(c));
        let k = if fits(1.0) {
            1.0
        } else {
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if fits(mid) {
                    lo = mid
                } else {
                    hi = mid
                }
            }
            lo
        };
        let [r, g, b] = at(k);
        Self::rgba(
            encode_linear(r),
            encode_linear(g),
            encode_linear(b),
            self.a(),
        )
    }

    /// Write canonical lowercase CSS hex. RGB omits alpha; RGBA includes it.
    pub fn to_hex(self, include_alpha: bool) -> String {
        if include_alpha {
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                self.r(),
                self.g(),
                self.b(),
                self.a()
            )
        } else {
            format!("#{:02x}{:02x}{:02x}", self.r(), self.g(), self.b())
        }
    }

    /// Parse a CSS-style hex color string into a `Color`.
    ///
    /// Accepts an optional single leading `#`, then a run of hex digits whose
    /// length must be one of:
    ///
    /// - **3** (`#RGB`) — each nibble is doubled (`"abc"` ≡ `"aabbcc"`); alpha
    ///   defaults to `0xFF` (fully opaque).
    /// - **6** (`#RRGGBB`) — full per-channel bytes; alpha defaults to `0xFF`.
    /// - **8** (`#RRGGBBAA`) — full per-channel bytes plus an explicit alpha
    ///   read from the trailing two digits.
    ///
    /// Any other digit count yields [`ColorParseError::InvalidLength`]; a
    /// non-hex byte anywhere in the run yields [`ColorParseError::InvalidDigit`].
    ///
    /// ```
    /// use openapp_paint::Color;
    ///
    /// assert_eq!(Color::from_hex("#abc"), Ok(Color::rgb(0xaa, 0xbb, 0xcc)));
    /// assert_eq!(Color::from_hex("FF0000"), Ok(Color::rgb(0xFF, 0x00, 0x00)));
    /// assert_eq!(Color::from_hex("#11223344"), Ok(Color::rgba(0x11, 0x22, 0x33, 0x44)));
    /// ```
    pub fn from_hex(s: &str) -> Result<Color, ColorParseError> {
        // Trim exactly ONE leading '#'.
        let digits = s.strip_prefix('#').unwrap_or(s);

        // Validate that EVERY byte of the run is an ASCII hex digit before any
        // slicing or parsing. This subsumes the non-ASCII guard (an all-hexdigit
        // run is necessarily all-ASCII, so the byte-indexed slicing below can
        // never split a multibyte char) AND rejects the bytes
        // `u8::from_str_radix` would otherwise tolerate: a leading sign (`'+'` /
        // `'-'`) and whitespace. Rust's `from_str_radix` accepts an optional
        // leading sign for ALL integer types — `from_str_radix("+f", 16)` is
        // `Ok(15)` — so without this guard a channel slice like `"+f"` would
        // silently parse to a WRONG color instead of the documented
        // `InvalidDigit` (a `'+'` is ASCII, so the old `is_ascii()` guard let it
        // through; only `'-'` was caught, as the side-effect of a u8 overflow).
        // `'+'`/`'-'`/whitespace are not hex digits and appear in no CSS
        // hex-color grammar.
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ColorParseError::InvalidDigit);
        }

        // Parse a 1- or 2-char hex slice into a byte. By the all-hexdigit guard
        // above every slice handed here is pure hex digits, so the `from_str_radix`
        // map_err is a belt-and-suspenders catch (it can no longer fire on a
        // sign/whitespace byte) — it only guards an out-of-range numeric value,
        // which a 1-2 char base-16 slice cannot produce for `u8`.
        fn byte(slice: &str) -> Result<u8, ColorParseError> {
            u8::from_str_radix(slice, 16).map_err(|_| ColorParseError::InvalidDigit)
        }

        match digits.len() {
            3 => {
                // Short form: each nibble is doubled (`"abc"` -> `"aabbcc"`).
                // Parsing each single nibble char also surfaces non-hex bytes.
                let r = byte(&digits[0..1])?;
                let g = byte(&digits[1..2])?;
                let b = byte(&digits[2..3])?;
                Ok(Color::rgba(r * 0x11, g * 0x11, b * 0x11, 0xFF))
            }
            6 => {
                let r = byte(&digits[0..2])?;
                let g = byte(&digits[2..4])?;
                let b = byte(&digits[4..6])?;
                Ok(Color::rgba(r, g, b, 0xFF))
            }
            8 => {
                let r = byte(&digits[0..2])?;
                let g = byte(&digits[2..4])?;
                let b = byte(&digits[4..6])?;
                let a = byte(&digits[6..8])?;
                Ok(Color::rgba(r, g, b, a))
            }
            _ => Err(ColorParseError::InvalidLength),
        }
    }
}

/// Error returned by [`Color::from_hex`] when a hex color string is malformed.
///
/// A first-class, printable, `?`-chainable error (not a bare `Option`): it
/// impls both [`std::fmt::Display`] and [`std::error::Error`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorParseError {
    /// The hex digit count (after trimming a leading `#`) was not in `{3, 6, 8}`.
    InvalidLength,
    /// A byte in the hex run was not a valid hex digit (`0-9`, `a-f`, `A-F`).
    InvalidDigit,
}

impl std::fmt::Display for ColorParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ColorParseError::InvalidLength => f.write_str(
                "hex color must have 3, 6, or 8 hex digits (after an optional leading '#')",
            ),
            ColorParseError::InvalidDigit => {
                f.write_str("hex color contains a non-hexadecimal digit")
            }
        }
    }
}

impl std::error::Error for ColorParseError {}

/// An sRGB byte as a linear-light channel (W3C cutoff).
fn linear_of(byte: u8) -> f64 {
    let c = f64::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear-light channel as an sRGB byte (clamped, rounded).
fn encode_linear(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let c = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (c * 255.0).round() as u8
}

/// OKLab `[L, a, b]` of a color's sRGB channels (Björn Ottosson's matrices).
fn oklab_of(c: Color) -> [f64; 3] {
    let (r, g, b) = (linear_of(c.r()), linear_of(c.g()), linear_of(c.b()));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

/// Linear-light sRGB `[r, g, b]` of an OKLab color, unclamped (a channel
/// outside `0..=1` means the color is outside sRGB).
fn linear_from_oklab([lab_l, a, b]: [f64; 3]) -> [f64; 3] {
    let l = (lab_l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (lab_l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (lab_l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_sets_alpha_to_ff() {
        let c = Color::rgb(0x12, 0x34, 0x56);
        assert_eq!(c.0, 0x1234_56FF);
        assert_eq!(c.a(), 0xFF);
    }

    #[test]
    fn rgba_round_trips_components() {
        let c = Color::rgba(0xDE, 0xAD, 0xBE, 0xEF);
        assert_eq!(c.r(), 0xDE);
        assert_eq!(c.g(), 0xAD);
        assert_eq!(c.b(), 0xBE);
        assert_eq!(c.a(), 0xEF);
    }

    #[test]
    fn with_alpha_replaces_only_alpha() {
        let c = Color::rgb(0x10, 0x20, 0x30).with_alpha(0x40);
        assert_eq!(c.0, 0x1020_3040);
    }

    #[test]
    fn from_rgba_u32_is_pass_through() {
        assert_eq!(Color::from_rgba_u32(0xCAFE_BABE).0, 0xCAFE_BABE);
    }

    // SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=scale_oklab_lightness scales OKLab L by the factor and holds the hue, gamut-mapping by chroma (a dark shade of a saturated yellow / red stays yellow / red); 1.0 and NaN are identity, alpha is kept
    #[test]
    fn scale_oklab_lightness_shades_the_same_hue() {
        let hue = |c: Color| {
            let [_, a, b] = super::oklab_of(c);
            b.atan2(a).to_degrees()
        };
        for c in [
            Color::rgb(0xBE, 0x81, 0x09),
            Color::rgb(0xFF, 0x00, 0x00),
            Color::rgb(0x2A, 0x78, 0xD6),
            Color::rgb(0x00, 0x83, 0x00),
        ] {
            let shade = c.scale_oklab_lightness(0.65);
            let (l0, l1) = (super::oklab_of(c)[0], super::oklab_of(shade)[0]);
            assert!(
                (l1 - l0 * 0.65).abs() < 0.005,
                "{c:?}: L {l1:.3}, want {:.3}",
                l0 * 0.65
            );
            let dh = (hue(shade) - hue(c)).abs();
            assert!(
                dh.min(360.0 - dh) < 2.0,
                "{c:?} → {shade:?} turns the hue by {dh:.1}°"
            );
        }
        let c = Color::rgba(0x2A, 0x78, 0xD6, 0x80);
        assert_eq!(c.scale_oklab_lightness(1.0), c);
        assert_eq!(c.scale_oklab_lightness(f32::NAN), c);
        assert_eq!(c.scale_oklab_lightness(0.5).a(), 0x80);
    }
}

#[cfg(test)]
#[path = "color_luminance_tests.rs"]
mod luminance_tests;
