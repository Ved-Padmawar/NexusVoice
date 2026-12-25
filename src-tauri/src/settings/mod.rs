//! Saved preferences: one versioned `settings.json`, replaced atomically on
//! every change. API keys never touch the file; they live in the OS
//! credential store (`secrets`).

pub mod formatter;
mod migrate;
mod secrets;
pub mod server;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::mirror::{Committed, Patch, Slice, Store};
use crate::models::catalog::{self, ModelEntry};
use crate::models::idle::ModelUnload;
use crate::models::language::{self, LanguageSettings};
use crate::models::provider::{self, canonical_override, ModelRanking};
use crate::sync::lock_recovering;
use crate::text::llm::FormatConfig;

use formatter::{FormatterDraft, FormatterSettings, FormatterView};
use secrets::ApiKey;
pub use secrets::Secrets;
use server::{ServerSettings, ServerView};

const FILE_NAME: &str = "settings.json";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PillTheme {
    #[default]
    Steel,
    Midnight,
    Aurora,
    Canvas,
    Dawn,
    Glass,
}

/// The pill's shape. Each shape draws your voice its own way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PillLook {
    #[default]
    Capsule,
    Orb,
    Island,
    Display,
}

/// How the capsule draws the capture levels. All of them read the same frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum WaveformStyle {
    #[default]
    Bars,
    Memo,
    Eq,
    Spectrum,
    Ribbon,
    Scope,
    Dots,
    Radial,
    Blob,
    Bounce,
}

/// How the orb draws your voice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OrbVoice {
    #[default]
    Liquid,
    Ripple,
    Iris,
    Core,
}

/// How the island draws your voice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum IslandVoice {
    #[default]
    Timeline,
    Stream,
    Beat,
    Analyser,
}

/// How the display draws your voice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DisplayVoice {
    #[default]
    Matrix,
    Vu,
}

/// Where the capsule shows the live transcript. Other shapes have one place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TranscriptPlacement {
    /// The capsule opens into a card.
    #[default]
    Card,
    /// A bubble floats above the capsule.
    Bubble,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TranscriptSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// What the pill does between recordings. The pill window stays open and
/// click-through either way; only the pill itself goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PillWhenIdle {
    #[default]
    Show,
    Hide,
    /// Stay a few seconds after a recording, then hide.
    Linger,
}

/// How a finished transcript is pasted where the clipboard route applies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PasteMode {
    /// Ctrl+Shift+V in a terminal, Ctrl+V anywhere else.
    #[default]
    Auto,
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
    /// Leave the transcript on the clipboard and send no keys.
    CopyOnly,
}

/// Whether dictations keep their audio, and for how many of the newest ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedAudio {
    pub enabled: bool,
    pub keep: u32,
}

impl SavedAudio {
    pub const KEEP_RANGE: std::ops::RangeInclusive<u32> = 1..=100;

    fn apply(&mut self, change: SavedAudioSetting) {
        match change {
            SavedAudioSetting::Enabled(on) => self.enabled = on,
            SavedAudioSetting::Keep(keep) => self.keep = keep,
        }
    }
}

/// One saved-audio choice, changed on its own, so a quick toggle and a change
/// of the limit can't overwrite each other.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum SavedAudioSetting {
    Enabled(bool),
    Keep(u32),
}

impl Default for SavedAudio {
    fn default() -> Self {
        Self {
            enabled: true,
            keep: 10,
        }
    }
}

/// Preferences both windows read: the settings screen edits them, the pill
/// draws with them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PillSettings {
    pub theme: PillTheme,
    pub look: PillLook,
    /// The capsule's voice.
    pub waveform_style: WaveformStyle,
    pub orb_voice: OrbVoice,
    pub island_voice: IslandVoice,
    pub display_voice: DisplayVoice,
    /// Show the words on the pill while recording. Display only.
    pub live_transcript: bool,
    pub transcript_placement: TranscriptPlacement,
    pub transcript_size: TranscriptSize,
    /// Chime once the microphone is live, in either recording mode.
    pub start_sound: bool,
    pub when_idle: PillWhenIdle,
}

/// One pill preference, changed on its own, so two quick edits of different
/// ones can't overwrite each other.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum PillSetting {
    Theme(PillTheme),
    Look(PillLook),
    WaveformStyle(WaveformStyle),
    OrbVoice(OrbVoice),
    IslandVoice(IslandVoice),
    DisplayVoice(DisplayVoice),
    LiveTranscript(bool),
    TranscriptPlacement(TranscriptPlacement),
    TranscriptSize(TranscriptSize),
    StartSound(bool),
    WhenIdle(PillWhenIdle),
}

impl PillSettings {
    fn apply(&mut self, change: PillSetting) {
        match change {
            PillSetting::Theme(theme) => self.theme = theme,
            PillSetting::Look(look) => self.look = look,
            PillSetting::WaveformStyle(style) => self.waveform_style = style,
            PillSetting::OrbVoice(voice) => self.orb_voice = voice,
            PillSetting::IslandVoice(voice) => self.island_voice = voice,
            PillSetting::DisplayVoice(voice) => self.display_voice = voice,
            PillSetting::LiveTranscript(on) => self.live_transcript = on,
            PillSetting::TranscriptPlacement(placement) => self.transcript_placement = placement,
            PillSetting::TranscriptSize(size) => self.transcript_size = size,
            PillSetting::StartSound(on) => self.start_sound = on,
            PillSetting::WhenIdle(when) => self.when_idle = when,
        }
    }
}

/// The global shortcuts, by role. `None` leaves a role unbound.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyBindings {
    pub push_to_talk: Option<String>,
    pub dictation: Option<String>,
    pub dictation_commit: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SettingsFile {
    version: u32,
    hotkeys: HotkeyBindings,
    /// Catalog id of the chosen model; `None` follows the recommendation.
    model: Option<String>,
    server: ServerSettings,
    /// Transcribe for other devices.
    sharing: bool,
    model_unload: ModelUnload,
    /// ISO code or `auto`; `None` when never chosen.
    language: Option<String>,
    /// Input device id (`host:device`); `None` follows the OS default.
    input_device: Option<String>,
    keep_mic_open: bool,
    saved_audio: SavedAudio,
    paste_mode: PasteMode,
    formatter: FormatterSettings,
    pill: PillSettings,
}

/// What a write can change: the file, and which providers have a key in the
/// credential store, so building the view never asks the store.
#[derive(Debug, Clone, PartialEq)]
struct Saved {
    file: SettingsFile,
    keyed: BTreeSet<String>,
    /// Whether models run on a GPU, which the recommendation weighs.
    on_gpu: bool,
}

impl Saved {
    /// The model recordings use: the server's while it transcribes.
    fn active_model(&self) -> &'static ModelEntry {
        let chosen = if self.file.server.enabled {
            &self.file.server.model
        } else {
            &self.file.model
        };
        let id = chosen
            .as_deref()
            .and_then(canonical_override)
            .unwrap_or_else(|| self.picks().best.id.as_str());
        catalog::find(id).expect("selected model is in the catalog")
    }

    /// Apply a `change` that can switch the active model, and reset a language
    /// the new one doesn't speak. Returns whether it did. Both share one write,
    /// so no other change can land in between.
    fn switch_model(&mut self, change: impl FnOnce(&mut SettingsFile)) -> bool {
        let before = self.active_model();
        change(&mut self.file);
        let model = self.active_model();
        let reset = model.id != before.id
            && self
                .file
                .language
                .as_deref()
                .is_some_and(|code| !language::model_covers(model, code));
        if reset {
            self.file.language = Some(language::DEFAULT.to_owned());
        }
        reset
    }

    fn picks(&self) -> provider::Picks {
        provider::recommend(self.file.language.as_deref(), self.on_gpu)
    }

    fn set_key_status(&mut self, provider: &str, has_key: bool) {
        if has_key {
            self.keyed.insert(provider.to_owned());
        } else {
            self.keyed.remove(provider);
        }
    }
}

/// What the windows mirror of the saved preferences. Keys never belong here.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    /// Catalog id of the model recordings use: the server's while it
    /// transcribes, else the saved choice, else the recommended pick.
    pub active_model: String,
    pub server: ServerView,
    /// Transcribe for other devices. Has no effect while a server transcribes.
    pub sharing: bool,
    /// The models for the saved language on this machine, best first.
    pub ranking: ModelRanking,
    /// The saved shortcuts; the OS may grant fewer (`Patch::Hotkeys`).
    pub hotkeys: HotkeyBindings,
    /// The active model's languages, with the saved one marked.
    pub language: LanguageSettings,
    pub model_unload: ModelUnload,
    /// Input device id; `None` follows the OS default.
    pub input_device: Option<String>,
    pub keep_mic_open: bool,
    pub saved_audio: SavedAudio,
    pub paste_mode: PasteMode,
    pub formatter: FormatterView,
    pub pill: PillSettings,
}

impl Slice for Saved {
    fn patch(&self) -> Patch {
        let file = &self.file;
        let model = self.active_model();
        Patch::Settings(Box::new(SettingsView {
            active_model: model.id.clone(),
            server: file.server.view(),
            sharing: file.sharing,
            ranking: provider::rank(file.language.as_deref(), self.on_gpu),
            hotkeys: file.hotkeys.clone(),
            language: language::options(model, file.language.as_deref()),
            model_unload: file.model_unload,
            input_device: file.input_device.clone(),
            keep_mic_open: file.keep_mic_open,
            saved_audio: file.saved_audio,
            paste_mode: file.paste_mode,
            formatter: file.formatter.view(&self.keyed),
            pill: file.pill,
        }))
    }
}

pub struct Settings {
    path: PathBuf,
    saved: Store<Saved>,
    secrets: Secrets,
    changing_formatter: Mutex<()>,
}

impl Settings {
    /// Read `settings.json`, importing the per-setting files of older
    /// versions when it does not exist yet.
    pub fn load(app_data_dir: &Path, secrets: Secrets) -> Self {
        let path = app_data_dir.join(FILE_NAME);
        let file = if let Ok(json) = std::fs::read_to_string(&path) {
            serde_json::from_str(&json).unwrap_or_else(|e| {
                log::error!("settings.json is unreadable, using defaults: {e}");
                SettingsFile::default()
            })
        } else {
            let imported = migrate::import(app_data_dir, &secrets);
            match write_atomic(&path, &imported.file) {
                Ok(()) => imported.remove_sources(),
                Err(e) => log::error!("could not write settings.json: {e}"),
            }
            imported.file
        };
        let keyed = file
            .formatter
            .endpoints
            .keys()
            .filter(|provider| secrets.api_key(ApiKey::Formatter(provider)).is_some())
            .cloned()
            .collect();
        Self {
            path,
            saved: Store::new(Saved {
                file,
                keyed,
                on_gpu: provider::on_gpu(),
            }),
            secrets,
            changing_formatter: Mutex::default(),
        }
    }

    /// The only write: apply `change` and write the file; memory and the
    /// windows change only once the file has.
    fn update(&self, change: impl FnOnce(&mut Saved)) -> std::io::Result<Committed> {
        self.saved
            .update(change, |next| write_atomic(&self.path, &next.file))
    }

    fn read<T>(&self, get: impl FnOnce(&SettingsFile) -> T) -> T {
        self.saved.read(|saved| get(&saved.file))
    }

    pub fn hotkeys(&self) -> HotkeyBindings {
        self.read(|f| f.hotkeys.clone())
    }

    pub fn set_hotkeys(&self, hotkeys: HotkeyBindings) -> std::io::Result<Committed> {
        self.update(|s| s.file.hotkeys = hotkeys)
    }

    #[cfg(test)]
    fn model(&self) -> Option<String> {
        self.read(|f| f.model.clone())
    }

    pub fn active_model(&self) -> &'static ModelEntry {
        self.saved.read(Saved::active_model)
    }

    /// Save a `change` to which model is active. Also returns whether it reset
    /// the language.
    fn switch_model(
        &self,
        change: impl FnOnce(&mut SettingsFile),
    ) -> std::io::Result<(Committed, bool)> {
        let mut reset = false;
        let committed = self.update(|saved| reset = saved.switch_model(change))?;
        Ok((committed, reset))
    }

    /// Choose this PC's model. Also returns whether that reset the language.
    pub fn select_model(&self, entry: Option<&ModelEntry>) -> std::io::Result<(Committed, bool)> {
        self.switch_model(|file| file.model = entry.map(|entry| entry.id.clone()))
    }

    /// Whether a server transcribes instead of this PC.
    pub fn uses_server(&self) -> bool {
        self.read(|f| f.server.enabled)
    }

    /// Whether this PC transcribes for other devices. Not while a server does
    /// its own: audio is never passed on.
    pub fn shares(&self) -> bool {
        self.read(|f| f.sharing && !f.server.enabled)
    }

    pub fn set_sharing(&self, sharing: bool) -> std::io::Result<Committed> {
        self.update(|saved| saved.file.sharing = sharing)
    }

    /// The key other devices connect with, saved from `new` the first time.
    pub fn host_key(&self, new: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
        if let Some(key) = self.secrets.read_api_key(ApiKey::Host)? {
            return Ok(key);
        }
        let key = new()?;
        self.secrets.set_api_key(ApiKey::Host, &key)?;
        Ok(key)
    }

    /// The server's address and key, while it transcribes.
    pub fn server_access(&self) -> Option<(String, String)> {
        let server = self.read(|f| f.server.clone());
        server.enabled.then(|| {
            let api_key = self.server_key(&server.address);
            (server.address, api_key)
        })
    }

    /// The key saved for the server at `address`; empty for any other, which
    /// must not receive it.
    pub fn server_key(&self, address: &str) -> String {
        if self.read(|f| f.server.address != address) {
            return String::new();
        }
        self.secrets.api_key(ApiKey::Server).unwrap_or_default()
    }

    /// Save a server and transcribe there. Also returns whether that reset the
    /// language.
    pub fn save_server(&self, address: &str, api_key: &str) -> Result<(Committed, bool), String> {
        let before = self.secrets.read_api_key(ApiKey::Server)?;
        self.secrets.set_api_key(ApiKey::Server, api_key)?;
        self.switch_model(|file| {
            if file.server.address != address {
                file.server.model = None;
            }
            address.clone_into(&mut file.server.address);
            file.server.enabled = true;
        })
        .map_err(|e| {
            // The old address needs its own key back.
            if let Err(restore) = self
                .secrets
                .replace_api_key(ApiKey::Server, before.as_deref())
            {
                log::error!("could not restore the server's API key: {restore}");
            }
            e.to_string()
        })
    }

    /// Also returns whether that reset the language.
    pub fn set_server_enabled(&self, enabled: bool) -> std::io::Result<(Committed, bool)> {
        self.switch_model(|file| file.server.enabled = enabled)
    }

    /// Note the model the server has now. Returns whether that reset the
    /// language.
    pub fn follow_server_model(&self, id: Option<String>) -> std::io::Result<bool> {
        self.switch_model(|file| file.server.model = id)
            .map(|(_, reset)| reset)
    }

    pub fn model_unload(&self) -> ModelUnload {
        self.read(|f| f.model_unload)
    }

    pub fn set_model_unload(&self, policy: ModelUnload) -> std::io::Result<Committed> {
        self.update(|s| s.file.model_unload = policy)
    }

    pub fn language(&self) -> Option<String> {
        self.read(|f| f.language.clone())
    }

    #[cfg(test)]
    fn set_language(&self, code: Option<String>) -> std::io::Result<Committed> {
        self.update(|s| s.file.language = code)
    }

    /// Choosing a language before any model: the choice of model goes back to
    /// the recommendation, which speaks it.
    pub fn set_setup_language(&self, code: String) -> std::io::Result<Option<Committed>> {
        if !language::is_spoken(&code) {
            return Ok(None);
        }
        self.update(|saved| {
            saved.file.model = None;
            saved.file.language = Some(code);
        })
        .map(Some)
    }

    pub fn set_supported_language(
        &self,
        code: Option<String>,
    ) -> std::io::Result<Option<Committed>> {
        let mut accepted = false;
        let committed = self.update(|saved| {
            accepted = code.as_deref().is_none_or(|code| {
                code == language::AUTO
                    || saved
                        .active_model()
                        .languages
                        .iter()
                        .any(|offered| offered == code)
            });
            if accepted {
                saved.file.language = code;
            }
        })?;
        Ok(accepted.then_some(committed))
    }

    pub fn input_device(&self) -> Option<String> {
        self.read(|f| f.input_device.clone())
    }

    pub fn set_input_device(&self, id: Option<String>) -> std::io::Result<Committed> {
        self.update(|s| s.file.input_device = id)
    }

    pub fn keep_mic_open(&self) -> bool {
        self.read(|f| f.keep_mic_open)
    }

    pub fn set_keep_mic_open(&self, keep: bool) -> std::io::Result<Committed> {
        self.update(|s| s.file.keep_mic_open = keep)
    }

    pub fn saved_audio(&self) -> SavedAudio {
        self.read(|f| f.saved_audio)
    }

    pub fn set_saved_audio(&self, change: SavedAudioSetting) -> std::io::Result<Committed> {
        self.update(|s| s.file.saved_audio.apply(change))
    }

    /// Only Windows pastes through the clipboard with a chosen shortcut.
    #[cfg(windows)]
    pub fn paste_mode(&self) -> PasteMode {
        self.read(|f| f.paste_mode)
    }

    pub fn set_paste_mode(&self, mode: PasteMode) -> std::io::Result<Committed> {
        self.update(|s| s.file.paste_mode = mode)
    }

    pub fn pill(&self) -> PillSettings {
        self.read(|f| f.pill)
    }

    /// The pill settings, and the settings revision they were read at.
    pub fn pill_at(&self) -> (PillSettings, u64) {
        self.saved.read_at(|saved| saved.file.pill)
    }

    pub fn set_pill(&self, change: PillSetting) -> std::io::Result<Committed> {
        self.update(|s| s.file.pill.apply(change))
    }

    pub fn set_formatter_enabled(&self, enabled: bool) -> std::io::Result<Committed> {
        self.update(|s| s.file.formatter.enabled = enabled)
    }

    /// The endpoint goes to the file, its key to the credential store.
    pub fn save_formatter_endpoint(&self, draft: &FormatterDraft) -> Result<Committed, String> {
        let _changing = lock_recovering(&self.changing_formatter);
        let Some(key) = draft.profile.api_key.as_deref().map(str::trim) else {
            return self
                .update(|s| draft.apply(&mut s.file.formatter))
                .map_err(|e| e.to_string());
        };
        let provider = &draft.provider;
        let account = ApiKey::Formatter(provider);
        let before = self.secrets.read_api_key(account)?;
        let next = (!key.is_empty()).then_some(key);
        self.secrets.replace_api_key(account, next)?;
        match self.update(|s| {
            draft.apply(&mut s.file.formatter);
            s.set_key_status(provider, next.is_some());
        }) {
            Ok(committed) => Ok(committed),
            Err(e) => {
                if let Err(restore) = self.secrets.replace_api_key(account, before.as_deref()) {
                    log::error!("saving the formatter endpoint failed: {e}; restoring its API key failed: {restore}");
                    let has_key = self.secrets.read_api_key(account).map_or_else(
                        |e| {
                            log::warn!("{e}");
                            next.is_some()
                        },
                        |key| key.is_some(),
                    );
                    self.saved.set(|s| s.set_key_status(provider, has_key));
                    return Err("The formatter endpoint wasn’t saved, and the previous API key couldn’t be restored.".into());
                }
                Err(e.to_string())
            }
        }
    }

    /// The formatter as the finalize step calls it, with its key.
    pub fn format_config(&self) -> FormatConfig {
        let _changing = lock_recovering(&self.changing_formatter);
        self.read(|f| f.formatter.clone()).resolve(&self.secrets)
    }

    /// An unsaved draft from the settings screen, completed with the saved
    /// key where the draft leaves it unchanged.
    pub fn format_config_for(&self, draft: &FormatterDraft) -> FormatConfig {
        let _changing = lock_recovering(&self.changing_formatter);
        draft.resolve(&self.secrets)
    }
}

/// Write to a sibling temp file, then rename it over the target, so a crash
/// mid-write leaves the previous file intact.
fn write_atomic(path: &Path, file: &SettingsFile) -> std::io::Result<()> {
    let file = SettingsFile {
        version: VERSION,
        ..file.clone()
    };
    let json = serde_json::to_vec_pretty(&file).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
#[path = "../../tests/unit/settings/mod.rs"]
mod tests;
