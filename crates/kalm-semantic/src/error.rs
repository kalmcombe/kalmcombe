//! Semantic errors.

use std::fmt;

use kalm_parser::ast::{BinaryOp, Span, UnaryOp};

use crate::types::{IntType, Type};

/// An error found during semantic analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub span: Span,
}

/// The kind of an [`Error`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// A type name that is not defined.
    UndefinedType(String),
    /// A `type` statement for a name that another `type` statement defines.
    DuplicateType(String),
    /// A `type` statement for the name of a built-in type.
    BuiltinTypeRedefinition(String),
    /// `type` statements that refer to each other in a cycle.
    ///
    /// Holds the names in the cycle, each one defined as the next and the last
    /// one defined as the first.
    TypeCycle(Vec<String>),
    /// A function with the name of another function.
    DuplicateFunction(String),
    /// A parameter with the name of another parameter of the same function.
    DuplicateParam(String),
    /// The program has no `main` function.
    ///
    /// The span is empty, since there is no source code to point at.
    MissingMain,
    /// `main` has parameters.
    MainWithParams,
    /// `main` has a return type.
    MainWithReturnType,
    /// A name that is neither a variable nor a function.
    UndefinedName(String),
    /// A variable with the name of another variable in the same block.
    DuplicateVariable(String),
    /// A call of something other than a function.
    NotAFunction(String),
    /// A function name used other than to call the function.
    FunctionAsValue(String),
    /// An assignment to a function.
    AssignmentToFunction(String),
    /// A call with the wrong number of arguments.
    ArgumentCount {
        function: String,
        expected: usize,
        found: usize,
    },
    /// A call used as a value although the function does not return one.
    NoReturnValue(String),
    /// An expression of the wrong type.
    TypeMismatch { expected: Type, found: Type },
    /// An integer literal outside the range of its type.
    LiteralOutOfRange { value: i128, ty: IntType },
    /// A unary operator used with a type it does not support.
    InvalidUnaryOperand { op: UnaryOp, ty: Type },
    /// A binary operator used with a type it does not support.
    InvalidBinaryOperand { op: BinaryOp, ty: Type },
    /// A binary operator used with operands of different types.
    MismatchedOperands { op: BinaryOp, lhs: Type, rhs: Type },
    /// A type conversion that is not allowed.
    InvalidCast { from: Type, to: Type },
    /// `break` outside a loop.
    BreakOutsideLoop,
    /// `continue` outside a loop.
    ContinueOutsideLoop,
    /// `return` without a value in a function that returns one.
    MissingReturnValue,
    /// `return` with a value in a function that does not return one.
    UnexpectedReturnValue,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ErrorKind::UndefinedType(name) => write!(f, "type `{name}` is not defined"),
            ErrorKind::DuplicateType(name) => {
                write!(f, "type `{name}` is defined more than once")
            }
            ErrorKind::BuiltinTypeRedefinition(name) => {
                write!(f, "built-in type `{name}` cannot be redefined")
            }
            ErrorKind::TypeCycle(names) => {
                f.write_str("type definitions form a cycle: ")?;
                for name in names {
                    write!(f, "`{name}` -> ")?;
                }
                match names.first() {
                    Some(first) => write!(f, "`{first}`"),
                    None => Ok(()),
                }
            }
            ErrorKind::DuplicateFunction(name) => {
                write!(f, "function `{name}` is defined more than once")
            }
            ErrorKind::DuplicateParam(name) => {
                write!(f, "parameter `{name}` is declared more than once")
            }
            ErrorKind::MissingMain => f.write_str("function `main` is not defined"),
            ErrorKind::MainWithParams => f.write_str("function `main` cannot have parameters"),
            ErrorKind::MainWithReturnType => {
                f.write_str("function `main` cannot have a return type")
            }
            ErrorKind::UndefinedName(name) => write!(f, "`{name}` is not defined"),
            ErrorKind::DuplicateVariable(name) => {
                write!(f, "variable `{name}` is already declared in this block")
            }
            ErrorKind::NotAFunction(name) => write!(f, "`{name}` is not a function"),
            ErrorKind::FunctionAsValue(name) => {
                write!(f, "function `{name}` cannot be used as a value")
            }
            ErrorKind::AssignmentToFunction(name) => {
                write!(f, "cannot assign to function `{name}`")
            }
            ErrorKind::ArgumentCount {
                function,
                expected,
                found,
            } => write!(
                f,
                "wrong number of arguments for function `{function}`: expected {expected}, found {found}"
            ),
            ErrorKind::NoReturnValue(name) => {
                write!(f, "function `{name}` does not return a value")
            }
            ErrorKind::TypeMismatch { expected, found } => {
                write!(f, "expected type `{expected}`, found `{found}`")
            }
            ErrorKind::LiteralOutOfRange { value, ty } => {
                write!(f, "integer literal {value} is out of range for type `{ty}`")
            }
            ErrorKind::InvalidUnaryOperand { op, ty } => {
                write!(f, "operator `{op}` cannot be used with type `{ty}`")
            }
            ErrorKind::InvalidBinaryOperand { op, ty } => {
                write!(f, "operator `{op}` cannot be used with type `{ty}`")
            }
            ErrorKind::MismatchedOperands { op, lhs, rhs } => write!(
                f,
                "operands of `{op}` have different types `{lhs}` and `{rhs}`"
            ),
            ErrorKind::InvalidCast { from, to } => {
                write!(f, "cannot convert type `{from}` to `{to}`")
            }
            ErrorKind::BreakOutsideLoop => f.write_str("`break` outside a loop"),
            ErrorKind::ContinueOutsideLoop => f.write_str("`continue` outside a loop"),
            ErrorKind::MissingReturnValue => f.write_str("`return` needs a value in this function"),
            ErrorKind::UnexpectedReturnValue => {
                f.write_str("`return` cannot have a value in this function")
            }
        }
    }
}

impl std::error::Error for Error {}
