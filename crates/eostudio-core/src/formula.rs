//! Infix formula expressions over named variables (M4.5 F6).
//!
//! The grammar is a small, explicit expression language used by
//! `formulas.toml` (see [`crate::formulas`]). All numbers are IEEE-754 `f64`;
//! integer semantics are spelled out with `floor`, `ceil` and `trunc`, as in
//! the clean infix expressions of `docs/combat.md` §1-§5. `a / b` is always
//! floating-point division, `%` is floating remainder, comparisons return
//! booleans, and `&&`, `||` and `?:` short-circuit so a missed attack does not
//! consume the damage roll (`docs/combat.md` §0.1).
//!
//! The evaluator also carries the original server's Borland C++Builder 5
//! random generator (`VC/BorlandRandom.cpp:25-71`,
//! `VCI/BorlandRandom.h:32-38`), because `random(n)` in the original formulas
//! is `Lrand() % n`, 0-based and exclusive, not a uniform distribution.

use std::collections::BTreeMap;
use std::fmt;

use thiserror::Error;

/// The maximum number of arguments a built-in function accepts.
const MAX_FUNCTION_ARGS: usize = 8;

/// One built-in formula function: its name, call shape and plain description.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionInfo {
    pub name: &'static str,
    pub usage: &'static str,
    pub description: &'static str,
}

/// Every built-in function the evaluator accepts, in alphabetical order.
pub const FUNCTIONS: &[FunctionInfo] = &[
    FunctionInfo {
        name: "abs",
        usage: "abs(x)",
        description: "Absolute value of a number.",
    },
    FunctionInfo {
        name: "ceil",
        usage: "ceil(x)",
        description: "Smallest whole number not below x.",
    },
    FunctionInfo {
        name: "clamp",
        usage: "clamp(x, low, high)",
        description: "Keeps x between low and high.",
    },
    FunctionInfo {
        name: "cos",
        usage: "cos(x)",
        description: "Cosine of x in radians.",
    },
    FunctionInfo {
        name: "exp",
        usage: "exp(x)",
        description: "e raised to the power x.",
    },
    FunctionInfo {
        name: "floor",
        usage: "floor(x)",
        description: "Largest whole number not above x.",
    },
    FunctionInfo {
        name: "ln",
        usage: "ln(x)",
        description: "Natural logarithm of x.",
    },
    FunctionInfo {
        name: "log",
        usage: "log(x)",
        description: "Base-10 logarithm of x.",
    },
    FunctionInfo {
        name: "max",
        usage: "max(a, b, ...)",
        description: "Largest of two or more numbers.",
    },
    FunctionInfo {
        name: "min",
        usage: "min(a, b, ...)",
        description: "Smallest of two or more numbers.",
    },
    FunctionInfo {
        name: "pow",
        usage: "pow(x, y)",
        description: "x raised to the power y.",
    },
    FunctionInfo {
        name: "rand",
        usage: "rand(low, high)",
        description: "Whole number from low to high, inclusive.",
    },
    FunctionInfo {
        name: "random",
        usage: "random(n)",
        description: "Whole number from 0 to n - 1.",
    },
    FunctionInfo {
        name: "round",
        usage: "round(x)",
        description: "Nearest whole number, halves rounded up.",
    },
    FunctionInfo {
        name: "sin",
        usage: "sin(x)",
        description: "Sine of x in radians.",
    },
    FunctionInfo {
        name: "sqrt",
        usage: "sqrt(x)",
        description: "Square root of x.",
    },
    FunctionInfo {
        name: "tan",
        usage: "tan(x)",
        description: "Tangent of x in radians.",
    },
    FunctionInfo {
        name: "trunc",
        usage: "trunc(x)",
        description: "Drops the fractional part of x.",
    },
];

/// Whether the evaluator knows a built-in function name.
pub fn is_known_function(name: &str) -> bool {
    FUNCTIONS.iter().any(|function| function.name == name)
}

/// One name problem found in a parsed expression (for squiggles and validation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaReferenceIssue {
    /// Byte offset of the name in the source.
    pub pos: usize,
    /// Byte length of the name.
    pub len: usize,
    /// True for a function call, false for a variable.
    pub function: bool,
    pub name: String,
}

/// A value produced by a formula: a number or a boolean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
}

impl Value {
    pub fn number(value: f64) -> Self {
        Self::Number(value)
    }

    pub fn boolean(value: bool) -> Self {
        Self::Bool(value)
    }

    pub fn as_number(self) -> Result<f64, EvalError> {
        match self {
            Self::Number(value) => Ok(value),
            Self::Bool(_) => Err(EvalError::new("expected a number, found a boolean")),
        }
    }

    pub fn truthy(self) -> bool {
        match self {
            Self::Number(value) => value != 0.0 && !value.is_nan(),
            Self::Bool(value) => value,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(value) => {
                if value.is_finite() && value.fract() == 0.0 && value.abs() < 1.0e15 {
                    write!(f, "{}", *value as i64)
                } else {
                    write!(f, "{value}")
                }
            }
            Self::Bool(value) => f.write_str(if *value { "true" } else { "false" }),
        }
    }
}

/// Formula variables in sorted order.
pub type Vars = BTreeMap<String, Value>;

/// A formula syntax error, with a byte position in the source string.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("at byte {pos}: {message}")]
pub struct ParseError {
    pub pos: usize,
    pub message: String,
}

impl ParseError {
    pub fn new(pos: usize, message: impl Into<String>) -> Self {
        Self {
            pos,
            message: message.into(),
        }
    }
}

/// An error evaluating a valid expression.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct EvalError {
    pub pos: Option<usize>,
    pub message: String,
}

impl EvalError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            pos: None,
            message: message.into(),
        }
    }

    fn at(pos: usize, message: impl Into<String>) -> Self {
        Self {
            pos: Some(pos),
            message: message.into(),
        }
    }

    fn at_pos(mut self, pos: usize) -> Self {
        self.pos = Some(pos);
        self
    }
}

/// Parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Bool(bool),
    Var {
        name: String,
        pos: usize,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        pos: usize,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
        pos: usize,
    },
    Ternary {
        condition: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
        pos: usize,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        pos: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
    BitNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
}

impl Expr {
    /// Parses an infix expression.
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let tokens = lex(source)?;
        let mut parser = Parser { tokens, index: 0 };
        let expr = parser.parse_expr()?;
        if !matches!(parser.peek().kind, TokenKind::End) {
            let token = parser.peek();
            return Err(ParseError::new(
                token.pos,
                format!("unexpected {}", token.kind.describe()),
            ));
        }
        Ok(expr)
    }

    /// The variable names referenced by the expression, in first-use order.
    pub fn variables(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_variables(&mut out);
        out
    }

    fn collect_variables(&self, out: &mut Vec<String>) {
        match self {
            Self::Number(_) | Self::Bool(_) => {}
            Self::Var { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            Self::Unary { expr, .. } => expr.collect_variables(out),
            Self::Binary { left, right, .. } => {
                left.collect_variables(out);
                right.collect_variables(out);
            }
            Self::Ternary {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                condition.collect_variables(out);
                then_branch.collect_variables(out);
                else_branch.collect_variables(out);
            }
            Self::Call { args, .. } => {
                for arg in args {
                    arg.collect_variables(out);
                }
            }
        }
    }

    /// Every variable and function reference in the expression, in source order,
    /// with the byte offset and length of its name.
    pub fn references(&self) -> Vec<FormulaReferenceIssue> {
        let mut out = Vec::new();
        self.collect_references(&mut out);
        out.sort_by_key(|issue| issue.pos);
        out
    }

    fn collect_references(&self, out: &mut Vec<FormulaReferenceIssue>) {
        match self {
            Self::Number(_) | Self::Bool(_) => {}
            Self::Var { name, pos } => out.push(FormulaReferenceIssue {
                pos: *pos,
                len: name.len(),
                function: false,
                name: name.clone(),
            }),
            Self::Unary { expr, .. } => expr.collect_references(out),
            Self::Binary { left, right, .. } => {
                left.collect_references(out);
                right.collect_references(out);
            }
            Self::Ternary {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                condition.collect_references(out);
                then_branch.collect_references(out);
                else_branch.collect_references(out);
            }
            Self::Call { name, args, pos } => {
                out.push(FormulaReferenceIssue {
                    pos: *pos,
                    len: name.len(),
                    function: true,
                    name: name.clone(),
                });
                for arg in args {
                    arg.collect_references(out);
                }
            }
        }
    }

    /// Evaluates the expression with `vars` and `rng`.
    pub fn eval(&self, vars: &Vars, rng: &mut BorlandRng) -> Result<Value, EvalError> {
        match self {
            Self::Number(value) => Ok(Value::Number(*value)),
            Self::Bool(value) => Ok(Value::Bool(*value)),
            Self::Var { name, pos } => vars
                .get(name)
                .copied()
                .ok_or_else(|| EvalError::at(*pos, format!("unknown variable `{name}`"))),
            Self::Unary { op, expr, pos } => {
                let value = expr.eval(vars, rng)?;
                match op {
                    UnaryOp::Neg => Ok(Value::Number(
                        -value.as_number().map_err(|e| e.at_pos(*pos))?,
                    )),
                    UnaryOp::Pos => Ok(Value::Number(
                        value.as_number().map_err(|e| e.at_pos(*pos))?,
                    )),
                    UnaryOp::Not => Ok(Value::Bool(!value.truthy())),
                    UnaryOp::BitNot => {
                        let number = value.as_number().map_err(|e| e.at_pos(*pos))?;
                        Ok(Value::Number((!(number.trunc() as i64)) as f64))
                    }
                }
            }
            Self::Binary {
                op,
                left,
                right,
                pos,
            } => {
                if matches!(op, BinaryOp::And | BinaryOp::Or) {
                    let left_value = left.eval(vars, rng)?;
                    let truthy = left_value.truthy();
                    return match op {
                        BinaryOp::And => {
                            if truthy {
                                Ok(Value::Bool(right.eval(vars, rng)?.truthy()))
                            } else {
                                Ok(Value::Bool(false))
                            }
                        }
                        BinaryOp::Or => {
                            if truthy {
                                Ok(Value::Bool(true))
                            } else {
                                Ok(Value::Bool(right.eval(vars, rng)?.truthy()))
                            }
                        }
                        _ => unreachable!(),
                    };
                }
                let left_value = left.eval(vars, rng)?;
                let right_value = right.eval(vars, rng)?;
                if matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
                    let equal = match (left_value, right_value) {
                        (Value::Bool(a), Value::Bool(b)) => a == b,
                        (Value::Number(a), Value::Number(b)) => a == b,
                        _ => false,
                    };
                    return Ok(Value::Bool(if matches!(op, BinaryOp::Eq) {
                        equal
                    } else {
                        !equal
                    }));
                }
                let a = left_value.as_number().map_err(|e| e.at_pos(*pos))?;
                let b = right_value.as_number().map_err(|e| e.at_pos(*pos))?;
                let value = match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Div => {
                        if b == 0.0 {
                            return Err(EvalError::at(*pos, "division by zero"));
                        }
                        a / b
                    }
                    BinaryOp::Rem => {
                        if b == 0.0 {
                            return Err(EvalError::at(*pos, "division by zero"));
                        }
                        a % b
                    }
                    BinaryOp::Pow => a.powf(b),
                    BinaryOp::Lt => return Ok(Value::Bool(a < b)),
                    BinaryOp::Le => return Ok(Value::Bool(a <= b)),
                    BinaryOp::Gt => return Ok(Value::Bool(a > b)),
                    BinaryOp::Ge => return Ok(Value::Bool(a >= b)),
                    BinaryOp::BitAnd => ((a.trunc() as i64) & (b.trunc() as i64)) as f64,
                    BinaryOp::BitOr => ((a.trunc() as i64) | (b.trunc() as i64)) as f64,
                    BinaryOp::BitXor => ((a.trunc() as i64) ^ (b.trunc() as i64)) as f64,
                    BinaryOp::And | BinaryOp::Or | BinaryOp::Eq | BinaryOp::Ne => unreachable!(),
                };
                Ok(Value::Number(value))
            }
            Self::Ternary {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                if condition.eval(vars, rng)?.truthy() {
                    then_branch.eval(vars, rng)
                } else {
                    else_branch.eval(vars, rng)
                }
            }
            Self::Call { name, args, pos } => {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(arg.eval(vars, rng)?);
                }
                eval_call(name, &values, *pos, rng)
            }
        }
    }
}

fn eval_call(
    name: &str,
    args: &[Value],
    pos: usize,
    rng: &mut BorlandRng,
) -> Result<Value, EvalError> {
    let expect = |count: usize| -> Result<(), EvalError> {
        if args.len() != count {
            Err(EvalError::at(
                pos,
                format!(
                    "function `{name}` expects {count} argument(s), got {}",
                    args.len()
                ),
            ))
        } else {
            Ok(())
        }
    };
    let number = |index: usize| -> Result<f64, EvalError> {
        args[index].as_number().map_err(|error| EvalError {
            pos: Some(pos),
            message: error.message,
        })
    };
    match name {
        "floor" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.floor()))
        }
        "ceil" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.ceil()))
        }
        "trunc" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.trunc()))
        }
        "round" => {
            expect(1)?;
            // EOSERV's rpn_eval_round: floor(x + 0.5).
            Ok(Value::Number((number(0)? + 0.5).floor()))
        }
        "abs" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.abs()))
        }
        "sqrt" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.sqrt()))
        }
        "log" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.log10()))
        }
        "ln" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.ln()))
        }
        "exp" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.exp()))
        }
        "sin" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.sin()))
        }
        "cos" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.cos()))
        }
        "tan" => {
            expect(1)?;
            Ok(Value::Number(number(0)?.tan()))
        }
        "min" => {
            if args.len() < 2 {
                return Err(EvalError::at(
                    pos,
                    "function `min` expects at least 2 arguments",
                ));
            }
            let mut result = number(0)?;
            for index in 1..args.len() {
                result = result.min(number(index)?);
            }
            Ok(Value::Number(result))
        }
        "max" => {
            if args.len() < 2 {
                return Err(EvalError::at(
                    pos,
                    "function `max` expects at least 2 arguments",
                ));
            }
            let mut result = number(0)?;
            for index in 1..args.len() {
                result = result.max(number(index)?);
            }
            Ok(Value::Number(result))
        }
        "clamp" => {
            expect(3)?;
            let value = number(0)?;
            let low = number(1)?;
            let high = number(2)?;
            Ok(Value::Number(value.max(low).min(high)))
        }
        "pow" => {
            expect(2)?;
            Ok(Value::Number(number(0)?.powf(number(1)?)))
        }
        "random" => {
            expect(1)?;
            let raw = number(0)?;
            if !raw.is_finite() {
                return Err(EvalError::at(pos, "random bound is not finite"));
            }
            let bound = raw.trunc();
            if bound < i32::MIN as f64 || bound > i32::MAX as f64 {
                return Err(EvalError::at(pos, "random bound is out of range"));
            }
            if bound < 0.0 {
                return Err(EvalError::at(pos, "random bound must not be negative"));
            }
            Ok(Value::Number(rng.random(bound as i32) as f64))
        }
        "rand" => {
            // EOSERV's util::rand(min,max) is inclusive. The EOSERV converter
            // reports that this uses a different RNG source; this engine uses
            // the deterministic Borland stream for reproducibility.
            expect(2)?;
            let low = number(0)?;
            let high = number(1)?;
            let low_i = low.floor();
            let high_i = high.floor();
            let span = high_i - low_i + 1.0;
            if !span.is_finite() || span <= 0.0 {
                return Err(EvalError::at(pos, "invalid rand range"));
            }
            let fraction = f64::from(rng.lrand()) / 4_294_967_296.0;
            Ok(Value::Number((fraction * span + low_i).trunc()))
        }
        _ => Err(EvalError::at(pos, format!("unknown function `{name}`"))),
    }
}

/// Parses and evaluates an expression.
pub fn eval_str(source: &str, vars: &Vars, rng: &mut BorlandRng) -> Result<Value, FormulaError> {
    let expr = Expr::parse(source)?;
    Ok(expr.eval(vars, rng)?)
}

/// A parse or evaluation error.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FormulaError {
    #[error("{0}")]
    Parse(#[from] ParseError),
    #[error("{0}")]
    Eval(#[from] EvalError),
}

/// The original server's Borland C++Builder 5 random generator.
///
/// Port of `VC/BorlandRandom.cpp:25-71` and `VCI/BorlandRandom.h:32-38`.
/// State is two `u32` halves; a fresh state is `lo = 1, hi = 0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorlandRng {
    lo: u32,
    hi: u32,
}

impl Default for BorlandRng {
    fn default() -> Self {
        Self { lo: 1, hi: 0 }
    }
}

impl BorlandRng {
    pub fn new() -> Self {
        Self::default()
    }

    /// `srand(seed)`: sets `lo = seed, hi = 0` and then draws one `Rand()`.
    pub fn seeded(seed: u32) -> Self {
        let mut rng = Self { lo: seed, hi: 0 };
        rng.seed(seed);
        rng
    }

    /// `srand(seed)` on an existing state.
    pub fn seed(&mut self, seed: u32) {
        self.lo = seed;
        self.hi = 0;
        self.rand();
    }

    pub fn lo(&self) -> u32 {
        self.lo
    }

    pub fn hi(&self) -> u32 {
        self.hi
    }

    pub fn set_state(&mut self, lo: u32, hi: u32) {
        self.lo = lo;
        self.hi = hi;
    }

    /// `rand()`: steps only the low half and returns bits 16..30.
    pub fn rand(&mut self) -> i32 {
        self.lo = self.lo.wrapping_mul(0x015A_4E35).wrapping_add(1);
        ((self.lo >> 16) & 0x7FFF) as i32
    }

    /// `_lrand()`: steps both halves and returns the low 31 bits of the high half.
    pub fn lrand(&mut self) -> u32 {
        let mut state = (u64::from(self.hi) << 32) | u64::from(self.lo);
        state = state
            .wrapping_mul((0x015A_u64 << 32) | 0x4E35)
            .wrapping_add(1);
        self.lo = state as u32;
        self.hi = (state >> 32) as u32;
        self.hi & 0x7FFF_FFFF
    }

    /// `random(num)`: `0 .. num` exclusive (`Lrand() % num`), or 0 for `num == 0`
    /// without consuming a draw.
    pub fn random(&mut self, num: i32) -> i32 {
        if num == 0 {
            return 0;
        }
        let value = self.lrand() as i32;
        value % num
    }
}

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    LParen,
    RParen,
    Comma,
    Question,
    Colon,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    Amp,
    Pipe,
    Caret,
    Tilde,
    End,
}

impl TokenKind {
    fn describe(&self) -> String {
        match self {
            Self::Number(value) => format!("number `{value}`"),
            Self::Ident(name) => format!("identifier `{name}`"),
            Self::Plus => "`+`".into(),
            Self::Minus => "`-`".into(),
            Self::Star => "`*`".into(),
            Self::Slash => "`/`".into(),
            Self::Percent => "`%`".into(),
            Self::LParen => "`(`".into(),
            Self::RParen => "`)`".into(),
            Self::Comma => "`,`".into(),
            Self::Question => "`?`".into(),
            Self::Colon => "`:`".into(),
            Self::Eq => "`==`".into(),
            Self::Ne => "`!=`".into(),
            Self::Lt => "`<`".into(),
            Self::Le => "`<=`".into(),
            Self::Gt => "`>`".into(),
            Self::Ge => "`>=`".into(),
            Self::AndAnd => "`&&`".into(),
            Self::OrOr => "`||`".into(),
            Self::Bang => "`!`".into(),
            Self::Amp => "`&`".into(),
            Self::Pipe => "`|`".into(),
            Self::Caret => "`^`".into(),
            Self::Tilde => "`~`".into(),
            Self::End => "end of expression".into(),
        }
    }
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    pos: usize,
}

fn lex(source: &str) -> Result<Vec<Token>, ParseError> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        let start = index;
        let kind = match byte {
            b'+' => {
                index += 1;
                TokenKind::Plus
            }
            b'-' => {
                index += 1;
                TokenKind::Minus
            }
            b'*' => {
                index += 1;
                TokenKind::Star
            }
            b'/' => {
                index += 1;
                TokenKind::Slash
            }
            b'%' => {
                index += 1;
                TokenKind::Percent
            }
            b'(' => {
                index += 1;
                TokenKind::LParen
            }
            b')' => {
                index += 1;
                TokenKind::RParen
            }
            b',' => {
                index += 1;
                TokenKind::Comma
            }
            b'?' => {
                index += 1;
                TokenKind::Question
            }
            b':' => {
                index += 1;
                TokenKind::Colon
            }
            b'~' => {
                index += 1;
                TokenKind::Tilde
            }
            b'!' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    index += 2;
                    TokenKind::Ne
                } else {
                    index += 1;
                    TokenKind::Bang
                }
            }
            b'=' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    index += 2;
                } else {
                    index += 1;
                }
                TokenKind::Eq
            }
            b'<' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    index += 2;
                    TokenKind::Le
                } else {
                    index += 1;
                    TokenKind::Lt
                }
            }
            b'>' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    index += 2;
                    TokenKind::Ge
                } else {
                    index += 1;
                    TokenKind::Gt
                }
            }
            b'&' => {
                if bytes.get(index + 1) == Some(&b'&') {
                    index += 2;
                    TokenKind::AndAnd
                } else {
                    index += 1;
                    TokenKind::Amp
                }
            }
            b'|' => {
                if bytes.get(index + 1) == Some(&b'|') {
                    index += 2;
                    TokenKind::OrOr
                } else {
                    index += 1;
                    TokenKind::Pipe
                }
            }
            b'^' => {
                index += 1;
                TokenKind::Caret
            }
            b'0'..=b'9' | b'.' => {
                let number_start = index;
                let mut saw_digit = false;
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    saw_digit = true;
                    index += 1;
                }
                if index < bytes.len() && bytes[index] == b'.' {
                    index += 1;
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        saw_digit = true;
                        index += 1;
                    }
                }
                if !saw_digit {
                    return Err(ParseError::new(number_start, "invalid number literal"));
                }
                if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
                    let mut cursor = index + 1;
                    if cursor < bytes.len() && (bytes[cursor] == b'+' || bytes[cursor] == b'-') {
                        cursor += 1;
                    }
                    let digit_start = cursor;
                    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
                        cursor += 1;
                    }
                    if cursor == digit_start {
                        return Err(ParseError::new(
                            number_start,
                            "invalid exponent in number literal",
                        ));
                    }
                    index = cursor;
                }
                let text = &source[number_start..index];
                let value = text
                    .parse::<f64>()
                    .map_err(|_| ParseError::new(number_start, "invalid number literal"))?;
                TokenKind::Number(value)
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                TokenKind::Ident(source[start..index].to_owned())
            }
            _ => {
                let ch = source[start..].chars().next().unwrap_or('?');
                return Err(ParseError::new(
                    start,
                    format!("unexpected character `{ch}`"),
                ));
            }
        };
        tokens.push(Token { kind, pos: start });
    }
    tokens.push(Token {
        kind: TokenKind::End,
        pos: source.len(),
    });
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.index.min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        if self.index < self.tokens.len() - 1 {
            self.index += 1;
        }
        token
    }

    fn expect(
        &mut self,
        kind: fn(&TokenKind) -> bool,
        expected: &str,
    ) -> Result<Token, ParseError> {
        let token = self.peek().clone();
        if kind(&token.kind) {
            self.advance();
            Ok(token)
        } else {
            Err(ParseError::new(
                token.pos,
                format!("expected {expected}, found {}", token.kind.describe()),
            ))
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr, ParseError> {
        let condition = self.parse_or()?;
        if matches!(self.peek().kind, TokenKind::Question) {
            let pos = self.advance().pos;
            let then_branch = self.parse_expr()?;
            self.expect(|kind| matches!(kind, TokenKind::Colon), "`:`")?;
            let else_branch = self.parse_expr()?;
            Ok(Expr::Ternary {
                condition: Box::new(condition),
                then_branch: Box::new(then_branch),
                else_branch: Box::new(else_branch),
                pos,
            })
        } else {
            Ok(condition)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while matches!(self.peek().kind, TokenKind::OrOr) {
            let pos = self.advance().pos;
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_equality()?;
        while matches!(self.peek().kind, TokenKind::AndAnd) {
            let pos = self.advance().pos;
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Eq => BinaryOp::Eq,
                TokenKind::Ne => BinaryOp::Ne,
                _ => break,
            };
            let pos = self.advance().pos;
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::Le => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::Ge => BinaryOp::Ge,
                _ => break,
            };
            let pos = self.advance().pos;
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                TokenKind::Amp => BinaryOp::BitAnd,
                TokenKind::Pipe => BinaryOp::BitOr,
                TokenKind::Caret => BinaryOp::BitXor,
                _ => break,
            };
            let pos = self.advance().pos;
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Rem,
                _ => break,
            };
            let pos = self.advance().pos;
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        let op = match self.peek().kind {
            TokenKind::Minus => Some(UnaryOp::Neg),
            TokenKind::Plus => Some(UnaryOp::Pos),
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::Tilde => Some(UnaryOp::BitNot),
            _ => None,
        };
        if let Some(op) = op {
            let pos = self.advance().pos;
            let expr = self.parse_unary()?;
            Ok(Expr::Unary {
                op,
                expr: Box::new(expr),
                pos,
            })
        } else {
            self.parse_primary()
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let token = self.advance();
        match token.kind {
            TokenKind::Number(value) => Ok(Expr::Number(value)),
            TokenKind::Ident(name) => {
                if matches!(self.peek().kind, TokenKind::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    if !matches!(self.peek().kind, TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if args.len() > MAX_FUNCTION_ARGS {
                                return Err(ParseError::new(
                                    token.pos,
                                    format!("too many arguments to `{name}`"),
                                ));
                            }
                            if matches!(self.peek().kind, TokenKind::Comma) {
                                self.advance();
                                continue;
                            }
                            break;
                        }
                    }
                    self.expect(|kind| matches!(kind, TokenKind::RParen), "`)`")?;
                    Ok(Expr::Call {
                        name,
                        args,
                        pos: token.pos,
                    })
                } else if name == "true" {
                    Ok(Expr::Bool(true))
                } else if name == "false" {
                    Ok(Expr::Bool(false))
                } else {
                    Ok(Expr::Var {
                        name,
                        pos: token.pos,
                    })
                }
            }
            TokenKind::LParen => {
                let expr = self.parse_expr()?;
                self.expect(|kind| matches!(kind, TokenKind::RParen), "`)`")?;
                Ok(expr)
            }
            other => Err(ParseError::new(
                token.pos,
                format!("expected expression, found {}", other.describe()),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, f64)]) -> Vars {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::Number(*value)))
            .collect()
    }

    fn eval(expr: &str, pairs: &[(&str, f64)]) -> Value {
        let mut rng = BorlandRng::seeded(1);
        eval_str(expr, &vars(pairs), &mut rng).expect("expression evaluates")
    }

    #[test]
    fn arithmetic_precedence_functions_and_ternary() {
        assert_eq!(eval("1 + 2 * 3", &[]), Value::Number(7.0));
        assert_eq!(eval("(1 + 2) * 3", &[]), Value::Number(9.0));
        assert_eq!(eval("floor(7 / 3)", &[]), Value::Number(2.0));
        assert_eq!(eval("trunc(-7 / 3)", &[]), Value::Number(-2.0));
        assert_eq!(eval("ceil(7 / 3)", &[]), Value::Number(3.0));
        assert_eq!(eval("clamp(5, 0, 3)", &[]), Value::Number(3.0));
        assert_eq!(eval("min(4, 2) + max(4, 2)", &[]), Value::Number(6.0));
        assert_eq!(eval("pow(2, 10)", &[]), Value::Number(1024.0));
        assert_eq!(eval("2 < 3 ? 10 : 20", &[]), Value::Number(10.0));
        assert_eq!(eval("true && !false", &[]), Value::Bool(true));
        assert_eq!(eval("false || 0 ? 1 : 2", &[]), Value::Number(2.0));
        assert_eq!(eval("x * 2", &[("x", 21.0)]), Value::Number(42.0));
    }

    #[test]
    fn parser_reports_positions_and_messages() {
        assert_eq!(
            Expr::parse("1 +"),
            Err(ParseError::new(
                3,
                "expected expression, found end of expression"
            ))
        );
        let err = Expr::parse("1 + @").unwrap_err();
        assert_eq!(err.pos, 4);
        assert!(err.message.contains("unexpected character"), "{err}");
        let err = Expr::parse("foo(1, 2").unwrap_err();
        assert_eq!(err.pos, 8);
        assert!(err.message.contains("expected `)`"), "{err}");
        let err = Expr::parse("1 ? 2 3").unwrap_err();
        assert_eq!(err.pos, 6);
        assert!(err.message.contains("expected `:`"), "{err}");
        let parsed = Expr::parse("missing + 1").unwrap();
        let mut rng = BorlandRng::seeded(1);
        let eval_err = parsed.eval(&vars(&[]), &mut rng).unwrap_err();
        assert!(eval_err.message.contains("unknown variable `missing`"));
    }

    #[test]
    fn short_circuit_ternary_does_not_draw_random() {
        let mut rng = BorlandRng::seeded(7);
        let before = rng.clone();
        let result = eval_str("false ? random(10) : 5", &vars(&[]), &mut rng).unwrap();
        assert_eq!(result, Value::Number(5.0));
        assert_eq!(rng, before, "the untaken branch consumed no RNG draw");
        let _ = eval_str("true ? 5 : random(10)", &vars(&[]), &mut rng).unwrap();
        assert_eq!(rng, before);
    }

    #[test]
    fn borland_rng_matches_reference_algorithm() {
        // Reference sequence computed from VC/BorlandRandom.cpp:25-71:
        // fresh state lo=1, hi=0; random(100) calls Lrand() then % 100.
        let mut rng = BorlandRng::new();
        assert_eq!((rng.lo(), rng.hi()), (1, 0));
        // Hand-computed from the two-half multiply:
        // (0 << 32 | 1) * 0x0000015A00004E35 + 1 = 0x0000015A00004E36
        // hi = 0x15A, lo = 0x4E36; masked hi & 0x7fffffff = 0x15A = 346.
        assert_eq!(rng.random(100), 46);
        assert_eq!((rng.lo(), rng.hi()), (0x4E36, 0x15A));

        // random(0) does not advance.
        let before = rng.clone();
        assert_eq!(rng.random(0), 0);
        assert_eq!(rng, before);

        // srand sets lo=seed, hi=0 and draws one Rand().
        let seeded = BorlandRng::seeded(1);
        assert_eq!(seeded.lo(), 0x015A_4E35u32.wrapping_add(1));
        assert_eq!(seeded.hi(), 0);
        let mut expected = BorlandRng::new();
        expected.seed(1);
        assert_eq!(seeded, expected);
    }

    #[test]
    fn rng_sequence_known_seed() {
        // Fixed expected values from the algorithm in BorlandRandom.cpp:25-71
        // for srand(42), then four random(1000) draws.
        let mut rng = BorlandRng::seeded(42);
        let draws: Vec<i32> = (0..4).map(|_| rng.random(1000)).collect();
        // Recompute independently with u64 arithmetic to pin the algorithm.
        let mut lo = 42u64 as u32;
        let mut hi = 0u32;
        lo = lo.wrapping_mul(0x015A_4E35).wrapping_add(1);
        let mut expected = Vec::new();
        for _ in 0..4 {
            let mut s = ((hi as u64) << 32) | lo as u64;
            s = s.wrapping_mul((0x015A_u64 << 32) | 0x4E35).wrapping_add(1);
            lo = s as u32;
            hi = (s >> 32) as u32;
            expected.push(((hi & 0x7FFF_FFFF) as i32) % 1000);
        }
        assert_eq!(draws, expected);
        assert_eq!(draws, vec![409, 596, 481, 670]);
    }
}
