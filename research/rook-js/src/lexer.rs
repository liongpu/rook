use crate::{Error, ErrorKind, MAX_TOKENS};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token {
    Name(String),
    String(String),
    Number(f64),
    Symbol(&'static str),
    End,
}

fn syntax(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Syntax, message)
}

pub(crate) fn lex(source: &str) -> Result<Vec<Token>, Error> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        if tokens.len() >= MAX_TOKENS {
            return Err(Error::new(ErrorKind::Limit, "token limit exceeded"));
        }
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if source[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if source[i..].starts_with("/*") {
            let rest = &source[i + 2..];
            let end = rest
                .find("*/")
                .ok_or_else(|| syntax("unterminated comment"))?;
            i += end + 4;
            continue;
        }
        let ch = bytes[i];
        if ch.is_ascii_alphabetic() || ch == b'_' || ch == b'$' {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$'))
            {
                i += 1;
            }
            tokens.push(Token::Name(source[start..i].to_owned()));
            continue;
        }
        if ch.is_ascii_digit() || (ch == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if bytes.get(i) == Some(&b'.') {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if bytes.get(i).is_some_and(|c| matches!(c, b'e' | b'E')) {
                i += 1;
                if bytes.get(i).is_some_and(|c| matches!(c, b'+' | b'-')) {
                    i += 1;
                }
                let exponent_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i == exponent_start {
                    return Err(syntax("invalid exponent"));
                }
            }
            let value = source[start..i]
                .parse()
                .map_err(|_| syntax("invalid decimal number"))?;
            tokens.push(Token::Number(value));
            continue;
        }
        if ch == b'\'' || ch == b'"' {
            let quote = ch;
            i += 1;
            let mut text = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let current = bytes[i];
                if current == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                if current == b'\n' || current == b'\r' {
                    return Err(syntax("newline in string literal"));
                }
                if current == b'\\' {
                    i += 1;
                    let escaped = *bytes.get(i).ok_or_else(|| syntax("unterminated escape"))?;
                    text.push(match escaped {
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\u{0008}',
                        b'f' => '\u{000c}',
                        b'v' => '\u{000b}',
                        b'\\' => '\\',
                        b'\'' => '\'',
                        b'"' => '"',
                        _ => {
                            return Err(syntax("escape not implemented in this JavaScript subset"));
                        }
                    });
                    i += 1;
                } else {
                    // i is at a UTF-8 boundary: non-ASCII text advances by one scalar.
                    let scalar = source[i..]
                        .chars()
                        .next()
                        .ok_or_else(|| syntax("invalid string"))?;
                    text.push(scalar);
                    i += scalar.len_utf8();
                }
            }
            if !closed {
                return Err(syntax("unterminated string"));
            }
            tokens.push(Token::String(text));
            continue;
        }
        let rest = &source[i..];
        let symbol = ["===", "!==", "<=", ">=", "&&", "||"]
            .into_iter()
            .find(|s| rest.starts_with(s));
        if let Some(symbol) = symbol {
            tokens.push(Token::Symbol(symbol));
            i += symbol.len();
            continue;
        }
        if ["==", "!=", "++", "--", "**", "+=", "-=", "*=", "/=", "%="]
            .iter()
            .any(|s| rest.starts_with(s))
        {
            return Err(syntax("operator not implemented; use the supported subset"));
        }
        let symbol = match ch {
            b'+' => "+",
            b'-' => "-",
            b'*' => "*",
            b'/' => "/",
            b'%' => "%",
            b'<' => "<",
            b'>' => ">",
            b'!' => "!",
            b'=' => "=",
            b'(' => "(",
            b')' => ")",
            b'{' => "{",
            b'}' => "}",
            b';' => ";",
            b',' => ",",
            b'.' => ".",
            _ => return Err(syntax(format!("unsupported token at byte {i}"))),
        };
        tokens.push(Token::Symbol(symbol));
        i += 1;
    }
    tokens.push(Token::End);
    Ok(tokens)
}
