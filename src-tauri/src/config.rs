//! Lightweight persistence for `%APPDATA%\Glossa\config.json`.
//!
//! Writes are atomic: the payload is written to `config.json.tmp`, flushed to disk, then renamed
//! over `config.json`. A missing file yields defaults. A corrupt file is moved aside to
//! `config.json.corrupt` so the user's data is never silently destroyed, and defaults are used.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CONFIG_DIR_NAME: &str = "Glossa";
pub const CONFIG_FILE_NAME: &str = "config.json";

pub const DOCK_Y_RATIO_MIN: f64 = 0.05;
pub const DOCK_Y_RATIO_MAX: f64 = 0.92;
pub const DOCK_Y_RATIO_DEFAULT: f64 = 0.56;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TranslationProvider {
    #[default]
    Gtx,
    OpenaiCompatible,
    Gemini,
    Ollama,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiProviderConfig {
    pub provider: TranslationProvider,
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            provider: TranslationProvider::Gtx,
            endpoint: "http://localhost:11434".to_owned(),
            model: "llama3.2".to_owned(),
            api_key: String::new(),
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
    pub selection_pill_enabled: bool,
    pub edge_dock: EdgeDockConfig,
    pub shortcuts: ShortcutConfig,
    pub ai_provider: AiProviderConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            open_at_login: false,
            theme: ThemeMode::Dark,
            tech_safe: true,
            default_direction: Direction::EnId,
            default_tone: ReplyTone::Casual,
            selection_pill_enabled: true,
            edge_dock: EdgeDockConfig::default(),
            shortcuts: ShortcutConfig::default(),
            ai_provider: AiProviderConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn sanitized(&self) -> Self {
        Self {
            edge_dock: self.edge_dock.sanitized(),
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
    #[error("APPDATA is not set, so the Glossa config folder cannot be located")]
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

    /// `%APPDATA%\Glossa\config.json`.
    pub fn from_env() -> Result<Self, ConfigError> {
        let app_data = std::env::var_os("APPDATA").ok_or(ConfigError::MissingAppData)?;
        Ok(Self::new(
            PathBuf::from(app_data)
                .join(CONFIG_DIR_NAME)
                .join(CONFIG_FILE_NAME),
        ))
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

    /// Persists a sanitized copy atomically and returns what was written.
    pub fn save(&self, config: &AppConfig) -> Result<AppConfig, ConfigError> {
        let sanitized = config.sanitized();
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
        assert_eq!(json["aiProvider"]["apiKey"], "");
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
        let mut cfg = AppConfig::default();
        cfg.theme = ThemeMode::Light;
        cfg.open_at_login = true;
        cfg.edge_dock.side = DockSide::Left;
        cfg.ai_provider.provider = TranslationProvider::OpenaiCompatible;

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
        let mut next = AppConfig::default();
        next.tech_safe = false;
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
        assert!(approx_eq(clamp_dock_y_ratio(f64::NAN), DOCK_Y_RATIO_DEFAULT));

        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let mut cfg = AppConfig::default();
        cfg.edge_dock.y_ratio = 1.5;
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
            store.corrupt_backup_path().file_name().and_then(|n| n.to_str()),
            Some("config.json.corrupt")
        );
    }

    #[test]
    fn from_env_points_at_appdata_glossa_config() {
        let Ok(store) = ConfigStore::from_env() else {
            return;
        };
        assert!(store
            .path()
            .ends_with(Path::new(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME)));
    }
}
