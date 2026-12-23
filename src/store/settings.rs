//! User settings (`settings.json`). Every field tolerates missing or unknown values in the file.
use super::customize::Customization;
use super::versioned::Versioned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Accent colour presets. The UI maps each id to concrete colours.
pub const ACCENT_IDS: [&str; 7] = [
    "indigo", "teal", "blue", "violet", "pink", "orange", "green",
];
pub const DEFAULT_ACCENT: &str = "indigo";
pub const CACHE_LIMIT_RANGE_MB: (u64, u64) = (64, 4096);
pub const DEFAULT_CACHE_LIMIT_MB: u64 = 512;
pub const DEFAULT_LB_URL: &str = "https://api.listenbrainz.org";

fn default_lb_url() -> String {
    DEFAULT_LB_URL.to_owned()
}

/// Validate a custom ListenBrainz server URL: HTTPS only, non-empty host, no embedded
/// credentials, no query string, and no fragment.
pub fn validate_lb_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(trimmed).map_err(|_| "scrobble.err.lb_url")?;
    if url.scheme() != "https" || url.host_str().is_none_or(str::is_empty) {
        return Err("scrobble.err.lb_url");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("scrobble.err.lb_url");
    }
    if url.fragment().is_some() || url.query().is_some() {
        return Err("scrobble.err.lb_url");
    }
    Ok(trimmed.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalHotkeyAction {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
    ShowHide,
}

impl GlobalHotkeyAction {
    pub const ALL: [Self; 7] = [
        Self::PlayPause,
        Self::Next,
        Self::Previous,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Mute,
        Self::ShowHide,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePref {
    /// Follow the operating system (its language when Whytify has it, otherwise English).
    #[default]
    System,
    Tr,
    En,
    De,
    Es,
    Fr,
    Pt,
    It,
    Ru,
    Uk,
    Pl,
    Nl,
    Ja,
    Ko,
    Zh,
    Id,
}

impl LanguagePref {
    /// The explicit choice for `lang`.
    pub fn from_lang(lang: crate::i18n::Lang) -> Self {
        use crate::i18n::Lang;
        match lang {
            Lang::Tr => Self::Tr,
            Lang::En => Self::En,
            Lang::De => Self::De,
            Lang::Es => Self::Es,
            Lang::Fr => Self::Fr,
            Lang::Pt => Self::Pt,
            Lang::It => Self::It,
            Lang::Ru => Self::Ru,
            Lang::Uk => Self::Uk,
            Lang::Pl => Self::Pl,
            Lang::Nl => Self::Nl,
            Lang::Ja => Self::Ja,
            Lang::Ko => Self::Ko,
            Lang::Zh => Self::Zh,
            Lang::Id => Self::Id,
        }
    }

    /// The chosen language, or `None` to follow the system.
    pub fn lang(self) -> Option<crate::i18n::Lang> {
        crate::i18n::Lang::ALL
            .into_iter()
            .find(|l| Self::from_lang(*l) == self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    Light,
    #[default]
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubleClickAction {
    #[default]
    PlayNow,
    AddToQueue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioQuality {
    Economy,
    #[default]
    High,
}

/// Reverb character of the sound effects. Ids (`snake_case`) match `assets/fx_ir.js`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReverbPreset {
    #[default]
    Off,
    Room,
    Salon,
    Hall,
    Cathedral,
    Plate,
}

impl ReverbPreset {
    pub const ALL: [ReverbPreset; 6] = [
        ReverbPreset::Off,
        ReverbPreset::Room,
        ReverbPreset::Salon,
        ReverbPreset::Hall,
        ReverbPreset::Cathedral,
        ReverbPreset::Plate,
    ];

    /// Stable id used by the JS side and in `settings.json`.
    pub fn id(self) -> &'static str {
        match self {
            ReverbPreset::Off => "off",
            ReverbPreset::Room => "room",
            ReverbPreset::Salon => "salon",
            ReverbPreset::Hall => "hall",
            ReverbPreset::Cathedral => "cathedral",
            ReverbPreset::Plate => "plate",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// Wet/dry mix of the reverb, in percent.
pub const FX_MIX_MAX: u8 = 100;
pub const DEFAULT_FX_MIX: u8 = 30;
/// Bass boost range in dB (low shelf).
pub const FX_BASS_MAX_DB: u8 = 12;
/// Equalizer: ten bands, each within +-this many dB.
pub const EQ_BANDS: usize = 10;
pub const EQ_MAX_DB: i8 = 12;
pub const EQ_PRESETS_MAX: usize = 20;
pub const EQ_NAME_MAX: usize = 24;
pub const FX_DRIVE_MAX: u8 = 100;
/// Longest crossfade, in seconds.
pub const FX_FADE_MAX: u8 = 12;

/// Longest user stylesheet kept, in bytes.
pub const USER_CSS_MAX: usize = 64 * 1024;

pub const PEQ_BANDS_MAX: usize = 8;
pub const PEQ_FREQ_MIN: u16 = 20;
pub const PEQ_FREQ_MAX: u16 = 20_000;
pub const PEQ_Q_X10_MIN: u8 = 3;
pub const PEQ_Q_X10_MAX: u8 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub const fn id(self) -> &'static str {
        match self {
            ReplayGainMode::Off => "off",
            ReplayGainMode::Track => "track",
            ReplayGainMode::Album => "album",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "track" => Self::Track,
            "album" => Self::Album,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqMode {
    #[default]
    Graphic,
    Parametric,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeqType {
    LowShelf,
    #[default]
    Peaking,
    HighShelf,
}

impl PeqType {
    pub const ALL: [PeqType; 3] = [PeqType::LowShelf, PeqType::Peaking, PeqType::HighShelf];

    pub const fn id(self) -> &'static str {
        match self {
            PeqType::LowShelf => "lowshelf",
            PeqType::Peaking => "peaking",
            PeqType::HighShelf => "highshelf",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeqBand {
    pub filter_type: PeqType,
    pub freq_hz: u16,
    pub gain_db: i8,
    pub q_x10: u8,
}

impl Default for PeqBand {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl PeqBand {
    pub const DEFAULT: Self = Self {
        filter_type: PeqType::Peaking,
        freq_hz: 1000,
        gain_db: 0,
        q_x10: 14,
    };

    pub fn sanitize(self) -> Self {
        Self {
            filter_type: self.filter_type,
            freq_hz: self.freq_hz.clamp(PEQ_FREQ_MIN, PEQ_FREQ_MAX),
            gain_db: self.gain_db.clamp(-EQ_MAX_DB, EQ_MAX_DB),
            q_x10: self.q_x10.clamp(PEQ_Q_X10_MIN, PEQ_Q_X10_MAX),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeqPreset {
    pub name: String,
    pub preamp_db: i8,
    pub bands: Vec<PeqBand>,
}

/// A user-saved equalizer curve.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqPreset {
    pub name: String,
    pub bands: [i8; EQ_BANDS],
}

/// Replace an unreadable value by the field's default instead of failing the whole file.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    Ok(T::deserialize(Value::deserialize(d)?).unwrap_or_default())
}

fn yes() -> bool {
    true
}
fn default_accent() -> String {
    DEFAULT_ACCENT.to_owned()
}
fn default_cache() -> u64 {
    DEFAULT_CACHE_LIMIT_MB
}
fn lenient_true<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(bool::deserialize(Value::deserialize(d)?).unwrap_or(true))
}
fn lenient_accent<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(String::deserialize(Value::deserialize(d)?).unwrap_or_else(|_| default_accent()))
}
fn lenient_mix<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(u8::deserialize(Value::deserialize(d)?).unwrap_or(DEFAULT_FX_MIX))
}
fn lenient_cache<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(u64::deserialize(Value::deserialize(d)?).unwrap_or(DEFAULT_CACHE_LIMIT_MB))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "lenient")]
    pub language: LanguagePref,
    #[serde(deserialize_with = "lenient")]
    pub theme: ThemePref,
    #[serde(deserialize_with = "lenient_accent")]
    pub accent: String,
    #[serde(deserialize_with = "lenient")]
    pub low_power: bool,
    #[serde(deserialize_with = "lenient_true")]
    pub autoplay_similar: bool,
    #[serde(deserialize_with = "lenient")]
    pub double_click: DoubleClickAction,
    #[serde(deserialize_with = "lenient_true")]
    pub resume_queue: bool,
    #[serde(deserialize_with = "lenient_true")]
    pub pause_on_device_change: bool,
    #[serde(deserialize_with = "lenient_true")]
    pub stop_on_task_removed: bool,
    /// Selected audio output device id (`""` = system default).
    #[serde(default, deserialize_with = "lenient")]
    pub output_device: String,
    #[serde(deserialize_with = "lenient")]
    pub audio_quality: AudioQuality,
    /// Not shown any more (nothing fills the cache); kept so settings files round-trip.
    #[serde(deserialize_with = "lenient_cache")]
    pub cache_limit_mb: u64,
    /// Opt-in: fetch lyrics from LRCLIB (sends title/artist/album/duration).
    #[serde(deserialize_with = "lenient")]
    pub lyrics_enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub onboarding_done: bool,
    /// Sound effects that are remembered between runs. Speed and pitch are not: they start neutral
    /// on every launch so a forgotten "nightcore" never surprises the next session.
    #[serde(deserialize_with = "lenient")]
    pub fx_reverb: ReverbPreset,
    #[serde(deserialize_with = "lenient_mix")]
    pub fx_reverb_mix: u8,
    #[serde(deserialize_with = "lenient")]
    pub fx_bass_db: u8,
    /// "Speed and pitch linked" switch.
    #[serde(deserialize_with = "lenient")]
    pub fx_linked: bool,
    /// Equalizer gains in dB, 32 Hz to 16 kHz.
    #[serde(deserialize_with = "lenient")]
    pub fx_eq: [i8; EQ_BANDS],
    #[serde(deserialize_with = "lenient")]
    pub eq_presets: Vec<EqPreset>,
    /// Active EQ mode (10-band graphic vs parametric).
    #[serde(default, deserialize_with = "lenient")]
    pub fx_eq_mode: EqMode,
    /// Parametric EQ preamp in dB (-12..=12).
    #[serde(default, deserialize_with = "lenient")]
    pub fx_peq_preamp_db: i8,
    /// Parametric EQ bands (up to 8).
    #[serde(default, deserialize_with = "lenient")]
    pub fx_peq_bands: Vec<PeqBand>,
    /// User-saved parametric EQ presets.
    #[serde(default, deserialize_with = "lenient")]
    pub peq_presets: Vec<PeqPreset>,
    /// Distortion amount in percent.
    #[serde(deserialize_with = "lenient")]
    pub fx_drive: u8,
    /// Keep every song near the same loudness.
    #[serde(deserialize_with = "lenient")]
    pub fx_level: bool,
    /// Fade out the end and fade in the start of songs, in seconds (0 = off).
    #[serde(deserialize_with = "lenient")]
    pub fx_fade: u8,
    /// ReplayGain loudness normalization mode (off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub fx_rg_mode: ReplayGainMode,
    /// ReplayGain preamp in dB (-12..=12).
    #[serde(default, deserialize_with = "lenient")]
    pub fx_rg_preamp_db: i8,
    /// Watched local music folders (default empty).
    #[serde(default)]
    pub watched_folders: Vec<String>,
    /// Back up local audio files into the data dir before overwriting tags (default on).
    #[serde(default = "yes", deserialize_with = "lenient_true")]
    pub tag_editor_backup: bool,
    /// Enable ListenBrainz scrobbling (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub scrobble_lb_enabled: bool,
    /// ListenBrainz server base URL (HTTPS only, default https://api.listenbrainz.org).
    #[serde(default = "default_lb_url", deserialize_with = "lenient")]
    pub scrobble_lb_url: String,
    /// Enable Last.fm scrobbling (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub scrobble_lastfm_enabled: bool,
    /// Send "now playing" updates to connected scrobbling services (default off).
    #[serde(default, deserialize_with = "lenient")]
    pub scrobble_now_playing: bool,
    /// Strip common suffixes such as "(Official Video)" before scrobbling (default off).
    #[serde(default, deserialize_with = "lenient")]
    pub scrobble_clean_titles: bool,
    /// Enable Internet Radio directory & streaming (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub radio_enabled: bool,
    /// Send anonymous Radio Browser click counts when starting a station (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub radio_click_counting: bool,
    /// Enable Podcasts directory, RSS subscriptions & playback (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub podcasts_enabled: bool,
    /// Refresh subscribed podcast feeds in the background 12 s after launch (off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub podcast_refresh_on_launch: bool,
    /// Delete downloaded podcast episode files after they are marked played (off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub podcast_delete_after_played: bool,
    /// Enable system-wide global hotkeys (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub global_hotkeys_enabled: bool,
    /// Action -> canonical physical key combo (e.g. `"Ctrl+Alt+Space"`).
    #[serde(default)]
    pub global_hotkeys: HashMap<GlobalHotkeyAction, String>,
    /// Show the current song as "Listening to" in Discord (opt-in; talks only to local Discord).
    #[serde(deserialize_with = "lenient")]
    pub discord_enabled: bool,
    /// User-provided Discord Application ID (empty = Discord presence disabled).
    #[serde(default, deserialize_with = "lenient")]
    pub discord_app_id: String,
    /// Enable Audius music provider (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub provider_audius: bool,
    /// Enable Jamendo music provider (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub provider_jamendo: bool,
    /// User-supplied Jamendo API client_id (empty = not configured).
    #[serde(default, deserialize_with = "lenient")]
    pub jamendo_client_id: String,
    /// Enable Internet Archive audio provider (opt-in, off by default).
    #[serde(default, deserialize_with = "lenient")]
    pub provider_archive: bool,
    /// Only show Internet Archive items with an explicit license or open collection.
    #[serde(default = "yes", deserialize_with = "lenient_true")]
    pub archive_require_license: bool,
    /// Closing the window keeps Whytify playing in the system tray.
    #[serde(deserialize_with = "lenient")]
    pub close_to_tray: bool,
    /// The user's own stylesheet, applied after the app's.
    #[serde(deserialize_with = "lenient")]
    pub user_css: String,
    /// Look-and-layout choices (Ayarlar › Özelleştirme).
    #[serde(deserialize_with = "lenient")]
    pub custom: Customization,
    /// The user's own Spotify app id, for "Sign in with Spotify" (empty: not set).
    #[serde(deserialize_with = "lenient")]
    pub spotify_client_id: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePref::System,
            theme: ThemePref::Dark,
            accent: default_accent(),
            low_power: cfg!(target_os = "android"),
            autoplay_similar: yes(),
            double_click: DoubleClickAction::PlayNow,
            resume_queue: yes(),
            pause_on_device_change: yes(),
            stop_on_task_removed: yes(),
            output_device: String::new(),
            audio_quality: AudioQuality::High,
            cache_limit_mb: default_cache(),
            lyrics_enabled: false,
            onboarding_done: false,
            fx_reverb: ReverbPreset::Off,
            fx_reverb_mix: DEFAULT_FX_MIX,
            fx_bass_db: 0,
            fx_linked: false,
            fx_eq: [0; EQ_BANDS],
            eq_presets: Vec::new(),
            fx_eq_mode: EqMode::Graphic,
            fx_peq_preamp_db: 0,
            fx_peq_bands: Vec::new(),
            peq_presets: Vec::new(),
            fx_drive: 0,
            fx_level: false,
            fx_fade: 0,
            fx_rg_mode: ReplayGainMode::Off,
            fx_rg_preamp_db: 0,
            watched_folders: Vec::new(),
            tag_editor_backup: yes(),
            scrobble_lb_enabled: false,
            scrobble_lb_url: default_lb_url(),
            scrobble_lastfm_enabled: false,
            scrobble_now_playing: false,
            scrobble_clean_titles: false,
            radio_enabled: false,
            radio_click_counting: false,
            podcasts_enabled: false,
            podcast_refresh_on_launch: false,
            podcast_delete_after_played: false,
            global_hotkeys_enabled: false,
            global_hotkeys: HashMap::new(),
            discord_enabled: false,
            discord_app_id: String::new(),
            provider_audius: false,
            provider_jamendo: false,
            jamendo_client_id: String::new(),
            provider_archive: false,
            archive_require_license: yes(),
            close_to_tray: false,
            user_css: String::new(),
            custom: Customization::default(),
            spotify_client_id: String::new(),
        }
    }
}

/// One user-visible change; apply with [`Settings::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsChange {
    Language(LanguagePref),
    Theme(ThemePref),
    Accent(String),
    LowPower(bool),
    AutoplaySimilar(bool),
    DoubleClick(DoubleClickAction),
    ResumeQueue(bool),
    PauseOnDeviceChange(bool),
    StopOnTaskRemoved(bool),
    OutputDevice(String),
    AudioQuality(AudioQuality),
    LyricsEnabled(bool),
    OnboardingDone(bool),
    FxReverb(ReverbPreset),
    FxReverbMix(u8),
    FxBassDb(u8),
    FxLinked(bool),
    FxEq([i8; EQ_BANDS]),
    EqPresets(Vec<EqPreset>),
    FxEqMode(EqMode),
    FxPeqPreampDb(i8),
    FxPeqBands(Vec<PeqBand>),
    PeqPresets(Vec<PeqPreset>),
    FxDrive(u8),
    FxLevel(bool),
    FxFade(u8),
    FxRgMode(ReplayGainMode),
    FxRgPreampDb(i8),
    WatchedFolders(Vec<String>),
    TagEditorBackup(bool),
    ScrobbleLbEnabled(bool),
    ScrobbleLbUrl(String),
    ScrobbleLastfmEnabled(bool),
    ScrobbleNowPlaying(bool),
    ScrobbleCleanTitles(bool),
    RadioEnabled(bool),
    RadioClickCounting(bool),
    PodcastsEnabled(bool),
    PodcastRefreshOnLaunch(bool),
    PodcastDeleteAfterPlayed(bool),
    GlobalHotkeysEnabled(bool),
    GlobalHotkeys(HashMap<GlobalHotkeyAction, String>),
    DiscordEnabled(bool),
    DiscordAppId(String),
    ProviderAudius(bool),
    ProviderJamendo(bool),
    JamendoClientId(String),
    ProviderArchive(bool),
    ArchiveRequireLicense(bool),
    CloseToTray(bool),
    UserCss(String),
    Custom(Customization),
    SpotifyClientId(String),
}

impl Settings {
    /// Returns a new value with `change` applied (and normalized).
    pub fn apply(&self, change: SettingsChange) -> Settings {
        let mut next = self.clone();
        match change {
            SettingsChange::Language(v) => next.language = v,
            SettingsChange::Theme(v) => next.theme = v,
            SettingsChange::Accent(v) => next.accent = v,
            SettingsChange::LowPower(v) => next.low_power = v,
            SettingsChange::AutoplaySimilar(v) => next.autoplay_similar = v,
            SettingsChange::DoubleClick(v) => next.double_click = v,
            SettingsChange::ResumeQueue(v) => next.resume_queue = v,
            SettingsChange::PauseOnDeviceChange(v) => next.pause_on_device_change = v,
            SettingsChange::StopOnTaskRemoved(v) => next.stop_on_task_removed = v,
            SettingsChange::OutputDevice(v) => {
                next.output_device = v.trim().chars().take(256).collect();
            }
            SettingsChange::AudioQuality(v) => next.audio_quality = v,
            SettingsChange::LyricsEnabled(v) => next.lyrics_enabled = v,
            SettingsChange::OnboardingDone(v) => next.onboarding_done = v,
            SettingsChange::FxReverb(v) => next.fx_reverb = v,
            SettingsChange::FxReverbMix(v) => next.fx_reverb_mix = v,
            SettingsChange::FxBassDb(v) => next.fx_bass_db = v,
            SettingsChange::FxLinked(v) => next.fx_linked = v,
            SettingsChange::FxEq(v) => next.fx_eq = v,
            SettingsChange::EqPresets(v) => next.eq_presets = v,
            SettingsChange::FxEqMode(v) => next.fx_eq_mode = v,
            SettingsChange::FxPeqPreampDb(v) => {
                next.fx_peq_preamp_db = v.clamp(-EQ_MAX_DB, EQ_MAX_DB);
            }
            SettingsChange::FxPeqBands(v) => next.fx_peq_bands = sanitize_peq_bands(v),
            SettingsChange::PeqPresets(v) => next.peq_presets = sanitize_peq_presets(v),
            SettingsChange::FxDrive(v) => next.fx_drive = v,
            SettingsChange::FxLevel(v) => next.fx_level = v,
            SettingsChange::FxFade(v) => next.fx_fade = v,
            SettingsChange::FxRgMode(v) => next.fx_rg_mode = v,
            SettingsChange::FxRgPreampDb(v) => {
                next.fx_rg_preamp_db = v.clamp(-EQ_MAX_DB, EQ_MAX_DB);
            }
            SettingsChange::WatchedFolders(v) => next.watched_folders = v,
            SettingsChange::TagEditorBackup(v) => next.tag_editor_backup = v,
            SettingsChange::ScrobbleLbEnabled(v) => next.scrobble_lb_enabled = v,
            SettingsChange::ScrobbleLbUrl(v) => {
                next.scrobble_lb_url = validate_lb_url(&v).unwrap_or_else(|_| default_lb_url());
            }
            SettingsChange::ScrobbleLastfmEnabled(v) => next.scrobble_lastfm_enabled = v,
            SettingsChange::ScrobbleNowPlaying(v) => next.scrobble_now_playing = v,
            SettingsChange::ScrobbleCleanTitles(v) => next.scrobble_clean_titles = v,
            SettingsChange::RadioEnabled(v) => next.radio_enabled = v,
            SettingsChange::RadioClickCounting(v) => next.radio_click_counting = v,
            SettingsChange::PodcastsEnabled(v) => next.podcasts_enabled = v,
            SettingsChange::PodcastRefreshOnLaunch(v) => next.podcast_refresh_on_launch = v,
            SettingsChange::PodcastDeleteAfterPlayed(v) => next.podcast_delete_after_played = v,
            SettingsChange::GlobalHotkeysEnabled(v) => next.global_hotkeys_enabled = v,
            SettingsChange::GlobalHotkeys(v) => next.global_hotkeys = v,
            SettingsChange::DiscordEnabled(v) => next.discord_enabled = v,
            SettingsChange::DiscordAppId(v) => {
                next.discord_app_id = v.trim().chars().take(64).collect();
            }
            SettingsChange::ProviderAudius(v) => next.provider_audius = v,
            SettingsChange::ProviderJamendo(v) => next.provider_jamendo = v,
            SettingsChange::JamendoClientId(v) => {
                next.jamendo_client_id = v.trim().chars().take(64).collect();
            }
            SettingsChange::ProviderArchive(v) => next.provider_archive = v,
            SettingsChange::ArchiveRequireLicense(v) => next.archive_require_license = v,
            SettingsChange::CloseToTray(v) => next.close_to_tray = v,
            SettingsChange::UserCss(v) => next.user_css = v,
            SettingsChange::Custom(v) => next.custom = v,
            SettingsChange::SpotifyClientId(v) => {
                next.spotify_client_id = v.trim().chars().take(64).collect();
            }
        }
        next.sanitize()
    }

    /// Language to display: the explicit choice, or the OS language.
    pub fn effective_language(&self) -> crate::i18n::Lang {
        self.language
            .lang()
            .unwrap_or_else(crate::i18n::detect_system_language)
    }

    pub fn quality(&self) -> crate::backend::api::Quality {
        match self.audio_quality {
            AudioQuality::Economy => crate::backend::api::Quality::Economy,
            AudioQuality::High => crate::backend::api::Quality::High,
        }
    }
}

pub fn clamp_eq(bands: [i8; EQ_BANDS]) -> [i8; EQ_BANDS] {
    bands.map(|b| b.clamp(-EQ_MAX_DB, EQ_MAX_DB))
}

/// Trimmed, non-empty, unique names (the last one saved wins), at most [`EQ_PRESETS_MAX`].
fn sanitize_presets(presets: Vec<EqPreset>) -> Vec<EqPreset> {
    let mut out: Vec<EqPreset> = Vec::new();
    for p in presets.into_iter().rev() {
        let name: String = p.name.trim().chars().take(EQ_NAME_MAX).collect();
        if name.is_empty() || out.iter().any(|q| q.name == name) {
            continue;
        }
        out.push(EqPreset {
            name,
            bands: clamp_eq(p.bands),
        });
    }
    out.reverse();
    let extra = out.len().saturating_sub(EQ_PRESETS_MAX);
    out.split_off(extra)
}

pub fn sanitize_peq_bands(bands: Vec<PeqBand>) -> Vec<PeqBand> {
    bands
        .into_iter()
        .take(PEQ_BANDS_MAX)
        .map(PeqBand::sanitize)
        .collect()
}

fn sanitize_peq_presets(presets: Vec<PeqPreset>) -> Vec<PeqPreset> {
    let mut out: Vec<PeqPreset> = Vec::new();
    for p in presets.into_iter().rev() {
        let name: String = p.name.trim().chars().take(EQ_NAME_MAX).collect();
        if name.is_empty() || out.iter().any(|q| q.name == name) {
            continue;
        }
        out.push(PeqPreset {
            name,
            preamp_db: p.preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB),
            bands: sanitize_peq_bands(p.bands),
        });
    }
    out.reverse();
    let extra = out.len().saturating_sub(EQ_PRESETS_MAX);
    out.split_off(extra)
}

impl Versioned for Settings {
    const FILE: &'static str = "settings.json";
    const VERSION: u32 = 13;

    /// v0 files used `lang` (a code), `dark` (bool) and `cache_mb`.
    /// v1 files predate `provider_audius`; v2 files predate `provider_jamendo`;
    /// v3 files predate `provider_archive`; v4 files predate `output_device`;
    /// v5 files predate parametric EQ fields; v6 files predate ReplayGain fields.
    fn migrate(mut doc: Value, from: u32) -> Value {
        let Some(o) = doc.as_object_mut() else {
            return doc;
        };
        if from == 0 {
            if let Some(lang) = o.remove("lang") {
                o.entry("language").or_insert(lang);
            }
            if let Some(dark) = o.remove("dark").and_then(|v| v.as_bool()) {
                o.entry("theme")
                    .or_insert(if dark { "dark" } else { "light" }.into());
            }
            if let Some(mb) = o.remove("cache_mb") {
                o.entry("cache_limit_mb").or_insert(mb);
            }
        }
        if from <= 1 {
            o.entry("provider_audius").or_insert(Value::Bool(false));
        }
        if from <= 2 {
            o.entry("provider_jamendo").or_insert(Value::Bool(false));
            o.entry("jamendo_client_id")
                .or_insert(Value::String(String::new()));
        }
        if from <= 3 {
            o.entry("provider_archive").or_insert(Value::Bool(false));
            o.entry("archive_require_license")
                .or_insert(Value::Bool(true));
        }
        if from <= 4 {
            o.entry("output_device")
                .or_insert(Value::String(String::new()));
        }
        if from <= 5 {
            o.entry("fx_eq_mode")
                .or_insert(Value::String("graphic".into()));
            o.entry("fx_peq_preamp_db").or_insert(Value::from(0));
            o.entry("fx_peq_bands").or_insert(Value::Array(Vec::new()));
            o.entry("peq_presets").or_insert(Value::Array(Vec::new()));
        }
        if from <= 6 {
            o.entry("fx_rg_mode").or_insert(Value::String("off".into()));
            o.entry("fx_rg_preamp_db").or_insert(Value::from(0));
        }
        if from <= 7 {
            o.entry("watched_folders")
                .or_insert(Value::Array(Vec::new()));
        }
        if from <= 8 {
            o.entry("tag_editor_backup").or_insert(Value::Bool(true));
        }
        if from <= 9 {
            o.entry("scrobble_lb_enabled").or_insert(Value::Bool(false));
            o.entry("scrobble_lb_url")
                .or_insert(Value::String(default_lb_url()));
            o.entry("scrobble_lastfm_enabled")
                .or_insert(Value::Bool(false));
            o.entry("scrobble_now_playing")
                .or_insert(Value::Bool(false));
            o.entry("scrobble_clean_titles")
                .or_insert(Value::Bool(false));
        }
        if from <= 10 {
            o.entry("radio_enabled").or_insert(Value::Bool(false));
            o.entry("radio_click_counting")
                .or_insert(Value::Bool(false));
        }
        if from <= 11 {
            o.entry("podcasts_enabled").or_insert(Value::Bool(false));
            o.entry("podcast_refresh_on_launch")
                .or_insert(Value::Bool(false));
            o.entry("podcast_delete_after_played")
                .or_insert(Value::Bool(false));
        }
        if from <= 12 {
            o.entry("global_hotkeys_enabled")
                .or_insert(Value::Bool(false));
            o.entry("global_hotkeys")
                .or_insert(Value::Object(serde_json::Map::new()));
        }
        doc
    }

    fn sanitize(mut self) -> Self {
        // The shared CSS/UI calls this preset Rose; persisted settings use Pink.
        if self.accent == "rose" {
            self.accent = "pink".into();
        }
        if !ACCENT_IDS.contains(&self.accent.as_str()) {
            self.accent = default_accent();
        }
        let (lo, hi) = CACHE_LIMIT_RANGE_MB;
        self.cache_limit_mb = self.cache_limit_mb.clamp(lo, hi);
        self.fx_reverb_mix = self.fx_reverb_mix.min(FX_MIX_MAX);
        self.fx_bass_db = self.fx_bass_db.min(FX_BASS_MAX_DB);
        self.fx_eq = clamp_eq(self.fx_eq);
        self.eq_presets = sanitize_presets(self.eq_presets);
        self.fx_peq_preamp_db = self.fx_peq_preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB);
        self.fx_peq_bands = sanitize_peq_bands(self.fx_peq_bands);
        self.peq_presets = sanitize_peq_presets(self.peq_presets);
        self.fx_drive = self.fx_drive.min(FX_DRIVE_MAX);
        self.fx_fade = self.fx_fade.min(FX_FADE_MAX);
        self.fx_rg_preamp_db = self.fx_rg_preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB);
        if self.user_css.len() > USER_CSS_MAX {
            let mut end = USER_CSS_MAX;
            while !self.user_css.is_char_boundary(end) {
                end -= 1;
            }
            self.user_css.truncate(end);
        }
        self.custom = self.custom.sanitize();
        if validate_lb_url(&self.scrobble_lb_url).is_err() {
            self.scrobble_lb_url = default_lb_url();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::versioned::Store;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ow-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults_match_the_spec() {
        let s = Settings::default();
        assert_eq!(
            (s.language, s.theme),
            (LanguagePref::System, ThemePref::Dark)
        );
        assert!(
            s.autoplay_similar
                && s.resume_queue
                && s.pause_on_device_change
                && s.stop_on_task_removed
        );
        assert!(!s.lyrics_enabled, "lyrics are opt-in");
        assert!(!s.onboarding_done && !s.low_power);
        assert!(!s.discord_enabled && s.discord_app_id.is_empty());
        assert_eq!(s.cache_limit_mb, 512);
        let serialized = serde_json::to_string(&s).unwrap();
        assert!(!serialized.contains("auto_update"));
    }

    #[test]
    fn older_settings_without_discord_app_id_load_cleanly() {
        let s: Settings = serde_json::from_str(r#"{"version":1,"discord_enabled":true}"#).unwrap();
        assert!(s.discord_enabled);
        assert!(s.discord_app_id.is_empty());
        assert!(!s.provider_audius);
    }

    #[test]
    fn v1_settings_migrates_to_v2_with_providers_disabled() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":1,"theme":"light","accent":"violet"}"#,
        )
        .unwrap();
        let store = Store::<Settings>::open(&d);
        let s = store.get();
        assert_eq!(s.theme, ThemePref::Light);
        assert_eq!(s.accent, "violet");
        assert!(!s.provider_audius);
        assert!(!s.provider_jamendo && s.jamendo_client_id.is_empty());
        assert_eq!(store.report().migrated_from, Some(1));
    }

    #[test]
    fn v2_settings_migrates_to_v3_with_jamendo_disabled() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":2,"provider_audius":true}"#,
        )
        .unwrap();
        let store = Store::<Settings>::open(&d);
        let s = store.get();
        assert!(s.provider_audius);
        assert!(!s.provider_jamendo);
        assert!(s.jamendo_client_id.is_empty());
        assert!(!s.provider_archive && s.archive_require_license);
        assert_eq!(store.report().migrated_from, Some(2));
    }

    #[test]
    fn v3_settings_migrates_to_v4_with_archive_disabled_and_license_required() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":3,"provider_jamendo":true}"#,
        )
        .unwrap();
        let store = Store::<Settings>::open(&d);
        let s = store.get();
        assert!(s.provider_jamendo);
        assert!(!s.provider_archive);
        assert!(s.archive_require_license);
        assert_eq!(store.report().migrated_from, Some(3));
    }

    #[test]
    fn stored_theme_choice_survives_the_new_dark_default() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":1,"theme":"system"}"#,
        )
        .unwrap();
        assert_eq!(Store::<Settings>::open(&d).get().theme, ThemePref::System);
        let d = dir();
        std::fs::write(d.join("settings.json"), br#"{"version":1,"theme":"light"}"#).unwrap();
        assert_eq!(Store::<Settings>::open(&d).get().theme, ThemePref::Light);
        let d = dir();
        assert_eq!(
            Store::<Settings>::open(&d).get().theme,
            ThemePref::Dark,
            "fresh install"
        );
    }

    #[test]
    fn apply_returns_a_new_value_and_leaves_the_old_one_alone() {
        let a = Settings::default();
        let b = a
            .apply(SettingsChange::Theme(ThemePref::Dark))
            .apply(SettingsChange::LyricsEnabled(true));
        assert_eq!(a.theme, ThemePref::Dark);
        let c = a.apply(SettingsChange::Theme(ThemePref::Light));
        assert_eq!((c.theme, b.lyrics_enabled), (ThemePref::Light, true));
    }

    #[test]
    fn apply_normalizes_accent() {
        let s = Settings::default().apply(SettingsChange::Accent("hotpink".into()));
        assert_eq!(s.accent.as_str(), "indigo");
        assert_eq!(
            s.apply(SettingsChange::Accent("rose".into())).accent,
            "pink"
        );
        assert_eq!(
            s.apply(SettingsChange::Accent("violet".into())).accent,
            "violet"
        );
    }

    #[test]
    fn v0_file_with_old_names_and_unknown_fields_migrates() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"lang":"en","dark":true,"cache_mb":1024,"legacy_flag":{"a":1},"low_power":true}"#,
        )
        .unwrap();
        let store = Store::<Settings>::open(&d);
        let s = store.get();
        assert_eq!((s.language, s.theme), (LanguagePref::En, ThemePref::Dark));
        assert_eq!((s.cache_limit_mb, s.low_power), (1024, true));
        assert!(s.autoplay_similar, "missing fields take defaults");
        store
            .update(|s| s.apply(SettingsChange::OnboardingDone(true)))
            .unwrap();
        store.flush().unwrap();
        let raw = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(
            raw.contains(&format!("\"version\":{}", Settings::VERSION))
                && !raw.contains("\"lang\"")
                && !raw.contains("legacy_flag")
        );
    }

    #[test]
    fn bad_values_fall_back_per_field_without_losing_the_rest() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":1,"theme":"neon","language":42,"autoplay_similar":"maybe","cache_limit_mb":-5,"accent":7,"low_power":true}"#,
        )
        .unwrap();
        let store = Store::<Settings>::open(&d);
        let s = store.get();
        assert_eq!(
            s.theme,
            ThemePref::Dark,
            "a bad value falls back to the default look"
        );
        assert_eq!(s.language, LanguagePref::System);
        assert!(s.autoplay_similar);
        assert_eq!(s.cache_limit_mb, 512);
        assert_eq!(s.accent, "indigo");
        assert!(s.low_power, "valid fields survive");
        assert!(store.report().recovered_from.is_none());
    }

    #[test]
    fn unknown_future_enum_values_do_not_crash() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":1,"audio_quality":"lossless","double_click":"explode"}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(
            (s.audio_quality, s.double_click),
            (AudioQuality::High, DoubleClickAction::PlayNow)
        );
    }

    #[test]
    fn corrupt_settings_start_clean_and_keep_a_backup() {
        let d = dir();
        std::fs::write(d.join("settings.json"), b"{\"theme\": \"dark\"").unwrap();
        let store = Store::<Settings>::open(&d);
        assert_eq!(*store.get(), Settings::default());
        assert!(store
            .report()
            .recovered_from
            .as_ref()
            .is_some_and(|p| p.is_file()));
    }

    #[test]
    fn explicit_language_wins_over_system() {
        assert_eq!(
            Settings::default()
                .apply(SettingsChange::Language(LanguagePref::Tr))
                .effective_language(),
            crate::i18n::Lang::Tr
        );
        assert_eq!(
            Settings::default()
                .apply(SettingsChange::Language(LanguagePref::En))
                .effective_language(),
            crate::i18n::Lang::En
        );
    }

    #[test]
    fn effect_fields_default_off_and_old_files_still_load() {
        let s = Settings::default();
        assert_eq!(
            (s.fx_reverb, s.fx_reverb_mix, s.fx_bass_db, s.fx_linked),
            (ReverbPreset::Off, 30, 0, false)
        );
        // A settings.json written before the effects existed has none of the fields.
        let d = dir();
        std::fs::write(d.join("settings.json"), br#"{"version":1,"theme":"dark"}"#).unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(s.theme, ThemePref::Dark);
        assert_eq!((s.fx_reverb, s.fx_reverb_mix), (ReverbPreset::Off, 30));
    }

    #[test]
    fn effect_fields_survive_bad_and_out_of_range_values() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":1,"fx_reverb":"swamp","fx_reverb_mix":999,"fx_bass_db":-4,"fx_linked":"yes","low_power":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(s.fx_reverb, ReverbPreset::Off);
        assert_eq!(
            s.fx_reverb_mix, 30,
            "unreadable (> u8) falls back to the default"
        );
        assert_eq!(s.fx_bass_db, 0);
        assert!(!s.fx_linked && s.low_power);
        let s = Settings::default()
            .apply(SettingsChange::FxReverbMix(250))
            .apply(SettingsChange::FxBassDb(99))
            .apply(SettingsChange::FxReverb(ReverbPreset::Hall));
        assert_eq!((s.fx_reverb_mix, s.fx_bass_db), (100, 12));
        assert_eq!(s.fx_reverb.id(), "hall");
    }

    #[test]
    fn reverb_ids_round_trip() {
        for p in ReverbPreset::ALL {
            assert_eq!(ReverbPreset::from_id(p.id()), Some(p));
            assert_eq!(
                serde_json::to_value(p).unwrap(),
                serde_json::Value::String(p.id().into())
            );
        }
        assert_eq!(ReverbPreset::from_id("nope"), None);
    }

    #[test]
    fn discord_switch_and_customization_are_sanitized() {
        let s = Settings::default().apply(SettingsChange::DiscordEnabled(true));
        assert!(s.discord_enabled);
        // Files written while the id was a setting still load.
        let old: Settings =
            serde_json::from_str(r#"{"discord_enabled":true,"discord_app_id":"123"}"#).unwrap();
        assert!(old.discord_enabled);
        let custom = Customization {
            radius: 200,
            ..Customization::default()
        };
        let c = Settings::default().apply(SettingsChange::Custom(custom));
        assert_eq!(c.custom.radius, crate::store::customize::RADIUS_MAX);
    }

    #[test]
    fn v4_settings_migrates_to_v5_with_default_output_device() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":4,"audio_quality":"high","pause_on_device_change":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(s.output_device, "");
        assert_eq!(s.audio_quality, AudioQuality::High);
        assert!(s.pause_on_device_change);
    }

    #[test]
    fn v5_settings_migrates_to_v6_with_graphic_eq_mode() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":5,"output_device":"","fx_eq":[3,0,0,0,0,0,0,0,0,0]}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(s.fx_eq_mode, EqMode::Graphic);
        assert_eq!(s.fx_peq_preamp_db, 0);
        assert!(s.fx_peq_bands.is_empty());
        assert_eq!(s.fx_eq[0], 3);
    }

    #[test]
    fn v6_settings_migrates_to_v7_with_replaygain_off() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":6,"fx_eq_mode":"parametric","fx_peq_preamp_db":2}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert_eq!(s.fx_rg_mode, ReplayGainMode::Off);
        assert_eq!(s.fx_rg_preamp_db, 0);
        assert_eq!(s.fx_eq_mode, EqMode::Parametric);
        assert_eq!(s.fx_peq_preamp_db, 2);
    }

    #[test]
    fn v7_settings_migrates_to_v8_with_empty_watched_folders() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":7,"fx_rg_mode":"track","fx_rg_preamp_db":3}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(s.watched_folders.is_empty());
        assert_eq!(s.fx_rg_mode, ReplayGainMode::Track);
    }

    #[test]
    fn v8_settings_migrates_to_v9_with_tag_editor_backup_on() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":8,"watched_folders":["C:\\Music"]}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(s.tag_editor_backup);
        assert_eq!(s.watched_folders, vec!["C:\\Music"]);
    }

    #[test]
    fn v9_settings_migrates_to_v10_with_scrobbling_off() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":9,"tag_editor_backup":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(!s.scrobble_lb_enabled);
        assert!(!s.scrobble_lastfm_enabled);
        assert!(!s.scrobble_now_playing);
        assert!(!s.scrobble_clean_titles);
        assert_eq!(s.scrobble_lb_url, "https://api.listenbrainz.org");
        assert!(validate_lb_url("http://api.listenbrainz.org").is_err());
        assert!(validate_lb_url("https://user:pass@api.listenbrainz.org").is_err());
        assert!(validate_lb_url("https://api.listenbrainz.org/#frag").is_err());
        assert_eq!(
            validate_lb_url("https://custom.lb.example/").unwrap(),
            "https://custom.lb.example"
        );
    }

    #[test]
    fn v10_settings_migrates_to_v11_with_radio_off() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":10,"scrobble_lb_enabled":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(!s.radio_enabled);
        assert!(!s.radio_click_counting);
        assert!(s.scrobble_lb_enabled);
    }

    #[test]
    fn v11_settings_migrates_to_v12_with_podcasts_off() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":11,"radio_enabled":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(!s.podcasts_enabled);
        assert!(!s.podcast_refresh_on_launch);
        assert!(!s.podcast_delete_after_played);
        assert!(s.radio_enabled);
    }

    #[test]
    fn v12_settings_migrates_to_v13_with_global_hotkeys_off() {
        let d = dir();
        std::fs::write(
            d.join("settings.json"),
            br#"{"version":12,"podcasts_enabled":true}"#,
        )
        .unwrap();
        let s = Store::<Settings>::open(&d).get();
        assert!(!s.global_hotkeys_enabled);
        assert!(s.global_hotkeys.is_empty());
        assert!(s.podcasts_enabled);
    }
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod fx_tests {
    include!("settings_fx_tests.rs");
}
