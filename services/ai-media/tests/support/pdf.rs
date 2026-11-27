//! A tiny PDF writer for tests: pages with Helvetica text and black rectangles, a MediaBox, a
//! page rotation. No fixture file, no book, no real person's page.

use std::fmt::Write as _;

#[derive(Debug, Clone)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub rotate: u32,
    ops: String,
}

impl Page {
    pub fn a4() -> Self {
        Self::sized(595.0, 842.0)
    }

    pub fn sized(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            rotate: 0,
            ops: String::new(),
        }
    }

    #[must_use]
    pub fn rotated(mut self, degrees: u32) -> Self {
        self.rotate = degrees;
        self
    }

    /// Text at a position (points from the lower left corner).
    #[must_use]
    pub fn text(mut self, x: f64, y: f64, size: f64, text: &str) -> Self {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let _ = writeln!(self.ops, "BT /F1 {size} Tf {x} {y} Td ({escaped}) Tj ET");
        self
    }

    /// Lines of body text in the middle of the page.
    #[must_use]
    pub fn body(mut self, lines: &[&str]) -> Self {
        let mut y = self.height - 120.0;
        for line in lines {
            self = self.text(72.0, y, 12.0, line);
            y -= 18.0;
        }
        self
    }

    /// A printed page number centred in the bottom margin.
    #[must_use]
    pub fn number_at_bottom(self, number: &str) -> Self {
        let x = self.width / 2.0 - 8.0;
        self.text(x, 36.0, 18.0, number)
    }

    #[must_use]
    pub fn rect(mut self, x: f64, y: f64, w: f64, h: f64) -> Self {
        let _ = writeln!(self.ops, "{x} {y} {w} {h} re f");
        self
    }

    /// A line of the content stream that no viewer shows (a comment).
    #[must_use]
    pub fn comment(mut self, text: &str) -> Self {
        let _ = writeln!(self.ops, "% {text}");
        self
    }

    /// A QR code drawn with black rectangles on a white quiet zone; the lower left corner of the
    /// code is at (`x`, `y`) and each module is `module` points. Returns the page and the size of
    /// the code in points.
    #[must_use]
    pub fn qr(mut self, data: &str, x: f64, y: f64, module: f64) -> (Self, f64) {
        let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
            return (self, 0.0);
        };
        let width = code.width();
        let colors = code.to_colors();
        let side = module * width as f64;
        let quiet = module * 4.0;
        let _ = writeln!(
            self.ops,
            "1 1 1 rg {} {} {} {} re f 0 0 0 rg",
            x - quiet,
            y - quiet,
            side + 2.0 * quiet,
            side + 2.0 * quiet
        );
        for row in 0..width {
            for column in 0..width {
                if colors[row * width + column] == qrcode::Color::Dark {
                    let _ = writeln!(
                        self.ops,
                        "{} {} {} {} re f",
                        x + column as f64 * module,
                        y + (width - 1 - row) as f64 * module,
                        module,
                        module
                    );
                }
            }
        }
        (self, side)
    }
}

/// The bytes of a PDF with these pages. With `encrypted`, the trailer names an `/Encrypt`
/// dictionary.
pub fn build(pages: &[Page], encrypted: bool) -> Vec<u8> {
    let count = pages.len();
    let mut objects: Vec<String> = Vec::with_capacity(3 + 2 * count);
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".to_owned());
    let kids: String = (0..count)
        .map(|i| format!("{} 0 R", 4 + 2 * i))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>"));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned());
    for (i, page) in pages.iter().enumerate() {
        let content_id = 5 + 2 * i;
        let rotate = if page.rotate == 0 {
            String::new()
        } else {
            format!(" /Rotate {}", page.rotate)
        };
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}]{rotate} \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>",
            page.width, page.height
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            page.ops.len(),
            page.ops
        ));
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let mut next_id = objects.len() + 1;
    let mut encrypt = String::new();
    if encrypted {
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{next_id} 0 obj\n<< /Filter /Standard /V 1 /R 2 /O (0123456789abcdef0123456789abcdef) \
                 /U (0123456789abcdef0123456789abcdef) /P -4 >>\nendobj\n"
            )
            .as_bytes(),
        );
        encrypt = format!(
            " /Encrypt {next_id} 0 R /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]"
        );
        next_id += 1;
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {next_id}\n0000000000 65535 f \n");
    for offset in &offsets {
        let _ = writeln!(table, "{offset:010} 00000 n ");
    }
    out.extend_from_slice(table.as_bytes());
    out.extend_from_slice(
        format!("trailer\n<< /Size {next_id} /Root 1 0 R{encrypt} >>\nstartxref\n{xref}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

/// A PDF with `count` pages, each a different body line, and no number.
pub fn plain(count: usize) -> Vec<u8> {
    let pages: Vec<Page> = (0..count)
        .map(|i| Page::a4().body(&[&format!("Plain page {i}")]))
        .collect();
    build(&pages, false)
}

/// The standard antivirus test string, built from two pieces so no scanner quarantines this file.
pub fn eicar() -> String {
    let head = r"X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR";
    let tail = "-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";
    format!("{head}{tail}")
}
