use eframe::egui;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use youtube_client_lib::utils::DownloadStatus;
use youtube_client_lib::{
    ChannelDetails, Comment, Playlist, SearchFilter, SkipSegment, Subscription, Video, VideoDetails,
};

#[derive(Clone)]
pub struct Thumbnail {
    pub texture: Option<egui::TextureHandle>,
    pub loading: bool,
}

#[derive(Clone)]
pub enum View {
    Login,
    Subscriptions,
    NewVideos,
    ChannelVideos {
        channel_id: String,
        channel_title: String,
        channel_description: String,
        channel_details: Option<Result<Arc<ChannelDetails>, String>>,
        videos: Option<Result<Arc<Vec<Video>>, String>>,
    },
    SearchResults {
        query: String,
        videos: Option<Result<Arc<Vec<Video>>, String>>,
    },
    Playlists {
        playlists: Option<Result<Arc<Vec<Playlist>>, String>>,
    },
    PlaylistVideos {
        playlist_id: String,
        playlist_title: String,
        videos: Option<Result<Arc<Vec<Video>>, String>>,
    },
    VideoDetails {
        video: Video,
        details: Option<Result<Arc<VideoDetails>, String>>,
        comments: Option<Result<Arc<Vec<Comment>>, String>>,
        comments_next_page_token: Option<String>,
        loading_more_comments: bool,
    },
    Library,
    Downloads,
    History,
    Settings,
    About,
}

/// Identifies which media playback engine currently owns `PlayerState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActiveBackend {
    #[default]
    None,
    /// In-process Rodio audio engine (`🎧 Listen` or local audio files).
    InternalAudio,
    /// External MPV player controlled bidirectionally over IPC named pipe / socket.
    ExternalMpv,
    /// External media player without IPC (e.g. VLC, IINA, custom binary).
    ExternalPlayer,
}

#[derive(Clone, Debug)]
pub struct PlayerState {
    pub active_backend: ActiveBackend,
    pub current_title: String,
    pub current_video_id: Option<String>,
    pub playing: bool,
    pub buffering: bool,
    pub volume: f32,
    pub playback_speed: f32,
    pub position_secs: f32,
    pub duration_secs: f32,
    pub is_external_mpv: bool,
    pub mpv_pipe_path: Option<String>,
    pub external_child: Option<Arc<Mutex<std::process::Child>>>,
    pub terminating_child: Option<Arc<Mutex<std::process::Child>>>,
    pub playback_generation: u64,
    pub ab_loop: Option<(f32, f32)>,
    pub mpv_stream_failures: u32,
    pub pending_mpv_seek: Option<(String, f64)>,
    pub mpv_audio_only: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            active_backend: ActiveBackend::None,
            current_title: String::new(),
            current_video_id: None,
            playing: false,
            buffering: false,
            volume: 1.0,
            playback_speed: 1.0,
            position_secs: 0.0,
            duration_secs: 0.0,
            is_external_mpv: false,
            mpv_pipe_path: None,
            external_child: None,
            terminating_child: None,
            playback_generation: 0,
            ab_loop: None,
            mpv_stream_failures: 0,
            pending_mpv_seek: None,
            mpv_audio_only: false,
        }
    }
}

impl PlayerState {
    /// Returns `true` when an external video player (MPV or VLC/custom) is currently active.
    pub fn is_video_active(&self) -> bool {
        !self.mpv_audio_only
            && matches!(
                self.active_backend,
                ActiveBackend::ExternalMpv | ActiveBackend::ExternalPlayer
            )
            && !self.current_title.is_empty()
    }

    /// Returns `true` when in-app audio (Rodio or headless MPV `--no-video`) is loaded.
    pub fn is_audio_loaded(&self) -> bool {
        !self.current_title.is_empty()
            && (self.active_backend == ActiveBackend::InternalAudio
                || (self.active_backend == ActiveBackend::ExternalMpv && self.mpv_audio_only))
    }

    /// Returns `true` if `video_id` (or fallback `title` when no ID is tracked) is the currently loaded media.
    pub fn matches_video(&self, video_id: &str, title: &str) -> bool {
        if let Some(ref cur_id) = self.current_video_id {
            cur_id == video_id
        } else {
            !self.current_title.is_empty() && self.current_title == title
        }
    }
}

pub enum PlayerCommand {
    Play {
        path: PathBuf,
        title: String,
        video_id: Option<String>,
        start_secs: Option<f32>,
    },
    Pause,
    Resume,
    Stop,
    SetVolume(f32),
    SetSpeed(f32),
    Seek(std::time::Duration),
}

/// Destination field for an asynchronous native OS file/folder picker dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilePickerTarget {
    DownloadsDir,
    PlayerPath,
    CookiesFile,
    ImportSubscriptions,
    RestoreBackup,
}

/// Grouped state for extended browsing, pagination, DSP, and power-user features (SRP).
#[derive(Clone, Debug, Default)]
pub struct ProClientState {
    pub channel_videos_next_page: Option<String>,
    pub loading_more_channel_videos: bool,
    pub channel_playlists: Option<Result<Arc<Vec<Playlist>>, String>>,
    pub channel_playlists_for_id: Option<String>,
    pub search_entities: Vec<youtube_client_lib::SearchResultItem>,
    pub search_next_page: Option<String>,
    pub loading_more_search: bool,
    pub search_suggestions: Vec<String>,
    pub last_suggest_prefix: String,
    pub playlists_next_page: Option<String>,
    pub loading_more_playlists: bool,
    pub playlist_videos_next_page: Option<String>,
    pub loading_more_playlist_videos: bool,
    pub audio_loudnorm: bool,
    pub audio_silence_trim: bool,
    pub stream_max_height: Option<u32>,
    pub mpv_tracks: Vec<youtube_client_lib::MpvTrack>,
    pub docked_theater_mode: bool,
    pub mpv_is_docked: bool,
    pub stage_host: crate::embedded_mpv::EmbeddedStageHost,
    pub persistent_downloads: youtube_client_lib::PersistentDownloadQueue,
    pub persistent_downloads_path: PathBuf,
    pub auto_sync_store: youtube_client_lib::AutoSyncStore,
    pub auto_sync_path: PathBuf,
    pub inspected_formats: Option<Result<youtube_client_lib::MediaFormatMatrix, String>>,
    pub inspecting_formats_for: Option<String>,
    pub stream_auth_status: Option<Result<String, String>>,
    pub picked_paths: HashMap<FilePickerTarget, PathBuf>,
    pub mini_player_mode: bool,
    pub saved_normal_window_size: Option<[f32; 2]>,
    pub transcript_digests: HashMap<String, youtube_client_lib::TranscriptDigest>,
    pub show_sidebar: bool,
    pub toast_action: Option<(String, PendingAction)>,
    pub pending_confirm: Option<crate::ui::ConfirmModalRequest>,
    pub last_removed_history: Option<(String, youtube_client_lib::utils::PlaybackProgress)>,
    pub last_cleared_queue: Vec<youtube_client_lib::QueueItem>,
    pub settings_tab: usize,
    pub resolved_streams: HashMap<(String, u32), youtube_client_lib::player::ResolvedStreamUrls>,
    pub prefetching_streams: HashSet<(String, u32)>,
}

pub struct AppState {
    pub subscriptions: Option<Result<Arc<Vec<Subscription>>, String>>,
    pub new_videos: Option<Result<Arc<Vec<Video>>, String>>,
    pub cleared_video_ids: HashSet<String>,
    pub watched_video_ids: HashSet<String>,
    pub thumbnails: HashMap<String, Thumbnail>,
    pub thumbnail_lru: VecDeque<String>,
    pub current_view: View,
    pub view_history: Vec<View>,
    pub logging_in: bool,
    pub login_error: Option<String>,
    pub downloads: HashMap<String, DownloadStatus>,
    pub download_metadata: HashMap<String, (String, bool)>,
    pub download_cancel_tokens: HashMap<String, tokio_util::sync::CancellationToken>,
    pub download_semaphore: Arc<tokio::sync::Semaphore>,
    pub library_items: Vec<youtube_client_lib::utils::DownloadedItem>,
    pub player_state: PlayerState,
    pub playlists: Option<Result<Arc<Vec<Playlist>>, String>>,
    pub playlist_action_status: Option<Result<String, String>>,
    pub downloads_dir: PathBuf,
    pub log_file: PathBuf,
    pub cleared_videos_path: PathBuf,
    pub watched_videos_path: PathBuf,
    pub playback_positions_path: PathBuf,
    pub playback_positions: HashMap<String, youtube_client_lib::utils::PlaybackProgress>,
    pub quota_tracker: Arc<youtube_client_lib::QuotaTracker>,
    pub quota_path: PathBuf,
    pub mock_backend: Option<youtube_client_lib::MockYoutubeClient>,
    pub cached_backend: Option<youtube_client_lib::YoutubeBackend>,
    pub toast: Option<(String, std::time::Instant, bool)>,
    pub sponsor_segments: HashMap<String, Vec<SkipSegment>>,
    pub dearrow_titles: HashMap<String, String>,
    pub transcripts: HashMap<String, Result<Vec<youtube_client_lib::TranscriptCue>, String>>,
    pub related_videos: HashMap<String, Vec<Video>>,
    pub recent_searches: VecDeque<String>,
    pub last_dismissed_video: Option<String>,
    pub audio_cancel_token: Option<tokio_util::sync::CancellationToken>,
    pub queue: youtube_client_lib::PlaybackQueue,
    pub queue_path: PathBuf,
    pub bookmarks: youtube_client_lib::BookmarkStore,
    pub bookmarks_path: PathBuf,
    pub sleep_timer_deadline: Option<std::time::Instant>,
    pub show_queue_drawer: bool,
    pub pending_auto_action: Option<PendingAction>,
    pub active_theme: String,
    pub ui_complexity: youtube_client_lib::UiComplexity,
    pub active_profile: String,
    pub channel_speeds: HashMap<String, f32>,
    pub last_feed_refresh: Option<std::time::Instant>,
    pub distraction_free_mode: bool,
    pub dep_health: youtube_client_lib::utils::DependencyHealth,
    pub services: crate::services::GuiServices,
    pub pro: ProClientState,
}

/// Helper function to safely lock AppState with poison recovery.
pub fn lock_state(state: &Arc<Mutex<AppState>>) -> MutexGuard<'_, AppState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub const MAX_THUMBNAILS: usize = 150;

    /// Spawn a background thread to persist any `Serialize` value atomically as JSON (DRY).
    fn spawn_save_json<T: serde::Serialize + Send + 'static>(path: PathBuf, value: T) {
        std::thread::spawn(move || {
            let _ = youtube_client_lib::utils::write_json_atomic(&path, &value);
        });
    }

    /// Construct a fresh isolated `AppState` rooted at `tmp_dir` for unit tests (DRY).
    #[cfg(test)]
    pub fn new_test(tmp_dir: PathBuf) -> Arc<Mutex<Self>> {
        let _ = std::fs::create_dir_all(&tmp_dir);
        Arc::new(Mutex::new(Self {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids: HashSet::new(),
            watched_video_ids: HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_metadata: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: tmp_dir.clone(),
            log_file: tmp_dir.join("test.log"),
            cleared_videos_path: tmp_dir.join("cleared.json"),
            watched_videos_path: tmp_dir.join("watched.json"),
            playback_positions_path: tmp_dir.join("positions.json"),
            playback_positions: HashMap::new(),
            quota_tracker: Arc::new(youtube_client_lib::QuotaTracker::new()),
            quota_path: tmp_dir.join("quota.json"),
            mock_backend: None,
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::new(),
            dearrow_titles: HashMap::new(),
            transcripts: HashMap::new(),
            related_videos: HashMap::new(),
            recent_searches: VecDeque::new(),
            last_dismissed_video: None,
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            queue_path: tmp_dir.join("queue.json"),
            bookmarks: youtube_client_lib::BookmarkStore::default(),
            bookmarks_path: tmp_dir.join("bookmarks.json"),
            sleep_timer_deadline: None,
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".into(),
            ui_complexity: youtube_client_lib::UiComplexity::Moderate,
            active_profile: "default".into(),
            channel_speeds: HashMap::new(),
            last_feed_refresh: None,
            distraction_free_mode: false,
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
            services: crate::services::GuiServices::in_memory(),
            pro: ProClientState::default(),
        }))
    }

    pub fn save_playback_positions(&self) {
        Self::spawn_save_json(
            self.playback_positions_path.clone(),
            self.playback_positions.clone(),
        );
    }

    pub fn save_cleared_videos(&self) {
        Self::spawn_save_json(
            self.cleared_videos_path.clone(),
            self.cleared_video_ids.clone(),
        );
    }

    pub fn save_watched_videos(&self) {
        Self::spawn_save_json(
            self.watched_videos_path.clone(),
            self.watched_video_ids.clone(),
        );
    }

    pub fn save_queue(&self) {
        Self::spawn_save_json(self.queue_path.clone(), self.queue.clone());
    }

    pub fn save_bookmarks(&self) {
        Self::spawn_save_json(self.bookmarks_path.clone(), self.bookmarks.clone());
    }

    /// Record or clear playback progress for `video_id`, preserving any existing metadata fields.
    pub fn record_playback_progress(
        &mut self,
        video_id: String,
        pos: f32,
        dur: f32,
        title: Option<String>,
        channel_title: Option<String>,
        thumbnail_url: Option<String>,
    ) {
        if dur > 0.0 && pos >= dur - 5.0 {
            self.playback_positions.remove(&video_id);
            if self.watched_video_ids.insert(video_id) {
                self.save_watched_videos();
            }
        } else if pos > 5.0 {
            let existing = self.playback_positions.get(&video_id).cloned();
            let resolved_title = title
                .filter(|t| !t.trim().is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.title.clone()));
            let resolved_channel = channel_title
                .filter(|c| !c.trim().is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.channel_title.clone()));
            let resolved_thumb = thumbnail_url
                .filter(|t| !t.trim().is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.thumbnail_url.clone()));
            self.playback_positions.insert(
                video_id,
                youtube_client_lib::utils::PlaybackProgress {
                    position_secs: pos,
                    duration_secs: dur,
                    updated_at: youtube_client_lib::utils::now_unix_secs(),
                    title: resolved_title,
                    channel_title: resolved_channel,
                    channel_id: existing.as_ref().and_then(|e| e.channel_id.clone()),
                    thumbnail_url: resolved_thumb,
                },
            );
        }
    }

    pub fn set_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some((message.into(), std::time::Instant::now(), is_error));
        self.pro.toast_action = None;
    }

    /// Show a toast notification with an inline recovery or Undo action button (Heuristics 3 & 9).
    pub fn set_toast_with_action(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        action_label: impl Into<String>,
        action: PendingAction,
    ) {
        self.toast = Some((message.into(), std::time::Instant::now(), is_error));
        self.pro.toast_action = Some((action_label.into(), action));
    }

    pub fn record_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_searches
            .retain(|q| !q.eq_ignore_ascii_case(trimmed));
        self.recent_searches.push_front(trimmed.to_string());
        if self.recent_searches.len() > 8 {
            self.recent_searches.pop_back();
        }
    }

    pub fn insert_thumbnail(&mut self, key: String, thumbnail: Thumbnail) {
        if !self.thumbnails.contains_key(&key) {
            if self.thumbnails.len() >= Self::MAX_THUMBNAILS {
                if let Some(evict_key) = self.thumbnail_lru.pop_front() {
                    self.thumbnails.remove(&evict_key);
                }
            }
            self.thumbnail_lru.push_back(key.clone());
        }
        self.thumbnails.insert(key, thumbnail);
    }

    pub fn navigate_to(&mut self, new_view: View) {
        self.view_history.push(self.current_view.clone());
        self.current_view = new_view;
    }

    pub fn navigate_clear_history(&mut self, new_view: View) {
        self.view_history.clear();
        self.current_view = new_view;
    }

    pub fn go_back(&mut self) {
        if let Some(prev) = self.view_history.pop() {
            self.current_view = prev;
        } else {
            self.current_view = View::Subscriptions;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsUpdate {
    pub player_path: Option<String>,
    pub downloads_dir: Option<String>,
    pub cookies_file: Option<String>,
    pub cookies_from_browser: Option<String>,
    pub preferred_resolution: Option<String>,
    pub preferred_audio_bitrate: Option<String>,
    pub sponsorblock_enabled: bool,
    pub sponsorblock_categories: Vec<String>,
    pub local_mode: bool,
    pub invidious_instance: Option<String>,
    pub invidious_instances: Vec<String>,
    pub download_rate_limit: Option<String>,
    pub hide_shorts: bool,
    pub dearrow_enabled: bool,
    pub distraction_free_mode: bool,
    pub blocked_keywords: Vec<String>,
    pub embed_subtitles: bool,
    pub embed_metadata: bool,
    pub sponsorblock_remove_downloads: bool,
    pub proxy_url: Option<String>,
    pub theme: String,
    pub ui_complexity: youtube_client_lib::UiComplexity,
}

impl SettingsUpdate {
    /// Apply all updated fields onto `config`, returning `true` if backend mode or Invidious URL changed.
    pub fn apply_to_config(&self, config: &mut youtube_client_lib::Config) -> bool {
        let mode_changed = config.local_mode.unwrap_or(false) != self.local_mode
            || config.invidious_instance != self.invidious_instance
            || config.invidious_instances.as_deref().unwrap_or(&[])
                != self.invidious_instances.as_slice();
        config.player_path = self.player_path.clone();
        config.downloads_dir = self.downloads_dir.clone();
        config.cookies_file = self.cookies_file.clone();
        config.cookies_from_browser = self.cookies_from_browser.clone();
        config.preferred_resolution = self.preferred_resolution.clone();
        config.preferred_audio_bitrate = self.preferred_audio_bitrate.clone();
        config.sponsorblock_enabled = Some(self.sponsorblock_enabled);
        config.sponsorblock_categories = Some(self.sponsorblock_categories.clone());
        config.local_mode = Some(self.local_mode);
        config.invidious_instance = self.invidious_instance.clone();
        config.invidious_instances = if self.invidious_instances.is_empty() {
            None
        } else {
            Some(self.invidious_instances.clone())
        };
        config.download_rate_limit = self.download_rate_limit.clone();
        config.hide_shorts = Some(self.hide_shorts);
        config.dearrow_enabled = Some(self.dearrow_enabled);
        config.distraction_free_mode = Some(self.distraction_free_mode);
        config.blocked_keywords = if self.blocked_keywords.is_empty() {
            None
        } else {
            Some(self.blocked_keywords.clone())
        };
        config.embed_subtitles = Some(self.embed_subtitles);
        config.embed_metadata = Some(self.embed_metadata);
        config.sponsorblock_remove_downloads = Some(self.sponsorblock_remove_downloads);
        config.proxy_url = self.proxy_url.clone();
        config.theme = Some(self.theme.clone());
        config.ui_complexity = Some(self.ui_complexity.as_str().to_string());
        mode_changed
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum PendingAction {
    None,
    SpawnDefaultLogin,
    EnableLocalMode,
    SpawnLogin {
        id: String,
        secret: String,
    },
    CancelLogin,
    RetrySubscriptions,
    GoToSubscriptions,
    GoToNewVideos,
    LoadNewVideos,
    ClearAllNewVideos,
    DismissNewVideo {
        video_id: String,
    },
    UndoDismissVideo,
    ResetClearedVideos,
    LoadChannel {
        id: String,
        title: String,
        description: String,
    },
    GoBack,
    RetryVideos {
        id: String,
        title: String,
        description: String,
    },
    SpawnDownload {
        video: Video,
        is_audio: bool,
        resolution: Option<youtube_client_lib::download::VideoResolution>,
        audio_bitrate: Option<youtube_client_lib::download::AudioBitrate>,
    },
    CancelDownload {
        video_id: String,
    },
    BatchDownloadUrls {
        raw_input: String,
        is_audio: bool,
    },
    RetryFailedDownload {
        video_id: String,
    },
    RetryAllFailedDownloads,
    ClearCompletedDownloads,
    ClearFailedDownloads,
    SubscribeByUrl {
        input: String,
    },
    SyncChannel {
        channel_id: String,
        is_audio: bool,
        limit: usize,
    },
    SetChannelSpeed {
        channel_id: String,
        speed: Option<f32>,
    },
    PlayOfflineLibrary {
        items: Vec<youtube_client_lib::utils::DownloadedItem>,
        shuffle: bool,
    },
    UpdatePlaylist {
        playlist_id: String,
        title: String,
        description: Option<String>,
    },
    ExportPlaylistM3u8 {
        playlist_id: String,
        title: String,
    },
    ExportHistoryCsv,
    DownloadPlaylist {
        videos: Vec<Video>,
        is_audio: bool,
    },
    PlayLocal {
        path: PathBuf,
        title: String,
        video_id: Option<String>,
        start_secs: Option<f32>,
    },
    StreamVideo {
        video_id: String,
        start_secs: Option<f32>,
    },
    StreamVideoPip {
        video_id: String,
        start_secs: Option<f32>,
    },
    FetchTranscript {
        video_id: String,
        lang: String,
    },
    DownloadClip {
        video: Video,
        start: String,
        end: String,
        is_audio: bool,
    },
    SwitchProfile {
        name: String,
    },
    CreateProfile {
        name: String,
    },
    DeleteProfile {
        name: String,
    },
    ExportWorkspaceBackup {
        path: PathBuf,
    },
    RestoreWorkspaceBackup {
        path: PathBuf,
    },
    ToggleAbLoop,
    ClearAbLoop,
    StreamAudioDirect {
        video_id: String,
        title: String,
        start_secs: Option<f32>,
    },
    OpenInBrowser {
        url: String,
    },
    Search {
        query: String,
        filter: Option<SearchFilter>,
    },
    RetrySearch {
        query: String,
        filter: Option<SearchFilter>,
    },
    ClearRecentSearches,
    LoadPlaylists,
    LoadPlaylistVideos {
        id: String,
        title: String,
    },
    RetryPlaylists,
    RetryPlaylistVideos {
        id: String,
        title: String,
    },
    LoadVideoDetails {
        video: Video,
    },
    RetryVideoDetails {
        video: Video,
    },
    Subscribe {
        channel_id: String,
    },
    Unsubscribe {
        subscription_id: String,
    },
    RateVideo {
        video_id: String,
        rating: String,
    },
    AddToPlaylist {
        playlist_id: String,
        playlist_title: String,
        video_id: String,
    },
    RemoveFromPlaylist {
        playlist_id: String,
        playlist_title: String,
        playlist_item_id: String,
        video_id: String,
    },
    PostComment {
        video_id: String,
        text: String,
    },
    LoadMoreComments {
        video_id: String,
        page_token: String,
    },
    CreatePlaylist {
        title: String,
        description: Option<String>,
    },
    DeletePlaylist {
        playlist_id: String,
    },
    GoToAbout,
    GoToSettings,
    GoToLibrary,
    GoToDownloads,
    RefreshLibrary,
    GoToHistory,
    DeleteDownloadedFile {
        path: PathBuf,
        video_id: Option<String>,
    },
    ClearHistory,
    RemoveHistoryItem {
        video_id: String,
    },
    OpenFolder {
        path: PathBuf,
    },
    OpenFile {
        path: PathBuf,
    },
    ToggleWatched {
        video_id: String,
    },
    ToggleWatchLater {
        video: Video,
    },
    BlockChannel {
        channel_title: String,
    },
    CreateChannelGroup {
        name: String,
    },
    AssignChannelGroup {
        channel_id: String,
        group: String,
    },
    SaveSettings(Box<SettingsUpdate>),
    SetUiComplexity(youtube_client_lib::UiComplexity),
    UpdateYtDlp,
    SignOut,
    ExportSubscriptionsOpml,
    ImportSubscriptionsFile {
        path: PathBuf,
    },
    EnqueueVideo {
        item: youtube_client_lib::QueueItem,
        play_next: bool,
    },
    PlayPlaylist {
        videos: Vec<Video>,
        is_audio: bool,
        replace_queue: bool,
    },
    PlayNextInQueue,
    PlayPrevInQueue,
    RemoveFromQueue {
        index: usize,
    },
    MoveQueueItem {
        index: usize,
        up: bool,
    },
    ClearQueue,
    ShuffleQueue,
    SaveQueueAsPlaylist {
        title: String,
    },
    SetSleepTimer {
        minutes: Option<u64>,
    },
    AddBookmark {
        video_id: String,
        position_secs: f32,
        label: String,
    },
    RemoveBookmark {
        video_id: String,
        index: usize,
    },
    ToggleQueueDrawer,
    SetPlaybackSpeed {
        speed: f32,
    },
    CycleRepeatMode,
    MpvTogglePause,
    MpvSeekRelative {
        secs: f64,
    },
    MpvSeekAbsolute {
        secs: f64,
    },
    MpvSetVolume {
        volume: f32,
    },
    MpvQuit,
    LoadMoreChannelVideos {
        channel_id: String,
        page_token: String,
    },
    FetchChannelPlaylists {
        channel_id: String,
    },
    LoadMoreSearchResults {
        query: String,
        filter: Option<SearchFilter>,
        page_token: String,
    },
    RequestSearchSuggestions {
        prefix: String,
    },
    LoadMorePlaylists {
        page_token: String,
    },
    LoadMorePlaylistVideos {
        playlist_id: String,
        page_token: String,
    },
    LoadAllPlaylistVideos {
        playlist_id: String,
    },
    StreamVideoDocked {
        video_id: String,
        start_secs: Option<f32>,
        embed_wid: Option<i64>,
        geometry: Option<String>,
    },
    ToggleDockedTheater,
    UndockMpvToWindow {
        video_id: String,
        start_secs: Option<f32>,
    },
    ToggleAudioLoudnorm,
    ToggleAudioSilenceTrim,
    RefreshMpvTracks,
    SelectMpvAudioTrack {
        track_id: i64,
    },
    SelectMpvSubtitleTrack {
        track_id: Option<i64>,
    },
    SetStreamMaxHeight {
        max_height: Option<u32>,
    },
    InstallPortableYtDlp,
    TestStreamAuth,
    InspectVideoFormats {
        video_id: String,
    },
    SpawnCustomFormatDownload {
        video: Video,
        format_selector: String,
        is_audio: bool,
    },
    ResumePausedDownload {
        video_id: String,
    },
    ResumeAllPausedDownloads,
    AddAutoSyncRule {
        channel_id: String,
        channel_title: String,
        is_audio: bool,
    },
    RemoveAutoSyncRule {
        rule_id: String,
    },
    ToggleAutoSyncRule {
        rule_id: String,
    },
    RunDueAutoSyncRules,
    PickNativePath {
        target: FilePickerTarget,
    },
    ClonePlaylistToLocal {
        playlist_id: String,
        title: String,
    },
    OpenLocalOrSmartPlaylist {
        id: String,
        title: String,
        is_smart: bool,
    },
    DeduplicatePlaylist {
        playlist_id: String,
    },
    ToggleMiniPlayerMode,
    GenerateTranscriptDigest {
        video_id: String,
        video_title: String,
        question: Option<String>,
    },
    LoadCommentReplies {
        video_id: String,
        parent_id: String,
    },
    ToggleSidebar,
    MergeWorkspaceSyncFile {
        path: PathBuf,
        passphrase: Option<String>,
    },
    ExportEncryptedWorkspaceBackup {
        path: PathBuf,
        passphrase: String,
    },
    RequestConfirm(Box<crate::ui::ConfirmModalRequest>),
    UndoRemoveHistory,
    UndoClearQueue,
    RemoveRecentSearch {
        query: String,
    },
    OpenLogFile,
    GoToSettingsTab {
        tab: usize,
    },
}
