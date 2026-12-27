//! Recursive-descent parser for `.tess` v0.1.

use crate::ast::{Arg, BinaryOp, Document, Expr, Item, Node, Span, UnaryOp};
use crate::lexer::{tokenize, Token, TokenKind};

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}:{}] {}", self.span.line, self.span.col, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parses a `.tess` v0.1 source string into a `Document` AST.
pub fn parse(source: &str) -> Result<Document, ParseError> {
    let tokens = tokenize(source).map_err(|e| ParseError {
        message: e.message,
        span: e.span,
    })?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_document()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline | TokenKind::Comma) {
            self.advance();
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: TokenKind) -> Result<Token, ParseError> {
        let tok = self.peek().clone();
        if tok.kind == expected {
            self.advance();
            Ok(tok)
        } else {
            Err(ParseError {
                message: format!("Expected `{expected:?}`, found `{:?}`", tok.kind),
                span: tok.span,
            })
        }
    }

    fn parse_document(&mut self) -> Result<Document, ParseError> {
        let mut items = Vec::new();
        self.skip_separators();
        while !matches!(self.peek().kind, TokenKind::Eof) {
            items.push(self.parse_item()?);
            self.skip_separators();
        }
        Ok(Document { items })
    }

    fn parse_block(&mut self) -> Result<Vec<Item>, ParseError> {
        self.expect(TokenKind::LBrace)?;
        let mut items = Vec::new();
        self.skip_separators();
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            items.push(self.parse_item()?);
            self.skip_separators();
        }
        self.expect(TokenKind::RBrace)?;
        Ok(items)
    }

    fn parse_item(&mut self) -> Result<Item, ParseError> {
        let tok = self.peek().clone();
        let TokenKind::Ident(name) = tok.kind else {
            return Err(ParseError {
                message: format!("Expected element or property name, found `{:?}`", tok.kind),
                span: tok.span,
            });
        };
        let span = tok.span;

        // `state isim: değer`
        if name == "state" && matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
            self.advance(); // consume `state`
            let name_tok = self.advance();
            let TokenKind::Ident(state_name) = name_tok.kind else {
                unreachable!();
            };
            self.expect(TokenKind::Colon)?;
            let value = self.parse_expr()?;
            return Ok(Item::State {
                name: state_name,
                value,
                span,
            });
        }

        // `if(koşul) { ... } [else { ... }]`
        if name == "if" && matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::LParen)) {
            self.advance(); // consume `if`
            self.expect(TokenKind::LParen)?;
            self.skip_newlines();
            let condition = self.parse_expr()?;
            self.skip_newlines();
            self.expect(TokenKind::RParen)?;
            self.skip_newlines();
            let then_body = self.parse_block()?;

            let saved = self.pos;
            self.skip_newlines();
            let else_body = if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "else") {
                self.advance();
                self.skip_newlines();
                self.parse_block()?
            } else {
                self.pos = saved;
                Vec::new()
            };

            return Ok(Item::If {
                condition,
                then_body,
                else_body,
                span,
            });
        }

        // `component Name[(param1, param2)] { ... }`
        if name == "component"
            && matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::Ident(_)))
        {
            self.advance(); // consume `component`
            let comp_tok = self.advance();
            let TokenKind::Ident(comp_name) = comp_tok.kind else {
                unreachable!();
            };
            let mut params = Vec::new();
            if matches!(self.peek().kind, TokenKind::LParen) {
                self.advance(); // `(`
                self.skip_separators();
                while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                    let ptok = self.advance();
                    let TokenKind::Ident(param) = ptok.kind else {
                        return Err(ParseError {
                            message: format!(
                                "Expected parameter name in component `{comp_name}`, found `{:?}`",
                                ptok.kind
                            ),
                            span: ptok.span,
                        });
                    };
                    params.push(param);
                    self.skip_separators();
                }
                self.expect(TokenKind::RParen)?;
            }
            self.skip_newlines();
            let body = self.parse_block()?;
            return Ok(Item::ComponentDef {
                name: comp_name,
                params,
                body,
                span,
            });
        }

        // `each(liste) { ... }` or `each(var in liste) { ... }`
        if name == "each" && matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::LParen)) {
            self.advance(); // consume `each`
            self.expect(TokenKind::LParen)?;
            self.skip_newlines();
            let binding = if let (
                Some(TokenKind::Ident(var_name)),
                Some(TokenKind::Ident(kw)),
            ) = (
                self.peek_at(0).map(|t| &t.kind),
                self.peek_at(1).map(|t| &t.kind),
            ) {
                if kw == "in" {
                    let var_name = var_name.clone();
                    self.advance(); // var_name
                    self.advance(); // `in`
                    Some(var_name)
                } else {
                    None
                }
            } else {
                None
            };
            let iterable = self.parse_expr()?;
            self.skip_newlines();
            self.expect(TokenKind::RParen)?;
            self.skip_newlines();
            let body = self.parse_block()?;
            return Ok(Item::Each {
                binding,
                iterable,
                body,
                span,
            });
        }

        // Property: `anahtar: değer`
        if matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::Colon)) {
            self.advance(); // name
            self.advance(); // `:`
            let value = self.parse_expr()?;
            return Ok(Item::Property { name, value, span });
        }

        // Node: `eleman[(args)] [{ body }]`
        self.advance(); // consume name
        let args = if matches!(self.peek().kind, TokenKind::LParen) {
            self.parse_arg_list()?
        } else {
            Vec::new()
        };

        let body = if matches!(self.peek().kind, TokenKind::LBrace) {
            self.parse_block()?
        } else {
            // Allow `{` on the next line only if immediately present after whitespace/newlines.
            let saved = self.pos;
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::LBrace) {
                self.parse_block()?
            } else {
                self.pos = saved;
                Vec::new()
            }
        };

        Ok(Item::Node(Node {
            name,
            args,
            body,
            span,
        }))
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Arg>, ParseError> {
        self.expect(TokenKind::LParen)?;
        let mut args = Vec::new();
        self.skip_separators();
        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            let arg = if let TokenKind::Ident(_) = &self.peek().kind {
                if matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::Colon)) {
                    let TokenKind::Ident(arg_name) = self.advance().kind else {
                        unreachable!();
                    };
                    self.advance(); // `:`
                    let value = self.parse_expr()?;
                    Arg {
                        name: Some(arg_name),
                        value,
                    }
                } else {
                    Arg {
                        name: None,
                        value: self.parse_expr()?,
                    }
                }
            } else {
                Arg {
                    name: None,
                    value: self.parse_expr()?,
                }
            };
            args.push(arg);
            self.skip_separators();
        }
        self.expect(TokenKind::RParen)?;
        Ok(args)
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_or()?;
        if matches!(self.peek().kind, TokenKind::Eq) {
            self.advance();
            let value = self.parse_expr()?;
            return Ok(Expr::Assign {
                target: Box::new(left),
                value: Box::new(value),
            });
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while matches!(self.peek().kind, TokenKind::OrOr) {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::Binary {
                left: Box::new(left),
                op: BinaryOp::Or,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_equality()?;
        while matches!(self.peek().kind, TokenKind::AndAnd) {
            self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary {
                left: Box::new(left),
                op: BinaryOp::And,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::NotEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_term()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::LtEq => BinaryOp::LtEq,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::GtEq => BinaryOp::GtEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_term()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_factor()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_factor()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_factor(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek().kind {
            TokenKind::Bang => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            TokenKind::Minus => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if matches!(self.peek().kind, TokenKind::Dot) {
                self.advance();
                let tok = self.advance();
                let TokenKind::Ident(seg) = tok.kind else {
                    return Err(ParseError {
                        message: format!("Expected identifier after `.`, found `{:?}`", tok.kind),
                        span: tok.span,
                    });
                };
                match &mut expr {
                    Expr::Path(parts) => parts.push(seg),
                    Expr::Ident(first) => {
                        let first = std::mem::take(first);
                        expr = Expr::Path(vec![first, seg]);
                    }
                    other => {
                        return Err(ParseError {
                            message: format!("Cannot access `.{seg}` on `{other:?}`"),
                            span: tok.span,
                        });
                    }
                }
            } else if matches!(self.peek().kind, TokenKind::LParen) {
                let args = self.parse_arg_list()?;
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Number(n) => {
                self.advance();
                Ok(Expr::Number(n))
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr::String(s))
            }
            TokenKind::Color(c) => {
                self.advance();
                Ok(Expr::Color(c))
            }
            TokenKind::Ident(s) => {
                self.advance();
                match s.as_str() {
                    "true" => Ok(Expr::Bool(true)),
                    "false" => Ok(Expr::Bool(false)),
                    _ => Ok(Expr::Ident(s)),
                }
            }
            TokenKind::LParen => {
                self.advance();
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::RParen) {
                    self.advance();
                    return Ok(Expr::Tuple(Vec::new()));
                }
                let first = self.parse_expr()?;
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    let mut elems = vec![first];
                    while matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                        self.skip_newlines();
                        if matches!(self.peek().kind, TokenKind::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr()?);
                        self.skip_newlines();
                    }
                    self.expect(TokenKind::RParen)?;
                    Ok(Expr::Tuple(elems))
                } else {
                    self.expect(TokenKind::RParen)?;
                    Ok(first)
                }
            }
            other => Err(ParseError {
                message: format!("Unexpected token `{other:?}` in expression"),
                span: tok.span,
            }),
        }
    }
}
