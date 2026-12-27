//! Native PI strings are inert in an HTML document; no stylesheet/DTD IO.
use crate::{Document, Kind, NodeId, Result, Token};
pub(super) fn tokenize(input: &str, cursor: &mut usize) -> Result<Option<Token>> {
    let begin = *cursor;
    let mut target = String::new();
    loop {
        let Some(c) = input[*cursor..].chars().next() else {
            return Ok(None);
        };
        if (target.is_empty() && (c.is_ascii_alphabetic() || c == '_'))
            || (!target.is_empty() && (c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
        {
            target.push(c);
            *cursor += c.len_utf8();
            if target.len() > 256 {
                return Err("processing instruction target limit exceeded".into());
            }
            continue;
        }
        if target.is_empty()
            || !(crate::html_lex::space(c) || matches!(c, '?' | '>'))
            || target.eq_ignore_ascii_case("xml")
            || target.eq_ignore_ascii_case("xml-stylesheet")
        {
            let mut data = String::from("?");
            data.push_str(&input[begin..*cursor]);
            data.push_str(&crate::html_lex::comment(input, cursor, true));
            return Ok(Some(Token::Comment(data)));
        }
        break;
    }
    while input[*cursor..]
        .chars()
        .next()
        .is_some_and(crate::html_lex::space)
    {
        *cursor += 1;
    }
    let mut data = String::new();
    let mut question = false;
    while let Some(c) = input[*cursor..].chars().next() {
        *cursor += c.len_utf8();
        if c == '>' {
            return Ok(Some(Token::ProcessingInstruction(target, data)));
        }
        if question {
            data.push('?');
            question = false;
        }
        if c == '?' {
            question = true;
        } else {
            data.push(c);
        }
    }
    Ok(None)
}
fn xml_start(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(c, ':' | '_')
        || matches!(c as u32,0xc0..=0xd6|0xd8..=0xf6|0xf8..=0x2ff|0x370..=0x37d|0x37f..=0x1fff|0x200c..=0x200d|0x2070..=0x218f|0x2c00..=0x2fef|0x3001..=0xd7ff|0xf900..=0xfdcf|0xfdf0..=0xfffd|0x10000..=0xeffff)
}
impl Document {
    pub fn processing_instruction(&mut self, target: &str, data: &str) -> Result<NodeId> {
        if target.len() > 256 {
            return Err("processing instruction target limit exceeded".into());
        }
        if !target.chars().next().is_some_and(xml_start)
            || !target.chars().all(|c| {
                xml_start(c)
                    || c.is_ascii_digit()
                    || matches!(c,'-'|'.'|'\u{b7}'|'\u{300}'..='\u{36f}'|'\u{203f}'..='\u{2040}')
            })
            || data.contains("?>")
        {
            return Err("InvalidCharacterError: invalid processing instruction".into());
        }
        self.add(Kind::ProcessingInstruction(Box::new((
            target.into(),
            data.into(),
        ))))
    }
}
