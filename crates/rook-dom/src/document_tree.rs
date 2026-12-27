//! Original outer document insertion phases. Reserved root IDs are attached
//! only when their parser step is reached; they are never reattached after JS.
use crate::{Document, Kind, Mode, NodeId, Result, Token};
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    Body,
    AfterBody,
    AfterHtml,
    Frameset,
    AfterFrameset,
    AfterHtmlFrameset,
}
pub(super) enum Step {
    Consumed(Option<NodeId>),
    Body(Token),
}
fn start(t: &Token) -> &str {
    if let Token::Start { name, .. } = t {
        name
    } else {
        ""
    }
}
fn end(t: &Token) -> &str {
    if let Token::End(name) = t { name } else { "" }
}
fn raw(tag: &str) -> bool {
    matches!(
        tag,
        "title"
            | "style"
            | "script"
            | "noscript"
            | "noframes"
            | "textarea"
            | "xmp"
            | "iframe"
            | "noembed"
            | "plaintext"
    )
}
fn metadata(tag: &str) -> bool {
    matches!(
        tag,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "noframes"
            | "script"
            | "style"
            | "template"
            | "title"
    )
}
impl Document {
    fn merge_root_attrs(&mut self, id: NodeId, t: &Token) -> Result<()> {
        if let Token::Start { attrs, .. } = t {
            for (name, value) in attrs {
                if self.attr_ns(id, "", name)?.is_none() {
                    self.parser_attribute(id, name, value)?;
                }
            }
        }
        Ok(())
    }
    fn root_html(&mut self) -> Result<()> {
        self.append(0, 1)?;
        self.stack = vec![1];
        self.prolog = Phase::BeforeHead;
        Ok(())
    }
    fn root_head(&mut self) -> Result<()> {
        self.append(1, 2)?;
        self.stack = vec![1, 2];
        self.in_head = true;
        self.prolog = Phase::InHead;
        Ok(())
    }
    fn close_head(&mut self) {
        self.stack.retain(|&n| n != 2);
        self.in_head = false;
        self.prolog = Phase::AfterHead;
    }
    fn root_body(&mut self) -> Result<()> {
        self.start_body()?;
        self.stack = vec![1, 3];
        self.prolog = Phase::Body;
        Ok(())
    }
    fn phase_comment(&mut self, parent: NodeId, t: Token) -> Result<Step> {
        let n = match t {
            Token::Comment(s) => self.comment(&s)?,
            Token::ProcessingInstruction(t, d) => self.processing_instruction(&t, &d)?,
            _ => return Ok(Step::Consumed(None)),
        };
        self.append(parent, n)?;
        Ok(Step::Consumed(None))
    }
    fn head_token(&mut self, t: Token, borrowed: bool) -> Result<Step> {
        if borrowed {
            self.stack.push(2);
        }
        // Template start/end must still use the shared table/formatting hooks.
        if start(&t) == "template" || end(&t) == "template" {
            self.parser_borrowed_head = borrowed;
            return Ok(Step::Body(t));
        }
        let result = self.push_body(t);
        if borrowed {
            self.stack.retain(|&n| n != 2);
        }
        Ok(Step::Consumed(result?))
    }
    pub(super) fn document_token(&mut self, mut t: Token) -> Result<Step> {
        // Inner template and foreign algorithms keep their own insertion state.
        if self.parser_in_template() || self.parser_foreign() {
            return Ok(Step::Body(t));
        }
        if self.stack.last().is_some_and(|&n| {
            self.tag(n)
                .is_ok_and(|tag| raw(tag) && (tag != "noscript" || self.scripting_enabled))
        }) {
            return Ok(Step::Consumed(self.push_body(t)?));
        }
        for _ in 0..8 {
            let s = start(&t);
            let e = end(&t);
            match self.prolog {
                Phase::Initial | Phase::BeforeHtml | Phase::BeforeHead => {
                    if let Token::Text(text) = t {
                        let text = text.trim_start_matches(crate::html_lex::space);
                        if text.is_empty() {
                            return Ok(Step::Consumed(None));
                        }
                        t = Token::Text(text.into());
                    }
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _)) {
                        return self.phase_comment(
                            if self.prolog == Phase::BeforeHead {
                                1
                            } else {
                                0
                            },
                            t,
                        );
                    }
                    if let Token::Doctype(d) = t {
                        if self.prolog == Phase::Initial {
                            self.mode = d.mode();
                            let n = self.add(Kind::Doctype(Box::new(d)))?;
                            self.append(0, n)?;
                            self.prolog = Phase::BeforeHtml;
                        }
                        return Ok(Step::Consumed(None));
                    }
                    if self.prolog == Phase::Initial {
                        self.mode = Mode::Quirks;
                        self.prolog = Phase::BeforeHtml;
                        continue;
                    }
                    let s = start(&t);
                    let e = end(&t);
                    if !e.is_empty() && !matches!(e, "head" | "body" | "html" | "br") {
                        return Ok(Step::Consumed(None));
                    }
                    if self.prolog == Phase::BeforeHtml {
                        self.root_html()?;
                        if s == "html" {
                            self.merge_root_attrs(1, &t)?;
                            return Ok(Step::Consumed(None));
                        }
                        continue;
                    }
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    self.root_head()?;
                    if s == "head" {
                        self.merge_root_attrs(2, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                }
                Phase::InHead => {
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Doctype(_)) || s == "head" {
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _)) {
                        return self.phase_comment(*self.stack.last().unwrap(), t);
                    }
                    if let Token::Text(text) = &t {
                        let n = text.len() - text.trim_start_matches(crate::html_lex::space).len();
                        if n != 0 {
                            self.insert_parser_text(&text[..n])?;
                        }
                        if n == text.len() {
                            return Ok(Step::Consumed(None));
                        }
                        t = Token::Text(text[n..].into());
                        self.close_head();
                        continue;
                    }
                    if s == "noscript" && !self.scripting_enabled {
                        self.push_body(t)?;
                        self.prolog = Phase::InHeadNoscript;
                        return Ok(Step::Consumed(None));
                    }
                    if metadata(s) || s == "noscript" || e == "template" {
                        return self.head_token(t, false);
                    }
                    if e == "head" {
                        self.close_head();
                        return Ok(Step::Consumed(None));
                    }
                    if !e.is_empty() && !matches!(e, "body" | "html" | "br") {
                        return Ok(Step::Consumed(None));
                    }
                    self.close_head();
                }
                Phase::InHeadNoscript => {
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if e == "noscript" {
                        self.stack.pop();
                        self.prolog = Phase::InHead;
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Doctype(_))
                        || matches!(s, "head" | "noscript")
                        || (!e.is_empty() && e != "br")
                    {
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _))
                        || matches!(
                            s,
                            "basefont" | "bgsound" | "link" | "meta" | "noframes" | "style"
                        )
                    {
                        return self.head_token(t, false);
                    }
                    if let Token::Text(text) = &t {
                        let n = text.len() - text.trim_start_matches(crate::html_lex::space).len();
                        if n != 0 {
                            self.insert_parser_text(&text[..n])?;
                        }
                        if n == text.len() {
                            return Ok(Step::Consumed(None));
                        }
                        t = Token::Text(text[n..].into());
                    }
                    self.stack.pop();
                    self.prolog = Phase::InHead;
                }
                Phase::AfterHead => {
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Doctype(_)) || s == "head" {
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _)) {
                        return self.phase_comment(*self.stack.last().unwrap(), t);
                    }
                    if let Token::Text(text) = &t {
                        let n = text.len() - text.trim_start_matches(crate::html_lex::space).len();
                        if n != 0 {
                            self.insert_parser_text(&text[..n])?;
                        }
                        if n == text.len() {
                            return Ok(Step::Consumed(None));
                        }
                        t = Token::Text(text[n..].into());
                        self.root_body()?;
                        continue;
                    }
                    if s == "frameset" {
                        self.push_body(t)?;
                        self.prolog = Phase::Frameset;
                        return Ok(Step::Consumed(None));
                    }
                    if metadata(s) {
                        return self.head_token(t, true);
                    }
                    if e == "template" {
                        return Ok(Step::Body(t));
                    }
                    if !e.is_empty() && !matches!(e, "body" | "html" | "br") {
                        return Ok(Step::Consumed(None));
                    }
                    self.root_body()?;
                    if s == "body" {
                        self.frameset_ok = false;
                        self.merge_root_attrs(3, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                }
                Phase::Body => {
                    if s == "frame" {
                        return Ok(Step::Consumed(None));
                    }
                    if s == "frameset" {
                        if self.frameset_ok && self.stack.get(1) == Some(&3) {
                            self.remove(3)?;
                            self.stack = vec![1];
                            self.push_body(t)?;
                            self.prolog = Phase::Frameset;
                        }
                        return Ok(Step::Consumed(None));
                    }
                    if let Token::Text(text) = &t
                        && text
                            .chars()
                            .any(|c| c != '\0' && !crate::html_lex::space(c))
                    {
                        self.frameset_ok = false;
                    }
                    if matches!(
                        s,
                        "pre"
                            | "listing"
                            | "button"
                            | "applet"
                            | "marquee"
                            | "object"
                            | "table"
                            | "area"
                            | "br"
                            | "embed"
                            | "img"
                            | "image"
                            | "keygen"
                            | "wbr"
                            | "hr"
                            | "textarea"
                            | "xmp"
                            | "iframe"
                            | "noembed"
                            | "noscript"
                            | "select"
                            | "math"
                            | "svg"
                    ) || e == "br"
                    {
                        self.frameset_ok = false;
                    }
                    if let Token::Start { name, attrs, .. } = &t
                        && name == "input"
                        && !attrs
                            .iter()
                            .find(|(k, _)| k == "type")
                            .is_some_and(|(_, v)| v.eq_ignore_ascii_case("hidden"))
                    {
                        self.frameset_ok = false;
                    }

                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if s == "body" {
                        if self.stack.get(1) == Some(&3) {
                            self.merge_root_attrs(3, &t)?;
                        }
                        return Ok(Step::Consumed(None));
                    }
                    if s == "head" || matches!(t, Token::Doctype(_)) {
                        return Ok(Step::Consumed(None));
                    }
                    if matches!(e, "body" | "html") && self.parser_scope("body") {
                        self.prolog = if e == "html" {
                            Phase::AfterHtml
                        } else {
                            Phase::AfterBody
                        };
                        return Ok(Step::Consumed(None));
                    }
                    return Ok(Step::Body(t));
                }
                Phase::Frameset | Phase::AfterFrameset | Phase::AfterHtmlFrameset => {
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _)) {
                        return self.phase_comment(
                            if self.prolog == Phase::AfterHtmlFrameset {
                                0
                            } else {
                                *self.stack.last().unwrap()
                            },
                            t,
                        );
                    }
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if let Token::Text(text) = &t {
                        let text = text
                            .chars()
                            .filter(|&c| crate::html_lex::space(c))
                            .collect::<String>();
                        self.insert_parser_text(&text)?;
                        return Ok(Step::Consumed(None));
                    }
                    if s == "noframes" {
                        return self.head_token(t, false);
                    }
                    if self.prolog == Phase::Frameset {
                        if s == "frameset" || s == "frame" {
                            return Ok(Step::Consumed(self.push_body(t)?));
                        }
                        if e == "frameset" && self.stack.len() > 1 {
                            self.stack.pop();
                            if !self
                                .stack
                                .last()
                                .is_some_and(|&n| self.is_html(n, "frameset"))
                            {
                                self.prolog = Phase::AfterFrameset;
                            }
                        }
                    } else if self.prolog == Phase::AfterFrameset && e == "html" {
                        self.prolog = Phase::AfterHtmlFrameset;
                    }
                    return Ok(Step::Consumed(None));
                }
                Phase::AfterBody | Phase::AfterHtml => {
                    if matches!(t, Token::Comment(_) | Token::ProcessingInstruction(_, _)) {
                        return self.phase_comment(
                            if self.prolog == Phase::AfterHtml {
                                0
                            } else {
                                self.stack[0]
                            },
                            t,
                        );
                    }
                    if matches!(t, Token::Doctype(_)) {
                        return Ok(Step::Consumed(None));
                    }
                    if s == "html" {
                        self.merge_root_attrs(1, &t)?;
                        return Ok(Step::Consumed(None));
                    }
                    if e == "html" && self.prolog == Phase::AfterBody {
                        self.prolog = Phase::AfterHtml;
                        return Ok(Step::Consumed(None));
                    }
                    if let Token::Text(text) = &t {
                        let n = text.len() - text.trim_start_matches(crate::html_lex::space).len();
                        if n != 0 {
                            self.push_body(Token::Text(text[..n].into()))?;
                        }
                        if n == text.len() {
                            return Ok(Step::Consumed(None));
                        }
                        t = Token::Text(text[n..].into());
                    }
                    self.prolog = Phase::Body;
                }
            }
        }
        Err("document insertion reprocessing limit exceeded".into())
    }
    pub(super) fn finish_document(&mut self) -> Result<()> {
        if self.prolog == Phase::Initial {
            self.mode = Mode::Quirks;
            self.prolog = Phase::BeforeHtml;
        }
        if self.prolog == Phase::BeforeHtml {
            self.root_html()?;
        }
        if self.prolog == Phase::BeforeHead {
            self.root_head()?;
        }
        // EOF in raw head text leaves its node in the DOM but does not execute it.
        if matches!(self.prolog, Phase::InHead | Phase::InHeadNoscript) {
            self.close_head();
        }
        if self.prolog == Phase::AfterHead {
            self.root_body()?;
        }
        Ok(())
    }
}
