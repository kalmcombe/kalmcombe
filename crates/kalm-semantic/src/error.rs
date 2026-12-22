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
        }
    }
}

impl std::error::Error for Error {}
