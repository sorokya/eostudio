//! Error-tolerant parser for both dialects.
//!
//! The parser always returns an AST plus diagnostics. Syntax recovery keeps parsing after an
//! unexpected token so tooling can still inspect the rest of the file. The EO+ grammar follows
//! etheos `src/eoplus/parse.cpp` and eo-verity `server/src/tools/world/Eqf.cpp`; the original
//! grammar follows eo-verity `server/src/tools/world/Quests.cpp` (`ReadOriginalQuest`) and
//! `server/src/game/Questengine.cpp`. Both dialects share the project's symbolic-reference
//! syntax.

use crate::ast::*;
use crate::diagnostics::{Diagnostic, DiagnosticCode};
use crate::lexer::{Token, TokenKind, TokenStream, lex};
use crate::span::{LineCol, LineIndex, Span};

/// The result of parsing one quest source.
#[derive(Debug, Clone)]
pub struct ParsedQuest {
    pub dialect: Dialect,
    pub source: String,
    pub tokens: Vec<Token>,
    pub ast: Quest,
    pub diagnostics: Vec<Diagnostic>,
    pub(super) lines: LineIndex,
}

impl ParsedQuest {
    /// Returns the source verbatim (the AST is lossless by keeping the source and token spans).
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Re-prints the token stream, including all comments, whitespace and line endings.
    /// For an unchanged parse this is byte-identical to the input.
    pub fn reprint(&self) -> String {
        let stream = TokenStream {
            tokens: self.tokens.clone(),
            diagnostics: Vec::new(),
        };
        stream.reprint(&self.source)
    }

    /// One-based line/column for a byte offset.
    pub fn line_col(&self, offset: usize) -> LineCol {
        self.lines.line_col(&self.source, offset)
    }

    /// Iterates significant tokens (without trivia).
    pub fn significant_tokens(&self) -> impl Iterator<Item = &Token> {
        self.tokens
            .iter()
            .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::EndOfFile)
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.is_error())
    }
}

/// Lexes and parses `source` in `dialect`, returning an AST and diagnostics.
pub fn parse(source: &str, dialect: Dialect) -> ParsedQuest {
    let stream = lex(source, dialect);
    let lines = LineIndex::new(source);
    let sig: Vec<Token> = stream
        .tokens
        .iter()
        .filter(|token| !token.kind.is_trivia())
        .cloned()
        .collect();
    let mut parser = Parser {
        source,
        dialect,
        lines: &lines,
        sig,
        at: 0,
        ast: Quest::default(),
        diagnostics: stream.diagnostics,
        seen_states: Vec::new(),
        has_main_block: false,
    };
    parser.parse_file();
    ParsedQuest {
        dialect,
        source: source.to_owned(),
        tokens: stream.tokens,
        ast: parser.ast,
        diagnostics: parser.diagnostics,
        lines,
    }
}

struct Parser<'a> {
    source: &'a str,
    dialect: Dialect,
    lines: &'a LineIndex,
    sig: Vec<Token>,
    at: usize,
    ast: Quest,
    diagnostics: Vec<Diagnostic>,
    seen_states: Vec<String>,
    has_main_block: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        self.sig.get(self.at).unwrap_or_else(|| {
            self.sig
                .last()
                .expect("the lexer always emits an end-of-file token")
        })
    }

    fn peek_n(&self, n: usize) -> &Token {
        self.sig.get(self.at + n).unwrap_or_else(|| {
            self.sig
                .last()
                .expect("the lexer always emits an end-of-file token")
        })
    }

    fn bump(&mut self) -> Token {
        let token = self.peek().clone();
        if self.at < self.sig.len().saturating_sub(1) {
            self.at += 1;
        }
        token
    }

    fn at_eof(&self) -> bool {
        self.peek().kind == TokenKind::EndOfFile
    }

    fn token_line(&self, token: &Token) -> u32 {
        self.lines.line_col(self.source, token.span.start).line
    }

    fn ident_lower(token: &Token) -> Option<String> {
        match &token.kind {
            TokenKind::Ident(value) => Some(value.to_ascii_lowercase()),
            _ => None,
        }
    }

    fn peek_ident_lower(&self) -> Option<String> {
        Self::ident_lower(self.peek())
    }

    fn is_symbol(&self, symbol: char) -> bool {
        matches!(self.peek().kind, TokenKind::Symbol(found) if found == symbol)
    }

    fn is_symbol_n(&self, n: usize, symbol: char) -> bool {
        matches!(self.peek_n(n).kind, TokenKind::Symbol(found) if found == symbol)
    }

    fn error(&mut self, code: DiagnosticCode, message: String, span: Span) {
        self.diagnostics.push(Diagnostic::error(
            code,
            message,
            span,
            self.lines,
            self.source,
        ));
    }

    fn parse_file(&mut self) {
        match self.dialect {
            Dialect::Original => self.parse_original_file(),
            Dialect::EoPlus => self.parse_eoplus_file(),
        }
        if self.dialect == Dialect::EoPlus && !self.has_main_block {
            self.error(
                DiagnosticCode::MissingMain,
                "no main block in quest file".to_owned(),
                Span::point(0),
            );
        }
    }

    // ---------------------------------------------------------------------------------------
    // EO+ parser
    // ---------------------------------------------------------------------------------------

    fn parse_eoplus_file(&mut self) {
        while !self.at_eof() {
            if self.is_symbol(';') {
                self.bump();
                continue;
            }
            match self.peek_ident_lower().as_deref() {
                Some("main") => {
                    let keyword = self.bump();
                    if self.has_main_block {
                        self.error(
                            DiagnosticCode::DuplicateMain,
                            "quest can only contain one main-block".to_owned(),
                            keyword.span,
                        );
                    }
                    self.has_main_block = true;
                    let main = self.parse_eoplus_main(keyword.span);
                    if self.ast.main.is_none() {
                        self.ast.main = Some(main);
                    }
                }
                Some("state") => {
                    if let Some(state) = self.parse_eoplus_state() {
                        self.push_state(state);
                    }
                }
                Some(other) => {
                    let token = self.peek().clone();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!("expected 'main' or 'state', found '{other}'"),
                        token.span,
                    );
                    self.bump();
                    self.recover_to_top_level();
                }
                None => {
                    let token = self.peek().clone();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!(
                            "expected 'main' or 'state', found {}",
                            token.kind.describe(self.source)
                        ),
                        token.span,
                    );
                    self.bump();
                }
            }
        }
    }

    fn parse_eoplus_main(&mut self, keyword_span: Span) -> Main {
        let mut main = Main {
            keyword_span: Some(keyword_span),
            ..Main::default()
        };
        let start = keyword_span.start;
        if !self.is_symbol('{') {
            self.error(
                DiagnosticCode::Expected,
                "expected '{' after 'main'".to_owned(),
                self.peek().span,
            );
        } else {
            self.bump();
        }
        let mut seen: Vec<String> = Vec::new();
        while !self.at_eof() && !self.is_symbol('}') {
            if self.is_symbol(';') {
                self.bump();
                continue;
            }
            let Some(key) = self.peek_ident_lower() else {
                let token = self.bump();
                self.error(
                    DiagnosticCode::UnexpectedToken,
                    format!(
                        "expected main-block entry (questname/version/hidden/hidden_end/disabled), found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                continue;
            };
            let key_token = self.bump();
            if seen.contains(&key) {
                self.error(
                    DiagnosticCode::DuplicateMainKey,
                    format!("'{key}' is given twice"),
                    key_token.span,
                );
            } else {
                seen.push(key.clone());
            }
            match key.as_str() {
                "questname" => {
                    if let Some(value) = self.parse_string_eoplus("questname") {
                        main.quest_name = Some(value);
                    }
                }
                "version" => {
                    if let Some(version) = self.parse_version_eoplus() {
                        main.version = Some(version);
                    }
                }
                "hidden" => main.hidden = Some(key_token.span),
                "hidden_end" => main.hidden_end = Some(key_token.span),
                "disabled" => main.disabled = Some(key_token.span),
                other => {
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!("unknown main key '{other}'"),
                        key_token.span,
                    );
                }
            }
        }
        let end = if self.is_symbol('}') {
            let token = self.bump();
            token.span.end
        } else if self.at_eof() {
            self.error(
                DiagnosticCode::Expected,
                "expected '}' to close 'main'".to_owned(),
                Span::point(self.source.len()),
            );
            self.source.len()
        } else {
            self.peek().span.start
        };
        main.span = Span::new(start, end.max(start));
        main
    }

    fn parse_version_eoplus(&mut self) -> Option<Version> {
        let start_token = self.peek().clone();
        let TokenKind::Number(major) = start_token.kind else {
            self.error(
                DiagnosticCode::Expected,
                "expected number after 'version'".to_owned(),
                start_token.span,
            );
            return None;
        };
        self.bump();
        let mut minor = None;
        let mut end = start_token.span.end;
        if self.is_symbol('.') {
            self.bump();
            if let TokenKind::Number(value) = self.peek().kind {
                minor = Some(value);
                end = self.bump().span.end;
            } else {
                self.error(
                    DiagnosticCode::Expected,
                    "expected number after '.' in version".to_owned(),
                    self.peek().span,
                );
            }
        }
        Some(Version {
            major,
            minor,
            span: Span::new(start_token.span.start, end),
        })
    }

    fn parse_string_eoplus(&mut self, after: &str) -> Option<StringValue> {
        let token = self.peek().clone();
        match &token.kind {
            TokenKind::String {
                value,
                inner_span,
                terminated_by_newline,
            } => {
                let value = value.clone();
                let inner_span = *inner_span;
                let terminated_by_newline = *terminated_by_newline;
                let token = self.bump();
                Some(StringValue {
                    value,
                    span: token.span,
                    value_span: inner_span,
                    terminated_by_newline,
                })
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected string after '{after}', found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                None
            }
        }
    }

    fn parse_eoplus_state(&mut self) -> Option<State> {
        let keyword = self.bump(); // 'state'
        let name_token = self.peek().clone();
        let (name, name_span) = match &name_token.kind {
            TokenKind::Ident(value) => {
                self.bump();
                (value.clone(), name_token.span)
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected state-name after 'state', found {}",
                        name_token.kind.describe(self.source)
                    ),
                    name_token.span,
                );
                // Recover with an empty state name at the keyword so we can still parse the block.
                (String::new(), Span::point(name_token.span.start))
            }
        };
        let mut state = State {
            name,
            name_span,
            keyword_span: keyword.span,
            desc: None,
            entries: Vec::new(),
            span: Span::new(keyword.span.start, name_span.end),
            body_span: Span::new(name_span.end, name_span.end),
        };
        if !self.is_symbol('{') {
            self.error(
                DiagnosticCode::Expected,
                format!("expected '{{' after state-name '{}'", state.name),
                self.peek().span,
            );
        } else {
            let brace = self.bump();
            state.body_span.start = brace.span.start;
        }
        while !self.at_eof() && !self.is_symbol('}') {
            if self.is_symbol(';') {
                self.bump();
                continue;
            }
            let Some(word) = self.peek_ident_lower() else {
                let token = self.bump();
                self.error(
                    DiagnosticCode::UnexpectedToken,
                    format!(
                        "expected state-block entry (action/rule/if/elseif/else/goal/desc), found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                continue;
            };
            match word.as_str() {
                "desc" => {
                    let kw = self.bump();
                    if state.desc.is_some() {
                        self.error(
                            DiagnosticCode::DuplicateDesc,
                            format!("state '{}' has more than one description", state.name),
                            kw.span,
                        );
                    }
                    if let Some(value) = self.parse_string_eoplus("desc") {
                        state.desc = Some(Desc {
                            value,
                            keyword_span: kw.span,
                        });
                    }
                }
                "action" => {
                    let kw = self.bump();
                    let start = kw.span.start;
                    let action = self.parse_eoplus_action();
                    let end = action.span().end;
                    state.entries.push(Entry {
                        kind: EntryKind::Action,
                        keyword_span: Some(kw.span),
                        condition: None,
                        action,
                        span: Span::new(start, end),
                    });
                }
                "else" => {
                    let kw = self.bump();
                    let start = kw.span.start;
                    let action = self.parse_eoplus_action();
                    let end = action.span().end;
                    state.entries.push(Entry {
                        kind: EntryKind::Else,
                        keyword_span: Some(kw.span),
                        condition: None,
                        action,
                        span: Span::new(start, end),
                    });
                }
                "rule" | "goal" | "if" | "elseif" | "elif" => {
                    let kw = self.bump();
                    let kind = match word.as_str() {
                        "rule" => EntryKind::Rule,
                        "goal" => EntryKind::Goal,
                        "if" => EntryKind::If,
                        _ => EntryKind::ElseIf,
                    };
                    let start = kw.span.start;
                    let condition = self.parse_eoplus_call_or_recover();
                    let action = self.parse_eoplus_action();
                    let end = action.span().end.max(condition.span.end);
                    state.entries.push(Entry {
                        kind,
                        keyword_span: Some(kw.span),
                        condition: Some(condition),
                        action,
                        span: Span::new(start, end),
                    });
                }
                other => {
                    let token = self.peek().clone();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!("unknown word '{other}' in state '{}'", state.name),
                        token.span,
                    );
                    // If it looks like a call, parse it as an action so we can still report
                    // unknown action diagnostics; otherwise skip one token.
                    if self.is_symbol_n(1, '(') {
                        let call = self.parse_eoplus_call();
                        state.entries.push(Entry {
                            kind: EntryKind::Action,
                            keyword_span: None,
                            condition: None,
                            action: RuleAction::Call(call.clone()),
                            span: call.span,
                        });
                    } else {
                        self.bump();
                    }
                }
            }
        }
        let end = if self.is_symbol('}') {
            let brace = self.bump();
            state.body_span.end = brace.span.start;
            brace.span.end
        } else {
            self.error(
                DiagnosticCode::Expected,
                format!("expected '}}' to close state '{}'", state.name),
                Span::point(self.source.len()),
            );
            state.body_span.end = self.source.len();
            self.source.len()
        };
        state.span = Span::new(keyword.span.start, end);
        Some(state)
    }

    fn parse_eoplus_action(&mut self) -> RuleAction {
        if self.peek_ident_lower().as_deref() == Some("goto") {
            self.parse_eoplus_goto()
        } else {
            let call = self.parse_eoplus_call_or_recover();
            RuleAction::Call(call)
        }
    }

    fn parse_eoplus_goto(&mut self) -> RuleAction {
        let keyword = self.bump();
        let target_token = self.peek().clone();
        let target = match &target_token.kind {
            TokenKind::Ident(value) => {
                self.bump();
                Ident {
                    value: value.clone(),
                    span: target_token.span,
                }
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected identifier after 'goto', found {}",
                        target_token.kind.describe(self.source)
                    ),
                    target_token.span,
                );
                Ident {
                    value: String::new(),
                    span: Span::point(target_token.span.start),
                }
            }
        };
        RuleAction::Goto {
            span: Span::new(keyword.span.start, target.span.end),
            keyword_span: keyword.span,
            target,
        }
    }

    fn parse_eoplus_call_or_recover(&mut self) -> Call {
        if matches!(self.peek().kind, TokenKind::Ident(_)) {
            self.parse_eoplus_call()
        } else {
            let token = self.peek().clone();
            self.error(
                DiagnosticCode::Expected,
                format!(
                    "expected function-name, found {}",
                    token.kind.describe(self.source)
                ),
                token.span,
            );
            let span = token.span;
            if token.kind != TokenKind::EndOfFile && !matches!(token.kind, TokenKind::Symbol('}')) {
                self.bump();
            }
            Call {
                name: String::new(),
                raw_name: String::new(),
                name_span: span,
                args: Vec::new(),
                span,
                has_parens: false,
            }
        }
    }

    fn parse_eoplus_call(&mut self) -> Call {
        let name_token = self.bump();
        let raw_name = match &name_token.kind {
            TokenKind::Ident(value) => value.clone(),
            _ => String::new(),
        };
        let name = raw_name.to_ascii_lowercase();
        let mut call = Call {
            name,
            raw_name,
            name_span: name_token.span,
            args: Vec::new(),
            span: name_token.span,
            has_parens: false,
        };
        if !self.is_symbol('(') {
            self.error(
                DiagnosticCode::Expected,
                format!("expected '(' after function-name '{}'", call.raw_name),
                self.peek().span,
            );
            return call;
        }
        self.bump();
        call.has_parens = true;
        let mut expecting_arg = true;
        loop {
            if self.at_eof() {
                self.error(
                    DiagnosticCode::Expected,
                    "expected ')' to close argument list".to_owned(),
                    Span::point(self.source.len()),
                );
                break;
            }
            if self.is_symbol(')') {
                let close = self.bump();
                call.span = Span::new(name_token.span.start, close.span.end);
                break;
            }
            if self.is_symbol(',') {
                if expecting_arg {
                    let token = self.bump();
                    self.error(
                        DiagnosticCode::Expected,
                        "expected function-argument".to_owned(),
                        token.span,
                    );
                } else {
                    self.bump();
                    expecting_arg = true;
                }
                continue;
            }
            if self.is_symbol('}') || self.is_symbol(';') {
                self.error(
                    DiagnosticCode::Expected,
                    "expected ')' before end of state/entry".to_owned(),
                    self.peek().span,
                );
                call.span = Span::new(name_token.span.start, self.peek().span.start);
                break;
            }
            if !expecting_arg {
                let token = self.peek().clone();
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected ',' or ')' after function-argument, found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                // Recover by accepting the argument anyway.
            }
            if let Some(arg) = self.parse_arg() {
                call.args.push(arg);
                expecting_arg = false;
            } else {
                let token = self.bump();
                self.error(
                    DiagnosticCode::UnexpectedToken,
                    format!(
                        "unexpected token {} in argument list",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                // Skip to the next comma or close.
                while !self.at_eof()
                    && !self.is_symbol(',')
                    && !self.is_symbol(')')
                    && !self.is_symbol('}')
                {
                    self.bump();
                }
            }
        }
        call
    }

    fn parse_arg(&mut self) -> Option<Arg> {
        let token = self.peek().clone();
        let value = match &token.kind {
            TokenKind::String {
                value,
                inner_span,
                terminated_by_newline,
            } => {
                self.bump();
                ArgValue::String(StringValue {
                    value: value.clone(),
                    span: token.span,
                    value_span: *inner_span,
                    terminated_by_newline: *terminated_by_newline,
                })
            }
            TokenKind::Number(value) => {
                self.bump();
                ArgValue::Int(*value)
            }
            TokenKind::Ref(reference) => {
                self.bump();
                ArgValue::Ref(reference.clone())
            }
            TokenKind::Bool(value) => {
                self.bump();
                ArgValue::Bool(*value)
            }
            TokenKind::Ident(value) => {
                self.bump();
                ArgValue::Invalid(value.clone())
            }
            _ => return None,
        };
        Some(Arg {
            value,
            span: token.span,
        })
    }

    // ---------------------------------------------------------------------------------------
    // Original parser
    // ---------------------------------------------------------------------------------------

    fn parse_original_file(&mut self) {
        while !self.at_eof() {
            if self.is_symbol(';') || self.is_symbol(',') {
                self.bump();
                continue;
            }
            match self.peek_ident_lower().as_deref() {
                Some("main") => {
                    let keyword = self.bump();
                    if self.has_main_block {
                        self.error(
                            DiagnosticCode::DuplicateMain,
                            "quest can only contain one main-block".to_owned(),
                            keyword.span,
                        );
                        let _ = self.parse_original_main(keyword.span);
                    } else {
                        self.has_main_block = true;
                        let main = self.parse_original_main(keyword.span);
                        let existing = self.ast.main.take().unwrap_or_default();
                        self.ast.main = Some(Main {
                            quest_name: main.quest_name.or(existing.quest_name),
                            version: main.version.or(existing.version),
                            hidden: main.hidden.or(existing.hidden),
                            hidden_end: main.hidden_end.or(existing.hidden_end),
                            disabled: main.disabled.or(existing.disabled),
                            keyword_span: main.keyword_span.or(existing.keyword_span),
                            span: if main.span.is_empty() {
                                existing.span
                            } else {
                                main.span
                            },
                        });
                    }
                }
                Some("questname") => {
                    let kw = self.bump();
                    self.parse_original_questname_top(kw.span);
                }
                Some("version") => {
                    let kw = self.bump();
                    self.parse_original_version_top(kw.span);
                }
                Some("state") => {
                    if let Some(state) = self.parse_original_state() {
                        self.push_state(state);
                    }
                }
                Some("hidden" | "hidden_end" | "disabled") => {
                    let token = self.bump();
                    let word = Self::ident_lower(&token).unwrap_or_default();
                    self.error(
                        DiagnosticCode::DialectUnsupported,
                        format!("'{word}' is not supported in original quests (EO+ only)"),
                        token.span,
                    );
                    let main = self.ast.main.get_or_insert_with(Main::default);
                    match word.as_str() {
                        "hidden" => main.hidden = Some(token.span),
                        "hidden_end" => main.hidden_end = Some(token.span),
                        _ => main.disabled = Some(token.span),
                    }
                }
                Some(other) => {
                    let token = self.peek().clone();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!(
                            "expected 'Main', 'state', 'questname' or 'version', found '{other}'"
                        ),
                        token.span,
                    );
                    self.bump();
                }
                None => {
                    let token = self.bump();
                    if matches!(token.kind, TokenKind::Symbol('{') | TokenKind::Symbol('}')) {
                        continue;
                    }
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!(
                            "expected 'Main', 'state', 'questname' or 'version', found {}",
                            token.kind.describe(self.source)
                        ),
                        token.span,
                    );
                }
            }
        }
    }

    fn ensure_original_main(&mut self) -> &mut Main {
        self.ast.main.get_or_insert_with(Main::default)
    }

    fn parse_original_main(&mut self, keyword_span: Span) -> Main {
        let mut main = Main {
            keyword_span: Some(keyword_span),
            span: keyword_span,
            ..Main::default()
        };
        if self.is_symbol('{') {
            self.bump();
        }
        while !self.at_eof() && !self.is_symbol('}') {
            if self.is_symbol(';') || self.is_symbol(',') {
                self.bump();
                continue;
            }
            match self.peek_ident_lower().as_deref() {
                Some("questname") => {
                    let kw = self.bump();
                    if let Some(value) = self.parse_string_original("questname") {
                        main.span.end = value.span.end;
                        main.quest_name = Some(value);
                    } else {
                        main.span.end = kw.span.end;
                    }
                }
                Some("version") => {
                    let kw = self.bump();
                    if let Some(version) = self.parse_version_original() {
                        main.span.end = version.span.end;
                        main.version = Some(version);
                    } else {
                        main.span.end = kw.span.end;
                    }
                }
                Some("hidden" | "hidden_end" | "disabled") => {
                    let token = self.bump();
                    let word = Self::ident_lower(&token).unwrap_or_default();
                    self.error(
                        DiagnosticCode::DialectUnsupported,
                        format!("'{word}' is not supported in original quests (EO+ only)"),
                        token.span,
                    );
                    match word.as_str() {
                        "hidden" => main.hidden = Some(token.span),
                        "hidden_end" => main.hidden_end = Some(token.span),
                        _ => main.disabled = Some(token.span),
                    }
                    main.span.end = token.span.end;
                }
                Some("state") => break,
                Some(other) => {
                    let token = self.peek().clone();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!("unexpected '{other}' in Main block"),
                        token.span,
                    );
                    self.bump();
                }
                None => {
                    let token = self.bump();
                    self.error(
                        DiagnosticCode::UnexpectedToken,
                        format!(
                            "unexpected {} in Main block",
                            token.kind.describe(self.source)
                        ),
                        token.span,
                    );
                }
            }
        }
        if self.is_symbol('}') {
            let brace = self.bump();
            main.span.end = brace.span.end;
        }
        main
    }

    fn parse_original_questname_top(&mut self, keyword_span: Span) {
        if let Some(value) = self.parse_string_original("questname") {
            let main = self.ensure_original_main();
            if main.keyword_span.is_none() {
                main.span = keyword_span;
            }
            main.span.end = value.span.end;
            main.quest_name = Some(value);
        }
    }

    fn parse_original_version_top(&mut self, keyword_span: Span) {
        if let Some(version) = self.parse_version_original() {
            let main = self.ensure_original_main();
            if main.keyword_span.is_none() {
                main.span = keyword_span;
            }
            main.span.end = version.span.end;
            main.version = Some(version);
        }
    }

    fn parse_version_original(&mut self) -> Option<Version> {
        let token = self.peek().clone();
        match &token.kind {
            TokenKind::Number(value) => {
                self.bump();
                Some(Version {
                    major: *value,
                    minor: None,
                    span: token.span,
                })
            }
            TokenKind::Ident(text) => {
                // The original reader's version is a single StrToInt token; accept a decimal.
                if let Ok(value) = text.trim().parse::<i64>() {
                    self.bump();
                    Some(Version {
                        major: value,
                        minor: None,
                        span: token.span,
                    })
                } else {
                    self.bump();
                    None
                }
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected number after 'version', found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                None
            }
        }
    }

    fn parse_string_original(&mut self, after: &str) -> Option<StringValue> {
        let token = self.peek().clone();
        match &token.kind {
            TokenKind::String {
                value,
                inner_span,
                terminated_by_newline,
            } => {
                let value = value.clone();
                let inner_span = *inner_span;
                let terminated_by_newline = *terminated_by_newline;
                let token = self.bump();
                Some(StringValue {
                    value,
                    span: token.span,
                    value_span: inner_span,
                    terminated_by_newline,
                })
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected string after '{after}', found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                None
            }
        }
    }

    fn parse_original_state(&mut self) -> Option<State> {
        let keyword = self.bump(); // 'state'
        let name_token = self.peek().clone();
        let (name, name_span) = match &name_token.kind {
            TokenKind::Ident(value) => {
                self.bump();
                (value.clone(), name_token.span)
            }
            _ => {
                self.error(
                    DiagnosticCode::Expected,
                    format!(
                        "expected state-name after 'state', found {}",
                        name_token.kind.describe(self.source)
                    ),
                    name_token.span,
                );
                (String::new(), Span::point(name_token.span.start))
            }
        };
        let mut state = State {
            name,
            name_span,
            keyword_span: keyword.span,
            desc: None,
            entries: Vec::new(),
            span: Span::new(keyword.span.start, name_span.end),
            body_span: Span::new(name_span.end, name_span.end),
        };
        if !self.is_symbol('{') {
            self.error(
                DiagnosticCode::Expected,
                format!("expected '{{' after state-name '{}'", state.name),
                self.peek().span,
            );
        } else {
            let brace = self.bump();
            state.body_span.start = brace.span.start;
        }
        while !self.at_eof() && !self.is_symbol('}') {
            if self.is_symbol(';') || self.is_symbol(',') {
                self.bump();
                continue;
            }
            let Some(word) = self.peek_ident_lower() else {
                let token = self.bump();
                if matches!(token.kind, TokenKind::Symbol('{')) {
                    continue;
                }
                self.error(
                    DiagnosticCode::UnexpectedToken,
                    format!(
                        "expected state entry or '}}', found {}",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
                continue;
            };
            match word.as_str() {
                "state" | "main" => {
                    // Missing closing brace: leave this state and let the top level parse it.
                    self.error(
                        DiagnosticCode::Expected,
                        format!("expected '}}' to close state '{}'", state.name),
                        self.peek().span,
                    );
                    break;
                }
                "desc" => {
                    let kw = self.bump();
                    if state.desc.is_some() {
                        self.error(
                            DiagnosticCode::DuplicateDesc,
                            format!("state '{}' has more than one description", state.name),
                            kw.span,
                        );
                    }
                    if let Some(value) = self.parse_string_original("desc") {
                        state.desc = Some(Desc {
                            value,
                            keyword_span: kw.span,
                        });
                    }
                }
                "action" | "rule" => {
                    // The original tokenizer skips unknown words, so a leading `action`/`rule`
                    // is harmless; treat it as a label when it introduces a call.
                    let label = self.peek().clone();
                    if matches!(self.peek_n(1).kind, TokenKind::Ident(_))
                        && self.is_symbol_n(2, '(')
                    {
                        self.bump();
                        let start = label.span.start;
                        if let Some(entry) = self.parse_original_call_entry(Some(label.span)) {
                            let mut entry = entry;
                            entry.span = Span::new(start, entry.span.end);
                            state.entries.push(entry);
                        }
                    } else if let Some(entry) = self.parse_original_call_entry(None) {
                        state.entries.push(entry);
                    } else {
                        self.bump();
                    }
                }
                "if" | "elseif" | "elif" | "else" | "goal" => {
                    let kw = self.bump();
                    self.error(
                        DiagnosticCode::DialectUnsupported,
                        format!("'{word}' is not supported in original quests (EO+ only)"),
                        kw.span,
                    );
                    let kind = match word.as_str() {
                        "if" => EntryKind::If,
                        "elseif" | "elif" => EntryKind::ElseIf,
                        "else" => EntryKind::Else,
                        _ => EntryKind::Goal,
                    };
                    let start = kw.span.start;
                    if kind == EntryKind::Else {
                        if let Some(entry) = self.parse_original_call_entry(None) {
                            state.entries.push(Entry {
                                kind,
                                keyword_span: Some(kw.span),
                                condition: None,
                                action: entry.action,
                                span: Span::new(start, entry.span.end),
                            });
                        }
                    } else {
                        let condition = if matches!(self.peek().kind, TokenKind::Ident(_))
                            && self.is_symbol_n(1, '(')
                        {
                            self.parse_original_call()
                        } else {
                            self.parse_eoplus_call_or_recover()
                        };
                        let action = if let Some(entry) =
                            self.parse_original_rule_action_after_condition()
                        {
                            entry
                        } else {
                            RuleAction::Call(Call {
                                name: String::new(),
                                raw_name: String::new(),
                                name_span: Span::point(self.peek().span.start),
                                args: Vec::new(),
                                span: Span::point(self.peek().span.start),
                                has_parens: false,
                            })
                        };
                        let end = action.span().end.max(condition.span.end);
                        state.entries.push(Entry {
                            kind,
                            keyword_span: Some(kw.span),
                            condition: Some(condition),
                            action,
                            span: Span::new(start, end),
                        });
                    }
                }
                _ => {
                    if matches!(self.peek().kind, TokenKind::Ident(_)) && self.is_symbol_n(1, '(') {
                        if let Some(entry) = self.parse_original_call_entry(None) {
                            state.entries.push(entry);
                        }
                    } else {
                        // The original reader ignores unknown words; keep the parse moving.
                        self.bump();
                    }
                }
            }
        }
        let end = if self.is_symbol('}') {
            let brace = self.bump();
            state.body_span.end = brace.span.start;
            brace.span.end
        } else {
            if self.at_eof() {
                self.error(
                    DiagnosticCode::Expected,
                    format!("expected '}}' to close state '{}'", state.name),
                    Span::point(self.source.len()),
                );
            }
            state.body_span.end = self.peek().span.start;
            self.peek().span.start
        };
        state.span = Span::new(keyword.span.start, end);
        Some(state)
    }

    fn parse_original_rule_action_after_condition(&mut self) -> Option<RuleAction> {
        if self.peek_ident_lower().as_deref() == Some("goto") {
            let keyword = self.bump();
            let target_token = self.peek().clone();
            let target = match &target_token.kind {
                TokenKind::Ident(value) => {
                    self.bump();
                    Ident {
                        value: value.clone(),
                        span: target_token.span,
                    }
                }
                _ => {
                    self.error(
                        DiagnosticCode::Expected,
                        format!(
                            "expected identifier after 'goto', found {}",
                            target_token.kind.describe(self.source)
                        ),
                        target_token.span,
                    );
                    Ident {
                        value: String::new(),
                        span: Span::point(target_token.span.start),
                    }
                }
            };
            return Some(RuleAction::Goto {
                span: Span::new(keyword.span.start, target.span.end),
                keyword_span: keyword.span,
                target,
            });
        }
        if matches!(self.peek().kind, TokenKind::Ident(_)) && self.is_symbol_n(1, '(') {
            let call = self.parse_original_call();
            self.check_original_arg_limit(&call);
            return Some(RuleAction::Call(call));
        }
        None
    }

    fn parse_original_call_entry(&mut self, keyword_span: Option<Span>) -> Option<Entry> {
        if !matches!(self.peek().kind, TokenKind::Ident(_)) {
            return None;
        }
        let start = self.peek().span.start;
        let call = self.parse_original_call();
        self.check_original_arg_limit(&call);
        // A rule in the original language is a call followed by `goto State`.
        if self.peek_ident_lower().as_deref() == Some("goto")
            && let Some(action) = self.parse_original_rule_action_after_condition()
        {
            let end = action.span().end;
            return Some(Entry {
                kind: EntryKind::Rule,
                keyword_span,
                condition: Some(call),
                action,
                span: Span::new(start, end),
            });
        }
        let span = call.span;
        Some(Entry {
            kind: EntryKind::Action,
            keyword_span,
            condition: None,
            action: RuleAction::Call(call),
            span: Span::new(keyword_span.map(|s| s.start).unwrap_or(start), span.end),
        })
    }

    fn check_original_arg_limit(&mut self, call: &Call) {
        // The original reader fills at most four argument slots (eo-verity Queststate.h:40
        // `QUEST_ACTION_ARGS`, Quests.cpp:1023-1030).
        if call.args.len() > 4 {
            self.error(
                DiagnosticCode::DialectUnsupported,
                format!(
                    "{} has {} arguments; the original quest engine only supports 4",
                    call.display_name(),
                    call.args.len()
                ),
                call.span,
            );
        }
    }

    fn looks_like_original_entry_start(&self, token: &Token) -> bool {
        if matches!(token.kind, TokenKind::Symbol('}')) {
            return true;
        }
        let Some(word) = Self::ident_lower(token) else {
            return false;
        };
        if matches!(
            word.as_str(),
            "desc"
                | "action"
                | "rule"
                | "state"
                | "main"
                | "if"
                | "elseif"
                | "elif"
                | "else"
                | "goal"
                | "questname"
                | "version"
        ) {
            return true;
        }
        // A bare action/rule call on the next line.
        matches!(self.peek_n(1).kind, TokenKind::Symbol('('))
    }

    fn parse_original_call(&mut self) -> Call {
        let name_token = self.bump();
        let raw_name = match &name_token.kind {
            TokenKind::Ident(value) => value.clone(),
            _ => String::new(),
        };
        let name = raw_name.to_ascii_lowercase();
        let mut call = Call {
            name,
            raw_name,
            name_span: name_token.span,
            args: Vec::new(),
            span: name_token.span,
            has_parens: false,
        };
        if !self.is_symbol('(') {
            return call;
        }
        self.bump();
        call.has_parens = true;
        let mut last_line = self.token_line(&name_token);
        loop {
            if self.at_eof() {
                call.span = Span::new(name_token.span.start, self.source.len());
                break;
            }
            if self.is_symbol(')') {
                let close = self.bump();
                call.span = Span::new(name_token.span.start, close.span.end);
                break;
            }
            if self.is_symbol('}') {
                // Original calls do not have to close before the state ends.
                call.span = Span::new(name_token.span.start, self.peek().span.start);
                break;
            }
            if self.is_symbol(';') || self.is_symbol(',') {
                self.bump();
                continue;
            }
            let token = self.peek().clone();
            let line = self.token_line(&token);
            if line > last_line && self.looks_like_original_entry_start(&token) {
                // Implicit close of an unterminated argument list at the next entry.
                call.span = Span::new(name_token.span.start, token.span.start);
                break;
            }
            last_line = line;
            if let Some(arg) = self.parse_arg() {
                call.args.push(arg);
            } else {
                self.bump();
                self.error(
                    DiagnosticCode::UnexpectedToken,
                    format!(
                        "unexpected token {} in argument list",
                        token.kind.describe(self.source)
                    ),
                    token.span,
                );
            }
        }
        call
    }

    fn recover_to_top_level(&mut self) {
        while !self.at_eof() {
            if self.is_symbol('}') {
                self.bump();
                return;
            }
            if matches!(self.peek_ident_lower().as_deref(), Some("state" | "main")) {
                return;
            }
            self.bump();
        }
    }

    fn push_state(&mut self, state: State) {
        if !state.name.is_empty() {
            let key = self.dialect.state_key(&state.name);
            if self.seen_states.iter().any(|seen| seen == &key) {
                self.error(
                    DiagnosticCode::DuplicateState,
                    format!("state '{}' already exists", state.name),
                    state.name_span,
                );
            } else {
                self.seen_states.push(key);
            }
        }
        self.ast.states.push(state);
    }
}

/// Parses without checking the catalogue; semantic diagnostics come from
/// [`crate::analyze::analyze`].
pub fn parse_for_dialect(source: &str, dialect: Dialect) -> ParsedQuest {
    parse(source, dialect)
}
