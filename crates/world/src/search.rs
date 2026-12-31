//! Finding what you typed in a name.

use std::ops::Range;

pub(crate) fn lowercase(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Where `query`, in lower case, ends in `name`, in any case, if it is there
/// from `start` on. In bytes.
fn end(name: &str, start: usize, query: &[char]) -> Option<usize> {
    let mut left = query;
    for (at, c) in name[start..].char_indices() {
        if left.is_empty() {
            return Some(start + at);
        }
        for lower in c.to_lowercase() {
            // The end of the query may be only part of what one letter
            // becomes in lower case.
            match left.split_first() {
                Some((first, rest)) if *first == lower => left = rest,
                None => break,
                _ => return None,
            }
        }
    }
    left.is_empty().then_some(name.len())
}

/// Where `query`, in lower case, first is in `name`, in any case. In bytes.
pub(crate) fn find(name: &str, query: &[char]) -> Option<Range<usize>> {
    let mut starts = name.char_indices().map(|(at, _)| at);
    starts.find_map(|start| Some(start..end(name, start, query)?))
}

/// The same, but only where a word starts.
pub(crate) fn find_word(name: &str, query: &[char]) -> Option<Range<usize>> {
    let mut inside = false;
    let mut starts = name.char_indices().filter_map(|(at, c)| {
        let was = std::mem::replace(&mut inside, c.is_alphanumeric());
        (!was && inside).then_some(at)
    });
    starts.find_map(|start| Some(start..end(name, start, query)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_letters_of_any_length() {
        let find = |name, query| super::find(name, &lowercase(query));
        assert_eq!(find("Große Übung", "üb"), Some(7..10));
        // One letter that becomes two characters in lower case.
        assert_eq!(find("aİb", "i"), Some(1..3));
        assert_eq!(find("abc", "bcd"), None);
        assert_eq!(find("", "a"), None);
        assert_eq!(find("x", ""), Some(0..0));
    }

    #[test]
    fn finds_the_start_of_a_word() {
        let find = |name, query| find_word(name, &lowercase(query));
        assert_eq!(find("Text Editor", "ed"), Some(5..7));
        assert_eq!(find("Credits editor", "ed"), Some(8..10));
        assert_eq!(find("Text (Editor)", "ed"), Some(6..8));
        assert_eq!(find("Credits", "ed"), None);
    }
}
