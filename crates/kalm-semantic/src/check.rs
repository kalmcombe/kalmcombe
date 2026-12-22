//! Checks of function bodies.
//!
//! The methods of [`Checker`] return `None` if they find an error, after adding
//! it to the list of errors. What depends on an invalid part is not checked, so
//! that one mistake is not reported more than once.

use std::collections::HashMap;

use kalm_parser::ast::{self, BinaryOp, Ident, Span, UnaryOp};

use crate::{
    error::{Error, ErrorKind},
    functions::{FunctionId, FunctionTable, ReturnType},
    tree::{Block, Call, CondBlock, Expr, ExprKind, Function, Stmt, Var, VarId},
    types::{IntType, Type, TypeTable},
};

/// The type of integer literals and variables if nothing else determines it.
const DEFAULT_INT: IntType = IntType::Int32;

/// Checks the body of `function`, whose ID is `id`.
pub(crate) fn check_function<'a>(
    function: &ast::Function<'a>,
    id: FunctionId,
    types: &TypeTable<'a>,
    functions: &FunctionTable<'a>,
    errors: &mut Vec<Error>,
) -> Option<Function<'a>> {
    let signature = functions.signature(id);
    let mut checker = Checker {
        types,
        functions,
        errors,
        return_type: signature.return_type,
        vars: Vec::new(),
        scopes: vec![HashMap::new()],
        loop_depth: 0,
    };
    // The parameters belong to the same scope as the top level of the body.
    let params = function
        .params
        .iter()
        .zip(&signature.params)
        .map(|(param, &ty)| checker.declare(param.name.name, ty))
        .collect();
    let body = checker.stmts(&function.body);

    let vars: Option<_> = checker
        .vars
        .into_iter()
        .map(|(name, ty)| Some(Var { name, ty: ty? }))
        .collect();
    let return_type = match signature.return_type {
        ReturnType::Nothing => None,
        ReturnType::Value(ty) => Some(ty?),
    };
    Some(Function {
        name: function.name.name,
        params,
        return_type,
        vars: vars?,
        body: body?,
    })
}

/// What a name of a variable or function refers to.
enum Name {
    Var(VarId),
    Function(FunctionId),
}

struct Checker<'a, 'c> {
    types: &'c TypeTable<'a>,
    functions: &'c FunctionTable<'a>,
    errors: &'c mut Vec<Error>,
    /// What the function returns.
    return_type: ReturnType,
    /// The name and type of each variable. The type is `None` if it is invalid.
    vars: Vec<(&'a str, Option<Type>)>,
    /// The variables in each enclosing block, from the outermost to the
    /// innermost.
    scopes: Vec<HashMap<&'a str, VarId>>,
    /// The number of enclosing loops.
    loop_depth: usize,
}

impl<'a> Checker<'a, '_> {
    /// Adds an error. Returns `None` for convenience.
    fn error<T>(&mut self, kind: ErrorKind, span: Span) -> Option<T> {
        self.errors.push(Error { kind, span });
        None
    }

    /// Declares a variable in the innermost scope.
    ///
    /// If the scope already has a variable of that name but of another type,
    /// it is unclear which one the name is meant to refer to, so its type
    /// becomes unknown. Reporting the duplicate is left to the caller.
    fn declare(&mut self, name: &'a str, ty: Option<Type>) -> VarId {
        let id = VarId(self.vars.len());
        let previous = self.scopes.last().and_then(|scope| scope.get(name));
        let ty = match previous {
            Some(previous) if self.vars[previous.0].1 != ty => None,
            _ => ty,
        };
        self.vars.push((name, ty));
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, id);
        }
        id
    }

    /// Looks up a variable or function. Variables hide functions.
    fn lookup(&mut self, name: &Ident<'_>) -> Option<Name> {
        let var = self.scopes.iter().rev().find_map(|s| s.get(name.name));
        if let Some(&id) = var {
            Some(Name::Var(id))
        } else if let Some(id) = self.functions.get(name.name) {
            Some(Name::Function(id))
        } else {
            self.error(ErrorKind::UndefinedName(name.name.to_owned()), name.span)
        }
    }

    /// Checks a block in a new scope.
    fn block(&mut self, block: &ast::Block<'a>) -> Option<Block> {
        self.scopes.push(HashMap::new());
        let stmts = self.stmts(block);
        self.scopes.pop();
        stmts
    }

    /// Checks the statements of a block in the current scope.
    fn stmts(&mut self, block: &ast::Block<'a>) -> Option<Block> {
        all(block.stmts.iter().map(|stmt| self.stmt(stmt)))
    }

    fn stmt(&mut self, stmt: &ast::Stmt<'a>) -> Option<Stmt> {
        match &stmt.kind {
            ast::StmtKind::Print(expr) => Some(Stmt::Print(self.expr(expr, None)?)),
            ast::StmtKind::While { cond, body } => {
                let cond = self.expr_of_type(cond, Some(Type::Bool));
                self.loop_depth += 1;
                let body = self.block(body);
                self.loop_depth -= 1;
                Some(Stmt::While {
                    cond: cond?,
                    body: body?,
                })
            }
            ast::StmtKind::If {
                branches,
                else_block,
            } => {
                let branches = all(branches.iter().map(|branch| {
                    let cond = self.expr_of_type(&branch.cond, Some(Type::Bool));
                    let block = self.block(&branch.block);
                    Some(CondBlock {
                        cond: cond?,
                        block: block?,
                    })
                }));
                let else_block = match else_block {
                    Some(block) => self.block(block).map(Some),
                    None => Some(None),
                };
                Some(Stmt::If {
                    branches: branches?,
                    else_block: else_block?,
                })
            }
            ast::StmtKind::Let { name, ty, value } => {
                let ty = match ty {
                    Some(ty) => self.types.resolve(ty, self.errors),
                    None => Some(Type::Int(DEFAULT_INT)),
                };
                // The variable is not visible in its own initializer.
                let value = self.expr_of_type(value, ty);
                if self
                    .scopes
                    .last()
                    .is_some_and(|s| s.contains_key(name.name))
                {
                    self.errors.push(Error {
                        kind: ErrorKind::DuplicateVariable(name.name.to_owned()),
                        span: name.span,
                    });
                }
                let var = self.declare(name.name, ty);
                Some(Stmt::Let { var, value: value? })
            }
            ast::StmtKind::Assign { name, value } => {
                let var = match self.lookup(name) {
                    Some(Name::Var(id)) => Some(id),
                    Some(Name::Function(_)) => self.error(
                        ErrorKind::AssignmentToFunction(name.name.to_owned()),
                        name.span,
                    ),
                    None => None,
                };
                let ty = var.and_then(|id| self.vars[id.0].1);
                let value = self.expr_of_type(value, ty);
                Some(Stmt::Assign {
                    var: var?,
                    value: value?,
                })
            }
            ast::StmtKind::Continue if self.loop_depth == 0 => {
                self.error(ErrorKind::ContinueOutsideLoop, stmt.span)
            }
            ast::StmtKind::Continue => Some(Stmt::Continue),
            ast::StmtKind::Break if self.loop_depth == 0 => {
                self.error(ErrorKind::BreakOutsideLoop, stmt.span)
            }
            ast::StmtKind::Break => Some(Stmt::Break),
            ast::StmtKind::Return(value) => match (value, self.return_type) {
                (None, ReturnType::Nothing) => Some(Stmt::Return(None)),
                (Some(value), ReturnType::Value(ty)) => {
                    Some(Stmt::Return(Some(self.expr_of_type(value, ty)?)))
                }
                (None, ReturnType::Value(_)) => {
                    self.error(ErrorKind::MissingReturnValue, stmt.span)
                }
                (Some(value), ReturnType::Nothing) => {
                    self.errors.push(Error {
                        kind: ErrorKind::UnexpectedReturnValue,
                        span: value.span,
                    });
                    // Errors inside the value are still found. Whether it has a
                    // value or fits a type does not matter here.
                    if let ast::ExprKind::Call { callee, args } = &value.kind {
                        self.call(callee, args, value.span);
                    } else if !is_literal(value) {
                        self.expr(value, None);
                    }
                    None
                }
            },
            ast::StmtKind::Expr(expr) => match &expr.kind {
                // Unlike in other places, the function may return nothing.
                ast::ExprKind::Call { callee, args } => {
                    Some(Stmt::Call(self.call(callee, args, expr.span)?))
                }
                _ => Some(Stmt::Expr(self.expr(expr, None)?)),
            },
            // The parser has already reported the error.
            ast::StmtKind::Error => None,
        }
    }

    /// Checks an expression that must have the type `ty`.
    ///
    /// If `ty` is `None`, the type is unknown because of another error, and any
    /// type is accepted.
    fn expr_of_type(&mut self, expr: &ast::Expr<'a>, ty: Option<Type>) -> Option<Expr> {
        if ty.is_none() && is_literal(expr) {
            // The range of the literal cannot be checked.
            return None;
        }
        let expr = self.expr(expr, ty)?;
        match ty {
            Some(expected) if expected != expr.ty => self.error(
                ErrorKind::TypeMismatch {
                    expected,
                    found: expr.ty,
                },
                expr.span,
            ),
            _ => Some(expr),
        }
    }

    /// Checks an expression.
    ///
    /// `hint` is the type that integer literals in the expression get if the
    /// expression itself does not determine it. The result may have another
    /// type.
    fn expr(&mut self, expr: &ast::Expr<'a>, hint: Option<Type>) -> Option<Expr> {
        let span = expr.span;
        let (kind, ty) = match &expr.kind {
            &ast::ExprKind::Integer(value) => {
                let ty = match hint {
                    Some(Type::Int(ty)) => ty,
                    _ => DEFAULT_INT,
                };
                if !ty.contains(value) {
                    return self.error(ErrorKind::LiteralOutOfRange { value, ty }, span);
                }
                (ExprKind::Integer(value), Type::Int(ty))
            }
            &ast::ExprKind::Bool(value) => (ExprKind::Bool(value), Type::Bool),
            ast::ExprKind::Var(name) => match self.lookup(name)? {
                Name::Var(id) => (ExprKind::Var(id), self.vars[id.0].1?),
                Name::Function(_) => {
                    return self.error(ErrorKind::FunctionAsValue(name.name.to_owned()), span);
                }
            },
            ast::ExprKind::Call { callee, args } => {
                let call = self.call(callee, args, span)?;
                match self.functions.signature(call.function).return_type {
                    ReturnType::Value(ty) => (ExprKind::Call(call), ty?),
                    ReturnType::Nothing => {
                        return self.error(ErrorKind::NoReturnValue(callee.name.to_owned()), span);
                    }
                }
            }
            ast::ExprKind::Unary { op, operand } => {
                let operand = self.expr(operand, hint)?;
                let ty = operand.ty;
                let valid = match op {
                    UnaryOp::Not => ty == Type::Bool,
                    UnaryOp::Neg => matches!(ty, Type::Int(ty) if ty.is_signed()),
                };
                if !valid {
                    return self.error(ErrorKind::InvalidUnaryOperand { op: *op, ty }, span);
                }
                let operand = Box::new(operand);
                (ExprKind::Unary { op: *op, operand }, ty)
            }
            ast::ExprKind::Binary { op, lhs, rhs } => {
                return self.binary(*op, lhs, rhs, hint, span);
            }
            ast::ExprKind::Cast { expr, ty } => return self.cast(expr, ty, span),
            // The parser has already reported the error.
            ast::ExprKind::Error => return None,
        };
        Some(Expr { kind, ty, span })
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        lhs: &ast::Expr<'a>,
        rhs: &ast::Expr<'a>,
        hint: Option<Type>,
        span: Span,
    ) -> Option<Expr> {
        // The type of the result is only related to the type of the operands in
        // arithmetic operations.
        let hint = hint.filter(|_| is_arithmetic(op));
        let (lhs, rhs) = match (is_literal(lhs), is_literal(rhs)) {
            (true, true) => (self.expr(lhs, hint), self.expr(rhs, hint)),
            (true, false) => {
                let rhs = self.expr(rhs, hint)?;
                (self.expr(lhs, Some(rhs.ty)), Some(rhs))
            }
            (false, true) => {
                let lhs = self.expr(lhs, hint)?;
                let rhs = self.expr(rhs, Some(lhs.ty));
                (Some(lhs), rhs)
            }
            (false, false) => {
                let lhs = self.expr(lhs, hint);
                let lhs_ty = lhs.as_ref().map(|lhs| lhs.ty);
                (lhs, self.expr(rhs, lhs_ty))
            }
        };
        let (lhs, rhs) = (lhs?, rhs?);

        let mut valid = true;
        for operand in [&lhs, &rhs] {
            if !accepts(op, operand.ty) {
                let ty = operand.ty;
                self.errors.push(Error {
                    kind: ErrorKind::InvalidBinaryOperand { op, ty },
                    span: operand.span,
                });
                valid = false;
            }
        }
        if !valid {
            return None;
        }
        if lhs.ty != rhs.ty {
            let kind = ErrorKind::MismatchedOperands {
                op,
                lhs: lhs.ty,
                rhs: rhs.ty,
            };
            return self.error(kind, span);
        }

        let ty = if is_arithmetic(op) {
            lhs.ty
        } else {
            Type::Bool
        };
        Some(Expr {
            kind: ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty,
            span,
        })
    }

    fn cast(&mut self, expr: &ast::Expr<'a>, ty: &ast::TypeName<'a>, span: Span) -> Option<Expr> {
        let ty = self.types.resolve(ty, self.errors);
        // A literal is converted directly, without giving it a type first, so its
        // range is not checked.
        if let &ast::ExprKind::Integer(value) = &expr.kind {
            return match ty? {
                Type::Int(int) => Some(Expr {
                    kind: ExprKind::Integer(int.wrap(value)),
                    ty: Type::Int(int),
                    span,
                }),
                Type::Bool => self.error(
                    ErrorKind::InvalidCast {
                        from: Type::Int(DEFAULT_INT),
                        to: Type::Bool,
                    },
                    span,
                ),
            };
        }
        if ty.is_none() && is_literal(expr) {
            return None;
        }
        let expr = self.expr(expr, None)?;
        let ty = ty?;
        if ty == Type::Bool && expr.ty != Type::Bool {
            return self.error(
                ErrorKind::InvalidCast {
                    from: expr.ty,
                    to: ty,
                },
                span,
            );
        }
        Some(Expr {
            kind: ExprKind::Cast(Box::new(expr)),
            ty,
            span,
        })
    }

    fn call(&mut self, callee: &Ident<'a>, args: &[ast::Expr<'a>], span: Span) -> Option<Call> {
        let function = match self.lookup(callee) {
            Some(Name::Function(id)) => Some(id),
            Some(Name::Var(_)) => {
                self.error(ErrorKind::NotAFunction(callee.name.to_owned()), callee.span)
            }
            None => None,
        };
        let functions = self.functions;
        let params = match function {
            Some(id) => functions.signature(id).params.as_slice(),
            None => &[],
        };
        let checked = all(args.iter().enumerate().map(|(i, arg)| {
            let ty = params.get(i).copied().flatten();
            self.expr_of_type(arg, ty)
        }));
        let function = function?;
        if args.len() != params.len() {
            let kind = ErrorKind::ArgumentCount {
                function: callee.name.to_owned(),
                expected: params.len(),
                found: args.len(),
            };
            return self.error(kind, span);
        }
        Some(Call {
            function,
            args: checked?,
        })
    }
}

/// Collects all values, or returns `None` if any of them is `None`.
///
/// Unlike collecting into an `Option`, this does not stop at the first `None`,
/// so that the errors in all items are found.
fn all<T>(items: impl Iterator<Item = Option<T>>) -> Option<Vec<T>> {
    let items: Vec<_> = items.collect();
    items.into_iter().collect()
}

/// Returns whether `expr` consists of integer literals only, so that its type
/// depends on where it is used.
fn is_literal(expr: &ast::Expr<'_>) -> bool {
    match &expr.kind {
        ast::ExprKind::Integer(_) => true,
        ast::ExprKind::Unary {
            op: UnaryOp::Neg,
            operand,
        } => is_literal(operand),
        ast::ExprKind::Binary { op, lhs, rhs } => {
            is_arithmetic(*op) && is_literal(lhs) && is_literal(rhs)
        }
        _ => false,
    }
}

fn is_arithmetic(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
    )
}

/// Returns whether `op` can be used with operands of the type `ty`.
fn accepts(op: BinaryOp, ty: Type) -> bool {
    match op {
        BinaryOp::And | BinaryOp::Or => ty == Type::Bool,
        BinaryOp::Eq | BinaryOp::Ne => true,
        _ => matches!(ty, Type::Int(_)),
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use kalm_parser::parser::parse;

    use super::*;
    use crate::{analyze, tree::Program};

    const INT32: Type = Type::Int(IntType::Int32);
    const INT64: Type = Type::Int(IntType::Int64);

    /// Functions the tests can call.
    const PRELUDE: &str = "define nothing() {} define one() -> int { return 1; } \
                           define wide(a: int64, b: bool) -> int64 { return a; } ";

    fn program(source: &str) -> Program<'_> {
        let ast = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        analyze(&ast).unwrap_or_else(|e| panic!("{source}: {e:?}"))
    }

    /// Formats an expression as an S-expression, with the type of each integer.
    fn sexp(expr: &Expr) -> String {
        let args = |args: &[Expr]| args.iter().map(|e| format!(" {}", sexp(e))).collect();
        match &expr.kind {
            ExprKind::Integer(n) => format!("{n}:{}", expr.ty),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Var(id) => format!("v{}", id.0),
            ExprKind::Call(call) => {
                let args: String = args(&call.args);
                format!("(f{}{args})", call.function.0)
            }
            ExprKind::Unary { op, operand } => format!("({op} {})", sexp(operand)),
            ExprKind::Binary { op, lhs, rhs } => format!("({op} {} {})", sexp(lhs), sexp(rhs)),
            ExprKind::Cast(e) => format!("(as {} {})", sexp(e), expr.ty),
        }
    }

    /// Checks the body of `main`, and returns the value and type of the
    /// expression in its last statement, which must be `print`.
    fn last(body: &str) -> (String, Type) {
        let source = format!("{PRELUDE}define main() {{ {body} }}");
        let program = program(&source);
        match program.functions[program.main.0].body.last() {
            Some(Stmt::Print(e)) => (sexp(e), e.ty),
            other => panic!("{source}: {other:?}"),
        }
    }

    /// Returns the errors in the body of `main`, with the source code at which
    /// they are reported.
    fn errors(body: &str) -> Vec<(ErrorKind, String)> {
        let source = format!("{PRELUDE}define main() {{ {body} }}");
        errors_in(&source)
    }

    fn errors_in(source: &str) -> Vec<(ErrorKind, String)> {
        let ast = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        analyze(&ast)
            .expect_err(source)
            .into_iter()
            .map(|e| (e.kind, source[Range::from(e.span)].to_owned()))
            .collect()
    }

    fn error(kind: ErrorKind, at: &str) -> Vec<(ErrorKind, String)> {
        vec![(kind, at.to_owned())]
    }

    fn mismatch(expected: Type, found: Type) -> ErrorKind {
        ErrorKind::TypeMismatch { expected, found }
    }

    #[test]
    fn literals_default_to_int() {
        assert_eq!(last("print 1;"), ("1:int32".to_owned(), INT32));
        assert_eq!(last("print 1 + 2;").0, "(+ 1:int32 2:int32)");
        assert_eq!(
            last("print 1 < 2;"),
            ("(< 1:int32 2:int32)".to_owned(), Type::Bool)
        );
    }

    #[test]
    fn literals_take_the_type_of_the_other_operand() {
        let x = "let x: int64 = 0;";
        for (source, expected) in [
            ("x + 1", "(+ v0 1:int64)"),
            ("1 + x", "(+ 1:int64 v0)"),
            ("1 < x", "(< 1:int64 v0)"),
            ("-(1) * 2 == x", "(== (* (- 1:int64) 2:int64) v0)"),
            ("1 + (2 + x)", "(+ 1:int64 (+ 2:int64 v0))"),
        ] {
            assert_eq!(last(&format!("{x} print {source};")).0, expected);
        }
    }

    #[test]
    fn literals_take_the_expected_type() {
        let source = "define f(a: uint8) -> int64 { let b: int8 = -128; b = 1 + 2; \
                      let c: bool = 1 == 2; f(255); return 3; } define main() {}";
        let program = program(source);
        let exprs: Vec<_> = program.functions[0]
            .body
            .iter()
            .map(|stmt| match stmt {
                Stmt::Let { value, .. } | Stmt::Assign { value, .. } => sexp(value),
                Stmt::Call(call) => sexp(&call.args[0]),
                Stmt::Return(Some(e)) => sexp(e),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            exprs,
            [
                "-128:int8",
                "(+ 1:int8 2:int8)",
                "(== 1:int32 2:int32)",
                "255:uint8",
                "3:int64",
            ]
        );
    }

    #[test]
    fn literal_ranges() {
        for (ty, min, max) in [
            (IntType::Int8, "-128", "127"),
            (
                IntType::Int64,
                "-9223372036854775808",
                "9223372036854775807",
            ),
            (IntType::Uint8, "0", "255"),
            (IntType::Uint64, "0", "18446744073709551615"),
        ] {
            last(&format!(
                "let a: {ty} = {min}; let b: {ty} = {max}; print a;"
            ));
        }
        for (ty, value) in [
            (IntType::Int8, 128),
            (IntType::Int8, -129),
            (IntType::Uint8, 256),
            (IntType::Uint8, -1),
        ] {
            assert_eq!(
                errors(&format!("let a: {ty} = {value};")),
                error(
                    ErrorKind::LiteralOutOfRange { value, ty },
                    &value.to_string()
                )
            );
        }
        // `-(128)` is an operation on `128`, unlike the literal `-128`.
        last("let a: int8 = - 128; print a;");
        assert_eq!(
            errors("let a: int8 = -(128);"),
            error(
                ErrorKind::LiteralOutOfRange {
                    value: 128,
                    ty: IntType::Int8,
                },
                "128"
            )
        );
        assert_eq!(
            errors("print 2147483648;"),
            error(
                ErrorKind::LiteralOutOfRange {
                    value: 2_147_483_648,
                    ty: IntType::Int32,
                },
                "2147483648"
            )
        );
    }

    #[test]
    fn casts() {
        for (source, expected) in [
            ("5000000000 as int64", "5000000000:int64"),
            ("300 as uint8", "44:uint8"),
            ("-1 as uint32", "4294967295:uint32"),
            ("200 as int8", "-56:int8"),
            ("(1 + 2) as int64", "(as (+ 1:int32 2:int32) int64)"),
            ("true as int", "(as true int32)"),
            ("true as bool", "(as true bool)"),
            ("one() as int", "(as (f1) int32)"),
        ] {
            assert_eq!(last(&format!("print {source};")).0, expected);
        }
        let invalid = ErrorKind::InvalidCast {
            from: INT32,
            to: Type::Bool,
        };
        assert_eq!(
            errors("print 1 as bool;"),
            error(invalid.clone(), "1 as bool")
        );
        assert_eq!(
            errors("print one() as bool;"),
            error(invalid, "one() as bool")
        );
        assert_eq!(
            errors("print 1 as X;"),
            error(ErrorKind::UndefinedType("X".to_owned()), "X")
        );
    }

    #[test]
    fn operands() {
        let vars = "let a: int64 = 1; let u: uint8 = 1; let b: bool = true;";
        assert_eq!(last(&format!("{vars} print !b && b == b;")).1, Type::Bool);
        let uint8 = Type::Int(IntType::Uint8);
        let binary = |op, ty| ErrorKind::InvalidBinaryOperand { op, ty };
        for (source, kind, at) in [
            (
                "a + u",
                ErrorKind::MismatchedOperands {
                    op: BinaryOp::Add,
                    lhs: INT64,
                    rhs: uint8,
                },
                "a + u",
            ),
            (
                "b == 1",
                ErrorKind::MismatchedOperands {
                    op: BinaryOp::Eq,
                    lhs: Type::Bool,
                    rhs: INT32,
                },
                "b == 1",
            ),
            ("b + 1", binary(BinaryOp::Add, Type::Bool), "b"),
            ("1 < b", binary(BinaryOp::Lt, Type::Bool), "b"),
            ("a && b", binary(BinaryOp::And, INT64), "a"),
            ("b || 1", binary(BinaryOp::Or, INT32), "1"),
            (
                "-u",
                ErrorKind::InvalidUnaryOperand {
                    op: UnaryOp::Neg,
                    ty: uint8,
                },
                "-u",
            ),
            (
                "!a",
                ErrorKind::InvalidUnaryOperand {
                    op: UnaryOp::Not,
                    ty: INT64,
                },
                "!a",
            ),
        ] {
            assert_eq!(errors(&format!("{vars} print {source};")), error(kind, at));
        }
    }

    #[test]
    fn let_without_annotation_is_int() {
        assert_eq!(
            errors("let b = true;"),
            error(mismatch(INT32, Type::Bool), "true")
        );
        assert_eq!(
            errors("let y: int64 = 1; let x = y;"),
            error(mismatch(INT32, INT64), "y")
        );
    }

    #[test]
    fn conditions_must_be_bool() {
        assert_eq!(
            errors("if 1 {} elif true {} elif 2 {} while 3 {}"),
            ["1", "2", "3"].map(|at| (mismatch(Type::Bool, INT32), at.to_owned()))
        );
    }

    #[test]
    fn scopes() {
        // The initializer refers to the outer variable.
        assert_eq!(
            last("let x = 1; if true { let x = x + 1; x = 3; } print x;").0,
            "v0"
        );
        let source = "define main() { let x = 1; if true { let x = x + 1; x = 3; } }";
        let program = program(source);
        let Stmt::If { branches, .. } = &program.functions[0].body[1] else {
            panic!();
        };
        let [Stmt::Let { var, value }, Stmt::Assign { var: assigned, .. }] = &branches[0].block[..]
        else {
            panic!();
        };
        assert_eq!((var.0, assigned.0), (1, 1));
        assert_eq!(sexp(value), "(+ v0 1:int32)");

        let undefined = |name: &str| ErrorKind::UndefinedName(name.to_owned());
        assert_eq!(errors("print x; let x = 1;"), error(undefined("x"), "x"));
        assert_eq!(errors("let x = x;"), error(undefined("x"), "x"));
        assert_eq!(errors("x = 1;"), error(undefined("x"), "x"));
        assert_eq!(
            errors("if true { let x = 1; } else { print x; } print x;"),
            [
                (undefined("x"), "x".to_owned()),
                (undefined("x"), "x".to_owned())
            ]
        );
        assert_eq!(
            errors("let x = 1; let x = 2;"),
            error(ErrorKind::DuplicateVariable("x".to_owned()), "x")
        );
    }

    #[test]
    fn params_belong_to_the_body() {
        let program =
            program("define f(a: int) { a = 1; if true { let a = 2; } } define main() {}");
        let f = &program.functions[0];
        assert_eq!(f.params, [VarId(0)]);
        assert_eq!(f.vars.len(), 2);
        assert_eq!(
            errors_in("define f(a: int) { let a = 1; } define main() {}"),
            error(ErrorKind::DuplicateVariable("a".to_owned()), "a")
        );
        // A duplicate parameter is reported only once.
        assert_eq!(
            errors_in("define f(a: int, a: int) { print a; } define main() {}"),
            error(ErrorKind::DuplicateParam("a".to_owned()), "a")
        );
    }

    #[test]
    fn functions_and_variables_share_a_namespace() {
        let name = || "one".to_owned();
        assert_eq!(last("let one = 2; print one;").0, "v0");
        assert_eq!(
            errors("let one = 2; print one();"),
            error(ErrorKind::NotAFunction(name()), "one")
        );
        assert_eq!(
            errors("let g = one;"),
            error(ErrorKind::FunctionAsValue(name()), "one")
        );
        assert_eq!(
            errors("one = 1;"),
            error(ErrorKind::AssignmentToFunction(name()), "one")
        );
    }

    #[test]
    fn calls() {
        assert_eq!(
            last("print wide(1, true);"),
            ("(f2 1:int64 true)".to_owned(), INT64)
        );
        // Calls before the definition, recursion and calls of `main`.
        program(
            "define main() { f(1); } define f(n: int) { f(n); main(); one(); } define one() -> int { return 1; }",
        );

        assert_eq!(
            errors("f();"),
            error(ErrorKind::UndefinedName("f".to_owned()), "f")
        );
        assert_eq!(
            errors("print wide(1);"),
            error(
                ErrorKind::ArgumentCount {
                    function: "wide".to_owned(),
                    expected: 2,
                    found: 1,
                },
                "wide(1)"
            )
        );
        assert_eq!(
            errors("wide(true, 1);"),
            [
                (mismatch(INT64, Type::Bool), "true".to_owned()),
                (mismatch(Type::Bool, INT32), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn calls_without_a_value_are_statements() {
        last("nothing(); print 1;");
        for source in ["print nothing();", "let x = nothing();", "nothing() + 1;"] {
            assert_eq!(
                errors(source),
                error(ErrorKind::NoReturnValue("nothing".to_owned()), "nothing()")
            );
        }
    }

    #[test]
    fn break_and_continue() {
        last("while true { if true { break; } continue; } print 1;");
        assert_eq!(
            errors("while true {} break; if true { continue; }"),
            [
                (ErrorKind::BreakOutsideLoop, "break;".to_owned()),
                (ErrorKind::ContinueOutsideLoop, "continue;".to_owned()),
            ]
        );
    }

    #[test]
    fn returns() {
        last("return; print 1;");
        assert_eq!(
            errors("return 1;"),
            error(ErrorKind::UnexpectedReturnValue, "1")
        );
        assert_eq!(
            errors_in("define f() -> int { return; } define main() {}"),
            error(ErrorKind::MissingReturnValue, "return;")
        );
        assert_eq!(
            errors_in("define f() -> int { return true; } define main() {}"),
            error(mismatch(INT32, Type::Bool), "true")
        );
        // Paths that do not reach a `return` are not checked in v0.1.0.
        program("define f() -> int {} define main() {}");
    }

    #[test]
    fn errors_do_not_cause_further_errors() {
        let undefined = |name: &str| ErrorKind::UndefinedType(name.to_owned());
        assert_eq!(
            errors("let x: X = 5000000000; x = 5000000000; print x + 1; let y: bool = x;"),
            error(undefined("X"), "X")
        );
        assert_eq!(
            errors_in("define f(a: X) -> Y { return a; } define main() { let b: bool = f(true); }"),
            [
                (undefined("X"), "X".to_owned()),
                (undefined("Y"), "Y".to_owned())
            ]
        );
        assert_eq!(
            errors("print z + 5000000000;"),
            error(ErrorKind::UndefinedName("z".to_owned()), "z")
        );
    }

    #[test]
    fn literals_cast_to_bool_are_not_range_checked() {
        assert_eq!(
            errors("print 5000000000 as bool;"),
            error(
                ErrorKind::InvalidCast {
                    from: INT32,
                    to: Type::Bool,
                },
                "5000000000 as bool"
            )
        );
    }

    #[test]
    fn literals_in_both_operands_are_range_checked() {
        let out_of_range = |value, ty| {
            (
                ErrorKind::LiteralOutOfRange { value, ty },
                value.to_string(),
            )
        };
        for op in ["+", "<", "=="] {
            assert_eq!(
                errors(&format!("print 3000000000 {op} 4000000000;")),
                [
                    out_of_range(3_000_000_000, IntType::Int32),
                    out_of_range(4_000_000_000, IntType::Int32),
                ]
            );
        }
        assert_eq!(
            errors("let x: int8 = 200 + 1 + 300;"),
            [
                out_of_range(200, IntType::Int8),
                out_of_range(300, IntType::Int8),
            ]
        );
    }

    #[test]
    fn unexpected_return_values_are_checked() {
        assert_eq!(
            errors("return zzz;"),
            [
                (ErrorKind::UnexpectedReturnValue, "zzz".to_owned()),
                (ErrorKind::UndefinedName("zzz".to_owned()), "zzz".to_owned()),
            ]
        );
        // The value itself has no further error in these cases.
        for value in ["5000000000", "nothing()"] {
            assert_eq!(
                errors(&format!("return {value};")),
                error(ErrorKind::UnexpectedReturnValue, value)
            );
        }
    }

    #[test]
    fn duplicates_with_different_types_cause_no_further_errors() {
        for body in ["print a + 1;", "print a && true;", "let b: int8 = a;"] {
            for params in ["a: int, a: bool", "a: int, a: bool, a: bool"] {
                let source = format!("define f({params}) {{ {body} }} define main() {{}}");
                let duplicate = (ErrorKind::DuplicateParam("a".to_owned()), "a".to_owned());
                let count = params.matches(',').count();
                assert_eq!(errors_in(&source), vec![duplicate; count]);
            }
        }
        assert_eq!(
            errors("let a = 1; let a: bool = true; print a + 1; print !a;"),
            error(ErrorKind::DuplicateVariable("a".to_owned()), "a")
        );
        // If the types are the same, the type is still known.
        assert_eq!(
            errors_in("define f(a: int, a: int) { print !a; } define main() {}"),
            [
                (ErrorKind::DuplicateParam("a".to_owned()), "a".to_owned()),
                (
                    ErrorKind::InvalidUnaryOperand {
                        op: UnaryOp::Not,
                        ty: INT32,
                    },
                    "!a".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn errors_are_sorted_by_position() {
        let ats: Vec<_> = errors_in("define f() { print x; } type A = B; define f() { y = z; }")
            .into_iter()
            .map(|(_, at)| at)
            .collect();
        assert_eq!(ats, ["", "x", "B", "f", "y", "z"]);
    }

    #[test]
    fn spec_example() {
        program(
            "define fib(n: int) -> int {
                if n < 2 {
                    return n;
                }
                return fib(n - 1) + fib(n - 2);
            }

            define main() {
                let i = 0;
                while i < 10 {
                    if i == 5 {
                        i = i + 1;
                        continue;
                    }
                    print fib(i);
                    i = i + 1;
                }
            }",
        );
    }
}
