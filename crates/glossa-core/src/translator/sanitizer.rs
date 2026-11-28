//! Source text sanitizer for PDF line-break repair and pure code-noise filtering.

/// Joins single PDF/reader soft line-breaks into spaces, repairs hyphenated line splits
/// (`re-\ntry` -> `retry`), and preserves paragraph breaks (`\n\n`) and markdown fenced
/// code blocks verbatim.
pub fn clean_source_text(raw: &str) -> String {
    let normalized = normalize_line_endings(raw);
    if normalized.trim().is_empty() {
        return String::new();
    }

    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut idx = 0;

    while idx < lines.len() {
        let line = lines[idx];

        if let Some(fence) = parse_fence_opener(line) {
            let mut fence_lines = vec![line];
            idx += 1;
            while idx < lines.len() {
                let candidate = lines[idx];
                fence_lines.push(candidate);
                idx += 1;
                if is_fence_closer(candidate, fence) {
                    break;
                }
            }
            blocks.push(Block::CodeFence(fence_lines.join("\n")));
            continue;
        }

        if line.trim().is_empty() {
            idx += 1;
            continue;
        }

        let mut para_lines = Vec::new();
        while idx < lines.len() {
            let candidate = lines[idx];
            if candidate.trim().is_empty() || parse_fence_opener(candidate).is_some() {
                break;
            }
            para_lines.push(candidate);
            idx += 1;
        }
        blocks.push(Block::Paragraph(join_paragraph_lines(&para_lines)));
    }

    blocks
        .into_iter()
        .map(|block| match block {
            Block::Paragraph(text) | Block::CodeFence(text) => text,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Returns `true` when `text` contains only whitespace, symbols/punctuation, or pure
/// numeric/hex literals with no natural-language words (for example `{ (); }` or `12345`).
pub fn is_pure_code_noise(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }

    for token in trimmed.split(|ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                '{' | '}'
                    | '['
                    | ']'
                    | '('
                    | ')'
                    | ','
                    | ';'
                    | ':'
                    | '+'
                    | '*'
                    | '/'
                    | '='
                    | '<'
                    | '>'
                    | '!'
                    | '&'
                    | '|'
                    | '^'
                    | '~'
                    | '?'
                    | '@'
                    | '#'
                    | '%'
                    | '\\'
                    | '"'
                    | '\''
                    | '`'
            )
    }) {
        let stripped = token.trim_matches(|ch: char| matches!(ch, '.' | '-' | '_'));
        if stripped.is_empty() {
            continue;
        }
        if !is_numeric_literal(stripped) && stripped.chars().any(char::is_alphabetic) {
            return false;
        }
    }

    true
}

#[derive(Debug, PartialEq, Eq)]
enum Block {
    Paragraph(String),
    CodeFence(String),
}

#[derive(Debug, Clone, Copy)]
struct FenceSpec {
    marker: char,
    len: usize,
}

fn normalize_line_endings(input: &str) -> String {
    if !input.contains('\r') {
        return input.to_owned();
    }
    input.replace("\r\n", "\n").replace('\r', "\n")
}

fn parse_fence_opener(line: &str) -> Option<FenceSpec> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&ch| ch == first).count();
    if len < 3 {
        return None;
    }
    // CommonMark forbids backticks in the info string of a backtick code fence.
    if first == '`' && trimmed[len..].contains('`') {
        return None;
    }
    Some(FenceSpec { marker: first, len })
}

fn is_fence_closer(line: &str, opener: FenceSpec) -> bool {
    let trimmed = line.trim();
    let len = trimmed
        .chars()
        .take_while(|&ch| ch == opener.marker)
        .count();
    len >= opener.len && trimmed[len..].is_empty()
}

fn join_paragraph_lines(lines: &[&str]) -> String {
    let mut out = String::new();

    for raw_line in lines {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if out.is_empty() {
            out.push_str(line);
            continue;
        }

        let next_first = line.chars().next();

        // Strip Unicode soft hyphen (U+00AD) at line end and join directly.
        if out.ends_with('\u{00AD}') {
            out.pop();
            out.push_str(line);
            continue;
        }

        // Repair PDF hyphenated word splits such as "re-\ntry" -> "retry".
        if let Some(action) = classify_hyphen_break(&out, next_first) {
            match action {
                HyphenJoin::DropHyphen => {
                    out.pop();
                    out.push_str(line);
                    continue;
                }
                HyphenJoin::KeepHyphenNoSpace => {
                    out.push_str(line);
                    continue;
                }
            }
        }

        out.push(' ');
        out.push_str(line);
    }

    out
}

enum HyphenJoin {
    DropHyphen,
    KeepHyphenNoSpace,
}

fn classify_hyphen_break(current: &str, next_first: Option<char>) -> Option<HyphenJoin> {
    if !current.ends_with('-') {
        return None;
    }
    let before_hyphen = current[..current.len() - 1].chars().next_back()?;
    if !before_hyphen.is_alphabetic() {
        return None;
    }
    let next = next_first?;
    if next.is_lowercase() {
        Some(HyphenJoin::DropHyphen)
    } else if next.is_ascii_digit() {
        Some(HyphenJoin::KeepHyphenNoSpace)
    } else {
        None
    }
}

fn is_numeric_literal(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }

    if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        return !hex.is_empty()
            && hex
                .chars()
                .all(|ch| ch.is_ascii_hexdigit() || ch == '_');
    }
    if let Some(bin) = token
        .strip_prefix("0b")
        .or_else(|| token.strip_prefix("0B"))
    {
        return !bin.is_empty() && bin.chars().all(|ch| matches!(ch, '0' | '1' | '_'));
    }
    if let Some(oct) = token
        .strip_prefix("0o")
        .or_else(|| token.strip_prefix("0O"))
    {
        return !oct.is_empty() && oct.chars().all(|ch| matches!(ch, '0'..='7' | '_'));
    }

    // Standard integers, floats, version numbers, or scientific notation (e.g. 1.5e-3).
    let mut saw_digit = false;
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            saw_digit = true;
        } else if matches!(ch, '.' | '_' | '-') {
            continue;
        } else if matches!(ch, 'e' | 'E') && saw_digit {
            if matches!(chars.peek(), Some('+' | '-')) {
                chars.next();
            }
            if !matches!(chars.peek(), Some(c) if c.is_ascii_digit()) {
                return false;
            }
        } else {
            return false;
        }
    }
    saw_digit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_single_pdf_soft_line_breaks() {
        let raw = "The retry handler ensures\nthat duplicate requests remain\nsafe under load.";
        assert_eq!(
            clean_source_text(raw),
            "The retry handler ensures that duplicate requests remain safe under load."
        );
    }

    #[test]
    fn repairs_hyphenated_pdf_line_splits() {
        assert_eq!(clean_source_text("re-\ntry"), "retry");
        assert_eq!(
            clean_source_text("This imple-\nmentation handles UTF-\n8 cleanly."),
            "This implementation handles UTF-8 cleanly."
        );
        assert_eq!(clean_source_text("co\u{00AD}\nordinate"), "coordinate");
    }

    #[test]
    fn keeps_spaced_dash_as_normal_soft_break() {
        assert_eq!(
            clean_source_text("first item -\nsecond item"),
            "first item - second item"
        );
    }

    #[test]
    fn preserves_double_newlines_and_normalizes_crlf() {
        let raw = "First paragraph\r\ncontinues here.\r\n\r\nSecond paragraph\r\nstarts here.";
        assert_eq!(
            clean_source_text(raw),
            "First paragraph continues here.\n\nSecond paragraph starts here."
        );
    }

    #[test]
    fn preserves_markdown_fenced_code_blocks_verbatim() {
        let raw = "Intro line\ncontinues.\n\n```rust\nfn re-\ntry() {\n    let x = 1;\n}\n```\n\nClosing\nparagraph.";
        let expected =
            "Intro line continues.\n\n```rust\nfn re-\ntry() {\n    let x = 1;\n}\n```\n\nClosing paragraph.";
        assert_eq!(clean_source_text(raw), expected);
    }

    #[test]
    fn detects_pure_code_noise() {
        assert!(is_pure_code_noise(""));
        assert!(is_pure_code_noise("   \n\t  "));
        assert!(is_pure_code_noise("{ (); }"));
        assert!(is_pure_code_noise("=> !== === [] {} ()"));
        assert!(is_pure_code_noise("123456"));
        assert!(is_pure_code_noise("3.14159, 2.71828, 1e-5"));
        assert!(is_pure_code_noise("0xDEADBEEF 0b1010_0101"));
        assert!(is_pure_code_noise("[1, 2, 3];"));
    }

    #[test]
    fn does_not_flag_natural_language_as_code_noise() {
        assert!(!is_pure_code_noise("hello"));
        assert!(!is_pure_code_noise("Error 404"));
        assert!(!is_pure_code_noise("retry handler"));
        assert!(!is_pure_code_noise("Selamat pagi!"));
    }
}
