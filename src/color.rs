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
}

/// Perceptual CIE L*a*b* color representation (`5. LAB`, D65 illuminant, 2-degree observer).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lab {
    pub lightness: f64,
    pub a: f64,
    pub b: f64,
}

impl Lab {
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
}

fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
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
}
