// SPDX-License-Identifier: GPL-2.0-only
//! Text that comes from the network (PTR names, TXT answers): whoever runs a
//! hop's reverse zone chooses it, so it is cleaned before anything shows it.

/// Drops control characters (line breaks, terminal escapes) and bidi
/// controls (which can reverse how a name reads), and keeps at most `max_chars`.
pub fn clean(text: &str, max_chars: usize) -> String {
    text.chars().filter(|&c| !c.is_control() && !is_bidi_control(c)).take(max_chars).collect()
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_pass_unchanged() {
        assert_eq!(clean("one.one.one.one", 253), "one.one.one.one");
        assert_eq!(clean("zażółć.pl", 253), "zażółć.pl");
    }

    #[test]
    fn controls_and_bidi_marks_are_dropped() {
        assert_eq!(clean("a\tb\0c\u{7f}d\u{85}e\u{200f}f\u{2069}g", 253), "abcdefg");
    }

    #[test]
    fn length_counts_characters() {
        assert_eq!(clean("żżżż", 2), "żż");
    }
}
