//! EOSERV `formulas.ini` RPN conversion (M4.5 F6, `docs/combat.md` §6).
//!
//! EOSERV parses whitespace-separated postfix tokens and evaluates them with
//! reversed operand order: `a b op` computes `b op a` and `A B C ?` computes
//! `C ? B : A` (`../etheos/src/util/rpn.cpp:41-180`). The converters here
//! keep that exact convention so the emitted file works with EOSERV rather
//! than with conventional postfix.
//!
//! Constructs EOSERV cannot express (or expresses with a different RNG or
//! numeric semantic) are listed in [`Converted::losses`]; they are never
//! silently dropped.

use std::collections::BTreeMap;
use std::fmt;

use thiserror::Error;

use crate::formula::{BinaryOp, Expr, FormulaError, ParseError, UnaryOp};
use crate::formulas::{FormulaField, Formulas, StatField};

/// A conversion difference the user should know about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionLoss {
    pub construct: String,
    pub reason: String,
}

impl ConversionLoss {
    pub fn new(construct: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            construct: construct.into(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ConversionLoss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.construct, self.reason)
    }
}

/// Converted text and any semantic losses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub text: String,
    pub losses: Vec<ConversionLoss>,
}

/// The result of exporting a [`Formulas`] model to EOSERV `formulas.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EoservIniExport {
    pub text: String,
    pub losses: Vec<ConversionLoss>,
}

/// Errors parsing EOSERV RPN or the ini text.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EoservError {
    #[error("EOSERV RPN stack underflow at token `{token}`")]
    StackUnderflow { token: String },
    #[error("EOSERV RPN has {remaining} leftover value(s) after parsing")]
    LeftoverValues { remaining: usize },
    #[error("invalid EOSERV number `{token}` at token {token_index}")]
    InvalidNumber { token: String, token_index: usize },
    #[error("unsupported EOSERV function `{name}`")]
    UnsupportedFunction { name: String },
    #[error("invalid EOSERV expression: {0}")]
    Syntax(String),
    #[error(transparent)]
    Formula(#[from] FormulaError),
}

impl From<ParseError> for EoservError {
    fn from(error: ParseError) -> Self {
        Self::Formula(FormulaError::Parse(error))
    }
}

/// The EOSERV `formulas.ini` key for a named EO Studio formula, when one exists.
pub fn eoserv_key_for_formula(name: &str) -> Option<&'static str> {
    match name {
        "hp" => Some("hp"),
        "tp" => Some("tp"),
        "sp" => Some("sp"),
        "max_weight" => Some("weight"),
        "hit_rate" => Some("hit_rate"),
        "damage" => Some("damage"),
        _ => None,
    }
}

/// The EOSERV `formulas.ini` key for a class stat group field.
pub fn eoserv_key_for_group(id: u32, stat: StatField) -> String {
    let suffix = match stat {
        StatField::Damage => "damage",
        StatField::Accuracy => "accuracy",
        StatField::Evade => "evade",
        StatField::Armor => "defence",
    };
    format!("class.{id}.{suffix}")
}

/// Resolves an EOSERV `formulas.ini` key back to an EO Studio formula field.
pub fn formula_field_for_eoserv_key(key: &str) -> Option<FormulaField> {
    if let Some(rest) = key.strip_prefix("class.") {
        let (id, stat) = rest.split_once('.')?;
        let id = id.parse::<u32>().ok()?;
        let stat = match stat {
            "damage" => StatField::Damage,
            "accuracy" => StatField::Accuracy,
            "evade" => StatField::Evade,
            "defence" => StatField::Armor,
            _ => return None,
        };
        return Some(FormulaField::StatGroup { id, stat });
    }
    let name = match key {
        "hp" => "hp",
        "tp" => "tp",
        "sp" => "sp",
        "weight" => "max_weight",
        "hit_rate" => "hit_rate",
        "damage" => "damage",
        _ => return None,
    };
    Some(FormulaField::Named(name.to_owned()))
}

/// Parses an EOSERV RPN line into an [`Expr`].
pub fn eoserv_rpn_to_expr(rpn: &str) -> Result<(Expr, Vec<ConversionLoss>), EoservError> {
    let tokens: Vec<&str> = rpn.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(EoservError::Syntax("empty RPN expression".to_owned()));
    }
    let mut stack: Vec<Expr> = Vec::new();
    let mut losses = Vec::new();

    let pop = |stack: &mut Vec<Expr>, token: &str| -> Result<Expr, EoservError> {
        stack.pop().ok_or_else(|| EoservError::StackUnderflow {
            token: token.to_owned(),
        })
    };

    for (token_index, token) in tokens.iter().copied().enumerate() {
        if let Some(kind) = eoserv_operator(token) {
            match kind {
                RpnKind::Unary(op) => {
                    let arg = pop(&mut stack, token)?;
                    if matches!(op, UnaryOp::BitNot) {
                        losses.push(ConversionLoss::new(
                            token,
                            "EOSERV bitwise operators round operands with floor(x+0.5); EO Studio bitwise operators truncate",
                        ));
                    }
                    stack.push(Expr::Unary {
                        op,
                        expr: Box::new(arg),
                        pos: token_index,
                    });
                }
                RpnKind::Binary(op) => {
                    let left = pop(&mut stack, token)?;
                    let right = pop(&mut stack, token)?;
                    if matches!(
                        op,
                        BinaryOp::Rem | BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor
                    ) {
                        losses.push(ConversionLoss::new(
                            token,
                            "EOSERV modulo/bitwise operators round operands with floor(x+0.5); EO Studio uses truncation/floating remainder",
                        ));
                    }
                    stack.push(Expr::Binary {
                        op,
                        left: Box::new(left),
                        right: Box::new(right),
                        pos: token_index,
                    });
                }
                RpnKind::Call1(name) => {
                    let arg = pop(&mut stack, token)?;
                    stack.push(Expr::Call {
                        name: name.to_owned(),
                        args: vec![arg],
                        pos: token_index,
                    });
                }
                RpnKind::Call2(name) => {
                    let first = pop(&mut stack, token)?;
                    let second = pop(&mut stack, token)?;
                    if name == "rand" {
                        losses.push(ConversionLoss::new(
                            token,
                            "EOSERV rand uses the host rand() source; the EO Studio engine uses the deterministic Borland RNG",
                        ));
                    }
                    stack.push(Expr::Call {
                        name: name.to_owned(),
                        args: vec![first, second],
                        pos: token_index,
                    });
                }
                RpnKind::Ternary => {
                    let condition = pop(&mut stack, token)?;
                    let then_branch = pop(&mut stack, token)?;
                    let else_branch = pop(&mut stack, token)?;
                    stack.push(Expr::Ternary {
                        condition: Box::new(condition),
                        then_branch: Box::new(then_branch),
                        else_branch: Box::new(else_branch),
                        pos: token_index,
                    });
                }
            }
            continue;
        }
        if let Ok(number) = token.parse::<f64>() {
            stack.push(Expr::Number(number));
            continue;
        }
        if token
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        {
            stack.push(Expr::Var {
                name: token.to_owned(),
                pos: token_index,
            });
            continue;
        }
        return Err(EoservError::InvalidNumber {
            token: token.to_owned(),
            token_index,
        });
    }
    if stack.len() != 1 {
        return Err(EoservError::LeftoverValues {
            remaining: stack.len(),
        });
    }
    Ok((stack.pop().expect("one value"), losses))
}

/// Converts an EOSERV RPN line to an EO Studio infix expression.
pub fn eoserv_rpn_to_infix(rpn: &str) -> Result<Converted, EoservError> {
    let (expr, losses) = eoserv_rpn_to_expr(rpn)?;
    Ok(Converted {
        text: emit_infix(&expr),
        losses,
    })
}

/// Converts an EO Studio infix expression to EOSERV RPN.
pub fn infix_to_eoserv_rpn(infix: &str) -> Result<Converted, EoservError> {
    let expr = Expr::parse(infix)?;
    let mut losses = Vec::new();
    let lowered = lower_for_eoserv(&expr, &mut losses);
    let mut tokens = Vec::new();
    emit_rpn(&lowered, &mut tokens);
    Ok(Converted {
        text: tokens.join(" "),
        losses,
    })
}

/// Evaluates EOSERV RPN with EOSERV's double arithmetic and reversed operand
/// order (`../etheos/src/util/rpn.cpp:41-180`). Used by conversion tests.
pub fn eoserv_eval_rpn(rpn: &str, vars: &BTreeMap<String, f64>) -> Result<f64, EoservError> {
    const EPS: f64 = 0.0001;
    const EPS2: f64 = 0.00005;
    let mut args: Vec<f64> = Vec::new();
    for token in rpn.split_whitespace() {
        let pop = |args: &mut Vec<f64>| -> Result<f64, EoservError> {
            args.pop().ok_or_else(|| EoservError::StackUnderflow {
                token: token.to_owned(),
            })
        };
        let unary = |args: &mut Vec<f64>, f: fn(f64) -> f64| -> Result<(), EoservError> {
            let a = pop(args)?;
            args.push(f(a));
            Ok(())
        };
        let binary = |args: &mut Vec<f64>, f: fn(f64, f64) -> f64| -> Result<(), EoservError> {
            let a = pop(args)?;
            let b = pop(args)?;
            args.push(f(a, b));
            Ok(())
        };
        match token {
            "+" | "add" => binary(&mut args, |a, b| a + b)?,
            "-" | "sub" => binary(&mut args, |a, b| a - b)?,
            "*" | "mul" => binary(&mut args, |a, b| a * b)?,
            "/" | "div" => binary(&mut args, |a, b| a / b)?,
            "%" | "mod" => binary(&mut args, |a, b| {
                let a = (a + 0.5).floor() as i64;
                let b = (b + 0.5).floor() as i64;
                (a % b) as f64
            })?,
            "&" | "and" => binary(&mut args, |a, b| {
                (((a + 0.5).floor() as i64) & ((b + 0.5).floor() as i64)) as f64
            })?,
            "|" | "or" => binary(&mut args, |a, b| {
                (((a + 0.5).floor() as i64) | ((b + 0.5).floor() as i64)) as f64
            })?,
            "^" | "xor" => binary(&mut args, |a, b| {
                (((a + 0.5).floor() as i64) ^ ((b + 0.5).floor() as i64)) as f64
            })?,
            "~" | "not" => unary(&mut args, |a| (!((a + 0.5).floor() as i64)) as f64)?,
            "pow" => binary(&mut args, |a, b| a.powf(b))?,
            "sqrt" => unary(&mut args, f64::sqrt)?,
            "log" => unary(&mut args, f64::log10)?,
            "exp" => unary(&mut args, f64::exp)?,
            "ln" => unary(&mut args, f64::ln)?,
            "sin" => unary(&mut args, f64::sin)?,
            "cos" => unary(&mut args, f64::cos)?,
            "tan" => unary(&mut args, f64::tan)?,
            "ceil" => unary(&mut args, f64::ceil)?,
            "round" => unary(&mut args, |a| (a + 0.5).floor())?,
            "floor" => unary(&mut args, f64::floor)?,
            "min" => binary(&mut args, f64::min)?,
            "max" => binary(&mut args, f64::max)?,
            "rand" => {
                return Err(EoservError::UnsupportedFunction {
                    name: "rand (host RNG is not available in the deterministic evaluator)".into(),
                });
            }
            "<" | "lt" => binary(&mut args, |a, b| if a < b - EPS { 1.0 } else { 0.0 })?,
            "lte" | "<=" => binary(&mut args, |a, b| if a <= b + EPS { 1.0 } else { 0.0 })?,
            "=" | "eq" => binary(&mut args, |a, b| {
                if a >= b - EPS2 && a <= b + EPS2 {
                    1.0
                } else {
                    0.0
                }
            })?,
            "gte" | ">=" => binary(&mut args, |a, b| if a >= b - EPS { 1.0 } else { 0.0 })?,
            ">" | "gt" => binary(&mut args, |a, b| if a > b + EPS { 1.0 } else { 0.0 })?,
            "?" | "iif" => {
                let c = pop(&mut args)?;
                let t = pop(&mut args)?;
                let e = pop(&mut args)?;
                args.push(if (c + 0.5).floor() != 0.0 { t } else { e });
            }
            name => {
                if let Some(value) = vars.get(name) {
                    args.push(*value);
                } else if let Ok(number) = token.parse::<f64>() {
                    args.push(number);
                } else {
                    return Err(EoservError::InvalidNumber {
                        token: token.to_owned(),
                        token_index: 0,
                    });
                }
            }
        }
    }
    if args.len() != 1 {
        return Err(EoservError::LeftoverValues {
            remaining: args.len(),
        });
    }
    Ok(args[0])
}

/// Parses an EOSERV `formulas.ini` into active `key = value` lines.
pub fn parse_eoserv_ini(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim_end();
        if key.is_empty() || key == "REQUIRE" || key == "INCLUDE" || key == "INCLUDE_NOWARN" {
            continue;
        }
        out.push((key.to_owned(), value.trim_start().to_owned()));
    }
    out
}

/// Exports the project formulas to EOSERV `formulas.ini`.
///
/// Only EOSERV's documented keys are written (`hp`, `tp`, `sp`, `weight`,
/// `hit_rate`, `damage`, and `class.<id>.{damage,accuracy,evade,defence}`);
/// every other model formula and every unconvertible construct produces a
/// loss entry instead of being silently omitted or changed.
pub fn formulas_to_eoserv_ini(formulas: &Formulas) -> EoservIniExport {
    let mut text = String::new();
    text.push_str("# Formulas used by EOSERV / etheos, written by EO Studio as RPN tokens.\n");
    text.push_str("# EOSERV evaluates RPN with reversed operand order (`a b op` = `b op a`).\n");
    let mut losses = Vec::new();

    for name in &formulas.formulas.keys().cloned().collect::<Vec<_>>() {
        let Some(key) = eoserv_key_for_formula(name) else {
            losses.push(ConversionLoss::new(
                format!("formula `{name}`"),
                "EOSERV formulas.ini has no key for this formula; omitted",
            ));
            continue;
        };
        let expr = formulas.formulas[name].expr.as_str();
        match infix_to_eoserv_rpn(expr) {
            Ok(converted) => {
                let prefix = format!("formula `{name}`");
                for loss in converted.losses {
                    losses.push(ConversionLoss::new(
                        format!("{prefix} ({})", loss.construct),
                        loss.reason,
                    ));
                }
                let mapped = map_eoserv_variables(&converted.text, name, &mut losses);
                text.push_str(key);
                text.push_str(" = ");
                text.push_str(&mapped);
                text.push('\n');
            }
            Err(error) => {
                losses.push(ConversionLoss::new(
                    format!("formula `{name}`"),
                    format!("cannot convert to EOSERV RPN: {error}"),
                ));
            }
        }
    }
    for (id, group) in &formulas.stat_groups {
        let fields = [
            (StatField::Damage, &group.damage),
            (StatField::Accuracy, &group.accuracy),
            (StatField::Evade, &group.evade),
            (StatField::Armor, &group.armor),
        ];
        for (stat, expr) in fields {
            let key = eoserv_key_for_group(*id, stat);
            match infix_to_eoserv_rpn(expr) {
                Ok(converted) => {
                    for loss in converted.losses {
                        losses.push(ConversionLoss::new(
                            format!("{key} ({})", loss.construct),
                            loss.reason,
                        ));
                    }
                    let mapped = map_eoserv_variables(&converted.text, &key, &mut losses);
                    text.push_str(&key);
                    text.push_str(" = ");
                    text.push_str(&mapped);
                    text.push('\n');
                }
                Err(error) => {
                    losses.push(ConversionLoss::new(
                        format!("`{key}`"),
                        format!("cannot convert to EOSERV RPN: {error}"),
                    ));
                }
            }
        }
    }
    EoservIniExport { text, losses }
}

fn map_eoserv_variables(rpn: &str, context: &str, losses: &mut Vec<ConversionLoss>) -> String {
    let mut mapped = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for token in rpn.split_whitespace() {
        let replacement = match token {
            "adj_str" => "str",
            "adj_int" => "int",
            "adj_wis" => "wis",
            "adj_agi" => "agi",
            "adj_con" => "con",
            "adj_cha" => "cha",
            other => other,
        };
        if is_variable_token(token)
            && !is_eoserv_variable(replacement)
            && !seen.contains(&replacement.to_owned())
        {
            seen.push(replacement.to_owned());
            losses.push(ConversionLoss::new(
                format!("`{context}` variable `{token}`"),
                "EOSERV does not supply this variable to formulas.ini formulas",
            ));
        }
        mapped.push(replacement.to_owned());
    }
    mapped.join(" ")
}

fn is_variable_token(token: &str) -> bool {
    if token.parse::<f64>().is_ok() {
        return false;
    }
    if eoserv_operator(token).is_some() {
        return false;
    }
    token
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
}

fn is_eoserv_variable(name: &str) -> bool {
    matches!(
        name,
        "str"
            | "int"
            | "wis"
            | "agi"
            | "con"
            | "cha"
            | "base_str"
            | "base_int"
            | "base_wis"
            | "base_agi"
            | "base_con"
            | "base_cha"
            | "level"
            | "experience"
            | "hp"
            | "maxhp"
            | "tp"
            | "maxtp"
            | "maxsp"
            | "weight"
            | "maxweight"
            | "karma"
            | "mindam"
            | "maxdam"
            | "accuracy"
            | "evade"
            | "armor"
            | "damage"
            | "critical"
            | "modifier"
            | "sitting"
            | "admin"
            | "bot"
            | "usage"
            | "class"
            | "gender"
            | "race"
            | "hairstyle"
            | "haircolor"
            | "mapid"
            | "x"
            | "y"
            | "direction"
            | "hidden"
            | "whispers"
            | "goldbank"
            | "statpoints"
            | "skillpoints"
            | "npc"
            | "display_str"
            | "display_int"
            | "display_wis"
            | "display_agi"
            | "display_con"
            | "display_cha"
    ) || name.starts_with("target_")
}

/// Converts an EOSERV `formulas.ini` into the project model.
///
/// Existing default formulas that EOSERV does not name stay at their defaults;
/// keys that map to model formulas/stat groups replace their expressions.
/// Unknown keys are kept as extra named formulas so no data is lost.
pub fn formulas_from_eoserv_ini(
    text: &str,
) -> Result<(Formulas, Vec<ConversionLoss>), EoservError> {
    let mut formulas = Formulas::defaults();
    let mut losses = Vec::new();
    for (key, value) in parse_eoserv_ini(text) {
        let converted = eoserv_rpn_to_infix(&value)?;
        for loss in converted.losses {
            losses.push(ConversionLoss::new(
                format!("`{key}` ({})", loss.construct),
                loss.reason,
            ));
        }
        if let Some(field) = formula_field_for_eoserv_key(&key) {
            if let FormulaField::StatGroup { id, .. } = &field
                && !formulas.stat_groups.contains_key(id)
            {
                formulas.stat_groups.insert(
                    *id,
                    crate::formulas::StatGroup {
                        doc: format!("Stat group {id} imported from EOSERV formulas.ini."),
                        damage: "0".to_owned(),
                        accuracy: "0".to_owned(),
                        evade: "0".to_owned(),
                        armor: "0".to_owned(),
                    },
                );
            }
            formulas.set(&field, converted.text);
        } else {
            formulas.formulas.insert(
                key.clone(),
                crate::formulas::FormulaDef {
                    expr: converted.text,
                    doc: format!("Imported from EOSERV formulas.ini key `{key}`."),
                },
            );
        }
    }
    Ok((formulas, losses))
}

#[derive(Debug, Clone, Copy)]
enum RpnKind {
    Unary(UnaryOp),
    Binary(BinaryOp),
    Call1(&'static str),
    Call2(&'static str),
    Ternary,
}

fn eoserv_operator(token: &str) -> Option<RpnKind> {
    Some(match token {
        "+" | "add" => RpnKind::Binary(BinaryOp::Add),
        "-" | "sub" => RpnKind::Binary(BinaryOp::Sub),
        "*" | "mul" => RpnKind::Binary(BinaryOp::Mul),
        "/" | "div" => RpnKind::Binary(BinaryOp::Div),
        "%" | "mod" => RpnKind::Binary(BinaryOp::Rem),
        "&" | "and" => RpnKind::Binary(BinaryOp::BitAnd),
        "|" | "or" => RpnKind::Binary(BinaryOp::BitOr),
        "^" | "xor" => RpnKind::Binary(BinaryOp::BitXor),
        "~" | "not" => RpnKind::Unary(UnaryOp::BitNot),
        "pow" => RpnKind::Call2("pow"),
        "sqrt" => RpnKind::Call1("sqrt"),
        "log" => RpnKind::Call1("log"),
        "exp" => RpnKind::Call1("exp"),
        "ln" => RpnKind::Call1("ln"),
        "sin" => RpnKind::Call1("sin"),
        "cos" => RpnKind::Call1("cos"),
        "tan" => RpnKind::Call1("tan"),
        "ceil" => RpnKind::Call1("ceil"),
        "round" => RpnKind::Call1("round"),
        "floor" => RpnKind::Call1("floor"),
        "rand" => RpnKind::Call2("rand"),
        "min" => RpnKind::Call2("min"),
        "max" => RpnKind::Call2("max"),
        "<" | "lt" => RpnKind::Binary(BinaryOp::Lt),
        "lte" | "<=" => RpnKind::Binary(BinaryOp::Le),
        "=" | "eq" => RpnKind::Binary(BinaryOp::Eq),
        "gte" | ">=" => RpnKind::Binary(BinaryOp::Ge),
        ">" | "gt" => RpnKind::Binary(BinaryOp::Gt),
        "?" | "iif" => RpnKind::Ternary,
        _ => return None,
    })
}

fn emit_infix(expr: &Expr) -> String {
    match expr {
        Expr::Number(value) => format_number(*value),
        Expr::Bool(value) => value.to_string(),
        Expr::Var { name, .. } => name.clone(),
        Expr::Unary { op, expr, .. } => {
            let inner = emit_infix(expr);
            match op {
                UnaryOp::Neg => format!("(-{inner})"),
                UnaryOp::Pos => format!("(+{inner})"),
                UnaryOp::Not => format!("(!{inner})"),
                UnaryOp::BitNot => format!("(~{inner})"),
            }
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            let symbol = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::Pow => "^",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::And => "&&",
                BinaryOp::Or => "||",
                BinaryOp::BitAnd => "&",
                BinaryOp::BitOr => "|",
                BinaryOp::BitXor => "^",
            };
            format!("({} {symbol} {})", emit_infix(left), emit_infix(right))
        }
        Expr::Ternary {
            condition,
            then_branch,
            else_branch,
            ..
        } => format!(
            "({} ? {} : {})",
            emit_infix(condition),
            emit_infix(then_branch),
            emit_infix(else_branch)
        ),
        Expr::Call { name, args, .. } => {
            let args: Vec<String> = args.iter().map(emit_infix).collect();
            format!("{name}({})", args.join(", "))
        }
    }
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_owned()
    } else if value.is_finite() && value.fract() == 0.0 && value.abs() < 1.0e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Lowers constructs EOSERV does not have into EOSERV-expressible AST nodes
/// and records a loss entry for every lowering or semantic difference.
fn lower_for_eoserv(expr: &Expr, losses: &mut Vec<ConversionLoss>) -> Expr {
    match expr {
        Expr::Number(_) => expr.clone(),
        Expr::Bool(value) => {
            losses.push(ConversionLoss::new(
                "boolean literal",
                "EOSERV has no boolean type; emitted as 1/0",
            ));
            Expr::Number(if *value { 1.0 } else { 0.0 })
        }
        Expr::Var { name, pos } => Expr::Var {
            name: match name.as_str() {
                "adj_str" => "str".to_owned(),
                "adj_int" => "int".to_owned(),
                "adj_wis" => "wis".to_owned(),
                "adj_agi" => "agi".to_owned(),
                "adj_con" => "con".to_owned(),
                "adj_cha" => "cha".to_owned(),
                _ => name.clone(),
            },
            pos: *pos,
        },
        Expr::Unary { op, expr, pos } => {
            let inner = lower_for_eoserv(expr, losses);
            match op {
                UnaryOp::Pos => inner,
                UnaryOp::Neg => {
                    losses.push(ConversionLoss::new(
                        "unary `-`",
                        "EOSERV has no unary minus; emitted as `0 - x`",
                    ));
                    Expr::Binary {
                        op: BinaryOp::Sub,
                        left: Box::new(Expr::Number(0.0)),
                        right: Box::new(inner),
                        pos: *pos,
                    }
                }
                UnaryOp::Not => {
                    losses.push(ConversionLoss::new(
                        "logical `!`",
                        "EOSERV has no logical operators; emitted as 0/1 ternary",
                    ));
                    Expr::Ternary {
                        condition: Box::new(inner),
                        then_branch: Box::new(Expr::Number(0.0)),
                        else_branch: Box::new(Expr::Number(1.0)),
                        pos: *pos,
                    }
                }
                UnaryOp::BitNot => {
                    losses.push(ConversionLoss::new(
                        "bitwise `~`",
                        "EOSERV bitwise not rounds with floor(x+0.5) while EO Studio truncates",
                    ));
                    Expr::Unary {
                        op: UnaryOp::BitNot,
                        expr: Box::new(inner),
                        pos: *pos,
                    }
                }
            }
        }
        Expr::Binary {
            op,
            left,
            right,
            pos,
        } => {
            let left_l = lower_for_eoserv(left, losses);
            let right_l = lower_for_eoserv(right, losses);
            match op {
                BinaryOp::And => {
                    losses.push(ConversionLoss::new(
                        "logical `&&`",
                        "EOSERV has no logical operators; emitted as a 0/1 ternary",
                    ));
                    Expr::Ternary {
                        condition: Box::new(left_l),
                        then_branch: Box::new(Expr::Ternary {
                            condition: Box::new(right_l),
                            then_branch: Box::new(Expr::Number(1.0)),
                            else_branch: Box::new(Expr::Number(0.0)),
                            pos: *pos,
                        }),
                        else_branch: Box::new(Expr::Number(0.0)),
                        pos: *pos,
                    }
                }
                BinaryOp::Or => {
                    losses.push(ConversionLoss::new(
                        "logical `||`",
                        "EOSERV has no logical operators; emitted as a 0/1 ternary",
                    ));
                    Expr::Ternary {
                        condition: Box::new(left_l),
                        then_branch: Box::new(Expr::Number(1.0)),
                        else_branch: Box::new(Expr::Ternary {
                            condition: Box::new(right_l),
                            then_branch: Box::new(Expr::Number(1.0)),
                            else_branch: Box::new(Expr::Number(0.0)),
                            pos: *pos,
                        }),
                        pos: *pos,
                    }
                }
                BinaryOp::Ne => {
                    losses.push(ConversionLoss::new(
                        "operator `!=`",
                        "EOSERV has no not-equal operator; emitted as `1 - (a = b)`",
                    ));
                    Expr::Binary {
                        op: BinaryOp::Sub,
                        left: Box::new(Expr::Number(1.0)),
                        right: Box::new(Expr::Binary {
                            op: BinaryOp::Eq,
                            left: Box::new(left_l),
                            right: Box::new(right_l),
                            pos: *pos,
                        }),
                        pos: *pos,
                    }
                }
                BinaryOp::Rem | BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor => {
                    losses.push(ConversionLoss::new(
                        format!("operator `{}`", binary_symbol(*op)),
                        "EOSERV modulo/bitwise operators round operands with floor(x+0.5); EO Studio uses truncation/floating remainder",
                    ));
                    Expr::Binary {
                        op: *op,
                        left: Box::new(left_l),
                        right: Box::new(right_l),
                        pos: *pos,
                    }
                }
                _ => Expr::Binary {
                    op: *op,
                    left: Box::new(left_l),
                    right: Box::new(right_l),
                    pos: *pos,
                },
            }
        }
        Expr::Ternary {
            condition,
            then_branch,
            else_branch,
            pos,
        } => Expr::Ternary {
            condition: Box::new(lower_for_eoserv(condition, losses)),
            then_branch: Box::new(lower_for_eoserv(then_branch, losses)),
            else_branch: Box::new(lower_for_eoserv(else_branch, losses)),
            pos: *pos,
        },
        Expr::Call { name, args, pos } => {
            let lowered_args: Vec<Expr> = args
                .iter()
                .map(|arg| lower_for_eoserv(arg, losses))
                .collect();
            match name.as_str() {
                "clamp" if lowered_args.len() == 3 => {
                    losses.push(ConversionLoss::new(
                        "function `clamp`",
                        "EOSERV has no clamp; emitted as min(max(x, low), high)",
                    ));
                    let value = lowered_args[0].clone();
                    let low = lowered_args[1].clone();
                    let high = lowered_args[2].clone();
                    Expr::Call {
                        name: "min".to_owned(),
                        args: vec![
                            Expr::Call {
                                name: "max".to_owned(),
                                args: vec![value.clone(), low],
                                pos: *pos,
                            },
                            high,
                        ],
                        pos: *pos,
                    }
                }
                "trunc" if lowered_args.len() == 1 => {
                    losses.push(ConversionLoss::new(
                        "function `trunc`",
                        "EOSERV has no trunc; emitted as `x < 0 ? ceil(x) : floor(x)` (argument evaluated twice)",
                    ));
                    let value = lowered_args[0].clone();
                    Expr::Ternary {
                        condition: Box::new(Expr::Binary {
                            op: BinaryOp::Lt,
                            left: Box::new(value.clone()),
                            right: Box::new(Expr::Number(0.0)),
                            pos: *pos,
                        }),
                        then_branch: Box::new(Expr::Call {
                            name: "ceil".to_owned(),
                            args: vec![value.clone()],
                            pos: *pos,
                        }),
                        else_branch: Box::new(Expr::Call {
                            name: "floor".to_owned(),
                            args: vec![value],
                            pos: *pos,
                        }),
                        pos: *pos,
                    }
                }
                "abs" if lowered_args.len() == 1 => {
                    losses.push(ConversionLoss::new(
                        "function `abs`",
                        "EOSERV has no abs; emitted as `x < 0 ? 0 - x : x` (argument evaluated twice)",
                    ));
                    let value = lowered_args[0].clone();
                    Expr::Ternary {
                        condition: Box::new(Expr::Binary {
                            op: BinaryOp::Lt,
                            left: Box::new(value.clone()),
                            right: Box::new(Expr::Number(0.0)),
                            pos: *pos,
                        }),
                        then_branch: Box::new(Expr::Binary {
                            op: BinaryOp::Sub,
                            left: Box::new(Expr::Number(0.0)),
                            right: Box::new(value.clone()),
                            pos: *pos,
                        }),
                        else_branch: Box::new(value),
                        pos: *pos,
                    }
                }
                "random" if lowered_args.len() == 1 => {
                    losses.push(ConversionLoss::new(
                        "function `random(n)`",
                        "EOSERV rand(min,max) is inclusive and uses its host RNG; emitted as rand(0, n-1), which uses a different RNG source and has no n==0 special case",
                    ));
                    let bound = lowered_args[0].clone();
                    Expr::Call {
                        name: "rand".to_owned(),
                        args: vec![
                            Expr::Number(0.0),
                            Expr::Binary {
                                op: BinaryOp::Sub,
                                left: Box::new(bound),
                                right: Box::new(Expr::Number(1.0)),
                                pos: *pos,
                            },
                        ],
                        pos: *pos,
                    }
                }
                "rand" => {
                    losses.push(ConversionLoss::new(
                        "function `rand`",
                        "EOSERV rand uses its host RNG while the EO Studio engine uses the deterministic Borland RNG",
                    ));
                    Expr::Call {
                        name: "rand".to_owned(),
                        args: lowered_args,
                        pos: *pos,
                    }
                }
                "min" | "max" if lowered_args.len() > 2 => {
                    losses.push(ConversionLoss::new(
                        format!("function `{name}` with {} arguments", lowered_args.len()),
                        "EOSERV min/max take two arguments; emitted as nested binary calls",
                    ));
                    let mut iter = lowered_args.into_iter();
                    let mut acc = iter.next().expect("min/max has arguments");
                    for arg in iter {
                        acc = Expr::Call {
                            name: name.clone(),
                            args: vec![acc, arg],
                            pos: *pos,
                        };
                    }
                    acc
                }
                "min" | "max" | "pow" | "floor" | "ceil" | "round" | "sqrt" | "log" | "exp"
                | "ln" | "sin" | "cos" | "tan" => Expr::Call {
                    name: name.clone(),
                    args: lowered_args,
                    pos: *pos,
                },
                _ => {
                    losses.push(ConversionLoss::new(
                        format!("function `{name}`"),
                        "EOSERV formulas.ini has no such function; emitted unchanged for review",
                    ));
                    Expr::Call {
                        name: name.clone(),
                        args: lowered_args,
                        pos: *pos,
                    }
                }
            }
        }
    }
}

fn binary_symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Rem => "%",
        BinaryOp::Pow => "^",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::And => "&&",
        BinaryOp::Or => "||",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
    }
}

fn eoserv_emit_symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Rem => "%",
        BinaryOp::Pow => "pow",
        BinaryOp::Eq => "=",
        BinaryOp::Ne => "1 = -",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "lte",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => "gte",
        BinaryOp::And => "mul",
        BinaryOp::Or => "max",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
    }
}

fn emit_rpn(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Number(value) => out.push(format_number(*value)),
        Expr::Bool(value) => out.push(if *value { "1".into() } else { "0".into() }),
        Expr::Var { name, .. } => out.push(name.clone()),
        Expr::Unary { op, expr, .. } => {
            emit_rpn(expr, out);
            match op {
                UnaryOp::BitNot => out.push("~".to_owned()),
                UnaryOp::Neg => {
                    // Should already be lowered; fall back to 0 - x.
                    out.push("0".to_owned());
                    out.push("-".to_owned());
                }
                UnaryOp::Pos => {}
                UnaryOp::Not => {
                    // Should already be lowered; best-effort 0/1 via eq.
                    out.push("0".to_owned());
                    out.push("=".to_owned());
                    out.push("0".to_owned());
                    out.push("=".to_owned());
                }
            }
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            emit_rpn(right, out);
            emit_rpn(left, out);
            out.push(eoserv_emit_symbol(*op).to_owned());
        }
        Expr::Ternary {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            emit_rpn(else_branch, out);
            emit_rpn(then_branch, out);
            emit_rpn(condition, out);
            out.push("?".to_owned());
        }
        Expr::Call { name, args, .. } => {
            for arg in args.iter().rev() {
                emit_rpn(arg, out);
            }
            out.push(name.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::BorlandRng;

    const ETHEOS_DEFAULTS: &str = r#"
hp = 10 2.5 level * 2.5 con * + +
tp = 10 2.5 level * 2.5 int * + 1.5 wis * + +
sp = 20 2 level * +
weight = 70 base_str +
hit_rate = 2 target_evade * accuracy / 0.5 0 accuracy target_evade + = ? 0.2 max 0.8 min 1.0 target_sitting ?
damage = 2 2 target_armor * damage / pow damage * damage 2 target_armor * damage >= ? 1 max  1 1.5 critical ? *
class.0.damage = 3 str /
class.0.accuracy = 3 agi /
class.0.evade = 5 agi /
class.0.defence = 4 con /
class.1.damage = 5 str /
class.1.accuracy = 3 agi /
class.1.evade = 3 agi /
class.1.defence = 4 con /
class.2.damage = 3 int /
class.2.accuracy = 3 wis /
class.2.evade = 4 agi /
class.2.defence = 5 con /
class.3.damage = 6 str /
class.3.accuracy = 5 agi /
class.3.evade = 5 agi /
class.3.defence = 5 con /
class.4.damage = 0
class.4.accuracy = 0
class.4.evade = 0
class.4.defence = 0
"#;

    #[test]
    fn etheos_defaults_round_trip_through_infix_to_equivalent_rpn() {
        let lines = parse_eoserv_ini(ETHEOS_DEFAULTS);
        assert_eq!(lines.len(), 26);
        let sample_pairs: &[(&str, f64)] = &[
            ("level", 10.0),
            ("con", 13.0),
            ("int", 7.0),
            ("wis", 7.0),
            ("str", 25.0),
            ("agi", 19.0),
            ("base_str", 20.0),
            ("accuracy", 8.0),
            ("target_evade", 5.0),
            ("target_sitting", 0.0),
            ("damage", 15.0),
            ("target_armor", 4.0),
            ("critical", 0.0),
        ];
        let vars: BTreeMap<String, f64> = sample_pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect();
        for (key, rpn) in lines {
            let infix = eoserv_rpn_to_infix(&rpn)
                .unwrap_or_else(|error| panic!("{key}: RPN->infix failed: {error}"));
            let back = infix_to_eoserv_rpn(&infix.text)
                .unwrap_or_else(|error| panic!("{key}: infix->RPN failed: {error}"));
            let original_value = eoserv_eval_rpn(&rpn, &vars)
                .unwrap_or_else(|error| panic!("{key}: eval original: {error}"));
            let back_value = eoserv_eval_rpn(&back.text, &vars)
                .unwrap_or_else(|error| panic!("{key}: eval roundtrip: {error}"));
            assert_eq!(
                original_value, back_value,
                "{key}: {rpn} -> {} -> {}",
                infix.text, back.text
            );
            // The parser/evaluator also understands the generated infix.
            let expr = Expr::parse(&infix.text).expect("generated infix parses");
            let mut rng = BorlandRng::seeded(1);
            let ours = expr
                .eval(
                    &vars
                        .iter()
                        .map(|(k, v)| (k.clone(), crate::formula::Value::Number(*v)))
                        .collect(),
                    &mut rng,
                )
                .expect("our evaluator runs generated infix")
                .as_number()
                .unwrap();
            if key == "damage" || key == "hit_rate" {
                // EOSERV rounds comparison booleans through floor(C+0.5); for
                // this input the branch results agree within double rounding.
                assert!(
                    (ours - original_value).abs() < 1e-9,
                    "{key}: {ours} vs {original_value}"
                );
            } else {
                assert!(
                    (ours - original_value).abs() < 1e-9,
                    "{key}: {ours} vs {original_value}"
                );
            }
        }
    }

    #[test]
    fn infix_to_rpn_keeps_reversed_operand_order() {
        let converted = infix_to_eoserv_rpn("str / 3").unwrap();
        assert_eq!(converted.text, "3 str /");
        assert!(converted.losses.is_empty());
        let converted = infix_to_eoserv_rpn("accuracy < target_evade ? 20 : 50").unwrap();
        // EOSERV ternary is false true cond ?.
        assert_eq!(converted.text, "50 20 target_evade accuracy < ?");
        assert!(converted.losses.is_empty());
    }

    #[test]
    fn unsupported_constructs_produce_loss_report_entries() {
        let converted = infix_to_eoserv_rpn("random(10) + clamp(x, 0, 5)").unwrap();
        assert!(
            converted
                .losses
                .iter()
                .any(|loss| loss.construct.contains("random")),
            "{:?}",
            converted.losses
        );
        assert!(
            converted
                .losses
                .iter()
                .any(|loss| loss.construct.contains("clamp")),
            "{:?}",
            converted.losses
        );
        let model = Formulas::defaults();
        let export = formulas_to_eoserv_ini(&model);
        assert!(export.text.contains("weight = "), "{}", export.text);
        assert!(
            export.text.contains("class.0.defence = 4 con / floor"),
            "{}",
            export.text
        );
        assert!(
            export
                .losses
                .iter()
                .any(|loss| loss.construct.contains("exp_to_level")),
            "non-EOSERV formulas are reported"
        );
    }

    #[test]
    fn formulas_from_eoserv_ini_round_trips_known_keys() {
        let (formulas, losses) = formulas_from_eoserv_ini(ETHEOS_DEFAULTS).unwrap();
        assert!(losses.is_empty(), "{losses:?}");
        assert_eq!(
            formulas
                .get(&FormulaField::Named("max_weight".into()))
                .unwrap(),
            "(base_str + 70)"
        );
        assert_eq!(
            formulas
                .get(&FormulaField::group(0, StatField::Damage))
                .unwrap(),
            "(str / 3)"
        );
        let export = formulas_to_eoserv_ini(&formulas);
        assert!(export.text.contains("hp = 10 2.5 level * 2.5 con * + +"));
    }
}
