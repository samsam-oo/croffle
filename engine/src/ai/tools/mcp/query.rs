//! The queries of `/mcp query`: a small part of
//! [JMESPath](https://jmespath.org/specification.html), read and run here so
//! that no expression can take the engine down with it (ADR 0315).
//!
//! - names, quoted ones (`"a-b"`), `.`, `@`, indexes, slices, `[*]`, `*`,
//!   `[]`, and `|`, with JMESPath's projections;
//! - filters `[?a == 'x' && !b]` with `==`, `!=`, `<`, `<=`, `>`, `>=`,
//!   `&&`, `||`, `!`, and parentheses;
//! - `[a, b]` and `{a: a, b: b}`;
//! - `'text'` and `` `json` `` literals;
//! - [`Function`]s, few on purpose. None joins texts, so a query cannot put
//!   together what was withheld in parts.
//!
//! Beyond JMESPath a bare number is a literal, as in `[?price < 200]`, and a
//! function given `null` answers `null` or `false` instead of failing the
//! whole query, since records often lack a field.
//!
//! An expression is at most [`MAX_QUERY`] bytes, [`MAX_NODES`] parts, and
//! [`MAX_DEPTH`] deep, which bounds every recursion here. Running it takes at
//! most [`MAX_STEPS`], counting each value visited or copied and the text
//! compared or searched, which bounds both its time and its memory.

use std::borrow::Cow;
use std::cmp::Ordering;

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::Value;

/// Longest expression.
pub(super) const MAX_QUERY: usize = 1024;
/// Most parts of an expression.
const MAX_NODES: usize = 200;
/// Most levels an expression may nest.
const MAX_DEPTH: usize = 32;
/// Most work of one query.
const MAX_STEPS: usize = 1_000_000;
/// Bytes of text compared or searched in one step.
const TEXT_STEP: usize = 64;

/// How strongly each operator binds what is left of it.
const PIPE: u8 = 1;
const OR: u8 = 2;
const AND: u8 = 3;
const COMPARE: u8 = 5;
const FLATTEN: u8 = 9;
/// What binds less than this ends a projection.
const PROJECTION: u8 = 10;
const STAR: u8 = 20;
const FILTER: u8 = 21;
const DOT: u8 = 40;
const NOT: u8 = 45;
const BRACKET: u8 = 55;

/// Why an expression was not answered, told to the bot that wrote it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Problem {
    /// The byte where it was met, unless it was met while running.
    at: Option<usize>,
    what: &'static str,
}

impl Problem {
    fn at(at: usize, what: &'static str) -> Self {
        Self { at: Some(at), what }
    }

    pub(super) fn running(what: &'static str) -> Self {
        Self { at: None, what }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.at {
            Some(at) => write!(f, "{} at byte {at}", self.what),
            None => f.write_str(self.what),
        }
    }
}

const TOO_MUCH: Problem = Problem {
    at: None,
    what: "too much work: filter or slice before the rest",
};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Quoted(String),
    Number(i64),
    Literal(Value),
    Compare(Comparison),
    At,
    Dot,
    Star,
    Comma,
    Colon,
    Pipe,
    Or,
    And,
    Not,
    /// `[?`
    Filter,
    /// `[]`
    Flatten,
    OpenBracket,
    CloseBracket,
    OpenBrace,
    CloseBrace,
    OpenParen,
    CloseParen,
    End,
}

impl Token {
    fn binds(&self) -> u8 {
        match self {
            Self::Pipe => PIPE,
            Self::Or => OR,
            Self::And => AND,
            Self::Compare(_) => COMPARE,
            Self::Flatten => FLATTEN,
            Self::Star => STAR,
            Self::Filter => FILTER,
            Self::Dot => DOT,
            Self::OpenBracket => BRACKET,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Comparison {
    Equal,
    Unequal,
    Less,
    AtMost,
    Greater,
    AtLeast,
}

/// The functions a query may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Function {
    /// Characters of a text, or entries of an array or object.
    Length,
    Keys,
    /// Whether a text holds another, or an array a value.
    Contains,
    StartsWith,
    EndsWith,
}

impl Function {
    fn named(name: &str) -> Option<(Self, usize)> {
        Some(match name {
            "length" => (Self::Length, 1),
            "keys" => (Self::Keys, 1),
            "contains" => (Self::Contains, 2),
            "starts_with" => (Self::StartsWith, 2),
            "ends_with" => (Self::EndsWith, 2),
            _ => return None,
        })
    }
}

/// What a projection goes over.
#[derive(Debug)]
enum Each {
    Items,
    /// The items, those that are arrays replaced by their own.
    Flat,
    /// The values of an object.
    Values,
    Slice(Option<i64>, Option<i64>, i64),
    Where(Box<Expr>),
}

#[derive(Debug)]
enum Expr {
    Current,
    Field(String),
    Index(i64),
    Literal(Value),
    /// The second on what the first answers.
    Then(Box<Expr>, Box<Expr>),
    Project(Box<Expr>, Each, Box<Expr>),
    List(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Or(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Compare(Comparison, Box<Expr>, Box<Expr>),
    Call(Function, Vec<Expr>),
}

/// A parsed expression.
#[derive(Debug)]
pub(super) struct Query(Expr);

impl Query {
    pub(super) fn parse(text: &str) -> Result<Self, Problem> {
        if text.len() > MAX_QUERY {
            return Err(Problem::running("the query is over 1024 bytes"));
        }
        let mut parser = Parser {
            tokens: tokens(text)?,
            next: 0,
            nodes: 0,
            depth: 0,
        };
        let expr = parser.expression(0)?;
        match parser.peek() {
            Token::End => Ok(Self(expr)),
            _ => Err(parser.unexpected()),
        }
    }

    /// What the expression selects of `value`.
    pub(super) fn run<'a>(&'a self, value: &'a Value) -> Result<Found<'a>, Problem> {
        let mut run = Run { left: MAX_STEPS };
        run.eval(&self.0, &Found::Held(value))
    }
}

/// Whether `name` may be written without quotes.
pub(super) fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn tokens(text: &str) -> Result<Vec<(usize, Token)>, Problem> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let start = at;
        let next = bytes.get(at + 1).copied();
        let (token, length) = match (byte, next) {
            (b' ' | b'\t' | b'\n' | b'\r', _) => {
                at += 1;
                continue;
            }
            (b'[', Some(b'?')) => (Token::Filter, 2),
            (b'[', Some(b']')) => (Token::Flatten, 2),
            (b'|', Some(b'|')) => (Token::Or, 2),
            (b'&', Some(b'&')) => (Token::And, 2),
            (b'=', Some(b'=')) => (Token::Compare(Comparison::Equal), 2),
            (b'!', Some(b'=')) => (Token::Compare(Comparison::Unequal), 2),
            (b'<', Some(b'=')) => (Token::Compare(Comparison::AtMost), 2),
            (b'>', Some(b'=')) => (Token::Compare(Comparison::AtLeast), 2),
            (b'<', _) => (Token::Compare(Comparison::Less), 1),
            (b'>', _) => (Token::Compare(Comparison::Greater), 1),
            (b'!', _) => (Token::Not, 1),
            (b'|', _) => (Token::Pipe, 1),
            (b'[', _) => (Token::OpenBracket, 1),
            (b']', _) => (Token::CloseBracket, 1),
            (b'{', _) => (Token::OpenBrace, 1),
            (b'}', _) => (Token::CloseBrace, 1),
            (b'(', _) => (Token::OpenParen, 1),
            (b')', _) => (Token::CloseParen, 1),
            (b'@', _) => (Token::At, 1),
            (b'.', _) => (Token::Dot, 1),
            (b'*', _) => (Token::Star, 1),
            (b',', _) => (Token::Comma, 1),
            (b':', _) => (Token::Colon, 1),
            (b'=', _) => return Err(Problem::at(at, "unexpected = (compare with ==)")),
            (b'&', _) => return Err(Problem::at(at, "unsupported &expression")),
            (b'"' | b'\'' | b'`', _) => {
                let inner = delimited(text, at)?;
                (quoted(byte, inner, at)?, inner.len() + 2)
            }
            (b'-' | b'0'..=b'9', _)
                if byte != b'-' || next.is_some_and(|next| next.is_ascii_digit()) =>
            {
                let digits = bytes[at + 1..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();
                let number = text[at..=at + digits]
                    .parse()
                    .map_err(|_| Problem::at(at, "not a whole number"))?;
                (Token::Number(number), digits + 1)
            }
            (b'a'..=b'z' | b'A'..=b'Z' | b'_', _) => {
                let length = bytes[at..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
                    .count();
                (Token::Name(text[at..at + length].to_owned()), length)
            }
            _ => {
                return Err(Problem::at(
                    at,
                    "unexpected character (write other names as \"a-b\")",
                ));
            }
        };
        tokens.push((start, token));
        at += length;
    }
    tokens.push((text.len(), Token::End));
    Ok(tokens)
}

/// The text between the delimiter at `start` and the next one that no
/// backslash escapes.
fn delimited(text: &str, start: usize) -> Result<&str, Problem> {
    let bytes = text.as_bytes();
    let mut at = start + 1;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            // A delimiter is ASCII, so it ends at a character boundary.
            byte if byte == bytes[start] => return Ok(&text[start + 1..at]),
            _ => at += 1,
        }
    }
    Err(Problem::at(start, "unclosed quote"))
}

/// The token of `inner`, which `delimiter` enclosed at `at`.
fn quoted(delimiter: u8, inner: &str, at: usize) -> Result<Token, Problem> {
    Ok(match delimiter {
        b'"' => Token::Quoted(
            serde_json::from_str(&format!("\"{inner}\""))
                .map_err(|_| Problem::at(at, "malformed quoted name"))?,
        ),
        b'\'' => Token::Literal(inner.replace("\\'", "'").into()),
        _ => Token::Literal(
            serde_json::from_str(&inner.replace("\\`", "`"))
                .map_err(|_| Problem::at(at, "malformed JSON in backquotes"))?,
        ),
    })
}

struct Parser {
    tokens: Vec<(usize, Token)>,
    next: usize,
    nodes: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.next)
            .map_or(&Token::End, |(_, token)| token)
    }

    fn position(&self) -> usize {
        self.tokens
            .get(self.next)
            .or(self.tokens.last())
            .map_or(0, |(at, _)| *at)
    }

    fn unexpected(&self) -> Problem {
        let what = match self.peek() {
            Token::End => "the query ends too early",
            _ => "unexpected symbol",
        };
        Problem::at(self.position(), what)
    }

    fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        self.next += 1;
        token
    }

    fn accept(&mut self, token: &Token) -> bool {
        let found = self.peek() == token;
        if found {
            self.next += 1;
        }
        found
    }

    fn expect(&mut self, token: &Token) -> Result<(), Problem> {
        if self.accept(token) {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    /// Counts one more part of the expression.
    fn count(&mut self) -> Result<(), Problem> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(Problem::running("the query has too many parts"));
        }
        Ok(())
    }

    /// The expression up to an operator that binds no more than `binding`.
    fn expression(&mut self, binding: u8) -> Result<Expr, Problem> {
        if self.depth == MAX_DEPTH {
            return Err(Problem::at(self.position(), "the query nests too deep"));
        }
        self.depth += 1;
        let mut left = self.start()?;
        while binding < self.peek().binds() {
            left = self.follow(left)?;
        }
        self.depth -= 1;
        Ok(left)
    }

    /// What an expression starts with.
    fn start(&mut self) -> Result<Expr, Problem> {
        self.count()?;
        if matches!(
            self.peek(),
            Token::Star | Token::Filter | Token::Flatten | Token::OpenBracket
        ) {
            return self.bracketed_or_star();
        }
        let refused = self.unexpected();
        Ok(match self.advance() {
            Token::At => Expr::Current,
            Token::Name(name) if *self.peek() == Token::OpenParen => self.call(&name)?,
            Token::Name(name) | Token::Quoted(name) => Expr::Field(name),
            Token::Literal(value) => Expr::Literal(value),
            Token::Number(number) => Expr::Literal(number.into()),
            Token::Not => Expr::Not(Box::new(self.expression(NOT)?)),
            Token::OpenBrace => self.object()?,
            Token::OpenParen => {
                let inner = self.expression(0)?;
                self.expect(&Token::CloseParen)?;
                inner
            }
            _ => return Err(refused),
        })
    }

    /// An expression that starts with `*` or a bracket, about the current
    /// value.
    fn bracketed_or_star(&mut self) -> Result<Expr, Problem> {
        if self.accept(&Token::Star) {
            return self.project(Expr::Current, Each::Values, STAR);
        }
        if *self.peek() == Token::OpenBracket {
            let second = self.tokens.get(self.next + 1).map(|(_, token)| token);
            let third = self.tokens.get(self.next + 2).map(|(_, token)| token);
            let selects = matches!(second, Some(Token::Number(_) | Token::Colon))
                || (second == Some(&Token::Star) && third == Some(&Token::CloseBracket));
            if !selects {
                self.next += 1;
                return self.list();
            }
        }
        self.follow(Expr::Current)
    }

    /// `left` with the operator that follows it and what that applies to.
    fn follow(&mut self, left: Expr) -> Result<Expr, Problem> {
        self.count()?;
        let refused = self.unexpected();
        let left = Box::new(left);
        Ok(match self.advance() {
            Token::Dot if self.accept(&Token::Star) => {
                return self.project(*left, Each::Values, DOT);
            }
            Token::Dot => Expr::Then(left, Box::new(self.member(DOT)?)),
            Token::Pipe => Expr::Then(left, Box::new(self.expression(PIPE)?)),
            Token::Or => Expr::Or(left, Box::new(self.expression(OR)?)),
            Token::And => Expr::And(left, Box::new(self.expression(AND)?)),
            Token::Compare(comparison) => {
                Expr::Compare(comparison, left, Box::new(self.expression(COMPARE)?))
            }
            Token::Flatten => return self.project(*left, Each::Flat, FLATTEN),
            Token::Filter => {
                let condition = Box::new(self.expression(0)?);
                self.expect(&Token::CloseBracket)?;
                return self.project(*left, Each::Where(condition), FILTER);
            }
            Token::OpenBracket if self.accept(&Token::Star) => {
                self.expect(&Token::CloseBracket)?;
                return self.project(*left, Each::Items, STAR);
            }
            Token::OpenBracket => return self.index(*left),
            _ => return Err(refused),
        })
    }

    /// The projection of `over`, with what follows it applied to each value.
    fn project(&mut self, over: Expr, each: Each, binding: u8) -> Result<Expr, Problem> {
        let then = match self.peek() {
            token if token.binds() < PROJECTION => Expr::Current,
            Token::Dot => {
                self.next += 1;
                self.member(binding)?
            }
            _ => self.expression(binding)?,
        };
        Ok(Expr::Project(Box::new(over), each, Box::new(then)))
    }

    /// What may follow a dot.
    fn member(&mut self, binding: u8) -> Result<Expr, Problem> {
        match self.peek() {
            Token::Name(_) | Token::Quoted(_) | Token::Star => self.expression(binding),
            Token::OpenBracket => {
                self.count()?;
                self.next += 1;
                self.list()
            }
            Token::OpenBrace => {
                self.count()?;
                self.next += 1;
                self.object()
            }
            _ => Err(self.unexpected()),
        }
    }

    /// An index or slice of `left`, after its opening bracket.
    fn index(&mut self, left: Expr) -> Result<Expr, Problem> {
        let mut parts = [None; 3];
        let mut colons = 0;
        loop {
            match self.peek() {
                &Token::Number(number) if parts[colons].is_none() => {
                    parts[colons] = Some(number);
                }
                Token::Colon if colons < 2 => colons += 1,
                Token::CloseBracket => break,
                _ => return Err(self.unexpected()),
            }
            self.next += 1;
        }
        let position = self.position();
        self.next += 1;
        let [start, stop, step] = parts;
        if colons > 0 {
            let step = step.unwrap_or(1);
            if step == 0 {
                return Err(Problem::at(position, "a slice needs a step other than 0"));
            }
            return self.project(left, Each::Slice(start, stop, step), STAR);
        }
        let index = start.ok_or(Problem::at(position, "an index is missing"))?;
        Ok(Expr::Then(Box::new(left), Box::new(Expr::Index(index))))
    }

    /// `[a, b]` after its opening bracket.
    fn list(&mut self) -> Result<Expr, Problem> {
        let mut items = Vec::new();
        loop {
            items.push(self.expression(0)?);
            if self.accept(&Token::CloseBracket) {
                return Ok(Expr::List(items));
            }
            self.expect(&Token::Comma)?;
        }
    }

    /// `{a: b}` after its opening brace.
    fn object(&mut self) -> Result<Expr, Problem> {
        let mut fields = Vec::new();
        loop {
            let refused = self.unexpected();
            let (Token::Name(name) | Token::Quoted(name)) = self.advance() else {
                return Err(refused);
            };
            self.expect(&Token::Colon)?;
            fields.push((name, self.expression(0)?));
            if self.accept(&Token::CloseBrace) {
                return Ok(Expr::Object(fields));
            }
            self.expect(&Token::Comma)?;
        }
    }

    /// The call of `name`, from its opening parenthesis on.
    fn call(&mut self, name: &str) -> Result<Expr, Problem> {
        let position = self.position();
        let (function, wanted) = Function::named(name).ok_or(Problem::at(
            position,
            "unsupported function (there are length, keys, contains, starts_with, and ends_with)",
        ))?;
        self.next += 1;
        let mut arguments = Vec::new();
        while !self.accept(&Token::CloseParen) {
            if !arguments.is_empty() {
                self.expect(&Token::Comma)?;
            }
            arguments.push(self.expression(0)?);
        }
        if arguments.len() != wanted {
            return Err(Problem::at(position, "wrong number of arguments"));
        }
        Ok(Expr::Call(function, arguments))
    }
}

/// What a query selected: parts of the held value, never copied, in arrays
/// and objects of its own.
#[derive(Debug, Clone)]
pub(super) enum Found<'a> {
    Held(&'a Value),
    Text(&'a str),
    Count(usize),
    Flag(bool),
    Null,
    List(Vec<Found<'a>>),
    Object(Vec<(&'a str, Found<'a>)>),
}

impl Serialize for Found<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Held(value) => value.serialize(serializer),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Count(count) => count.serialize(serializer),
            Self::Flag(flag) => serializer.serialize_bool(*flag),
            Self::Null => serializer.serialize_unit(),
            Self::List(items) => serializer.collect_seq(items),
            Self::Object(fields) => {
                let mut map = serializer.serialize_map(Some(fields.len()))?;
                for (name, value) in fields {
                    map.serialize_entry(name, value)?;
                }
                map.end()
            }
        }
    }
}

impl<'a> Found<'a> {
    fn is_null(&self) -> bool {
        matches!(self, Self::Null | Self::Held(Value::Null))
    }

    fn text(&self) -> Option<&'a str> {
        match self {
            Self::Held(Value::String(text)) => Some(text),
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    fn number(&self) -> Option<Cow<'a, serde_json::Number>> {
        match self {
            Self::Held(Value::Number(number)) => Some(Cow::Borrowed(number)),
            Self::Count(count) => Some(Cow::Owned((*count).into())),
            _ => None,
        }
    }

    /// Whether a condition holds: anything but `null`, `false`, and what is
    /// empty.
    fn holds(&self) -> bool {
        match self {
            Self::Null | Self::Held(Value::Null) => false,
            Self::Flag(flag) | Self::Held(Value::Bool(flag)) => *flag,
            Self::Held(Value::Array(items)) => !items.is_empty(),
            Self::Held(Value::Object(fields)) => !fields.is_empty(),
            Self::List(items) => !items.is_empty(),
            Self::Object(fields) => !fields.is_empty(),
            Self::Count(_) | Self::Held(Value::Number(_)) => true,
            Self::Held(Value::String(text)) => !text.is_empty(),
            Self::Text(text) => !text.is_empty(),
        }
    }
}

/// The work a query may still do.
struct Run {
    left: usize,
}

impl Run {
    fn spend(&mut self, steps: usize) -> Result<(), Problem> {
        self.left = self.left.checked_sub(steps).ok_or(TOO_MUCH)?;
        Ok(())
    }

    fn read(&mut self, text: &str) -> Result<(), Problem> {
        self.spend(text.len() / TEXT_STEP + 1)
    }

    /// A copy of `found`, paid for by its size.
    fn copy<'a>(&mut self, found: &Found<'a>) -> Result<Found<'a>, Problem> {
        self.spend(1)?;
        Ok(match found {
            Found::List(items) => Found::List(
                items
                    .iter()
                    .map(|item| self.copy(item))
                    .collect::<Result<_, _>>()?,
            ),
            Found::Object(fields) => Found::Object(
                fields
                    .iter()
                    .map(|(name, value)| Ok((*name, self.copy(value)?)))
                    .collect::<Result<_, Problem>>()?,
            ),
            found => found.clone(),
        })
    }

    fn eval<'a>(&mut self, expr: &'a Expr, on: &Found<'a>) -> Result<Found<'a>, Problem> {
        self.spend(1)?;
        Ok(match expr {
            Expr::Current => self.copy(on)?,
            Expr::Field(name) => match on {
                Found::Held(Value::Object(fields)) => {
                    fields.get(name).map_or(Found::Null, Found::Held)
                }
                Found::Object(fields) => match fields.iter().rfind(|(known, _)| known == name) {
                    Some((_, value)) => self.copy(value)?,
                    None => Found::Null,
                },
                _ => Found::Null,
            },
            Expr::Index(index) => match on {
                Found::Held(Value::Array(items)) => {
                    at(items, *index).map_or(Found::Null, Found::Held)
                }
                Found::List(items) => match at(items, *index) {
                    Some(item) => self.copy(item)?,
                    None => Found::Null,
                },
                _ => Found::Null,
            },
            Expr::Literal(value) => Found::Held(value),
            Expr::Then(first, second) => {
                let first = self.eval(first, on)?;
                self.eval(second, &first)?
            }
            Expr::Project(over, each, then) => {
                let over = self.eval(over, on)?;
                match self.select(over, each)? {
                    Some(items) => Found::List(self.apply(items, then)?),
                    None => Found::Null,
                }
            }
            Expr::List(_) | Expr::Object(_) if on.is_null() => Found::Null,
            Expr::List(items) => Found::List(
                items
                    .iter()
                    .map(|item| self.eval(item, on))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Object(fields) => Found::Object(
                fields
                    .iter()
                    .map(|(name, value)| Ok((name.as_str(), self.eval(value, on)?)))
                    .collect::<Result<_, Problem>>()?,
            ),
            Expr::Or(first, second) => {
                let first = self.eval(first, on)?;
                if first.holds() {
                    first
                } else {
                    self.eval(second, on)?
                }
            }
            Expr::And(first, second) => {
                let first = self.eval(first, on)?;
                if first.holds() {
                    self.eval(second, on)?
                } else {
                    first
                }
            }
            Expr::Not(inner) => Found::Flag(!self.eval(inner, on)?.holds()),
            Expr::Compare(comparison, first, second) => {
                let (first, second) = (self.eval(first, on)?, self.eval(second, on)?);
                self.compare(*comparison, &first, &second)?
            }
            Expr::Call(function, arguments) => {
                let arguments = arguments
                    .iter()
                    .map(|argument| self.eval(argument, on))
                    .collect::<Result<Vec<_>, _>>()?;
                self.call(*function, &arguments)?
            }
        })
    }

    /// The values of `over` that `each` goes over; `None` where it has none
    /// to go over.
    fn select<'a>(
        &mut self,
        over: Found<'a>,
        each: &'a Each,
    ) -> Result<Option<Vec<Found<'a>>>, Problem> {
        if let Each::Values = each {
            return Ok(match over {
                Found::Held(Value::Object(fields)) => {
                    self.spend(fields.len())?;
                    Some(fields.values().map(Found::Held).collect())
                }
                Found::Object(fields) => Some(fields.into_iter().map(|(_, value)| value).collect()),
                _ => None,
            });
        }
        let Some(items) = self.items(over)? else {
            return Ok(None);
        };
        Ok(Some(match each {
            Each::Items | Each::Values => items,
            Each::Flat => {
                let mut flat = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Found::Held(Value::Array(_)) | Found::List(_) => {
                            flat.extend(self.items(item)?.unwrap_or_default());
                        }
                        item => flat.push(item),
                    }
                }
                flat
            }
            Each::Slice(start, stop, step) => slice(items, *start, *stop, *step),
            Each::Where(condition) => {
                let mut kept = Vec::new();
                for item in items {
                    if self.eval(condition, &item)?.holds() {
                        kept.push(item);
                    }
                }
                kept
            }
        }))
    }

    /// `then` of each of `items`, without those that answer `null`.
    fn apply<'a>(
        &mut self,
        items: Vec<Found<'a>>,
        then: &'a Expr,
    ) -> Result<Vec<Found<'a>>, Problem> {
        let mut answers = Vec::new();
        for item in items {
            let answer = match then {
                Expr::Current => item,
                then => self.eval(then, &item)?,
            };
            if !answer.is_null() {
                answers.push(answer);
            }
        }
        Ok(answers)
    }

    /// The items of an array.
    fn items<'a>(&mut self, found: Found<'a>) -> Result<Option<Vec<Found<'a>>>, Problem> {
        Ok(match found {
            Found::Held(Value::Array(items)) => {
                self.spend(items.len())?;
                Some(items.iter().map(Found::Held).collect())
            }
            Found::List(items) => Some(items),
            _ => None,
        })
    }

    fn compare<'a>(
        &mut self,
        comparison: Comparison,
        first: &Found<'a>,
        second: &Found<'a>,
    ) -> Result<Found<'a>, Problem> {
        let wanted: &[Ordering] = match comparison {
            Comparison::Equal => return self.equal(first, second).map(Found::Flag),
            Comparison::Unequal => {
                return self.equal(first, second).map(|same| Found::Flag(!same));
            }
            Comparison::Less => &[Ordering::Less],
            Comparison::AtMost => &[Ordering::Less, Ordering::Equal],
            Comparison::Greater => &[Ordering::Greater],
            Comparison::AtLeast => &[Ordering::Greater, Ordering::Equal],
        };
        // Only numbers have an order.
        Ok(match (first.number(), second.number()) {
            (Some(first), Some(second)) => order(&first, &second)
                .map_or(Found::Null, |order| Found::Flag(wanted.contains(&order))),
            _ => Found::Null,
        })
    }

    fn equal(&mut self, first: &Found<'_>, second: &Found<'_>) -> Result<bool, Problem> {
        if let (Some(first), Some(second)) = (first.text(), second.text()) {
            // Texts of different lengths differ without being read.
            if first.len() != second.len() {
                return Ok(false);
            }
            self.read(first)?;
            return Ok(first == second);
        }
        if let (Some(first), Some(second)) = (first.number(), second.number()) {
            return Ok(order(&first, &second) == Some(Ordering::Equal));
        }
        if first.is_null() || second.is_null() {
            return Ok(first.is_null() && second.is_null());
        }
        match (first, second) {
            (
                Found::Flag(first) | Found::Held(Value::Bool(first)),
                Found::Flag(second) | Found::Held(Value::Bool(second)),
            ) => Ok(first == second),
            (
                Found::Held(Value::Array(_)) | Found::List(_),
                Found::Held(Value::Array(_)) | Found::List(_),
            ) => {
                let (first, second) = (self.copy(first)?, self.copy(second)?);
                let first = self.items(first)?.unwrap_or_default();
                let second = self.items(second)?.unwrap_or_default();
                if first.len() != second.len() {
                    return Ok(false);
                }
                for (first, second) in first.iter().zip(&second) {
                    if !self.equal(first, second)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Found::Held(Value::Object(first)), Found::Held(Value::Object(second))) => {
                if first.len() != second.len() {
                    return Ok(false);
                }
                for (name, value) in first {
                    self.read(name)?;
                    let Some(other) = second.get(name) else {
                        return Ok(false);
                    };
                    if !self.equal(&Found::Held(value), &Found::Held(other))? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            // An object the query made is compared with nothing.
            _ => Ok(false),
        }
    }

    fn call<'a>(
        &mut self,
        function: Function,
        arguments: &[Found<'a>],
    ) -> Result<Found<'a>, Problem> {
        let [subject, rest @ ..] = arguments else {
            return Ok(Found::Null);
        };
        let looked_for = rest.first().unwrap_or(&Found::Null);
        Ok(match function {
            Function::Length => match subject {
                Found::Held(Value::Array(items)) => Found::Count(items.len()),
                Found::Held(Value::Object(fields)) => Found::Count(fields.len()),
                Found::List(items) => Found::Count(items.len()),
                Found::Object(fields) => Found::Count(fields.len()),
                subject => match subject.text() {
                    Some(text) => {
                        self.read(text)?;
                        Found::Count(text.chars().count())
                    }
                    None if subject.is_null() => Found::Null,
                    None => {
                        return Err(Problem::running(
                            "length() needs a text, an array, or an object",
                        ));
                    }
                },
            },
            Function::Keys => match subject {
                Found::Held(Value::Object(fields)) => {
                    self.spend(fields.len())?;
                    Found::List(fields.keys().map(|name| Found::Text(name)).collect())
                }
                Found::Object(fields) => {
                    self.spend(fields.len())?;
                    Found::List(fields.iter().map(|(name, _)| Found::Text(name)).collect())
                }
                subject if subject.is_null() => Found::Null,
                _ => return Err(Problem::running("keys() needs an object")),
            },
            Function::Contains => Found::Flag(match (subject.text(), looked_for.text()) {
                (Some(text), Some(part)) => {
                    self.read(text)?;
                    text.contains(part)
                }
                (Some(_), None) => false,
                (None, _) => {
                    let subject = self.copy(subject)?;
                    let items = self.items(subject)?.unwrap_or_default();
                    let mut found = false;
                    for item in &items {
                        self.spend(1)?;
                        if self.equal(item, looked_for)? {
                            found = true;
                            break;
                        }
                    }
                    found
                }
            }),
            Function::StartsWith | Function::EndsWith => {
                Found::Flag(match (subject.text(), looked_for.text()) {
                    (Some(text), Some(part)) => {
                        self.read(part)?;
                        if function == Function::StartsWith {
                            text.starts_with(part)
                        } else {
                            text.ends_with(part)
                        }
                    }
                    _ => false,
                })
            }
        })
    }
}

/// How `first` compares with `second`: exactly where both are whole numbers.
fn order(first: &serde_json::Number, second: &serde_json::Number) -> Option<Ordering> {
    if let (Some(first), Some(second)) = (first.as_i128(), second.as_i128()) {
        return Some(first.cmp(&second));
    }
    first.as_f64()?.partial_cmp(&second.as_f64()?)
}

/// The item at `index`, from the end when negative.
fn at<T>(items: &[T], index: i64) -> Option<&T> {
    let index = if index < 0 {
        items
            .len()
            .checked_sub(usize::try_from(index.unsigned_abs()).ok()?)?
    } else {
        usize::try_from(index).ok()?
    };
    items.get(index)
}

/// The items from `start` up to `stop`, every `step`th, as Python slices.
fn slice<T>(items: Vec<T>, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<T> {
    let Ok(length) = i64::try_from(items.len()) else {
        return Vec::new();
    };
    // Where a bound beyond either end stops, before the first or after the
    // last item in the direction of the step.
    let (lowest, highest) = if step < 0 {
        (-1, length - 1)
    } else {
        (0, length)
    };
    let bound = |given: Option<i64>, default: i64| match given {
        Some(given) if given < 0 => given.saturating_add(length).max(lowest),
        Some(given) => given.min(highest),
        None => default,
    };
    let (start, stop) = if step < 0 {
        (bound(start, highest), bound(stop, lowest))
    } else {
        (bound(start, lowest), bound(stop, highest))
    };
    let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
    let mut kept = Vec::new();
    let mut index = start;
    while (step > 0 && index < stop) || (step < 0 && index > stop) {
        let item = usize::try_from(index)
            .ok()
            .and_then(|index| items.get_mut(index)?.take());
        kept.extend(item);
        index = index.saturating_add(step);
    }
    kept
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn select(value: &Value, query: &str) -> Result<Value, String> {
        let query = Query::parse(query).map_err(|problem| problem.to_string())?;
        let found = query.run(value).map_err(|problem| problem.to_string())?;
        Ok(serde_json::to_value(found).expect("JSON"))
    }

    #[test]
    fn expressions_select_as_jmespath_does() {
        let value = json!({
            "total": 4,
            "a-b": {"c": "é\"x"},
            "items": [
                {"id": 1, "name": "Tea", "price": 3.5, "tags": ["hot", "leaf"], "by": {"n": "A"}},
                {"id": 2, "name": "Coffee", "price": 200, "tags": ["hot"], "by": null},
                {"id": 3, "name": null, "price": 4, "tags": []},
                {"id": 4, "name": "Tea cake", "price": 5, "tags": ["sweet"], "by": {"n": "B"}},
            ],
            "nested": [[1, 2], 3, [4, [5]]],
            "map": {"x": {"v": 1}, "y": {"v": 2}, "z": {}},
        });
        for (query, expected) in [
            ("total", json!(4)),
            ("missing.deep[0].er", json!(null)),
            (r#""a-b".c"#, json!("é\"x")),
            (r#""a-b"."\u0063""#, json!("é\"x")),
            ("items[0].name", json!("Tea")),
            ("items[-1].id", json!(4)),
            ("items[9]", json!(null)),
            ("items[-9223372036854775808]", json!(null)),
            ("items[*].id", json!([1, 2, 3, 4])),
            // A projection leaves out what answers null.
            ("items[*].name", json!(["Tea", "Coffee", "Tea cake"])),
            ("items[*].by.n", json!(["A", "B"])),
            ("items[1:3].id", json!([2, 3])),
            ("items[:2].id", json!([1, 2])),
            ("items[::2].id", json!([1, 3])),
            ("items[::-1].id", json!([4, 3, 2, 1])),
            ("items[-2:].id", json!([3, 4])),
            ("items[-1:0:-2].id", json!([4, 2])),
            ("items[2:99999999999].id", json!([3, 4])),
            (
                "items[0:9223372036854775807:9223372036854775807].id",
                json!([1]),
            ),
            ("items[*].tags[0]", json!(["hot", "hot", "sweet"])),
            // A pipe ends the projection.
            ("items[*].tags | [0]", json!(["hot", "leaf"])),
            ("(items[*].tags)[0]", json!(["hot", "leaf"])),
            ("items[].tags[]", json!(["hot", "leaf", "hot", "sweet"])),
            ("nested[]", json!([1, 2, 3, 4, [5]])),
            ("nested[][]", json!([1, 2, 3, 4, 5])),
            ("map.*.v", json!([1, 2])),
            ("total.*", json!(null)),
            ("total[*]", json!(null)),
            (
                "items[?price < `5`].{n: name, p: price}",
                json!([{"n": "Tea", "p": 3.5}, {"n": null, "p": 4}]),
            ),
            ("items[?price >= 5 && id != 2].id", json!([4])),
            (
                "items[?price == `200.0` || name == 'Tea'].id",
                json!([1, 2]),
            ),
            ("items[?!by].id", json!([2, 3])),
            ("items[?(id == 1 || id == 4) && by.n == 'B'].id", json!([4])),
            ("items[?by == `null`].id", json!([2, 3])),
            ("items[?by == `{\"n\": \"A\"}`].id", json!([1])),
            ("items[?tags == `[\"hot\"]`].id", json!([2])),
            // Only numbers are ordered.
            ("items[?name > 'A'].id", json!([])),
            ("items[?contains(name, 'Tea')].id", json!([1, 4])),
            ("items[?contains(tags, 'hot')] | length(@)", json!(2)),
            ("items[?starts_with(name, 'Co')].id", json!([2])),
            ("items[?ends_with(name, 'cake')].id", json!([4])),
            ("items[?length(tags) == 2].id", json!([1])),
            ("length(\"a-b\".c)", json!(3)),
            ("length(@)", json!(5)),
            ("keys(map)", json!(["x", "y", "z"])),
            ("keys({b: total, a: total})", json!(["b", "a"])),
            ("items[0].[id, name]", json!([1, "Tea"])),
            ("[total, length(items)]", json!([4, 4])),
            ("{\"odd key\": total}", json!({"odd key": 4})),
            ("missing || total", json!(4)),
            ("'it\\'s'", json!("it's")),
            ("`{\"a\": 1}`.a", json!(1)),
            ("@", value.clone()),
        ] {
            assert_eq!(select(&value, query), Ok(expected), "{query}");
        }
    }

    #[test]
    fn malformed_expressions_say_where_they_fail() {
        for (query, problem) in [
            ("", "the query ends too early at byte 0"),
            ("a.", "the query ends too early at byte 2"),
            ("a..b", "unexpected symbol at byte 2"),
            ("a b", "unexpected symbol at byte 2"),
            ("a[0", "the query ends too early at byte 3"),
            ("a[::0]", "a slice needs a step other than 0 at byte 5"),
            ("a[1:2:3:4]", "unexpected symbol at byte 7"),
            ("a[99999999999999999999]", "not a whole number at byte 2"),
            (
                "a-b",
                "unexpected character (write other names as \"a-b\") at byte 1",
            ),
            ("a = 'b'", "unexpected = (compare with ==) at byte 2"),
            ("'a", "unclosed quote at byte 0"),
            ("'a\\", "unclosed quote at byte 0"),
            ("`x`", "malformed JSON in backquotes at byte 0"),
            (
                "이름",
                "unexpected character (write other names as \"a-b\") at byte 0",
            ),
            ("length()", "wrong number of arguments at byte 6"),
            (
                "length(`1`)",
                "length() needs a text, an array, or an object",
            ),
        ] {
            assert_eq!(
                select(&json!({}), query),
                Err(problem.to_owned()),
                "{query}"
            );
        }
        let unknown = select(&json!([]), "sort_by(@, &a)").expect_err("unknown function");
        assert!(unknown.starts_with("unsupported &expression"));
        let unknown = select(&json!([]), "join(', ', @)").expect_err("unknown function");
        assert!(unknown.starts_with("unsupported function"), "{unknown}");
    }

    /// Each of these overflows the stack or the memory of an interpreter
    /// without limits of its own.
    #[test]
    fn hostile_expressions_stop_at_a_limit() {
        let limited = |query: &str| {
            let problem = select(&json!([1, 2]), query).expect_err("a limit");
            assert!(problem.starts_with("the query") || problem.starts_with("too much"));
        };
        limited(&"a".repeat(MAX_QUERY + 1));
        for open in ["(", "!", "[", "{a:", "[?", "length("] {
            limited(&open.repeat(MAX_QUERY / open.len()));
        }
        limited(&"[]".repeat(MAX_QUERY / 2));
        limited(&format!("@{}", "[0]".repeat(MAX_QUERY / 3 - 1)));
        limited(&format!("a{}", ".a".repeat(MAX_QUERY / 2 - 1)));
        limited(&format!("a{}", "|a".repeat(MAX_QUERY / 2 - 1)));
        // Doubles with every step.
        limited(&vec!["[@, @][]"; 30].join(" | "));
        limited(&vec!["[@, @]"; 30].join(" | "));
        // Deep, but within every limit, also on the small stack of a test.
        let deep = format!("a{}", ".a".repeat(MAX_NODES / 2 - 1));
        assert_eq!(select(&json!({"a": 1}), &deep), Ok(Value::Null));

        // Text is work too, however few values hold it.
        let long = Value::from("a".repeat(2 * 1024 * 1024));
        let query = format!("[{}]", vec!["contains(@, 'b')"; 45].join(", "));
        let problem = select(&long, &query).expect_err("a limit");
        assert!(problem.starts_with("too much"), "{problem}");
    }
}
