use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const APP_ID: &str = "io.github.OleksiyM.GnomeASR";
pub const APP_NAME: &str = "GnomeASR";

const LEGACY_STYLE_PROMPT_V1: &str = "Hello! I am dictating a clear, well-structured message — punctuation, capitalization, commas, and dashes work seamlessly, don't they? Привет! Переключаюсь на русский язык: здесь тоже важны грамотная пунктуация, тире и живой ритм речи. Привіт! Додаємо українську мову — з правильними апострофами, комами та літерами і, ї, є, ґ.";

pub const DEFAULT_STYLE_PROMPT: &str = "Hello! I am dictating a clear, well-structured message — punctuation, capitalization, commas, and dashes work seamlessly, don't they? А теперь я продолжу говорить по-русски, чтобы показать модели, как легко и естественно расставлять знаки препинания — запятые, точки, тире и вопросительные знаки.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[default]
    Groq,
    Gemini,
    Local,
}

impl Provider {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Groq => "Groq",
            Self::Gemini => "Gemini",
            Self::Local => "Local (TinyASR)",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Groq, Self::Gemini, Self::Local]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LocalUnloadMode {
    Immediately,
    After1Min,
    #[default]
    After5Min,
    After15Min,
    Never,
}

impl LocalUnloadMode {
    pub fn as_duration(self) -> Option<std::time::Duration> {
        match self {
            Self::Immediately => Some(std::time::Duration::ZERO),
            Self::After1Min => Some(std::time::Duration::from_secs(60)),
            Self::After5Min => Some(std::time::Duration::from_secs(300)),
            Self::After15Min => Some(std::time::Duration::from_secs(900)),
            Self::Never => None,
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Immediately,
            Self::After1Min,
            Self::After5Min,
            Self::After15Min,
            Self::Never,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GeminiModel {
    #[default]
    #[serde(alias = "gemini35_transcribe", alias = "gemini_35_transcribe")]
    GeminiTranscribe1,
}

impl GeminiModel {
    pub fn as_api_str(self) -> &'static str {
        match self {
            Self::GeminiTranscribe1 => "gemini-transcribe-1",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::GeminiTranscribe1 => "Gemini Transcribe 1",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::GeminiTranscribe1]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GeminiMode {
    #[default]
    Smart,
    Verbatim,
}

impl GeminiMode {
    pub fn as_api_str(self) -> &'static str {
        match self {
            Self::Smart => "smart",
            Self::Verbatim => "verbatim",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Smart => "Smart",
            Self::Verbatim => "Verbatim",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Smart, Self::Verbatim]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptionTarget {
    Groq(WhisperModel),
    Gemini(GeminiModel, GeminiMode),
    Local,
}

impl TranscriptionTarget {
    pub fn provider(self) -> Provider {
        match self {
            Self::Groq(_) => Provider::Groq,
            Self::Gemini(_, _) => Provider::Gemini,
            Self::Local => Provider::Local,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Groq(WhisperModel::WhisperLargeV3Turbo) => "Whisper Turbo",
            Self::Groq(WhisperModel::WhisperLargeV3) => "Whisper Large V3",
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart) => "Gemini Smart",
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim) => "Gemini Verbatim",
            Self::Local => "TinyASR Local",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Groq(WhisperModel::WhisperLargeV3Turbo) => "Whisper Large V3 Turbo",
            Self::Groq(WhisperModel::WhisperLargeV3) => "Whisper Large V3",
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart) => {
                "Gemini Transcribe 1 (Smart)"
            }
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim) => {
                "Gemini Transcribe 1 (Verbatim)"
            }
            Self::Local => "Local (TinyASR)",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Groq(WhisperModel::WhisperLargeV3Turbo),
            Self::Groq(WhisperModel::WhisperLargeV3),
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart),
            Self::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim),
            Self::Local,
        ]
    }

    pub fn available_for(keys: &ApiKeys, local_ready: bool) -> Vec<Self> {
        Self::all()
            .iter()
            .copied()
            .filter(|t| match t.provider() {
                Provider::Local => local_ready,
                p => keys.has_key(p),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WhisperModel {
    #[default]
    WhisperLargeV3Turbo,
    WhisperLargeV3,
}

impl WhisperModel {
    pub fn as_api_str(self) -> &'static str {
        match self {
            Self::WhisperLargeV3Turbo => "whisper-large-v3-turbo",
            Self::WhisperLargeV3 => "whisper-large-v3",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::WhisperLargeV3Turbo => "Whisper Large V3 Turbo",
            Self::WhisperLargeV3 => "Whisper Large V3",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::WhisperLargeV3Turbo, Self::WhisperLargeV3]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DictationLanguage {
    #[default]
    Auto,
    En,
    Ru,
    Uk,
}

impl DictationLanguage {
    pub fn as_api_str(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::En => Some("en"),
            Self::Ru => Some("ru"),
            Self::Uk => Some("uk"),
        }
    }

    pub fn as_bcp47_str(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::En => Some("en-US"),
            Self::Ru => Some("ru-RU"),
            Self::Uk => Some("uk-UA"),
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Auto, Self::En, Self::Ru, Self::Uk]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    System,
    En,
    Ru,
    Uk,
}

impl UiLanguage {
    pub fn all() -> &'static [Self] {
        &[Self::System, Self::En, Self::Ru, Self::Uk]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemePreference {
    pub fn all() -> &'static [Self] {
        &[Self::System, Self::Dark, Self::Light]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PasteBackend {
    #[default]
    Auto,
    Portal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PasteShortcut {
    #[default]
    Auto,
    CtrlV,
    ShiftInsert,
    CtrlShiftV,
}

impl PasteShortcut {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::CtrlV => "Ctrl+V",
            Self::ShiftInsert => "Shift+Insert",
            Self::CtrlShiftV => "Ctrl+Shift+V",
        }
    }

    pub fn as_helper_mode(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::CtrlV => "ctrl_v",
            Self::ShiftInsert => "shift_insert",
            Self::CtrlShiftV => "ctrl_shift_v",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Auto, Self::CtrlV, Self::ShiftInsert, Self::CtrlShiftV]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub provider: Provider,
    pub model: WhisperModel,
    pub gemini_model: GeminiModel,
    pub gemini_mode: GeminiMode,
    pub language: DictationLanguage,
    pub ui_language: UiLanguage,
    pub theme: ThemePreference,
    pub max_recording_secs: u32,
    pub temperature: f32,
    pub auto_paste: bool,
    pub paste_backend: PasteBackend,
    pub paste_shortcut: PasteShortcut,
    pub hotkey_binding: String,
    pub show_popup_on_hotkey: bool,
    pub style_prompt: String,
    pub custom_vocabulary: String,
    pub portal_restore_token: String,
    pub local_unload_mode: LocalUnloadMode,
    pub local_check_model_updates: bool,
    pub local_last_update_check_ts: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: Provider::default(),
            model: WhisperModel::default(),
            gemini_model: GeminiModel::default(),
            gemini_mode: GeminiMode::default(),
            language: DictationLanguage::default(),
            ui_language: UiLanguage::default(),
            theme: ThemePreference::default(),
            max_recording_secs: 180,
            temperature: 0.0,
            auto_paste: true,
            paste_backend: PasteBackend::default(),
            paste_shortcut: PasteShortcut::default(),
            hotkey_binding: "<Super>z".to_string(),
            show_popup_on_hotkey: false,
            style_prompt: DEFAULT_STYLE_PROMPT.to_string(),
            custom_vocabulary: String::new(),
            portal_restore_token: String::new(),
            local_unload_mode: LocalUnloadMode::default(),
            local_check_model_updates: true,
            local_last_update_check_ts: 0,
        }
    }
}

impl Config {
    pub fn config_dir() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("gnome-asr")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    pub fn autostart_desktop_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("autostart").join(format!("{APP_ID}.desktop"))
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed: Self = toml::from_str(&raw).unwrap_or_default();
        parsed.sanitize();
        parsed
    }

    pub fn sanitize(&mut self) {
        self.max_recording_secs = match self.max_recording_secs {
            60 | 120 | 180 | 300 | 600 => self.max_recording_secs,
            _ => 180,
        };
        if !self.temperature.is_finite() {
            self.temperature = 0.0;
        }
        self.temperature = self.temperature.clamp(0.0, 1.0);
        if self.style_prompt.trim() == LEGACY_STYLE_PROMPT_V1 {
            self.style_prompt = DEFAULT_STYLE_PROMPT.to_string();
        }
        if matches!(self.hotkey_binding.trim(), "<Alt>space" | "<Control>space") {
            self.hotkey_binding = "<Super>z".to_string();
        }
    }

    pub fn active_target(&self) -> TranscriptionTarget {
        match self.provider {
            Provider::Groq => TranscriptionTarget::Groq(self.model),
            Provider::Gemini => TranscriptionTarget::Gemini(self.gemini_model, self.gemini_mode),
            Provider::Local => TranscriptionTarget::Local,
        }
    }

    pub fn apply_target(&mut self, target: TranscriptionTarget) {
        match target {
            TranscriptionTarget::Groq(model) => {
                self.provider = Provider::Groq;
                self.model = model;
            }
            TranscriptionTarget::Gemini(model, mode) => {
                self.provider = Provider::Gemini;
                self.gemini_model = model;
                self.gemini_mode = mode;
            }
            TranscriptionTarget::Local => {
                self.provider = Provider::Local;
            }
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::config_path())
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let mut copy = self.clone();
        copy.sanitize();
        let encoded = toml::to_string_pretty(&copy)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        write_atomic_private(path, encoded.as_bytes())
    }
}

pub fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Target path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;

    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("gnome-asr"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);

    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp_path)
        .map_err(|e| format!("Failed to open {}: {e}", tmp_path.display()))?;

    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Failed to write {}: {e}", tmp_path.display()))?;
    drop(file);

    fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("Failed to set permissions on {}: {e}", tmp_path.display()))?;

    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to replace {}: {e}", path.display())
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeys {
    pub groq: String,
    pub gemini: String,
}

impl ApiKeys {
    pub fn load() -> Self {
        Self {
            groq: SecretStore::load_provider_key(Provider::Groq),
            gemini: SecretStore::load_provider_key(Provider::Gemini),
        }
    }

    pub fn for_provider(&self, provider: Provider) -> &str {
        match provider {
            Provider::Groq => &self.groq,
            Provider::Gemini => &self.gemini,
            Provider::Local => "",
        }
    }

    pub fn has_key(&self, provider: Provider) -> bool {
        match provider {
            Provider::Local => false,
            _ => !self.for_provider(provider).trim().is_empty(),
        }
    }

    pub fn has_any(&self) -> bool {
        self.has_key(Provider::Groq) || self.has_key(Provider::Gemini)
    }

    pub fn set_for_provider(&mut self, provider: Provider, value: String) {
        match provider {
            Provider::Groq => self.groq = value,
            Provider::Gemini => self.gemini = value,
            Provider::Local => {}
        }
    }
}

pub struct SecretStore;

impl SecretStore {
    const ATTR_APP: &'static str = "application";
    const ATTR_KEY: &'static str = "key";

    fn keyring_attr_val(provider: Provider) -> Option<&'static str> {
        match provider {
            Provider::Groq => Some("groq_api_key"),
            Provider::Gemini => Some("gemini_api_key"),
            Provider::Local => None,
        }
    }

    fn keyring_label(provider: Provider) -> Option<&'static str> {
        match provider {
            Provider::Groq => Some("GnomeASR Groq API Key"),
            Provider::Gemini => Some("GnomeASR Gemini API Key"),
            Provider::Local => None,
        }
    }

    pub fn fallback_path() -> PathBuf {
        Self::fallback_path_for(Provider::Groq)
    }

    pub fn fallback_path_for(provider: Provider) -> PathBuf {
        let filename = match provider {
            Provider::Groq => "api_key",
            Provider::Gemini => "gemini_api_key",
            Provider::Local => "unused_local_key",
        };
        Config::config_dir().join(filename)
    }

    pub fn load_api_key() -> String {
        Self::load_provider_key(Provider::Groq)
    }

    pub fn save_api_key(key: &str) -> Result<(), String> {
        Self::save_provider_key(Provider::Groq, key)
    }

    pub fn load_provider_key(provider: Provider) -> String {
        if provider == Provider::Local {
            return String::new();
        }
        if let Some(secret) = Self::load_from_keyring(provider)
            && !secret.trim().is_empty()
        {
            return secret.trim().to_string();
        }
        fs::read_to_string(Self::fallback_path_for(provider))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    pub fn save_provider_key(provider: Provider, key: &str) -> Result<(), String> {
        if provider == Provider::Local {
            return Ok(());
        }
        let trimmed = key.trim();
        let fallback = Self::fallback_path_for(provider);
        if trimmed.is_empty() {
            let _ = Self::clear_keyring(provider);
            if fallback.exists() {
                let _ = fs::remove_file(&fallback);
            }
            return Ok(());
        }

        if Self::store_in_keyring(provider, trimmed) {
            if fallback.exists() {
                let _ = fs::remove_file(&fallback);
            }
            return Ok(());
        }

        write_atomic_private(&fallback, trimmed.as_bytes())
    }

    fn load_from_keyring(provider: Provider) -> Option<String> {
        let attr_val = Self::keyring_attr_val(provider)?;
        let output = Command::new("secret-tool")
            .args(["lookup", Self::ATTR_APP, APP_ID, Self::ATTR_KEY, attr_val])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8(output.stdout).ok()
    }

    fn store_in_keyring(provider: Provider, secret: &str) -> bool {
        let (Some(label), Some(attr_val)) = (
            Self::keyring_label(provider),
            Self::keyring_attr_val(provider),
        ) else {
            return false;
        };
        let label_arg = format!("--label={label}");
        let Ok(mut child) = Command::new("secret-tool")
            .args([
                "store",
                &label_arg,
                Self::ATTR_APP,
                APP_ID,
                Self::ATTR_KEY,
                attr_val,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(secret.as_bytes());
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    fn clear_keyring(provider: Provider) -> bool {
        let Some(attr_val) = Self::keyring_attr_val(provider) else {
            return false;
        };
        Command::new("secret-tool")
            .args(["clear", Self::ATTR_APP, APP_ID, Self::ATTR_KEY, attr_val])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("gnome-asr-{label}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn config_roundtrip_and_strict_0600_file_permissions() {
        let dir = unique_temp_dir("cfg");
        let path = dir.join("config.toml");

        let original = Config {
            provider: Provider::Gemini,
            model: WhisperModel::WhisperLargeV3,
            gemini_model: GeminiModel::GeminiTranscribe1,
            gemini_mode: GeminiMode::Verbatim,
            language: DictationLanguage::Uk,
            ui_language: UiLanguage::Ru,
            theme: ThemePreference::Dark,
            max_recording_secs: 300,
            temperature: 0.2,
            auto_paste: false,
            paste_backend: PasteBackend::Portal,
            paste_shortcut: PasteShortcut::CtrlShiftV,
            hotkey_binding: "<Control><Shift>k".to_string(),
            show_popup_on_hotkey: true,
            style_prompt: "Custom prompt".to_string(),
            custom_vocabulary: "GnomeASR, PipeWire, Groq".to_string(),
            portal_restore_token: "tok-123".to_string(),
            local_unload_mode: LocalUnloadMode::After1Min,
            local_check_model_updates: false,
            local_last_update_check_ts: 1_700_000_000,
        };

        original.save_to_path(&path).expect("save config");
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.provider, Provider::Gemini);
        assert_eq!(loaded.model, WhisperModel::WhisperLargeV3);
        assert_eq!(loaded.gemini_model, GeminiModel::GeminiTranscribe1);
        assert_eq!(loaded.gemini_mode, GeminiMode::Verbatim);
        assert_eq!(loaded.language, DictationLanguage::Uk);
        assert_eq!(loaded.ui_language, UiLanguage::Ru);
        assert_eq!(loaded.theme, ThemePreference::Dark);
        assert_eq!(loaded.max_recording_secs, 300);
        assert!((loaded.temperature - 0.2).abs() < 1e-6);
        assert!(!loaded.auto_paste);
        assert_eq!(loaded.paste_backend, PasteBackend::Portal);
        assert_eq!(loaded.paste_shortcut, PasteShortcut::CtrlShiftV);
        assert_eq!(loaded.hotkey_binding, "<Control><Shift>k");
        assert!(loaded.show_popup_on_hotkey);
        assert_eq!(loaded.style_prompt, "Custom prompt");
        assert_eq!(loaded.custom_vocabulary, "GnomeASR, PipeWire, Groq");
        assert_eq!(loaded.portal_restore_token, "tok-123");
        assert_eq!(loaded.local_unload_mode, LocalUnloadMode::After1Min);
        assert!(!loaded.local_check_model_updates);
        assert_eq!(loaded.local_last_update_check_ts, 1_700_000_000);

        // Partial TOML should cleanly fall back to defaults including DEFAULT_STYLE_PROMPT.
        fs::write(&path, "temperature = 9.0\nmax_recording_secs = 42\n").expect("write partial");
        let sanitized = Config::load_from_path(&path);
        assert_eq!(sanitized.provider, Provider::Groq);
        assert_eq!(sanitized.gemini_model, GeminiModel::GeminiTranscribe1);
        assert_eq!(sanitized.gemini_mode, GeminiMode::Smart);
        assert_eq!(sanitized.max_recording_secs, 180);
        assert_eq!(sanitized.temperature, 1.0);
        assert_eq!(sanitized.style_prompt, DEFAULT_STYLE_PROMPT);
        assert_eq!(sanitized.model, WhisperModel::WhisperLargeV3Turbo);
        assert_eq!(sanitized.paste_backend, PasteBackend::Auto);
        assert_eq!(sanitized.paste_shortcut, PasteShortcut::Auto);
        assert_eq!(sanitized.local_unload_mode, LocalUnloadMode::After5Min);
        assert!(sanitized.local_check_model_updates);
        assert_eq!(sanitized.local_last_update_check_ts, 0);

        // Unmodified legacy v1 prompt should auto-migrate to the clean EN+RU prompt.
        let legacy_toml = format!("style_prompt = {:?}\n", LEGACY_STYLE_PROMPT_V1);
        fs::write(&path, legacy_toml).expect("write legacy prompt");
        let migrated = Config::load_from_path(&path);
        assert_eq!(migrated.style_prompt, DEFAULT_STYLE_PROMPT);

        // Legacy v1.2.0 gemini35_transcribe config value should migrate seamlessly.
        fs::write(
            &path,
            "provider = \"gemini\"\ngemini_model = \"gemini35_transcribe\"\n",
        )
        .expect("write legacy gemini35 config");
        let legacy_gemini = Config::load_from_path(&path);
        assert_eq!(legacy_gemini.provider, Provider::Gemini);
        assert_eq!(legacy_gemini.gemini_model, GeminiModel::GeminiTranscribe1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_switching_and_bcp47_language_mapping_work_as_expected() {
        let mut cfg = Config::default();
        assert_eq!(
            cfg.active_target(),
            TranscriptionTarget::Groq(WhisperModel::WhisperLargeV3Turbo)
        );

        cfg.apply_target(TranscriptionTarget::Gemini(
            GeminiModel::GeminiTranscribe1,
            GeminiMode::Verbatim,
        ));
        assert_eq!(cfg.provider, Provider::Gemini);
        assert_eq!(cfg.gemini_mode, GeminiMode::Verbatim);
        assert_eq!(
            cfg.active_target(),
            TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim)
        );

        cfg.apply_target(TranscriptionTarget::Groq(WhisperModel::WhisperLargeV3));
        assert_eq!(cfg.provider, Provider::Groq);
        assert_eq!(cfg.model, WhisperModel::WhisperLargeV3);

        assert_eq!(DictationLanguage::Auto.as_bcp47_str(), None);
        assert_eq!(DictationLanguage::En.as_bcp47_str(), Some("en-US"));
        assert_eq!(DictationLanguage::Ru.as_bcp47_str(), Some("ru-RU"));
        assert_eq!(DictationLanguage::Uk.as_bcp47_str(), Some("uk-UA"));

        let keys_only_gemini = ApiKeys {
            groq: String::new(),
            gemini: "AIza-test".to_string(),
        };
        let avail = TranscriptionTarget::available_for(&keys_only_gemini, false);
        assert_eq!(
            avail,
            vec![
                TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart),
                TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim),
            ]
        );
        let avail_with_local = TranscriptionTarget::available_for(&keys_only_gemini, true);
        assert_eq!(
            avail_with_local,
            vec![
                TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart),
                TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Verbatim),
                TranscriptionTarget::Local,
            ]
        );

        cfg.apply_target(TranscriptionTarget::Local);
        assert_eq!(cfg.provider, Provider::Local);
        assert_eq!(cfg.active_target(), TranscriptionTarget::Local);
        assert_eq!(
            LocalUnloadMode::Immediately.as_duration(),
            Some(std::time::Duration::ZERO)
        );
        assert_eq!(LocalUnloadMode::Never.as_duration(), None);
        assert_eq!(
            LocalUnloadMode::After5Min.as_duration(),
            Some(std::time::Duration::from_secs(300))
        );
    }
}
