//! # eostudio-quest
//!
//! The quest language core for EO Studio (DESIGN.md §6.6, M8 row A). It is wasm-clean: text
//! in, AST, diagnostics, completions and translations out. Project lookups go through
//! [`QuestEnv`](env::QuestEnv); nothing here touches the filesystem, threads or processes.
//!
//! ## Dialects
//!
//! Both quest languages are supported natively ([`Dialect`]):
//! - **Original** (`.oqf`, `quests/NNNNN.txt`): the 0.0.28 reader in eo-verity
//!   `server/src/game/Questengine.cpp` and `server/src/tools/world/Quests.cpp`. Its tokenizer
//!   skips unknown words (so a leading `action`/`rule` is harmless), allows at most four
//!   arguments, ends strings at a line end, and keeps state names case-sensitive.
//! - **EO+** (`.eqf`): the etheos `src/eoplus/lex.cpp` + `parse.cpp` grammar (the same grammar
//!   as eo-verity `tools/world/Eqf.cpp`): `main { ... }`, `state Name { desc, action, rule,
//!   goal, if/elseif/else }`, `goto` sugar, identifiers and state names lower-cased.
//!
//! Symbolic references (`@item:key`, `@npc:key`, `@map:key`, `@class:key`, `@spell:key`, `@quest:key`)
//! are accepted in both dialects and stay symbolic through parsing and translation
//! (DESIGN.md §4.4). An `@npc:key` is the NPC record id or the quest NPC behaviour id
//! depending on the catalogue parameter type.
//!
//! ## Public API
//!
//! - [`parse`](parser::parse) lexes and parses a source into a [`ParsedQuest`](parser::ParsedQuest)
//!   with an AST ([`ast`]), trivia-preserving tokens and a line index. It never fails: it always
//!   returns an AST plus diagnostics, and [`ParsedQuest::reprint`](parser::ParsedQuest::reprint)
//!   reproduces an unchanged source byte-for-byte (comments, whitespace and line endings kept).
//! - [`analyze`](analyze::analyze) adds semantic diagnostics on top of parsing: unknown
//!   actions/rules (`Catalog::classify_call`), argument count and type, unknown and duplicate
//!   states, unreachable states, dialect-unsupported features, and raw numbers in typed
//!   arguments (a warning carrying quick-fix data for [`QuestEnv`]). Every
//!   [`Diagnostic`] has a byte [`Span`] and one-based line/column.
//! - [`Catalog`](catalog::Catalog) is the signature catalogue: [`default_catalog`](catalog::Catalog::default_catalog)
//!   parses the embedded `catalog.toml` (actions and rules with dialects, parameter names,
//!   types, optional defaults, one-line docs and source citations). A project overrides or
//!   extends it with `schema/quests.toml` through [`Catalog::merged`](catalog::Catalog::merged)
//!   or [`Catalog::merge_toml`](catalog::Catalog::merge_toml).
//! - [`complete`](completion::complete) returns keywords, the actions/rules valid at the
//!   cursor, state names, and typed argument candidates from [`QuestEnv`]; the
//!   [`CompletionContext`](completion::CompletionContext) exposes the parameter type (so the
//!   UI can offer the map picker for coordinates) and the replacement span.
//! - [`signature_help`](signature::signature_help) returns the active call's signature, dialect
//!   note, documentation and active parameter.
//! - [`goto_state`](symbols::goto_state), [`find_references`](symbols::find_references) and
//!   [`rename_state`](symbols::rename_state) provide F12 go-to-state, Shift+F12 references and
//!   text-edit rename (with [`TextEdit::apply_all`](diagnostics::TextEdit::apply_all)).
//! - [`translate`](translate::translate) converts between `.oqf` and `.eqf`, returning the new
//!   text and a deterministic [`TranslationLoss`](translate::TranslationLoss) report.
//!
//! ## Example
//!
//! ```
//! use eostudio_quest::{analyze, parse, Dialect};
//!
//! let parsed = parse("state Begin { action End() }\n", Dialect::Original);
//! assert_eq!(parsed.reprint(), "state Begin { action End() }\n");
//! let catalog = eostudio_quest::Catalog::default_catalog();
//! let analysis = analyze("state Begin { action End() }\n", Dialect::Original, &catalog, None);
//! assert!(!analysis.has_errors());
//! ```

pub mod analyze;
pub mod ast;
pub mod catalog;
pub mod completion;
pub mod diagnostics;
pub mod env;
pub mod lexer;
pub mod parser;
pub mod signature;
pub mod span;
pub mod symbols;
pub mod translate;

pub use analyze::{Analysis, analyze, analyze_parsed, analyze_with_env};
pub use ast::{
    Arg, ArgValue, Call, Desc, Dialect, Entry, EntryKind, Ident, Main, Quest, QuestDialect,
    RuleAction, State, StateRef, StateRefKind, StringValue, Version,
};
pub use catalog::{
    CallKind, Catalog, CatalogEntry, CatalogError, DEFAULT_CATALOG_TOML, Param, ParamType,
};
pub use completion::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResult, complete,
    complete_with_env,
};
pub use diagnostics::{Diagnostic, DiagnosticCode, NumberToRef, QuickFix, Severity, TextEdit};
pub use env::{QuestEnv, RefCandidate, RefKind, SymbolicRef};
pub use lexer::{Token, TokenKind, TokenStream, lex};
pub use parser::{ParsedQuest, parse};
pub use signature::{ParameterHelp, SignatureHelp, signature_help};
pub use span::{LineCol, LineIndex, Span};
pub use symbols::{
    Location, RenameError, StateOccurrence, StateOccurrenceKind, find_references, goto_state,
    rename_state, rename_state_in_source, state_at, state_transitions, validate_state_name,
};
pub use translate::{LossKind, TranslationLoss, TranslationResult, translate};
