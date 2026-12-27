//! Original bounded tag/comment/raw token scans. Every reconsume changes state;
//! every other transition advances a UTF8 boundary in the bounded input.
use crate::{Result, Token};
pub(super) fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}
fn replacement(c: char) -> char {
    if c == '\0' { '\u{fffd}' } else { c }
}

pub(super) fn tag(input: &str, cursor: &mut usize, closing: bool) -> Result<Option<Token>> {
    // Fast path for the overwhelming majority of tags: lowercase ASCII tag
    // name, and either a simple closing tag `</tag>` or a start tag with
    // ASCII lowercase attribute names and double/single-quoted values that
    // contain no `&` or `\0`. Any unusual syntax falls through to the full
    // state machine below.
    let bytes = input.as_bytes();
    let len = bytes.len();
    let name_start = *cursor;
    let mut pos = name_start;
    while pos < len && matches!(bytes[pos], b'a'..=b'z' | b'0'..=b'9' | b'-') {
        pos += 1;
    }
    if pos > name_start && pos - name_start <= 256 && pos < len {
        let next = bytes[pos];
        if closing && next == b'>' {
            *cursor = pos + 1;
            return Ok(Some(Token::End(input[name_start..pos].to_owned())));
        }
        if !closing && next == b'>' {
            let name = input[name_start..pos].to_owned();
            let void = super::html::void_element(&name);
            *cursor = pos + 1;
            return Ok(Some(Token::Start {
                name,
                attrs: Vec::new(),
                void,
                self_closing: false,
            }));
        }
        if !closing && matches!(next, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
            let mut p = pos;
            let mut attrs: Vec<(String, String)> = Vec::new();
            let mut fast_ok = true;
            let mut slash = false;
            loop {
                while p < len && matches!(bytes[p], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
                    p += 1;
                }
                if p >= len {
                    fast_ok = false;
                    break;
                }
                if bytes[p] == b'>' {
                    p += 1;
                    break;
                }
                if bytes[p] == b'/' && p + 1 < len && bytes[p + 1] == b'>' {
                    slash = true;
                    p += 2;
                    break;
                }
                let kstart = p;
                while p < len && matches!(bytes[p], b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b':')
                {
                    p += 1;
                }
                if p == kstart || p - kstart > 256 || p >= len {
                    fast_ok = false;
                    break;
                }
                let k = &input[kstart..p];
                let v: &str;
                if bytes[p] == b'=' {
                    p += 1;
                    if p >= len || !matches!(bytes[p], b'"' | b'\'') {
                        fast_ok = false;
                        break;
                    }
                    let q = bytes[p];
                    p += 1;
                    let vstart = p;
                    while p < len && bytes[p] != q && bytes[p] != b'&' && bytes[p] != 0 {
                        p += 1;
                    }
                    if p >= len || bytes[p] != q {
                        fast_ok = false;
                        break;
                    }
                    v = &input[vstart..p];
                    p += 1;
                    if p < len
                        && !matches!(
                            bytes[p],
                            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'>' | b'/'
                        )
                    {
                        fast_ok = false;
                        break;
                    }
                } else if matches!(
                    bytes[p],
                    b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'>' | b'/'
                ) {
                    v = "";
                } else {
                    fast_ok = false;
                    break;
                }
                if !attrs.iter().any(|(existing, _)| existing == k) {
                    if attrs.len() >= 128 {
                        return Err("attribute count limit exceeded".into());
                    }
                    attrs.push((k.to_owned(), v.to_owned()));
                }
            }
            if fast_ok {
                let name = input[name_start..pos].to_owned();
                let void = super::html::void_element(&name);
                *cursor = p;
                return Ok(Some(Token::Start {
                    name,
                    attrs,
                    void,
                    self_closing: slash,
                }));
            }
        }
    }

    #[derive(Clone, Copy)]
    enum State {
        Name,
        Before,
        Attr,
        After,
        Value,
        Quoted(char),
        Unquoted,
        AfterValue,
        Slash,
    }
    let mut state = State::Name;
    let mut name = String::new();
    let mut key = String::new();
    let mut value = String::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut slash = false;
    fn commit(
        key: &mut String,
        value: &mut String,
        attrs: &mut Vec<(String, String)>,
    ) -> Result<()> {
        if key.is_empty() {
            return Ok(());
        }
        if !attrs.iter().any(|(existing, _)| existing == key) {
            if attrs.len() >= 128 {
                return Err("attribute count limit exceeded".into());
            }
            attrs.push((std::mem::take(key), crate::entities::decode(value, true)));
        }
        key.clear();
        value.clear();
        Ok(())
    }
    while let Some(c) = input[*cursor..].chars().next() {
        let next = *cursor + c.len_utf8();
        match state {
            State::Name => match c {
                c if space(c) => state = State::Before,
                '/' => state = State::Slash,
                '>' => {
                    *cursor = next;
                    break;
                }
                _ => {
                    name.push(replacement(c).to_ascii_lowercase());
                    if name.len() > 256 {
                        return Err("element name limit exceeded".into());
                    }
                }
            },
            State::Before => match c {
                c if space(c) => {}
                '/' => state = State::Slash,
                '>' => {
                    *cursor = next;
                    break;
                }
                _ => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::Attr;
                    if c == '=' {
                        key.push(c);
                    } else {
                        continue;
                    }
                }
            },
            State::Attr => match c {
                c if space(c) => state = State::After,
                '/' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::Slash
                }
                '>' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    *cursor = next;
                    break;
                }
                '=' => state = State::Value,
                _ => {
                    key.push(replacement(c).to_ascii_lowercase());
                    if key.len() > 256 {
                        return Err("attribute name limit exceeded".into());
                    }
                }
            },
            State::After => match c {
                c if space(c) => {}
                '=' => state = State::Value,
                '/' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::Slash
                }
                '>' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    *cursor = next;
                    break;
                }
                _ => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::Attr;
                    continue;
                }
            },
            State::Value => match c {
                c if space(c) => {}
                '\'' | '"' => state = State::Quoted(c),
                '>' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    *cursor = next;
                    break;
                }
                _ => {
                    state = State::Unquoted;
                    continue;
                }
            },
            State::Quoted(q) => {
                if c == q {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::AfterValue
                } else {
                    value.push(replacement(c))
                }
            }
            State::Unquoted => match c {
                c if space(c) => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    state = State::Before
                }
                '>' => {
                    commit(&mut key, &mut value, &mut attrs)?;
                    *cursor = next;
                    break;
                }
                _ => value.push(replacement(c)),
            },
            State::AfterValue => match c {
                c if space(c) => state = State::Before,
                '/' => state = State::Slash,
                '>' => {
                    *cursor = next;
                    break;
                }
                _ => {
                    state = State::Before;
                    continue;
                }
            },
            State::Slash => {
                if c == '>' {
                    slash = true;
                    *cursor = next;
                    break;
                } else {
                    state = State::Before;
                    continue;
                }
            }
        }
        *cursor = next;
        if *cursor == input.len() {
            return Ok(None);
        }
    }
    // EOF drops an incomplete tag, including its attributes.
    if *cursor == 0 || input.as_bytes().get(*cursor - 1) != Some(&b'>') {
        return Ok(None);
    }
    if closing {
        return Ok(Some(Token::End(name)));
    }
    let void = super::html::void_element(&name);
    Ok(Some(Token::Start {
        name,
        attrs,
        void,
        self_closing: slash,
    }))
}

pub(super) fn comment(input: &str, cursor: &mut usize, bogus: bool) -> String {
    #[derive(Clone, Copy)]
    enum State {
        Start,
        StartDash,
        Data,
        Less,
        Bang,
        BangDash,
        BangDashDash,
        EndDash,
        End,
        EndBang,
        Bogus,
    }
    let mut state = if bogus { State::Bogus } else { State::Start };
    let mut out = String::new();
    while let Some(c) = input[*cursor..].chars().next() {
        let next = *cursor + c.len_utf8();
        match state {
            State::Bogus => {
                if c == '>' {
                    *cursor = next;
                    return out;
                } else {
                    out.push(replacement(c))
                }
            }
            State::Start => match c {
                '-' => state = State::StartDash,
                '>' => {
                    *cursor = next;
                    return out;
                }
                _ => {
                    state = State::Data;
                    continue;
                }
            },
            State::StartDash => match c {
                '-' => state = State::End,
                '>' => {
                    *cursor = next;
                    return out;
                }
                _ => {
                    out.push('-');
                    state = State::Data;
                    continue;
                }
            },
            State::Data => match c {
                '<' => {
                    out.push(c);
                    state = State::Less
                }
                '-' => state = State::EndDash,
                _ => out.push(replacement(c)),
            },
            State::Less => match c {
                '!' => {
                    out.push(c);
                    state = State::Bang
                }
                '<' => out.push(c),
                _ => {
                    state = State::Data;
                    continue;
                }
            },
            State::Bang => {
                if c == '-' {
                    state = State::BangDash
                } else {
                    state = State::Data;
                    continue;
                }
            }
            State::BangDash => {
                if c == '-' {
                    state = State::BangDashDash
                } else {
                    state = State::EndDash;
                    continue;
                }
            }
            State::BangDashDash => {
                state = State::End;
                continue;
            }
            State::EndDash => {
                if c == '-' {
                    state = State::End
                } else {
                    out.push('-');
                    state = State::Data;
                    continue;
                }
            }
            State::End => match c {
                '>' => {
                    *cursor = next;
                    return out;
                }
                '!' => state = State::EndBang,
                '-' => out.push(c),
                _ => {
                    out.push_str("--");
                    state = State::Data;
                    continue;
                }
            },
            State::EndBang => match c {
                '-' => {
                    out.push_str("--!");
                    state = State::EndDash
                }
                '>' => {
                    *cursor = next;
                    return out;
                }
                _ => {
                    out.push_str("--!");
                    state = State::Data;
                    continue;
                }
            },
        }
        *cursor = next;
    }
    out
}
fn delimiter(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'/' | b'>')
}
fn end_at(input: &[u8], at: usize, tag: &str) -> bool {
    let end = at + 2 + tag.len();
    input.get(at..at + 2) == Some(b"</")
        && input
            .get(at + 2..end)
            .is_some_and(|s| s.eq_ignore_ascii_case(tag.as_bytes()))
        && input.get(end).is_some_and(|&c| delimiter(c))
}
pub(super) fn raw_end(input: &str, start: usize, tag: &str) -> usize {
    if tag == "plaintext" {
        return input.len();
    }
    if tag != "script" {
        let mut at = start;
        while let Some(n) = input[at..].find('<') {
            at += n;
            if end_at(input.as_bytes(), at, tag) {
                return at;
            }
            at += 1;
        }
        return input.len();
    }
    #[derive(Clone, Copy)]
    enum State {
        Data,
        Escape,
        EscapeDash,
        Escaped,
        Dash,
        DashDash,
        Double,
        DoubleDash,
        DoubleDashDash,
    }
    let bytes = input.as_bytes();
    let mut at = start;
    let mut state = State::Data;
    while at < bytes.len() {
        let c = bytes[at];
        match state {
            State::Data => {
                if c == b'<' && end_at(bytes, at, tag) {
                    return at;
                }
                if bytes.get(at..at + 2) == Some(b"<!") {
                    at += 2;
                    state = State::Escape;
                    continue;
                }
            }
            State::Escape => {
                if c == b'-' {
                    state = State::EscapeDash
                } else {
                    state = State::Data;
                    continue;
                }
            }
            State::EscapeDash => {
                if c == b'-' {
                    state = State::Escaped
                } else {
                    state = State::Data;
                    continue;
                }
            }
            State::Escaped | State::Dash | State::DashDash => {
                if c == b'<' {
                    if end_at(bytes, at, tag) {
                        return at;
                    }
                    let start = at + 1;
                    let mut end = start;
                    while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                        end += 1;
                    }
                    state = if end > start
                        && bytes[start..end].eq_ignore_ascii_case(b"script")
                        && bytes.get(end).is_some_and(|&c| delimiter(c))
                    {
                        State::Double
                    } else {
                        State::Escaped
                    };
                    at = end;
                    continue;
                }
                state = match c {
                    b'-' => {
                        if matches!(state, State::Escaped) {
                            State::Dash
                        } else {
                            State::DashDash
                        }
                    }
                    b'>' if matches!(state, State::DashDash) => State::Data,
                    _ => State::Escaped,
                };
            }
            State::Double | State::DoubleDash | State::DoubleDashDash => {
                if bytes.get(at..at + 2) == Some(b"</") {
                    let start = at + 2;
                    let mut end = start;
                    while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                        end += 1;
                    }
                    state = if bytes[start..end].eq_ignore_ascii_case(b"script")
                        && bytes.get(end).is_some_and(|&c| delimiter(c))
                    {
                        State::Escaped
                    } else {
                        State::Double
                    };
                    at = end;
                    continue;
                }
                state = match c {
                    b'-' => {
                        if matches!(state, State::Double) {
                            State::DoubleDash
                        } else {
                            State::DoubleDashDash
                        }
                    }
                    b'>' if matches!(state, State::DoubleDashDash) => State::Data,
                    _ => State::Double,
                };
            }
        }
        at += 1;
    }
    input.len()
}
