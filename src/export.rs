use std::collections::HashMap;
use std::fmt::Write as _;

use crate::color::ColorMapping;

/// Supported palette export formats matching the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Ase,
    Aco,
    Ai,
    Clr,
    Css,
    Json,
    Txt,
}

impl ExportFormat {
    pub const ALL: [Self; 7] = [
        Self::Ase,
        Self::Aco,
        Self::Ai,
        Self::Clr,
        Self::Css,
        Self::Json,
        Self::Txt,
    ];

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Ase => "ase",
            Self::Aco => "aco",
            Self::Ai => "ai",
            Self::Clr => "clr",
            Self::Css => "css",
            Self::Json => "json",
            Self::Txt => "txt",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ase => "Adobe Swatch Exchange (.ase)",
            Self::Aco => "Adobe Color Swatch (.aco)",
            Self::Ai => "Adobe Illustrator (.ai)",
            Self::Clr => "Apple Color List (.clr)",
            Self::Css => "CSS Custom Properties (.css)",
            Self::Json => "JSON Design Tokens (.json)",
            Self::Txt => "Teks Biasa (.txt)",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Ase => "Photoshop, Illustrator, InDesign",
            Self::Aco => "Format palet bawaan Photoshop",
            Self::Ai => "Dokumen vektor swatch (PDF-compatible)",
            Self::Clr => "macOS Color Picker (NSColorList plist)",
            Self::Css => "Variabel :root untuk frontend",
            Self::Json => "Token desain terstruktur",
            Self::Txt => "Daftar hex & ruang warna sederhana",
        }
    }
}

/// Exports a slice of `ColorMapping` swatches into the requested format bytes.
pub fn export_palette(
    palette_name: &str,
    colors: &[ColorMapping],
    format: ExportFormat,
) -> Vec<u8> {
    let entries = build_named_entries(colors);
    match format {
        ExportFormat::Ase => export_ase(&entries),
        ExportFormat::Aco => export_aco(&entries),
        ExportFormat::Ai => export_ai(palette_name, &entries),
        ExportFormat::Clr => export_clr(&entries),
        ExportFormat::Css => export_css(palette_name, &entries).into_bytes(),
        ExportFormat::Json => export_json(palette_name, &entries).into_bytes(),
        ExportFormat::Txt => export_txt(palette_name, &entries).into_bytes(),
    }
}

struct NamedColor<'a> {
    name: String,
    color: &'a ColorMapping,
}

fn build_named_entries(colors: &[ColorMapping]) -> Vec<NamedColor<'_>> {
    let mut counts: HashMap<&'static str, usize> = HashMap::new();
    colors
        .iter()
        .map(|color| {
            let base = color.name();
            let count = counts.entry(base).or_insert(0);
            *count += 1;
            let name = if *count == 1 {
                base.to_string()
            } else {
                format!("{base} {}", *count)
            };
            NamedColor { name, color }
        })
        .collect()
}

/// Encodes a string as null-terminated UTF-16BE code units, returning `(code_unit_count, bytes)`.
fn encode_utf16be_nul(text: &str) -> (usize, Vec<u8>) {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for unit in &units {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    (units.len(), bytes)
}

/// `.ase` — Adobe Swatch Exchange v1.0 (Big-Endian binary).
fn export_ase(entries: &[NamedColor<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"ASEF");
    out.extend_from_slice(&1u16.to_be_bytes()); // major version
    out.extend_from_slice(&0u16.to_be_bytes()); // minor version
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());

    for entry in entries {
        let (unit_count, name_bytes) = encode_utf16be_nul(&entry.name);
        let (r, g, b) = entry.color.rgb.normalized();

        let mut block = Vec::with_capacity(2 + name_bytes.len() + 4 + 12 + 2);
        block.extend_from_slice(&(unit_count as u16).to_be_bytes());
        block.extend_from_slice(&name_bytes);
        block.extend_from_slice(b"RGB ");
        block.extend_from_slice(&(r as f32).to_be_bytes());
        block.extend_from_slice(&(g as f32).to_be_bytes());
        block.extend_from_slice(&(b as f32).to_be_bytes());
        block.extend_from_slice(&2u16.to_be_bytes()); // Normal (process) color

        out.extend_from_slice(&0x0001u16.to_be_bytes()); // Color entry block type
        out.extend_from_slice(&(block.len() as u32).to_be_bytes());
        out.extend_from_slice(&block);
    }

    out
}

/// `.aco` — Adobe Color Swatch (v1 + v2 combined for maximum Photoshop compatibility).
fn export_aco(entries: &[NamedColor<'_>]) -> Vec<u8> {
    let count = entries.len().min(u16::MAX as usize) as u16;
    let slice = &entries[..count as usize];

    let mut out = Vec::new();

    // Version 1 block
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    for entry in slice {
        write_aco_rgb(&mut out, entry.color);
    }

    // Version 2 block (includes UTF-16BE names)
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    for entry in slice {
        write_aco_rgb(&mut out, entry.color);
        let (unit_count, name_bytes) = encode_utf16be_nul(&entry.name);
        out.extend_from_slice(&(unit_count as u32).to_be_bytes());
        out.extend_from_slice(&name_bytes);
    }

    out
}

fn write_aco_rgb(out: &mut Vec<u8>, color: &ColorMapping) {
    let r = u16::from(color.rgb.red) * 257;
    let g = u16::from(color.rgb.green) * 257;
    let b = u16::from(color.rgb.blue) * 257;
    out.extend_from_slice(&0u16.to_be_bytes()); // RGB color space
    out.extend_from_slice(&r.to_be_bytes());
    out.extend_from_slice(&g.to_be_bytes());
    out.extend_from_slice(&b.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // unused 4th channel
}

/// `.ai` — PDF 1.4-compatible Adobe Illustrator vector swatch sheet.
fn export_ai(palette_name: &str, entries: &[NamedColor<'_>]) -> Vec<u8> {
    let page_w: f64 = 595.28; // A4 width (pt)
    let margin: f64 = 40.0;
    let header_h: f64 = 58.0;
    let row_h: f64 = 66.0;
    let page_h = (header_h + margin * 2.0 + (entries.len().max(1) as f64) * row_h).max(240.0);

    let mut content = String::new();
    // Background
    let _ = writeln!(content, "1 1 1 rg 0 0 {page_w:.2} {page_h:.2} re f");
    // Title
    let title_y = page_h - margin - 20.0;
    let _ = writeln!(
        content,
        "0.07 0.09 0.15 rg BT /F2 18 Tf {margin:.2} {title_y:.2} Td ({}) Tj ET",
        escape_pdf_text(palette_name)
    );
    let sub_y = title_y - 16.0;
    let _ = writeln!(
        content,
        "0.39 0.45 0.55 rg BT /F1 10 Tf {margin:.2} {sub_y:.2} Td (Eye Dropper Cam - {} swatch) Tj ET",
        entries.len()
    );

    let mut y = page_h - margin - header_h;
    for entry in entries {
        let (r, g, b) = entry.color.rgb.normalized();
        let rect_y = y - 48.0;
        let swatch_size = 48.0;
        // Swatch fill + subtle border
        let _ = writeln!(
            content,
            "{r:.4} {g:.4} {b:.4} rg {margin:.2} {rect_y:.2} {swatch_size:.2} {swatch_size:.2} re f"
        );
        let _ = writeln!(
            content,
            "0.82 0.85 0.88 RG 0.75 w {margin:.2} {rect_y:.2} {swatch_size:.2} {swatch_size:.2} re S"
        );

        let text_x = margin + swatch_size + 16.0;
        let line1_y = rect_y + 32.0;
        let line2_y = rect_y + 16.0;
        let line3_y = rect_y + 3.0;

        let _ = writeln!(
            content,
            "0.07 0.09 0.15 rg BT /F2 12 Tf {text_x:.2} {line1_y:.2} Td ({}   {}) Tj ET",
            escape_pdf_text(&entry.name),
            entry.color.hex
        );
        let rgb_line = format!(
            "RGB({}, {}, {})   CMYK({:.1}%, {:.1}%, {:.1}%, {:.1}%)",
            entry.color.rgb.red,
            entry.color.rgb.green,
            entry.color.rgb.blue,
            entry.color.cmyk.cyan,
            entry.color.cmyk.magenta,
            entry.color.cmyk.yellow,
            entry.color.cmyk.black,
        );
        let _ = writeln!(
            content,
            "0.28 0.33 0.41 rg BT /F1 9.5 Tf {text_x:.2} {line2_y:.2} Td ({}) Tj ET",
            escape_pdf_text(&rgb_line)
        );
        let hsl_line = format!(
            "HSL({:.1} deg, {:.1}%, {:.1}%)   LAB({:.1}, {:.1}, {:.1})",
            entry.color.hsl.hue,
            entry.color.hsl.saturation,
            entry.color.hsl.lightness,
            entry.color.lab.lightness,
            entry.color.lab.a,
            entry.color.lab.b,
        );
        let _ = writeln!(
            content,
            "0.39 0.45 0.55 rg BT /F1 9.5 Tf {text_x:.2} {line3_y:.2} Td ({}) Tj ET",
            escape_pdf_text(&hsl_line)
        );

        y -= row_h;
    }

    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.2} {page_h:.2}] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_string(),
        format!(
            "<< /Length {} >>\nstream\n{}endstream",
            content.len(),
            content
        ),
    ];

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0usize);
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let obj_str = format!("{} 0 obj\n{body}\nendobj\n", idx + 1);
        pdf.extend_from_slice(obj_str.as_bytes());
    }

    let xref_offset = pdf.len();
    let xref_header = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    pdf.extend_from_slice(xref_header.as_bytes());
    for offset in &offsets[1..] {
        let line = format!("{offset:010} 00000 n \n");
        pdf.extend_from_slice(line.as_bytes());
    }

    let trailer = format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    );
    pdf.extend_from_slice(trailer.as_bytes());
    pdf
}

fn escape_pdf_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

/// `.clr` — Apple Color List (`NSKeyedArchiver` XML plist for macOS Color Picker).
fn export_clr(entries: &[NamedColor<'_>]) -> Vec<u8> {
    let list_class_uid = 2 + entries.len();
    let color_class_uid = list_class_uid + 1;

    let mut xml = String::new();
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>$archiver</key>\n\
         \t<string>NSKeyedArchiver</string>\n\
         \t<key>$top</key>\n\
         \t<dict>\n\
         \t\t<key>root</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>CF$UID</key>\n\
         \t\t\t<integer>1</integer>\n\
         \t\t</dict>\n\
         \t</dict>\n\
         \t<key>$objects</key>\n\
         \t<array>\n\
         \t\t<string>$null</string>\n\
         \t\t<dict>\n\
         \t\t\t<key>$class</key>\n\
         \t\t\t<dict>\n\
         \t\t\t\t<key>CF$UID</key>\n\
         \t\t\t\t<integer>",
    );
    let _ = writeln!(xml, "{list_class_uid}</integer>\n\t\t\t</dict>");

    for (idx, entry) in entries.iter().enumerate() {
        let uid = 2 + idx;
        let _ = writeln!(
            xml,
            "\t\t\t<key>{}</key>\n\t\t\t<dict>\n\t\t\t\t<key>CF$UID</key>\n\t\t\t\t<integer>{uid}</integer>\n\t\t\t</dict>",
            escape_xml(&entry.name)
        );
    }
    xml.push_str("\t\t</dict>\n");

    for entry in entries {
        let (r, g, b) = entry.color.rgb.normalized();
        let ns_rgb = format!("{r:.6} {g:.6} {b:.6}\0");
        let b64 = base64_encode(ns_rgb.as_bytes());
        let _ = write!(
            xml,
            "\t\t<dict>\n\
             \t\t\t<key>$class</key>\n\
             \t\t\t<dict>\n\
             \t\t\t\t<key>CF$UID</key>\n\
             \t\t\t\t<integer>{color_class_uid}</integer>\n\
             \t\t\t</dict>\n\
             \t\t\t<key>NSColorSpace</key>\n\
             \t\t\t<integer>1</integer>\n\
             \t\t\t<key>NSRGB</key>\n\
             \t\t\t<data>{b64}</data>\n\
             \t\t</dict>\n"
        );
    }

    xml.push_str(
        "\t\t<dict>\n\
         \t\t\t<key>$classes</key>\n\
         \t\t\t<array>\n\
         \t\t\t\t<string>NSColorList</string>\n\
         \t\t\t\t<string>NSObject</string>\n\
         \t\t\t</array>\n\
         \t\t\t<key>$classname</key>\n\
         \t\t\t<string>NSColorList</string>\n\
         \t\t</dict>\n\
         \t\t<dict>\n\
         \t\t\t<key>$classes</key>\n\
         \t\t\t<array>\n\
         \t\t\t\t<string>NSColor</string>\n\
         \t\t\t\t<string>NSObject</string>\n\
         \t\t\t</array>\n\
         \t\t\t<key>$classname</key>\n\
         \t\t\t<string>NSColor</string>\n\
         \t\t</dict>\n\
         \t</array>\n\
         \t<key>$version</key>\n\
         \t<integer>100000</integer>\n\
         </dict>\n\
         </plist>\n",
    );

    xml.into_bytes()
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// `.css` — CSS Custom Properties (`:root` variables).
fn export_css(palette_name: &str, entries: &[NamedColor<'_>]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "/* {} - Eye Dropper Cam */\n:root {{", palette_name);
    for entry in entries {
        let slug = slugify(&entry.name);
        let c = entry.color;
        let _ = writeln!(
            out,
            "  --color-{slug}: {}; /* rgb({}, {}, {}) | hsl({:.0}deg {:.0}% {:.0}%) */",
            c.hex, c.rgb.red, c.rgb.green, c.rgb.blue, c.hsl.hue, c.hsl.saturation, c.hsl.lightness
        );
    }
    out.push_str("}\n");
    out
}

fn slugify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "color".to_string()
    } else {
        out
    }
}

/// `.json` — Structured JSON design tokens.
fn export_json(palette_name: &str, entries: &[NamedColor<'_>]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{{\n  \"palette\": \"{}\",\n  \"colors\": [",
        escape_json(palette_name)
    );
    for (idx, entry) in entries.iter().enumerate() {
        let c = entry.color;
        let comma = if idx + 1 < entries.len() { "," } else { "" };
        let _ = writeln!(
            out,
            "    {{\n\
             \t\"name\": \"{}\",\n\
             \t\"hex\": \"{}\",\n\
             \t\"rgb\": {{ \"r\": {}, \"g\": {}, \"b\": {} }},\n\
             \t\"cmyk\": {{ \"c\": {:.1}, \"m\": {:.1}, \"y\": {:.1}, \"k\": {:.1} }},\n\
             \t\"hsl\": {{ \"h\": {:.1}, \"s\": {:.1}, \"l\": {:.1} }},\n\
             \t\"lab\": {{ \"l\": {:.1}, \"a\": {:.1}, \"b\": {:.1} }}\n\
             }}{comma}",
            escape_json(&entry.name),
            c.hex,
            c.rgb.red,
            c.rgb.green,
            c.rgb.blue,
            c.cmyk.cyan,
            c.cmyk.magenta,
            c.cmyk.yellow,
            c.cmyk.black,
            c.hsl.hue,
            c.hsl.saturation,
            c.hsl.lightness,
            c.lab.lightness,
            c.lab.a,
            c.lab.b,
        );
    }
    out.push_str("  ]\n}\n");
    out.replace('\t', "      ")
}

fn escape_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// `.txt` — Clean plain text color list.
fn export_txt(palette_name: &str, entries: &[NamedColor<'_>]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{palette_name} (Eye Dropper Cam)");
    let _ = writeln!(out, "{}", "=".repeat(palette_name.len() + 18));
    out.push('\n');

    for entry in entries {
        let c = entry.color;
        let _ = writeln!(out, "{} — {}", entry.name, c.hex);
        let _ = writeln!(
            out,
            "  RGB : {}, {}, {}",
            c.rgb.red, c.rgb.green, c.rgb.blue
        );
        let _ = writeln!(
            out,
            "  CMYK: {:.1}%, {:.1}%, {:.1}%, {:.1}%",
            c.cmyk.cyan, c.cmyk.magenta, c.cmyk.yellow, c.cmyk.black
        );
        let _ = writeln!(
            out,
            "  HSL : {:.1}°, {:.1}%, {:.1}%",
            c.hsl.hue, c.hsl.saturation, c.hsl.lightness
        );
        let _ = writeln!(
            out,
            "  LAB : {:.1}, {:.1}, {:.1}",
            c.lab.lightness, c.lab.a, c.lab.b
        );
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgb;

    fn sample_palette() -> Vec<ColorMapping> {
        vec![
            ColorMapping::from_rgb(Rgb::new(201, 30, 30)),
            ColorMapping::from_rgb(Rgb::new(25, 103, 210)),
            ColorMapping::from_rgb(Rgb::new(47, 116, 39)),
            ColorMapping::from_rgb(Rgb::new(197, 209, 34)),
        ]
    }

    #[test]
    fn ase_has_valid_header_and_blocks() {
        let palette = sample_palette();
        let bytes = export_palette("Demo", &palette, ExportFormat::Ase);
        assert_eq!(&bytes[0..4], b"ASEF");
        assert_eq!(u16::from_be_bytes([bytes[4], bytes[5]]), 1);
        assert_eq!(u16::from_be_bytes([bytes[6], bytes[7]]), 0);
        assert_eq!(
            u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            4
        );
        assert_eq!(u16::from_be_bytes([bytes[12], bytes[13]]), 0x0001);
        assert!(bytes.windows(4).any(|w| w == b"RGB "));
    }

    #[test]
    fn aco_contains_v1_and_v2_sections() {
        let palette = vec![ColorMapping::from_rgb(Rgb::new(255, 0, 128))];
        let bytes = export_palette("Demo", &palette, ExportFormat::Aco);
        // v1 header (4) + 1 color (10) = 14 bytes before v2 header
        assert_eq!(u16::from_be_bytes([bytes[0], bytes[1]]), 1);
        assert_eq!(u16::from_be_bytes([bytes[2], bytes[3]]), 1);
        assert_eq!(u16::from_be_bytes([bytes[4], bytes[5]]), 0); // RGB
        assert_eq!(u16::from_be_bytes([bytes[6], bytes[7]]), 65535);
        assert_eq!(u16::from_be_bytes([bytes[8], bytes[9]]), 0);
        assert_eq!(u16::from_be_bytes([bytes[10], bytes[11]]), 128 * 257);
        assert_eq!(u16::from_be_bytes([bytes[14], bytes[15]]), 2); // v2
        assert_eq!(u16::from_be_bytes([bytes[16], bytes[17]]), 1);
    }

    #[test]
    fn ai_is_valid_pdf_compatible_document() {
        let bytes = export_palette("My Palette", &sample_palette(), ExportFormat::Ai);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("xref"));
        assert!(text.contains("startxref"));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(text.contains("#2F7427"));
    }

    #[test]
    fn clr_is_valid_nskeyedarchiver_plist() {
        let bytes = export_palette("Demo", &sample_palette(), ExportFormat::Clr);
        let text = String::from_utf8(bytes).expect("valid utf8");
        assert!(text.contains("NSKeyedArchiver"));
        assert!(text.contains("NSColorList"));
        assert!(text.contains("NSColorSpace"));
        assert!(text.contains("NSRGB"));
        assert!(text.contains("CF$UID"));
        assert!(text.contains("Forest Green"));
    }

    #[test]
    fn css_json_txt_include_expected_values() {
        let palette = sample_palette();
        let css = String::from_utf8(export_palette("Demo", &palette, ExportFormat::Css)).unwrap();
        assert!(css.contains(":root {"));
        assert!(css.contains("--color-forest-green: #2F7427;"));

        let json = String::from_utf8(export_palette("Demo", &palette, ExportFormat::Json)).unwrap();
        assert!(json.contains("\"hex\": \"#2F7427\""));
        assert!(json.contains("\"name\": \"Forest Green\""));

        let txt = String::from_utf8(export_palette("Demo", &palette, ExportFormat::Txt)).unwrap();
        assert!(txt.contains("Forest Green — #2F7427"));
        assert!(txt.contains("RGB : 47, 116, 39"));
    }

    #[test]
    fn deduplicates_identical_color_names() {
        let palette = vec![
            ColorMapping::from_rgb(Rgb::new(47, 116, 39)),
            ColorMapping::from_rgb(Rgb::new(48, 117, 40)),
        ];
        let css = String::from_utf8(export_palette("Demo", &palette, ExportFormat::Css)).unwrap();
        assert!(css.contains("--color-forest-green:"));
        assert!(css.contains("--color-forest-green-2:"));
    }
}
