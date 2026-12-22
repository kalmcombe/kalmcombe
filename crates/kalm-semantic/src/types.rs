//! Types and the resolution of type names.

use std::{
    collections::{HashMap, hash_map::Entry},
    fmt,
};

use kalm_parser::ast::{Item, Program, TypeDef, TypeName};

use crate::error::{Error, ErrorKind};

/// A type.
///
/// Aliases are resolved, so `int` and `int32` are the same [`Type`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    /// An integer type.
    Int(IntType),
    /// `bool`
    Bool,
}

impl Type {
    /// Returns the built-in type called `name`, if any.
    pub fn builtin(name: &str) -> Option<Self> {
        Some(match name {
            "int8" => Self::Int(IntType::Int8),
            "int16" => Self::Int(IntType::Int16),
            "int32" | "int" => Self::Int(IntType::Int32),
            "int64" => Self::Int(IntType::Int64),
            "uint8" => Self::Int(IntType::Uint8),
            "uint16" => Self::Int(IntType::Uint16),
            "uint32" | "uint" => Self::Int(IntType::Uint32),
            "uint64" => Self::Int(IntType::Uint64),
            "bool" => Self::Bool,
            _ => return None,
        })
    }

    /// Returns the name of the type.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Int(ty) => ty.as_str(),
            Self::Bool => "bool",
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An integer type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntType {
    Int8,
    Int16,
    Int32,
    Int64,
    Uint8,
    Uint16,
    Uint32,
    Uint64,
}

impl IntType {
    /// Returns the name of the type.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Int8 => "int8",
            Self::Int16 => "int16",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint8 => "uint8",
            Self::Uint16 => "uint16",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
        }
    }

    /// Returns the size of the type in bits.
    pub const fn bits(self) -> u32 {
        match self {
            Self::Int8 | Self::Uint8 => 8,
            Self::Int16 | Self::Uint16 => 16,
            Self::Int32 | Self::Uint32 => 32,
            Self::Int64 | Self::Uint64 => 64,
        }
    }

    /// Returns whether the type has negative values.
    pub const fn is_signed(self) -> bool {
        matches!(self, Self::Int8 | Self::Int16 | Self::Int32 | Self::Int64)
    }

    /// Returns whether `value` is in the range of the type.
    pub const fn contains(self, value: i128) -> bool {
        self.wrap(value) == value
    }

    /// Converts `value` to the type, keeping the low bits in two's complement.
    pub const fn wrap(self, value: i128) -> i128 {
        let unused = i128::BITS - self.bits();
        let shifted = value << unused;
        if self.is_signed() {
            shifted >> unused
        } else {
            (shifted.cast_unsigned() >> unused).cast_signed()
        }
    }
}

impl fmt::Display for IntType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The types defined by the `type` statements of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeTable<'a> {
    /// The type each alias stands for, or `None` if its definition is invalid.
    aliases: HashMap<&'a str, Option<Type>>,
}

impl<'a> TypeTable<'a> {
    /// Resolves all `type` statements of `program`.
    ///
    /// The statements may refer to each other in any order. Errors are added to
    /// `errors`, in no particular order. If a name is defined more than once,
    /// the first definition is used.
    pub fn new(program: &Program<'a>, errors: &mut Vec<Error>) -> Self {
        let mut defs = HashMap::new();
        let mut order = Vec::new();
        let mut rejected = Vec::new();
        for item in &program.items {
            let Item::TypeDef(def) = item else {
                continue;
            };
            let name = def.name.name;
            let kind = if Type::builtin(name).is_some() {
                ErrorKind::BuiltinTypeRedefinition(name.to_owned())
            } else if let Entry::Vacant(entry) = defs.entry(name) {
                entry.insert(def);
                order.push(def);
                continue;
            } else {
                ErrorKind::DuplicateType(name.to_owned())
            };
            errors.push(Error {
                kind,
                span: def.name.span,
            });
            rejected.push(def);
        }

        let mut table = Self {
            aliases: HashMap::with_capacity(defs.len()),
        };
        for def in order {
            table.define(def, &defs, errors);
        }
        // The right-hand sides of unused definitions are still checked.
        for def in rejected {
            table.resolve(&def.ty, errors);
        }
        table
    }

    /// Returns the type called `name`.
    ///
    /// Adds an error to `errors` if the name is not defined. Returns `None`
    /// without adding an error if the definition of the name is invalid, since
    /// that has already been reported.
    pub fn resolve(&self, name: &TypeName<'_>, errors: &mut Vec<Error>) -> Option<Type> {
        if let Some(ty) = Type::builtin(name.name) {
            return Some(ty);
        }
        if let Some(&ty) = self.aliases.get(name.name) {
            return ty;
        }
        errors.push(Error {
            kind: ErrorKind::UndefinedType(name.name.to_owned()),
            span: name.span,
        });
        None
    }

    /// Resolves `def` and all definitions it depends on.
    fn define(
        &mut self,
        def: &TypeDef<'a>,
        defs: &HashMap<&'a str, &TypeDef<'a>>,
        errors: &mut Vec<Error>,
    ) {
        // Follow the definitions until one refers to a type that is built in,
        // already resolved, undefined, or on the path itself. This is a loop
        // rather than a recursion so that long chains cannot overflow the stack.
        let mut path: Vec<&TypeDef<'a>> = Vec::new();
        let mut next = Some(def);
        while let Some(def) = next {
            if self.aliases.contains_key(def.name.name) {
                break;
            }
            // Until the end of the path is known, the alias counts as invalid.
            self.aliases.insert(def.name.name, None);
            path.push(def);
            next = defs.get(def.ty.name).copied();
        }
        let Some(last) = path.last() else {
            return;
        };

        let cycle_start = path.iter().position(|def| def.name.name == last.ty.name);
        if let Some(start) = cycle_start {
            errors.push(cycle_error(&path[start..]));
            return;
        }

        let ty = self.resolve(&last.ty, errors);
        for def in path {
            self.aliases.insert(def.name.name, ty);
        }
    }
}

/// Creates the error for a cycle, reported at its first definition in the
/// source code.
fn cycle_error(cycle: &[&TypeDef<'_>]) -> Error {
    let first = (0..cycle.len())
        .min_by_key(|&i| cycle[i].span.start)
        .unwrap_or_default();
    let (before, after) = cycle.split_at(first);
    Error {
        kind: ErrorKind::TypeCycle(
            after
                .iter()
                .chain(before)
                .map(|def| def.name.name.to_owned())
                .collect(),
        ),
        span: cycle[first].name.span,
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use kalm_parser::{ast::Span, parser::parse};

    use super::*;

    /// Resolves the `type` statements in `source`, and then `name`.
    fn resolve(source: &str, name: &str) -> (Option<Type>, Vec<(ErrorKind, Range<usize>)>) {
        let program = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        let mut errors = Vec::new();
        let table = TypeTable::new(&program, &mut errors);
        let name = TypeName {
            name,
            span: Span::new(1000, 1001),
        };
        let ty = table.resolve(&name, &mut errors);
        errors.sort_by_key(|e| e.span.start);
        let errors = errors.into_iter().map(|e| (e.kind, e.span.into()));
        (ty, errors.collect())
    }

    fn cycle(names: &[&str]) -> ErrorKind {
        ErrorKind::TypeCycle(names.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn builtin_types() {
        for name in [
            "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "bool",
        ] {
            let (ty, errors) = resolve("", name);
            assert_eq!(ty.map(Type::as_str), Some(name));
            assert_eq!(errors, []);
        }
        assert_eq!(Type::builtin("int"), Some(Type::Int(IntType::Int32)));
        assert_eq!(Type::builtin("uint"), Some(Type::Int(IntType::Uint32)));
    }

    #[test]
    fn wrapping() {
        assert_eq!(IntType::Uint8.wrap(300), 44);
        assert_eq!(IntType::Uint32.wrap(-1), 4_294_967_295);
        assert_eq!(IntType::Int8.wrap(128), -128);
        assert_eq!(IntType::Int64.wrap(u64::MAX.into()), -1);
        assert_eq!(IntType::Uint64.wrap(-i128::from(u64::MAX)), 1);
        assert!(IntType::Int8.contains(-128) && !IntType::Int8.contains(128));
        assert!(IntType::Uint8.contains(255) && !IntType::Uint8.contains(-1));
    }

    #[test]
    fn aliases() {
        let source = "type A = int64; type B = A;";
        let int64 = Some(Type::Int(IntType::Int64));
        assert_eq!(resolve(source, "A"), (int64, vec![]));
        assert_eq!(resolve(source, "B"), (int64, vec![]));
    }

    #[test]
    fn aliases_may_be_used_before_their_definition() {
        let source = "type A = B; type B = C; type C = bool;";
        for name in ["A", "B", "C"] {
            assert_eq!(resolve(source, name), (Some(Type::Bool), vec![]));
        }
    }

    #[test]
    fn functions_do_not_conflict_with_types() {
        let source = "define A() {} type A = bool; define int() {}";
        assert_eq!(resolve(source, "A"), (Some(Type::Bool), vec![]));
    }

    #[test]
    fn undefined_types() {
        assert_eq!(
            resolve("", "A"),
            (
                None,
                vec![(ErrorKind::UndefinedType("A".to_owned()), 1000..1001)]
            )
        );
        // Reported once, not for every alias that depends on it.
        assert_eq!(
            resolve("type A = B; type B = X; type C = A;", "C"),
            (
                None,
                vec![(ErrorKind::UndefinedType("X".to_owned()), 21..22)]
            )
        );
    }

    #[test]
    fn duplicate_types() {
        assert_eq!(
            resolve("type A = int8; type A = X; type A = bool;", "A"),
            (
                Some(Type::Int(IntType::Int8)),
                vec![
                    (ErrorKind::DuplicateType("A".to_owned()), 20..21),
                    (ErrorKind::UndefinedType("X".to_owned()), 24..25),
                    (ErrorKind::DuplicateType("A".to_owned()), 32..33),
                ]
            )
        );
    }

    #[test]
    fn builtin_types_cannot_be_redefined() {
        assert_eq!(
            resolve("type int = int64; type bool = bool;", "int"),
            (
                Some(Type::Int(IntType::Int32)),
                vec![
                    (ErrorKind::BuiltinTypeRedefinition("int".to_owned()), 5..8),
                    (
                        ErrorKind::BuiltinTypeRedefinition("bool".to_owned()),
                        23..27
                    ),
                ]
            )
        );
    }

    #[test]
    fn cycles() {
        assert_eq!(
            resolve("type A = A;", "A"),
            (None, vec![(cycle(&["A"]), 5..6)])
        );
        assert_eq!(
            resolve("type A = B; type B = A;", "B"),
            (None, vec![(cycle(&["A", "B"]), 5..6)])
        );
        // `A` depends on the cycle but is not part of it.
        assert_eq!(
            resolve("type A = C; type B = C; type C = B; type D = A;", "D"),
            (None, vec![(cycle(&["B", "C"]), 17..18)])
        );
        assert_eq!(
            resolve("type A = A; type B = B;", "A"),
            (None, vec![(cycle(&["A"]), 5..6), (cycle(&["B"]), 17..18)])
        );
    }

    #[test]
    fn long_chains() {
        let mut source: String = (0..100_000)
            .map(|i| format!("type T{i} = T{};", i + 1))
            .collect();
        source.push_str("type T100000 = bool;");
        assert_eq!(resolve(&source, "T0"), (Some(Type::Bool), vec![]));
    }

    #[test]
    fn error_messages() {
        let message = |kind| {
            let span = Span::default();
            Error { kind, span }.to_string()
        };
        assert_eq!(
            message(ErrorKind::UndefinedType("A".to_owned())),
            "type `A` is not defined"
        );
        assert_eq!(
            message(cycle(&["A", "B"])),
            "type definitions form a cycle: `A` -> `B` -> `A`"
        );
    }
}
