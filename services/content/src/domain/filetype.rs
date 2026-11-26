//! What a file really is, from the first bytes, compared with what its name says.
//! Nothing here opens or parses a file: it reads signatures only.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Pdf,
    Word,
    Image,
    Audio,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "word",
            Self::Image => "image",
            Self::Audio => "audio",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pdf" => Some(Self::Pdf),
            "word" => Some(Self::Word),
            "image" => Some(Self::Image),
            "audio" => Some(Self::Audio),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Docx,
    Png,
    Jpeg,
    Webp,
    Mp3,
    Wav,
    M4a,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::M4a => "m4a",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [
            Self::Pdf,
            Self::Docx,
            Self::Png,
            Self::Jpeg,
            Self::Webp,
            Self::Mp3,
            Self::Wav,
            Self::M4a,
        ]
        .into_iter()
        .find(|format| format.as_str() == text)
    }

    pub fn kind(self) -> Kind {
        match self {
            Self::Pdf => Kind::Pdf,
            Self::Docx => Kind::Word,
            Self::Png | Self::Jpeg | Self::Webp => Kind::Image,
            Self::Mp3 | Self::Wav | Self::M4a => Kind::Audio,
        }
    }
}

/// The kind a file name claims by its extension and the formats its bytes may have. `None` for
/// an extension that is not accepted (an old `.doc` included).
pub fn allowed_for(extension: &str) -> Option<(Kind, &'static [Format])> {
    match extension.to_ascii_lowercase().as_str() {
        "pdf" => Some((Kind::Pdf, &[Format::Pdf])),
        "docx" => Some((Kind::Word, &[Format::Docx])),
        "png" => Some((Kind::Image, &[Format::Png])),
        "jpg" | "jpeg" => Some((Kind::Image, &[Format::Jpeg])),
        "webp" => Some((Kind::Image, &[Format::Webp])),
        "mp3" => Some((Kind::Audio, &[Format::Mp3])),
        "wav" => Some((Kind::Audio, &[Format::Wav])),
        "m4a" => Some((Kind::Audio, &[Format::M4a])),
        _ => None,
    }
}

/// The extension of a file name, without the dot; empty when there is none.
pub fn extension_of(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension,
        _ => "",
    }
}

const DOCX_FIRST_ENTRY: &[u8] = b"[Content_Types].xml";

fn is_docx(head: &[u8]) -> bool {
    const LOCAL_HEADER: usize = 30;
    if head.len() < LOCAL_HEADER || &head[..4] != b"PK\x03\x04" {
        return false;
    }
    let name_length = usize::from(u16::from_le_bytes([head[26], head[27]]));
    head.get(LOCAL_HEADER..LOCAL_HEADER + name_length) == Some(DOCX_FIRST_ENTRY)
}

fn is_mp3(head: &[u8]) -> bool {
    if head.starts_with(b"ID3") {
        return true;
    }
    // An MPEG audio frame: 11 bits of sync, a version and a layer that are not reserved.
    head.len() >= 2
        && head[0] == 0xFF
        && head[1] & 0xE0 == 0xE0
        && head[1] & 0x18 != 0x08
        && head[1] & 0x06 != 0x00
}

/// The format of a file from its first bytes, `None` when it is none of the accepted ones.
pub fn detect(head: &[u8]) -> Option<Format> {
    if head.starts_with(b"%PDF-") {
        return Some(Format::Pdf);
    }
    if is_docx(head) {
        return Some(Format::Docx);
    }
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(Format::Png);
    }
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Format::Jpeg);
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" {
        match &head[8..12] {
            b"WEBP" => return Some(Format::Webp),
            b"WAVE" => return Some(Format::Wav),
            _ => return None,
        }
    }
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return Some(Format::M4a);
    }
    if is_mp3(head) {
        return Some(Format::Mp3);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn riff(tag: &[u8; 4]) -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&[0x24, 0, 0, 0]);
        bytes.extend_from_slice(tag);
        bytes.extend_from_slice(b"fmt ");
        bytes
    }

    fn zip_with_first_entry(name: &[u8]) -> Vec<u8> {
        let mut bytes = b"PK\x03\x04".to_vec();
        bytes.extend_from_slice(&[0x14, 0, 0, 0, 8, 0]);
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&u16::try_from(name.len()).unwrap_or(0).to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(name);
        bytes
    }

    #[test]
    fn f01_r29_filetype_detect_accepts_each_format_and_refuses_the_rest() {
        let mut m4a = vec![0, 0, 0, 0x20];
        m4a.extend_from_slice(b"ftypM4A ");
        let cases: Vec<(&str, Vec<u8>, Option<Format>)> = vec![
            ("pdf", b"%PDF-1.7\n".to_vec(), Some(Format::Pdf)),
            (
                "docx",
                zip_with_first_entry(b"[Content_Types].xml"),
                Some(Format::Docx),
            ),
            (
                "png",
                vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0],
                Some(Format::Png),
            ),
            ("jpeg", vec![0xFF, 0xD8, 0xFF, 0xE0], Some(Format::Jpeg)),
            ("webp", riff(b"WEBP"), Some(Format::Webp)),
            ("wav", riff(b"WAVE"), Some(Format::Wav)),
            ("mp3 id3", b"ID3\x04\x00".to_vec(), Some(Format::Mp3)),
            ("mp3 frame", vec![0xFF, 0xFB, 0x90, 0x00], Some(Format::Mp3)),
            ("m4a", m4a, Some(Format::M4a)),
            ("empty", Vec::new(), None),
            ("three bytes", vec![1, 2, 3], None),
            (
                "zip that is not a docx",
                zip_with_first_entry(b"hello.txt"),
                None,
            ),
            ("plain zip header only", b"PK\x03\x04".to_vec(), None),
            ("riff of another kind", riff(b"AVI "), None),
            ("aac frame is not mp3", vec![0xFF, 0xF1, 0x50, 0x80], None),
            ("text", b"hello world, this is text".to_vec(), None),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(detect(&bytes), expected, "{name}");
        }
    }

    #[test]
    fn f01_r29_extensions_map_to_a_kind_and_old_formats_are_refused() {
        let accepted = [
            ("pdf", Kind::Pdf, Format::Pdf),
            ("DOCX", Kind::Word, Format::Docx),
            ("png", Kind::Image, Format::Png),
            ("jpg", Kind::Image, Format::Jpeg),
            ("JPEG", Kind::Image, Format::Jpeg),
            ("webp", Kind::Image, Format::Webp),
            ("mp3", Kind::Audio, Format::Mp3),
            ("wav", Kind::Audio, Format::Wav),
            ("m4a", Kind::Audio, Format::M4a),
        ];
        for (extension, kind, format) in accepted {
            assert_eq!(allowed_for(extension), Some((kind, &[format][..])));
            assert_eq!(format.kind(), kind);
            assert_eq!(Format::parse(format.as_str()), Some(format));
        }
        for refused in ["doc", "exe", "zip", "txt", ""] {
            assert_eq!(allowed_for(refused), None, "{refused}");
        }
        assert_eq!(extension_of("a.mp3"), "mp3");
        assert_eq!(extension_of("a.tar.gz"), "gz");
        assert_eq!(extension_of("noextension"), "");
        assert_eq!(extension_of(".mp3"), "");
    }

    #[test]
    fn an_mp3_that_is_a_pdf_or_a_wav_does_not_match_its_name() {
        let (_, allowed) = allowed_for("mp3").unwrap_or((Kind::Audio, &[]));
        for bytes in [b"%PDF-1.4".to_vec(), riff(b"WAVE")] {
            let real = detect(&bytes);
            assert!(real.is_some_and(|format| !allowed.contains(&format)));
        }
    }
}
