//! The text of an expression, as a tree.
//!
//! The whole grammar is read here, lists and named arguments included, and
//! nothing about what a name means: that is [`super::check`]'s. Every node keeps
//! where it was written, because an error that cannot point into the config is one
//! the user has to search for.

use std::fmt;
use std::ops::Range;
use std::time::Duration;

/// How deep parentheses and `not` may nest. The parser recurses, and a stack
/// overflow is no way to refuse a file.
const DEEPEST: usize = 64;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// What is wrong, and where in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    /// Bytes of the text. Empty at its end.
    pub at: Range<usize>,
    pub message: String,
}

impl ExprError {
    pub(super) fn new(at: Range<usize>, message: impl Into<String>) -> Self {
        ExprError {
            at,
            message: message.into(),
        }
    }

    /// The line it is on, and a second one pointing at the place.
    pub fn pointing_into(&self, text: &str) -> String {
        let start = self.at.start.min(text.len());
        let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let line = text[line_start..].lines().next().unwrap_or_default();
        let end = self.at.end.min(line_start + line.len()).max(start);
        let before = text[line_start..start].chars().count();
        let under = text[start..end].chars().count().max(1);
        format!(
            "    {line}\n    {}{} {}",
            " ".repeat(before),
            "^".repeat(under),
            self.message
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Node {
    pub at: Range<usize>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    Bool(bool),
    Integer(u64),
    Size(u64),
    Duration(Duration),
    Text(String),
    Name(String),
    Call(String, Vec<Arg>),
    /// `of.name`, or `of.name(…)` when there are arguments.
    Member(Box<Node>, String, Option<Vec<Arg>>),
    Not(Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Compare(Op, Box<Node>, Box<Node>),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arg {
    pub name: Option<String>,
    pub value: Node,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Less,
    AtMost,
    More,
    AtLeast,
    Equal,
    Unequal,
}

impl Op {
    fn text(self) -> &'static str {
        match self {
            Op::Less => "<",
            Op::AtMost => "<=",
            Op::More => ">",
            Op::AtLeast => ">=",
            Op::Equal => "==",
            Op::Unequal => "!=",
        }
    }

    /// The same question with its sides swapped.
    pub fn flipped(self) -> Self {
        match self {
            Op::Less => Op::More,
            Op::AtMost => Op::AtLeast,
            Op::More => Op::Less,
            Op::AtLeast => Op::AtMost,
            same => same,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Text(String),
    Integer(u64),
    Size(u64),
    Duration(Duration),
    Compare(Op),
    /// One of `( ) [ ] { } , . =`.
    Mark(char),
    End,
}

type Spanned = (Token, Range<usize>);

pub(super) fn parse(text: &str) -> Result<Node, ExprError> {
    let mut parser = Parser {
        tokens: tokens(text)?,
        next: 0,
        depth: 0,
    };
    let node = parser.or()?;
    let (token, at) = parser.peek().clone();
    if token != Token::End {
        return Err(ExprError::new(
            at,
            "the expression ended before this; `and` or `or` is missing",
        ));
    }
    Ok(node)
}

fn tokens(text: &str) -> Result<Vec<Spanned>, ExprError> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(first) = text[at..].chars().next() {
        let rest = &text[at..];
        let long = |wanted: fn(char) -> bool| rest.find(|c| !wanted(c)).unwrap_or(rest.len());
        let (token, length) = match first {
            c if c.is_whitespace() => {
                at += c.len_utf8();
                continue;
            }
            '"' => string(rest, at)?,
            c if c.is_ascii_digit() => {
                let length = long(|c| c.is_ascii_alphanumeric() || c == '_');
                let span = at..at + length;
                // `1.5G`, which would otherwise be read as a member of 1.
                if rest[length..].starts_with('.')
                    && rest[length + 1..].starts_with(|c: char| c.is_ascii_digit())
                {
                    return Err(ExprError::new(
                        span.start..span.end + 1,
                        "whole numbers only: `1536M` and not `1.5G`",
                    ));
                }
                (number(&rest[..length], span)?, length)
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let length = long(|c| c.is_ascii_alphanumeric() || c == '_');
                (Token::Word(rest[..length].to_owned()), length)
            }
            '(' | ')' | '[' | ']' | '{' | '}' | ',' | '.' => (Token::Mark(first), 1),
            '<' if rest.starts_with("<=") => (Token::Compare(Op::AtMost), 2),
            '<' => (Token::Compare(Op::Less), 1),
            '>' if rest.starts_with(">=") => (Token::Compare(Op::AtLeast), 2),
            '>' => (Token::Compare(Op::More), 1),
            '=' if rest.starts_with("==") => (Token::Compare(Op::Equal), 2),
            '=' => (Token::Mark('='), 1),
            '!' if rest.starts_with("!=") => (Token::Compare(Op::Unequal), 2),
            other => {
                let message = match other {
                    '!' => "write `not`".to_owned(),
                    '&' => "write `and`".to_owned(),
                    '|' => "write `or`".to_owned(),
                    '\'' => "a string is written in double quotes".to_owned(),
                    other => format!("`{other}` means nothing here"),
                };
                return Err(ExprError::new(at..at + other.len_utf8(), message));
            }
        };
        found.push((token, at..at + length));
        at += length;
    }
    found.push((Token::End, text.len()..text.len()));
    Ok(found)
}

/// The string `rest` begins with, and how many bytes it is written in.
fn string(rest: &str, at: usize) -> Result<(Token, usize), ExprError> {
    let mut said = String::new();
    let mut chars = rest.char_indices().skip(1);
    while let Some((index, c)) = chars.next() {
        match c {
            '"' => return Ok((Token::Text(said), index + 1)),
            '\\' => match chars.next() {
                Some((_, escaped @ ('"' | '\\'))) => said.push(escaped),
                Some((end, other)) => {
                    return Err(ExprError::new(
                        at + index..at + end + other.len_utf8(),
                        "only `\\\"` and `\\\\` are escapes",
                    ));
                }
                None => break,
            },
            c => said.push(c),
        }
    }
    Err(ExprError::new(
        at..at + rest.len(),
        "this string is never closed",
    ))
}

fn number(written: &str, at: Range<usize>) -> Result<Token, ExprError> {
    let split = written
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(written.len());
    let (digits, unit) = written.split_at(split);
    let too_large = || ExprError::new(at.clone(), "too large");
    let value: u64 = digits.parse().map_err(|_| too_large())?;
    let times = |unit: u64| value.checked_mul(unit).ok_or_else(too_large);
    let long = |unit: u64| times(unit).map(Duration::from_secs).map(Token::Duration);
    match unit {
        "" => Ok(Token::Integer(value)),
        "K" => times(1 << 10).map(Token::Size),
        "M" => times(1 << 20).map(Token::Size),
        "G" => times(1 << 30).map(Token::Size),
        "T" => times(1 << 40).map(Token::Size),
        "s" => long(1),
        "min" => long(60),
        "h" => long(HOUR),
        "d" => long(DAY),
        "w" => long(7 * DAY),
        "m" => long(30 * DAY),
        "y" => long(365 * DAY),
        other => Err(ExprError::new(
            at.start + split..at.end,
            format!(
                "`{other}` is no unit: a size takes K, M, G or T, a duration s, min, h, d, w, m \
                 (a month) or y"
            ),
        )),
    }
}

struct Parser {
    tokens: Vec<Spanned>,
    next: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Spanned {
        // The last token is `End`, and nothing steps past it.
        &self.tokens[self.next.min(self.tokens.len() - 1)]
    }

    fn take(&mut self) -> Spanned {
        let taken = self.peek().clone();
        self.next += 1;
        taken
    }

    fn takes_word(&mut self, word: &str) -> bool {
        let found = matches!(&self.peek().0, Token::Word(it) if it == word);
        self.next += usize::from(found);
        found
    }

    fn takes(&mut self, mark: char) -> bool {
        let found = self.peek().0 == Token::Mark(mark);
        self.next += usize::from(found);
        found
    }

    /// Where the closing `mark` ends.
    fn close(&mut self, mark: char, opened: &Range<usize>) -> Result<usize, ExprError> {
        let (token, at) = self.take();
        if token == Token::Mark(mark) {
            return Ok(at.end);
        }
        Err(match token {
            Token::End => ExprError::new(
                opened.clone(),
                format!("this is never closed with `{mark}`"),
            ),
            _ => ExprError::new(at, format!("expected `{mark}`")),
        })
    }

    fn or(&mut self) -> Result<Node, ExprError> {
        let mut left = self.and()?;
        while self.takes_word("or") {
            left = joined(Kind::Or, left, self.and()?);
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Node, ExprError> {
        let mut left = self.not()?;
        while self.takes_word("and") {
            left = joined(Kind::And, left, self.not()?);
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Node, ExprError> {
        let start = self.peek().1.clone();
        if !self.takes_word("not") {
            return self.compare();
        }
        self.deeper(&start)?;
        let inner = self.not()?;
        self.depth -= 1;
        Ok(Node {
            at: start.start..inner.at.end,
            kind: Kind::Not(Box::new(inner)),
        })
    }

    fn compare(&mut self) -> Result<Node, ExprError> {
        let left = self.postfix()?;
        let op = match self.peek() {
            (Token::Compare(op), _) => *op,
            (Token::Mark('='), at) => return Err(ExprError::new(at.clone(), "compare with `==`")),
            _ => return Ok(left),
        };
        self.next += 1;
        let right = self.postfix()?;
        if let (Token::Compare(_), at) = self.peek() {
            return Err(ExprError::new(
                at.clone(),
                "comparisons do not chain; join two with `and`",
            ));
        }
        Ok(joined(|l, r| Kind::Compare(op, l, r), left, right))
    }

    fn postfix(&mut self) -> Result<Node, ExprError> {
        let mut node = self.primary()?;
        while self.takes('.') {
            let (token, at) = self.take();
            let Token::Word(name) = token else {
                return Err(ExprError::new(at, "expected a name after `.`"));
            };
            let mut end = at.end;
            let args = if self.peek().0 == Token::Mark('(') {
                let (args, closed) = self.args()?;
                end = closed;
                Some(args)
            } else {
                None
            };
            node = Node {
                at: node.at.start..end,
                kind: Kind::Member(Box::new(node), name, args),
            };
        }
        Ok(node)
    }

    fn primary(&mut self) -> Result<Node, ExprError> {
        let (token, at) = self.take();
        let kind = match token {
            Token::Text(text) => Kind::Text(text),
            Token::Integer(value) => Kind::Integer(value),
            Token::Size(value) => Kind::Size(value),
            Token::Duration(value) => Kind::Duration(value),
            Token::Word(word) => match word.as_str() {
                "true" => Kind::Bool(true),
                "false" => Kind::Bool(false),
                "and" | "or" | "not" => {
                    return Err(ExprError::new(at, "expected a value before this"));
                }
                _ if self.peek().0 == Token::Mark('(') => {
                    let (args, end) = self.args()?;
                    return Ok(Node {
                        at: at.start..end,
                        kind: Kind::Call(word, args),
                    });
                }
                _ => Kind::Name(word),
            },
            Token::Mark('(') => {
                self.deeper(&at)?;
                let inner = self.or()?;
                self.depth -= 1;
                let end = self.close(')', &at)?;
                return Ok(Node {
                    at: at.start..end,
                    kind: inner.kind,
                });
            }
            Token::Mark('[' | '{') => {
                return Err(ExprError::new(
                    at,
                    "a list or a map is only written as an argument",
                ));
            }
            Token::End => return Err(ExprError::new(at, "a value is missing here")),
            Token::Mark(_) | Token::Compare(_) => {
                return Err(ExprError::new(at, "expected a value here"));
            }
        };
        Ok(Node { at, kind })
    }

    /// `( … )` with the parenthesis still ahead, and where it closes.
    fn args(&mut self) -> Result<(Vec<Arg>, usize), ExprError> {
        let (_, opened) = self.take();
        self.deeper(&opened)?;
        let mut args = Vec::new();
        while self.peek().0 != Token::Mark(')') {
            let name = self.named();
            args.push(Arg {
                name,
                value: self.argument()?,
            });
            if !self.takes(',') {
                break;
            }
        }
        self.depth -= 1;
        Ok((args, self.close(')', &opened)?))
    }

    /// `name =`, taken when both are there.
    fn named(&mut self) -> Option<String> {
        let Token::Word(name) = &self.peek().0 else {
            return None;
        };
        let name = name.clone();
        if self.tokens.get(self.next + 1)?.0 != Token::Mark('=') {
            return None;
        }
        self.next += 2;
        Some(name)
    }

    fn argument(&mut self) -> Result<Node, ExprError> {
        let (token, opened) = self.peek().clone();
        match token {
            Token::Mark('[') => {
                self.next += 1;
                let mut items = Vec::new();
                while self.peek().0 != Token::Mark(']') {
                    items.push(self.or()?);
                    if !self.takes(',') {
                        break;
                    }
                }
                let end = self.close(']', &opened)?;
                Ok(Node {
                    at: opened.start..end,
                    kind: Kind::List(items),
                })
            }
            Token::Mark('{') => {
                self.next += 1;
                let mut items = Vec::new();
                while self.peek().0 != Token::Mark('}') {
                    let at = self.peek().1.clone();
                    let Some(name) = self.named() else {
                        return Err(ExprError::new(at, "a map is written `{NAME=value}`"));
                    };
                    items.push((name, self.or()?));
                    if !self.takes(',') {
                        break;
                    }
                }
                let end = self.close('}', &opened)?;
                Ok(Node {
                    at: opened.start..end,
                    kind: Kind::Map(items),
                })
            }
            _ => self.or(),
        }
    }

    fn deeper(&mut self, at: &Range<usize>) -> Result<(), ExprError> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(ExprError::new(at.clone(), "nested too deeply"));
        }
        Ok(())
    }
}

fn joined(kind: impl FnOnce(Box<Node>, Box<Node>) -> Kind, left: Node, right: Node) -> Node {
    Node {
        at: left.at.start..right.at.end,
        kind: kind(Box::new(left), Box::new(right)),
    }
}

impl Node {
    fn binds(&self) -> u8 {
        match self.kind {
            Kind::Or(..) => 0,
            Kind::And(..) => 1,
            Kind::Not(..) => 2,
            Kind::Compare(..) => 3,
            _ => 4,
        }
    }

    /// Written inside something that binds as tightly as `outer`.
    pub fn inside(&self, outer: u8) -> String {
        if self.binds() < outer {
            format!("({self})")
        } else {
            self.to_string()
        }
    }
}

/// As it was understood: the same grammar, so it parses back to the same tree.
impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            Kind::Bool(value) => write!(f, "{value}"),
            Kind::Integer(value) => write!(f, "{value}"),
            Kind::Size(bytes) => f.write_str(&size(*bytes)),
            Kind::Duration(duration) => f.write_str(&days(*duration)),
            Kind::Text(text) => f.write_str(&quoted(text)),
            Kind::Name(name) => f.write_str(name),
            Kind::Call(name, args) => write!(f, "{name}({})", listed(args)),
            Kind::Member(of, name, args) => {
                write!(f, "{}.{name}", of.inside(4))?;
                match args {
                    Some(args) => write!(f, "({})", listed(args)),
                    None => Ok(()),
                }
            }
            Kind::Not(inner) => write!(f, "not {}", inner.inside(2)),
            // The right side one tighter: `a and (b and c)` is another tree.
            Kind::And(l, r) => write!(f, "{} and {}", l.inside(1), r.inside(2)),
            Kind::Or(l, r) => write!(f, "{} or {}", l.inside(0), r.inside(1)),
            Kind::Compare(op, l, r) => {
                write!(f, "{} {} {}", l.inside(4), op.text(), r.inside(4))
            }
            Kind::List(items) => {
                let items: Vec<_> = items.iter().map(Node::to_string).collect();
                write!(f, "[{}]", items.join(", "))
            }
            Kind::Map(items) => {
                let items: Vec<_> = items.iter().map(|(k, v)| format!("{k}={v}")).collect();
                write!(f, "{{{}}}", items.join(", "))
            }
        }
    }
}

fn listed(args: &[Arg]) -> String {
    let args: Vec<_> = args
        .iter()
        .map(|arg| match &arg.name {
            Some(name) => format!("{name}={}", arg.value),
            None => arg.value.to_string(),
        })
        .collect();
    args.join(", ")
}

/// In the largest unit that divides it, so nothing is rounded.
pub(crate) fn size(bytes: u64) -> String {
    for (unit, name) in [(1 << 40, 'T'), (1 << 30, 'G'), (1 << 20, 'M')] {
        if bytes >= unit && bytes.is_multiple_of(unit) {
            return format!("{}{name}", bytes / unit);
        }
    }
    format!("{}K", bytes >> 10)
}

/// In days when it is whole ones, a month being thirty of them.
pub(crate) fn days(duration: Duration) -> String {
    let secs = duration.as_secs();
    for (unit, name) in [(DAY, "d"), (HOUR, "h"), (60, "min")] {
        if secs.is_multiple_of(unit) {
            return format!("{}{name}", secs / unit);
        }
    }
    format!("{secs}s")
}

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        parse(text)
            .unwrap_or_else(|err| panic!("{}", err.pointing_into(text)))
            .to_string()
    }

    fn refused(text: &str) -> (String, String) {
        let err = parse(text).expect_err(text);
        (text[err.at.clone()].to_owned(), err.message)
    }

    #[test]
    fn what_is_printed_parses_back_to_the_same_tree() {
        for text in [
            r#"beside("Cargo.toml") and dir.size > 5G and disk.free < 100G"#,
            "not (a or b) and c",
            "a and (b and c)",
            "a or b and not c",
            "(a or b) == c",
            "not not a",
            r#"remove(entries("*/").except(newest=3))"#,
            r#"run("cargo", "sweep", in=dir.parent, env={CARGO_TARGET_DIR=dir}, if_ok=["docker", "info"])"#,
            r#""a \"quoted\" \\ one".matches("*")"#,
            "f()",
        ] {
            assert_eq!(shown(text), text);
        }
        assert_eq!(shown("((a)) and ((b < 1))"), "a and b < 1");
    }

    #[test]
    fn and_binds_tighter_than_or_and_not_tighter_than_both() {
        assert_eq!(shown("a or (b and (not c))"), "a or b and not c");
        // `not` takes the whole comparison.
        assert_eq!(shown("not (a < 1)"), "not a < 1");
    }

    #[test]
    fn units_are_told_apart_by_case() {
        let kind = |text| parse(text).expect(text).kind;
        assert_eq!(kind("2M"), Kind::Size(2 << 20));
        assert_eq!(kind("2m"), Kind::Duration(Duration::from_secs(60 * DAY)));
        assert_eq!(kind("1y"), Kind::Duration(Duration::from_secs(365 * DAY)));
        assert_eq!(kind("1w"), Kind::Duration(Duration::from_secs(7 * DAY)));
        assert_eq!(kind("7"), Kind::Integer(7));
        assert_eq!(kind("2min"), Kind::Duration(Duration::from_secs(120)));
        for text in ["90s", "2min", "36h", "3d"] {
            assert_eq!(shown(text), text);
        }
        assert_eq!(shown("1536M"), "1536M", "nothing is rounded");
        assert_eq!(shown("1024M"), "1G");
        assert_eq!(shown("3K"), "3K");
    }

    #[test]
    fn a_mistake_is_pointed_at() {
        for (text, at, said) in [
            ("a & b", "&", "`and`"),
            ("a || b", "|", "`or`"),
            ("!a", "!", "`not`"),
            ("a = 1", "=", "`==`"),
            ("a < b < c", "<", "do not chain"),
            ("a b", "b", "`and` or `or`"),
            ("(a", "(", "never closed"),
            ("f(a", "(", "never closed"),
            ("f(a b)", "b", "expected `)`"),
            ("30days", "days", "no unit"),
            ("1.5G", "1.", "whole numbers"),
            ("\"abc", "\"abc", "never closed"),
            ("\"a\\n\"", "\\n", "escapes"),
            ("'a'", "'", "double quotes"),
            ("[a]", "[", "argument"),
            ("f({a})", "a", "{NAME=value}"),
            ("a and", "", "missing"),
            ("", "", "missing"),
            ("a.1", "1", "name after"),
            ("and a", "and", "before this"),
            ("99999999999999999999", "99999999999999999999", "too large"),
            ("99999999999T", "99999999999T", "too large"),
        ] {
            let (pointed, message) = refused(text);
            assert_eq!(pointed, at, "{text}: {message}");
            assert!(message.contains(said), "{text}: {message}");
        }
    }

    #[test]
    fn nesting_without_end_is_refused_and_does_not_overflow() {
        for text in [
            "(".repeat(100_000),
            "not ".repeat(100_000),
            "f(".repeat(100_000),
        ] {
            assert!(refused(&text).1.contains("too deeply"));
        }
        // Side by side is no nesting.
        parse(&vec!["(a)"; 200].join(" and ")).expect("wide, not deep");
    }

    #[test]
    fn the_place_is_counted_in_characters_and_on_its_own_line() {
        let text = "a and\n\"ключ\" ! b\n";
        let err = parse(text).expect_err("refused");
        assert_eq!(
            err.pointing_into(text),
            "    \"ключ\" ! b\n           ^ write `not`"
        );
        let text = "a and";
        let err = parse(text).expect_err("refused");
        assert!(
            err.pointing_into(text)
                .ends_with("\n         ^ a value is missing here")
        );
    }
}
