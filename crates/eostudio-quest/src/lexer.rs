//! Lexer for both quest dialects.
//!
//! The token stream is lossless: trivia (whitespace, line endings and `//` comments) is kept
//! with spans, and the concatenation of every token's span covers the input exactly.
//!
//! Grammar notes:
//! - EO+ follows etheos `src/eoplus/lex.cpp`: identifiers are ASCII letters, `_` or `$` first,
//!   strings take a backslash-escaped next character and do not cross a line end (except via an
//!   escaped line end), `//` comments run to the line end, numbers are decimal.
//! - The original tokenizer follows eo-verity `server/src/tools/world/Quests.cpp:946-1003`
//!   (`OriginalQuestTokens`, matching `Questengine.cpp:96-430`): words end at whitespace, `,`,
//!   `;`, `(`, `)`, `{`, `}` or a `//` comment; a quoted string ends at the next `"` or at the
//!   line end, and a string that reaches the line end is kept with the quote dropped (the real
//!   0.0.28 quest files contain four such names).
//! - Symbolic references (`@item:key`, `@npc:key`, `@npc_behavior:key`, ...) are project syntax accepted in both
//!   dialects (DESIGN.md §4.4).

use crate::ast::Dialect;
use crate::diagnostics::{Diagnostic, DiagnosticCode};
use crate::env::{RefKind, SymbolicRef, is_valid_key};
use crate::span::{LineIndex, Span};

/// A lexical token kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// Spaces, tabs and line endings.
    Whitespace,
    /// A `// ...` comment (not including the line ending).
    Comment,
    /// An identifier / word in its original spelling.
    Ident(String),
    /// A string literal; `inner_span` is the content without quotes.
    String {
        value: String,
        inner_span: Span,
        terminated_by_newline: bool,
    },
    /// A decimal integer.
    Number(i64),
    /// EO+ boolean word (`true`/`false`); the EO+ parser does not accept it as an argument.
    Bool(bool),
    /// A symbolic reference.
    Ref(SymbolicRef),
    /// Punctuation: `(`, `)`, `{`, `}`, `,`, `;`, `.`.
    Symbol(char),
    /// An operator (`==`, `!=`, `<=`, `>=`, `&&`, `||`, `+`, ...).
    Operator(String),
    /// A character or token that could not be lexed; kept for error tolerance.
    Invalid(String),
    EndOfFile,
}

impl TokenKind {
    pub fn is_trivia(&self) -> bool {
        matches!(self, Self::Whitespace | Self::Comment)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Whitespace => "whitespace",
            Self::Comment => "comment",
            Self::Ident(_) => "identifier",
            Self::String { .. } => "string",
            Self::Number(_) => "number",
            Self::Bool(_) => "boolean",
            Self::Ref(_) => "reference",
            Self::Symbol(_) => "symbol",
            Self::Operator(_) => "operator",
            Self::Invalid(_) => "invalid token",
            Self::EndOfFile => "end of file",
        }
    }

    /// Human-readable text for diagnostics.
    pub fn describe(&self, _source_text: &str) -> String {
        match self {
            Self::Ident(value) => format!("identifier '{value}'"),
            Self::String { value, .. } => format!("string \"{value}\""),
            Self::Number(value) => format!("number {value}"),
            Self::Bool(value) => format!("boolean {value}"),
            Self::Ref(reference) => format!("reference '{reference}'"),
            Self::Symbol(symbol) => format!("'{symbol}'"),
            Self::Operator(operator) => format!("operator '{operator}'"),
            Self::Invalid(value) => format!("'{value}'"),
            Self::Whitespace => "whitespace".to_owned(),
            Self::Comment => "comment".to_owned(),
            Self::EndOfFile => "end of file".to_owned(),
        }
    }
}

/// A token with its byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        self.span.text(source)
    }
}

/// The complete token stream of a source, including trivia and a final `EndOfFile` token.
#[derive(Debug, Clone)]
pub struct TokenStream {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

impl TokenStream {
    /// Reconstructs the exact source text covered by the tokens.
    pub fn reprint(&self, source: &str) -> String {
        let mut out = String::with_capacity(source.len());
        for token in &self.tokens {
            if token.kind == TokenKind::EndOfFile {
                continue;
            }
            out.push_str(token.span.text(source));
        }
        out
    }

    /// Iterates the non-trivia tokens (excluding the end-of-file token).
    pub fn significant(&self) -> impl Iterator<Item = &Token> {
        self.tokens
            .iter()
            .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::EndOfFile)
    }
}

/// Lexes `source` in `dialect`.
pub fn lex(source: &str, dialect: Dialect) -> TokenStream {
    Lexer::new(source, dialect).run()
}

struct Lexer<'a> {
    source: &'a str,
    dialect: Dialect,
    lines: LineIndex,
    offset: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str, dialect: Dialect) -> Self {
        Self {
            source,
            dialect,
            lines: LineIndex::new(source),
            offset: 0,
            tokens: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn bytes(&self) -> &'a [u8] {
        self.source.as_bytes()
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes().get(self.offset).copied()
    }

    fn peek_byte_at(&self, offset: usize) -> Option<u8> {
        self.bytes().get(offset).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.source.get(self.offset..)?.chars().next()
    }

    fn run(mut self) -> TokenStream {
        while self.offset < self.source.len() {
            self.next_token();
        }
        self.tokens.push(Token {
            kind: TokenKind::EndOfFile,
            span: Span::point(self.source.len()),
        });
        TokenStream {
            tokens: self.tokens,
            diagnostics: self.diagnostics,
        }
    }

    fn diagnostic(
        &mut self,
        code: DiagnosticCode,
        severity: crate::diagnostics::Severity,
        message: String,
        span: Span,
    ) {
        self.diagnostics.push(Diagnostic::new(
            code,
            severity,
            message,
            span,
            &self.lines,
            self.source,
        ));
    }

    fn next_token(&mut self) {
        let start = self.offset;
        let Some(byte) = self.peek_byte() else {
            return;
        };

        if byte.is_ascii_whitespace() {
            while self.peek_byte().is_some_and(|b| b.is_ascii_whitespace()) {
                self.offset += 1;
            }
            self.push(TokenKind::Whitespace, start, self.offset);
            return;
        }

        if byte == b'/' && self.peek_byte_at(self.offset + 1) == Some(b'/') {
            while let Some(next) = self.peek_byte() {
                if next == b'\n' || next == b'\r' {
                    break;
                }
                self.offset += 1;
            }
            self.push(TokenKind::Comment, start, self.offset);
            return;
        }

        if byte == b'"' {
            self.lex_string();
            return;
        }

        if byte == b'@' {
            self.lex_reference();
            return;
        }

        match self.dialect {
            Dialect::EoPlus => self.next_eoplus_token(),
            Dialect::Original => self.next_original_token(),
        }
    }

    fn push(&mut self, kind: TokenKind, start: usize, end: usize) {
        self.tokens.push(Token {
            kind,
            span: Span::new(start, end),
        });
    }

    fn lex_string(&mut self) {
        let start = self.offset;
        self.offset += 1; // opening quote
        let content_start = self.offset;
        let mut value = String::new();
        let mut closed = false;
        let mut terminated_by_newline = false;

        match self.dialect {
            Dialect::Original => {
                while self.offset < self.source.len() {
                    let byte = self.bytes()[self.offset];
                    if byte == b'"' {
                        closed = true;
                        break;
                    }
                    if byte == b'\n' || byte == b'\r' {
                        // The original reader ends the string at the line end; its content stops
                        // before the carriage return (eo-verity Quests.cpp:965-971).
                        terminated_by_newline = true;
                        break;
                    }
                    let ch = self.peek_char().unwrap_or('\u{fffd}');
                    value.push(ch);
                    self.offset += ch.len_utf8();
                }
            }
            Dialect::EoPlus => {
                while self.offset < self.source.len() {
                    let byte = self.bytes()[self.offset];
                    if byte == b'"' {
                        closed = true;
                        break;
                    }
                    if byte == b'\\' {
                        let escape_start = self.offset;
                        self.offset += 1;
                        if let Some(ch) = self.peek_char() {
                            value.push(ch);
                            self.offset += ch.len_utf8();
                        } else {
                            self.offset = escape_start;
                            break;
                        }
                        continue;
                    }
                    if byte == b'\n' || byte == b'\r' {
                        break;
                    }
                    let ch = self.peek_char().unwrap_or('\u{fffd}');
                    value.push(ch);
                    self.offset += ch.len_utf8();
                }
            }
        }

        let content_end = self.offset;
        if closed {
            self.offset += 1; // closing quote
        }

        if !closed && self.dialect == Dialect::EoPlus {
            self.diagnostic(
                DiagnosticCode::UnterminatedString,
                crate::diagnostics::Severity::Error,
                "string runs past the end of its line".to_owned(),
                Span::new(start, content_end),
            );
        }

        // In the original dialect an unclosed string ends at the line end without an error
        // (the real 0.0.28 quest files rely on this).
        let token_end = self.offset;
        self.tokens.push(Token {
            kind: TokenKind::String {
                value,
                inner_span: Span::new(content_start, content_end),
                terminated_by_newline,
            },
            span: Span::new(start, token_end),
        });
    }

    fn lex_reference(&mut self) {
        let start = self.offset;
        self.offset += 1; // '@'
        let mut raw = String::from("@");
        while let Some(ch) = self.peek_char() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':') {
                raw.push(ch);
                self.offset += ch.len_utf8();
            } else {
                break;
            }
        }
        match SymbolicRef::parse(&raw) {
            Some(reference) => {
                self.push(TokenKind::Ref(reference), start, self.offset);
            }
            None => {
                let span = Span::new(start, self.offset);
                if raw.starts_with('@') && !raw.contains(':') && raw.len() == 1 {
                    // A bare '@': let it be an invalid token with a clear message.
                }
                self.diagnostic(
                    DiagnosticCode::InvalidReference,
                    crate::diagnostics::Severity::Error,
                    format!(
                        "invalid symbolic reference '{raw}'; expected @item:, @npc:, @npc_behavior:, @map:, @class: or @spell:"
                    ),
                    span,
                );
                self.push(TokenKind::Invalid(raw), start, self.offset);
            }
        }
    }

    fn next_eoplus_token(&mut self) {
        let start = self.offset;
        let byte = self.bytes()[self.offset];
        if byte.is_ascii_digit() {
            let mut value: i64 = 0;
            while let Some(digit) = self.peek_byte() {
                if !digit.is_ascii_digit() {
                    break;
                }
                let digit = i64::from(digit - b'0');
                value = value.saturating_mul(10).saturating_add(digit);
                if value > i64::from(i32::MAX) {
                    value = i64::from(i32::MAX);
                }
                self.offset += 1;
            }
            self.push(TokenKind::Number(value), start, self.offset);
            return;
        }
        if byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$') {
            self.offset += 1;
            while let Some(next) = self.peek_byte() {
                if next.is_ascii_alphanumeric() || matches!(next, b'_') {
                    self.offset += 1;
                } else {
                    break;
                }
            }
            let raw = &self.source[start..self.offset];
            let lower = raw.to_ascii_lowercase();
            let kind = match lower.as_str() {
                "true" => TokenKind::Bool(true),
                "false" => TokenKind::Bool(false),
                _ => TokenKind::Ident(raw.to_owned()),
            };
            self.push(kind, start, self.offset);
            return;
        }
        if matches!(byte, b'(' | b')' | b'{' | b'}' | b',' | b';' | b'.') {
            self.offset += 1;
            self.push(TokenKind::Symbol(byte as char), start, self.offset);
            return;
        }
        if b"=<>+-*/%&|!".contains(&byte) {
            self.offset += 1;
            if let Some(next) = self.peek_byte()
                && matches!(
                    (byte, next),
                    (b'=', b'=')
                        | (b'!', b'=')
                        | (b'<', b'=')
                        | (b'>', b'=')
                        | (b'&', b'&')
                        | (b'|', b'|')
                )
            {
                self.offset += 1;
            }
            let text = self.source[start..self.offset].to_owned();
            self.push(TokenKind::Operator(text), start, self.offset);
            return;
        }
        let ch = self.peek_char().unwrap_or('\u{fffd}');
        self.offset += ch.len_utf8();
        let text = self.source[start..self.offset].to_owned();
        self.diagnostic(
            DiagnosticCode::UnexpectedCharacter,
            crate::diagnostics::Severity::Error,
            format!("unknown token {:?}", text),
            Span::new(start, self.offset),
        );
        self.push(TokenKind::Invalid(text), start, self.offset);
    }

    fn next_original_token(&mut self) {
        let start = self.offset;
        let byte = self.bytes()[self.offset];
        if matches!(byte, b'(' | b')' | b'{' | b'}' | b',' | b';') {
            self.offset += 1;
            self.push(TokenKind::Symbol(byte as char), start, self.offset);
            return;
        }
        // The original reader splits on whitespace, commas, semicolons, brackets and line ends;
        // everything else runs as one word.
        while let Some(next) = self.peek_byte() {
            if next.is_ascii_whitespace()
                || matches!(next, b'(' | b')' | b'{' | b'}' | b',' | b';' | b'"')
            {
                break;
            }
            if next == b'/' && self.peek_byte_at(self.offset + 1) == Some(b'/') {
                break;
            }
            self.offset += 1;
        }
        if self.offset == start {
            // Safety: consume one character so the loop always advances.
            let ch = self.peek_char().unwrap_or('\u{fffd}');
            self.offset += ch.len_utf8();
        }
        let raw = &self.source[start..self.offset];
        if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
            let mut value: i64 = 0;
            for byte in raw.bytes() {
                value = value
                    .saturating_mul(10)
                    .saturating_add(i64::from(byte - b'0'));
            }
            self.push(TokenKind::Number(value), start, self.offset);
        } else {
            self.push(TokenKind::Ident(raw.to_owned()), start, self.offset);
        }
    }
}

/// Convenience: whether a reference kind matches a token's reference.
pub fn token_ref(token: &Token) -> Option<&SymbolicRef> {
    match &token.kind {
        TokenKind::Ref(reference) => Some(reference),
        _ => None,
    }
}

/// Validates a symbolic reference key (re-exported helper for callers).
pub fn valid_reference_key(key: &str) -> bool {
    is_valid_key(key)
}

/// RefKind names for completion labels.
pub fn ref_kind_label(kind: RefKind) -> &'static str {
    kind.name()
}
