//! Semantic errors.

use std::fmt;

use kalm_parser::ast::Span;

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
        }
    }
}

impl std::error::Error for Error {}
