//! Single-pass Tech-Safe token shield for masking and restoring technical terms.
//!
//! Protects inline backticks, fenced code blocks, URLs, file paths, CLI flags, code identifiers
//! (`camelCase`, `PascalCase`, `snake_case`, `SCREAMING_SNAKE`), and curated software engineering
//! glossary phrases using dynamically disambiguated placeholders (`<__GL_0__>`, `<__GL_1__>`, ...).

use crate::config::GlossaryRule;

const DEFAULT_PREFIX: &str = "__GL_";

/// Curated software engineering glossary terms ordered longest-first for greedy matching.
const DEV_GLOSSARY_TERMS: &[&str] = &[
    "retry handler",
    "race condition",
    "concurrency",
    "idempotent",
    "throughput",
    "deprecated",
    "middleware",
    "deadlocks",
    "deadlock",
    "webhooks",
    "payloads",
    "webhook",
    "payload",
];

const URL_SCHEMES: &[&str] = &[
    "https://", "http://", "wss://", "ws://", "ftp://", "file://",
];

const PATH_EXTENSIONS: &[&str] = &[
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".json", ".toml", ".md", ".html", ".css", ".sql", ".db",
    ".exe", ".dll", ".ps1", ".sh", ".yaml", ".yml", ".env", ".lock", ".txt", ".log", ".py", ".go",
    ".java", ".cpp", ".c", ".h",
];

/// Masked output and metadata required to restore protected tokens after translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedText {
    pub masked_text: String,
    pub prefix: String,
    pub tokens: Vec<String>,
}

impl ProtectedText {
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

/// Scans `text` in a single linear pass and replaces technical tokens with collision-free
/// indexed placeholders such as `<__GL_0__>`.
pub fn protect_tokens(text: &str) -> ProtectedText {
    protect_tokens_with_glossary(text, &[])
}

#[derive(Debug, Clone)]
struct PreparedCustomRule {
    term_lower: String,
    term_chars: usize,
    replacement: String,
    starts_alnum: bool,
    ends_alnum: bool,
}

fn prepare_custom_rules(custom_glossary: &[GlossaryRule]) -> Vec<PreparedCustomRule> {
    let mut prepared: Vec<PreparedCustomRule> = custom_glossary
        .iter()
        .filter_map(|rule| {
            let normalized = rule.term.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized.is_empty() {
                return None;
            }
            let first = normalized.chars().next()?;
            let last = normalized.chars().last()?;
            let term_chars = normalized.chars().count();
            Some(PreparedCustomRule {
                term_lower: normalized.to_lowercase(),
                term_chars,
                replacement: rule.replacement.trim().to_owned(),
                starts_alnum: first.is_alphanumeric(),
                ends_alnum: last.is_alphanumeric(),
            })
        })
        .collect();
    prepared.sort_by(|a, b| {
        b.term_chars
            .cmp(&a.term_chars)
            .then_with(|| b.term_lower.len().cmp(&a.term_lower.len()))
    });
    prepared
}

fn scan_custom_glossary_term(
    text: &str,
    start: usize,
    prev: Option<char>,
    rules: &[PreparedCustomRule],
) -> Option<(usize, String)> {
    if rules.is_empty() {
        return None;
    }
    let rest = &text[start..];
    for rule in rules {
        if rule.starts_alnum {
            if !is_word_boundary(prev) {
                continue;
            }
        } else if !is_token_boundary(prev) {
            continue;
        }

        let mut iter = rest.char_indices();
        let mut end_rel = None;
        for count in 1..=rule.term_chars {
            match iter.next() {
                Some((idx, ch)) => {
                    if count == rule.term_chars {
                        end_rel = Some(idx + ch.len_utf8());
                    }
                }
                None => break,
            }
        }
        let Some(end) = end_rel else {
            continue;
        };

        let candidate = &rest[..end];
        if candidate.to_lowercase() != rule.term_lower {
            continue;
        }

        if rule.ends_alnum {
            let next = rest[end..].chars().next();
            if !(is_word_end_boundary(next) && next != Some('-')) {
                continue;
            }
        }

        let restored = if rule.replacement.is_empty() {
            candidate.to_owned()
        } else {
            rule.replacement.clone()
        };
        return Some((start + end, restored));
    }
    None
}

/// Scans `text` in a single linear pass, applying user `custom_glossary` rules before built-in
/// glossary rules, and replaces protected tokens with collision-free placeholders.
pub fn protect_tokens_with_glossary(text: &str, custom_glossary: &[GlossaryRule]) -> ProtectedText {
    let prefix = choose_safe_prefix(text);
    let prepared_rules = prepare_custom_rules(custom_glossary);
    let mut masked = String::with_capacity(text.len());
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let prev = previous_char(text, i);

        // 1. Fenced code block (``` or ~~~) at start of line.
        if (i == 0 || prev == Some('\n')) && is_fence_start(&text[i..]) {
            let end = scan_fenced_block(text, i);
            push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
            i = end;
            continue;
        }

        // 2. Inline backtick code span (`code` or ``code``).
        if bytes[i] == b'`' {
            if let Some(end) = scan_inline_backticks(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // 3. URLs (http://, https://, ws://, wss://, ftp://, file://).
        if is_token_boundary(prev) {
            if let Some(end) = scan_url(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // 4. File paths (Windows drive, %ENV%, ./relative, ~/home, or multi-segment/extension paths).
        if is_token_boundary(prev) {
            if let Some(end) = scan_file_path(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // 5. CLI flags (--workspace-status, --flag=value, -rf, -D).
        if is_cli_flag_boundary(prev) {
            if let Some(end) = scan_cli_flag(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // 6a. User custom glossary rules (longest-first, overrides built-in glossary).
        if let Some((end, replacement)) = scan_custom_glossary_term(text, i, prev, &prepared_rules)
        {
            push_placeholder(&mut masked, &mut tokens, &prefix, &replacement);
            i = end;
            continue;
        }

        // 6b. Curated developer glossary phrases (case-insensitive, whole-word).
        if is_word_boundary(prev) {
            if let Some(end) = scan_glossary_term(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // 7. Code identifiers (camelCase, PascalCase, snake_case, SCREAMING_SNAKE, scoped Foo::bar).
        if is_word_boundary(prev) && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            if let Some(end) = scan_code_identifier(text, i) {
                push_placeholder(&mut masked, &mut tokens, &prefix, &text[i..end]);
                i = end;
                continue;
            }
        }

        // Advance one UTF-8 character verbatim.
        let Some(ch) = text.get(i..).and_then(|s| s.chars().next()) else {
            break;
        };
        masked.push(ch);
        i += ch.len_utf8();
    }

    ProtectedText {
        masked_text: masked,
        prefix,
        tokens,
    }
}

/// Restores masked placeholders in `translated` back to their original spelling.
///
/// Tolerates case drift (`<__gl_0__>`) and minor whitespace inserted around angle brackets,
/// underscores, or index digits (`< __GL_0__ >`, `<__GL_ 0 __>`).
pub fn restore_tokens(translated: &str, protected: &ProtectedText) -> String {
    if protected.tokens.is_empty() {
        return translated.to_owned();
    }

    let mut out = String::with_capacity(translated.len());
    let bytes = translated.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if let Some((end, token_idx)) = match_placeholder(translated, i, &protected.prefix) {
            if let Some(original) = protected.tokens.get(token_idx) {
                out.push_str(original);
                i = end;
                continue;
            }
        }

        let Some(ch) = translated.get(i..).and_then(|s| s.chars().next()) else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Removes Tech-Safe technical tokens from `text`, replacing each masked token with a space.
/// Used by language detection so technical jargon does not skew natural-language scoring.
pub fn strip_tech_tokens(text: &str) -> String {
    let protected = protect_tokens(text);
    if protected.tokens.is_empty() {
        return protected.masked_text;
    }

    let mut out = String::with_capacity(protected.masked_text.len());
    let bytes = protected.masked_text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if let Some((end, _)) = match_placeholder(&protected.masked_text, i, &protected.prefix) {
            out.push(' ');
            i = end;
            continue;
        }
        let Some(ch) = protected
            .masked_text
            .get(i..)
            .and_then(|s| s.chars().next())
        else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn choose_safe_prefix(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains(&DEFAULT_PREFIX.to_ascii_lowercase()) {
        return DEFAULT_PREFIX.to_owned();
    }

    let mut counter: u32 = 1;
    loop {
        let candidate = format!("__GL{counter}_");
        if !lower.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        counter += 1;
    }
}

fn push_placeholder(masked: &mut String, tokens: &mut Vec<String>, prefix: &str, original: &str) {
    let idx = tokens.len();
    tokens.push(original.to_owned());
    masked.push('<');
    masked.push_str(prefix);
    masked.push_str(&idx.to_string());
    masked.push_str("__>");
}

fn previous_char(text: &str, idx: usize) -> Option<char> {
    if idx == 0 {
        None
    } else {
        text[..idx].chars().next_back()
    }
}

fn is_token_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => {
            ch.is_whitespace() || matches!(ch, '(' | '[' | '{' | '<' | '"' | '\'' | ',' | ';')
        }
    }
}

fn is_cli_flag_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => ch.is_whitespace() || matches!(ch, '(' | '[' | '{' | '"' | '\'' | ','),
    }
}

fn is_word_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => !(ch.is_alphanumeric() || ch == '_' || ch == '-'),
    }
}

fn is_word_end_boundary(next: Option<char>) -> bool {
    match next {
        None => true,
        Some(ch) => !(ch.is_alphanumeric() || ch == '_'),
    }
}

fn is_fence_start(slice: &str) -> bool {
    let trimmed = slice.trim_start_matches([' ', '\t']);
    trimmed.starts_with("```") || trimmed.starts_with("~~~")
}

fn scan_fenced_block(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    let trimmed = rest.trim_start_matches([' ', '\t']);
    let marker = trimmed.chars().next().unwrap_or('`');
    let fence_len = trimmed.chars().take_while(|&c| c == marker).count();

    let mut offset = match rest.find('\n') {
        Some(nl) => nl + 1,
        None => return text.len(),
    };

    while offset < rest.len() {
        let line_end = rest[offset..]
            .find('\n')
            .map(|rel| offset + rel)
            .unwrap_or(rest.len());
        let line = rest[offset..line_end].trim();
        let close_len = line.chars().take_while(|&c| c == marker).count();
        if close_len >= fence_len && line[close_len..].is_empty() {
            return start + line_end;
        }
        offset = if line_end < rest.len() {
            line_end + 1
        } else {
            rest.len()
        };
    }

    text.len()
}

fn scan_inline_backticks(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let tick_count = bytes[start..].iter().take_while(|&&b| b == b'`').count();
    let mut pos = start + tick_count;

    while pos < bytes.len() {
        if bytes[pos] == b'\n' {
            return None;
        }
        if bytes[pos] == b'`' {
            let run = bytes[pos..].iter().take_while(|&&b| b == b'`').count();
            if run == tick_count {
                return Some(pos + run);
            }
            pos += run;
            continue;
        }
        pos += 1;
    }

    None
}

fn scan_url(text: &str, start: usize) -> Option<usize> {
    let rest = &text[start..];
    let has_scheme = URL_SCHEMES.iter().any(|scheme| {
        rest.len() > scheme.len()
            && rest
                .get(..scheme.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
    });
    if !has_scheme {
        return None;
    }

    let mut end = start;
    for ch in rest.chars() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>') {
            break;
        }
        end += ch.len_utf8();
    }

    end = trim_trailing_sentence_punct(text, start, end);
    (end > start).then_some(end)
}

fn scan_file_path(text: &str, start: usize) -> Option<usize> {
    let rest = &text[start..];
    let bytes = rest.as_bytes();
    if bytes.len() < 3 {
        return None;
    }

    let is_windows_drive =
        bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    let is_env_path = bytes[0] == b'%' && rest[1..].find('%').is_some_and(|p| p >= 2);
    let is_explicit_prefix = rest.starts_with("./")
        || rest.starts_with("../")
        || rest.starts_with("~/")
        || rest.starts_with(".\\")
        || rest.starts_with("..\\");
    let is_unix_abs = bytes[0] == b'/' && bytes[1].is_ascii_alphanumeric();

    let mut end = start;
    for ch in rest.chars() {
        if ch.is_whitespace()
            || matches!(
                ch,
                '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}'
            )
        {
            break;
        }
        if !ch.is_ascii() {
            return None;
        }
        end += ch.len_utf8();
    }

    end = trim_trailing_sentence_punct(text, start, end);
    let candidate = &text[start..end];
    if candidate.len() < 3 {
        return None;
    }

    if is_windows_drive || is_explicit_prefix {
        return Some(end);
    }

    if is_env_path && (candidate.contains('\\') || candidate.contains('/')) {
        return Some(end);
    }

    let slash_count = candidate
        .bytes()
        .filter(|&b| b == b'/' || b == b'\\')
        .count();
    if slash_count == 0 {
        return None;
    }

    // Require at least two path separators or a known file extension so prose like "and/or" is not masked.
    let lower = candidate.to_ascii_lowercase();
    let has_known_ext = PATH_EXTENSIONS.iter().any(|ext| lower.ends_with(ext));
    if (is_unix_abs && (slash_count >= 2 || has_known_ext)) || slash_count >= 2 || has_known_ext {
        return Some(end);
    }

    None
}

fn scan_cli_flag(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes[start] != b'-' || start + 1 >= bytes.len() {
        return None;
    }

    if bytes[start + 1] == b'-' {
        // Long flag: --foo, --workspace-status, --manifest-path=src/Cargo.toml
        if start + 2 >= bytes.len() || !bytes[start + 2].is_ascii_alphabetic() {
            return None;
        }
        let mut pos = start + 3;
        while pos < bytes.len()
            && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'-' || bytes[pos] == b'_')
        {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] == b'=' {
            pos += 1;
            while pos < bytes.len()
                && !bytes[pos].is_ascii_whitespace()
                && !matches!(bytes[pos], b',' | b';' | b')' | b']' | b'}' | b'"' | b'\'')
            {
                pos += 1;
            }
        }
        return Some(trim_trailing_sentence_punct(text, start, pos));
    }

    // Short flag: -rf, -D, -v (1..=6 ASCII letters, followed by a boundary).
    if !bytes[start + 1].is_ascii_alphabetic() {
        return None;
    }
    let mut pos = start + 2;
    while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
        pos += 1;
    }
    let flag_len = pos - (start + 1);
    if flag_len > 6 {
        return None;
    }
    let next = text[pos..].chars().next();
    if is_word_end_boundary(next) && next != Some('-') {
        Some(pos)
    } else {
        None
    }
}

fn scan_glossary_term(text: &str, start: usize) -> Option<usize> {
    let rest = &text[start..];
    for term in DEV_GLOSSARY_TERMS {
        if rest.len() < term.len() || !rest.is_char_boundary(term.len()) {
            continue;
        }
        if rest[..term.len()].eq_ignore_ascii_case(term) {
            let next = rest[term.len()..].chars().next();
            if is_word_end_boundary(next) && next != Some('-') {
                return Some(start + term.len());
            }
        }
    }
    None
}

fn scan_code_identifier(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut pos = start;
    let mut saw_scope = false;

    loop {
        let seg_start = pos;
        while pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
            pos += 1;
        }
        if pos == seg_start {
            break;
        }
        if pos + 2 < bytes.len()
            && bytes[pos] == b':'
            && bytes[pos + 1] == b':'
            && (bytes[pos + 2].is_ascii_alphabetic() || bytes[pos + 2] == b'_')
        {
            saw_scope = true;
            pos += 2;
            continue;
        }
        break;
    }

    let next = text[pos..].chars().next();
    if !is_word_end_boundary(next) {
        return None;
    }

    let token = &text[start..pos];
    if saw_scope || is_technical_identifier(token) {
        Some(pos)
    } else {
        None
    }
}

fn is_technical_identifier(token: &str) -> bool {
    if token.len() < 2 {
        return false;
    }

    // snake_case or SCREAMING_SNAKE (must have an underscore and at least one ASCII letter).
    if token.contains('_') {
        let has_alpha = token.bytes().any(|b| b.is_ascii_alphabetic());
        let has_inner_underscore = token.trim_matches('_').contains('_');
        return has_alpha && (has_inner_underscore || token.starts_with('_'));
    }

    let bytes = token.as_bytes();
    let has_lower = bytes.iter().any(u8::is_ascii_lowercase);
    let has_upper = bytes.iter().any(u8::is_ascii_uppercase);
    if !has_lower || !has_upper {
        return false;
    }

    // camelCase: starts lowercase and transitions to uppercase.
    if bytes[0].is_ascii_lowercase() {
        return true;
    }

    // PascalCase: starts uppercase, then either has lowercase -> uppercase transition
    // (e.g. TranslatorService, WebView2) or 2+ leading uppercase followed by lowercase
    // (e.g. UIAutomation, SQLite).
    let has_lower_to_upper = bytes
        .windows(2)
        .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
    let has_acronym_prefix = bytes.len() >= 3
        && bytes[0].is_ascii_uppercase()
        && bytes[1].is_ascii_uppercase()
        && bytes[2..].iter().any(u8::is_ascii_lowercase);

    has_lower_to_upper || has_acronym_prefix
}

fn trim_trailing_sentence_punct(text: &str, start: usize, mut end: usize) -> usize {
    let bytes = text.as_bytes();
    while end > start {
        let last = bytes[end - 1];
        if matches!(
            last,
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b')' | b']' | b'}'
        ) {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

/// Matches `<__GL_0__>` tolerating case drift and optional whitespace around brackets,
/// underscores, and index digits.
fn match_placeholder(text: &str, start: usize, prefix: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut pos = start;
    let has_open_bracket = if bytes.get(pos) == Some(&b'<') {
        pos += 1;
        skip_spaces(bytes, &mut pos);
        true
    } else {
        false
    };

    // Match each character of `prefix` (e.g. "__GL_") case-insensitively, allowing spaces
    // around underscores that translation engines sometimes introduce, without consuming
    // whitespace before the first character of a bare (unbracketed) placeholder.
    for (idx, expected) in prefix.bytes().enumerate() {
        if expected == b'_' && (has_open_bracket || idx > 0) {
            skip_spaces(bytes, &mut pos);
        }
        let actual = *bytes.get(pos)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return None;
        }
        pos += 1;
        if expected == b'_' {
            skip_spaces(bytes, &mut pos);
        }
    }

    let digit_start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    if pos == digit_start {
        return None;
    }
    let idx: usize = text[digit_start..pos].parse().ok()?;

    // Match closing "__" with optional whitespace.
    for _ in 0..2 {
        skip_spaces(bytes, &mut pos);
        if bytes.get(pos) != Some(&b'_') {
            return None;
        }
        pos += 1;
    }

    if has_open_bracket {
        skip_spaces(bytes, &mut pos);
        if bytes.get(pos) != Some(&b'>') {
            return None;
        }
        pos += 1;
    }

    Some((pos, idx))
}

fn skip_spaces(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t') {
        *pos += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_restores_all_technical_token_classes() {
        let input = "Run `cargo test` with --manifest-path=src/Cargo.toml and -rf on https://example.com/api/v1/retry. Ensure retry handler is idempotent in TranslatorService using tech_safe, SCREAMING_SNAKE, and camelCase.";
        let protected = protect_tokens(input);

        assert!(protected.tokens.contains(&"`cargo test`".to_owned()));
        assert!(protected
            .tokens
            .contains(&"--manifest-path=src/Cargo.toml".to_owned()));
        assert!(protected.tokens.contains(&"-rf".to_owned()));
        assert!(protected
            .tokens
            .contains(&"https://example.com/api/v1/retry".to_owned()));
        assert!(protected.tokens.contains(&"retry handler".to_owned()));
        assert!(protected.tokens.contains(&"idempotent".to_owned()));
        assert!(protected.tokens.contains(&"TranslatorService".to_owned()));
        assert!(protected.tokens.contains(&"tech_safe".to_owned()));
        assert!(protected.tokens.contains(&"SCREAMING_SNAKE".to_owned()));
        assert!(protected.tokens.contains(&"camelCase".to_owned()));

        assert_eq!(restore_tokens(&protected.masked_text, &protected), input);
    }

    #[test]
    fn masks_all_required_dev_glossary_terms_preserving_original_case() {
        let terms = [
            "Retry Handler",
            "idempotent",
            "Webhook",
            "payload",
            "race condition",
            "throughput",
            "concurrency",
            "deprecated",
            "deadlock",
            "middleware",
        ];
        for term in terms {
            let sentence = format!("Check the {term} behavior.");
            let protected = protect_tokens(&sentence);
            assert_eq!(protected.tokens, vec![term.to_owned()], "term: {term}");
            assert_eq!(protected.masked_text, "Check the <__GL_0__> behavior.");
            assert_eq!(restore_tokens(&protected.masked_text, &protected), sentence);
        }
    }

    #[test]
    fn disambiguates_placeholder_prefix_on_literal_collision() {
        let input = "Literal <__GL_0__> appears beside webhook and camelCase.";
        let protected = protect_tokens(input);
        assert_ne!(protected.prefix, DEFAULT_PREFIX);
        assert!(protected
            .masked_text
            .contains(&format!("<{}0__>", protected.prefix)));
        assert!(!protected.masked_text.contains("<__GL_0__>"));
        assert!(protected.tokens.contains(&"webhook".to_owned()));
        assert!(protected.tokens.contains(&"camelCase".to_owned()));

        let simulated = protected
            .masked_text
            .replace("appears beside", "muncul di samping");
        let restored = restore_tokens(&simulated, &protected);
        assert_eq!(
            restored,
            "Literal <__GL_0__> muncul di samping webhook and camelCase."
        );
    }

    #[test]
    fn restores_placeholders_with_case_and_spacing_drift() {
        let protected = protect_tokens("Keep webhook and retry handler intact.");
        assert_eq!(protected.tokens, vec!["webhook", "retry handler"]);

        let drifted = "Pertahankan <__gl_0__> dan < __GL_ 1 __ > tetap utuh.";
        assert_eq!(
            restore_tokens(drifted, &protected),
            "Pertahankan webhook dan retry handler tetap utuh."
        );

        let extra_underscore_spaces = "Cek < _ _ gl_0 _ _ > dan __GL_1__ selesai.";
        assert_eq!(
            restore_tokens(extra_underscore_spaces, &protected),
            "Cek webhook dan retry handler selesai."
        );
    }

    #[test]
    fn does_not_mask_ordinary_capitalized_words_or_prose_slashes() {
        let input = "Hello world, choose casual/formal or yes/no today.";
        let protected = protect_tokens(input);
        assert!(protected.is_empty());
        assert_eq!(protected.masked_text, input);
    }

    #[test]
    fn masks_windows_and_unix_file_paths() {
        let input = "Open C:\\Users\\dev\\config.json or %APPDATA%\\Gliss\\wordbook.db and src-tauri/src/ipc.rs now.";
        let protected = protect_tokens(input);
        assert_eq!(
            protected.tokens,
            vec![
                "C:\\Users\\dev\\config.json",
                "%APPDATA%\\Gliss\\wordbook.db",
                "src-tauri/src/ipc.rs"
            ]
        );
        assert_eq!(restore_tokens(&protected.masked_text, &protected), input);
    }

    #[test]
    fn strips_tech_tokens_cleanly_for_language_detection() {
        let stripped =
            strip_tech_tokens("Tolong cek `retry_handler` di https://api.dev/v1 segera.");
        assert!(!stripped.contains("retry_handler"));
        assert!(!stripped.contains("https://"));
        assert!(stripped.contains("Tolong cek"));
        assert!(stripped.contains("segera."));
    }

    #[test]
    fn protects_multibyte_cjk_korean_and_arabic_without_char_boundary_panics() {
        for sample in [
            "こんにちは世界",
            "안녕하세요 https://gliss.dev/docs で --verbose を確認",
            "مرحبا بالعالم `retry_handler`",
            "简体中文テスト cargo_clippy",
        ] {
            let protected = protect_tokens(sample);
            assert_eq!(restore_tokens(&protected.masked_text, &protected), sample);
        }
    }

    #[test]
    fn custom_glossary_supports_longest_first_overrides_replacements_and_utf8() {
        let rules = vec![
            GlossaryRule {
                term: "Gliss".to_owned(),
                replacement: String::new(),
            },
            GlossaryRule {
                term: "Gliss Core".to_owned(),
                replacement: "Inti Gliss".to_owned(),
            },
            GlossaryRule {
                term: "retry handler".to_owned(),
                replacement: "penangan retry khusus".to_owned(),
            },
            GlossaryRule {
                term: "Café Latte".to_owned(),
                replacement: "Kopi Susu".to_owned(),
            },
        ];

        let input = "Gliss Core handles retry handler and café latte with Gliss!";
        let protected = protect_tokens_with_glossary(input, &rules);
        assert_eq!(
            protected.tokens,
            vec!["Inti Gliss", "penangan retry khusus", "Kopi Susu", "Gliss"]
        );
        assert_eq!(
            restore_tokens(&protected.masked_text, &protected),
            "Inti Gliss handles penangan retry khusus and Kopi Susu with Gliss!"
        );
    }

    #[test]
    fn preserves_multibyte_unicode_and_emoji_without_panicking() {
        let input = "Café naïve résumé 🚀👩🏽‍💻 日本語テスト `cargo test` --flag=1 https://example.com/ok retry handler!";
        let protected = protect_tokens(input);
        assert!(protected.tokens.contains(&"`cargo test`".to_owned()));
        assert!(protected.tokens.contains(&"--flag=1".to_owned()));
        assert!(protected
            .tokens
            .contains(&"https://example.com/ok".to_owned()));
        assert!(protected.tokens.contains(&"retry handler".to_owned()));
        assert_eq!(restore_tokens(&protected.masked_text, &protected), input);

        let stripped = strip_tech_tokens(input);
        assert!(stripped.contains("Café naïve résumé"));
        assert!(stripped.contains("🚀👩🏽‍💻"));
        assert!(stripped.contains("日本語テスト"));
        assert!(!stripped.contains("cargo test"));
        assert!(!stripped.contains("https://example.com/ok"));
    }
}
