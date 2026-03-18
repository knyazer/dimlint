#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

// ── Statements ──────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Spanned<T> {
    pub node: T,
    pub span: Span,
}

pub type Block = Vec<Spanned<Stmt>>;

#[derive(Debug, Clone)]
pub enum Stmt {
    /// `target = value`
    Assign(LValue, Expr),

    /// `if test: body else: orelse`
    If {
        test: Expr,
        body: Block,
        orelse: Block,
    },

    /// `for target in iter: body`
    For {
        target: LValue,
        iter: Expr,
        body: Block,
    },

    /// `def name(params): body`
    FuncDef {
        name: String,
        params: Params,
        body: Block,
    },

    /// `return value`
    Return(Option<Expr>),

    /// Bare expression as a statement (e.g. a function call for side effects).
    ExprStmt(Expr),

    /// `assert test, msg`
    Assert { test: Expr, msg: Option<Expr> },

    /// `global x, y, ...`
    Global(Vec<String>),

    /// `nonlocal x, y, ...`
    Nonlocal(Vec<String>),

    /// `break`
    Break,

    /// `continue`
    Continue,

    /// `pass` / `...` — no-op
    Pass,
}

#[derive(Debug, Clone)]
pub enum Expr {
    /// Unknown / unsupported — the interpreter should map this to `Value::top()`.
    Top,

    /// Integer, float, string, bool, or None literal.
    Literal(Literal),

    /// Variable reference.
    Name(String),

    /// `lhs op rhs` — arithmetic.
    BinOp {
        lhs: Box<Expr>,
        op: BinOp,
        rhs: Box<Expr>,
    },

    /// `-x`, `not x`
    UnaryOp { op: UnaryOp, operand: Box<Expr> },

    /// `lhs cmp rhs` — always a single comparison.
    /// Chains like `a < b < c` are desugared to `BinOp(And, ...)`.
    Compare {
        lhs: Box<Expr>,
        op: CmpOp,
        rhs: Box<Expr>,
    },

    /// `func(args...)`
    Call { func: Box<Expr>, args: Vec<CallArg> },

    /// `value.attr`
    Attribute { value: Box<Expr>, attr: String },

    /// `value[index]`
    Subscript { value: Box<Expr>, index: Box<Expr> },

    /// `[elts...]`
    List(Vec<Expr>),

    /// `(elts...)`
    Tuple(Vec<Expr>),

    /// `body if test else orelse`
    CondExpr {
        test: Box<Expr>,
        body: Box<Expr>,
        orelse: Box<Expr>,
    },

    /// `[elt for target in iter]` — single-clause only.
    /// Multi-clause comprehensions are nested during lowering.
    ListComp {
        elt: Box<Expr>,
        target: LValue,
        iter: Box<Expr>,
    },
}

#[derive(Debug, Clone)]
pub enum LValue {
    /// Simple variable: `x = ...`
    Name(String),

    /// Tuple unpacking: `a, b = ...`
    Tuple(Vec<LValue>),

    /// Subscript assignment: `xs[0] = ...`
    Subscript { value: Box<Expr>, index: Box<Expr> },
}

#[derive(Debug, Clone)]
pub struct Params {
    /// All parameters in declaration order. The `kind` field on each
    /// param distinguishes positional-only / normal / keyword-only.
    pub params: Vec<Param>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
    pub kind: ParamKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    /// Before `/` in the signature.
    PosOnly,
    /// Between `/` and `*`.
    Normal,
    /// After `*` in the signature.
    KwOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    NotEq,
    Lt,
    LtE,
    Gt,
    GtE,
    Is,
    IsNot,
    In,
    NotIn,
}

#[derive(Debug, Clone)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    None,
}

#[derive(Debug, Clone)]
pub enum CallArg {
    /// Positional argument: `f(x)`
    Positional(Expr),
    /// Keyword argument: `f(name=x)`
    Keyword { name: String, value: Expr },
}
