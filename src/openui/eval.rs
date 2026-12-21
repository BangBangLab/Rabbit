//! OpenUI Lang 1.1 expression and statement evaluator.
//! Resolves forward references (hoisting), state defaults, Query/Mutation
//! defaults, expressions, array plucking, and all 14 built-in `@` functions.
use super::ast::{
    ActionCall, BinOp, Element, Expr, Program, Statement, StatementKind, UnaryOp, Value,
    parse_js_number,
};
use super::catalog;
use anyhow::{Result, bail};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_DEPTH: usize = 48;
const MAX_ELEMENTS: usize = 4096;
const MAX_EACH: usize = 1000;

pub fn evaluate(program: &Program) -> Result<Element> {
    if program.statements.is_empty() {
        bail!("OpenUI 源码为空或不包含有效语句");
    }

    // Later definitions override earlier ones (spec §2.4).
    let mut table: HashMap<&str, &Statement> = HashMap::new();
    let mut order: Vec<&Statement> = Vec::new();
    for stmt in &program.statements {
        table.insert(stmt.name.as_str(), stmt);
        order.push(stmt);
    }

    let mut env = EvalEnv {
        table: &table,
        states: HashMap::new(),
        visiting: HashSet::new(),
        locals: Vec::new(),
        elements: 0,
    };

    // Initialize state declarations in declaration order (spec §5.1).
    for stmt in &order {
        if stmt.kind == StatementKind::State {
            let val = env.eval_expr(&stmt.expr, 0);
            env.states.insert(stmt.name.clone(), val);
        }
    }

    // Entry resolution per spec §2.2:
    // 1. `root` statement if present.
    // 2. Otherwise first value statement calling Stack or Card (or any component).
    let entry_stmt = table.get("root").copied().or_else(|| {
        order
            .iter()
            .copied()
            .find(|s| {
                s.kind == StatementKind::Value
                    && matches!(&s.expr, Expr::Call { name, .. } if name == "Stack" || name == "Card")
            })
            .or_else(|| {
                order.iter().copied().find(|s| {
                    s.kind == StatementKind::Value && matches!(&s.expr, Expr::Call { .. })
                })
            })
    });

    let Some(entry) = entry_stmt else {
        bail!("未找到 OpenUI 根组件（请定义 root = Card([...]) 或 Stack([...])）");
    };

    match env.eval_statement(entry, 0) {
        Value::Element(el) => Ok(*el),
        other => bail!(
            "OpenUI 根语句 `{}` 的求值结果不是组件（实际为 {}）",
            entry.name,
            value_kind(&other)
        ),
    }
}

fn value_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
        Value::Element(_) => "element",
        Value::Action(_) => "action",
    }
}

struct EvalEnv<'a> {
    table: &'a HashMap<&'a str, &'a Statement>,
    states: HashMap<String, Value>,
    visiting: HashSet<String>,
    locals: Vec<(String, Value)>,
    elements: usize,
}

impl EvalEnv<'_> {
    fn eval_statement(&mut self, stmt: &Statement, depth: usize) -> Value {
        if depth >= MAX_DEPTH {
            return Value::Null;
        }
        match stmt.kind {
            StatementKind::State => self.states.get(&stmt.name).cloned().unwrap_or(Value::Null),
            StatementKind::Query => {
                // Offline preview: evaluate the 3rd argument (`defaults`) of Query(tool, args, defaults).
                if let Expr::Call { args, .. } = &stmt.expr
                    && let Some(defaults) = args.get(2)
                {
                    return self.eval_expr(defaults, depth + 1);
                }
                Value::Object(BTreeMap::new())
            }
            StatementKind::Mutation => {
                let mut map = BTreeMap::new();
                map.insert("status".into(), Value::String("idle".into()));
                map.insert("data".into(), Value::Null);
                map.insert("error".into(), Value::Null);
                Value::Object(map)
            }
            StatementKind::Value => self.eval_expr(&stmt.expr, depth + 1),
        }
    }

    fn resolve_ref(&mut self, name: &str, depth: usize) -> Option<Value> {
        // Loop variables shadow statements (spec §3.5).
        for (k, v) in self.locals.iter().rev() {
            if k == name {
                return Some(v.clone());
            }
        }
        if name.starts_with('$') {
            return Some(self.states.get(name).cloned().unwrap_or(Value::Null));
        }
        let stmt = self.table.get(name).copied()?;
        if !self.visiting.insert(name.to_owned()) {
            return None; // Cycle -> unresolved (spec §2.3)
        }
        let val = self.eval_statement(stmt, depth + 1);
        self.visiting.remove(name);
        Some(val)
    }

    fn eval_expr(&mut self, expr: &Expr, depth: usize) -> Value {
        if depth >= MAX_DEPTH {
            return Value::Null;
        }
        match expr {
            Expr::Null => Value::Null,
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Number(n) => Value::Number(*n),
            Expr::String(s) => Value::String(s.clone()),
            Expr::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    // Spec §2.3: unresolved direct reference inside array is omitted.
                    if let Expr::Ref(name) = item {
                        if let Some(val) = self.resolve_ref(name, depth + 1) {
                            out.push(val);
                        }
                    } else {
                        out.push(self.eval_expr(item, depth + 1));
                    }
                }
                Value::Array(out)
            }
            Expr::Object(entries) => {
                let mut map = BTreeMap::new();
                for (k, v) in entries {
                    map.insert(k.clone(), self.eval_expr(v, depth + 1));
                }
                Value::Object(map)
            }
            Expr::Ref(name) => self.resolve_ref(name, depth + 1).unwrap_or(Value::Null),
            Expr::Assign { value, .. } => self.eval_expr(value, depth + 1),
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr, depth + 1);
                match op {
                    UnaryOp::Not => Value::Bool(!v.is_truthy()),
                    UnaryOp::Neg => Value::Number(-v.to_number()),
                }
            }
            Expr::Binary { op, left, right } => self.eval_binary(*op, left, right, depth + 1),
            Expr::Ternary {
                cond,
                then,
                otherwise,
            } => {
                if self.eval_expr(cond, depth + 1).is_truthy() {
                    self.eval_expr(then, depth + 1)
                } else {
                    self.eval_expr(otherwise, depth + 1)
                }
            }
            Expr::Member { object, field } => {
                let obj = self.eval_expr(object, depth + 1);
                eval_member(&obj, field)
            }
            Expr::Index { object, index } => {
                let obj = self.eval_expr(object, depth + 1);
                let idx = self.eval_expr(index, depth + 1);
                eval_index(&obj, &idx)
            }
            Expr::Call { name, args } => {
                if name == "Action" {
                    let actions = self.eval_action_wrapper(args, depth + 1);
                    return Value::Action(actions);
                }
                if name == "Query" || name == "Mutation" {
                    return Value::Null;
                }
                if self.elements >= MAX_ELEMENTS {
                    return Value::Null;
                }
                self.elements += 1;
                let mut eval_args = Vec::with_capacity(args.len());
                for arg in args {
                    eval_args.push(self.eval_expr(arg, depth + 1));
                }
                let props = catalog::bind_props(name, &eval_args);
                Value::Element(Box::new(Element {
                    kind: name.clone(),
                    args: eval_args,
                    props,
                }))
            }
            Expr::FnCall { name, args } => self.eval_fn_call(name, args, depth + 1),
        }
    }

    fn eval_action_wrapper(&mut self, args: &[Expr], depth: usize) -> Vec<ActionCall> {
        let mut out = Vec::new();
        for arg in args {
            match self.eval_expr(arg, depth + 1) {
                Value::Action(list) => out.extend(list),
                Value::Array(items) => {
                    for item in items {
                        if let Value::Action(list) = item {
                            out.extend(list);
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn eval_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, depth: usize) -> Value {
        match op {
            BinOp::And => {
                let l = self.eval_expr(left, depth + 1);
                if l.is_truthy() {
                    self.eval_expr(right, depth + 1)
                } else {
                    l
                }
            }
            BinOp::Or => {
                let l = self.eval_expr(left, depth + 1);
                if l.is_truthy() {
                    l
                } else {
                    self.eval_expr(right, depth + 1)
                }
            }
            _ => {
                let l = self.eval_expr(left, depth + 1);
                let r = self.eval_expr(right, depth + 1);
                match op {
                    BinOp::Add => {
                        if matches!(l, Value::String(_)) || matches!(r, Value::String(_)) {
                            Value::String(format!(
                                "{}{}",
                                l.to_display_string(),
                                r.to_display_string()
                            ))
                        } else {
                            Value::Number(l.to_number() + r.to_number())
                        }
                    }
                    BinOp::Sub => Value::Number(l.to_number() - r.to_number()),
                    BinOp::Mul => Value::Number(l.to_number() * r.to_number()),
                    BinOp::Div => {
                        let d = r.to_number();
                        Value::Number(if d == 0.0 { 0.0 } else { l.to_number() / d })
                    }
                    BinOp::Rem => {
                        let d = r.to_number();
                        Value::Number(if d == 0.0 { 0.0 } else { l.to_number() % d })
                    }
                    BinOp::Eq => Value::Bool(loose_eq(&l, &r)),
                    BinOp::Ne => Value::Bool(!loose_eq(&l, &r)),
                    BinOp::Lt => Value::Bool(l.to_number() < r.to_number()),
                    BinOp::Le => Value::Bool(l.to_number() <= r.to_number()),
                    BinOp::Gt => Value::Bool(l.to_number() > r.to_number()),
                    BinOp::Ge => Value::Bool(l.to_number() >= r.to_number()),
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
        }
    }

    fn eval_fn_call(&mut self, name: &str, args: &[Expr], depth: usize) -> Value {
        if name.eq_ignore_ascii_case("Action") {
            return Value::Action(self.eval_action_wrapper(args, depth + 1));
        }
        // Built-in actions evaluate to single-action Action values (spec §6.3).
        if matches!(name, "Set" | "Reset" | "Run" | "ToAssistant" | "OpenUrl") {
            let mut vals = Vec::with_capacity(args.len());
            for (idx, arg) in args.iter().enumerate() {
                if ((name == "Set" && idx == 0) || name == "Reset" || name == "Run")
                    && let Expr::Ref(target) = arg
                {
                    vals.push(Value::String(target.clone()));
                    continue;
                }
                vals.push(self.eval_expr(arg, depth + 1));
            }
            return Value::Action(vec![ActionCall {
                action: name.to_owned(),
                args: vals,
            }]);
        }

        // @Each(array, varName, template) has deferred template evaluation (spec §3.5).
        if name.eq_ignore_ascii_case("Each") {
            let arr = args
                .first()
                .map(|e| self.eval_expr(e, depth + 1))
                .unwrap_or(Value::Null);
            let var_name = args
                .get(1)
                .map(|e| self.eval_expr(e, depth + 1).to_display_string())
                .unwrap_or_default();
            let Some(template) = args.get(2) else {
                return Value::Array(Vec::new());
            };
            let Value::Array(items) = arr else {
                return Value::Array(Vec::new());
            };
            let mut out = Vec::with_capacity(items.len().min(MAX_EACH));
            for item in items.into_iter().take(MAX_EACH) {
                self.locals.push((var_name.clone(), item));
                let val = self.eval_expr(template, depth + 1);
                self.locals.pop();
                out.push(val);
            }
            return Value::Array(out);
        }

        let vals: Vec<Value> = args.iter().map(|a| self.eval_expr(a, depth + 1)).collect();

        match name.to_ascii_lowercase().as_str() {
            "count" => {
                let n = vals
                    .first()
                    .and_then(Value::as_array)
                    .map_or(0, |a| a.len());
                Value::Number(n as f64)
            }
            "first" => vals
                .first()
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .cloned()
                .unwrap_or(Value::Null),
            "last" => vals
                .first()
                .and_then(Value::as_array)
                .and_then(|a| a.last())
                .cloned()
                .unwrap_or(Value::Null),
            "sum" => {
                let sum: f64 = vals
                    .first()
                    .and_then(Value::as_array)
                    .map_or(0.0, |a| a.iter().map(Value::to_number).sum());
                Value::Number(sum)
            }
            "avg" => {
                let avg = vals
                    .first()
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map_or(0.0, |a| {
                        a.iter().map(Value::to_number).sum::<f64>() / a.len() as f64
                    });
                Value::Number(avg)
            }
            "min" => {
                let min = vals
                    .first()
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map_or(0.0, |a| {
                        a.iter().map(Value::to_number).fold(f64::INFINITY, f64::min)
                    });
                Value::Number(if min.is_finite() { min } else { 0.0 })
            }
            "max" => {
                let max = vals
                    .first()
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map_or(0.0, |a| {
                        a.iter()
                            .map(Value::to_number)
                            .fold(f64::NEG_INFINITY, f64::max)
                    });
                Value::Number(if max.is_finite() { max } else { 0.0 })
            }
            "filter" => {
                let Some(arr) = vals.first().and_then(Value::as_array) else {
                    return Value::Array(Vec::new());
                };
                let field = vals
                    .get(1)
                    .map(Value::to_display_string)
                    .unwrap_or_default();
                let op = vals.get(2).and_then(Value::as_str).unwrap_or("==");
                let target = vals.get(3).cloned().unwrap_or(Value::Null);
                let out = arr
                    .iter()
                    .filter(|el| {
                        let lhs = read_path(el, &field);
                        match op {
                            "==" => loose_eq(&lhs, &target),
                            "!=" => !loose_eq(&lhs, &target),
                            ">" => lhs.to_number() > target.to_number(),
                            "<" => lhs.to_number() < target.to_number(),
                            ">=" => lhs.to_number() >= target.to_number(),
                            "<=" => lhs.to_number() <= target.to_number(),
                            "contains" => lhs
                                .to_display_string()
                                .contains(&target.to_display_string()),
                            _ => false,
                        }
                    })
                    .cloned()
                    .collect();
                Value::Array(out)
            }
            "sort" => {
                let Some(arr) = vals.first().and_then(Value::as_array) else {
                    return vals.into_iter().next().unwrap_or(Value::Null);
                };
                let field = vals
                    .get(1)
                    .map(Value::to_display_string)
                    .unwrap_or_default();
                let desc = vals.get(2).and_then(Value::as_str) == Some("desc");
                let mut out = arr.to_vec();
                out.sort_by(|a, b| {
                    let va = read_path(a, &field);
                    let vb = read_path(b, &field);
                    let ord = compare_sort(&va, &vb);
                    if desc { ord.reverse() } else { ord }
                });
                Value::Array(out)
            }
            "round" => {
                let decimals = vals
                    .get(1)
                    .map_or(0, |v| v.to_number().clamp(0.0, 12.0) as i32);
                let factor = 10f64.powi(decimals);
                map_numeric(vals.first().unwrap_or(&Value::Null), &|n| {
                    js_round(n * factor) / factor
                })
            }
            "abs" => map_numeric(vals.first().unwrap_or(&Value::Null), &f64::abs),
            "floor" => map_numeric(vals.first().unwrap_or(&Value::Null), &f64::floor),
            "ceil" => map_numeric(vals.first().unwrap_or(&Value::Null), &f64::ceil),
            _ => Value::Null,
        }
    }
}

fn eval_member(obj: &Value, field: &str) -> Value {
    match obj {
        Value::Object(map) => map.get(field).cloned().unwrap_or(Value::Null),
        Value::Array(items) => {
            if field == "length" {
                return Value::Number(items.len() as f64);
            }
            // Array pluck per spec §3.3
            Value::Array(
                items
                    .iter()
                    .map(|el| match el {
                        Value::Object(map) => map.get(field).cloned().unwrap_or(Value::Null),
                        _ => Value::Null,
                    })
                    .collect(),
            )
        }
        _ => Value::Null,
    }
}

fn eval_index(obj: &Value, idx: &Value) -> Value {
    match obj {
        Value::Array(items) => {
            if matches!(idx, Value::Null) {
                return Value::Null;
            }
            let n = idx.to_number();
            if n < 0.0 || n.fract() != 0.0 {
                return Value::Null;
            }
            items.get(n as usize).cloned().unwrap_or(Value::Null)
        }
        Value::Object(map) => {
            if matches!(idx, Value::Null) {
                return Value::Null;
            }
            map.get(&idx.to_display_string())
                .cloned()
                .unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn read_path(val: &Value, path: &str) -> Value {
    if path.is_empty() {
        return val.clone();
    }
    let mut current = val.clone();
    for segment in path.split('.') {
        current = eval_member(&current, segment);
    }
    current
}

fn map_numeric(val: &Value, f: &dyn Fn(f64) -> f64) -> Value {
    match val {
        Value::Array(items) => Value::Array(items.iter().map(|v| map_numeric(v, f)).collect()),
        other => Value::Number(f(other.to_number())),
    }
}

/// JavaScript `Math.round` semantics (half rounds toward +∞).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Number(x), Value::String(y)) | (Value::String(y), Value::Number(x)) => {
            parse_js_number(y).is_some_and(|n| *x == n)
        }
        (Value::Bool(x), other) | (other, Value::Bool(x)) => {
            let n = Value::Number(if *x { 1.0 } else { 0.0 });
            loose_eq(&n, other)
        }
        _ => a == b,
    }
}

fn compare_sort(a: &Value, b: &Value) -> std::cmp::Ordering {
    let na = match a {
        Value::Number(n) => Some(*n),
        Value::String(s) if !s.trim().is_empty() => parse_js_number(s),
        _ => None,
    };
    let nb = match b {
        Value::Number(n) => Some(*n),
        Value::String(s) if !s.trim().is_empty() => parse_js_number(s),
        _ => None,
    };
    if let (Some(x), Some(y)) = (na, nb) {
        return x.total_cmp(&y);
    }
    let sa = a.to_display_string();
    let sb = b.to_display_string();
    sa.to_lowercase()
        .cmp(&sb.to_lowercase())
        .then_with(|| sa.cmp(&sb))
}
