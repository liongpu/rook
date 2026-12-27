//! Extract supported top-level imports without activating arbitrary CSS URLs.
use crate::syntax::{block_end, trim};
use crate::{Kind, Result, Token, tokenize};
pub fn imports(source: &str) -> Result<Vec<String>> {
    let tokens = tokenize(source)?;
    let mut at = 0;
    let mut out = Vec::new();
    while at < tokens.len() {
        if matches!(
            tokens[at].kind,
            Kind::Space | Kind::Cdo | Kind::Cdc | Kind::Semi
        ) {
            at += 1;
            continue;
        }
        let Kind::At(name) = &tokens[at].kind else {
            break;
        };
        let name = name.to_ascii_lowercase();
        if name != "import" && name != "charset" {
            break;
        }
        let start = at + 1;
        at = start;
        while at < tokens.len() && tokens[at].kind != Kind::Semi {
            if matches!(tokens[at].kind, Kind::Open(_) | Kind::Function(_)) {
                at = block_end(&tokens, at)?.unwrap().saturating_add(1);
            } else {
                at += 1;
            }
        }
        if name == "charset" {
            continue;
        }
        let value = trim(&tokens[start..at.min(tokens.len())]);
        let pair = if let Some(Token {
            kind: Kind::String(url) | Kind::Url(url),
            ..
        }) = value.first()
        {
            Some((url, &value[1..]))
        } else if let Some(Token {
            kind: Kind::Function(name),
            ..
        }) = value.first()
            && name.eq_ignore_ascii_case("url")
        {
            let end = block_end(value, 0)?.unwrap();
            if end < value.len() {
                if let [
                    Token {
                        kind: Kind::String(url),
                        ..
                    },
                ] = trim(&value[1..end])
                {
                    Some((url, &value[end + 1..]))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some((url, rest)) = pair {
            let rest = crate::serialize(rest);
            if rest.is_empty()
                || rest.eq_ignore_ascii_case("screen")
                || rest.eq_ignore_ascii_case("all")
            {
                out.push(url.clone());
            }
        }
        if out.len() > crate::MAX_RULES {
            return Err("CSS import count limit exceeded".into());
        }
    }
    Ok(out)
}
