//! The parser.
//!
//! [`parse`] builds a [`Program`] from source code.
//!
//! Parsing does not stop at the first error. On a syntax error, the parser
//! skips tokens up to the end of the statement (`;`), the end of the block
//! (`}`) or the next item, and continues.
//!
//! Lexical errors are collected from the token stream before the parser sees
//! the tokens, so every one of them is reported exactly once, wherever it is.

use std::fmt;

use lalrpop_util::{ParseError, lalrpop_mod};

use crate::{
    ast::{BinaryOp, Expr, ExprKind, Program, Span, UnaryOp},
    lexer::{LexError, Lexer, Token},
};

lalrpop_mod!(
    #[allow(clippy::all, clippy::pedantic, unused_qualifications)]
    grammar
);

/// An error found while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub span: Span,
}

/// The kind of an [`Error`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// A lexical error.
    Lex(LexError),
    /// A token that is not allowed at its position.
    UnexpectedToken {
        /// The tokens that would have been allowed.
        expected: Vec<String>,
    },
    /// The source code ended unexpectedly.
    UnexpectedEof {
        /// The tokens that would have been allowed.
        expected: Vec<String>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (message, expected) = match &self.kind {
            ErrorKind::Lex(e) => return e.fmt(f),
            ErrorKind::UnexpectedToken { expected } => ("unexpected token", expected),
            ErrorKind::UnexpectedEof { expected } => ("unexpected end of file", expected),
        };
        f.write_str(message)?;
        if !expected.is_empty() {
            write!(f, ", expected {}", expected.join(", "))?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

impl From<ParseError<usize, Token<'_>, LexError>> for Error {
    fn from(error: ParseError<usize, Token<'_>, LexError>) -> Self {
        match error {
            // The lexer never fails, but yields `Token::Error` instead.
            ParseError::InvalidToken { location } => Self {
                kind: ErrorKind::Lex(LexError::UnexpectedCharacter),
                span: Span::new(location, location),
            },
            ParseError::User { error } => Self {
                kind: ErrorKind::Lex(error),
                span: Span::default(),
            },
            ParseError::UnrecognizedEof { location, expected } => Self {
                kind: ErrorKind::UnexpectedEof {
                    expected: expected_tokens(expected),
                },
                span: Span::new(location, location),
            },
            ParseError::UnrecognizedToken {
                token: (start, token, end),
                expected,
            } => Self {
                kind: match token {
                    Token::Error(e) => ErrorKind::Lex(e),
                    _ => ErrorKind::UnexpectedToken {
                        expected: expected_tokens(expected),
                    },
                },
                span: Span::new(start, end),
            },
            ParseError::ExtraToken {
                token: (start, token, end),
            } => Self {
                kind: match token {
                    Token::Error(e) => ErrorKind::Lex(e),
                    _ => ErrorKind::UnexpectedToken {
                        expected: Vec::new(),
                    },
                },
                span: Span::new(start, end),
            },
        }
    }
}

/// Removes the quotes LALRPOP puts around terminal names, such as `"ident"`.
///
/// A lexical error is never what the user should write, so it is left out.
fn expected_tokens(expected: Vec<String>) -> Vec<String> {
    expected
        .into_iter()
        .map(
            |s| match s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                Some(s) => s.to_owned(),
                None => s,
            },
        )
        .filter(|s| s != "lex error")
        .collect()
}

/// Parses source code into a [`Program`].
///
/// Returns all lexical and syntax errors if there are any.
///
/// The errors are sorted by position.
pub fn parse(source: &str) -> Result<Program<'_>, Vec<Error>> {
    let mut lex_errors = Vec::new();
    let tokens = Lexer::new(source).inspect(|&(start, token, end)| {
        if let Token::Error(e) = token {
            lex_errors.push(Error {
                kind: ErrorKind::Lex(e),
                span: Span::new(start, end),
            });
        }
    });

    let mut errors = Vec::new();
    let result = grammar::ProgramParser::new().parse(&mut errors, tokens.map(Ok::<_, LexError>));
    if let Err(e) = result.as_ref() {
        errors.push(Error::from(e.clone()));
    }

    // A syntax error at a lexical error token is already in `lex_errors`.
    errors.retain(|e| !matches!(e.kind, ErrorKind::Lex(_)));
    errors.append(&mut lex_errors);
    errors.sort_by_key(|e| e.span.start);

    match result {
        Ok(program) if errors.is_empty() => Ok(program),
        _ => Err(errors),
    }
}

pub(crate) fn binary<'a>(
    op: BinaryOp,
    lhs: Expr<'a>,
    rhs: Expr<'a>,
    l: usize,
    r: usize,
) -> Expr<'a> {
    Expr {
        kind: ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span: Span::new(l, r),
    }
}

pub(crate) fn unary(op: UnaryOp, operand: Expr<'_>, l: usize, r: usize) -> Expr<'_> {
    Expr {
        kind: ExprKind::Unary {
            op,
            operand: Box::new(operand),
        },
        span: Span::new(l, r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Block, Function, Item, Stmt, StmtKind, TypeDef, TypeName};

    /// Formats an expression as an S-expression, such as `(+ 1 (* 2 3))`.
    fn sexp(expr: &Expr<'_>) -> String {
        match &expr.kind {
            ExprKind::Integer(n) => n.to_string(),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Var(name) => name.name.to_owned(),
            ExprKind::Call { callee, args } => {
                let args: Vec<_> = args.iter().map(sexp).collect();
                format!("(call {} [{}])", callee.name, args.join(" "))
            }
            ExprKind::Unary { op, operand } => format!("({op} {})", sexp(operand)),
            ExprKind::Binary { op, lhs, rhs } => format!("({op} {} {})", sexp(lhs), sexp(rhs)),
            ExprKind::Cast { expr, ty } => format!("(as {} {})", sexp(expr), ty.name),
            ExprKind::Error => "<error>".to_owned(),
        }
    }

    fn body(source: &str) -> Block<'_> {
        let program = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        match program.items.into_iter().next() {
            Some(Item::Function(f)) => f.body,
            _ => panic!("{source}: not a function"),
        }
    }

    /// Parses `source` as the expression of a `print` statement.
    fn expr(source: &str) -> String {
        let source = format!("define main() {{ print {source}; }}");
        let stmts = body(&source).stmts;
        match &stmts[..] {
            [
                Stmt {
                    kind: StmtKind::Print(e),
                    ..
                },
            ] => sexp(e),
            _ => panic!("{source}: not a print statement"),
        }
    }

    fn errors(source: &str) -> Vec<(ErrorKind, std::ops::Range<usize>)> {
        parse(source)
            .expect_err(source)
            .into_iter()
            .map(|e| (e.kind, e.span.into()))
            .collect()
    }

    fn unexpected(expected: &[&str]) -> ErrorKind {
        ErrorKind::UnexpectedToken {
            expected: expected.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn empty_program() {
        assert_eq!(parse("").unwrap().items, []);
    }

    #[test]
    fn items() {
        let source = "type i = int64; define f(a: int, b: i) -> int { return a; } define main() {}";
        let program = parse(source).unwrap();
        let [Item::TypeDef(t), Item::Function(f), Item::Function(main)] = &program.items[..] else {
            panic!("{:?}", program.items);
        };

        assert_eq!(
            *t,
            TypeDef {
                name: crate::ast::Ident {
                    name: "i",
                    span: Span::new(5, 6),
                },
                ty: TypeName {
                    name: "int64",
                    span: Span::new(9, 14),
                },
                span: Span::new(0, 15),
            }
        );

        let Function {
            name,
            params,
            return_type,
            span,
            ..
        } = f;
        assert_eq!(name.name, "f");
        let params: Vec<_> = params
            .iter()
            .map(|p| (p.name.name, p.ty.name, p.span))
            .collect();
        assert_eq!(
            params,
            [
                ("a", "int", Span::new(25, 31)),
                ("b", "i", Span::new(33, 37))
            ]
        );
        assert_eq!(return_type.map(|t| t.name), Some("int"));
        assert_eq!(*span, Span::new(16, 59));

        assert_eq!(main.name.name, "main");
        assert_eq!(main.params, []);
        assert_eq!(main.return_type, None);
        assert_eq!(main.body.span, Span::new(74, 76));
    }

    #[test]
    fn statements() {
        let source = "define main() { print 1; let x = 2; let y: int8 = 3; x = 4; f(); \
                      continue; break; return; return 5; }";
        let kinds: Vec<_> = body(source)
            .stmts
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Print(e) => format!("print {}", sexp(e)),
                StmtKind::Let { name, ty, value } => {
                    format!("let {} {:?} {}", name.name, ty.map(|t| t.name), sexp(value))
                }
                StmtKind::Assign { name, value } => format!("{} = {}", name.name, sexp(value)),
                StmtKind::Expr(e) => sexp(e),
                StmtKind::Continue => "continue".to_owned(),
                StmtKind::Break => "break".to_owned(),
                StmtKind::Return(e) => format!("return {:?}", e.as_ref().map(sexp)),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "print 1",
                "let x None 2",
                "let y Some(\"int8\") 3",
                "x = 4",
                "(call f [])",
                "continue",
                "break",
                "return None",
                "return Some(\"5\")",
            ]
        );
    }

    #[test]
    fn statement_spans() {
        let source = "define main() { let x = 1;  print x; }";
        let spans: Vec<_> = body(source).stmts.iter().map(|s| s.span).collect();
        assert_eq!(spans, [Span::new(16, 26), Span::new(28, 36)]);
    }

    #[test]
    fn if_and_while() {
        let source = "define main() { if a { } elif b { break; } elif c { } else { } \
                      if d { } while e { continue; } }";
        let stmts = body(source).stmts;
        let [
            Stmt {
                kind:
                    StmtKind::If {
                        branches,
                        else_block: Some(_),
                    },
                ..
            },
            Stmt {
                kind:
                    StmtKind::If {
                        branches: branches2,
                        else_block: None,
                    },
                ..
            },
            Stmt {
                kind:
                    StmtKind::While {
                        cond,
                        body: while_body,
                    },
                ..
            },
        ] = &stmts[..]
        else {
            panic!("{stmts:?}");
        };
        let conds: Vec<_> = branches.iter().map(|b| sexp(&b.cond)).collect();
        assert_eq!(conds, ["a", "b", "c"]);
        assert_eq!(branches[1].block.stmts[0].kind, StmtKind::Break);
        assert_eq!(branches2.len(), 1);
        assert_eq!(sexp(cond), "e");
        assert_eq!(while_body.stmts[0].kind, StmtKind::Continue);
    }

    #[test]
    fn primary_expressions() {
        assert_eq!(expr("0x_ff"), "255");
        assert_eq!(expr("true"), "true");
        assert_eq!(expr("false"), "false");
        assert_eq!(expr("x"), "x");
        assert_eq!(expr("f(1, g(x), 3)"), "(call f [1 (call g [x]) 3])");
        assert_eq!(expr("((x))"), "x");
    }

    #[test]
    fn precedence() {
        assert_eq!(expr("1 + 2 * 3"), "(+ 1 (* 2 3))");
        assert_eq!(expr("(1 + 2) * 3"), "(* (+ 1 2) 3)");
        assert_eq!(expr("a || b && c"), "(|| a (&& b c))");
        assert_eq!(expr("a == b < c"), "(== a (< b c))");
        assert_eq!(expr("a < b + c"), "(< a (+ b c))");
        assert_eq!(expr("a && b == c"), "(&& a (== b c))");
        assert_eq!(expr("a * b as int8"), "(* a (as b int8))");
        assert_eq!(expr("-a as int8"), "(as (- a) int8)");
        assert_eq!(expr("!a == b"), "(== (! a) b)");
    }

    #[test]
    fn associativity() {
        assert_eq!(expr("1 - 2 - 3"), "(- (- 1 2) 3)");
        assert_eq!(expr("1 / 2 % 3"), "(% (/ 1 2) 3)");
        assert_eq!(expr("a || b || c"), "(|| (|| a b) c)");
        assert_eq!(expr("a && b && c"), "(&& (&& a b) c)");
        assert_eq!(expr("x as int8 as int64"), "(as (as x int8) int64)");
        assert_eq!(expr("!!a"), "(! (! a))");
    }

    #[test]
    fn all_binary_operators() {
        for op in [
            "+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&", "||",
        ] {
            assert_eq!(expr(&format!("a {op} b")), format!("({op} a b)"));
        }
    }

    #[test]
    fn negative_literals() {
        assert_eq!(expr("-128"), "-128");
        assert_eq!(expr("-9223372036854775808"), "-9223372036854775808");
        assert_eq!(expr("-18446744073709551615"), "-18446744073709551615");
        assert_eq!(expr("-(128)"), "(- 128)");
        assert_eq!(expr("--1"), "(- -1)");
        assert_eq!(expr("-x"), "(- x)");
        assert_eq!(expr("1 - 2"), "(- 1 2)");
        assert_eq!(expr("1 - -2"), "(- 1 -2)");
        assert_eq!(expr("-1 * 2"), "(* -1 2)");
        assert_eq!(expr("-128 as int8"), "(as -128 int8)");
    }

    #[test]
    fn expression_spans() {
        let source = "define main() { print -1 + f(x); }";
        let stmts = body(source).stmts;
        let StmtKind::Print(e) = &stmts[0].kind else {
            panic!();
        };
        assert_eq!(e.span, Span::new(22, 31));
        let ExprKind::Binary { lhs, rhs, .. } = &e.kind else {
            panic!();
        };
        assert_eq!(lhs.span, Span::new(22, 24));
        assert_eq!(rhs.span, Span::new(27, 31));
    }

    #[test]
    fn chained_comparisons_are_errors() {
        let comparison = ["+", "-", "==", "!=", "&&", "||", ";"];
        assert_eq!(
            errors("define main() { print a < b < c; }"),
            [(unexpected(&comparison), 28..29)]
        );
        assert_eq!(
            errors("define main() { print a == b == c; }"),
            [(unexpected(&["&&", "||", ";"]), 29..31)]
        );
    }

    #[test]
    fn trailing_commas_are_errors() {
        assert_eq!(
            errors("define f(a: int,) {}"),
            [(unexpected(&["ident"]), 16..17)]
        );
        assert!(parse("define main() { f(1,); }").is_err());
    }

    #[test]
    fn reports_multiple_errors() {
        let errors = errors("define main() { let x = 1 +; print 2; foo bar; return; }");
        let spans: Vec<_> = errors.into_iter().map(|(_, span)| span).collect();
        assert_eq!(spans, [27..28, 42..45]);
    }

    #[test]
    fn recovers_at_end_of_block() {
        let errors = errors("define main() { if x { y = 1 } print 3 }");
        let spans: Vec<_> = errors.into_iter().map(|(_, span)| span).collect();
        assert_eq!(spans, [29..30, 39..40]);
    }

    #[test]
    fn recovers_at_next_item() {
        let errors = errors("foo; define main() { print 1 }");
        let spans: Vec<_> = errors.into_iter().map(|(_, span)| span).collect();
        assert_eq!(spans, [0..3, 29..30]);
    }

    #[test]
    fn reports_lexical_errors() {
        assert_eq!(
            errors("define main() { let x = 0x; print 1 @ 2; }"),
            [
                (ErrorKind::Lex(LexError::InvalidIntegerLiteral), 24..26),
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 36..37),
            ]
        );
        assert_eq!(
            errors("@ define main() {} /* x"),
            [
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 0..1),
                (ErrorKind::Lex(LexError::UnclosedBlockComment), 19..23),
            ]
        );
    }

    #[test]
    fn reports_lexical_errors_in_skipped_tokens() {
        assert_eq!(
            errors("define main() { foo bar 0x @; print 1; }"),
            [
                (
                    unexpected(&[
                        "as", "+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&",
                        "||", "=", ";", "("
                    ]),
                    20..23
                ),
                (ErrorKind::Lex(LexError::InvalidIntegerLiteral), 24..26),
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 27..28),
            ]
        );
        assert_eq!(
            errors("foo @ define main() {} type 0b2 @ = int;"),
            [
                (unexpected(&["define", "type"]), 0..3),
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 4..5),
                (ErrorKind::Lex(LexError::InvalidIntegerLiteral), 28..31),
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 32..33),
            ]
        );
    }

    #[test]
    fn reports_lexical_errors_removed_from_stack() {
        // `0x` has been shifted when the error is found at `1`, and is popped
        // from the stack during recovery.
        assert_eq!(
            errors("define main() { print 0x 1; print 2 @; }"),
            [
                (ErrorKind::Lex(LexError::InvalidIntegerLiteral), 22..24),
                (
                    unexpected(&[
                        "as", "+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&",
                        "||", ";"
                    ]),
                    25..26
                ),
                (ErrorKind::Lex(LexError::UnexpectedCharacter), 36..37),
            ]
        );
    }

    #[test]
    fn unexpected_eof() {
        let errors = errors("define main() { print 1;");
        assert!(
            matches!(errors[..], [(ErrorKind::UnexpectedEof { .. }, ref span)] if *span == (24..24))
        );
    }

    #[test]
    fn error_messages() {
        let error = Error {
            kind: unexpected(&[";", "}"]),
            span: Span::new(0, 1),
        };
        assert_eq!(error.to_string(), "unexpected token, expected ;, }");
        let error = Error {
            kind: ErrorKind::Lex(LexError::IntegerTooLarge),
            span: Span::new(0, 1),
        };
        assert_eq!(error.to_string(), "integer literal is too large");
    }
}
