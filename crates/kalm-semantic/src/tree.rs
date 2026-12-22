//! The typed tree, the result of semantic analysis.
//!
//! All names and types are resolved: variables and functions are referred to by
//! [`VarId`] and [`FunctionId`], and every expression carries its type.

use kalm_parser::ast::Span;
pub use kalm_parser::ast::{BinaryOp, UnaryOp};

use crate::{functions::FunctionId, types::Type};

/// A whole program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program<'a> {
    /// All functions. A [`FunctionId`] is an index into this list.
    pub functions: Vec<Function<'a>>,
    /// The function where the program starts.
    pub main: FunctionId,
}

/// A function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function<'a> {
    pub name: &'a str,
    /// The parameters, in order.
    pub params: Vec<VarId>,
    /// The return type, or `None` if the function does not return a value.
    pub return_type: Option<Type>,
    /// All variables of the function, including the parameters. A [`VarId`] is
    /// an index into this list.
    pub vars: Vec<Var<'a>>,
    pub body: Block,
}

/// Identifies a variable by its position among the variables of its function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VarId(pub usize);

/// A variable.
///
/// Different variables of a function may have the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Var<'a> {
    pub name: &'a str,
    pub ty: Type,
}

/// The statements of a block.
pub type Block = Vec<Stmt>;

/// A statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    /// Prints a value.
    Print(Expr),
    /// Runs `body` as long as `cond` holds.
    While { cond: Expr, body: Block },
    /// Runs the first branch whose condition holds, or else `else_block`.
    If {
        branches: Vec<CondBlock>,
        else_block: Option<Block>,
    },
    /// Declares a variable.
    Let { var: VarId, value: Expr },
    /// Assigns to a variable.
    Assign { var: VarId, value: Expr },
    /// Continues with the next iteration of the innermost loop.
    Continue,
    /// Leaves the innermost loop.
    Break,
    /// Returns from the function.
    Return(Option<Expr>),
    /// Calls a function and discards its return value, if any.
    Call(Call),
    /// Evaluates an expression other than a call and discards its value.
    Expr(Expr),
}

/// A condition and the block that runs when it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CondBlock {
    pub cond: Expr,
    pub block: Block,
}

/// A function call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub function: FunctionId,
    pub args: Vec<Expr>,
}

/// An expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

/// The kind of an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// An integer. The value is in the range of the type of the expression.
    Integer(i128),
    /// `true` or `false`.
    Bool(bool),
    /// A variable.
    Var(VarId),
    /// A call of a function that returns a value.
    Call(Call),
    /// A unary operation.
    Unary { op: UnaryOp, operand: Box<Expr> },
    /// A binary operation. The operands have the same type.
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// A conversion to the type of the expression.
    Cast(Box<Expr>),
}
