//! The lexer.
//!
//! [`Lexer`] converts source code into a sequence of `(start, Token, end)`.
//! Positions are byte offsets from the beginning of the source code.
//!
//! Lexing does not stop at a lexical error: it yields [`Token::Error`] and
//! continues.

use std::{fmt, ops::Range};

use logos::{Logos, SpannedIter};

/// The kind of a lexical error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LexError {
    /// A character that does not start any token.
    #[default]
    UnexpectedCharacter,
    /// A malformed integer literal, such as `007`, `0x` or `123abc`.
    InvalidIntegerLiteral,
    /// An integer literal greater than the maximum value of `uint64`.
    IntegerTooLarge,
    /// A block comment that is not closed.
    UnclosedBlockComment,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnexpectedCharacter => "unexpected character",
            Self::InvalidIntegerLiteral => "invalid integer literal",
            Self::IntegerTooLarge => "integer literal is too large",
            Self::UnclosedBlockComment => "unclosed block comment",
        };
        f.write_str(message)
    }
}

impl std::error::Error for LexError {}

/// A token.
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(error = LexError)]
#[logos(skip r"[\t\n\x0B\x0C\r \u{85}\u{200E}\u{200F}\u{2028}\u{2029}]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
#[logos(skip("/\\*", callback = block_comment))]
pub enum Token<'a> {
    // Keywords
    #[token("define")]
    Define,
    #[token("let")]
    Let,
    #[token("if")]
    If,
    #[token("elif")]
    Elif,
    #[token("else")]
    Else,
    #[token("while")]
    While,
    #[token("continue")]
    Continue,
    #[token("break")]
    Break,
    #[token("return")]
    Return,
    #[token("print")]
    Print,
    #[token("type")]
    Type,
    #[token("as")]
    As,
    #[token("true")]
    True,
    #[token("false")]
    False,

    /// An identifier.
    #[regex("[A-Za-z_][A-Za-z0-9_]*")]
    Ident(&'a str),

    /// An integer literal.
    ///
    /// A digit followed by any letters, digits and `_` is read as a single
    /// literal, which is a lexical error unless it is well-formed.
    #[regex("[0-9][A-Za-z0-9_]*", integer)]
    Integer(u64),

    // Symbols
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
    #[token("!")]
    Bang,
    #[token("==")]
    EqEq,
    #[token("!=")]
    NotEq,
    #[token("<")]
    Lt,
    #[token("<=")]
    Le,
    #[token(">")]
    Gt,
    #[token(">=")]
    Ge,
    #[token("&&")]
    AndAnd,
    #[token("||")]
    OrOr,
    #[token("=")]
    Eq,
    #[token(";")]
    Semicolon,
    #[token(",")]
    Comma,
    #[token(":")]
    Colon,
    #[token("->")]
    Arrow,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,

    /// A lexical error.
    Error(LexError),
}

/// Skips a block comment, which may be nested.
///
/// Called after the opening `/*` has been read.
fn block_comment<'a>(lex: &mut logos::Lexer<'a, Token<'a>>) -> Result<(), LexError> {
    let rest = lex.remainder().as_bytes();
    let mut depth = 1usize;
    let mut i = 0;
    while i < rest.len() {
        match &rest[i..] {
            [b'/', b'*', ..] => {
                depth += 1;
                i += 2;
            }
            [b'*', b'/', ..] => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    lex.bump(i);
                    return Ok(());
                }
            }
            _ => i += 1,
        }
    }
    lex.bump(rest.len());
    Err(LexError::UnclosedBlockComment)
}

/// Validates an integer literal and computes its value.
fn integer<'a>(lex: &mut logos::Lexer<'a, Token<'a>>) -> Result<u64, LexError> {
    parse_integer(lex.slice())
}

fn parse_integer(s: &str) -> Result<u64, LexError> {
    let (radix, digits) = match s.as_bytes() {
        [b'0', b'x', ..] => (16, &s[2..]),
        [b'0', b'o', ..] => (8, &s[2..]),
        [b'0', b'b', ..] => (2, &s[2..]),
        _ => (10, s),
    };

    let mut value = 0u64;
    let mut has_digit = false;
    let mut too_large = false;
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        let digit = c.to_digit(radix).ok_or(LexError::InvalidIntegerLiteral)?;
        // A decimal literal starting with `0` followed by more digits is an error.
        if radix == 10 && has_digit && s.starts_with('0') {
            return Err(LexError::InvalidIntegerLiteral);
        }
        has_digit = true;
        match value
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(digit)))
        {
            Some(v) => value = v,
            None => too_large = true,
        }
    }

    if !has_digit {
        Err(LexError::InvalidIntegerLiteral)
    } else if too_large {
        Err(LexError::IntegerTooLarge)
    } else {
        Ok(value)
    }
}

/// A lexer that yields `(start, Token, end)`.
///
/// Used as the external lexer for LALRPOP.
pub struct Lexer<'a> {
    inner: SpannedIter<'a, Token<'a>>,
}

impl<'a> Lexer<'a> {
    /// Creates a lexer for the given source code.
    pub fn new(source: &'a str) -> Self {
        Self {
            inner: Token::lexer(source).spanned(),
        }
    }
}

impl<'a> Iterator for Lexer<'a> {
    type Item = (usize, Token<'a>, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let (result, Range { start, end }) = self.inner.next()?;
        let token = result.unwrap_or_else(Token::Error);
        Some((start, token, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(source: &str) -> Vec<Token<'_>> {
        Lexer::new(source).map(|(_, token, _)| token).collect()
    }

    #[test]
    fn skips_whitespace() {
        let source = "a\t\n\u{B}\u{C}\r \u{85}\u{200E}\u{200F}\u{2028}\u{2029}b";
        assert_eq!(tokens(source), [Token::Ident("a"), Token::Ident("b")]);
    }

    #[test]
    fn rejects_other_whitespace() {
        assert_eq!(
            tokens("a\u{3000}b"),
            [
                Token::Ident("a"),
                Token::Error(LexError::UnexpectedCharacter),
                Token::Ident("b"),
            ]
        );
    }

    #[test]
    fn line_comment() {
        assert_eq!(
            tokens("a // comment\nb // comment\r\nc // comment"),
            [Token::Ident("a"), Token::Ident("b"), Token::Ident("c")]
        );
    }

    #[test]
    fn line_comment_does_not_end_at_cr_or_line_separator() {
        assert_eq!(tokens("a // x\r b"), [Token::Ident("a")]);
        assert_eq!(tokens("a // x\u{2028} b"), [Token::Ident("a")]);
    }

    #[test]
    fn doc_comments_are_plain_comments() {
        assert_eq!(tokens("/// doc\n/** doc */a"), [Token::Ident("a")]);
    }

    #[test]
    fn block_comment() {
        assert_eq!(
            tokens("a /* x */ b /* 1 /* 2 */ 1 */ c /**/ d"),
            [
                Token::Ident("a"),
                Token::Ident("b"),
                Token::Ident("c"),
                Token::Ident("d"),
            ]
        );
    }

    #[test]
    fn unclosed_block_comment() {
        let source = "a /* x /* y */";
        assert_eq!(
            Lexer::new(source).collect::<Vec<_>>(),
            [
                (0, Token::Ident("a"), 1),
                (
                    2,
                    Token::Error(LexError::UnclosedBlockComment),
                    source.len()
                ),
            ]
        );
    }

    #[test]
    fn keywords() {
        assert_eq!(
            tokens("define let if elif else while continue break return print type as true false"),
            [
                Token::Define,
                Token::Let,
                Token::If,
                Token::Elif,
                Token::Else,
                Token::While,
                Token::Continue,
                Token::Break,
                Token::Return,
                Token::Print,
                Token::Type,
                Token::As,
                Token::True,
                Token::False,
            ]
        );
    }

    #[test]
    fn identifiers() {
        assert_eq!(
            tokens("x _ _a1 int32 bool defined as_ Let"),
            [
                Token::Ident("x"),
                Token::Ident("_"),
                Token::Ident("_a1"),
                Token::Ident("int32"),
                Token::Ident("bool"),
                Token::Ident("defined"),
                Token::Ident("as_"),
                Token::Ident("Let"),
            ]
        );
    }

    #[test]
    fn non_ascii_identifier_is_error() {
        assert_eq!(
            Lexer::new("aあb").collect::<Vec<_>>(),
            [
                (0, Token::Ident("a"), 1),
                (1, Token::Error(LexError::UnexpectedCharacter), 4),
                (4, Token::Ident("b"), 5),
            ]
        );
    }

    #[test]
    fn integer_literals() {
        assert_eq!(
            tokens("0 0_ 7 1__000_ 0xff 0xFF 0x_f_f 0o17 0b1010 18446744073709551615"),
            [
                Token::Integer(0),
                Token::Integer(0),
                Token::Integer(7),
                Token::Integer(1000),
                Token::Integer(255),
                Token::Integer(255),
                Token::Integer(255),
                Token::Integer(15),
                Token::Integer(10),
                Token::Integer(u64::MAX),
            ]
        );
    }

    #[test]
    fn leading_underscore_is_identifier() {
        assert_eq!(tokens("_1"), [Token::Ident("_1")]);
    }

    #[test]
    fn invalid_integer_literals() {
        for source in [
            "007", "00", "0_1", "0_0", "123abc", "0x", "0x_", "0b102", "0o8", "0X10", "1e3",
        ] {
            assert_eq!(
                tokens(source),
                [Token::Error(LexError::InvalidIntegerLiteral)],
                "{source}"
            );
        }
    }

    #[test]
    fn integer_too_large() {
        for source in [
            "18446744073709551616",
            "0x1_0000_0000_0000_0000",
            "99999999999999999999999",
        ] {
            assert_eq!(
                tokens(source),
                [Token::Error(LexError::IntegerTooLarge)],
                "{source}"
            );
        }
    }

    #[test]
    fn symbols() {
        assert_eq!(
            tokens("+ - * / % ! == != < <= > >= && || = ; , : -> ( ) { }"),
            [
                Token::Plus,
                Token::Minus,
                Token::Star,
                Token::Slash,
                Token::Percent,
                Token::Bang,
                Token::EqEq,
                Token::NotEq,
                Token::Lt,
                Token::Le,
                Token::Gt,
                Token::Ge,
                Token::AndAnd,
                Token::OrOr,
                Token::Eq,
                Token::Semicolon,
                Token::Comma,
                Token::Colon,
                Token::Arrow,
                Token::LParen,
                Token::RParen,
                Token::LBrace,
                Token::RBrace,
            ]
        );
    }

    #[test]
    fn single_ampersand_and_pipe_are_errors() {
        assert_eq!(
            tokens("& |"),
            [
                Token::Error(LexError::UnexpectedCharacter),
                Token::Error(LexError::UnexpectedCharacter),
            ]
        );
    }

    #[test]
    fn continues_after_error() {
        assert_eq!(
            tokens("let x = 0x; let y = 1;"),
            [
                Token::Let,
                Token::Ident("x"),
                Token::Eq,
                Token::Error(LexError::InvalidIntegerLiteral),
                Token::Semicolon,
                Token::Let,
                Token::Ident("y"),
                Token::Eq,
                Token::Integer(1),
                Token::Semicolon,
            ]
        );
    }

    #[test]
    fn spans() {
        assert_eq!(
            Lexer::new("let x: int = 10;").collect::<Vec<_>>(),
            [
                (0, Token::Let, 3),
                (4, Token::Ident("x"), 5),
                (5, Token::Colon, 6),
                (7, Token::Ident("int"), 10),
                (11, Token::Eq, 12),
                (13, Token::Integer(10), 15),
                (15, Token::Semicolon, 16),
            ]
        );
    }

    #[test]
    fn spec_example() {
        let source = include_str!("../../../docs/spec/v0.1.0.md");
        let example = source
            .split("```text\n// フィボナッチ数を出力する\n")
            .nth(1)
            .and_then(|s| s.split("```").next())
            .expect("example in spec");
        assert!(
            tokens(example)
                .iter()
                .all(|t| !matches!(t, Token::Error(_))),
            "{:?}",
            tokens(example)
        );
    }
}
