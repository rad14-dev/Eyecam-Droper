use std::fmt;

/// Error returned when parsing a hexadecimal color string fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorParseError {
    InvalidLength,
    InvalidHexDigit,
}

impl fmt::Display for ColorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => write!(f, "hex color must be 6 hexadecimal characters"),
            Self::InvalidHexDigit => write!(f, "hex color contains non-hexadecimal characters"),
        }
    }
}

impl std::error::Error for ColorParseError {}

/// 8-bit sRGB color representation (`1. RGB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Formats the color as an uppercase `#RRGGBB` string.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }

    /// Parses `#RRGGBB` or `RRGGBB` into an `Rgb` color.
    pub fn from_hex(input: &str) -> Result<Self, ColorParseError> {
        let trimmed = input.trim().strip_prefix('#').unwrap_or(input.trim());
        if trimmed.len() != 6 {
            return Err(ColorParseError::InvalidLength);
        }
        let red = u8::from_str_radix(&trimmed[0..2], 16)
            .map_err(|_| ColorParseError::InvalidHexDigit)?;
        let green = u8::from_str_radix(&trimmed[2..4], 16)
            .map_err(|_| ColorParseError::InvalidHexDigit)?;
        let blue = u8::from_str_radix(&trimmed[4..6], 16)
            .map_err(|_| ColorParseError::InvalidHexDigit)?;
        Ok(Self::new(red, green, blue))
    }

    /// Converts sRGB to normalized `[0.0, 1.0]` floating-point channels.
    pub fn normalized(self) -> (f64, f64, f64) {
        (
            f64::from(self.red) / 255.0,
            f64::from(self.green) / 255.0,
            f64::from(self.blue) / 255.0,
        )
    }

    /// Relative perceptual luminance in `[0.0, 1.0]`.
    pub fn luminance(self) -> f64 {
        let (r, g, b) = self.normalized();
        0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
    }

    /// Returns `true` when white text gives higher WCAG contrast than dark text on this background.
    pub fn prefers_light_text(self) -> bool {
        let l = self.luminance();
        let contrast_white = 1.05 / (l + 0.05);
        let contrast_black = (l + 0.05) / 0.05;
        contrast_white >= contrast_black
    }

    /// Returns the closest human-readable color name using perceptual CIE76 Delta-E distance.
    pub fn nearest_name(self) -> &'static str {
        nearest_color_name(self)
    }
}

/// Subtractive CMYK color representation (`3. CMYK`), values in `0.0..=100.0` (%).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cmyk {
    pub cyan: f64,
    pub magenta: f64,
    pub yellow: f64,
    pub black: f64,
}

impl Cmyk {
    pub const fn new(cyan: f64, magenta: f64, yellow: f64, black: f64) -> Self {
        Self {
            cyan,
            magenta,
            yellow,
            black,
        }
    }

    pub fn from_rgb(rgb: Rgb) -> Self {
        let (r, g, b) = rgb.normalized();
        let max_channel = r.max(g).max(b);
        let k = 1.0 - max_channel;

        if (1.0 - k) <= f64::EPSILON {
            return Self {
                cyan: 0.0,
                magenta: 0.0,
                yellow: 0.0,
                black: 100.0,
            };
        }

        let denom = 1.0 - k;
        Self {
            cyan: ((1.0 - r - k) / denom) * 100.0,
            magenta: ((1.0 - g - k) / denom) * 100.0,
            yellow: ((1.0 - b - k) / denom) * 100.0,
            black: k * 100.0,
        }
    }

    /// Converts CMYK percentages (`0.0..=100.0`) back to 8-bit sRGB.
    pub fn to_rgb(self) -> Rgb {
        let c = (self.cyan / 100.0).clamp(0.0, 1.0);
        let m = (self.magenta / 100.0).clamp(0.0, 1.0);
        let y = (self.yellow / 100.0).clamp(0.0, 1.0);
        let k = (self.black / 100.0).clamp(0.0, 1.0);

        let r = (1.0 - c) * (1.0 - k);
        let g = (1.0 - m) * (1.0 - k);
        let b = (1.0 - y) * (1.0 - k);

        Rgb::new(
            (r * 255.0).round().clamp(0.0, 255.0) as u8,
            (g * 255.0).round().clamp(0.0, 255.0) as u8,
            (b * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }
}

/// Cylindrical HSL color representation (`4. HSL`).
/// - `hue`: degrees in `0.0..360.0`
/// - `saturation`: percentage in `0.0..=100.0`
/// - `lightness`: percentage in `0.0..=100.0`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    pub hue: f64,
    pub saturation: f64,
    pub lightness: f64,
}

impl Hsl {
    pub const fn new(hue: f64, saturation: f64, lightness: f64) -> Self {
        Self {
            hue,
            saturation,
            lightness,
        }
    }

    pub fn from_rgb(rgb: Rgb) -> Self {
        let (r, g, b) = rgb.normalized();
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let lightness = (max + min) / 2.0;

        if delta <= f64::EPSILON {
            return Self {
                hue: 0.0,
                saturation: 0.0,
                lightness: lightness * 100.0,
            };
        }

        let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
        let raw_hue = if (max - r).abs() <= f64::EPSILON {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max - g).abs() <= f64::EPSILON {
            ((b - r) / delta) + 2.0
        } else {
            ((r - g) / delta) + 4.0
        };

        Self {
            hue: (raw_hue * 60.0).rem_euclid(360.0),
            saturation: (saturation * 100.0).clamp(0.0, 100.0),
            lightness: (lightness * 100.0).clamp(0.0, 100.0),
        }
    }

    /// Converts HSL (`hue`: 0..360°, `saturation`/`lightness`: 0..=100%) back to 8-bit sRGB.
    pub fn to_rgb(self) -> Rgb {
        let h = self.hue.rem_euclid(360.0);
        let s = (self.saturation / 100.0).clamp(0.0, 1.0);
        let l = (self.lightness / 100.0).clamp(0.0, 1.0);

        if s <= f64::EPSILON {
            let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
            return Rgb::new(v, v, v);
        }

        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
        let m = l - c / 2.0;

        let (r1, g1, b1) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };

        Rgb::new(
            ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }
}

/// Perceptual CIE L*a*b* color representation (`5. LAB`, D65 illuminant, 2-degree observer).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lab {
    pub lightness: f64,
    pub a: f64,
    pub b: f64,
}

impl Lab {
    pub const fn new(lightness: f64, a: f64, b: f64) -> Self {
        Self { lightness, a, b }
    }

    pub fn from_rgb(rgb: Rgb) -> Self {
        let (sr, sg, sb) = rgb.normalized();
        let r = srgb_to_linear(sr);
        let g = srgb_to_linear(sg);
        let b = srgb_to_linear(sb);

        // Linear sRGB -> CIE XYZ (D65)
        let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
        let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
        let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;

        // D65 reference white point
        const XN: f64 = 0.95047;
        const YN: f64 = 1.00000;
        const ZN: f64 = 1.08883;

        let fx = lab_pivot(x / XN);
        let fy = lab_pivot(y / YN);
        let fz = lab_pivot(z / ZN);

        Self {
            lightness: (116.0 * fy - 16.0).clamp(0.0, 100.0),
            a: 500.0 * (fx - fy),
            b: 200.0 * (fy - fz),
        }
    }

    /// Converts CIE L*a*b* (D65, 2-degree observer) back to clamped 8-bit sRGB.
    pub fn to_rgb(self) -> Rgb {
        const XN: f64 = 0.95047;
        const YN: f64 = 1.00000;
        const ZN: f64 = 1.08883;

        let fy = (self.lightness.clamp(0.0, 100.0) + 16.0) / 116.0;
        let fx = fy + (self.a / 500.0);
        let fz = fy - (self.b / 200.0);

        let x = XN * lab_inv_pivot(fx);
        let y = YN * lab_inv_pivot(fy);
        let z = ZN * lab_inv_pivot(fz);

        // CIE XYZ (D65) -> linear sRGB
        let r_lin = (3.2404542 * x - 1.5371385 * y - 0.4985314 * z).clamp(0.0, 1.0);
        let g_lin = (-0.9692660 * x + 1.8760108 * y + 0.0415560 * z).clamp(0.0, 1.0);
        let b_lin = (0.0556434 * x - 0.2040259 * y + 1.0572252 * z).clamp(0.0, 1.0);

        Rgb::new(
            (linear_to_srgb(r_lin) * 255.0).round().clamp(0.0, 255.0) as u8,
            (linear_to_srgb(g_lin) * 255.0).round().clamp(0.0, 255.0) as u8,
            (linear_to_srgb(b_lin) * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }

    /// CIE76 perceptual color distance (`Delta E`) between two colors.
    pub fn delta_e(self, other: Self) -> f64 {
        let dl = self.lightness - other.lightness;
        let da = self.a - other.a;
        let db = self.b - other.b;
        (dl * dl + da * da + db * db).sqrt()
    }
}

/// Complete color mapping displayed in the "Warna Dipetakan" stage.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorMapping {
    pub hex: String,
    pub rgb: Rgb,
    pub cmyk: Cmyk,
    pub hsl: Hsl,
    pub lab: Lab,
}

impl ColorMapping {
    pub fn from_rgb(rgb: Rgb) -> Self {
        Self {
            hex: rgb.to_hex(),
            rgb,
            cmyk: Cmyk::from_rgb(rgb),
            hsl: Hsl::from_rgb(rgb),
            lab: Lab::from_rgb(rgb),
        }
    }

    pub fn name(&self) -> &'static str {
        self.rgb.nearest_name()
    }
}

/// Returns the closest human-readable color name using CIE76 perceptual distance.
pub fn nearest_color_name(rgb: Rgb) -> &'static str {
    let target = Lab::from_rgb(rgb);
    NAMED_COLORS
        .iter()
        .min_by(|a, b| {
            let da = target.delta_e(Lab::from_rgb(a.1));
            let db = target.delta_e(Lab::from_rgb(b.1));
            da.total_cmp(&db)
        })
        .map(|(name, _)| *name)
        .unwrap_or("Unknown")
}

const NAMED_COLORS: &[(&str, Rgb)] = &[
    // Neutrals
    ("Black", Rgb::new(0, 0, 0)),
    ("Charcoal", Rgb::new(31, 41, 55)),
    ("Dark Slate", Rgb::new(51, 65, 85)),
    ("Dim Gray", Rgb::new(105, 105, 105)),
    ("Gray", Rgb::new(128, 128, 128)),
    ("Slate Gray", Rgb::new(112, 128, 144)),
    ("Silver", Rgb::new(192, 192, 192)),
    ("Light Gray", Rgb::new(211, 211, 211)),
    ("Gainsboro", Rgb::new(220, 220, 220)),
    ("Off White", Rgb::new(245, 245, 244)),
    ("Ivory", Rgb::new(255, 255, 240)),
    ("White", Rgb::new(255, 255, 255)),
    // Reds & Pinks
    ("Dark Red", Rgb::new(139, 0, 0)),
    ("Maroon", Rgb::new(128, 0, 0)),
    ("Crimson", Rgb::new(201, 30, 30)),
    ("Firebrick", Rgb::new(178, 34, 34)),
    ("Red", Rgb::new(255, 0, 0)),
    ("Coral Red", Rgb::new(239, 68, 68)),
    ("Rose", Rgb::new(244, 63, 94)),
    ("Salmon", Rgb::new(250, 128, 114)),
    ("Coral", Rgb::new(255, 127, 80)),
    ("Deep Pink", Rgb::new(255, 20, 147)),
    ("Hot Pink", Rgb::new(255, 105, 180)),
    ("Pink", Rgb::new(255, 192, 203)),
    ("Blush", Rgb::new(254, 205, 211)),
    // Oranges & Browns
    ("Dark Orange", Rgb::new(255, 140, 0)),
    ("Orange", Rgb::new(249, 115, 22)),
    ("Tangerine", Rgb::new(255, 165, 0)),
    ("Peach", Rgb::new(255, 218, 185)),
    ("Amber", Rgb::new(245, 158, 11)),
    ("Terracotta", Rgb::new(204, 85, 0)),
    ("Sienna", Rgb::new(160, 82, 45)),
    ("Chocolate", Rgb::new(139, 69, 19)),
    ("Brown", Rgb::new(120, 53, 15)),
    ("Espresso", Rgb::new(69, 26, 3)),
    ("Chestnut", Rgb::new(149, 69, 53)),
    ("Bronze", Rgb::new(180, 120, 50)),
    ("Tan", Rgb::new(210, 180, 140)),
    ("Beige", Rgb::new(245, 245, 220)),
    // Yellows & Limes
    ("Gold", Rgb::new(255, 215, 0)),
    ("Yellow", Rgb::new(250, 204, 21)),
    ("Lemon", Rgb::new(255, 250, 101)),
    ("Cream", Rgb::new(254, 249, 195)),
    ("Khaki", Rgb::new(240, 230, 140)),
    ("Mustard", Rgb::new(202, 138, 4)),
    ("Chartreuse", Rgb::new(197, 209, 34)),
    ("Yellow Green", Rgb::new(154, 205, 50)),
    ("Lime", Rgb::new(132, 204, 22)),
    ("Olive", Rgb::new(128, 128, 0)),
    // Greens
    ("Dark Olive", Rgb::new(85, 107, 47)),
    ("Moss Green", Rgb::new(77, 124, 15)),
    ("Forest Green", Rgb::new(47, 116, 39)),
    ("Pine Green", Rgb::new(20, 83, 45)),
    ("Dark Green", Rgb::new(0, 100, 0)),
    ("Green", Rgb::new(34, 139, 34)),
    ("Leaf Green", Rgb::new(74, 160, 44)),
    ("Emerald", Rgb::new(16, 185, 129)),
    ("Bright Green", Rgb::new(34, 197, 94)),
    ("Sage", Rgb::new(134, 167, 137)),
    ("Mint", Rgb::new(110, 231, 183)),
    ("Sea Green", Rgb::new(46, 139, 87)),
    // Cyans & Teals
    ("Dark Teal", Rgb::new(17, 94, 89)),
    ("Teal", Rgb::new(0, 128, 128)),
    ("Turquoise", Rgb::new(20, 184, 166)),
    ("Aqua", Rgb::new(0, 255, 255)),
    ("Cyan", Rgb::new(6, 182, 212)),
    ("Sky Blue", Rgb::new(56, 189, 248)),
    ("Ice Blue", Rgb::new(186, 230, 253)),
    // Blues
    ("Steel Blue", Rgb::new(70, 130, 180)),
    ("Cornflower Blue", Rgb::new(100, 149, 237)),
    ("Azure", Rgb::new(59, 130, 246)),
    ("Royal Blue", Rgb::new(25, 103, 210)),
    ("Cobalt", Rgb::new(29, 78, 216)),
    ("Blue", Rgb::new(0, 0, 255)),
    ("Indigo", Rgb::new(67, 56, 202)),
    ("Navy", Rgb::new(30, 58, 138)),
    ("Midnight Blue", Rgb::new(25, 25, 112)),
    // Purples & Magentas
    ("Deep Purple", Rgb::new(88, 28, 135)),
    ("Purple", Rgb::new(128, 0, 128)),
    ("Violet", Rgb::new(139, 92, 246)),
    ("Amethyst", Rgb::new(168, 85, 247)),
    ("Lavender", Rgb::new(196, 181, 253)),
    ("Lilac", Rgb::new(216, 180, 254)),
    ("Plum", Rgb::new(142, 69, 133)),
    ("Magenta", Rgb::new(217, 70, 239)),
    ("Fuchsia", Rgb::new(236, 72, 153)),
];

fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(channel: f64) -> f64 {
    if channel <= 0.0031308 {
        12.92 * channel
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

fn lab_pivot(t: f64) -> f64 {
    const EPSILON: f64 = 216.0 / 24389.0; // (6/29)^3
    const KAPPA: f64 = 24389.0 / 27.0; // (29/3)^3

    if t > EPSILON {
        t.cbrt()
    } else {
        (KAPPA * t + 16.0) / 116.0
    }
}

fn lab_inv_pivot(f: f64) -> f64 {
    const DELTA: f64 = 6.0 / 29.0;
    if f > DELTA {
        f * f * f
    } else {
        3.0 * DELTA * DELTA * (f - 4.0 / 29.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected} ± {tolerance}, got {actual}"
        );
    }

    #[test]
    fn maps_pure_red_across_all_spaces() {
        let mapped = ColorMapping::from_rgb(Rgb::new(255, 0, 0));
        assert_eq!(mapped.hex, "#FF0000");

        approx_eq(mapped.cmyk.cyan, 0.0, 0.01);
        approx_eq(mapped.cmyk.magenta, 100.0, 0.01);
        approx_eq(mapped.cmyk.yellow, 100.0, 0.01);
        approx_eq(mapped.cmyk.black, 0.0, 0.01);

        approx_eq(mapped.hsl.hue, 0.0, 0.01);
        approx_eq(mapped.hsl.saturation, 100.0, 0.01);
        approx_eq(mapped.hsl.lightness, 50.0, 0.01);

        approx_eq(mapped.lab.lightness, 53.23, 0.1);
        approx_eq(mapped.lab.a, 80.11, 0.1);
        approx_eq(mapped.lab.b, 67.22, 0.1);
    }

    #[test]
    fn maps_black_and_white_without_nan() {
        let black = ColorMapping::from_rgb(Rgb::new(0, 0, 0));
        assert_eq!(black.hex, "#000000");
        approx_eq(black.cmyk.black, 100.0, 0.01);
        approx_eq(black.hsl.lightness, 0.0, 0.01);
        approx_eq(black.lab.lightness, 0.0, 0.01);

        let white = ColorMapping::from_rgb(Rgb::new(255, 255, 255));
        assert_eq!(white.hex, "#FFFFFF");
        approx_eq(white.cmyk.black, 0.0, 0.01);
        approx_eq(white.hsl.lightness, 100.0, 0.01);
        approx_eq(white.lab.lightness, 100.0, 0.05);
    }

    #[test]
    fn parses_hex_roundtrip() {
        let rgb = Rgb::from_hex("#3a7bd5").expect("valid hex");
        assert_eq!(rgb, Rgb::new(58, 123, 213));
        assert_eq!(rgb.to_hex(), "#3A7BD5");
    }

    #[test]
    fn roundtrips_cmyk_hsl_and_lab() {
        let samples = [
            Rgb::new(47, 116, 39),   // #2F7427
            Rgb::new(201, 30, 30),   // #C91E1E
            Rgb::new(25, 103, 210),  // #1967D2
            Rgb::new(197, 209, 34),  // #C5D122
            Rgb::new(0, 0, 0),
            Rgb::new(255, 255, 255),
        ];

        for rgb in samples {
            let back_cmyk = Cmyk::from_rgb(rgb).to_rgb();
            let back_hsl = Hsl::from_rgb(rgb).to_rgb();
            let back_lab = Lab::from_rgb(rgb).to_rgb();

            assert_eq!(back_cmyk, rgb, "CMYK roundtrip failed for {rgb:?}");
            assert_eq!(back_hsl, rgb, "HSL roundtrip failed for {rgb:?}");
            assert!(
                (i16::from(back_lab.red) - i16::from(rgb.red)).abs() <= 1
                    && (i16::from(back_lab.green) - i16::from(rgb.green)).abs() <= 1
                    && (i16::from(back_lab.blue) - i16::from(rgb.blue)).abs() <= 1,
                "LAB roundtrip failed for {rgb:?}: got {back_lab:?}"
            );
        }
    }

    #[test]
    fn names_and_contrast_work() {
        assert_eq!(Rgb::new(47, 116, 39).nearest_name(), "Forest Green");
        assert!(Rgb::new(0, 0, 0).prefers_light_text());
        assert!(!Rgb::new(255, 255, 255).prefers_light_text());
    }
}
