//! Function declarations.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use kalm_parser::ast::{Function, Item, Program, Span};

use crate::{
    error::{Error, ErrorKind},
    types::{Type, TypeTable},
};

/// The name of the function where a program starts.
const MAIN: &str = "main";

/// Identifies a function by its position among the functions of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionId(pub usize);

/// The types of the parameters and the return value of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// The type of each parameter, or `None` if its type name is invalid.
    pub params: Vec<Option<Type>>,
    pub return_type: ReturnType,
}

/// What a function returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReturnType {
    /// The function does not return a value.
    Nothing,
    /// The function returns a value of the type, or of an unknown type if the
    /// type name is invalid.
    Value(Option<Type>),
}

/// The functions of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTable<'a> {
    /// The signature of every function, including duplicates, in source order.
    signatures: Vec<Signature>,
    ids: HashMap<&'a str, FunctionId>,
}

impl<'a> FunctionTable<'a> {
    /// Collects the functions of `program` and checks their declarations.
    ///
    /// Function bodies are not checked. Errors are added to `errors`, in no
    /// particular order. If a name is defined more than once, it refers to the
    /// first definition.
    pub fn new(program: &Program<'a>, types: &TypeTable<'a>, errors: &mut Vec<Error>) -> Self {
        let mut table = Self {
            signatures: Vec::new(),
            ids: HashMap::new(),
        };
        for item in &program.items {
            let Item::Function(function) = item else {
                continue;
            };
            let id = FunctionId(table.signatures.len());
            let name = function.name;
            match table.ids.entry(name.name) {
                Entry::Vacant(entry) => {
                    entry.insert(id);
                }
                Entry::Occupied(_) => errors.push(Error {
                    kind: ErrorKind::DuplicateFunction(name.name.to_owned()),
                    span: name.span,
                }),
            }
            check_duplicate_params(function, errors);
            if name.name == MAIN {
                check_main(function, errors);
            }
            table.signatures.push(signature(function, types, errors));
        }
        if !table.ids.contains_key(MAIN) {
            errors.push(Error {
                kind: ErrorKind::MissingMain,
                span: Span::default(),
            });
        }
        table
    }

    /// Returns the function called `name`, if any.
    pub fn get(&self, name: &str) -> Option<FunctionId> {
        self.ids.get(name).copied()
    }

    /// Returns the `main` function, if any.
    pub fn main(&self) -> Option<FunctionId> {
        self.get(MAIN)
    }

    /// Returns the signature of a function in this table.
    ///
    /// # Panics
    ///
    /// Panics if `id` does not belong to this table.
    pub fn signature(&self, id: FunctionId) -> &Signature {
        &self.signatures[id.0]
    }
}

fn signature(function: &Function<'_>, types: &TypeTable<'_>, errors: &mut Vec<Error>) -> Signature {
    Signature {
        params: function
            .params
            .iter()
            .map(|param| types.resolve(&param.ty, errors))
            .collect(),
        return_type: match &function.return_type {
            Some(ty) => ReturnType::Value(types.resolve(ty, errors)),
            None => ReturnType::Nothing,
        },
    }
}

fn check_duplicate_params(function: &Function<'_>, errors: &mut Vec<Error>) {
    let mut names = HashSet::new();
    for param in &function.params {
        if !names.insert(param.name.name) {
            errors.push(Error {
                kind: ErrorKind::DuplicateParam(param.name.name.to_owned()),
                span: param.name.span,
            });
        }
    }
}

/// Checks that `main` has neither parameters nor a return type.
fn check_main(main: &Function<'_>, errors: &mut Vec<Error>) {
    if let (Some(first), Some(last)) = (main.params.first(), main.params.last()) {
        errors.push(Error {
            kind: ErrorKind::MainWithParams,
            span: Span::new(first.span.start, last.span.end),
        });
    }
    if let Some(ty) = &main.return_type {
        errors.push(Error {
            kind: ErrorKind::MainWithReturnType,
            span: ty.span,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use kalm_parser::parser::parse;

    use super::*;
    use crate::types::IntType;

    const INT: Type = Type::Int(IntType::Int32);

    /// Collects the functions in `source`, and returns the signature of `f`.
    fn collect(source: &str) -> (Option<Signature>, Vec<(ErrorKind, Range<usize>)>) {
        let program = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        let mut errors = Vec::new();
        let types = TypeTable::new(&program, &mut errors);
        let functions = FunctionTable::new(&program, &types, &mut errors);
        let signature = functions.get("f").map(|id| functions.signature(id).clone());
        errors.sort_by_key(|e| e.span.start);
        let errors = errors.into_iter().map(|e| (e.kind, e.span.into()));
        (signature, errors.collect())
    }

    #[test]
    fn signatures() {
        assert_eq!(
            collect("define main() {} define f(a: int, b: T) -> T {} type T = bool;"),
            (
                Some(Signature {
                    params: vec![Some(INT), Some(Type::Bool)],
                    return_type: ReturnType::Value(Some(Type::Bool)),
                }),
                vec![]
            )
        );
        assert_eq!(
            collect("define f() {} define main() {}"),
            (
                Some(Signature {
                    params: vec![],
                    return_type: ReturnType::Nothing,
                }),
                vec![]
            )
        );
    }

    #[test]
    fn undefined_types() {
        assert_eq!(
            collect("define f(a: X, b: int) -> Y {} define main() {}"),
            (
                Some(Signature {
                    params: vec![None, Some(INT)],
                    return_type: ReturnType::Value(None),
                }),
                vec![
                    (ErrorKind::UndefinedType("X".to_owned()), 12..13),
                    (ErrorKind::UndefinedType("Y".to_owned()), 26..27),
                ]
            )
        );
    }

    #[test]
    fn duplicate_functions() {
        let source = "define f() {} define f(a: int) {} define main() {}";
        let program = parse(source).unwrap();
        let mut errors = Vec::new();
        let types = TypeTable::new(&program, &mut errors);
        let functions = FunctionTable::new(&program, &types, &mut errors);
        assert_eq!(
            errors,
            [Error {
                kind: ErrorKind::DuplicateFunction("f".to_owned()),
                span: Span::new(21, 22),
            }]
        );
        assert_eq!(functions.get("f"), Some(FunctionId(0)));
        assert_eq!(functions.get("main"), Some(FunctionId(2)));
        // The duplicate keeps its own signature.
        assert_eq!(functions.signature(FunctionId(1)).params, [Some(INT)]);
    }

    #[test]
    fn duplicate_params() {
        let (_, errors) = collect("define f(a: int, b: int, a: bool, a: int) {} define main() {}");
        assert_eq!(
            errors,
            [
                (ErrorKind::DuplicateParam("a".to_owned()), 25..26),
                (ErrorKind::DuplicateParam("a".to_owned()), 34..35),
            ]
        );
    }

    #[test]
    fn missing_main() {
        assert_eq!(collect(""), (None, vec![(ErrorKind::MissingMain, 0..0)]));
        let (_, errors) = collect("define f() {}");
        assert_eq!(errors, [(ErrorKind::MissingMain, 0..0)]);
    }

    #[test]
    fn main_takes_and_returns_nothing() {
        let (_, errors) = collect("define main(a: int, b: int) -> int {}");
        assert_eq!(
            errors,
            [
                (ErrorKind::MainWithParams, 12..26),
                (ErrorKind::MainWithReturnType, 31..34),
            ]
        );
    }
}
