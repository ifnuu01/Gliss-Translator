//! Lightweight deterministic English tone styling for Google GTX `id-en` outputs.
//!
//! Applies natural contractions and conversational phrasing for [`ReplyTone::Casual`] versus
//! expanded, polite business phrasing for [`ReplyTone::Formal`] while strictly preserving all
//! Tech-Safe `<__GL_...__>` placeholders (including minor whitespace/case drift).

use crate::config::ReplyTone;

struct PhraseRule {
    from: &'static [&'static str],
    to: &'static str,
    avoid_before: Option<&'static str>,
    preserve_all_caps: bool,
}

/// Ordered longest-match-first so multi-word phrases win over single-word rules.
const CASUAL_RULES: &[PhraseRule] = &[
    PhraseRule {
        from: &["as", "soon", "as", "possible"],
        to: "ASAP",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["thank", "you", "very", "much"],
        to: "thanks a lot",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["could", "you", "please"],
        to: "can you",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["would", "you", "please"],
        to: "can you",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["would", "like", "to"],
        to: "want to",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["i", "apologize"],
        to: "sorry",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["thank", "you"],
        to: "thanks",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["can", "not"],
        to: "can't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["do", "not"],
        to: "don't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["does", "not"],
        to: "doesn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["did", "not"],
        to: "didn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["will", "not"],
        to: "won't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["would", "not"],
        to: "wouldn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["could", "not"],
        to: "couldn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["should", "not"],
        to: "shouldn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["is", "not"],
        to: "isn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["are", "not"],
        to: "aren't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["was", "not"],
        to: "wasn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["were", "not"],
        to: "weren't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["have", "not"],
        to: "haven't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["has", "not"],
        to: "hasn't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["i", "am"],
        to: "I'm",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["i", "have"],
        to: "I've",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["i", "will"],
        to: "I'll",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["it", "is"],
        to: "it's",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["that", "is"],
        to: "that's",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["there", "is"],
        to: "there's",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["we", "are"],
        to: "we're",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["we", "have"],
        to: "we've",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["you", "are"],
        to: "you're",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["they", "are"],
        to: "they're",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["cannot"],
        to: "can't",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["regarding"],
        to: "about",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["however"],
        to: "but",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["perhaps"],
        to: "maybe",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["review"],
        to: "check",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["resolve"],
        to: "fix",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["resolved"],
        to: "fixed",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["hello"],
        to: "hey",
        avoid_before: None,
        preserve_all_caps: true,
    },
];

const FORMAL_RULES: &[PhraseRule] = &[
    PhraseRule {
        from: &["we", "are", "sorry"],
        to: "we apologize",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["we're", "sorry"],
        to: "we apologize",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["thanks", "a", "lot"],
        to: "thank you very much",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["i", "am", "sorry"],
        to: "I apologize",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["i'm", "sorry"],
        to: "I apologize",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["can", "you"],
        to: "could you please",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["want", "to"],
        to: "would like to",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["can't"],
        to: "cannot",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["don't"],
        to: "do not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["doesn't"],
        to: "does not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["didn't"],
        to: "did not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["won't"],
        to: "will not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["wouldn't"],
        to: "would not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["couldn't"],
        to: "could not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["shouldn't"],
        to: "should not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["isn't"],
        to: "is not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["aren't"],
        to: "are not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["wasn't"],
        to: "was not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["weren't"],
        to: "were not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["haven't"],
        to: "have not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["hasn't"],
        to: "has not",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["i'm"],
        to: "I am",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["i've"],
        to: "I have",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["i'll"],
        to: "I will",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["it's"],
        to: "it is",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["that's"],
        to: "that is",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["there's"],
        to: "there is",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["we're"],
        to: "we are",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["we've"],
        to: "we have",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["you're"],
        to: "you are",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["they're"],
        to: "they are",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["thanks"],
        to: "thank you",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["sorry"],
        to: "I apologize",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["asap"],
        to: "as soon as possible",
        avoid_before: None,
        preserve_all_caps: false,
    },
    PhraseRule {
        from: &["maybe"],
        to: "perhaps",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["check"],
        to: "review",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["fix"],
        to: "resolve",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["fixed"],
        to: "resolved",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["about"],
        to: "regarding",
        avoid_before: Some("to"),
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["but"],
        to: "however",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["hey"],
        to: "hello",
        avoid_before: None,
        preserve_all_caps: true,
    },
    PhraseRule {
        from: &["hi"],
        to: "hello",
        avoid_before: None,
        preserve_all_caps: true,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Word,
    Space,
    Other,
}

#[derive(Debug, Clone)]
struct Segment<'a> {
    kind: TokenKind,
    text: &'a str,
    lower: String,
}

/// Applies Casual or Formal English styling to `text` while preserving all `<__GL_...__>`
/// Tech-Safe placeholder spans verbatim.
pub fn apply_english_tone(text: &str, tone: ReplyTone) -> String {
    if text.is_empty() {
        return String::new();
    }

    let rules = match tone {
        ReplyTone::Casual => CASUAL_RULES,
        ReplyTone::Formal => FORMAL_RULES,
    };

    let mut out = String::with_capacity(text.len() + 16);
    let mut cursor = 0;

    while cursor < text.len() {
        if let Some((ph_start, ph_end)) = find_next_placeholder(text, cursor) {
            if ph_start > cursor {
                out.push_str(&rewrite_plain_segment(&text[cursor..ph_start], rules));
            }
            out.push_str(&text[ph_start..ph_end]);
            cursor = ph_end;
        } else {
            out.push_str(&rewrite_plain_segment(&text[cursor..], rules));
            break;
        }
    }

    out
}

/// Finds the next `<__GL_<digits>__>` placeholder span (allowing minor case/space drift).
fn find_next_placeholder(text: &str, start_idx: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut idx = start_idx;
    while idx < bytes.len() {
        if bytes[idx] == b'<' {
            if let Some(rel_close) = text[idx + 1..].find('>') {
                let close = idx + 1 + rel_close;
                if is_gl_placeholder_body(&text[idx + 1..close]) {
                    return Some((idx, close + 1));
                }
            }
        }
        idx += 1;
    }
    None
}

fn is_gl_placeholder_body(inner: &str) -> bool {
    let trimmed = inner.trim();
    let Some(after_leading) = trimmed.strip_prefix("__") else {
        return false;
    };
    if after_leading.len() < 2 || !after_leading[..2].eq_ignore_ascii_case("gl") {
        return false;
    }
    let after_gl = &after_leading[2..];
    let Some(underscore_pos) = after_gl.find('_') else {
        return false;
    };
    if !after_gl[..underscore_pos]
        .bytes()
        .all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let after_prefix = &after_gl[underscore_pos + 1..];
    let Some(digits_part) = after_prefix.strip_suffix("__") else {
        return false;
    };
    let digits = digits_part.trim();
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '\'' || ch == '\u{2019}'
}

fn tokenize_plain(segment: &str) -> Vec<Segment<'_>> {
    let mut tokens = Vec::new();
    let mut iter = segment.char_indices().peekable();

    while let Some((start, ch)) = iter.next() {
        if is_word_char(ch) {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if is_word_char(next_ch) {
                    end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            let slice = &segment[start..end];
            // Normalize curly apostrophes for rule matching.
            let lower = slice.replace('\u{2019}', "'").to_ascii_lowercase();
            tokens.push(Segment {
                kind: TokenKind::Word,
                text: slice,
                lower,
            });
        } else if ch == ' ' || ch == '\t' {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if next_ch == ' ' || next_ch == '\t' {
                    end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            let slice = &segment[start..end];
            tokens.push(Segment {
                kind: TokenKind::Space,
                text: slice,
                lower: String::new(),
            });
        } else {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if !is_word_char(next_ch) && next_ch != ' ' && next_ch != '\t' {
                    end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            let slice = &segment[start..end];
            tokens.push(Segment {
                kind: TokenKind::Other,
                text: slice,
                lower: String::new(),
            });
        }
    }

    tokens
}

fn rewrite_plain_segment(segment: &str, rules: &[PhraseRule]) -> String {
    let tokens = tokenize_plain(segment);
    let mut out = String::with_capacity(segment.len() + 8);
    let mut i = 0;

    while i < tokens.len() {
        if tokens[i].kind != TokenKind::Word {
            out.push_str(tokens[i].text);
            i += 1;
            continue;
        }

        let mut matched: Option<(usize, &PhraseRule)> = None;
        for rule in rules {
            if let Some(consumed) = match_rule_at(&tokens, i, rule) {
                matched = Some((consumed, rule));
                break;
            }
        }

        if let Some((consumed, rule)) = matched {
            let first_word = tokens[i].text;
            let last_word = tokens[i + consumed - 1].text;
            let at_sentence_start = is_sentence_start(&tokens, i);
            out.push_str(&apply_case(first_word, last_word, at_sentence_start, rule));
            i += consumed;
        } else {
            out.push_str(tokens[i].text);
            i += 1;
        }
    }

    out
}

fn is_sentence_start(tokens: &[Segment<'_>], idx: usize) -> bool {
    let mut pos = idx;
    while pos > 0 {
        pos -= 1;
        match tokens[pos].kind {
            TokenKind::Space => continue,
            TokenKind::Word => return false,
            TokenKind::Other => {
                let t = tokens[pos].text.trim();
                return t.is_empty()
                    || t.ends_with('.')
                    || t.ends_with('!')
                    || t.ends_with('?')
                    || t.ends_with('\n');
            }
        }
    }
    true
}

const SORRY_AVOID_AFTER: &[&str] = &[
    "am", "are", "is", "was", "were", "be", "been", "being", "so", "very", "really", "terribly",
    "deeply", "feel", "feeling", "felt",
];

fn match_rule_at(tokens: &[Segment<'_>], start: usize, rule: &PhraseRule) -> Option<usize> {
    let words = rule.from;
    if words.is_empty() {
        return None;
    }

    if words == ["sorry"] {
        let mut back = start;
        while back > 0 {
            back -= 1;
            match tokens[back].kind {
                TokenKind::Space => continue,
                TokenKind::Word => {
                    if SORRY_AVOID_AFTER.contains(&tokens[back].lower.as_str()) {
                        return None;
                    }
                    break;
                }
                TokenKind::Other => break,
            }
        }
    }

    let mut pos = start;
    for (idx, expected) in words.iter().enumerate() {
        if pos >= tokens.len() || tokens[pos].kind != TokenKind::Word {
            return None;
        }
        if tokens[pos].lower != *expected {
            return None;
        }
        if idx + 1 < words.len() {
            // Require a single whitespace separator between phrase words.
            if pos + 1 >= tokens.len() || tokens[pos + 1].kind != TokenKind::Space {
                return None;
            }
            pos += 2;
        } else {
            pos += 1;
        }
    }

    if let Some(avoid) = rule.avoid_before {
        if pos + 1 < tokens.len()
            && tokens[pos].kind == TokenKind::Space
            && tokens[pos + 1].kind == TokenKind::Word
            && tokens[pos + 1].lower == avoid
        {
            return None;
        }
    }

    Some(pos - start)
}

fn apply_case(
    first_word: &str,
    last_word: &str,
    at_sentence_start: bool,
    rule: &PhraseRule,
) -> String {
    let replacement = rule.to;

    let first_all_caps = first_word.len() > 1
        && first_word
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .all(|c| c.is_ascii_uppercase());

    let all_caps = rule.preserve_all_caps
        && first_all_caps
        && last_word
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .all(|c| c.is_ascii_uppercase());

    if all_caps {
        return replacement.to_ascii_uppercase();
    }

    let first_is_upper = first_word
        .chars()
        .find(|c| c.is_ascii_alphabetic())
        .is_some_and(|c| c.is_ascii_uppercase());

    // For acronyms like "ASAP" or pronoun "I" when `!preserve_all_caps`, only title-case the
    // replacement when starting a sentence so mid-sentence phrases stay natural lowercase.
    let should_capitalize = if !rule.preserve_all_caps && (first_all_caps || first_word == "I") {
        at_sentence_start
    } else {
        first_is_upper
    };

    if should_capitalize {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            let mut result = String::with_capacity(replacement.len());
            result.extend(first.to_uppercase());
            result.push_str(chars.as_str());
            return result;
        }
    }

    replacement.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casual_tone_applies_contractions_and_conversational_phrasing() {
        let input = "Hello, I am sorry I cannot review this right now, however I will resolve it as soon as possible. Thank you!";
        let styled = apply_english_tone(input, ReplyTone::Casual);
        assert_eq!(
            styled,
            "Hey, I'm sorry I can't check this right now, but I'll fix it ASAP. Thanks!"
        );
    }

    #[test]
    fn formal_tone_expands_contractions_and_uses_professional_phrasing() {
        let input = "Hey, I'm sorry I can't check this right now, but I'll fix it asap. Thanks!";
        let styled = apply_english_tone(input, ReplyTone::Formal);
        assert_eq!(
            styled,
            "Hello, I apologize I cannot review this right now, however I will resolve it as soon as possible. Thank you!"
        );
    }

    #[test]
    fn preserves_tech_safe_placeholders_including_drifted_forms() {
        let input =
            "Could you please review <__GL_0__> and resolve < __GL_1__ > regarding <__gl_2__> asap?";

        let casual = apply_english_tone(input, ReplyTone::Casual);
        assert!(casual.contains("<__GL_0__>"));
        assert!(casual.contains("< __GL_1__ >"));
        assert!(casual.contains("<__gl_2__>"));
        assert!(casual.starts_with("Can you check <__GL_0__> and fix < __GL_1__ > about"));

        let formal = apply_english_tone(input, ReplyTone::Formal);
        assert!(formal.contains("<__GL_0__>"));
        assert!(formal.contains("< __GL_1__ >"));
        assert!(formal.contains("<__gl_2__>"));
        assert!(formal.ends_with("as soon as possible?"));
    }

    #[test]
    fn distinguishes_casual_and_formal_on_typical_gtx_output() {
        let gtx_raw = "I want to ask about the bug, can you check it? I don't think it's fixed yet, maybe we're missing a step.";
        let casual = apply_english_tone(gtx_raw, ReplyTone::Casual);
        let formal = apply_english_tone(gtx_raw, ReplyTone::Formal);

        assert_ne!(casual, formal);
        assert!(formal.contains("would like to"));
        assert!(formal.contains("regarding"));
        assert!(formal.contains("could you please review"));
        assert!(formal.contains("do not"));
        assert!(formal.contains("it is resolved"));
        assert!(formal.contains("perhaps we are"));
    }

    #[test]
    fn avoids_breaking_about_to_idiom_in_formal_mode() {
        let input = "We're about to deploy the release.";
        let formal = apply_english_tone(input, ReplyTone::Formal);
        assert_eq!(formal, "We are about to deploy the release.");
    }

    #[test]
    fn preserves_sentence_initial_and_pronoun_capitalization() {
        assert_eq!(
            apply_english_tone("Sorry, I can't attend.", ReplyTone::Formal),
            "I apologize, I cannot attend."
        );
        assert_eq!(
            apply_english_tone("I apologize, I cannot attend.", ReplyTone::Casual),
            "Sorry, I can't attend."
        );
        assert_eq!(
            apply_english_tone("Please check this ASAP.", ReplyTone::Formal),
            "Please review this as soon as possible."
        );
    }

    #[test]
    fn avoids_ungrammatical_sorry_replacement_and_preserves_disambiguated_placeholders() {
        assert_eq!(
            apply_english_tone("We are sorry for the delay.", ReplyTone::Formal),
            "We apologize for the delay."
        );
        assert_eq!(
            apply_english_tone("We're sorry about the issue.", ReplyTone::Formal),
            "We apologize regarding the issue."
        );
        assert_eq!(
            apply_english_tone("I am so sorry about that.", ReplyTone::Formal),
            "I am so sorry regarding that."
        );
        assert_eq!(
            apply_english_tone("Please review <__GL1_0__> asap.", ReplyTone::Formal),
            "Please review <__GL1_0__> as soon as possible."
        );
    }
}
