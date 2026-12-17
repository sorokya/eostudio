//! Signature help: the active catalogue call and its active parameter.

use crate::ast::Dialect;
use crate::catalog::{CallKind, Catalog, ParamType};
use crate::lexer::{TokenKind, lex};
use crate::span::Span;

/// One parameter shown in a signature hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterHelp {
    pub label: String,
    pub name: String,
    pub ty: ParamType,
    pub optional: bool,
    pub default: Option<String>,
}

/// Signature help for the call at the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureHelp {
    /// Canonical catalogue name.
    pub name: String,
    pub kind: CallKind,
    /// `Name(param: type, ...)`.
    pub signature: String,
    pub parameters: Vec<ParameterHelp>,
    /// Index of the parameter being typed, when the call has parameters.
    pub active_parameter: Option<usize>,
    pub doc: String,
    /// Dialect note (for example `AddNpcText (original, eqf)`).
    pub dialect_note: String,
    /// Whether the function is supported by the source file's dialect.
    pub supported: bool,
    pub source: String,
    /// Span of the called function name.
    pub name_span: Span,
}

/// Returns signature help when `offset` is inside a call known to `catalog`.
pub fn signature_help(
    source: &str,
    offset: usize,
    dialect: Dialect,
    catalog: &Catalog,
) -> Option<SignatureHelp> {
    let offset = offset.min(source.len());
    let stream = lex(source, dialect);
    let mut last_ident: Option<(String, Span)> = None;
    let mut stack: Vec<(String, Span, usize)> = Vec::new();

    for token in &stream.tokens {
        if token.kind.is_trivia() || token.kind == TokenKind::EndOfFile {
            continue;
        }
        if token.span.end > offset {
            break;
        }
        match &token.kind {
            TokenKind::Ident(value) => {
                last_ident = Some((value.clone(), token.span));
            }
            TokenKind::Symbol('(') => {
                if let Some((name, span)) = last_ident.take() {
                    stack.push((name, span, 0));
                } else {
                    stack.push((String::new(), token.span, 0));
                }
            }
            TokenKind::Symbol(',') => {
                if let Some(frame) = stack.last_mut() {
                    frame.2 += 1;
                }
                last_ident = None;
            }
            TokenKind::Symbol(')') => {
                stack.pop();
                last_ident = None;
            }
            TokenKind::Symbol(';') | TokenKind::Symbol('}') => {
                last_ident = None;
            }
            _ => {
                last_ident = None;
            }
        }
    }

    let (raw_name, name_span, arg_index) = stack.last()?.clone();
    if raw_name.is_empty() {
        return None;
    }
    let lower = raw_name.to_ascii_lowercase();
    let entry = catalog
        .entry(CallKind::Action, &lower)
        .or_else(|| catalog.entry(CallKind::Rule, &lower))?;
    let active_parameter = if entry.params.is_empty() {
        None
    } else {
        Some(arg_index.min(entry.params.len() - 1))
    };
    let parameters = entry
        .params
        .iter()
        .map(|param| ParameterHelp {
            label: param.label(),
            name: param.name.clone(),
            ty: param.ty,
            optional: param.optional,
            default: param.default.clone(),
        })
        .collect();
    Some(SignatureHelp {
        name: entry.name.clone(),
        kind: entry.kind,
        signature: entry.signature(),
        parameters,
        active_parameter,
        doc: entry.doc.clone(),
        dialect_note: entry.dialect_note(),
        supported: entry.supports(dialect),
        source: entry.source.clone(),
        name_span,
    })
}
