//! Windows-1252 text helpers shared by the client data format modules.
//!
//! The original 0.0.28 client reads its EDF and EHF files through Borland's
//! `TStringList::LoadFromFile`, which treats bytes as the system ANSI code page
//! (Windows-1252 on the English release) and splits lines on CRLF
//! (eo-verity client/game/Ctrl_credits.cpp:70-100, Ctrl_help.cpp:112-120).
//!
//! The game data files (pubs, EDF/EHF and config) are Windows-1252 too. The
//! five undefined bytes 0x81, 0x8D, 0x8F, 0x90 and 0x9D map to their C1
//! control code points and back, so decoding/encoding is a bijection over all
//! 256 byte values.

/// Windows-1252 code points for bytes 0x80..=0x9F. Undefined bytes keep their
/// control code point so that decoding is a bijection over all 256 bytes.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TextError {
    #[error("byte at offset {offset:#x} is not Windows-1252: U+{code:04X}")]
    Unencodable { offset: usize, code: u32 },
    #[error("bare line feed at offset {offset:#x} (expected CRLF)")]
    BareLf { offset: usize },
    #[error("bare carriage return at offset {offset:#x} (expected CRLF)")]
    BareCr { offset: usize },
}

/// Decodes Windows-1252 bytes into a string. Every byte has a mapping.
pub fn decode_cp1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if (0x80..=0x9F).contains(&byte) {
            out.push(CP1252_HIGH[usize::from(byte - 0x80)]);
        } else {
            out.push(char::from(byte));
        }
    }
    out
}

/// Encodes a string as Windows-1252 bytes. Characters outside the code page are
/// rejected with the byte offset in the UTF-8 input.
pub fn encode_cp1252(text: &str) -> Result<Vec<u8>, TextError> {
    let mut out = Vec::with_capacity(text.len());
    for (offset, ch) in text.char_indices() {
        let code = u32::from(ch);
        if let Some(position) = CP1252_HIGH.iter().position(|&c| c == ch) {
            out.push(0x80 + position as u8);
        } else if code <= 0xFF {
            out.push(code as u8);
        } else {
            return Err(TextError::Unencodable { offset, code });
        }
    }
    Ok(out)
}

/// Returns the first character in `text` that Windows-1252 cannot encode.
///
/// The EDF and EHF files are read by Borland `TStringList::LoadFromFile`,
/// which uses the system ANSI code page (Windows-1252 on the English client;
/// eo-verity client/game-0.3.29k/Ctrl_credits.cpp:70-100,
/// Ctrl_help.cpp:112-120, Stringunit.cpp:46-120). The EDF scramblers are a
/// byte transform on top of that text, not a different character set.
pub fn cp1252_unencodable(text: &str) -> Option<char> {
    text.chars().find(|&ch| {
        let code = u32::from(ch);
        code > 0xFF && !CP1252_HIGH.contains(&ch)
    })
}

/// Splits bytes on CRLF. Lone CR or LF bytes are rejected so that re-encoding
/// cannot silently normalise a file. `trailing` records whether the input ended
/// with CRLF; a final empty line is not pushed for that terminator.
pub fn split_crlf(data: &[u8]) -> Result<(Vec<&[u8]>, bool), TextError> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let mut last_was_separator = false;
    while index < data.len() {
        match data[index] {
            b'\r' => {
                if index + 1 >= data.len() || data[index + 1] != b'\n' {
                    return Err(TextError::BareCr { offset: index });
                }
                lines.push(&data[start..index]);
                index += 2;
                start = index;
                last_was_separator = true;
            }
            b'\n' => return Err(TextError::BareLf { offset: index }),
            _ => {
                index += 1;
                last_was_separator = false;
            }
        }
    }
    if !last_was_separator {
        lines.push(&data[start..]);
    }
    Ok((lines, last_was_separator))
}

/// Joins lines with CRLF, adding a trailing CRLF when `trailing` is true.
pub fn join_crlf(lines: &[Vec<u8>], trailing: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(line);
    }
    if trailing {
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp1252_is_a_bijection_over_all_bytes() {
        let all: Vec<u8> = (0..=255).collect();
        let text = decode_cp1252(&all);
        assert_eq!(encode_cp1252(&text).expect("all bytes encode"), all);
        // The five undefined CP1252 bytes map to their C1 code points.
        for byte in [0x81, 0x8D, 0x8F, 0x90, 0x9D] {
            assert_eq!(
                decode_cp1252(&[byte]).chars().next(),
                Some(char::from(byte))
            );
        }
    }

    #[test]
    fn cp1252_rejects_characters_outside_the_code_page() {
        assert!(matches!(
            encode_cp1252("€\u{0100}"),
            Err(TextError::Unencodable { .. })
        ));
        assert_eq!(cp1252_unencodable("café €"), None);
        assert_eq!(cp1252_unencodable("café 世界"), Some('世'));
    }
}
