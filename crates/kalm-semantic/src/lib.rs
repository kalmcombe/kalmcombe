//! The semantic analyzer for Kalmcombe.
//!
//! [`analyze`] resolves the names and types in a program and checks that it
//! follows the rules of the language.

mod check;
pub mod error;
pub mod functions;
pub mod tree;
pub mod types;

use kalm_parser::ast::{self, Item};

use crate::{
    error::Error,
    functions::{FunctionId, FunctionTable},
    types::TypeTable,
};

/// Checks a program and turns it into a typed tree.
///
/// Returns all errors, sorted by position, if there are any. The list is empty
/// if the only problem is a part of the program that could not be parsed, since
/// the parser has already reported it.
pub fn analyze<'a>(program: &ast::Program<'a>) -> Result<tree::Program<'a>, Vec<Error>> {
    let mut errors = Vec::new();
    let types = TypeTable::new(program, &mut errors);
    let table = FunctionTable::new(program, &types, &mut errors);

    let functions: Vec<_> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(function) => Some(function),
            Item::TypeDef(_) => None,
        })
        .enumerate()
        .map(|(i, function)| {
            check::check_function(function, FunctionId(i), &types, &table, &mut errors)
        })
        .collect();
    errors.sort_by_key(|e| e.span.start);

    let functions = functions.into_iter().collect::<Option<Vec<_>>>();
    match (functions, table.main()) {
        (Some(functions), Some(main)) if errors.is_empty() => Ok(tree::Program { functions, main }),
        _ => Err(errors),
    }
}
