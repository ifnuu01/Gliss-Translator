//! Lightweight English vs Indonesian language detection for auto-direction suggestions.
//!
//! Strips Tech-Safe technical tokens before evaluating natural-language words, requires at least
//! two natural-language words, and returns a direction only when confidence clears the threshold.

use crate::config::Direction;
use crate::translator::tech_shield::strip_tech_tokens;

const MIN_NATURAL_WORDS: usize = 2;
const MIN_TOTAL_SIGNAL: f32 = 1.5;
const MIN_SIGNAL_MARGIN: f32 = 1.0;
const MIN_DOMINANCE_RATIO: f32 = 0.70;

/// High-signal Indonesian function words and everyday terms rarely found in English prose.
const ID_WORDS: &[&str] = &[
    "yang",
    "dan",
    "di",
    "ke",
    "dari",
    "ini",
    "itu",
    "dengan",
    "untuk",
    "pada",
    "tidak",
    "bisa",
    "sudah",
    "belum",
    "akan",
    "juga",
    "atau",
    "tapi",
    "tetapi",
    "karena",
    "kalau",
    "jika",
    "saya",
    "aku",
    "kamu",
    "anda",
    "kita",
    "kami",
    "mereka",
    "dia",
    "ada",
    "jadi",
    "lagi",
    "masih",
    "harus",
    "boleh",
    "mau",
    "ingin",
    "tolong",
    "terima",
    "kasih",
    "selamat",
    "pagi",
    "siang",
    "sore",
    "malam",
    "mohon",
    "silakan",
    "coba",
    "cek",
    "banget",
    "aja",
    "saja",
    "udah",
    "gak",
    "ga",
    "nggak",
    "enggak",
    "bukan",
    "jangan",
    "semua",
    "setiap",
    "beberapa",
    "banyak",
    "sedikit",
    "baru",
    "lama",
    "cepat",
    "lambat",
    "lebih",
    "paling",
    "sangat",
    "sekali",
    "sedang",
    "telah",
    "perlu",
    "dapat",
    "sekarang",
    "nanti",
    "kemarin",
    "besok",
    "hari",
    "waktu",
    "cara",
    "bagian",
    "masalah",
    "ubah",
    "kirim",
    "simpan",
    "buka",
    "tutup",
    "hapus",
    "cari",
    "buat",
    "pakai",
    "gunakan",
    "lihat",
    "tulis",
    "baca",
    "ambil",
    "beri",
    "tahu",
    "punya",
    "sama",
    "seperti",
    "tentang",
    "antara",
    "setelah",
    "sebelum",
    "saat",
    "ketika",
    "sambil",
    "supaya",
    "agar",
    "namun",
    "meskipun",
    "walaupun",
    "sehingga",
    "maka",
    "oleh",
    "bagi",
    "tanpa",
    "dalam",
    "luar",
    "atas",
    "bawah",
    "depan",
    "belakang",
    "sini",
    "situ",
    "sana",
    "apa",
    "siapa",
    "kapan",
    "dimana",
    "mengapa",
    "kenapa",
    "bagaimana",
    "berapa",
    "gimana",
    "dong",
    "deh",
    "nih",
    "sih",
    "kok",
    "yuk",
    "ya",
    "baik",
    "benar",
    "salah",
    "maaf",
    "permisi",
    "halo",
    "segera",
    "beserta",
    "pastikan",
    "jalankan",
    "hasil",
    "proses",
    "pesan",
    "balas",
    "tolong",
    "bantu",
    "bantuan",
];

/// High-signal English words not commonly borrowed directly into Indonesian sentences.
const EN_WORDS: &[&str] = &[
    "the",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "have",
    "has",
    "had",
    "do",
    "does",
    "did",
    "will",
    "would",
    "shall",
    "should",
    "can",
    "could",
    "may",
    "might",
    "must",
    "and",
    "or",
    "but",
    "if",
    "then",
    "else",
    "when",
    "while",
    "where",
    "what",
    "which",
    "who",
    "whom",
    "whose",
    "why",
    "how",
    "this",
    "that",
    "these",
    "those",
    "with",
    "from",
    "into",
    "onto",
    "upon",
    "about",
    "above",
    "below",
    "between",
    "through",
    "during",
    "before",
    "after",
    "under",
    "over",
    "without",
    "within",
    "against",
    "across",
    "for",
    "of",
    "to",
    "in",
    "on",
    "at",
    "by",
    "as",
    "not",
    "no",
    "yes",
    "all",
    "any",
    "some",
    "each",
    "every",
    "many",
    "much",
    "more",
    "most",
    "other",
    "another",
    "such",
    "only",
    "just",
    "also",
    "very",
    "too",
    "here",
    "there",
    "now",
    "still",
    "already",
    "yet",
    "never",
    "always",
    "often",
    "please",
    "thank",
    "thanks",
    "hello",
    "sorry",
    "need",
    "want",
    "make",
    "get",
    "got",
    "take",
    "give",
    "keep",
    "let",
    "put",
    "use",
    "used",
    "using",
    "try",
    "check",
    "find",
    "show",
    "open",
    "close",
    "save",
    "delete",
    "change",
    "work",
    "works",
    "working",
    "you",
    "your",
    "we",
    "our",
    "they",
    "their",
    "he",
    "she",
    "it",
    "its",
    "my",
    "me",
    "him",
    "her",
    "us",
    "them",
    "because",
    "since",
    "until",
    "unless",
    "although",
    "though",
    "however",
    "therefore",
    "instead",
    "whether",
    "both",
    "either",
    "neither",
    "cannot",
    "ensure",
    "ensures",
    "avoid",
    "avoids",
    "morning",
    "afternoon",
    "evening",
    "night",
    "good",
    "great",
    "sure",
    "right",
    "wrong",
    "next",
    "last",
    "first",
    "today",
    "tomorrow",
    "yesterday",
    "help",
    "looks",
    "seems",
    "think",
    "know",
    "maybe",
    "probably",
    "actually",
    "really",
    "don't",
    "doesn't",
    "didn't",
    "won't",
    "wouldn't",
    "can't",
    "couldn't",
    "shouldn't",
    "isn't",
    "aren't",
    "wasn't",
    "weren't",
    "haven't",
    "hasn't",
    "it's",
    "that's",
    "there's",
    "we're",
    "you're",
    "they're",
    "i'm",
    "i've",
    "we've",
    "none",
    "existing",
    "remain",
    "remains",
    "fully",
    "changes",
    "breaking",
    "support",
    "supports",
    "default",
    "enable",
    "enabled",
    "disable",
    "disabled",
    "update",
    "updated",
    "remove",
    "removed",
    "return",
    "returns",
    "compatible",
    "backwards",
    "backward",
    "layout",
    "schema",
    "contracts",
];

/// Evaluates at least two natural-language words after stripping Tech-Safe tokens and returns a
/// suggested translation direction only when the confidence threshold is met.
///
/// - English source text suggests `Direction::EnId`.
/// - Indonesian source text suggests `Direction::IdEn`.
pub fn detect_en_or_id(text: &str) -> Option<Direction> {
    let cleaned = strip_tech_tokens(text);
    let words = extract_natural_words(&cleaned);
    if words.len() < MIN_NATURAL_WORDS {
        return None;
    }

    let mut en_score: f32 = 0.0;
    let mut id_score: f32 = 0.0;

    for word in &words {
        let is_id = ID_WORDS.contains(&word.as_str());
        let is_en = EN_WORDS.contains(&word.as_str());

        if is_id {
            id_score += 1.0;
        }
        if is_en {
            en_score += 1.0;
        }
        if !is_id && !is_en {
            id_score += indonesian_morphology_score(word);
            en_score += english_morphology_score(word);
        }
    }

    let total_signal = en_score + id_score;
    if total_signal < MIN_TOTAL_SIGNAL {
        return None;
    }

    let (direction, winner, loser) = if en_score > id_score {
        (Direction::EnId, en_score, id_score)
    } else if id_score > en_score {
        (Direction::IdEn, id_score, en_score)
    } else {
        return None;
    };

    let dominance = winner / total_signal;
    let margin = winner - loser;
    if dominance >= MIN_DOMINANCE_RATIO && margin >= MIN_SIGNAL_MARGIN {
        Some(direction)
    } else {
        None
    }
}

/// Respects `direction_locked_by_user`: returns `None` when the user manually locked direction,
/// otherwise delegates to [`detect_en_or_id`].
pub fn suggest_direction(text: &str, direction_locked_by_user: bool) -> Option<Direction> {
    if direction_locked_by_user {
        return None;
    }
    detect_en_or_id(text)
}

fn extract_natural_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for raw in text.split(|ch: char| !(ch.is_alphabetic() || ch == '\'')) {
        let trimmed = raw.trim_matches('\'');
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().any(char::is_alphabetic) {
            words.push(trimmed.to_lowercase());
        }
    }
    words
}

fn indonesian_morphology_score(word: &str) -> f32 {
    if word.len() < 5 {
        return 0.0;
    }
    if word.ends_with("nya")
        || word.ends_with("kan")
        || word.ends_with("lah")
        || word.ends_with("kah")
        || word.starts_with("meng")
        || word.starts_with("meny")
        || word.starts_with("memb")
        || word.starts_with("mend")
        || word.starts_with("peng")
        || word.starts_with("peny")
        || word.starts_with("diper")
    {
        return 0.75;
    }
    0.0
}

fn english_morphology_score(word: &str) -> f32 {
    if word.contains('\'') {
        return 0.75;
    }
    if word.len() < 5 {
        return 0.0;
    }
    if word.ends_with("tion")
        || word.ends_with("sion")
        || word.ends_with("ment")
        || word.ends_with("ness")
        || word.ends_with("able")
        || word.ends_with("ible")
        || word.ends_with("ight")
    {
        return 0.75;
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_english_prose_even_with_tech_tokens() {
        let sample =
            "Please make sure the retry handler is idempotent before deploying `TranslatorService`.";
        assert_eq!(detect_en_or_id(sample), Some(Direction::EnId));
    }

    #[test]
    fn detects_indonesian_prose_even_with_tech_tokens() {
        let sample =
            "Tolong cek apakah retry handler sudah idempotent sebelum deploy ke https://api.prod.internal.";
        assert_eq!(detect_en_or_id(sample), Some(Direction::IdEn));
    }

    #[test]
    fn returns_none_for_fewer_than_two_natural_words() {
        assert_eq!(detect_en_or_id("hello"), None);
        assert_eq!(detect_en_or_id("selamat"), None);
        assert_eq!(detect_en_or_id("retry handler `foo_bar` --flag"), None);
        assert_eq!(detect_en_or_id("Tolong `cargo_test`"), None);
    }

    #[test]
    fn returns_none_when_confidence_threshold_not_met() {
        assert_eq!(detect_en_or_id("alpha beta gamma"), None);
        assert_eq!(detect_en_or_id("the yang and dan"), None);
    }

    #[test]
    fn respects_user_direction_lock() {
        let sample = "Tolong kirim pembaruan ini ke tim segera.";
        assert_eq!(suggest_direction(sample, true), None);
        assert_eq!(suggest_direction(sample, false), Some(Direction::IdEn));
    }

    #[test]
    fn detects_technical_english_prose_with_expanded_vocabulary() {
        let sample = "None. Existing schema contracts remain fully backwards compatible.";
        assert_eq!(detect_en_or_id(sample), Some(Direction::EnId));
    }
}
