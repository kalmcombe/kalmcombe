//! The abstract syntax tree.
//!
//! Every node carries a [`Span`], the byte range of the node in the source
//! code. Identifiers borrow their names from the source code.
//!
//! [`StmtKind::Error`] and [`ExprKind::Error`] stand for parts of the source
//! code that could not be parsed. The parser puts them in place of such parts
//! so that it can keep parsing and report more than one error.

use std::{fmt, ops::Range};

/// A byte range in the source code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    /// The byte offset of the start, inclusive.
    pub start: usize,
    /// The byte offset of the end, exclusive.
    pub end: usize,
}

impl Span {
    /// Creates a span from `start` to `end`.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

impl From<Range<usize>> for Span {
    fn from(range: Range<usize>) -> Self {
        Self::new(range.start, range.end)
    }
}

impl From<Span> for Range<usize> {
    fn from(span: Span) -> Self {
        span.start..span.end
    }
}

/// An identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ident<'a> {
    pub name: &'a str,
    pub span: Span,
}

/// A type name, such as `int32` or a name defined by a `type` statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeName<'a> {
    pub name: &'a str,
    pub span: Span,
}

/// A whole program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program<'a> {
    pub items: Vec<Item<'a>>,
}

/// A top-level item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item<'a> {
    /// A function definition.
    Function(Function<'a>),
    /// A type alias defined by a `type` statement.
    TypeDef(TypeDef<'a>),
}

/// A function definition: `define name(params) -> type { ... }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function<'a> {
    pub name: Ident<'a>,
    pub params: Vec<Param<'a>>,
    /// The return type, or `None` if the function does not return a value.
    pub return_type: Option<TypeName<'a>>,
    pub body: Block<'a>,
    pub span: Span,
}

/// A function parameter: `name: type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param<'a> {
    pub name: Ident<'a>,
    pub ty: TypeName<'a>,
    pub span: Span,
}

/// A type alias: `type name = type;`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeDef<'a> {
    pub name: Ident<'a>,
    pub ty: TypeName<'a>,
    pub span: Span,
}

/// A block: `{ statements }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block<'a> {
    pub stmts: Vec<Stmt<'a>>,
    pub span: Span,
}

/// A statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt<'a> {
    pub kind: StmtKind<'a>,
    pub span: Span,
}

/// The kind of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind<'a> {
    /// `print expr;`
    Print(Expr<'a>),
    /// `while cond { ... }`
    While { cond: Expr<'a>, body: Block<'a> },
    /// `if cond { ... } elif cond { ... } else { ... }`
    If {
        /// The `if` branch followed by the `elif` branches, in order.
        branches: Vec<CondBlock<'a>>,
        /// The `else` block, if any.
        else_block: Option<Block<'a>>,
    },
    /// `let name: type = value;`
    Let {
        name: Ident<'a>,
        /// The type annotation, or `None` if omitted.
        ty: Option<TypeName<'a>>,
        value: Expr<'a>,
    },
    /// `name = value;`
    Assign { name: Ident<'a>, value: Expr<'a> },
    /// `continue;`
    Continue,
    /// `break;`
    Break,
    /// `return;` or `return expr;`
    Return(Option<Expr<'a>>),
    /// `expr;`
    Expr(Expr<'a>),
    /// A statement that could not be parsed.
    Error,
}

/// A condition and the block that runs when it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CondBlock<'a> {
    pub cond: Expr<'a>,
    pub block: Block<'a>,
}

/// An expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr<'a> {
    pub kind: ExprKind<'a>,
    pub span: Span,
}

/// The kind of an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind<'a> {
    /// An integer literal.
    ///
    /// A unary `-` directly followed by an integer literal, such as `-128`,
    /// is a single negative literal. Hence the value ranges from
    /// `-u64::MAX` to `u64::MAX`. Whether it fits its type is checked later.
    Integer(i128),
    /// `true` or `false`.
    Bool(bool),
    /// A variable.
    Var(Ident<'a>),
    /// A function call: `callee(args)`.
    Call {
        callee: Ident<'a>,
        args: Vec<Expr<'a>>,
    },
    /// A unary operation.
    Unary { op: UnaryOp, operand: Box<Expr<'a>> },
    /// A binary operation.
    Binary {
        op: BinaryOp,
        lhs: Box<Expr<'a>>,
        rhs: Box<Expr<'a>>,
    },
    /// A type conversion: `expr as type`.
    Cast {
        expr: Box<Expr<'a>>,
        ty: TypeName<'a>,
    },
    /// An expression that could not be parsed.
    Error,
}

/// A unary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    /// `!`
    Not,
    /// `-`
    Neg,
}

impl UnaryOp {
    /// Returns the operator as written in the source code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Not => "!",
            Self::Neg => "-",
        }
    }
}

impl fmt::Display for UnaryOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&&`
    And,
    /// `||`
    Or,
}

impl BinaryOp {
    /// Returns the operator as written in the source code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::And => "&&",
            Self::Or => "||",
        }
    }
}

impl fmt::Display for BinaryOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_converts_to_and_from_range() {
        let span = Span::from(3..7);
        assert_eq!(span, Span::new(3, 7));
        assert_eq!(Range::from(span), 3..7);
    }

    #[test]
    fn operators_display_as_written() {
        assert_eq!(UnaryOp::Neg.to_string(), "-");
        assert_eq!(BinaryOp::Le.to_string(), "<=");
        assert_eq!(BinaryOp::Or.to_string(), "||");
    }
}
