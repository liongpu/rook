//! Original bounded DOCTYPE tokenizer and document-mode selection. Identifiers
//! are inert strings; they never resolve an external subset or create IO work.
use crate::{Document, Kind, NodeId, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doctype {
    pub name: String,
    pub public_id: Option<String>,
    pub system_id: Option<String>,
    pub force_quirks: bool,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    NoQuirks,
    Quirks,
    LimitedQuirks,
}
fn space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')
}

// The caller already matched <!DOCTYPE. Every transition consumes a character
// or changes state; the single bounded source supplies the allocation bound.
pub(super) fn tokenize(input: &str, cursor: &mut usize) -> Doctype {
    #[derive(Clone, Copy)]
    enum State {
        NameStart,
        Name,
        AfterName,
        PublicStart,
        Public(char),
        AfterPublic,
        SystemStart,
        System(char),
        AfterSystem,
        Bogus,
    }
    let mut state = State::NameStart;
    let mut out = Doctype::default();
    loop {
        let ch = input[*cursor..].chars().next();
        if ch.is_none() {
            // Bogus DOCTYPE keeps its already chosen force flag, including the
            // special garbage-after-system-ID case. All other EOF states force.
            if !matches!(state, State::Bogus) {
                out.force_quirks = true;
            }
            return out;
        }
        let c = ch.unwrap();
        let next = *cursor + c.len_utf8();
        match state {
            State::NameStart => match c {
                c if space(c) => {}
                '>' => {
                    out.force_quirks = true;
                    *cursor = next;
                    return out;
                }
                _ => {
                    out.name.push(if c == '\0' {
                        '\u{fffd}'
                    } else {
                        c.to_ascii_lowercase()
                    });
                    state = State::Name;
                }
            },
            State::Name => match c {
                c if space(c) => state = State::AfterName,
                '>' => {
                    *cursor = next;
                    return out;
                }
                _ => out.name.push(if c == '\0' {
                    '\u{fffd}'
                } else {
                    c.to_ascii_lowercase()
                }),
            },
            State::AfterName => {
                if c == '>' {
                    *cursor = next;
                    return out;
                }
                if !space(c) {
                    if let Some(keyword) = input.get(*cursor..*cursor + 6)
                        && (keyword.eq_ignore_ascii_case("PUBLIC")
                            || keyword.eq_ignore_ascii_case("SYSTEM"))
                    {
                        state = if keyword.eq_ignore_ascii_case("PUBLIC") {
                            State::PublicStart
                        } else {
                            State::SystemStart
                        };
                        *cursor += 6;
                        continue;
                    }
                    out.force_quirks = true;
                    state = State::Bogus;
                    continue;
                }
            }
            State::PublicStart | State::SystemStart => {
                if matches!(c, '\'' | '"') {
                    if matches!(state, State::PublicStart) {
                        out.public_id = Some(String::new());
                        state = State::Public(c);
                    } else {
                        out.system_id = Some(String::new());
                        state = State::System(c);
                    }
                } else if c == '>' {
                    out.force_quirks = true;
                    *cursor = next;
                    return out;
                } else if !space(c) {
                    out.force_quirks = true;
                    state = State::Bogus;
                    continue;
                }
            }
            State::Public(quote) | State::System(quote) => {
                if c == quote {
                    state = if matches!(state, State::Public(_)) {
                        State::AfterPublic
                    } else {
                        State::AfterSystem
                    };
                } else if c == '>' {
                    out.force_quirks = true;
                    *cursor = next;
                    return out;
                } else {
                    let value = if matches!(state, State::Public(_)) {
                        out.public_id.as_mut().unwrap()
                    } else {
                        out.system_id.as_mut().unwrap()
                    };
                    value.push(if c == '\0' { '\u{fffd}' } else { c });
                }
            }
            State::AfterPublic => {
                if c == '>' {
                    *cursor = next;
                    return out;
                }
                if matches!(c, '\'' | '"') {
                    out.system_id = Some(String::new());
                    state = State::System(c);
                } else if !space(c) {
                    out.force_quirks = true;
                    state = State::Bogus;
                    continue;
                }
            }
            State::AfterSystem => {
                if c == '>' {
                    *cursor = next;
                    return out;
                }
                if !space(c) {
                    state = State::Bogus;
                    continue;
                }
            }
            State::Bogus => {
                if c == '>' {
                    *cursor = next;
                    return out;
                }
            }
        }
        *cursor = next;
    }
}

// ASCII-insensitive legacy identifiers from the HTML initial-insertion rules.
// These are format identifiers, not a DTD parser or network allowlist.
const QUIRKS_PREFIXES: &[&str] = &[
    "+//Silmaril//dtd html Pro v0r11 19970101//",
    "-//AS//DTD HTML 3.0 asWedit + extensions//",
    "-//AdvaSoft Ltd//DTD HTML 3.0 asWedit + extensions//",
    "-//IETF//DTD HTML 2.0 Level 1//",
    "-//IETF//DTD HTML 2.0 Level 2//",
    "-//IETF//DTD HTML 2.0 Strict Level 1//",
    "-//IETF//DTD HTML 2.0 Strict Level 2//",
    "-//IETF//DTD HTML 2.0 Strict//",
    "-//IETF//DTD HTML 2.0//",
    "-//IETF//DTD HTML 2.1E//",
    "-//IETF//DTD HTML 3.0//",
    "-//IETF//DTD HTML 3.2 Final//",
    "-//IETF//DTD HTML 3.2//",
    "-//IETF//DTD HTML 3//",
    "-//IETF//DTD HTML Level 0//",
    "-//IETF//DTD HTML Level 1//",
    "-//IETF//DTD HTML Level 2//",
    "-//IETF//DTD HTML Level 3//",
    "-//IETF//DTD HTML Strict Level 0//",
    "-//IETF//DTD HTML Strict Level 1//",
    "-//IETF//DTD HTML Strict Level 2//",
    "-//IETF//DTD HTML Strict Level 3//",
    "-//IETF//DTD HTML Strict//",
    "-//IETF//DTD HTML//",
    "-//Metrius//DTD Metrius Presentational//",
    "-//Microsoft//DTD Internet Explorer 2.0 HTML Strict//",
    "-//Microsoft//DTD Internet Explorer 2.0 HTML//",
    "-//Microsoft//DTD Internet Explorer 2.0 Tables//",
    "-//Microsoft//DTD Internet Explorer 3.0 HTML Strict//",
    "-//Microsoft//DTD Internet Explorer 3.0 HTML//",
    "-//Microsoft//DTD Internet Explorer 3.0 Tables//",
    "-//Netscape Comm. Corp.//DTD HTML//",
    "-//Netscape Comm. Corp.//DTD Strict HTML//",
    "-//O'Reilly and Associates//DTD HTML 2.0//",
    "-//O'Reilly and Associates//DTD HTML Extended 1.0//",
    "-//O'Reilly and Associates//DTD HTML Extended Relaxed 1.0//",
    "-//SQ//DTD HTML 2.0 HoTMetaL + extensions//",
    "-//SoftQuad Software//DTD HoTMetaL PRO 6.0::19990601::extensions to HTML 4.0//",
    "-//SoftQuad//DTD HoTMetaL PRO 4.0::19971010::extensions to HTML 4.0//",
    "-//Spyglass//DTD HTML 2.0 Extended//",
    "-//Sun Microsystems Corp.//DTD HotJava HTML//",
    "-//Sun Microsystems Corp.//DTD HotJava Strict HTML//",
    "-//W3C//DTD HTML 3 1995-03-24//",
    "-//W3C//DTD HTML 3.2 Draft//",
    "-//W3C//DTD HTML 3.2 Final//",
    "-//W3C//DTD HTML 3.2//",
    "-//W3C//DTD HTML 3.2S Draft//",
    "-//W3C//DTD HTML 4.0 Frameset//",
    "-//W3C//DTD HTML 4.0 Transitional//",
    "-//W3C//DTD HTML Experimental 19960712//",
    "-//W3C//DTD HTML Experimental 970421//",
    "-//W3C//DTD W3 HTML//",
    "-//W3O//DTD W3 HTML 3.0//",
    "-//WebTechs//DTD Mozilla HTML 2.0//",
    "-//WebTechs//DTD Mozilla HTML//",
];
impl Doctype {
    pub fn mode(&self) -> Mode {
        let public = self.public_id.as_deref().unwrap_or("").to_ascii_lowercase();
        let system = self.system_id.as_deref().unwrap_or("");
        let html4 = [
            "-//w3c//dtd html 4.01 frameset//",
            "-//w3c//dtd html 4.01 transitional//",
        ]
        .iter()
        .any(|p| public.starts_with(p));
        if self.force_quirks
            || self.name != "html"
            || [
                "-//W3O//DTD W3 HTML Strict 3.0//EN//",
                "-/W3C/DTD HTML 4.0 Transitional/EN",
                "HTML",
            ]
            .iter()
            .any(|s| public.eq_ignore_ascii_case(s))
            || system
                .eq_ignore_ascii_case("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
            || QUIRKS_PREFIXES.iter().any(|s| {
                public
                    .get(..s.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(s))
            })
            || (html4 && system.is_empty())
        {
            Mode::Quirks
        } else if html4
            || [
                "-//w3c//dtd xhtml 1.0 frameset//",
                "-//w3c//dtd xhtml 1.0 transitional//",
            ]
            .iter()
            .any(|s| public.starts_with(s))
        {
            Mode::LimitedQuirks
        } else {
            Mode::NoQuirks
        }
    }
}
impl Document {
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn compat_mode(&self) -> &'static str {
        if self.mode == Mode::Quirks {
            "BackCompat"
        } else {
            "CSS1Compat"
        }
    }
    pub fn doctype(&self) -> Option<NodeId> {
        self.nodes[0]
            .children
            .iter()
            .copied()
            .find(|&n| matches!(self.nodes[n].kind, Kind::Doctype(_)))
    }
    pub fn doctype_data(&self, id: NodeId) -> Result<&Doctype> {
        match &self.node(id)?.kind {
            Kind::Doctype(d) => Ok(d),
            _ => Err("node is not a DocumentType".into()),
        }
    }
    pub fn create_doctype(&mut self, name: &str, public: &str, system: &str) -> Result<NodeId> {
        if name.chars().any(|c| space(c) || matches!(c, '\0' | '>')) {
            return Err("InvalidCharacterError: invalid doctype name".into());
        }
        self.add(Kind::Doctype(Box::new(Doctype {
            name: name.into(),
            public_id: Some(public.into()),
            system_id: Some(system.into()),
            force_quirks: false,
        })))
    }
}
