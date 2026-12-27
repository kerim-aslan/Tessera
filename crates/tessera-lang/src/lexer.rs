//! Zero-dependency lexer for `.tess` v0.1.

use crate::ast::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Number(f64),
    String(String),
    Color(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Colon,
    Comma,
    Dot,
    Eq,
    EqEq,
    Bang,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,
    Plus,
    Minus,
    Star,
    Slash,
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

pub fn tokenize(input: &str) -> Result<Vec<Token>, LexError> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        let span = Span { line, col };

        match ch {
            ' ' | '\t' | '\r' => {
                i += 1;
                col += 1;
            }
            '\n' => {
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    span,
                });
                i += 1;
                line += 1;
                col = 1;
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                // Skip line comment
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                    col += 1;
                }
            }
            '(' => {
                tokens.push(Token { kind: TokenKind::LParen, span });
                i += 1;
                col += 1;
            }
            ')' => {
                tokens.push(Token { kind: TokenKind::RParen, span });
                i += 1;
                col += 1;
            }
            '{' => {
                tokens.push(Token { kind: TokenKind::LBrace, span });
                i += 1;
                col += 1;
            }
            '}' => {
                tokens.push(Token { kind: TokenKind::RBrace, span });
                i += 1;
                col += 1;
            }
            ':' => {
                tokens.push(Token { kind: TokenKind::Colon, span });
                i += 1;
                col += 1;
            }
            ',' => {
                tokens.push(Token { kind: TokenKind::Comma, span });
                i += 1;
                col += 1;
            }
            ';' => {
                // Semicolons are optional separators equivalent to newlines.
                tokens.push(Token { kind: TokenKind::Newline, span });
                i += 1;
                col += 1;
            }
            '.' => {
                tokens.push(Token { kind: TokenKind::Dot, span });
                i += 1;
                col += 1;
            }
            '+' => {
                tokens.push(Token { kind: TokenKind::Plus, span });
                i += 1;
                col += 1;
            }
            '-' => {
                tokens.push(Token { kind: TokenKind::Minus, span });
                i += 1;
                col += 1;
            }
            '*' => {
                tokens.push(Token { kind: TokenKind::Star, span });
                i += 1;
                col += 1;
            }
            '/' => {
                tokens.push(Token { kind: TokenKind::Slash, span });
                i += 1;
                col += 1;
            }
            '=' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token { kind: TokenKind::EqEq, span });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Eq, span });
                    i += 1;
                    col += 1;
                }
            }
            '!' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token { kind: TokenKind::BangEq, span });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Bang, span });
                    i += 1;
                    col += 1;
                }
            }
            '<' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token { kind: TokenKind::LtEq, span });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Lt, span });
                    i += 1;
                    col += 1;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token { kind: TokenKind::GtEq, span });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token { kind: TokenKind::Gt, span });
                    i += 1;
                    col += 1;
                }
            }
            '&' if chars.get(i + 1) == Some(&'&') => {
                tokens.push(Token { kind: TokenKind::AndAnd, span });
                i += 2;
                col += 2;
            }
            '|' if chars.get(i + 1) == Some(&'|') => {
                tokens.push(Token { kind: TokenKind::OrOr, span });
                i += 2;
                col += 2;
            }
            '#' => {
                let start = i;
                i += 1;
                col += 1;
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    i += 1;
                    col += 1;
                }
                let hex: String = chars[start..i].iter().collect();
                if !(hex.len() == 4 || hex.len() == 7 || hex.len() == 9) {
                    return Err(LexError {
                        message: format!("Invalid hex color literal `{hex}`"),
                        span,
                    });
                }
                tokens.push(Token {
                    kind: TokenKind::Color(hex),
                    span,
                });
            }
            '"' => {
                i += 1;
                col += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let c = chars[i];
                    if c == '"' {
                        i += 1;
                        col += 1;
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        i += 1;
                        col += 1;
                        if let Some(&esc) = chars.get(i) {
                            match esc {
                                'n' => s.push('\n'),
                                't' => s.push('\t'),
                                '"' => s.push('"'),
                                '\\' => s.push('\\'),
                                other => s.push(other),
                            }
                            i += 1;
                            col += 1;
                        }
                    } else {
                        if c == '\n' {
                            line += 1;
                            col = 1;
                        } else {
                            col += 1;
                        }
                        s.push(c);
                        i += 1;
                    }
                }
                if !closed {
                    return Err(LexError {
                        message: "Unterminated string literal".to_string(),
                        span,
                    });
                }
                tokens.push(Token {
                    kind: TokenKind::String(s),
                    span,
                });
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
                if chars.get(i) == Some(&'.')
                    && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())
                {
                    i += 1;
                    col += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                        col += 1;
                    }
                }
                let raw: String = chars[start..i].iter().collect();
                let val = raw.parse::<f64>().map_err(|_| LexError {
                    message: format!("Invalid number `{raw}`"),
                    span,
                })?;
                tokens.push(Token {
                    kind: TokenKind::Number(val),
                    span,
                });
            }
            c if is_ident_start(c) => {
                let start = i;
                while i < chars.len() && is_ident_continue(chars[i]) {
                    i += 1;
                    col += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                tokens.push(Token {
                    kind: TokenKind::Ident(ident),
                    span,
                });
            }
            other => {
                return Err(LexError {
                    message: format!("Unexpected character `{other}`"),
                    span,
                });
            }
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span { line, col },
    });
    Ok(tokens)
}

#[inline]
fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

#[inline]
fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
