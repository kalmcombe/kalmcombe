//! Function signatures and the resolution of function names.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use kalm_parser::ast::{Function, Ident, Item, Program, Span};

use crate::{
    error::{Error, ErrorKind},
    types::{Type, TypeTable},
};

/// The name of the function where a program starts.
const MAIN: &str = "main";

/// The signature of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature<'a> {
    pub name: Ident<'a>,
    pub params: Vec<Param<'a>>,
    pub return_type: ReturnType,
}

/// A function parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param<'a> {
    pub name: Ident<'a>,
    /// The type, or `None` if it is invalid.
    pub ty: Option<Type>,
}

/// What a function returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnType {
    /// The function does not return a value.
    Nothing,
    /// The function returns a value of the type.
    Value(Type),
    /// The function returns a value, but its type is invalid.
    Invalid,
}

/// The functions defined by a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTable<'a> {
    functions: HashMap<&'a str, Signature<'a>>,
}

impl<'a> FunctionTable<'a> {
    /// Collects the signatures of all functions of `program`.
    ///
    /// Also checks that `main` is defined with a valid signature. Errors are
    /// added to `errors`, in no particular order. If a name is defined more
    /// than once, the first definition is used.
    pub fn new(program: &Program<'a>, types: &TypeTable<'a>, errors: &mut Vec<Error>) -> Self {
        let mut functions = HashMap::new();
        for item in &program.items {
            let Item::Function(function) = item else {
                continue;
            };
            // The signatures of duplicate definitions are still checked.
            let signature = signature(function, types, errors);
            match functions.entry(function.name.name) {
                Entry::Vacant(entry) => {
                    if function.name.name == MAIN {
                        check_main(function, errors);
                    }
                    entry.insert(signature);
                }
                Entry::Occupied(_) => errors.push(Error {
                    kind: ErrorKind::DuplicateFunction(function.name.name.to_owned()),
                    span: function.name.span,
                }),
            }
        }
        if !functions.contains_key(MAIN) {
            errors.push(Error {
                kind: ErrorKind::MissingMain,
                span: Span::default(),
            });
        }
        Self { functions }
    }

    /// Returns the signature of the function called `name`, if it is defined.
    pub fn get(&self, name: &str) -> Option<&Signature<'a>> {
        self.functions.get(name)
    }
}

/// Resolves the types in the signature of `function` and checks that the names
/// of its parameters are distinct.
fn signature<'a>(
    function: &Function<'a>,
    types: &TypeTable<'a>,
    errors: &mut Vec<Error>,
) -> Signature<'a> {
    let mut names = HashSet::new();
    let mut params = Vec::with_capacity(function.params.len());
    for param in &function.params {
        if !names.insert(param.name.name) {
            errors.push(Error {
                kind: ErrorKind::DuplicateParam(param.name.name.to_owned()),
                span: param.name.span,
            });
        }
        params.push(Param {
            name: param.name,
            ty: types.resolve(&param.ty, errors),
        });
    }
    let return_type = match &function.return_type {
        None => ReturnType::Nothing,
        Some(ty) => types
            .resolve(ty, errors)
            .map_or(ReturnType::Invalid, ReturnType::Value),
    };
    Signature {
        name: function.name,
        params,
        return_type,
    }
}

/// Checks that `main` has neither parameters nor a return type.
fn check_main(main: &Function<'_>, errors: &mut Vec<Error>) {
    if let [first, .., last] | [first @ last] = &main.params[..] {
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

    /// Collects the functions in `source`.
    fn functions(source: &str) -> (FunctionTable<'_>, Vec<(ErrorKind, Range<usize>)>) {
        let program = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        let mut errors = Vec::new();
        let types = TypeTable::new(&program, &mut errors);
        let table = FunctionTable::new(&program, &types, &mut errors);
        errors.sort_by_key(|e| e.span.start);
        let errors = errors.into_iter().map(|e| (e.kind, e.span.into()));
        (table, errors.collect())
    }

    /// Returns the parameters and the return type of the function `name`.
    fn get<'a>(
        table: &FunctionTable<'a>,
        name: &str,
    ) -> (Vec<(&'a str, Option<Type>)>, ReturnType) {
        let signature = table.get(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(signature.name.name, name);
        let params = signature.params.iter().map(|p| (p.name.name, p.ty));
        (params.collect(), signature.return_type)
    }

    #[test]
    fn signatures() {
        let source = "define main() {} define f(a: int, b: T) -> T { return b; } type T = bool;";
        let (table, errors) = functions(source);
        assert_eq!(errors, []);
        assert_eq!(get(&table, "main"), (vec![], ReturnType::Nothing));
        assert_eq!(
            get(&table, "f"),
            (
                vec![
                    ("a", Some(Type::Int(IntType::Int32))),
                    ("b", Some(Type::Bool)),
                ],
                ReturnType::Value(Type::Bool)
            )
        );
        assert_eq!(table.get("g"), None);
        assert_eq!(table.get("T"), None);
    }

    #[test]
    fn undefined_types() {
        let (table, errors) = functions("define main() {} define f(a: X) -> Y {}");
        assert_eq!(
            errors,
            [
                (ErrorKind::UndefinedType("X".to_owned()), 29..30),
                (ErrorKind::UndefinedType("Y".to_owned()), 35..36),
            ]
        );
        assert_eq!(get(&table, "f"), (vec![("a", None)], ReturnType::Invalid));
    }

    #[test]
    fn duplicate_functions() {
        let (table, errors) =
            functions("define main() {} define f() {} define f(a: X) {} define f() {}");
        assert_eq!(
            errors,
            [
                (ErrorKind::DuplicateFunction("f".to_owned()), 38..39),
                (ErrorKind::UndefinedType("X".to_owned()), 43..44),
                (ErrorKind::DuplicateFunction("f".to_owned()), 56..57),
            ]
        );
        assert_eq!(get(&table, "f"), (vec![], ReturnType::Nothing));
    }

    #[test]
    fn duplicate_params() {
        let (_, errors) = functions("define main() {} define f(a: int, b: int, a: bool) {}");
        assert_eq!(
            errors,
            [(ErrorKind::DuplicateParam("a".to_owned()), 42..43)]
        );
    }

    #[test]
    fn params_may_have_the_name_of_a_function() {
        let (_, errors) = functions("define main() {} define f(f: int, main: int) {}");
        assert_eq!(errors, []);
    }

    #[test]
    fn missing_main() {
        assert_eq!(functions("").1, [(ErrorKind::MissingMain, 0..0)]);
        assert_eq!(
            functions("type main = int; define f() {}").1,
            [(ErrorKind::MissingMain, 0..0)]
        );
    }

    #[test]
    fn main_with_params_or_return_type() {
        assert_eq!(
            functions("define main(a: int) {}").1,
            [(ErrorKind::MainWithParams, 12..18)]
        );
        assert_eq!(
            functions("define main(a: int, b: int) -> int {}").1,
            [
                (ErrorKind::MainWithParams, 12..26),
                (ErrorKind::MainWithReturnType, 31..34),
            ]
        );
    }
}
