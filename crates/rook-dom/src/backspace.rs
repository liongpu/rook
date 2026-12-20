//! Original bounded UTF-16 backward-delete rules. Caret/forward-delete use UAX29;
//! backward-delete peels a scalar except recognized emoji/VS/RI sequences.
use crate::unicode_editing_table::{EMOJI, EMOJI_MODIFIER_BASE, MARK};

fn contains(ranges: &[(u32, u32)], cp: u32) -> bool {
    let at = ranges.partition_point(|&(_, end)| end < cp);
    ranges
        .get(at)
        .is_some_and(|&(start, end)| start <= cp && cp <= end)
}
fn previous(value: &[u16], end: usize) -> Option<(u32, usize)> {
    let low = *value.get(end.checked_sub(1)?)? as u32;
    if (0xDC00..=0xDFFF).contains(&low) && end >= 2 {
        let high = value[end - 2] as u32;
        if (0xD800..=0xDBFF).contains(&high) {
            return Some((0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00), end - 2));
        }
    }
    Some((low, end - 1))
}
fn variation(cp: u32) -> bool {
    (0xFE00..=0xFE0F).contains(&cp) || (0xE0100..=0xE01EF).contains(&cp)
}
fn atom(value: &[u16], end: usize) -> Option<(usize, bool)> {
    let (cp, start) = previous(value, end)?;
    if (0x1F1E6..=0x1F1FF).contains(&cp) {
        let mut at = start;
        let mut count = 1;
        let mut last = start;
        while let Some((c, s)) = previous(value, at) {
            if !(0x1F1E6..=0x1F1FF).contains(&c) {
                break;
            }
            if count == 1 {
                last = s;
            }
            count += 1;
            at = s;
        }
        return Some((if count % 2 == 0 { last } else { start }, false));
    }
    if cp == 0xE007F {
        let mut at = start;
        let mut tags = 0;
        while let Some((c, s)) = previous(value, at) {
            if !(0xE0020..=0xE007E).contains(&c) {
                break;
            }
            tags += 1;
            at = s;
        }
        if tags > 0
            && let Some((base, s)) = previous(value, at)
            && contains(EMOJI, base)
        {
            return Some((s, false));
        }
        return Some((start, false));
    }
    if cp == 0x20E3 || (0x1F3FB..=0x1F3FF).contains(&cp) {
        let mut at = start;
        if let Some((c, s)) = previous(value, at)
            && variation(c)
        {
            at = s;
        }
        if let Some((base, s)) = previous(value, at) {
            let valid = if cp == 0x20E3 {
                matches!(base, 0x23 | 0x2A | 0x30..=0x39)
            } else {
                contains(EMOJI_MODIFIER_BASE, base)
            };
            if valid {
                return Some((s, cp != 0x20E3));
            }
        }
        return Some((start, false));
    }
    if variation(cp) {
        if let Some((base, s)) = previous(value, start)
            && !variation(base)
            && !contains(MARK, base)
        {
            return Some((s, contains(EMOJI, base)));
        }
        return Some((start, false));
    }
    Some((start, contains(EMOJI, cp)))
}
pub(super) fn edge(value: &[u16], end: u32) -> u32 {
    let Some((mut start, mut joinable)) = atom(value, end as usize) else {
        return 0;
    };
    while joinable {
        let Some((0x200D, join)) = previous(value, start) else {
            break;
        };
        let Some((next, valid)) = atom(value, join) else {
            break;
        };
        if !valid {
            break;
        }
        start = next;
        joinable = valid;
    }
    start as u32
}
