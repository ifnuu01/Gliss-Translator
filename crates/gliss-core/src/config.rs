//! Lightweight persistence for `%APPDATA%\Gliss\config.json`.
//!
//! Writes are atomic: the payload is written to `config.json.tmp`, flushed to disk, then renamed
//! over `config.json`. A missing file yields defaults. A corrupt file is moved aside to
//! `config.json.corrupt` so the user's data is never silently destroyed, and defaults are used.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CONFIG_DIR_NAME: &str = "Gliss";
pub const CONFIG_FILE_NAME: &str = "config.json";

pub const DOCK_Y_RATIO_MIN: f64 = 0.05;
pub const DOCK_Y_RATIO_MAX: f64 = 0.92;
pub const DOCK_Y_RATIO_DEFAULT: f64 = 0.56;

pub const DEFAULT_SOURCE_LANG: &str = "auto";
pub const DEFAULT_TARGET_LANG: &str = "id";
pub const DEFAULT_SECONDARY_TARGET_LANG: &str = "en";
pub const DEFAULT_OCR_LANGUAGE: &str = "auto";
pub const MAX_RECENT_LANGUAGES: usize = 6;
pub const MAX_CUSTOM_GLOSSARY_RULES: usize = 200;

/// User-defined Tech-Safe glossary rule protecting `term` verbatim or normalizing it to `replacement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlossaryRule {
    pub term: String,
    #[serde(default)]
    pub replacement: String,
}

/// Metadata for a curated translation language supported by Gliss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportedLanguageSpec {
    pub code: &'static str,
    pub display_name: &'static str,
    pub allow_as_target: bool,
}

/// Curated 18-entry language catalog matching `src/lib/languages.ts`.
pub const SUPPORTED_LANGUAGES: &[SupportedLanguageSpec] = &[
    SupportedLanguageSpec {
        code: "auto",
        display_name: "Auto Detect",
        allow_as_target: false,
    },
    SupportedLanguageSpec {
        code: "en",
        display_name: "English",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "id",
        display_name: "Indonesian",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "ja",
        display_name: "Japanese",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "ko",
        display_name: "Korean",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "zh-CN",
        display_name: "Chinese (Simplified)",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "zh-TW",
        display_name: "Chinese (Traditional)",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "es",
        display_name: "Spanish",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "fr",
        display_name: "French",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "de",
        display_name: "German",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "ar",
        display_name: "Arabic",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "ru",
        display_name: "Russian",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "pt",
        display_name: "Portuguese",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "th",
        display_name: "Thai",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "vi",
        display_name: "Vietnamese",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "nl",
        display_name: "Dutch",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "it",
        display_name: "Italian",
        allow_as_target: true,
    },
    SupportedLanguageSpec {
        code: "hi",
        display_name: "Hindi",
        allow_as_target: true,
    },
];

/// Normalizes a language code into Gliss's canonical code (or `None` if unsupported).
pub fn normalize_language_code(raw: &str, allow_auto: bool) -> Option<String> {
    let trimmed = raw.trim().replace('_', "-");
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let canonical = match lower.as_str() {
        "auto" => {
            if allow_auto {
                "auto"
            } else {
                return None;
            }
        }
        "in" => "id",
        "zh" | "zh-cn" | "zh-hans" | "zh-sg" => "zh-CN",
        "zh-tw" | "zh-hant" | "zh-hk" | "zh-mo" => "zh-TW",
        other => {
            let base = other.split('-').next().unwrap_or(other);
            let mapped = if base == "in" { "id" } else { base };
            if mapped == "zh" {
                "zh-CN"
            } else {
                SUPPORTED_LANGUAGES
                    .iter()
                    .find(|spec| spec.code == mapped && (allow_auto || spec.allow_as_target))
                    .map(|spec| spec.code)?
            }
        }
    };

    if !allow_auto && canonical == "auto" {
        return None;
    }
    Some(canonical.to_owned())
}

pub fn is_supported_source_lang(code: &str) -> bool {
    normalize_language_code(code, true).is_some()
}

pub fn is_supported_target_lang(code: &str) -> bool {
    normalize_language_code(code, false).is_some()
}

pub fn language_display_name(code: &str) -> &'static str {
    if let Some(norm) = normalize_language_code(code, true) {
        if let Some(spec) = SUPPORTED_LANGUAGES.iter().find(|s| s.code == norm) {
            return spec.display_name;
        }
    }
    "Unknown"
}

fn default_source_lang() -> String {
    DEFAULT_SOURCE_LANG.to_owned()
}

fn default_target_lang() -> String {
    DEFAULT_TARGET_LANG.to_owned()
}

fn default_secondary_target_lang() -> String {
    DEFAULT_SECONDARY_TARGET_LANG.to_owned()
}

fn default_recent_languages() -> Vec<String> {
    vec!["en".to_owned(), "id".to_owned(), "ja".to_owned()]
}

fn default_ocr_language() -> String {
    DEFAULT_OCR_LANGUAGE.to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Direction {
    #[default]
    #[serde(rename = "en-id")]
    EnId,
    #[serde(rename = "id-en")]
    IdEn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReplyTone {
    #[default]
    Casual,
    Formal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockSide {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

fn default_fallback_to_gtx() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TranslationProvider {
    #[default]
    Gtx,
    Deepl,
    OpenaiCompatible,
    Gemini,
    Ollama,
}

/// Returns the user-facing provider label used in `TranslateResponse.provider_used` and
/// `ProviderTestResult.provider_label`.
pub fn provider_display_label(cfg: &AiProviderConfig) -> String {
    match cfg.provider {
        TranslationProvider::Gtx => "Google GTX".to_owned(),
        TranslationProvider::Deepl => "DeepL".to_owned(),
        TranslationProvider::Gemini => "Gemini".to_owned(),
        TranslationProvider::Ollama => "Ollama".to_owned(),
        TranslationProvider::OpenaiCompatible => infer_openai_compatible_label(&cfg.endpoint),
    }
}

fn infer_openai_compatible_label(endpoint: &str) -> String {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() {
        return "OpenAI-Compatible".to_owned();
    }
    let url = match reqwest::Url::parse(trimmed) {
        Ok(u) => u,
        Err(_) if !trimmed.contains("://") => {
            match reqwest::Url::parse(&format!("https://{trimmed}")) {
                Ok(u) => u,
                Err(_) => return "OpenAI-Compatible".to_owned(),
            }
        }
        Err(_) => return "OpenAI-Compatible".to_owned(),
    };
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return "OpenAI-Compatible".to_owned();
    };
    let matches_domain = |domain: &str| {
        host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    };
    if matches_domain("groq.com") {
        "Groq".to_owned()
    } else if matches_domain("deepseek.com") {
        "DeepSeek".to_owned()
    } else if matches_domain("openrouter.ai") {
        "OpenRouter".to_owned()
    } else if matches_domain("openai.com") {
        "OpenAI".to_owned()
    } else {
        "OpenAI-Compatible".to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EdgeDockConfig {
    pub enabled: bool,
    pub side: DockSide,
    pub y_ratio: f64,
    pub idle_edge_peek: bool,
}

impl Default for EdgeDockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            side: DockSide::Right,
            y_ratio: DOCK_Y_RATIO_DEFAULT,
            idle_edge_peek: false,
        }
    }
}

impl EdgeDockConfig {
    /// Returns a copy with `y_ratio` clamped into the visible `rcWork` band.
    pub fn sanitized(&self) -> Self {
        Self {
            y_ratio: clamp_dock_y_ratio(self.y_ratio),
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShortcutError {
    #[error("Shortcut cannot be empty.")]
    Empty,
    #[error("Invalid empty key segment in shortcut '{spec}'.")]
    EmptySegment { spec: String },
    #[error("Shortcut '{spec}' must contain exactly one primary key.")]
    MultiplePrimaryKeys { spec: String },
    #[error("Unsupported key '{token}' in shortcut '{spec}'.")]
    UnsupportedKey { token: String, spec: String },
    #[error(
        "Shortcut '{spec}' must include at least one modifier key (Ctrl, Alt, Shift, or Win)."
    )]
    MissingModifier { spec: String },
    #[error("Shortcut '{spec}' is missing a primary key (for example Q, W, or F8).")]
    MissingPrimaryKey { spec: String },
    #[error("Global shortcuts must use distinct key combinations.")]
    DuplicateBinding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
    pub key_label: String,
}

impl ParsedShortcut {
    pub fn canonical_label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        parts.push(&self.key_label);
        parts.join("+")
    }

    pub fn binding_tuple(&self) -> (bool, bool, bool, bool, u32) {
        (self.ctrl, self.alt, self.shift, self.win, self.vk)
    }
}

/// Parses a shortcut string such as `"Alt+Shift+Q"` or `"Ctrl+Alt+S"`.
///
/// Requires at least one modifier key (`Ctrl`, `Alt`, `Shift`, `Win`) and exactly one primary key
/// (`A..=Z`, `0..=9`, `F1..=F12`, or `Space`).
pub fn parse_shortcut(spec: &str) -> Result<ParsedShortcut, ShortcutError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(ShortcutError::Empty);
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut primary: Option<(u32, String)> = None;

    for raw_token in trimmed.split('+') {
        let token = raw_token.trim();
        if token.is_empty() {
            return Err(ShortcutError::EmptySegment {
                spec: trimmed.to_owned(),
            });
        }
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "win" | "meta" | "super" => win = true,
            _ => {
                if primary.is_some() {
                    return Err(ShortcutError::MultiplePrimaryKeys {
                        spec: trimmed.to_owned(),
                    });
                }
                let parsed_key =
                    parse_primary_vk(&lower).ok_or_else(|| ShortcutError::UnsupportedKey {
                        token: token.to_owned(),
                        spec: trimmed.to_owned(),
                    })?;
                primary = Some(parsed_key);
            }
        }
    }

    if !(ctrl || alt || shift || win) {
        return Err(ShortcutError::MissingModifier {
            spec: trimmed.to_owned(),
        });
    }

    let (vk, key_label) = primary.ok_or_else(|| ShortcutError::MissingPrimaryKey {
        spec: trimmed.to_owned(),
    })?;

    Ok(ParsedShortcut {
        ctrl,
        alt,
        shift,
        win,
        vk,
        key_label,
    })
}

fn parse_primary_vk(lower: &str) -> Option<(u32, String)> {
    if lower == "space" {
        return Some((0x20, "Space".to_owned()));
    }
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            let upper = b.to_ascii_uppercase();
            return Some((u32::from(upper), (upper as char).to_string()));
        }
        if b.is_ascii_digit() {
            return Some((u32::from(b), (b as char).to_string()));
        }
        return None;
    }
    if let Some(num_str) = lower.strip_prefix('f') {
        if let Ok(fn_num) = num_str.parse::<u32>() {
            if (1..=12).contains(&fn_num) {
                return Some((0x70 + (fn_num - 1), format!("F{fn_num}")));
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutConfig {
    pub translate_selection: String,
    pub open_wordbook: String,
    pub snap_ocr: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            translate_selection: "Alt+Q".to_owned(),
            open_wordbook: "Alt+W".to_owned(),
            snap_ocr: "Alt+Shift+Q".to_owned(),
        }
    }
}

impl ShortcutConfig {
    /// Validates all three shortcut strings and rejects duplicate key combinations.
    pub fn validate(&self) -> Result<(), ShortcutError> {
        let ts = parse_shortcut(&self.translate_selection)?;
        let ow = parse_shortcut(&self.open_wordbook)?;
        let ocr = parse_shortcut(&self.snap_ocr)?;

        if ts.binding_tuple() == ow.binding_tuple()
            || ts.binding_tuple() == ocr.binding_tuple()
            || ow.binding_tuple() == ocr.binding_tuple()
        {
            return Err(ShortcutError::DuplicateBinding);
        }
        Ok(())
    }

    pub fn canonicalized(&self) -> Self {
        Self {
            translate_selection: parse_shortcut(&self.translate_selection)
                .map(|p| p.canonical_label())
                .unwrap_or_else(|_| self.translate_selection.clone()),
            open_wordbook: parse_shortcut(&self.open_wordbook)
                .map(|p| p.canonical_label())
                .unwrap_or_else(|_| self.open_wordbook.clone()),
            snap_ocr: parse_shortcut(&self.snap_ocr)
                .map(|p| p.canonical_label())
                .unwrap_or_else(|_| self.snap_ocr.clone()),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiProviderConfig {
    pub provider: TranslationProvider,
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    #[serde(default)]
    pub has_api_key: bool,
    #[serde(default = "default_fallback_to_gtx")]
    pub fallback_to_gtx: bool,
}

impl std::fmt::Debug for AiProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let masked_key = if self.api_key.trim().is_empty() {
            ""
        } else {
            "[REDACTED]"
        };
        f.debug_struct("AiProviderConfig")
            .field("provider", &self.provider)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("api_key", &masked_key)
            .field("has_api_key", &self.has_api_key)
            .field("fallback_to_gtx", &self.fallback_to_gtx)
            .finish()
    }
}

impl AiProviderConfig {
    /// Returns a copy with `api_key` cleared and `has_api_key` accurately reflecting whether a
    /// secret is configured in memory or already persisted in the OS credential store.
    pub fn redacted(&self) -> Self {
        Self {
            provider: self.provider,
            endpoint: self.endpoint.clone(),
            model: self.model.clone(),
            api_key: String::new(),
            has_api_key: self.has_api_key || !self.api_key.trim().is_empty(),
            fallback_to_gtx: self.fallback_to_gtx,
        }
    }

    /// Public view suitable for serializing to the frontend or disk without plaintext secrets.
    pub fn public_view(&self) -> Self {
        self.redacted()
    }
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            provider: TranslationProvider::Gtx,
            endpoint: "http://localhost:11434".to_owned(),
            model: String::new(),
            api_key: String::new(),
            has_api_key: false,
            fallback_to_gtx: default_fallback_to_gtx(),
        }
    }
}

/// Mirrors `AppConfig` in `src/lib/types.ts`. Unknown keys are ignored and missing keys take
/// their default, so older or partially written files still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub open_at_login: bool,
    pub theme: ThemeMode,
    pub tech_safe: bool,
    pub default_direction: Direction,
    pub default_tone: ReplyTone,
    #[serde(default = "default_source_lang")]
    pub source_lang: String,
    #[serde(default = "default_target_lang")]
    pub target_lang: String,
    #[serde(default = "default_secondary_target_lang")]
    pub secondary_target_lang: String,
    #[serde(default = "default_recent_languages")]
    pub recent_languages: Vec<String>,
    #[serde(default = "default_ocr_language")]
    pub ocr_language: String,
    pub selection_pill_enabled: bool,
    pub edge_dock: EdgeDockConfig,
    pub shortcuts: ShortcutConfig,
    pub ai_provider: AiProviderConfig,
    #[serde(default)]
    pub custom_glossary: Vec<GlossaryRule>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            open_at_login: false,
            theme: ThemeMode::Dark,
            tech_safe: true,
            default_direction: Direction::EnId,
            default_tone: ReplyTone::Casual,
            source_lang: default_source_lang(),
            target_lang: default_target_lang(),
            secondary_target_lang: default_secondary_target_lang(),
            recent_languages: default_recent_languages(),
            ocr_language: default_ocr_language(),
            selection_pill_enabled: true,
            edge_dock: EdgeDockConfig::default(),
            shortcuts: ShortcutConfig::default(),
            ai_provider: AiProviderConfig::default(),
            custom_glossary: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Returns a copy with sensitive provider secrets cleared for frontend or disk serialization.
    pub fn redacted(&self) -> Self {
        Self {
            ai_provider: self.ai_provider.redacted(),
            ..self.clone()
        }
    }

    /// Public view safe to emit to the WebView or persist to `config.json`.
    pub fn public_view(&self) -> Self {
        self.redacted()
    }

    pub fn sanitized(&self) -> Self {
        let source_lang =
            normalize_language_code(&self.source_lang, true).unwrap_or_else(default_source_lang);
        let secondary_target_lang = normalize_language_code(&self.secondary_target_lang, false)
            .unwrap_or_else(default_secondary_target_lang);
        let mut target_lang =
            normalize_language_code(&self.target_lang, false).unwrap_or_else(default_target_lang);

        if source_lang != "auto" && source_lang == target_lang {
            target_lang = if secondary_target_lang != source_lang {
                secondary_target_lang.clone()
            } else if source_lang == "en" {
                "id".to_owned()
            } else {
                "en".to_owned()
            };
        }

        let default_direction = match (source_lang.as_str(), target_lang.as_str()) {
            ("id", "en") => Direction::IdEn,
            ("en", "id") => Direction::EnId,
            _ => self.default_direction,
        };

        let mut recent_languages = Vec::new();
        for code in &self.recent_languages {
            if let Some(norm) = normalize_language_code(code, false) {
                if !recent_languages.contains(&norm) {
                    recent_languages.push(norm);
                    if recent_languages.len() >= MAX_RECENT_LANGUAGES {
                        break;
                    }
                }
            }
        }
        if recent_languages.is_empty() {
            recent_languages.push(target_lang.clone());
            if secondary_target_lang != target_lang {
                recent_languages.push(secondary_target_lang.clone());
            }
        }

        let trimmed_ocr = self.ocr_language.trim();
        let ocr_language = if trimmed_ocr.is_empty() || trimmed_ocr.eq_ignore_ascii_case("auto") {
            DEFAULT_OCR_LANGUAGE.to_owned()
        } else {
            trimmed_ocr.to_owned()
        };

        let mut custom_glossary = Vec::new();
        let mut seen_terms = std::collections::HashSet::new();
        for rule in &self.custom_glossary {
            let clean_term = rule.term.split_whitespace().collect::<Vec<_>>().join(" ");
            if clean_term.is_empty() {
                continue;
            }
            let key = clean_term.to_lowercase();
            if !seen_terms.insert(key) {
                continue;
            }
            custom_glossary.push(GlossaryRule {
                term: clean_term,
                replacement: rule.replacement.trim().to_owned(),
            });
            if custom_glossary.len() >= MAX_CUSTOM_GLOSSARY_RULES {
                break;
            }
        }

        Self {
            edge_dock: self.edge_dock.sanitized(),
            default_direction,
            source_lang,
            target_lang,
            secondary_target_lang,
            recent_languages,
            ocr_language,
            custom_glossary,
            ..self.clone()
        }
    }
}

pub fn clamp_dock_y_ratio(ratio: f64) -> f64 {
    if !ratio.is_finite() {
        return DOCK_Y_RATIO_DEFAULT;
    }
    ratio.clamp(DOCK_Y_RATIO_MIN, DOCK_Y_RATIO_MAX)
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("APPDATA is not set, so the Gliss config folder cannot be located")]
    MissingAppData,
    #[error("config file I/O failed at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("config could not be serialized: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Outcome of reading the config file, so callers can surface a recovery notice if needed.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadOutcome {
    Loaded(AppConfig),
    Missing(AppConfig),
    RecoveredFromCorrupt(AppConfig),
}

impl LoadOutcome {
    pub fn into_config(self) -> AppConfig {
        match self {
            Self::Loaded(cfg) | Self::Missing(cfg) | Self::RecoveredFromCorrupt(cfg) => cfg,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// `%APPDATA%\Gliss\config.json` (migrating legacy `%APPDATA%\Glossa\config.json` once if missing).
    pub fn from_env() -> Result<Self, ConfigError> {
        let app_data = std::env::var_os("APPDATA").ok_or(ConfigError::MissingAppData)?;
        let app_data_path = PathBuf::from(app_data);
        let target = app_data_path.join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME);
        if !target.exists() {
            let legacy = app_data_path.join("Glossa").join(CONFIG_FILE_NAME);
            if legacy.is_file() {
                if let Some(dir) = target.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let _ = fs::copy(&legacy, &target);
            }
        }
        Ok(Self::new(target))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    }

    pub fn tmp_path(&self) -> PathBuf {
        self.sibling(".tmp")
    }

    pub fn corrupt_backup_path(&self) -> PathBuf {
        self.sibling(".corrupt")
    }

    pub fn load(&self) -> Result<LoadOutcome, ConfigError> {
        let raw = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(LoadOutcome::Missing(AppConfig::default()));
            }
            Err(source) => {
                return Err(ConfigError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };

        match serde_json::from_slice::<AppConfig>(&raw) {
            Ok(cfg) => Ok(LoadOutcome::Loaded(cfg.sanitized())),
            Err(_) => {
                let backup = self.corrupt_backup_path();
                fs::rename(&self.path, &backup).map_err(|source| ConfigError::Io {
                    path: backup,
                    source,
                })?;
                Ok(LoadOutcome::RecoveredFromCorrupt(AppConfig::default()))
            }
        }
    }

    /// Persists a sanitized and redacted copy atomically and returns what was written.
    pub fn save(&self, config: &AppConfig) -> Result<AppConfig, ConfigError> {
        let sanitized = config.sanitized().redacted();
        let payload = serde_json::to_vec_pretty(&sanitized)?;

        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|source| ConfigError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }

        let tmp = self.tmp_path();
        write_synced(&tmp, &payload).map_err(|source| ConfigError::Io {
            path: tmp.clone(),
            source,
        })?;
        fs::rename(&tmp, &self.path).map_err(|source| ConfigError::Io {
            path: self.path.clone(),
            source,
        })?;
        Ok(sanitized)
    }
}

fn write_synced(path: &Path, payload: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(payload)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_in(dir: &tempfile::TempDir) -> ConfigStore {
        ConfigStore::new(dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME))
    }

    fn write_raw(store: &ConfigStore, raw: &[u8]) {
        fs::create_dir_all(store.path().parent().expect("parent")).expect("mkdir");
        fs::write(store.path(), raw).expect("write raw config");
    }

    fn approx_eq(a: f64, b: f64) -> bool {
        (a - b).abs() < f64::EPSILON
    }

    #[test]
    fn defaults_match_frontend_contract() {
        let cfg = AppConfig::default();
        assert!(!cfg.open_at_login);
        assert!(cfg.tech_safe);
        assert_eq!(cfg.theme, ThemeMode::Dark);
        assert!(cfg.edge_dock.enabled);
        assert_eq!(cfg.edge_dock.side, DockSide::Right);
        assert!(approx_eq(cfg.edge_dock.y_ratio, 0.56));
    }

    #[test]
    fn serializes_with_camel_case_keys() {
        let json = serde_json::to_value(AppConfig::default()).expect("serialize");
        assert_eq!(json["openAtLogin"], false);
        assert_eq!(json["defaultDirection"], "en-id");
        assert_eq!(json["defaultTone"], "casual");
        assert_eq!(json["edgeDock"]["yRatio"], 0.56);
        assert_eq!(json["edgeDock"]["idleEdgePeek"], false);
        assert_eq!(json["shortcuts"]["snapOcr"], "Alt+Shift+Q");
        assert_eq!(json["aiProvider"]["provider"], "gtx");
        assert_eq!(json["aiProvider"]["model"], "");
        assert_eq!(json["aiProvider"]["apiKey"], "");
        assert!(AiProviderConfig::default().model.is_empty());
    }

    #[test]
    fn missing_file_yields_defaults_without_writing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let outcome = store.load().expect("load");
        assert_eq!(outcome, LoadOutcome::Missing(AppConfig::default()));
        assert!(!store.path().exists());
    }

    #[test]
    fn save_then_load_round_trips_and_leaves_no_tmp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let cfg = AppConfig {
            theme: ThemeMode::Light,
            open_at_login: true,
            edge_dock: EdgeDockConfig {
                side: DockSide::Left,
                ..EdgeDockConfig::default()
            },
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                ..AiProviderConfig::default()
            },
            ..AppConfig::default()
        };

        let saved = store.save(&cfg).expect("save");
        assert_eq!(saved, cfg);
        assert!(!store.tmp_path().exists());
        assert_eq!(store.load().expect("load"), LoadOutcome::Loaded(cfg));
    }

    #[test]
    fn save_overwrites_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.save(&AppConfig::default()).expect("first save");
        let next = AppConfig {
            tech_safe: false,
            ..AppConfig::default()
        };
        store.save(&next).expect("second save");
        assert_eq!(store.load().expect("load").into_config(), next);
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults_and_keeps_a_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        write_raw(&store, b"{ \"theme\": \"dark\", ");

        let outcome = store.load().expect("load");
        assert_eq!(
            outcome,
            LoadOutcome::RecoveredFromCorrupt(AppConfig::default())
        );
        assert!(!store.path().exists());
        assert_eq!(
            fs::read(store.corrupt_backup_path()).expect("backup"),
            b"{ \"theme\": \"dark\", "
        );
    }

    #[test]
    fn wrong_typed_value_is_treated_as_corrupt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        write_raw(&store, br#"{ "theme": "sepia" }"#);
        assert!(matches!(
            store.load().expect("load"),
            LoadOutcome::RecoveredFromCorrupt(_)
        ));
    }

    #[test]
    fn partial_json_fills_missing_fields_with_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        write_raw(
            &store,
            br#"{ "theme": "light", "edgeDock": { "side": "left" }, "futureKey": 1 }"#,
        );

        let cfg = store.load().expect("load").into_config();
        assert_eq!(cfg.theme, ThemeMode::Light);
        assert_eq!(cfg.edge_dock.side, DockSide::Left);
        assert!(cfg.edge_dock.enabled);
        assert!(cfg.tech_safe);
        assert!(!cfg.open_at_login);
    }

    #[test]
    fn dock_y_ratio_is_clamped_on_load_and_save() {
        assert!(approx_eq(clamp_dock_y_ratio(-1.0), DOCK_Y_RATIO_MIN));
        assert!(approx_eq(clamp_dock_y_ratio(3.0), DOCK_Y_RATIO_MAX));
        assert!(approx_eq(
            clamp_dock_y_ratio(f64::NAN),
            DOCK_Y_RATIO_DEFAULT
        ));

        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let cfg = AppConfig {
            edge_dock: EdgeDockConfig {
                y_ratio: 1.5,
                ..EdgeDockConfig::default()
            },
            ..AppConfig::default()
        };
        let saved = store.save(&cfg).expect("save");
        assert!(approx_eq(saved.edge_dock.y_ratio, DOCK_Y_RATIO_MAX));

        write_raw(&store, br#"{ "edgeDock": { "yRatio": 0.0 } }"#);
        let loaded = store.load().expect("load").into_config();
        assert!(approx_eq(loaded.edge_dock.y_ratio, DOCK_Y_RATIO_MIN));
    }

    #[test]
    fn sibling_paths_sit_next_to_config_json() {
        let store = ConfigStore::new(PathBuf::from("root").join(CONFIG_FILE_NAME));
        assert_eq!(
            store.tmp_path().file_name().and_then(|n| n.to_str()),
            Some("config.json.tmp")
        );
        assert_eq!(
            store
                .corrupt_backup_path()
                .file_name()
                .and_then(|n| n.to_str()),
            Some("config.json.corrupt")
        );
    }

    #[test]
    fn from_env_points_at_appdata_gliss_config() {
        let Ok(store) = ConfigStore::from_env() else {
            return;
        };
        assert!(store
            .path()
            .ends_with(Path::new(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME)));
    }

    #[test]
    fn parse_shortcut_validates_modifiers_keys_and_uniqueness() {
        let valid = parse_shortcut(" ctrl + alt + s ").expect("valid combo");
        assert!(valid.ctrl && valid.alt && !valid.shift && !valid.win);
        assert_eq!(valid.vk, 0x53);
        assert_eq!(valid.canonical_label(), "Ctrl+Alt+S");

        let fn_key = parse_shortcut("Alt+Shift+F9").expect("function key");
        assert_eq!(fn_key.vk, 0x78);
        assert_eq!(fn_key.canonical_label(), "Alt+Shift+F9");

        assert_eq!(parse_shortcut("   "), Err(ShortcutError::Empty));
        assert_eq!(
            parse_shortcut("Alt++Q"),
            Err(ShortcutError::EmptySegment {
                spec: "Alt++Q".to_owned()
            })
        );
        let bare = parse_shortcut("Q").expect_err("bare key without modifier must fail");
        assert_eq!(
            bare,
            ShortcutError::MissingModifier {
                spec: "Q".to_owned()
            }
        );
        assert_eq!(
            bare.to_string(),
            "Shortcut 'Q' must include at least one modifier key (Ctrl, Alt, Shift, or Win)."
        );
        assert_eq!(
            parse_shortcut("Alt+UnknownKey"),
            Err(ShortcutError::UnsupportedKey {
                token: "UnknownKey".to_owned(),
                spec: "Alt+UnknownKey".to_owned(),
            })
        );
        assert_eq!(
            parse_shortcut("Alt+Q+W"),
            Err(ShortcutError::MultiplePrimaryKeys {
                spec: "Alt+Q+W".to_owned()
            })
        );
        assert_eq!(
            parse_shortcut("Ctrl+Alt"),
            Err(ShortcutError::MissingPrimaryKey {
                spec: "Ctrl+Alt".to_owned()
            })
        );

        assert!(ShortcutConfig::default().validate().is_ok());

        let dup = ShortcutConfig {
            translate_selection: "Alt+Q".to_owned(),
            open_wordbook: "alt + q".to_owned(),
            snap_ocr: "Alt+Shift+Q".to_owned(),
        };
        let dup_err = dup.validate().expect_err("duplicate bindings must fail");
        assert_eq!(dup_err, ShortcutError::DuplicateBinding);
        assert_eq!(
            dup_err.to_string(),
            "Global shortcuts must use distinct key combinations."
        );
    }

    #[test]
    fn multi_language_config_normalizes_and_migrates_legacy_json() {
        assert_eq!(
            normalize_language_code("ZH_hans", true).as_deref(),
            Some("zh-CN")
        );
        assert_eq!(
            normalize_language_code("en-US", false).as_deref(),
            Some("en")
        );
        assert_eq!(normalize_language_code("auto", false), None);
        assert!(is_supported_source_lang("auto"));
        assert!(!is_supported_target_lang("auto"));
        assert_eq!(language_display_name("ja"), "Japanese");

        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        write_raw(
            &store,
            br#"{
                "defaultDirection": "id-en",
                "sourceLang": "xx",
                "targetLang": "auto",
                "secondaryTargetLang": "zh",
                "recentLanguages": ["auto", "ja", "JA", "en", "fr", "es", "de", "ko", "pt"],
                "ocrLanguage": "   "
            }"#,
        );
        let cfg = store.load().expect("load").into_config();
        assert_eq!(cfg.source_lang, "auto");
        assert_eq!(cfg.target_lang, "id");
        assert_eq!(cfg.secondary_target_lang, "zh-CN");
        assert_eq!(cfg.ocr_language, "auto");
        assert_eq!(
            cfg.recent_languages,
            vec!["ja", "en", "fr", "es", "de", "ko"]
        );
        assert!(cfg.custom_glossary.is_empty());
    }

    #[test]
    fn custom_glossary_sanitizes_deduplicates_and_caps_at_200_rules() {
        let mut raw_rules = vec![
            GlossaryRule {
                term: "  Gliss   Engine  ".to_owned(),
                replacement: " Gliss Core ".to_owned(),
            },
            GlossaryRule {
                term: "gliss engine".to_owned(),
                replacement: "DuplicateIgnored".to_owned(),
            },
            GlossaryRule {
                term: "   ".to_owned(),
                replacement: "ignored".to_owned(),
            },
        ];
        for i in 0..250 {
            raw_rules.push(GlossaryRule {
                term: format!("Term{i}"),
                replacement: String::new(),
            });
        }

        let cfg = AppConfig {
            custom_glossary: raw_rules,
            ..AppConfig::default()
        }
        .sanitized();

        assert_eq!(cfg.custom_glossary.len(), MAX_CUSTOM_GLOSSARY_RULES);
        assert_eq!(cfg.custom_glossary[0].term, "Gliss Engine");
        assert_eq!(cfg.custom_glossary[0].replacement, "Gliss Core");
    }

    #[test]
    fn ai_provider_debug_redacts_api_key() {
        let secret = "sk-live-secret-999";
        let populated = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: "https://api.openai.com/v1".to_owned(),
            model: "gpt-4o-mini".to_owned(),
            api_key: secret.to_owned(),
            has_api_key: true,
            fallback_to_gtx: true,
        };
        let rendered = format!("{populated:?}");
        assert!(!rendered.contains(secret));
        assert!(rendered.contains("[REDACTED]"));

        let app_cfg = AppConfig {
            ai_provider: populated,
            ..AppConfig::default()
        };
        let app_rendered = format!("{app_cfg:?}");
        assert!(!app_rendered.contains(secret));
        assert!(app_rendered.contains("[REDACTED]"));

        let empty = AiProviderConfig::default();
        let empty_rendered = format!("{empty:?}");
        assert!(!empty_rendered.contains("[REDACTED]"));
        assert!(empty_rendered.contains(r#"api_key: """#));
    }

    #[test]
    fn public_view_clears_api_key_and_preserves_has_api_key() {
        let with_key = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            endpoint: String::new(),
            model: "gemini-2.5-flash".to_owned(),
            api_key: "AIza-secret".to_owned(),
            has_api_key: false,
            fallback_to_gtx: false,
        };
        let public = with_key.public_view();
        assert_eq!(public.api_key, "");
        assert!(public.has_api_key);
        assert!(!public.fallback_to_gtx);

        let json = serde_json::to_value(&public).expect("serialize public view");
        assert_eq!(json["apiKey"], "");
        assert_eq!(json["hasApiKey"], true);
        assert_eq!(json["fallbackToGtx"], false);

        let already_redacted = AiProviderConfig {
            api_key: String::new(),
            has_api_key: true,
            ..with_key
        };
        assert!(already_redacted.redacted().has_api_key);

        let empty = AiProviderConfig::default().public_view();
        let empty_json = serde_json::to_value(&empty).expect("serialize empty");
        assert_eq!(empty_json["apiKey"], "");
        assert_eq!(empty_json["hasApiKey"], false);
    }

    #[test]
    fn config_store_save_never_writes_plaintext_api_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let secret = "sk-never-write-to-disk";
        let cfg = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: "https://api.openai.com/v1".to_owned(),
                model: "gpt-4o-mini".to_owned(),
                api_key: secret.to_owned(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };

        let saved = store.save(&cfg).expect("save");
        assert_eq!(saved.ai_provider.api_key, "");
        assert!(saved.ai_provider.has_api_key);

        let raw = fs::read_to_string(store.path()).expect("read config.json");
        assert!(!raw.contains(secret));
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse saved json");
        assert_eq!(parsed["aiProvider"]["apiKey"], "");
        assert_eq!(parsed["aiProvider"]["hasApiKey"], true);
    }

    #[test]
    fn config_deserializes_legacy_and_future_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        write_raw(
            &store,
            br#"{
                "futureTopLevelField": true,
                "aiProvider": {
                    "provider": "gemini",
                    "model": "gemini-2.5-flash",
                    "apiKey": "AIza-legacy",
                    "futureNested": "ok"
                }
            }"#,
        );
        let cfg = store.load().expect("load").into_config();
        assert_eq!(cfg.ai_provider.api_key, "AIza-legacy");
        assert!(!cfg.ai_provider.has_api_key);
        assert!(cfg.ai_provider.fallback_to_gtx);
    }

    #[test]
    fn deepl_provider_serializes_kebab_case_and_defaults_fallback_to_gtx() {
        let json = serde_json::to_value(TranslationProvider::Deepl).expect("serialize deepl");
        assert_eq!(json, serde_json::json!("deepl"));
        let parsed: TranslationProvider =
            serde_json::from_value(serde_json::json!("deepl")).expect("parse deepl");
        assert_eq!(parsed, TranslationProvider::Deepl);

        let cfg_json = serde_json::to_value(AiProviderConfig::default()).expect("serialize cfg");
        assert_eq!(cfg_json["fallbackToGtx"], true);
    }

    #[test]
    fn provider_display_label_infers_openai_compatible_hosts() {
        assert_eq!(
            provider_display_label(&AiProviderConfig::default()),
            "Google GTX"
        );
        assert_eq!(
            provider_display_label(&AiProviderConfig {
                provider: TranslationProvider::Deepl,
                ..AiProviderConfig::default()
            }),
            "DeepL"
        );
        assert_eq!(
            provider_display_label(&AiProviderConfig {
                provider: TranslationProvider::Gemini,
                ..AiProviderConfig::default()
            }),
            "Gemini"
        );
        assert_eq!(
            provider_display_label(&AiProviderConfig {
                provider: TranslationProvider::Ollama,
                ..AiProviderConfig::default()
            }),
            "Ollama"
        );

        let cases = [
            ("https://api.groq.com/openai/v1", "Groq"),
            ("groq.com/openai/v1", "Groq"),
            ("https://api.deepseek.com/v1", "DeepSeek"),
            ("https://openrouter.ai/api/v1", "OpenRouter"),
            ("https://api.openai.com/v1", "OpenAI"),
            ("https://evilgroq.com/v1", "OpenAI-Compatible"),
            ("http://localhost:1234/v1", "OpenAI-Compatible"),
            ("", "OpenAI-Compatible"),
        ];
        for (endpoint, expected) in cases {
            let cfg = AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: endpoint.to_owned(),
                ..AiProviderConfig::default()
            };
            assert_eq!(
                provider_display_label(&cfg),
                expected,
                "endpoint: {endpoint:?}"
            );
        }
    }
}
