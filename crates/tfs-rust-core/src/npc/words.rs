//! 772 word / number search for dialogue conditions (`strings.cc`).
//!
//! APPROVED DEVIATION (Tezoze, 2026-12-09): a word starts after any character that is not a
//! letter or digit, as in the fusion32 decompile. The original 7.72 binary only starts a
//! word after a space, and a number must end at a space or the end of the text, so
//! "hi,trade" or "buy 5." would not match there. The friendlier rule is kept on purpose.

/// Case-insensitive word-boundary search; trailing `$` requires a boundary after the term.
///
/// `text` is the spoken line as Latin-1 bytes, one byte per character as the 772 client
/// sends it (see [`latin1_bytes`]). Returns the byte index of the match start, or `None`.
///
/// C++ `SearchForWord` — `strings.cc:318-366`.
pub fn search_for_word(pattern: &str, text: impl AsRef<[u8]>) -> Option<usize> {
    let text = text.as_ref();
    if pattern.is_empty() {
        return None;
    }
    let (needle, whole_word) = if let Some(rest) = pattern.strip_suffix('$') {
        (rest, true)
    } else {
        (pattern, false)
    };
    if needle.is_empty() {
        return None;
    }
    let text_bytes = text;
    let needle_bytes = needle.as_bytes();
    let mut word_start = true;
    let mut i = 0;
    while i < text_bytes.len() {
        let c = text_bytes[i];
        if !is_alnum(c) {
            word_start = true;
            i += 1;
            continue;
        }
        if word_start {
            if matches_ci_prefix(text_bytes, i, needle_bytes) {
                let end = i + needle_bytes.len();
                if !whole_word || end >= text_bytes.len() || !is_alnum(text_bytes[end]) {
                    return Some(i);
                }
            }
            word_start = false;
        }
        i += 1;
    }
    None
}

/// Find the `count`-th (1-based) numeric word in `text`; returns start index of digits.
///
/// C++ `SearchForNumber` — `strings.cc:368-407`.
pub fn search_for_number(count: u8, text: impl AsRef<[u8]>) -> Option<usize> {
    if count < 1 {
        return None;
    }
    let text_bytes = text.as_ref();
    let mut remaining = count;
    let mut word_start = true;
    let mut i = 0;
    while i < text_bytes.len() {
        let c = text_bytes[i];
        if !is_alnum(c) {
            word_start = true;
            i += 1;
            continue;
        }
        if word_start {
            let mut j = 0;
            while i + j < text_bytes.len() && text_bytes[i + j].is_ascii_digit() {
                j += 1;
            }
            if j > 0 && (i + j >= text_bytes.len() || !is_alpha(text_bytes[i + j])) {
                remaining -= 1;
                if remaining == 0 {
                    return Some(i);
                }
            }
            word_start = false;
        }
        i += 1;
    }
    None
}

/// The spoken line as the 772 server sees it: one Latin-1 byte per character.
///
/// Chat arrives as Latin-1 and is held as a UTF-8 `String`, where a character from 0x80
/// to 0xFF takes two bytes. C++ `TBehaviourDatabase::react` (`crnonpl.cc:995-1075`) moves
/// `TextPtr` through the raw Latin-1 text, so matching works on these bytes too; byte
/// offsets into the UTF-8 string could land inside a character. A character above 0xFF
/// cannot come from the client and becomes `?`, as the wire encoder does.
pub fn latin1_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

fn matches_ci_prefix(hay: &[u8], start: usize, needle: &[u8]) -> bool {
    if start + needle.len() > hay.len() {
        return false;
    }
    for (a, b) in hay[start..start + needle.len()].iter().zip(needle.iter()) {
        if !a.eq_ignore_ascii_case(b) {
            return false;
        }
    }
    true
}

fn is_alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

fn is_alpha(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_boundary_and_dollar() {
        assert_eq!(search_for_word("hi$", "hi there"), Some(0));
        assert_eq!(search_for_word("hi$", "high"), None);
        assert_eq!(search_for_word("hi", "high"), Some(0));
        assert_eq!(search_for_word("bye", "say bye now"), Some(4));
        assert_eq!(search_for_word("Hi$", "HI"), Some(0));
    }

    #[test]
    fn numeric_nth() {
        assert_eq!(search_for_number(1, "bet 12 on 34"), Some(4));
        assert_eq!(search_for_number(2, "bet 12 on 34"), Some(10));
        assert_eq!(search_for_number(3, "bet 12 on 34"), None);
    }
}
