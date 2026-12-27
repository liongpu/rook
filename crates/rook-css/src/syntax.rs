use crate::{MAX_BYTES, MAX_DEPTH, MAX_RULES, MAX_TOKENS, Result, check_execution_deadline};
use std::time::Instant;
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Ident(String),
    Function(String),
    At(String),
    Hash(String, bool),
    String(String),
    Url(String),
    Number(String),
    Percentage(String),
    Dimension(String, String),
    Space,
    Colon,
    Semi,
    Comma,
    Open(char),
    Close(char),
    Delim(char),
    Bad,
    Cdo,
    Cdc,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}
#[derive(Debug, Clone)]
pub struct Rule {
    pub selector: String,
    pub body: Vec<Token>,
}
struct Lexer {
    chars: Vec<char>,
    at: usize,
    offsets: Vec<usize>,
}
fn name_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic() || !c.is_ascii()
}
fn name(c: char) -> bool {
    name_start(c) || c.is_ascii_digit() || c == '-'
}
impl Lexer {
    fn peek(&self, n: usize) -> char {
        self.chars.get(self.at + n).copied().unwrap_or('\0')
    }
    fn escape_at(&self, n: usize) -> bool {
        self.peek(n) == '\\' && self.peek(n + 1) != '\n'
    }
    fn ident_at(&self, n: usize) -> bool {
        let a = self.peek(n);
        name_start(a)
            || a == '-'
                && (name_start(self.peek(n + 1))
                    || self.peek(n + 1) == '-'
                    || self.escape_at(n + 1))
            || self.escape_at(n)
    }
    fn number_at(&self) -> bool {
        let n = usize::from(matches!(self.peek(0), '+' | '-'));
        self.peek(n).is_ascii_digit() || self.peek(n) == '.' && self.peek(n + 1).is_ascii_digit()
    }
    fn escape(&mut self) -> char {
        self.at += 1;
        if self.peek(0).is_ascii_hexdigit() {
            let mut value = 0;
            let mut count = 0;
            while self.peek(0).is_ascii_hexdigit() && count < 6 {
                value = value * 16 + self.peek(0).to_digit(16).unwrap();
                self.at += 1;
                count += 1;
            }
            if self.peek(0).is_ascii_whitespace() {
                self.at += 1;
            }
            char::from_u32(value)
                .filter(|c| *c != '\0')
                .unwrap_or('\u{fffd}')
        } else if self.at < self.chars.len() {
            let ch = self.peek(0);
            self.at += 1;
            ch
        } else {
            '\u{fffd}'
        }
    }
    fn ident(&mut self) -> String {
        let mut out = String::new();
        while self.at < self.chars.len() {
            if name(self.peek(0)) {
                out.push(self.peek(0));
                self.at += 1;
            } else if self.escape_at(0) {
                out.push(self.escape());
            } else {
                break;
            }
        }
        out
    }
    fn quoted(&mut self) -> Kind {
        let quote = self.peek(0);
        self.at += 1;
        let mut out = String::new();
        while self.at < self.chars.len() {
            let c = self.peek(0);
            if c == quote {
                self.at += 1;
                return Kind::String(out);
            }
            if c == '\n' {
                return Kind::Bad;
            }
            if c == '\\' {
                if self.peek(1) == '\n' {
                    self.at += 2;
                } else {
                    out.push(self.escape());
                }
            } else {
                out.push(c);
                self.at += 1;
            }
        }
        Kind::String(out)
    }
    fn number(&mut self) -> Kind {
        let start = self.at;
        if matches!(self.peek(0), '+' | '-') {
            self.at += 1;
        }
        while self.peek(0).is_ascii_digit() {
            self.at += 1;
        }
        if self.peek(0) == '.' && self.peek(1).is_ascii_digit() {
            self.at += 1;
            while self.peek(0).is_ascii_digit() {
                self.at += 1;
            }
        }
        if matches!(self.peek(0), 'e' | 'E')
            && (self.peek(1).is_ascii_digit()
                || matches!(self.peek(1), '+' | '-') && self.peek(2).is_ascii_digit())
        {
            self.at += 1;
            if matches!(self.peek(0), '+' | '-') {
                self.at += 1;
            }
            while self.peek(0).is_ascii_digit() {
                self.at += 1;
            }
        }
        let value = self.chars[start..self.at].iter().collect();
        if self.ident_at(0) {
            Kind::Dimension(value, self.ident())
        } else if self.peek(0) == '%' {
            self.at += 1;
            Kind::Percentage(value)
        } else {
            Kind::Number(value)
        }
    }
    fn url(&mut self) -> Kind {
        while self.peek(0).is_ascii_whitespace() {
            self.at += 1;
        }
        let mut out = String::new();
        let mut bad = false;
        while self.at < self.chars.len() {
            let c = self.peek(0);
            if c == ')' {
                self.at += 1;
                return if bad { Kind::Bad } else { Kind::Url(out) };
            }
            if c.is_ascii_whitespace() {
                while self.peek(0).is_ascii_whitespace() {
                    self.at += 1;
                }
                if self.peek(0) != ')' && self.at < self.chars.len() {
                    bad = true;
                }
                continue;
            }
            if matches!(c, '"' | '\'' | '(') || c.is_control() {
                bad = true;
                self.at += 1;
                continue;
            }
            if c == '\\' {
                if self.escape_at(0) {
                    let c = self.escape();
                    if !bad {
                        out.push(c);
                    }
                } else {
                    bad = true;
                    self.at += 1;
                }
            } else {
                if !bad {
                    out.push(c);
                }
                self.at += 1;
            }
        }
        if bad { Kind::Bad } else { Kind::Url(out) }
    }
    fn next(&mut self) -> Kind {
        let c = self.peek(0);
        if c.is_ascii_whitespace() {
            while self.peek(0).is_ascii_whitespace() {
                self.at += 1;
            }
            return Kind::Space;
        }
        if matches!(c, '"' | '\'') {
            return self.quoted();
        }
        if self.number_at() {
            return self.number();
        }
        if c == '#' && (name(self.peek(1)) || self.escape_at(1)) {
            self.at += 1;
            let id = self.ident_at(0);
            return Kind::Hash(self.ident(), id);
        }
        if c == '@' && self.ident_at(1) {
            self.at += 1;
            return Kind::At(self.ident());
        }
        if c == '-' && self.peek(1) == '-' && self.peek(2) == '>' {
            self.at += 3;
            return Kind::Cdc;
        }
        if self.ident_at(0) {
            let value = self.ident();
            if self.peek(0) != '(' {
                return Kind::Ident(value);
            }
            self.at += 1;
            if value.eq_ignore_ascii_case("url") {
                let mut n = 0;
                while self.peek(n).is_ascii_whitespace() {
                    n += 1;
                }
                if !matches!(self.peek(n), '"' | '\'') {
                    return self.url();
                }
            }
            return Kind::Function(value);
        }
        if c == '<' && self.peek(1) == '!' && self.peek(2) == '-' && self.peek(3) == '-' {
            self.at += 4;
            return Kind::Cdo;
        }
        self.at += 1;
        match c {
            ':' => Kind::Colon,
            ';' => Kind::Semi,
            ',' => Kind::Comma,
            '(' | '[' | '{' => Kind::Open(c),
            ')' | ']' | '}' => Kind::Close(c),
            _ => Kind::Delim(c),
        }
    }
}
pub fn tokenize(source: &str) -> Result<Vec<Token>> {
    tokenize_with_deadline(source, None)
}

fn tokenize_with_deadline(source: &str, deadline: Option<Instant>) -> Result<Vec<Token>> {
    check_execution_deadline(deadline)?;
    if source.len() > MAX_BYTES {
        return Err("CSS source byte limit exceeded".into());
    }
    let mut chars = Vec::new();
    let mut offsets = Vec::new();
    let mut it = source.char_indices().peekable();
    while let Some((at, c)) = it.next() {
        if offsets.len().is_multiple_of(1024) {
            check_execution_deadline(deadline)?;
        }
        offsets.push(at);
        chars.push(match c {
            '\r' => {
                if it.peek().is_some_and(|(_, c)| *c == '\n') {
                    it.next();
                }
                '\n'
            }
            '\u{c}' => '\n',
            '\0' => '\u{fffd}',
            c => c,
        });
    }
    offsets.push(source.len());
    let mut lexer = Lexer {
        chars,
        offsets,
        at: 0,
    };
    let mut out = Vec::new();
    let mut next_check = 0;
    while lexer.at < lexer.chars.len() {
        if lexer.at >= next_check {
            check_execution_deadline(deadline)?;
            next_check = lexer.at + 1024;
        }
        if lexer.peek(0) == '/' && lexer.peek(1) == '*' {
            lexer.at += 2;
            while lexer.at < lexer.chars.len() && !(lexer.peek(0) == '*' && lexer.peek(1) == '/') {
                lexer.at += 1;
                if lexer.at >= next_check {
                    check_execution_deadline(deadline)?;
                    next_check = lexer.at + 1024;
                }
            }
            lexer.at = (lexer.at + 2).min(lexer.chars.len());
            continue;
        }
        let start = lexer.offsets[lexer.at];
        let kind = lexer.next();
        let end = lexer.offsets[lexer.at];
        out.push(Token { kind, start, end });
        if out.len() > MAX_TOKENS {
            return Err("CSS token count limit exceeded".into());
        }
    }
    check_execution_deadline(deadline)?;
    Ok(out)
}
pub fn trim(tokens: &[Token]) -> &[Token] {
    let first = tokens
        .iter()
        .position(|t| t.kind != Kind::Space)
        .unwrap_or(tokens.len());
    let last = tokens
        .iter()
        .rposition(|t| t.kind != Kind::Space)
        .map_or(first, |n| n + 1);
    &tokens[first..last]
}
pub fn closing(c: char) -> char {
    match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => '\0',
    }
}
pub fn block_end(tokens: &[Token], start: usize) -> Result<Option<usize>> {
    block_end_with_deadline(tokens, start, None)
}

fn block_end_with_deadline(
    tokens: &[Token],
    start: usize,
    deadline: Option<Instant>,
) -> Result<Option<usize>> {
    let mut stack = vec![match tokens[start].kind {
        Kind::Open(c) => closing(c),
        Kind::Function(_) => ')',
        _ => return Ok(None),
    }];
    for (i, t) in tokens.iter().enumerate().skip(start + 1) {
        if i.is_multiple_of(1024) {
            check_execution_deadline(deadline)?;
        }
        match &t.kind {
            Kind::Open(c) => stack.push(closing(*c)),
            Kind::Function(_) => stack.push(')'),
            Kind::Close(c) if stack.last() == Some(c) => {
                stack.pop();
                if stack.is_empty() {
                    return Ok(Some(i));
                }
            }
            _ => {}
        }
        if stack.len() > MAX_DEPTH {
            return Err("CSS block depth limit exceeded".into());
        }
    }
    Ok(Some(tokens.len()))
}
fn ident_text(value: &str) -> String {
    let mut out = String::new();
    for (i, c) in value.chars().enumerate() {
        if c == '\0' {
            out.push('\u{fffd}');
        } else if c.is_control()
            || i == 0 && c.is_ascii_digit()
            || i == 1 && value.starts_with('-') && c.is_ascii_digit()
        {
            out.push_str(&format!("\\{:x} ", u32::from(c)));
        } else if name(c) {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    if out == "-" { "\\-".into() } else { out }
}
fn quoted_text(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push_str(&format!("\\{:x} ", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
pub fn serialize(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut previous_word = false;
    for token in trim(tokens) {
        let word = matches!(
            token.kind,
            Kind::Ident(_)
                | Kind::Number(_)
                | Kind::Dimension(..)
                | Kind::Percentage(_)
                | Kind::Hash(..)
                | Kind::At(_)
        );
        if word && previous_word {
            out.push_str("/**/");
        }
        match &token.kind {
            Kind::Ident(v) => out.push_str(&ident_text(v)),
            Kind::Function(v) => {
                out.push_str(&ident_text(v));
                out.push('(');
            }
            Kind::At(v) => {
                out.push('@');
                out.push_str(&ident_text(v));
            }
            Kind::Hash(v, id) => {
                out.push('#');
                out.push_str(&if *id { ident_text(v) } else { v.clone() });
            }
            Kind::String(v) => out.push_str(&quoted_text(v)),
            Kind::Url(v) => {
                out.push_str("url(");
                out.push_str(&quoted_text(v));
                out.push(')');
            }
            Kind::Number(v) => out.push_str(v),
            Kind::Percentage(v) => {
                out.push_str(v);
                out.push('%');
            }
            Kind::Dimension(v, u) => {
                out.push_str(v);
                out.push_str(&ident_text(u));
            }
            Kind::Space => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            Kind::Colon => out.push(':'),
            Kind::Semi => out.push(';'),
            Kind::Comma => out.push(','),
            Kind::Open(c) | Kind::Close(c) | Kind::Delim(c) => out.push(*c),
            Kind::Bad => out.push('\u{fffd}'),
            Kind::Cdo => out.push_str("<!--"),
            Kind::Cdc => out.push_str("-->"),
        }
        previous_word = word;
    }
    out.trim().into()
}
pub fn parse_sheet(source: &str) -> Result<Vec<Rule>> {
    parse_sheet_environment(source, crate::Environment::default())
}
pub fn parse_sheet_environment(source: &str, env: crate::Environment) -> Result<Vec<Rule>> {
    parse_sheet_with_deadline(source, env, None)
}

pub fn parse_sheet_with_deadline(
    source: &str,
    env: crate::Environment,
    deadline: Option<Instant>,
) -> Result<Vec<Rule>> {
    let tokens = tokenize_with_deadline(source, deadline)?;
    let mut sheet = SheetParser {
        source,
        env,
        deadline,
        count: 0,
        out: Vec::new(),
    };
    sheet.rules(&tokens, true, 0)?;
    check_execution_deadline(deadline)?;
    Ok(sheet.out)
}

struct SheetParser<'a> {
    source: &'a str,
    env: crate::Environment,
    deadline: Option<Instant>,
    count: usize,
    out: Vec<Rule>,
}

impl SheetParser<'_> {
    fn rules(&mut self, tokens: &[Token], active: bool, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err("CSS conditional depth limit exceeded".into());
        }
        let mut at = 0;
        while at < tokens.len() {
            if at.is_multiple_of(1024) {
                check_execution_deadline(self.deadline)?;
            }
            if matches!(
                tokens[at].kind,
                Kind::Space | Kind::Semi | Kind::Cdo | Kind::Cdc
            ) {
                at += 1;
                continue;
            }
            let is_at = matches!(tokens[at].kind, Kind::At(_));
            let start = at;
            at += usize::from(is_at);
            let mut block = None;
            while at < tokens.len() {
                if at.is_multiple_of(1024) {
                    check_execution_deadline(self.deadline)?;
                }
                if tokens[at].kind == Kind::Open('{') {
                    block = Some(at);
                    break;
                }
                if is_at && tokens[at].kind == Kind::Semi {
                    at += 1;
                    break;
                }
                if matches!(tokens[at].kind, Kind::Open(_) | Kind::Function(_)) {
                    at = block_end_with_deadline(tokens, at, self.deadline)?.unwrap() + 1;
                } else {
                    at += 1;
                }
            }
            if let Some(open) = block {
                check_execution_deadline(self.deadline)?;
                let end = block_end_with_deadline(tokens, open, self.deadline)?.unwrap();
                self.count += 1;
                if self.count > MAX_RULES {
                    return Err("CSS rule count limit exceeded".into());
                }
                if is_at
                    && matches!(&tokens[start].kind,Kind::At(n) if n.eq_ignore_ascii_case("media"))
                {
                    let condition = serialize(&tokens[start + 1..open]);
                    self.rules(
                        &tokens[open + 1..end],
                        active && self.env.matches(&condition)?,
                        depth + 1,
                    )?;
                } else if !is_at && active {
                    let selector = trim(&tokens[start..open]);
                    let Some((first, last)) = selector.first().zip(selector.last()) else {
                        at = end.saturating_add(1);
                        continue;
                    };
                    self.out.push(Rule {
                        selector: self.source[first.start..last.end].into(),
                        body: tokens[open + 1..end].to_vec(),
                    });
                    if self.out.len() > MAX_RULES {
                        return Err("CSS rule count limit exceeded".into());
                    }
                }
                at = end.saturating_add(1);
            }
        }
        Ok(())
    }
}
