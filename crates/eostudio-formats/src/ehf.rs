//! The 0.0.28 client's help pages (`help/*.ehf`).
//!
//! Source: eo-verity client/game/Ctrl_help.cpp:112-173 (`HelpController::LoadPage`).
//! A page is a Windows-1252 CRLF text file. Each line may carry one tag in angle
//! brackets: `<title>`, `<bold>`, `<newline>`, `<normal noicon>`, `<link target>`
//! or `<link target noicon>` (the client also tolerates unknown tags such as the
//! upper-case `<Bold>` and the misspelt `noicom` present in emoticons.ehf).
//! Lines without a tag are ignored by the client but kept here for lossless
//! round-tripping.

use crate::text::{TextError, decode_cp1252, encode_cp1252, join_crlf, split_crlf};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EhfError {
    #[error(transparent)]
    Text(#[from] TextError),
}

/// A line of an EHF page, stored as the optional raw tag contents (the text
/// between `<` and `>`) and the text around it, preserving exact placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EhfLine {
    /// Text before the tag (empty for every line in the 0.0.28 test data).
    pub prefix: String,
    /// Raw tag contents, e.g. `"link buttons"` or `"normal noicon"`; `None` if the line has no tag.
    pub tag: Option<String>,
    /// Text after the tag, or the whole line when there is no tag.
    pub text: String,
}

/// A decoded EHF help page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EhfPage {
    pub lines: Vec<EhfLine>,
    pub trailing_newline: bool,
}

impl EhfLine {
    /// Splits the tag into its name and optional argument, as Ctrl_help.cpp does.
    pub fn tag_parts(&self) -> Option<(&str, Option<&str>)> {
        let tag = self.tag.as_deref()?;
        match tag.split_once(' ') {
            Some((name, rest)) => Some((name, Some(rest))),
            None => Some((tag, None)),
        }
    }

    /// True when the tag is `link` or `bold`, or when the tag argument is `noicon`.
    pub fn is_bold(&self) -> bool {
        matches!(self.tag_parts(), Some(("bold", _)))
    }

    pub fn is_title(&self) -> bool {
        matches!(self.tag_parts(), Some(("title", _)))
    }

    pub fn is_newline(&self) -> bool {
        matches!(self.tag_parts(), Some(("newline", _)))
    }

    pub fn link_target(&self) -> Option<&str> {
        match self.tag_parts() {
            Some(("link", Some(target))) => Some(target),
            Some(("link", None)) => Some(""),
            _ => None,
        }
    }

    pub fn hide_icon(&self) -> bool {
        match self.tag_parts() {
            Some((_, Some(argument))) => argument == "noicon",
            _ => false,
        }
    }

    pub fn encode(&self) -> String {
        match &self.tag {
            Some(tag) => format!("{}<{}>{}", self.prefix, tag, self.text),
            None => format!("{}{}", self.prefix, self.text),
        }
    }
}

impl EhfPage {
    /// Decodes an EHF file from Windows-1252 CRLF bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, EhfError> {
        let (raw_lines, trailing_newline) = split_crlf(bytes)?;
        let mut lines = Vec::with_capacity(raw_lines.len());
        for raw in raw_lines {
            lines.push(parse_line(&decode_cp1252(raw)));
        }
        Ok(Self {
            lines,
            trailing_newline,
        })
    }

    /// Encodes a page byte-for-byte, preserving tags and line endings.
    pub fn encode(&self) -> Result<Vec<u8>, EhfError> {
        let mut encoded_lines = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            encoded_lines.push(encode_cp1252(&line.encode())?);
        }
        Ok(join_crlf(&encoded_lines, self.trailing_newline))
    }

    /// The first title-like line's text (for summaries).
    pub fn title(&self) -> Option<&str> {
        self.lines
            .iter()
            .find(|line| line.tag.is_some() && !line.is_newline() && !line.is_title())
            .map(|line| line.text.as_str())
    }
}

pub fn parse_line(line: &str) -> EhfLine {
    let Some(open) = line.find('<') else {
        return EhfLine {
            prefix: String::new(),
            tag: None,
            text: line.to_owned(),
        };
    };
    let Some(close_relative) = line[open..].find('>') else {
        return EhfLine {
            prefix: String::new(),
            tag: None,
            text: line.to_owned(),
        };
    };
    let close = open + close_relative;
    if open > close {
        return EhfLine {
            prefix: String::new(),
            tag: None,
            text: line.to_owned(),
        };
    }
    EhfLine {
        prefix: line[..open].to_owned(),
        tag: Some(line[open + 1..close].to_owned()),
        text: line[close + 1..].to_owned(),
    }
}

/// Decodes a named EHF page.
pub fn decode_file(_name: &str, bytes: &[u8]) -> Result<EhfPage, EhfError> {
    EhfPage::decode(bytes)
}

/// Encodes a page back to bytes.
pub fn encode_file(page: &EhfPage) -> Result<Vec<u8>, EhfError> {
    page.encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_help_dir() -> Option<std::path::PathBuf> {
        let path = eostudio_testdata::client()?.join("help");
        path.exists().then_some(path)
    }

    #[test]
    fn every_ehf_round_trips_byte_for_byte() {
        let Some(dir) = client_help_dir() else {
            eprintln!("skipping: client test data is missing");
            return;
        };
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read help dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ehf"))
            .collect();
        files.sort();
        assert!(!files.is_empty());
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).expect("read ehf");
            let page = decode_file(&name, &bytes)
                .unwrap_or_else(|error| panic!("{name}: decode failed: {error}"));
            let encoded =
                encode_file(&page).unwrap_or_else(|error| panic!("{name}: encode failed: {error}"));
            assert_eq!(encoded, bytes, "{name} did not round-trip byte-for-byte");
        }
    }
}
