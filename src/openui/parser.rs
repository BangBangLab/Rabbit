//! Recursive-descent parser for OpenUI Lang 1.1 statements and expressions.
use super::ast::{BinOp, Expr, Program, Statement, StatementKind, UnaryOp};
use super::lexer::{Token, TokenKind, prepare, tokenize};

const MAX_DEPTH: usize = 64;
const MAX_STATEMENTS: usize = 2000;

pub fn parse(source: &str) -> Program {
    let prepared = prepare(source);
    let tokens = tokenize(&prepared);
    let mut parser = Parser {
        tokens,
        pos: 0,
        bracket_depth: 0,
    };
    parser.parse_program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    bracket_depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos).map(|t| &t.kind)
    }

    fn peek_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn next(&mut self) -> Option<TokenKind> {
        if self.pos < self.tokens.len() {
            let kind = self.tokens[self.pos].kind.clone();
            self.pos += 1;
            Some(kind)
        } else {
            None
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Some(TokenKind::Newline)) {
            self.pos += 1;
        }
    }

    fn skip_newlines_if_nested(&mut self) {
        if self.bracket_depth > 0 {
            self.skip_newlines();
        }
    }

    fn skip_to_next_line(&mut self) {
        while let Some(kind) = self.peek() {
            if matches!(kind, TokenKind::Newline) {
                self.pos += 1;
                break;
            }
            self.pos += 1;
        }
    }

    fn parse_program(&mut self) -> Program {
        let mut statements = Vec::new();
        while self.pos < self.tokens.len() && statements.len() < MAX_STATEMENTS {
            self.skip_newlines();
            if self.pos >= self.tokens.len() {
                break;
            }
            if let Some(stmt) = self.parse_statement() {
                statements.push(stmt);
            } else {
                self.skip_to_next_line();
            }
        }
        Program { statements }
    }

    fn parse_statement(&mut self) -> Option<Statement> {
        let name = match (self.peek(), self.peek_at(1)) {
            (Some(TokenKind::Ident(name)), Some(TokenKind::Eq)) => name.clone(),
            (Some(TokenKind::State(name)), Some(TokenKind::Eq)) => name.clone(),
            _ => return None,
        };
        self.pos += 2;
        self.bracket_depth = 0;
        let expr = self.parse_expr(0)?;
        // Consume trailing tokens on the same line until newline.
        while let Some(kind) = self.peek() {
            if matches!(kind, TokenKind::Newline) {
                self.pos += 1;
                break;
            }
            self.pos += 1;
        }
        let kind = classify_statement(&name, &expr);
        Some(Statement { name, kind, expr })
    }

    fn parse_expr(&mut self, depth: usize) -> Option<Expr> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.skip_newlines_if_nested();
        // Inside expressions, `$name = expr` parses as a binding assignment (spec §1.5).
        if let (Some(TokenKind::State(state)), Some(TokenKind::Eq)) =
            (self.peek().cloned(), self.peek_at(1))
        {
            self.pos += 2;
            let value = self.parse_expr(depth + 1)?;
            return Some(Expr::Assign {
                state,
                value: Box::new(value),
            });
        }
        self.parse_ternary(depth)
    }

    fn peek_non_newline(&self) -> Option<&TokenKind> {
        let mut idx = self.pos;
        while let Some(tok) = self.tokens.get(idx) {
            if !matches!(tok.kind, TokenKind::Newline) {
                return Some(&tok.kind);
            }
            idx += 1;
        }
        None
    }

    fn parse_ternary(&mut self, depth: usize) -> Option<Expr> {
        let cond = self.parse_or(depth)?;
        // Spec §1.4 rule 3: a ternary continues past a newline when the next line starts with `?`.
        if matches!(self.peek_non_newline(), Some(TokenKind::Question)) {
            self.skip_newlines();
            self.pos += 1; // consume `?`
            self.skip_newlines();
            let then = self.parse_ternary(depth + 1)?;
            if matches!(self.peek_non_newline(), Some(TokenKind::Colon)) {
                self.skip_newlines();
                self.pos += 1; // consume `:`
                self.skip_newlines();
                let otherwise = self.parse_ternary(depth + 1)?;
                return Some(Expr::Ternary {
                    cond: Box::new(cond),
                    then: Box::new(then),
                    otherwise: Box::new(otherwise),
                });
            }
            return Some(Expr::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                otherwise: Box::new(Expr::Null),
            });
        }
        Some(cond)
    }

    fn parse_or(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_and(depth)?;
        loop {
            self.skip_newlines_if_nested();
            if matches!(self.peek(), Some(TokenKind::OrOr)) {
                self.pos += 1;
                let right = self.parse_and(depth)?;
                left = Expr::Binary {
                    op: BinOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else {
                break;
            }
        }
        Some(left)
    }

    fn parse_and(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_equality(depth)?;
        loop {
            self.skip_newlines_if_nested();
            if matches!(self.peek(), Some(TokenKind::AndAnd)) {
                self.pos += 1;
                let right = self.parse_equality(depth)?;
                left = Expr::Binary {
                    op: BinOp::And,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else {
                break;
            }
        }
        Some(left)
    }

    fn parse_equality(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_comparison(depth)?;
        loop {
            self.skip_newlines_if_nested();
            let op = match self.peek() {
                Some(TokenKind::EqEq) => BinOp::Eq,
                Some(TokenKind::BangEq) => BinOp::Ne,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_comparison(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_comparison(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_additive(depth)?;
        loop {
            self.skip_newlines_if_nested();
            let op = match self.peek() {
                Some(TokenKind::Lt) => BinOp::Lt,
                Some(TokenKind::Le) => BinOp::Le,
                Some(TokenKind::Gt) => BinOp::Gt,
                Some(TokenKind::Ge) => BinOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_additive(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_additive(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_multiplicative(depth)?;
        loop {
            self.skip_newlines_if_nested();
            let op = match self.peek() {
                Some(TokenKind::Plus) => BinOp::Add,
                Some(TokenKind::Minus) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_multiplicative(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.parse_unary(depth)?;
        loop {
            self.skip_newlines_if_nested();
            let op = match self.peek() {
                Some(TokenKind::Star) => BinOp::Mul,
                Some(TokenKind::Slash) => BinOp::Div,
                Some(TokenKind::Percent) => BinOp::Rem,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_unary(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_unary(&mut self, depth: usize) -> Option<Expr> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.skip_newlines_if_nested();
        match self.peek() {
            Some(TokenKind::Bang) => {
                self.pos += 1;
                let expr = self.parse_unary(depth + 1)?;
                Some(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                })
            }
            Some(TokenKind::Minus) => {
                self.pos += 1;
                let expr = self.parse_unary(depth + 1)?;
                Some(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_postfix(depth),
        }
    }

    fn parse_postfix(&mut self, depth: usize) -> Option<Expr> {
        let mut expr = self.parse_primary(depth)?;
        loop {
            match self.peek() {
                Some(TokenKind::Dot) => {
                    self.pos += 1;
                    let field = self.parse_key_token()?;
                    expr = Expr::Member {
                        object: Box::new(expr),
                        field,
                    };
                }
                Some(TokenKind::LBracket) => {
                    self.pos += 1;
                    self.bracket_depth += 1;
                    let index = self.parse_expr(depth + 1)?;
                    self.skip_newlines();
                    if matches!(self.peek(), Some(TokenKind::RBracket)) {
                        self.pos += 1;
                    }
                    self.bracket_depth = self.bracket_depth.saturating_sub(1);
                    expr = Expr::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                _ => break,
            }
        }
        Some(expr)
    }

    fn parse_primary(&mut self, depth: usize) -> Option<Expr> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.skip_newlines_if_nested();
        match self.peek()?.clone() {
            TokenKind::Null => {
                self.pos += 1;
                Some(Expr::Null)
            }
            TokenKind::True => {
                self.pos += 1;
                Some(Expr::Bool(true))
            }
            TokenKind::False => {
                self.pos += 1;
                Some(Expr::Bool(false))
            }
            TokenKind::Number(n) => {
                self.pos += 1;
                Some(Expr::Number(n))
            }
            TokenKind::String(s) => {
                self.pos += 1;
                Some(Expr::String(s))
            }
            TokenKind::State(s) => {
                self.pos += 1;
                Some(Expr::Ref(s))
            }
            TokenKind::Func(name) => {
                self.pos += 1;
                if matches!(self.peek(), Some(TokenKind::LParen)) {
                    let args = self.parse_arg_list(TokenKind::RParen, depth + 1);
                    Some(Expr::FnCall { name, args })
                } else {
                    Some(Expr::FnCall {
                        name,
                        args: Vec::new(),
                    })
                }
            }
            TokenKind::Ident(name) => {
                self.pos += 1;
                let is_component = name.as_bytes().first().is_some_and(u8::is_ascii_uppercase);
                if is_component && matches!(self.peek(), Some(TokenKind::LParen)) {
                    let args = self.parse_arg_list(TokenKind::RParen, depth + 1);
                    Some(Expr::Call { name, args })
                } else {
                    Some(Expr::Ref(name))
                }
            }
            TokenKind::LBracket => {
                let items = self.parse_arg_list(TokenKind::RBracket, depth + 1);
                Some(Expr::Array(items))
            }
            TokenKind::LBrace => Some(Expr::Object(self.parse_object(depth + 1))),
            TokenKind::LParen => {
                self.pos += 1;
                self.bracket_depth += 1;
                let inner = self.parse_expr(depth + 1);
                self.skip_newlines();
                if matches!(self.peek(), Some(TokenKind::RParen)) {
                    self.pos += 1;
                }
                self.bracket_depth = self.bracket_depth.saturating_sub(1);
                inner
            }
            _ => None,
        }
    }

    fn parse_arg_list(&mut self, close: TokenKind, depth: usize) -> Vec<Expr> {
        self.pos += 1; // consume opening `(` or `[`
        self.bracket_depth += 1;
        let mut args = Vec::new();
        while self.pos < self.tokens.len() && args.len() < 1024 {
            self.skip_newlines();
            if self.peek() == Some(&close) {
                self.pos += 1;
                break;
            }
            if matches!(self.peek(), Some(TokenKind::Comma)) {
                self.pos += 1;
                continue;
            }
            let before = self.pos;
            if let Some(expr) = self.parse_expr(depth + 1) {
                args.push(expr);
            } else if self.pos == before {
                // Skip mismatched token to prevent infinite loop.
                self.pos += 1;
            }
            self.skip_newlines();
            if matches!(self.peek(), Some(TokenKind::Comma)) {
                self.pos += 1;
            }
        }
        self.bracket_depth = self.bracket_depth.saturating_sub(1);
        args
    }

    fn parse_object(&mut self, depth: usize) -> Vec<(String, Expr)> {
        self.pos += 1; // consume `{`
        self.bracket_depth += 1;
        let mut entries = Vec::new();
        while self.pos < self.tokens.len() && entries.len() < 512 {
            self.skip_newlines();
            if matches!(self.peek(), Some(TokenKind::RBrace)) {
                self.pos += 1;
                break;
            }
            if matches!(self.peek(), Some(TokenKind::Comma)) {
                self.pos += 1;
                continue;
            }
            let Some(key) = self.parse_key_token() else {
                self.pos += 1;
                continue;
            };
            self.skip_newlines();
            if matches!(self.peek(), Some(TokenKind::Colon)) {
                self.pos += 1;
            }
            self.skip_newlines();
            let val = self.parse_expr(depth + 1).unwrap_or(Expr::Null);
            entries.push((key, val));
            self.skip_newlines();
            if matches!(self.peek(), Some(TokenKind::Comma)) {
                self.pos += 1;
            }
        }
        self.bracket_depth = self.bracket_depth.saturating_sub(1);
        entries
    }

    fn parse_key_token(&mut self) -> Option<String> {
        let tok = self.next()?;
        Some(match tok {
            TokenKind::Ident(s) | TokenKind::String(s) => s,
            TokenKind::State(s) => s.strip_prefix('$').unwrap_or(&s).to_owned(),
            TokenKind::Number(n) => super::ast::format_number(n),
            TokenKind::True => "true".into(),
            TokenKind::False => "false".into(),
            TokenKind::Null => "null".into(),
            _ => "?".into(),
        })
    }
}

fn classify_statement(name: &str, expr: &Expr) -> StatementKind {
    if let Expr::Call { name: callee, .. } = expr {
        if callee == "Query" {
            return StatementKind::Query;
        }
        if callee == "Mutation" {
            return StatementKind::Mutation;
        }
    }
    if name.starts_with('$') {
        StatementKind::State
    } else {
        StatementKind::Value
    }
}
