//! The 0.0.28 client's EDF data files (`data/datNNN.edf`).
//!
//! Sources:
//! - File numbers: eo-verity client/game/Datafile.h:5-18.
//! - dat001 (credits) and dat002 (credit check) are read as plain TStringList
//!   text: client/game/Ctrl_credits.cpp:59-100 and 141-180.
//! - dat003 (word filter) is one scrambled byte stream (divisor 26), split on
//!   `:`: client/game/Packetcontrols.cpp:51-83, 625-665.
//! - dat004 (song names) and dat005..dat012 (dialog/UI texts for English,
//!   Dutch, Swedish and Portuguese) are TStringList lines, each line
//!   unscrambled with divisor 7: client/game/Stringunit.cpp:47-120, 229-264.
//!
//! The scrambler is the inverse of `UnscrambleString` in Stringunit.cpp and is
//! identical to `ScrambleBytes` in Packetcontrols.cpp:522-571.

use std::collections::VecDeque;

use crate::text::{TextError, decode_cp1252, encode_cp1252, join_crlf, split_crlf};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EdfError {
    #[error("unknown EDF file `{0}` (expected dat001.edf .. dat012.edf)")]
    UnknownFile(String),
    #[error("scrambler divisor must be non-zero")]
    ZeroDivisor,
    #[error(transparent)]
    Text(#[from] TextError),
}

/// How the bytes of an EDF file are transformed before/after being lines of
/// text. The type lives in the project schema so `schema/strings.toml` can
/// declare each table's encoding; formats re-exports it under its historical
/// name.
pub use eostudio_core::schema::StringEncoding as EdfEncoding;

/// Field 2 of the credits check file. eo-verity
/// (`client/game/Ctrl_credits.cpp:141-160`) documents it as not read by the
/// verifier; the shipped `dat002.edf` carries the constant `145`.
pub const CREDITS_CHECK_FIELD2: i64 = 145;

/// Generates the `data/dat002.edf` text for the given raw `dat001.edf` bytes.
///
/// Source: eo-verity `client/game/Ctrl_credits.cpp:141-214`
/// (`VerifyCredits`):
/// - field 1 = file size x 3013 - 11;
/// - field 2 is not read (original value `145`);
/// - field 3 = count of the letters a, A, e, E, o, O in the file;
/// - field 4 = file size x 21.
///
/// The game checks the fields with integer arithmetic:
/// `(size + 11) / 3013 == file_size`, `vowels == count`, `check / 21 == size`.
pub fn credits_check_text(credits_edf: &[u8]) -> String {
    let size = credits_edf.len() as i64;
    let aeo = credits_edf
        .iter()
        .filter(|byte| matches!(byte, b'a' | b'A' | b'e' | b'E' | b'o' | b'O'))
        .count() as i64;
    format!(
        "DAT001.ID{{{}:{}:{}:{}}}",
        size * 3013 - 11,
        CREDITS_CHECK_FIELD2,
        aeo,
        size * 21
    )
}

/// Generates the raw bytes of the derived credits check file from the raw
/// `dat001.edf` bytes (plain Windows-1252, no trailing newline).
pub fn credits_check_bytes(credits_edf: &[u8]) -> Result<Vec<u8>, EdfError> {
    let text = credits_check_text(credits_edf);
    let lines = vec![text];
    let file = EdfFile {
        encoding: EdfEncoding::Plain,
        lines,
        trailing_newline: false,
    };
    file.encode()
}

/// A decoded EDF text file. `lines` does not include CRLF terminators;
/// `trailing_newline` says whether the file ends with one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdfFile {
    pub encoding: EdfEncoding,
    pub lines: Vec<String>,
    pub trailing_newline: bool,
}

impl EdfFile {
    /// Decodes bytes according to the file's encoding.
    pub fn decode(encoding: EdfEncoding, bytes: &[u8]) -> Result<Self, EdfError> {
        match encoding {
            EdfEncoding::Plain => {
                let (raw_lines, trailing_newline) = split_crlf(bytes)?;
                let lines = raw_lines.iter().map(|line| decode_cp1252(line)).collect();
                Ok(Self {
                    encoding,
                    lines,
                    trailing_newline,
                })
            }
            EdfEncoding::LineScramble(divisor) => {
                let (raw_lines, trailing_newline) = split_crlf(bytes)?;
                let mut lines = Vec::with_capacity(raw_lines.len());
                for line in raw_lines {
                    let decoded = unscramble_bytes(divisor, line)?;
                    lines.push(decode_cp1252(&decoded));
                }
                Ok(Self {
                    encoding,
                    lines,
                    trailing_newline,
                })
            }
            EdfEncoding::WholeFileScramble(divisor) => {
                let decoded = unscramble_bytes(divisor, bytes)?;
                let (raw_lines, trailing_newline) = split_crlf(&decoded)?;
                let lines = raw_lines.iter().map(|line| decode_cp1252(line)).collect();
                Ok(Self {
                    encoding,
                    lines,
                    trailing_newline,
                })
            }
        }
    }

    /// Encodes the file back to bytes, preserving CRLF layout and trailing newline.
    pub fn encode(&self) -> Result<Vec<u8>, EdfError> {
        let mut encoded_lines = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            let bytes = encode_cp1252(line)?;
            let bytes = match self.encoding {
                EdfEncoding::LineScramble(divisor) => scramble_bytes(divisor, &bytes)?,
                EdfEncoding::Plain | EdfEncoding::WholeFileScramble(_) => bytes,
            };
            encoded_lines.push(bytes);
        }
        let joined = join_crlf(&encoded_lines, self.trailing_newline);
        match self.encoding {
            EdfEncoding::WholeFileScramble(divisor) => scramble_bytes(divisor, &joined),
            EdfEncoding::Plain | EdfEncoding::LineScramble(_) => Ok(joined),
        }
    }
}

/// Returns the encoding of the numbered client data file (`dat001.edf`, ...).
///
/// dat001 and dat002 are plain; dat003 is the whole-file word filter with
/// divisor 26; dat004..dat012 are line-scrambled with divisor 7. dat013 is the
/// captcha file (Datafile.h:18) and is not present in the 0.0.28 test data, so
/// it is left unmapped.
pub fn encoding_for_file(name: &str) -> Option<EdfEncoding> {
    let file_name = name.rsplit(['/', '\\']).next()?;
    let stem = file_name.strip_prefix("dat")?.strip_suffix(".edf")?;
    if stem.len() != 3 || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u32 = stem.parse().ok()?;
    match number {
        1 | 2 => Some(EdfEncoding::Plain),
        3 => Some(EdfEncoding::WholeFileScramble(26)),
        4..=12 => Some(EdfEncoding::LineScramble(7)),
        _ => None,
    }
}

/// Decodes a named EDF file, choosing its encoding from the file number.
pub fn decode_file(name: &str, bytes: &[u8]) -> Result<EdfFile, EdfError> {
    let encoding = encoding_for_file(name).ok_or_else(|| EdfError::UnknownFile(name.to_owned()))?;
    EdfFile::decode(encoding, bytes)
}

/// Encodes a decoded EDF file back to its original bytes.
pub fn encode_file(file: &EdfFile) -> Result<Vec<u8>, EdfError> {
    file.encode()
}

/// Undoes the client's `UnscrambleString` (Stringunit.cpp:229-264 and
/// Packetcontrols.cpp:576-619): split alternately to a queue/stack, then undo
/// the runs of bytes divisible by `divisor`.
pub fn unscramble_bytes(divisor: u8, data: &[u8]) -> Result<Vec<u8>, EdfError> {
    if divisor == 0 {
        return Err(EdfError::ZeroDivisor);
    }
    let mut queue = VecDeque::with_capacity(data.len());
    let mut stack = Vec::with_capacity(data.len() / 2 + 1);
    let mut to_queue = true;
    for &byte in data {
        if to_queue {
            queue.push_back(byte);
        } else {
            stack.push(byte);
        }
        to_queue = !to_queue;
    }
    while let Some(byte) = stack.pop() {
        queue.push_back(byte);
    }

    let mut held = Vec::new();
    let mut out = Vec::with_capacity(data.len());
    while let Some(byte) = queue.pop_front() {
        if byte % divisor == 0 {
            held.push(byte);
        } else {
            while let Some(held_byte) = held.pop() {
                out.push(held_byte);
            }
            out.push(byte);
        }
    }
    while let Some(held_byte) = held.pop() {
        out.push(held_byte);
    }
    Ok(out)
}

/// The inverse of [`unscramble_bytes`], matching `ScrambleBytes`
/// (Packetcontrols.cpp:522-571): reverse the held runs, then weave front/back.
pub fn scramble_bytes(divisor: u8, data: &[u8]) -> Result<Vec<u8>, EdfError> {
    if divisor == 0 {
        return Err(EdfError::ZeroDivisor);
    }
    let mut held = Vec::new();
    let mut reordered = VecDeque::with_capacity(data.len());
    for &byte in data {
        if byte % divisor == 0 {
            held.push(byte);
        } else {
            while let Some(held_byte) = held.pop() {
                reordered.push_back(held_byte);
            }
            reordered.push_back(byte);
        }
    }
    while let Some(held_byte) = held.pop() {
        reordered.push_back(held_byte);
    }

    let mut out = Vec::with_capacity(data.len());
    while let Some(byte) = reordered.pop_front() {
        out.push(byte);
        if let Some(byte) = reordered.pop_back() {
            out.push(byte);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_data_dir() -> Option<std::path::PathBuf> {
        let path = eostudio_testdata::client()?.join("data");
        path.exists().then_some(path)
    }

    #[test]
    fn every_edf_round_trips_byte_for_byte() {
        let Some(dir) = client_data_dir() else {
            eprintln!("skipping: client test data is missing");
            return;
        };
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read data dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "edf"))
            .collect();
        files.sort();
        assert!(!files.is_empty());
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).expect("read edf");
            let decoded = decode_file(&name, &bytes)
                .unwrap_or_else(|error| panic!("{name}: decode failed: {error}"));
            let encoded = encode_file(&decoded)
                .unwrap_or_else(|error| panic!("{name}: encode failed: {error}"));
            assert_eq!(encoded, bytes, "{name} did not round-trip byte-for-byte");
        }
    }

    #[test]
    fn credits_check_matches_the_real_credits_file() {
        let Some(dir) = client_data_dir() else {
            eprintln!("skipping: client test data is missing");
            return;
        };
        let credits = std::fs::read(dir.join("dat001.edf")).expect("read dat001.edf");
        let expected = std::fs::read(dir.join("dat002.edf")).expect("read dat002.edf");
        let generated = credits_check_bytes(&credits).expect("generate credits check");
        assert_eq!(
            generated, expected,
            "generated credits check matches dat002.edf"
        );
        assert_eq!(
            credits_check_text(&credits),
            "DAT001.ID{614641:145:38:4284}"
        );
    }

    #[test]
    fn credits_check_follows_the_eo_verity_formula() {
        // Three a/e/o letters (two A/E/O and one lowercase) in 10 bytes.
        let credits = b"AAEeOo1234";
        assert_eq!(credits_check_text(credits), "DAT001.ID{30119:145:6:210}");
    }

    #[test]
    fn edf_text_is_windows_1252_like_the_client_string_list() {
        // The client reads EDF lines with Borland TStringList::LoadFromFile,
        // which decodes bytes in the system ANSI code page (Windows-1252 on the
        // English release; eo-verity client/game-0.3.29k/Stringunit.cpp:47-120).
        // The scramblers only reorder bytes, so every table uses CP1252.
        let valid = EdfFile {
            encoding: EdfEncoding::LineScramble(7),
            lines: vec!["Café € 5".to_owned()],
            trailing_newline: true,
        };
        assert!(valid.encode().is_ok());
        let invalid = EdfFile {
            encoding: EdfEncoding::LineScramble(7),
            lines: vec!["Hello 世界".to_owned()],
            trailing_newline: true,
        };
        assert!(matches!(
            invalid.encode(),
            Err(EdfError::Text(TextError::Unencodable { .. }))
        ));
    }

    #[test]
    fn scramble_and_unscramble_are_inverses() {
        let data: Vec<u8> = (0..=255).collect();
        for divisor in [7u8, 26] {
            let scrambled = scramble_bytes(divisor, &data).expect("scramble");
            let unscrambled = unscramble_bytes(divisor, &scrambled).expect("unscramble");
            assert_eq!(unscrambled, data);
        }
    }
}
