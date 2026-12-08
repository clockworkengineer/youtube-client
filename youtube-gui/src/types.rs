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
    History,
    Settings,
    About,
}

#[derive(Clone, Debug)]
pub struct PlayerState {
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
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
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
        }
    }
}

#[allow(dead_code)]
pub enum PlayerCommand {
    Play {
        path: PathBuf,
        title: String,
        video_id: Option<String>,
        start_secs: Option<f32>,
    },
    PlayBytes {
        data: Vec<u8>,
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
    Skip(i32),
}

pub struct AppState {
    pub subscriptions: Option<Result<Arc<Vec<Subscription>>, String>>,
    pub new_videos: Option<Result<Arc<Vec<Video>>, String>>,
    pub cleared_video_ids: HashSet<String>,
    pub thumbnails: HashMap<String, Thumbnail>,
    pub thumbnail_lru: VecDeque<String>,
    pub current_view: View,
    pub view_history: Vec<View>,
    pub logging_in: bool,
    pub login_error: Option<String>,
    pub downloads: HashMap<String, DownloadStatus>,
    pub download_cancel_tokens: HashMap<String, tokio_util::sync::CancellationToken>,
    pub download_semaphore: Arc<tokio::sync::Semaphore>,
    pub library_items: Vec<youtube_client_lib::utils::DownloadedItem>,
    pub player_state: PlayerState,
    pub playlists: Option<Result<Arc<Vec<Playlist>>, String>>,
    pub playlist_action_status: Option<Result<String, String>>,
    pub downloads_dir: PathBuf,
    pub log_file: PathBuf,
    pub cleared_videos_path: PathBuf,
    pub playback_positions_path: PathBuf,
    pub playback_positions: HashMap<String, youtube_client_lib::utils::PlaybackProgress>,
    pub quota_tracker: Arc<youtube_client_lib::QuotaTracker>,
    pub quota_path: PathBuf,
    pub mock_backend: Option<youtube_client_lib::MockYoutubeClient>,
    pub cached_backend: Option<youtube_client_lib::YoutubeBackend>,
    pub toast: Option<(String, std::time::Instant, bool)>,
    pub sponsor_segments: HashMap<String, Vec<SkipSegment>>,
    pub dearrow_titles: HashMap<String, String>,
    pub recent_searches: VecDeque<String>,
    pub last_dismissed_video: Option<String>,
    pub audio_cancel_token: Option<tokio_util::sync::CancellationToken>,
    pub queue: youtube_client_lib::PlaybackQueue,
    pub show_queue_drawer: bool,
    pub pending_auto_action: Option<PendingAction>,
    pub active_theme: String,
    pub dep_health: youtube_client_lib::utils::DependencyHealth,
}

/// Helper function to safely lock AppState with poison recovery.
pub fn lock_state(state: &Arc<Mutex<AppState>>) -> MutexGuard<'_, AppState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub const MAX_THUMBNAILS: usize = 150;

    pub fn save_playback_positions(&self) {
        let path = self.playback_positions_path.clone();
        let positions = self.playback_positions.clone();
        std::thread::spawn(move || {
            let _ = youtube_client_lib::utils::save_playback_positions_to_file(&path, &positions);
        });
    }

    pub fn set_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some((message.into(), std::time::Instant::now(), is_error));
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
    SaveSettings {
        player_path: Option<String>,
        downloads_dir: Option<String>,
        cookies_from_browser: Option<String>,
        preferred_resolution: Option<String>,
        preferred_audio_bitrate: Option<String>,
        sponsorblock_enabled: bool,
        sponsorblock_categories: Vec<String>,
        local_mode: bool,
        invidious_instance: Option<String>,
        hide_shorts: bool,
        dearrow_enabled: bool,
        distraction_free_mode: bool,
        blocked_keywords: Vec<String>,
        embed_subtitles: bool,
        embed_metadata: bool,
        sponsorblock_remove_downloads: bool,
        proxy_url: Option<String>,
        theme: String,
    },
    SignOut,
    ExportSubscriptionsOpml,
    ImportSubscriptionsFile {
        path: PathBuf,
    },
    EnqueueVideo {
        item: youtube_client_lib::QueueItem,
        play_next: bool,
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
}
