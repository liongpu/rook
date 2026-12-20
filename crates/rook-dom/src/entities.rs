//! Original bounded character-reference decoder; table data comes from WHATWG.
#[path = "entities_table.rs"]
mod table;

// Narrow the sorted table by one ASCII byte at a time. The range shrinks at
// every prefix; no candidate strings, runtime map, or runtime table parse.
fn named(input: &[u8]) -> Option<(usize, &'static str)> {
    let mut candidates = table::NAMED;
    let mut longest = None;
    for (index, &byte) in input.iter().take(table::MAX_NAME_BYTES).enumerate() {
        if !byte.is_ascii_alphanumeric() && byte != b';' {
            break;
        }
        let start = candidates
            .partition_point(|(name, _)| name.as_bytes().get(index).copied().unwrap_or(0) < byte);
        candidates = &candidates[start..];
        let end = candidates
            .partition_point(|(name, _)| name.as_bytes().get(index).copied().unwrap_or(0) == byte);
        candidates = &candidates[..end];
        let Some(&(name, value)) = candidates.first() else {
            break;
        };
        if name.len() == index + 1 {
            longest = Some((index + 1, value));
        }
        if byte == b';' {
            break;
        }
    }
    longest
}

fn scalar(number: u32) -> char {
    // HTML's legacy numeric reference replacements, including unmapped C1s.
    const C1: [u32; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
        0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
        0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    let number = if (0x80..=0x9f).contains(&number) {
        C1[(number - 0x80) as usize]
    } else {
        number
    };
    char::from_u32(number)
        .filter(|&c| c != '\0')
        .unwrap_or('\u{fffd}')
}

pub(crate) fn decode(input: &str, attribute: bool) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(relative) = input[cursor..].find('&') {
        let at = cursor + relative;
        output.push_str(&input[cursor..at]);
        let rest = &input.as_bytes()[at + 1..];
        if rest.first() == Some(&b'#') {
            let hex = matches!(rest.get(1), Some(b'x' | b'X'));
            let start = if hex { 2 } else { 1 };
            let mut end = start;
            let mut number = 0u32;
            while let Some(&byte) = rest.get(end) {
                let digit = match byte {
                    b'0'..=b'9' => (byte - b'0') as u32,
                    b'a'..=b'f' if hex => (byte - b'a' + 10) as u32,
                    b'A'..=b'F' if hex => (byte - b'A' + 10) as u32,
                    _ => break,
                };
                number = number
                    .saturating_mul(if hex { 16 } else { 10 })
                    .saturating_add(digit);
                end += 1;
            }
            if end != start {
                output.push(scalar(number));
                cursor = at + 1 + end + usize::from(rest.get(end) == Some(&b';'));
                continue;
            }
        } else if let Some((end, text)) = named(rest) {
            let ambiguous = attribute
                && rest[end - 1] != b';'
                && rest
                    .get(end)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'=');
            if !ambiguous {
                output.push_str(text);
                cursor = at + 1 + end;
                continue;
            }
        }
        output.push('&');
        cursor = at + 1;
    }
    output.push_str(&input[cursor..]);
    output
}
