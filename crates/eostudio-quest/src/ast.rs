//! Abstract syntax tree for both quest dialects.

use crate::env::SymbolicRef;
use crate::span::Span;

/// The two quest source dialects (DESIGN.md D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dialect {
    /// The original 0.0.28 grammar (`.oqf` / `quests/NNNNN.txt`; eo-verity `Questengine.cpp`).
    Original,
    /// The EO+ grammar (`.eqf`; etheos `src/eoplus/parse.cpp`).
    EoPlus,
}

/// Alias matching the project layer's name for the dialect enum.
pub type QuestDialect = Dialect;

impl Dialect {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Original => "oqf",
            Self::EoPlus => "eqf",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            "oqf" | "txt" => Some(Self::Original),
            "eqf" => Some(Self::EoPlus),
            _ => None,
        }
    }

    /// Name used in `catalog.toml` (`original`, `eqf`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::EoPlus => "eqf",
        }
    }

    pub fn parse_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "original" | "oqf" => Some(Self::Original),
            "eqf" | "eoplus" | "eo+" => Some(Self::EoPlus),
            _ => None,
        }
    }

    /// Normalises a state name for lookup: EO+ lower-cases identifiers while the original
    /// compares state names exactly.
    pub fn state_key(self, name: &str) -> String {
        match self {
            Self::Original => name.to_owned(),
            Self::EoPlus => name.to_ascii_lowercase(),
        }
    }
}

/// An identifier with its original spelling and source span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident {
    pub value: String,
    pub span: Span,
}

/// A string literal value and the span of its inner text (without quotes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringValue {
    pub value: String,
    pub span: Span,
    pub value_span: Span,
    /// True when an original-dialect string ended at a line break without a closing quote.
    pub terminated_by_newline: bool,
}

/// A version number. The original dialect only has a major number; EO+ allows `major.minor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: i64,
    pub minor: Option<i64>,
    pub span: Span,
}

/// A quest header (`main` block).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Main {
    pub span: Span,
    pub keyword_span: Option<Span>,
    pub quest_name: Option<StringValue>,
    pub version: Option<Version>,
    pub hidden: Option<Span>,
    pub hidden_end: Option<Span>,
    pub disabled: Option<Span>,
}

/// A state description string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desc {
    pub value: StringValue,
    pub keyword_span: Span,
}

/// An argument to an action or rule call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arg {
    pub value: ArgValue,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgValue {
    String(StringValue),
    Int(i64),
    Ref(SymbolicRef),
    /// A boolean word (EO+ lexes it, its parser rejects it as an argument).
    Bool(bool),
    /// An unexpected token kept for error tolerance.
    Invalid(String),
}

impl ArgValue {
    pub fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(&value.value),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn is_ref(&self) -> bool {
        matches!(self, Self::Ref(_))
    }
}

/// A function call (`AddNpcText(1, "hi")`, `TalkedToNpc(1)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// Lower-case name used for catalogue lookup.
    pub name: String,
    /// Spelling as written in the source.
    pub raw_name: String,
    pub name_span: Span,
    pub args: Vec<Arg>,
    pub span: Span,
    /// True when the source wrote `(...)`; false for a recovered call without parentheses.
    pub has_parens: bool,
}

impl Call {
    pub fn display_name(&self) -> &str {
        &self.raw_name
    }
}

/// The action or target of a rule/action entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleAction {
    /// `goto State` (both dialects; EO+ sugar for `SetState("state")`).
    Goto {
        target: Ident,
        span: Span,
        keyword_span: Span,
    },
    /// A normal action call.
    Call(Call),
}

impl RuleAction {
    pub fn span(&self) -> Span {
        match self {
            Self::Goto { span, .. } => *span,
            Self::Call(call) => call.span,
        }
    }

    pub fn call(&self) -> Option<&Call> {
        match self {
            Self::Call(call) => Some(call),
            Self::Goto { .. } => None,
        }
    }
}

/// The kind of an entry inside a state block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// `action F(...)` (or a bare call in the original dialect).
    Action,
    /// `rule C(...) ...` (or a bare `C(...) goto State` in the original dialect).
    Rule,
    /// EO+ `goal C(...) action`.
    Goal,
    /// EO+ `if C(...) action`.
    If,
    /// EO+ `elseif`/`elif C(...) action`.
    ElseIf,
    /// EO+ `else action`.
    Else,
}

impl EntryKind {
    pub fn keyword(self, dialect: Dialect) -> &'static str {
        match (self, dialect) {
            (Self::Action, _) => "action",
            (Self::Rule, _) => "rule",
            (Self::Goal, _) => "goal",
            (Self::If, _) => "if",
            (Self::ElseIf, _) => "elseif",
            (Self::Else, _) => "else",
        }
    }

    pub fn is_conditional(self) -> bool {
        matches!(self, Self::If | Self::ElseIf | Self::Else)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    /// Span of the introducing keyword (`action`, `rule`, ...), if the source had one.
    pub keyword_span: Option<Span>,
    /// Condition for rules, goals, `if` and `elseif`.
    pub condition: Option<Call>,
    /// Action / goto target.
    pub action: RuleAction,
    pub span: Span,
}

impl Entry {
    /// The action call if the entry's action is a normal call (not `goto`).
    pub fn action_call(&self) -> Option<&Call> {
        self.action.call()
    }

    /// Iterates every call in this entry (condition first, then action).
    pub fn calls(&self) -> impl Iterator<Item = &Call> {
        self.condition.iter().chain(self.action.call())
    }

    /// Iterates every call and its role (`true` for rule/condition, `false` for action).
    pub fn calls_with_role(&self) -> Vec<(&Call, bool)> {
        let mut out = Vec::new();
        if let Some(condition) = &self.condition {
            out.push((condition, true));
        }
        if let Some(action) = self.action.call() {
            let is_rule_action = self.kind != EntryKind::Action && self.kind != EntryKind::Else;
            out.push((action, is_rule_action));
        }
        out
    }
}

/// One `state Name { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub name: String,
    pub name_span: Span,
    pub keyword_span: Span,
    pub desc: Option<Desc>,
    pub entries: Vec<Entry>,
    pub span: Span,
    pub body_span: Span,
}

/// A parsed quest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Quest {
    pub main: Option<Main>,
    pub states: Vec<State>,
}

/// A state transition target found in an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateRef {
    /// Target state name as written.
    pub name: String,
    /// Span of the state name text (for `goto`, the identifier; for `SetState("x")`, the inner string).
    pub span: Span,
    /// Whole construct span (identifier or string literal token).
    pub token_span: Span,
    pub kind: StateRefKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateRefKind {
    /// `goto Name`.
    Goto,
    /// `SetState("Name")`.
    SetStateArg,
}

impl Quest {
    /// Finds a state by name using the dialect's case rules.
    pub fn state(&self, dialect: Dialect, name: &str) -> Option<&State> {
        let key = dialect.state_key(name);
        self.states
            .iter()
            .find(|state| dialect.state_key(&state.name) == key)
    }

    /// Finds a state's index by name using the dialect's case rules.
    pub fn state_index(&self, dialect: Dialect, name: &str) -> Option<usize> {
        let key = dialect.state_key(name);
        self.states
            .iter()
            .position(|state| dialect.state_key(&state.name) == key)
    }
}

impl State {
    /// Iterates every state transition written in this state.
    pub fn state_refs(&self) -> Vec<StateRef> {
        let mut out = Vec::new();
        for entry in &self.entries {
            if let RuleAction::Goto {
                target,
                span,
                keyword_span,
            } = &entry.action
            {
                let _ = keyword_span;
                out.push(StateRef {
                    name: target.value.clone(),
                    span: target.span,
                    token_span: *span,
                    kind: StateRefKind::Goto,
                });
            }
            if let Some(call) = entry.action.call()
                && call.name == "setstate"
                && let Some(arg) = call.args.first()
                && let ArgValue::String(value) = &arg.value
            {
                out.push(StateRef {
                    name: value.value.clone(),
                    span: value.value_span,
                    token_span: arg.span,
                    kind: StateRefKind::SetStateArg,
                });
            }
        }
        out
    }
}
