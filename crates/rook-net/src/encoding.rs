//! Bounded original document charset selection. Codec tables/algorithms are encoding_rs.
//! Selection finishes on buffered bytes before page execution, with no refetch/IO.
use super::Result;
use encoding_rs::{CoderResult, Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED};
use rook_dom::{Document, Parser, Token};
use std::borrow::Cow;
const LIMIT: usize = rook_dom::MAX_DOCUMENT_BYTES;
#[derive(Debug)]
pub(super) struct Decoded {
    pub text: String,
    pub encoding: &'static str,
    pub malformed: bool,
}
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 12)
}
fn lower(v: &[u8]) -> Vec<u8> {
    v.iter().map(u8::to_ascii_lowercase).collect()
}
fn is(enc: &'static Encoding, other: &'static Encoding) -> bool {
    std::ptr::eq(enc, other)
}
fn normalize_meta(enc: &'static Encoding) -> &'static Encoding {
    if is(enc, UTF_16LE) || is(enc, UTF_16BE) {
        UTF_8
    } else if is(enc, X_USER_DEFINED) {
        WINDOWS_1252
    } else {
        enc
    }
}
/// MIME parameter parsing: first valid name/value pair wins. An empty
/// unquoted value is discarded; an empty quoted value is retained.
fn transport_charset(input: &str) -> Option<&'static Encoding> {
    let bytes = input.as_bytes();
    let mut i = bytes.iter().position(|&c| c == b';')? + 1;
    while i < bytes.len() {
        while bytes
            .get(i)
            .is_some_and(|&c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
        {
            i += 1;
        }
        let start = i;
        while bytes.get(i).is_some_and(|&c| c != b'=' && c != b';') {
            i += 1;
        }
        let name = &bytes[start..i];
        if bytes.get(i) != Some(&b'=') {
            i += 1;
            continue;
        }
        i += 1;
        let mut value = Vec::new();
        if bytes.get(i) == Some(&b'"') {
            i += 1;
            while let Some(&c) = bytes.get(i) {
                i += 1;
                if c == b'"' {
                    break;
                }
                if c == b'\\' {
                    if let Some(&next) = bytes.get(i) {
                        value.push(next);
                        i += 1;
                    } else {
                        value.push(b'\\');
                    }
                } else {
                    value.push(c);
                }
            }
            while bytes.get(i).is_some_and(|&c| c != b';') {
                i += 1;
            }
        } else {
            let start = i;
            while bytes.get(i).is_some_and(|&c| c != b';') {
                i += 1;
            }
            value.extend_from_slice(&bytes[start..i]);
            while value
                .last()
                .is_some_and(|&c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
            {
                value.pop();
            }
            if value.is_empty() {
                i += 1;
                continue;
            }
        }
        if name.eq_ignore_ascii_case(b"charset")
            && value
                .iter()
                .all(|&c| c == 9 || (32..=126).contains(&c) || c >= 128)
        {
            return Encoding::for_label(&value);
        }
        i += 1;
    }
    None
}
/// HTML's content-attribute charset extraction, not MIME parameter parsing.
fn content_label(value: &[u8]) -> Option<&[u8]> {
    let mut i = 0;
    loop {
        let at = value[i..]
            .windows(7)
            .position(|s| s.eq_ignore_ascii_case(b"charset"))?
            + i;
        i = at + 7;
        while value.get(i).is_some_and(|&c| space(c)) {
            i += 1;
        }
        if value.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while value.get(i).is_some_and(|&c| space(c)) {
            i += 1;
        }
        let start = i;
        if let Some(&q @ (b'\'' | b'"')) = value.get(i) {
            i += 1;
            let end = value[i..].iter().position(|&b| b == q)? + i;
            return Some(&value[i..end]);
        }
        while value.get(i).is_some_and(|&c| !space(c) && c != b';') {
            i += 1;
        }
        return Some(&value[start..i]);
    }
}
fn from_attrs(attrs: &[(Vec<u8>, Vec<u8>)]) -> Option<&'static Encoding> {
    let mut label = None;
    let mut need = None;
    let mut pragma = false;
    for (name, value) in attrs {
        match name.as_slice() {
            b"http-equiv" => pragma = value.eq_ignore_ascii_case(b"content-type"),
            b"content" if need.is_none() => {
                if let Some(found) = content_label(value).and_then(Encoding::for_label) {
                    label = Some(found);
                    need = Some(true);
                }
            }
            b"charset" => {
                label = Encoding::for_label(value);
                need = Some(false);
            }
            _ => {}
        }
    }
    if need.is_none() || need == Some(true) && !pragma {
        return None;
    }
    label.map(normalize_meta)
}
/// Raw prescan attributes do not resolve character references. Token source is bounded1KiB.
fn raw_attrs(source: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
    let s = source.as_bytes();
    let mut i = 1;
    while s
        .get(i)
        .is_some_and(|&c| !space(c) && c != b'/' && c != b'>')
    {
        i += 1;
    }
    let mut attrs = Vec::new();
    while i < s.len() {
        while s.get(i).is_some_and(|&c| space(c) || c == b'/') {
            i += 1;
        }
        if s.get(i).is_none_or(|&c| c == b'>') {
            break;
        }
        let start = i;
        while s
            .get(i)
            .is_some_and(|&c| !space(c) && c != b'/' && c != b'>' && (c != b'=' || i == start))
        {
            i += 1;
        }
        let name = lower(&s[start..i]);
        while s.get(i).is_some_and(|&c| space(c)) {
            i += 1;
        }
        let mut value = Vec::new();
        if s.get(i) == Some(&b'=') {
            i += 1;
            while s.get(i).is_some_and(|&c| space(c)) {
                i += 1;
            }
            if let Some(&q @ (b'\'' | b'"')) = s.get(i) {
                i += 1;
                let start = i;
                while s.get(i).is_some_and(|&c| c != q) {
                    i += 1;
                }
                value = lower(&s[start..i]);
                if i < s.len() {
                    i += 1;
                }
            } else {
                let start = i;
                while s.get(i).is_some_and(|&c| !space(c) && c != b'>') {
                    i += 1;
                }
                value = lower(&s[start..i]);
            }
        }
        if !attrs.iter().any(|(n, _)| n == &name) {
            attrs.push((name, value));
        }
    }
    attrs
}
fn head_ancestor(doc: &Document, mut id: usize) -> bool {
    for _ in 0..rook_dom::MAX_DEPTH {
        if id == 2 {
            return true;
        }
        match doc.node(id).ok().and_then(|n| n.parent) {
            Some(p) => id = p,
            None => return false,
        }
    }
    false
}
/// Existing tokenizer/tree state supplies raw/script/template/namespace boundaries.
fn scan(input: &str, scripting: bool, early: bool) -> Result<Option<&'static Encoding>> {
    // The bounded byte preflight treats noscript as markup regardless of the
    // page execution setting, matching early browser charset discovery. The
    // later decoded tree and the actual page use the fixed session flag.
    let mut doc = Document::with_scripting(!early && scripting);
    let mut parser = Parser::decoded(input)?;
    while let Some(token) = parser.next() {
        let token = token?;
        let start = if let Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        let attrs = if start.as_deref() == Some("meta") {
            if early {
                Some(raw_attrs(parser.token_source()))
            } else if let Token::Start { attrs, order, .. } = &token {
                Some(
                    order
                        .iter()
                        .map(|k| (k.as_bytes().to_vec(), attrs[k].as_bytes().to_vec()))
                        .collect(),
                )
            } else {
                None
            }
        } else {
            None
        };
        let before = doc.len();
        doc.push(token)?;
        if let Some(attrs) = attrs {
            let accepted = (before..doc.len())
                .any(|id| doc.is_html(id, "meta") && (early || head_ancestor(&doc, id)));
            if accepted && let Some(enc) = from_attrs(&attrs) {
                return Ok(Some(enc));
            }
        }
        doc.configure_parser(&mut parser, start.as_deref());
    }
    Ok(None)
}
fn xml(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.starts_with(b"<\0?\0x\0") {
        return Some(UTF_16LE);
    }
    if bytes.starts_with(b"\0<\0?\0x") {
        return Some(UTF_16BE);
    }
    if !bytes.starts_with(b"<?xml") {
        return None;
    }
    let end = bytes.iter().position(|&c| c == b'>')?;
    let at = bytes[..end].windows(8).position(|s| s == b"encoding")?;
    let mut i = at + 8;
    while bytes.get(i).is_some_and(|&c| c <= 32) {
        i += 1;
    }
    if bytes.get(i) != Some(&b'=') {
        return None;
    }
    i += 1;
    while bytes.get(i).is_some_and(|&c| c <= 32) {
        i += 1;
    }
    let q = *bytes.get(i)?;
    if !matches!(q, b'\'' | b'"') {
        return None;
    }
    i += 1;
    let end = bytes[i..end].iter().position(|&c| c == q)? + i;
    let label = &bytes[i..end];
    if label.iter().any(|&c| c <= 32) {
        return None;
    }
    Encoding::for_label(label).map(|enc| {
        if is(enc, UTF_16LE) || is(enc, UTF_16BE) {
            UTF_8
        } else {
            enc
        }
    })
}
fn decode<'a>(bytes: &'a [u8], encoding: &'static Encoding) -> Result<(Cow<'a, str>, bool)> {
    decode_bounded(bytes, encoding, LIMIT, "decoded document limit exceeded")
}
fn decode_bounded<'a>(
    bytes: &'a [u8],
    encoding: &'static Encoding,
    limit: usize,
    limit_error: &'static str,
) -> Result<(Cow<'a, str>, bool)> {
    if bytes.len() > limit {
        return Err(limit_error.into());
    }
    if encoding.is_ascii_compatible() && bytes.is_ascii() && !is(encoding, encoding_rs::ISO_2022_JP)
    {
        return Ok((
            Cow::Borrowed(std::str::from_utf8(bytes).map_err(|_| "ASCII validation changed")?),
            false,
        ));
    }
    if is(encoding, UTF_8)
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return Ok((Cow::Borrowed(text), false));
    }
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut out = String::with_capacity(bytes.len().min(4096));
    let mut at = 0;
    let mut malformed = false;
    loop {
        let mut chunk = [0u8; 4096];
        let (result, read, written, errors) =
            decoder.decode_to_utf8(&bytes[at..], &mut chunk, true);
        at += read;
        malformed |= errors;
        if out.len().saturating_add(written) > limit {
            return Err(limit_error.into());
        }
        out.push_str(
            std::str::from_utf8(&chunk[..written]).map_err(|_| "decoder emitted invalid UTF-8")?,
        );
        if result == CoderResult::InputEmpty {
            return Ok((Cow::Owned(out), malformed));
        }
        if read == 0 && written == 0 {
            return Err("document decoder made no progress".into());
        }
    }
}
pub(super) fn canonical(label: &str) -> Result<&'static Encoding> {
    Encoding::for_label(label.as_bytes())
        .filter(|e| e.name() == label)
        .ok_or_else(|| "invalid canonical resource encoding".into())
}
fn css_declaration(bytes: &[u8]) -> Option<&'static Encoding> {
    let prefix = &bytes[..bytes.len().min(1024)];
    let value = prefix.strip_prefix(b"@charset \"")?;
    let end = value.iter().position(|&b| b == b'"')?;
    if value.get(end + 1) != Some(&b';') || !value[..end].is_ascii() {
        return None;
    }
    Encoding::for_label(&value[..end]).map(|encoding| {
        if is(encoding, UTF_16LE) || is(encoding, UTF_16BE) {
            UTF_8
        } else {
            encoding
        }
    })
}
pub(super) fn resource(
    mut bytes: Vec<u8>,
    mime: &str,
    fallback: Option<&str>,
    stylesheet: bool,
    module: bool,
) -> Result<Decoded> {
    let limit = if stylesheet {
        rook_protocol::MAX_SOURCE_BYTES
    } else {
        rook_protocol::MAX_SCRIPT_RESOURCE_BYTES
    };
    if bytes.len() > limit {
        return Err("encoded resource limit exceeded".into());
    }
    let fallback = match fallback {
        Some(label) => canonical(label)?,
        None => UTF_8,
    };
    let (encoding, bom) = if module {
        (
            UTF_8,
            if bytes.starts_with(b"\xef\xbb\xbf") {
                3
            } else {
                0
            },
        )
    } else if let Some(bom) = Encoding::for_bom(&bytes) {
        bom
    } else {
        (
            transport_charset(mime)
                .or_else(|| stylesheet.then(|| css_declaration(&bytes)).flatten())
                .unwrap_or(fallback),
            0,
        )
    };
    let (text, malformed) = decode_bounded(
        &bytes[bom..],
        encoding,
        limit,
        "decoded resource limit exceeded",
    )?;
    let text = match text {
        Cow::Owned(text) => text,
        Cow::Borrowed(_) => {
            if bom != 0 {
                bytes.drain(..bom);
            }
            String::from_utf8(bytes).map_err(|_| "validated resource UTF-8 changed")?
        }
    };
    Ok(Decoded {
        text,
        encoding: encoding.name(),
        malformed,
    })
}
pub(super) fn document(mut bytes: Vec<u8>, mime: &str, scripting: bool) -> Result<Decoded> {
    if bytes.len() > LIMIT {
        return Err("encoded document limit exceeded".into());
    }
    let html = mime.split(';').next().unwrap_or("").trim() == "text/html";
    let (mut encoding, bom) = Encoding::for_bom(&bytes).unwrap_or((WINDOWS_1252, 0));
    let certain = bom != 0 || transport_charset(mime).is_some();
    if bom == 0 {
        if let Some(header) = transport_charset(mime) {
            encoding = header;
        } else if html {
            let prefix = &bytes[..bytes.len().min(1024)];
            let mapped = prefix.iter().map(|&b| char::from(b)).collect::<String>();
            encoding = scan(&mapped, scripting, true)?
                .or_else(|| xml(prefix))
                .unwrap_or(WINDOWS_1252);
        } else if mime.starts_with("application/json") {
            encoding = UTF_8;
        }
    }
    let (mut text, mut malformed) = decode(&bytes[bom..], encoding)?;
    if html
        && !certain
        && !is(encoding, UTF_16LE)
        && !is(encoding, UTF_16BE)
        && bytes.windows(5).any(|s| s.eq_ignore_ascii_case(b"<meta"))
        && let Some(actual) = scan(&text, scripting, false)?
        && !is(actual, encoding)
    {
        encoding = actual;
        (text, malformed) = decode(&bytes[bom..], encoding)?;
    }
    let text = match text {
        Cow::Owned(text) => text,
        Cow::Borrowed(_) => {
            if bom != 0 {
                bytes.drain(..bom);
            }
            String::from_utf8(bytes).map_err(|_| "validated UTF-8 document changed")?
        }
    };
    Ok(Decoded {
        text,
        encoding: encoding.name(),
        malformed,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classic_resources_select_bom_then_header_then_prepared_fallback() {
        let raw = b"globalThis.x='\xe6'".to_vec();
        let fallback = resource(
            raw.clone(),
            "text/javascript",
            Some("windows-1251"),
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            (fallback.encoding, fallback.text.as_str()),
            ("windows-1251", "globalThis.x='ж'")
        );
        assert_eq!(
            resource(
                raw,
                "text/javascript;charset=windows-1252",
                Some("windows-1251"),
                false,
                false
            )
            .unwrap()
            .text,
            "globalThis.x='æ'"
        );
        let bom = resource(
            b"\xef\xbb\xbfglobalThis.x='\xc3\xa9'".to_vec(),
            "text/javascript;charset=windows-1251",
            Some("windows-1252"),
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            (bom.encoding, bom.text.as_str()),
            ("UTF-8", "globalThis.x='é'")
        );
    }
    #[test]
    fn modules_only_decode_utf8_and_do_not_swallow_malformed_delimiters() {
        let module = resource(
            b"x='\xc3\x22".to_vec(),
            "text/javascript;charset=windows-1251",
            None,
            false,
            true,
        )
        .unwrap();
        assert_eq!(module.encoding, "UTF-8");
        assert_eq!(module.text, "x='�\"");
        assert!(module.malformed);
        let utf16 = resource(
            b"\xff\xfex\0".to_vec(),
            "text/javascript;charset=utf-16le",
            None,
            false,
            true,
        )
        .unwrap();
        assert_eq!(utf16.encoding, "UTF-8");
        assert_eq!(utf16.text, "��x\0");
        let bom = resource(
            b"\xef\xbb\xbf\xef\xbb\xbfx".to_vec(),
            "text/javascript",
            None,
            false,
            true,
        )
        .unwrap();
        assert_eq!(bom.text, "\u{feff}x");
    }
    #[test]
    fn css_declaration_is_exact_bounded_and_only_utf16_declarations_map_to_utf8() {
        assert_eq!(
            css_declaration(b"@charset \"windows-1251\";#p{}"),
            Some(encoding_rs::WINDOWS_1251)
        );
        assert_eq!(css_declaration(b"@charset \"utf-16\";"), Some(UTF_8));
        for invalid in [
            " @charset \"windows-1251\";",
            "@CHARSET \"windows-1251\";",
            "@charset  \"windows-1251\";",
            "@charset 'windows-1251';",
            "/**/@charset \"windows-1251\";",
            "@charset \"unknown\";",
            "@charset \"windows-1251\" ",
            "@charset \"windows-1251\"",
        ] {
            assert!(css_declaration(invalid.as_bytes()).is_none(), "{invalid}");
        }
        let mut long = b"@charset \"".to_vec();
        long.extend(vec![b' '; 1024]);
        long.extend_from_slice(b"utf-8\";");
        assert!(css_declaration(&long).is_none());
        let css = b"@charset \"windows-1251\";#p{--v:'\xe6'}".to_vec();
        assert_eq!(
            resource(css.clone(), "text/css", Some("windows-1252"), true, false)
                .unwrap()
                .encoding,
            "windows-1251"
        );
        assert_eq!(
            resource(
                css,
                "text/css;charset=windows-1252",
                Some("windows-1251"),
                true,
                false
            )
            .unwrap()
            .encoding,
            "windows-1252"
        );
    }
    #[test]
    fn text_resource_expansion_and_ascii_fast_paths_share_the_source_bound() {
        let limit = rook_protocol::MAX_SCRIPT_RESOURCE_BYTES;
        assert!(
            resource(vec![b'x'; limit + 1], "text/javascript", None, false, false)
                .unwrap_err()
                .contains("encoded resource limit")
        );
        assert!(
            resource(
                vec![0x80; rook_protocol::MAX_SOURCE_BYTES],
                "text/css;charset=windows-1252",
                None,
                true,
                false
            )
            .unwrap_err()
            .contains("decoded resource limit")
        );
        assert_eq!(
            resource(vec![b'x'; limit], "text/javascript", None, false, false)
                .unwrap()
                .text
                .len(),
            limit
        );
        assert!(resource(vec![], "text/javascript", Some("UTF_8"), false, false).is_err());
        assert!(
            resource(
                vec![0x80; limit / 2],
                "text/javascript;charset=windows-1252",
                None,
                false,
                false
            )
            .unwrap_err()
            .contains("decoded resource limit")
        );
    }
    #[test]
    fn malformed_resource_codec_smoke_retains_unicode_and_source_bounds() {
        let labels = [
            "UTF-8",
            "UTF-16LE",
            "UTF-16BE",
            "windows-1252",
            "Shift_JIS",
            "gb18030",
            "Big5",
            "EUC-KR",
            "ISO-2022-JP",
            "x-user-defined",
            "replacement",
        ];
        let mut seed = 0x7265736f75726365u64;
        for n in 0..5000 {
            let mut body = Vec::new();
            for _ in 0..n % 257 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                body.push((seed >> 32) as u8);
            }
            let module = n % 3 == 0;
            let result = resource(
                body,
                "text/javascript",
                (!module).then_some(labels[n % labels.len()]),
                n % 3 == 1,
                module,
            )
            .unwrap();
            assert!(result.text.len() <= rook_protocol::MAX_SOURCE_BYTES);
            assert!(result.text.is_char_boundary(result.text.len()));
            if module {
                assert_eq!(result.encoding, "UTF-8");
            }
        }
    }
    #[test]
    fn deterministic_malformed_bytes_keep_decoder_bounds_and_valid_unicode() {
        let labels = [
            "utf-8",
            "utf-16le",
            "utf-16be",
            "windows-1252",
            "shift_jis",
            "gb18030",
            "big5",
            "euc-kr",
            "iso-2022-jp",
            "x-user-defined",
            "iso-2022-kr",
        ];
        let mut seed = 0x6f726967696e616cu64;
        for n in 0..5000 {
            let mut bytes = Vec::new();
            for _ in 0..(n % 257) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                bytes.push((seed >> 32) as u8);
            }
            let mime = format!("text/html;charset={}", labels[n % labels.len()]);
            let decoded = document(bytes, &mime, n % 2 == 0).unwrap();
            assert!(decoded.text.len() <= LIMIT);
            assert!(decoded.text.is_char_boundary(decoded.text.len()));
            let _ = Document::parse(&decoded.text);
        }
    }
    #[test]
    fn mime_empty_values_and_meta_failure_are_not_conflated() {
        assert_eq!(
            transport_charset("text/html;charset=;charset=windows-1251"),
            Some(encoding_rs::WINDOWS_1251)
        );
        assert_eq!(
            transport_charset("text/html;charset=\"\";charset=windows-1251"),
            None
        );
        assert_eq!(
            transport_charset("text/html;charset =windows-1251;charset=utf-8"),
            Some(UTF_8)
        );
        assert_eq!(
            transport_charset(concat!("text/html;charset=\"utf-8", "\\")),
            None
        );
        assert_eq!(transport_charset("text/html;charset=\"utf-8"), Some(UTF_8));
        let attrs = vec![
            (b"charset".to_vec(), b"unknown".to_vec()),
            (
                b"content".to_vec(),
                b"text/html;charset=windows-1251".to_vec(),
            ),
            (b"http-equiv".to_vec(), b"content-type".to_vec()),
        ];
        assert!(from_attrs(&attrs).is_none());
    }
    #[test]
    fn complete_pinned_whatwg_labels_and_meta_normalization() {
        let groups: serde_json::Value =
            serde_json::from_str(include_str!("../data/encodings.json")).unwrap();
        let mut count = 0;
        for group in groups.as_array().unwrap() {
            for encoding in group["encodings"].as_array().unwrap() {
                let name = encoding["name"].as_str().unwrap();
                for label in encoding["labels"].as_array().unwrap() {
                    let label = label.as_str().unwrap();
                    let found = Encoding::for_label(label.as_bytes()).unwrap();
                    assert_eq!(found.name(), name, "{label}");
                    assert_eq!(
                        transport_charset(&format!(
                            "text/html; charset=\" {} \"",
                            label.to_ascii_uppercase()
                        ))
                        .unwrap(),
                        found
                    );
                    let attrs = vec![(b"charset".to_vec(), label.as_bytes().to_vec())];
                    assert_eq!(from_attrs(&attrs).unwrap(), normalize_meta(found));
                    count += 1;
                }
            }
        }
        assert_eq!(count, 228);
        for unknown in ["UTF-7", "CESU-8", "UTF-32", "windows-9999", "utf\u{a0}-8"] {
            assert!(Encoding::for_label(unknown.as_bytes()).is_none());
        }
    }
    #[test]
    fn bom_header_and_late_head_selection() {
        let d = document(
            b"\xef\xbb\xbf<meta charset=windows-1251><p>\xc3\xa9".to_vec(),
            "text/html;charset=windows-1252",
            true,
        )
        .unwrap();
        assert_eq!(d.encoding, "UTF-8");
        assert!(d.text.ends_with('é'));
        let d = document(
            [
                b"<!doctype html>".as_slice(),
                &vec![b' '; 1100],
                b"<meta charset=windows-1251><p>\xe6",
            ]
            .concat(),
            "text/html",
            true,
        )
        .unwrap();
        assert_eq!(d.encoding, "windows-1251");
        assert!(d.text.ends_with('ж'));
        assert_eq!(
            transport_charset("text/html;charset=unknown;charset=windows-1251"),
            None
        );
    }
    #[test]
    fn raw_template_body_and_header_boundaries() {
        for source in [
            "<script type=application/json>\"<meta charset=windows-1251>\"</script>",
            "<style><meta charset=windows-1251></style>",
            "<!--<meta charset=windows-1251>-->",
        ] {
            assert!(scan(source, true, true).unwrap().is_none());
        }
        assert!(
            scan(
                "<template><meta charset=windows-1251></template>",
                true,
                false
            )
            .unwrap()
            .is_none()
        );
        assert!(
            scan("<body><meta charset=windows-1251>", true, false)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            document(b"<p>\xe9".to_vec(), "text/html", true)
                .unwrap()
                .encoding,
            "windows-1252"
        );
    }
    #[test]
    fn malformed_and_expansion_are_bounded() {
        let d = document(b"<p>\xc3\x22".to_vec(), "text/html;charset=utf-8", true).unwrap();
        assert!(d.malformed && d.text.ends_with("\u{fffd}\""));
        assert!(
            document(vec![0x80; LIMIT], "text/html;charset=windows-1252", true)
                .unwrap_err()
                .contains("decoded document limit")
        );
    }
}
