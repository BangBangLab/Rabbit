//! Core AST and runtime value types for OpenUI Lang 1.0/1.1.
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub name: String,
    pub kind: StatementKind,
    pub expr: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementKind {
    Value,
    State,
    Query,
    Mutation,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Ref(String),
    Call {
        name: String,
        args: Vec<Expr>,
    },
    FnCall {
        name: String,
        args: Vec<Expr>,
    },
    Member {
        object: Box<Expr>,
        field: String,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
    },
    Assign {
        state: String,
        value: Box<Expr>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionCall {
    pub action: String,
    pub args: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: String,
    pub args: Vec<Value>,
    pub props: BTreeMap<String, Value>,
}

impl Element {
    pub fn prop(&self, key: &str) -> Option<&Value> {
        self.props.get(key)
    }

    pub fn str_prop(&self, key: &str) -> Option<&str> {
        self.props.get(key).and_then(Value::as_str)
    }

    pub fn text_prop(&self, key: &str) -> Option<String> {
        self.props.get(key).and_then(|v| match v {
            Value::Null => None,
            _ => Some(v.to_display_string()),
        })
    }

    pub fn bool_prop(&self, key: &str) -> Option<bool> {
        self.props.get(key).and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            _ => None,
        })
    }

    pub fn num_prop(&self, key: &str) -> Option<f64> {
        self.props.get(key).and_then(|v| match v {
            Value::Number(n) if n.is_finite() => Some(*n),
            _ => None,
        })
    }

    pub fn array_prop(&self, key: &str) -> &[Value] {
        self.props.get(key).and_then(Value::as_array).unwrap_or(&[])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
    Element(Box<Element>),
    Action(Vec<ActionCall>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_element(&self) -> Option<&Element> {
        match self {
            Self::Element(el) => Some(el),
            _ => None,
        }
    }

    /// ECMA-262 ToBoolean semantics per OpenUI Lang 1.1 §3.1.
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Array(_) | Self::Object(_) | Self::Element(_) | Self::Action(_) => true,
        }
    }

    /// OpenUI `toNumber` per spec §3.1 (NaN never appears).
    pub fn to_number(&self) -> f64 {
        match self {
            Self::Number(n) if n.is_finite() => *n,
            Self::Bool(true) => 1.0,
            Self::String(s) => parse_js_number(s).unwrap_or(0.0),
            _ => 0.0,
        }
    }

    /// Human-readable display string (null -> empty string).
    pub fn to_display_string(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(true) => "true".into(),
            Self::Bool(false) => "false".into(),
            Self::Number(n) => format_number(*n),
            Self::String(s) => s.clone(),
            Self::Array(items) => items
                .iter()
                .filter(|v| !matches!(v, Value::Null))
                .map(Value::to_display_string)
                .collect::<Vec<_>>()
                .join(", "),
            Self::Object(_) => "{…}".into(),
            Self::Element(el) => el.kind.clone(),
            Self::Action(_) => String::new(),
        }
    }
}

pub fn parse_js_number(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn format_number(n: f64) -> String {
    if !n.is_finite() || n == 0.0 {
        return "0".into();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{n:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}
