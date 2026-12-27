//! Abstract Syntax Tree for the Tessera UI (`.tess`) language v0.1.

/// Source location for friendly diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

/// Top-level parsed `.tess` document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub items: Vec<Item>,
}

/// Any item that can appear at top-level or inside a `{ ... }` block.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// `state isim: değer`
    State {
        name: String,
        value: Expr,
        span: Span,
    },
    /// `anahtar: değer`
    Property {
        name: String,
        value: Expr,
        span: Span,
    },
    /// `if(koşul) { ... } [else { ... }]`
    If {
        condition: Expr,
        then_body: Vec<Item>,
        else_body: Vec<Item>,
        span: Span,
    },
    /// `each(liste) { ... }` or `each(row in liste) { ... }`
    Each {
        binding: Option<String>,
        iterable: Expr,
        body: Vec<Item>,
        span: Span,
    },
    /// Reusable component definition: `component Card(title, accent) { ... }`
    ComponentDef {
        name: String,
        params: Vec<String>,
        body: Vec<Item>,
        span: Span,
    },
    /// `eleman(argümanlar) { ... }` (also covers `hover { ... }`, `press { ... }`,
    /// `shader("glow.wgsl") { ... }`, `spacer()`, etc.)
    Node(Node),
}

/// A declarative UI node, state block, or shader block.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub args: Vec<Arg>,
    pub body: Vec<Item>,
    pub span: Span,
}

/// Positional or named argument inside `(...)`, e.g. `"Kaydet"` or `stiffness: 280`.
#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
}

/// Property value, condition, or event action expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    String(String),
    Bool(bool),
    Color(String),
    Ident(String),
    /// Dotted access path, e.g. `theme.primary`, `state.glow`, `app.count`.
    Path(Vec<String>),
    /// Tuple value, e.g. `(16, 8)`.
    Tuple(Vec<Expr>),
    /// Call expression, e.g. `spring(stiffness: 280, damping: 24)` or `app.update()`.
    Call {
        callee: Box<Expr>,
        args: Vec<Arg>,
    },
    /// Unary operation, e.g. `!open` or `-12`.
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    /// Binary comparison/arithmetic/logical expression.
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
    },
    /// Local state assignment used in event properties, e.g. `on_click: open = !open`.
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    Add,
    Sub,
    Mul,
    Div,
}
