//! Bounded encoding of HTML URLs and scalar forms. Codecs are encoding_rs;
//! selection, accounting and the private DOM boundary are owned by Rook.
use encoding_rs::{CoderResult, Encoding, ISO_2022_JP, UTF_8};
use std::borrow::Cow;

pub(crate) fn canonical(label: &str) -> Result<&'static Encoding, String> {
    Encoding::for_label(label.as_bytes())
        .filter(|enc| enc.name() == label)
        .ok_or_else(|| "invalid canonical document encoding".into())
}
pub(crate) fn element_fallback(
    doc: &rook_dom::Document,
    node: usize,
) -> Result<&'static Encoding, String> {
    let document = canonical(doc.character_encoding())?;
    Ok(doc
        .attr_ns(node, "", "charset")?
        .and_then(|label| Encoding::for_label(label.as_bytes()))
        .unwrap_or(document))
}

pub(crate) fn form_encoding(
    doc: &rook_dom::Document,
    form: usize,
) -> Result<&'static Encoding, String> {
    doc.require_form(form)?;
    let document = canonical(doc.character_encoding())?;
    let selected = doc
        .attr_ns(form, "", "accept-charset")?
        .unwrap_or("")
        .split(['\t', '\n', '\u{c}', '\r', ' '])
        .find_map(|label| Encoding::for_label(label.as_bytes()))
        .unwrap_or(document);
    Ok(selected.output_encoding())
}

pub(crate) fn encode<'a>(
    encoding: &'static Encoding,
    input: &'a str,
    limit: usize,
) -> Result<Cow<'a, [u8]>, String> {
    let encoding = encoding.output_encoding();
    if encoding == UTF_8 || encoding != ISO_2022_JP && input.is_ascii() {
        if input.len() > limit {
            return Err("encoded text byte limit exceeded".into());
        }
        return Ok(Cow::Borrowed(input.as_bytes()));
    }
    let mut encoder = encoding.new_encoder();
    let mut result = Vec::new();
    let mut read = 0;
    loop {
        let mut buffer = [0; 4096];
        let (status, consumed, written, _) =
            encoder.encode_from_utf8(&input[read..], &mut buffer, true);
        if written > limit.saturating_sub(result.len()) {
            return Err("encoded text byte limit exceeded".into());
        }
        result.extend_from_slice(&buffer[..written]);
        read += consumed;
        if status == CoderResult::InputEmpty {
            return Ok(Cow::Owned(result));
        }
        if consumed == 0 && written == 0 {
            return Err("encoding made no progress".into());
        }
    }
}

pub(crate) fn html_url(
    base: &url::Url,
    input: &str,
    encoding: &'static Encoding,
) -> Result<url::Url, String> {
    if encoding.output_encoding() == UTF_8 {
        return base.join(input).map_err(|e| e.to_string());
    }
    let failure = std::cell::RefCell::new(None);
    let result = url::Url::options()
        .base_url(Some(base))
        .encoding_override(Some(&|text| match encode(
            encoding,
            text,
            rook_protocol::MAX_FORM_BODY_BYTES,
        ) {
            Ok(bytes) => Cow::Owned(bytes.into_owned()),
            Err(error) => {
                *failure.borrow_mut() = Some(error);
                Cow::Owned(Vec::new())
            }
        }))
        .parse(input);
    if let Some(error) = failure.into_inner() {
        return Err(error);
    }
    result.map_err(|e| e.to_string())
}

pub(crate) fn urlencoded(
    entries: &[(String, String)],
    encoding: &'static Encoding,
    limit: usize,
) -> Result<String, String> {
    let mut result = String::new();
    const HEX: &[u8] = b"0123456789ABCDEF";
    for (i, (key, value)) in entries.iter().enumerate() {
        for (part, text) in [key, value].into_iter().enumerate() {
            if i != 0 || part != 0 {
                if result.len() == limit {
                    return Err("encoded form byte limit exceeded".into());
                }
                result.push(if part == 0 { '&' } else { '=' });
            }
            for &byte in encode(encoding, text, limit)?.iter() {
                let plain =
                    byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'-' | b'.' | b'_');
                let width = if plain || byte == b' ' { 1 } else { 3 };
                if width > limit.saturating_sub(result.len()) {
                    return Err("encoded form byte limit exceeded".into());
                }
                if plain {
                    result.push(byte as char);
                } else if byte == b' ' {
                    result.push('+');
                } else {
                    result.push('%');
                    result.push(HEX[(byte >> 4) as usize] as char);
                    result.push(HEX[(byte & 15) as usize] as char);
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_html_query_uses_document_encoding_and_explicit_escapes_survive() {
        let base = url::Url::parse("https://example.com/root/").unwrap();
        let url = html_url(&base, "é?p=é%20😀#é", encoding_rs::WINDOWS_1252).unwrap();
        assert_eq!(
            url.as_str(),
            "https://example.com/root/%C3%A9?p=%E9%20&%23128512;#%C3%A9"
        );
        assert_eq!(base.join("?p=é").unwrap().query(), Some("p=%C3%A9"));
        assert_eq!(
            html_url(&base, "?p=é", encoding_rs::UTF_16BE)
                .unwrap()
                .query(),
            Some("p=%C3%A9")
        );
    }
    #[test]
    fn legacy_form_bytes_and_numeric_fallback_are_bounded() {
        let entries = vec![("p".into(), "é 😀".into())];
        assert_eq!(
            urlencoded(&entries, encoding_rs::WINDOWS_1252, 100).unwrap(),
            "p=%E9+%26%23128512%3B"
        );
        assert_eq!(
            urlencoded(&entries, UTF_8, 100).unwrap(),
            "p=%C3%A9+%F0%9F%98%80"
        );
        assert!(urlencoded(&entries, encoding_rs::WINDOWS_1252, 10).is_err());
        assert!(encode(encoding_rs::WINDOWS_1252, &"😀".repeat(8192), 65536).is_err());
        assert_eq!(
            encode(encoding_rs::ISO_2022_JP, "日本", 100)
                .unwrap()
                .as_ref(),
            b"\x1b$BF|K\\\x1b(B"
        );
        assert_eq!(
            encode(encoding_rs::UTF_16LE, "é", 10).unwrap().as_ref(),
            "é".as_bytes()
        );
    }
}
