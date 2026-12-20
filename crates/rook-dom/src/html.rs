use crate::{MAX_DOCUMENT_BYTES, MAX_HTML_BYTES, Result};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub enum Token {
    Start {
        name: String,
        attrs: BTreeMap<String, String>,
        order: Vec<String>,
        void: bool,
        self_closing: bool,
    },
    End(String),
    Text(String),
    Comment(String),
    ProcessingInstruction(String, String),
    Doctype(crate::Doctype),
}

pub struct Parser {
    input: String,
    cursor: usize,
    raw: Option<String>,
    cdata: bool,
    skip_lf: bool,
    emitted_start: usize,
}
impl Parser {
    pub fn new(input: &str) -> Result<Self> {
        Self::with_limit(input, MAX_HTML_BYTES, true)
    }
    pub fn fragment(input: &str) -> Result<Self> {
        Self::with_limit(input, MAX_HTML_BYTES, false)
    }
    /// A decoded document has already consumed its byte BOM at the transport layer.
    pub fn decoded(input: &str) -> Result<Self> {
        Self::with_limit(input, MAX_DOCUMENT_BYTES, false)
    }
    fn with_limit(input: &str, limit: usize, consume_bom: bool) -> Result<Self> {
        if input.len() > limit {
            return Err("HTML byte limit exceeded".into());
        }
        let cursor = if consume_bom && input.starts_with('\u{feff}') {
            3
        } else {
            0
        };
        let input = if input.contains('\r') {
            input.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            input.to_owned()
        };
        Ok(Self {
            input,
            cursor,
            raw: None,
            cdata: false,
            skip_lf: false,
            emitted_start: 0,
        })
    }
    /// Source token bytes after CR preprocessing; native diagnostic/encoding use only.
    pub fn token_source(&self) -> &str {
        &self.input[self.emitted_start..self.cursor]
    }
    pub fn ignore_next_lf(&mut self) {
        self.skip_lf = true;
    }
    pub fn configure_context(&mut self, foreign: bool, keep_raw: bool) {
        self.cdata = foreign;
        if !keep_raw {
            self.raw = None;
        }
    }
    fn token(&mut self) -> Result<Option<Token>> {
        let input = self.input.as_str();
        let bytes = input.as_bytes();
        let len = bytes.len();
        if self.cursor >= len {
            return Ok(None);
        }
        self.emitted_start = self.cursor;
        if let Some(tag) = self.raw.take() {
            let start = self.cursor;
            let end = crate::html_lex::raw_end(input, start, &tag);
            self.cursor = end;
            let value = input[start..end].replace('\0', "\u{fffd}");
            return Ok(Some(Token::Text(
                if matches!(tag.as_str(), "title" | "textarea") {
                    decode(&value)
                } else {
                    value
                },
            )));
        }
        loop {
            self.emitted_start = self.cursor;
            if self.cursor >= len {
                return Ok(None);
            }
            if bytes[self.cursor] != b'<' {
                let start = self.cursor;
                self.cursor += input[start..].find('<').unwrap_or(len - start);
                return Ok(Some(Token::Text(decode(&input[start..self.cursor]))));
            }
            if self.cdata && input[self.cursor..].starts_with("<![CDATA[") {
                let start = self.cursor + 9;
                let end = input[start..].find("]]>").map(|n| start + n).unwrap_or(len);
                self.cursor = (end + 3).min(len);
                return Ok(Some(Token::Text(input[start..end].into())));
            }
            if input[self.cursor..].starts_with("<!--") {
                self.cursor += 4;
                return Ok(Some(Token::Comment(crate::html_lex::comment(
                    input,
                    &mut self.cursor,
                    false,
                ))));
            }
            if input[self.cursor..]
                .get(..9)
                .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"))
            {
                self.cursor += 9;
                return Ok(Some(Token::Doctype(crate::doctype::tokenize(
                    input,
                    &mut self.cursor,
                ))));
            }
            if bytes.get(self.cursor + 1) == Some(&b'?') {
                self.cursor += 2;
                return crate::processing_instruction::tokenize(input, &mut self.cursor);
            }
            if matches!(bytes.get(self.cursor + 1), Some(b'!')) {
                self.cursor += if bytes.get(self.cursor + 1) == Some(&b'!') {
                    2
                } else {
                    1
                };
                return Ok(Some(Token::Comment(crate::html_lex::comment(
                    input,
                    &mut self.cursor,
                    true,
                ))));
            }
            let closing = bytes.get(self.cursor + 1) == Some(&b'/');
            let start = self.cursor + if closing { 2 } else { 1 };
            if closing && bytes.get(start) == Some(&b'>') {
                self.cursor = start + 1;
                continue;
            }
            if closing && start == len {
                self.cursor = len;
                return Ok(Some(Token::Text("</".into())));
            }
            if closing && !bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
                self.cursor = start;
                return Ok(Some(Token::Comment(crate::html_lex::comment(
                    input,
                    &mut self.cursor,
                    true,
                ))));
            }
            if !bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
                self.cursor += 1;
                return Ok(Some(Token::Text("<".into())));
            }
            self.cursor = start;
            let result = crate::html_lex::tag(input, &mut self.cursor, closing)?;
            if let Some(Token::Start { name, .. }) = &result
                && matches!(
                    name.as_str(),
                    "script"
                        | "style"
                        | "title"
                        | "textarea"
                        | "xmp"
                        | "iframe"
                        | "noembed"
                        | "noframes"
                        | "noscript"
                        | "plaintext"
                )
            {
                self.raw = Some(name.clone());
            }
            return Ok(result);
        }
    }
}
impl Iterator for Parser {
    type Item = Result<Token>;
    fn next(&mut self) -> Option<Self::Item> {
        let skip = std::mem::take(&mut self.skip_lf);
        match self.token() {
            Ok(Some(Token::Text(text))) if skip => Some(Ok(Token::Text(
                text.strip_prefix('\n').unwrap_or(&text).into(),
            ))),
            Ok(Some(token)) => Some(Ok(token)),
            Ok(None) => None,
            Err(error) => {
                self.cursor = self.input.len();
                self.raw = None;
                Some(Err(error))
            }
        }
    }
}

pub(crate) fn decode(input: &str) -> String {
    crate::entities::decode(input, false)
}

pub(crate) fn void_element(name: &str) -> bool {
    matches!(
        name,
        "frame"
            | "basefont"
            | "bgsound"
            | "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
