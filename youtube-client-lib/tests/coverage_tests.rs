//! Comprehensive unit & integration test suite exercising all testable modules
//! of `youtube-client-lib` offline.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;
use youtube_client_lib::*;

#[test]
fn test_search_filter_enums_full_coverage() {
    let orders = [
        (
            SearchOrder::Relevance,
            "relevance",
            "Relevance",
            "relevance",
        ),
        (SearchOrder::Date, "date", "Upload Date", "upload-date"),
        (SearchOrder::ViewCount, "viewCount", "View Count", "views"),
        (SearchOrder::Rating, "rating", "Rating", "rating"),
        (SearchOrder::Title, "title", "Title", "title"),
    ];
    for (variant, api, lbl, input) in orders {
        assert_eq!(variant.as_api_str(), api);
        assert_eq!(variant.label(), lbl);
        assert_eq!(SearchOrder::from_str_loose(input), variant);
    }
    assert_eq!(
        SearchOrder::from_str_loose("unknown"),
        SearchOrder::Relevance
    );

    let durations = [
        (DurationFilter::Any, "any", "Any Duration", "any"),
        (DurationFilter::Short, "short", "Short (< 4 min)", "short"),
        (
            DurationFilter::Medium,
            "medium",
            "Medium (4–20 min)",
            "medium",
        ),
        (DurationFilter::Long, "long", "Long (> 20 min)", "long"),
    ];
    for (variant, api, lbl, input) in durations {
        assert_eq!(variant.as_api_str(), api);
        assert_eq!(variant.label(), lbl);
        assert_eq!(DurationFilter::from_str_loose(input), variant);
    }

    let types = [
        (SearchType::Video, "video", "Videos", "video"),
        (SearchType::Channel, "channel", "Channels", "channels"),
        (SearchType::Playlist, "playlist", "Playlists", "playlists"),
        (SearchType::All, "video,channel,playlist", "All", "all"),
    ];
    for (variant, api, lbl, input) in types {
        assert_eq!(variant.as_api_str(), api);
        assert_eq!(variant.label(), lbl);
        assert_eq!(SearchType::from_str_loose(input), variant);
    }
}

#[test]
fn test_rating_display_and_as_str() {
    assert_eq!(Rating::Like.as_api_str(), "like");
    assert_eq!(Rating::Dislike.as_api_str(), "dislike");
    assert_eq!(Rating::None.as_api_str(), "none");
    assert_eq!(Rating::Like.to_string(), "like");
    assert_eq!(Rating::Dislike.to_string(), "dislike");
    assert_eq!(Rating::None.to_string(), "none");
}

#[test]
fn test_error_from_and_display() {
    let e: YoutubeError = google_youtube3::Error::MissingAPIKey.into();
    assert!(e.to_string().contains("API request failed"));
    assert!(YoutubeError::Cancelled.to_string().contains("cancelled"));
    assert!(
        YoutubeError::InvalidInput("bad".into())
            .to_string()
            .contains("bad")
    );
    assert!(
        YoutubeError::QuotaExceeded("100%".into())
            .to_string()
            .contains("100%")
    );
    assert!(
        YoutubeError::Media("err".into())
            .to_string()
            .contains("err")
    );
    assert!(
        YoutubeError::Download("dl".into())
            .to_string()
            .contains("dl")
    );
    assert!(
        YoutubeError::YtDlpMissing("missing".into())
            .to_string()
            .contains("yt-dlp")
    );
}

#[test]
fn test_download_enums_progress_and_options_full() {
    assert_eq!(DownloadStage::Starting.to_string(), "Starting");
    assert_eq!(DownloadStage::Downloading.to_string(), "Downloading");
    assert_eq!(
        DownloadStage::ExtractingAudio.to_string(),
        "Extracting audio"
    );
    assert_eq!(DownloadStage::Finished.to_string(), "Finished");

    let start = DownloadProgress::starting("init");
    assert_eq!(&*start, "init");
    assert_eq!(start.to_string(), "init");
    assert_eq!(start.format_rich_status(), "init");

    let ext = DownloadProgress::extracting("ffmpeg");
    assert_eq!(ext.stage, DownloadStage::ExtractingAudio);

    let fin = DownloadProgress::finished("done");
    assert_eq!(fin.percent, Some(100.0));
    assert!(fin.format_rich_status().contains("100.0%"));

    // KB/s speed formatting
    let kb_prog = DownloadProgress {
        stage: DownloadStage::Downloading,
        percent: Some(50.0),
        downloaded_bytes: Some(500),
        total_bytes: Some(1000),
        speed_bytes_per_sec: Some(512 * 1024),
        eta_seconds: Some(12),
        raw_message: "50%".to_string(),
    };
    let rich_kb = kb_prog.format_rich_status();
    assert!(rich_kb.contains("KB/s"));
    assert!(rich_kb.contains("00:12"));

    // Parse empty / non-download lines
    assert!(DownloadProgress::parse_line("").is_none());
    assert!(DownloadProgress::parse_line("[info] something").is_none());

    // Resolutions
    for (res, h, loose) in [
        (VideoResolution::Best, None, "best"),
        (VideoResolution::Res2160p, Some(2160), "4k"),
        (VideoResolution::Res1440p, Some(1440), "2k"),
        (VideoResolution::Res1080p, Some(1080), "fhd"),
        (VideoResolution::Res720p, Some(720), "hd"),
        (VideoResolution::Res480p, Some(480), "480p"),
        (VideoResolution::Res360p, Some(360), "360p"),
    ] {
        assert_eq!(res.as_height(), h);
        assert!(!res.as_str().is_empty());
        assert_eq!(VideoResolution::from_str_loose(loose), res);
    }

    // Audio bitrates
    for (br, kbps, loose) in [
        (AudioBitrate::Best, None, "best"),
        (AudioBitrate::Kbps320, Some(320), "320kbps"),
        (AudioBitrate::Kbps256, Some(256), "256k"),
        (AudioBitrate::Kbps192, Some(192), "192"),
        (AudioBitrate::Kbps128, Some(128), "128k"),
    ] {
        assert_eq!(br.as_kbps(), kbps);
        assert!(!br.as_str().is_empty());
        assert_eq!(AudioBitrate::from_str_loose(loose), br);
    }

    let opts = DownloadOptions::new(DownloadFormat::Mp4)
        .with_quality("1080p")
        .with_resolution(VideoResolution::Res1080p)
        .with_audio_bitrate(AudioBitrate::Kbps320)
        .with_arg("--no-mtime")
        .with_log_file("test.log")
        .with_cookies_file("cookies.txt")
        .with_cookies_from_browser("firefox")
        .with_cancellation_token(tokio_util::sync::CancellationToken::new())
        .with_embed_subtitles(true)
        .with_embed_metadata(true)
        .with_sponsorblock_mark(true)
        .with_sponsorblock_remove("sponsor")
        .with_proxy("http://127.0.0.1:8080");
    let args = opts.post_processing_args();
    assert!(args.contains(&"--sponsorblock-mark".to_string()));
    assert!(args.contains(&"--proxy".to_string()));
}

#[tokio::test]
async fn test_download_and_audio_invalid_video_id_rejected() {
    let tmp = tempdir().unwrap();
    let out = tmp.path().join("out.mp4");
    let res = download_video_direct("../evil", &out, |_| {}).await;
    assert!(res.is_err());

    let sb_res =
        sponsorblock::fetch_skip_segments(&utils::default_http_client(), "../bad", None).await;
    assert!(matches!(sb_res, Err(YoutubeError::InvalidInput(_))));

    let da_res = dearrow::fetch_dearrow_branding(&utils::default_http_client(), "../bad").await;
    assert!(matches!(da_res, Err(YoutubeError::InvalidInput(_))));

    let rss_res = rss::fetch_channel_videos_via_rss(&utils::default_http_client(), "../bad").await;
    assert!(rss_res.is_err());
}

#[test]
fn test_sponsorblock_categories_and_edl_edge_cases() {
    let cats = [
        SegmentCategory::Sponsor,
        SegmentCategory::Selfpromo,
        SegmentCategory::Interaction,
        SegmentCategory::Intro,
        SegmentCategory::Outro,
        SegmentCategory::Preview,
        SegmentCategory::MusicOfftopic,
        SegmentCategory::Other,
    ];
    for c in cats {
        assert!(!c.as_str().is_empty());
        assert!(!c.display_name().is_empty());
    }

    // Empty segments -> None
    assert!(sponsorblock::build_mpv_edl("https://example.com", 100.0, &[]).is_none());
    // Full video skipped -> None
    let full = vec![SkipSegment {
        category: SegmentCategory::Sponsor,
        action_type: "skip".to_string(),
        start_secs: 0.0,
        end_secs: 100.0,
        uuid: "u1".to_string(),
    }];
    assert!(sponsorblock::build_mpv_edl("https://example.com", 100.0, &full).is_none());
}

#[test]
fn test_chapters_and_dearrow_edge_cases() {
    assert!(chapters::parse_chapters_from_description("0:00 Only One Chapter").is_empty());
    assert!(chapters::parse_chapters_from_description("No timestamps here").is_empty());
    assert!(chapters::extract_timestamps_from_text("No times").is_empty());
    assert!(dearrow::parse_dearrow_json("not valid json").is_none());
    assert!(dearrow::parse_dearrow_json(r#"{"titles":[],"thumbnails":[]}"#).is_none());
    let thumb_only = dearrow::parse_dearrow_json(
        r#"{"titles":[],"thumbnails":[{"timestamp":12.5,"votes":2,"locked":false}]}"#,
    )
    .unwrap();
    assert!(thumb_only.title.is_none());
    assert_eq!(thumb_only.thumbnail_timestamp, Some(12.5));
}

#[test]
fn test_queue_all_methods() {
    let vid = Video::new("dQw4w9WgXcQ", "Song", "", "", "", "Artist");
    let item = QueueItem::from_video(&vid, true);
    assert_eq!(item.video_id, "dQw4w9WgXcQ");

    let mut q = PlaybackQueue::new();
    assert!(q.is_empty());
    assert!(!q.has_previous());
    assert!(q.current().is_none());
    assert!(q.pop_next().is_none());
    assert!(q.pop_previous().is_none());
    assert_eq!(q.repeat_mode(), RepeatMode::Off);
    assert_eq!(RepeatMode::Off.label(), "🔁 Off");
    assert_eq!(RepeatMode::All.label(), "🔁 All");
    assert_eq!(RepeatMode::One.label(), "🔂 One");

    q.push_back(item.clone());
    q.push_back(QueueItem {
        video_id: "second12345".to_string(),
        ..item.clone()
    });
    q.move_up(1);
    assert_eq!(q.items()[0].video_id, "second12345");
    assert!(q.remove_at(0).is_some());
    assert_eq!(q.len(), 1);
    q.clear();
    assert!(q.is_empty());
}

#[test]
fn test_local_store_comprehensive() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("profile.json");
    let store = LocalProfileStore::load_or_new(&path);
    assert_eq!(store.path(), path);

    assert!(store.create_group("   ").is_err());
    store.create_group("Tech").unwrap();
    store.create_group("tech").unwrap(); // dedup
    assert_eq!(store.list_groups().len(), 1);

    // Subscribe + update existing
    store
        .subscribe(LocalSubscription {
            channel_id: "UC1111111111111111111111".to_string(),
            title: "Chan A".to_string(),
            description: String::new(),
            thumbnail_url: String::new(),
            groups: vec!["Tech".to_string()],
            added_at: 1,
        })
        .unwrap();
    store
        .subscribe(LocalSubscription {
            channel_id: "UC1111111111111111111111".to_string(),
            title: "Chan A Updated".to_string(),
            description: "Desc".to_string(),
            thumbnail_url: "https://img".to_string(),
            groups: vec!["Rust".to_string()],
            added_at: 2,
        })
        .unwrap();
    assert_eq!(store.subscribed_channel_ids(Some("Rust")).len(), 1);

    // Import dedup
    let imports = vec![
        SubscriptionImport::new("UC1111111111111111111111", "Dup"),
        SubscriptionImport::new("UC2222222222222222222222", "New"),
    ];
    assert_eq!(store.import_subscriptions(&imports).unwrap(), 1);
    store
        .unsubscribe("local_sub_UC2222222222222222222222")
        .unwrap();
    assert_eq!(store.list_subscriptions(None).len(), 1);

    // Playlist errors & CRUD
    assert!(store.create_playlist("  ", None).is_err());
    let pl = store.create_playlist("My List", Some("Desc")).unwrap();
    let upd = store
        .update_playlist(&pl.id, "Renamed", Some("New"))
        .unwrap();
    assert_eq!(upd.title, "Renamed");
    assert!(store.update_playlist("nonexistent", "X", None).is_err());
    assert!(
        store
            .add_video_to_playlist("nonexistent", Video::new("v1", "t", "", "", "", ""))
            .is_err()
    );

    // Filter rules persistence
    let rules = FeedFilterRules {
        hide_shorts: true,
        blocked_keywords: vec!["spoiler".to_string()],
        blocked_channels: vec!["BadChan".to_string()],
    };
    store.set_filter_rules(rules.clone()).unwrap();
    assert_eq!(store.filter_rules(), rules);
}

#[tokio::test]
async fn test_youtube_backend_local_and_mock_exhaustive() {
    let tmp = tempdir().unwrap();
    let store = LocalProfileStore::load_or_new(tmp.path().join("p.json"));
    let local = LocalPrivacyBackend::new(store).with_invidious_instance("https://inv.example.com");
    let backend = YoutubeBackend::local(local);
    assert!(backend.is_local());
    assert!(!backend.is_mock());
    assert!(backend.local_store().is_some());

    // Pagination over local subscriptions
    let page = backend.list_subscriptions_page(10, None).await.unwrap();
    assert!(page.is_empty());

    // Playlists through YoutubeBackend::Local
    let pl = backend.create_playlist("Local PL", None).await.unwrap();
    let pls_page = backend.list_playlists_page(10, None).await.unwrap();
    assert!(pls_page.len() >= 2);
    let upd = backend
        .update_playlist(&pl.id, "Local PL 2", Some("d"))
        .await
        .unwrap();
    assert_eq!(upd.title, "Local PL 2");
    let pl_vids_page = backend
        .list_playlist_videos_page(&pl.id, 10, None)
        .await
        .unwrap();
    assert!(pl_vids_page.is_empty());
    backend.delete_playlist(&pl.id).await.unwrap();

    // Validation & auth-required paths
    assert!(backend.subscribe_to_channel("../bad").await.is_err());
    assert!(backend.add_to_playlist("pl", "../bad").await.is_err());
    assert!(backend.fetch_video_details("../bad").await.is_err());
    assert!(backend.get_channel_details("../bad").await.is_err());
    assert!(
        backend
            .fetch_comments_page("../bad", 5, None)
            .await
            .is_err()
    );
    assert!(matches!(
        backend.post_comment("dQw4w9WgXcQ", "hi").await,
        Err(YoutubeError::AuthenticationRequired(_))
    ));
    assert!(backend.search_videos("   ", 5).await.unwrap().is_empty());
}

#[test]
fn test_player_registry_and_players() {
    let mpv = MpvPlayer::new();
    assert_eq!(mpv.id(), "mpv");
    assert_eq!(mpv.display_name(), "MPV");

    let vlc = VlcPlayer::new();
    assert_eq!(vlc.id(), "vlc");
    assert_eq!(vlc.display_name(), "VLC");

    let iina = IinaPlayer::new();
    assert_eq!(iina.id(), "iina");
    assert_eq!(iina.display_name(), "IINA");

    let custom = CustomExecutablePlayer::new("nonexistent_player_binary_xyz");
    assert_eq!(custom.id(), "custom");
    assert_eq!(custom.display_name(), "Custom Player");
    assert!(!custom.is_available());

    let sys = SystemDefaultPlayer;
    assert_eq!(sys.id(), "system");
    assert_eq!(sys.display_name(), "System Default");
    assert!(sys.is_available());
    // Must reject untrusted/non-existent targets
    assert!(
        sys.launch(OsStr::new("not_a_url_or_file_xyz"), &PlayOptions::new())
            .is_err()
    );

    let reg = PlayerRegistry::with_defaults();
    assert!(!reg.all_players().is_empty());
    assert!(reg.get_player("system").is_some());
    assert!(!reg.available_players().is_empty());

    // Empty registry launch returns Err
    let empty_reg = PlayerRegistry::new();
    assert!(
        empty_reg
            .launch(OsStr::new("https://example.com"), &PlayOptions::new())
            .is_err()
    );
}

#[test]
fn test_mpv_ipc_error_paths() {
    let ipc = MpvIpcClient::new(r"\\.\pipe\nonexistent-mpv-ipc-test-99999");
    assert!(ipc.pipe_path().contains("nonexistent"));
    assert!(ipc.toggle_pause().is_err());
    assert!(ipc.set_pause(true).is_err());
    assert!(ipc.seek_relative(10.0).is_err());
    assert!(ipc.seek_absolute(42.0).is_err());
    assert!(ipc.get_time_pos().is_err());
    assert!(ipc.get_duration().is_err());
    assert!(ipc.get_pause().is_err());
    assert!(ipc.get_eof_reached().is_err());
    assert!(ipc.set_speed(1.5).is_err());
    assert!(ipc.loadfile("https://example.com", "replace").is_err());
    assert!(ipc.set_volume(80.0).is_err());
    assert!(ipc.quit().is_err());
}

#[test]
fn test_importers_registry_and_freetube_roundtrip() {
    let reg = SubscriptionFormatRegistry::with_defaults();
    assert_eq!(reg.formats().len(), 4);
    assert!(reg.get_format("opml").is_some());
    assert!(reg.get_format("takeout_csv").is_some());
    assert!(reg.get_format("newpipe_json").is_some());
    assert!(reg.get_format("freetube_db").is_some());

    let subs = vec![SubscriptionImport::new("UC_ft1", "FT Channel")];
    let ft = FreeTubeDbFormat;
    assert_eq!(ft.display_name(), "FreeTube DB / JSON");
    assert_eq!(ft.default_extension(), "db");
    let serialized = ft.serialize(&subs).unwrap();
    assert!(ft.can_parse(&serialized, Some(Path::new("profiles.db"))));
    let parsed = ft.parse(&serialized).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].channel_id, "UC_ft1");

    // import_file roundtrip
    let tmp = tempdir().unwrap();
    let file = tmp.path().join("subs.opml");
    std::fs::write(&file, export_subscriptions_to_opml(&subs)).unwrap();
    let loaded = reg.import_file(&file).unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(reg.import_auto_detect("invalid gibberish", None).is_err());
}

#[tokio::test]
async fn test_builder_api_key_and_retry_helpers() {
    let client = YoutubeClient::builder()
        .with_api_key("AIzaTestBuilderKey")
        .with_default_cache()
        .with_quota_tracker(Arc::new(QuotaTracker::new()))
        .build()
        .await
        .unwrap();
    assert!(client.is_api_key_only());
    assert!(client.cache().is_some());
    assert!(client.quota_tracker().is_some());

    // retry_api_call succeeds immediately on Ok
    let ok_val = retry::retry_api_call(|| async { Ok::<_, google_youtube3::Error>(42) })
        .await
        .unwrap();
    assert_eq!(ok_val, 42);
}

#[test]
fn test_utils_and_config_helpers() {
    assert_eq!(utils::truncate("short", 10), "short");
    assert_eq!(
        utils::truncate("a very long string indeed", 10),
        "a very ..."
    );
    let _health = utils::check_dependency_health();
    let _http = utils::default_http_client();
    assert!(utils::is_valid_channel_id("@rustlang"));
    assert!(!utils::is_valid_channel_id("-bad"));
    assert_eq!(utils::sanitize_identifier("---"), "default_id");

    let cfg = Config {
        client_id: Some("id".into()),
        client_secret: Some("sec".into()),
        ..Default::default()
    };
    assert!(cfg.is_valid());
    assert!(cfg.is_resolvable());
    assert_eq!(
        config::resolve_api_key(Some("  my_key  ".into()), None),
        Some("my_key".to_string())
    );
}

#[tokio::test]
async fn test_builder_all_setters_and_no_auth() {
    let tmp = tempdir().unwrap();
    let cache_path = tmp.path().join("meta_cache.json");
    let client = YoutubeClient::builder()
        .with_config_path(tmp.path().join("config.json"))
        .with_token_cache(tmp.path().join("tok.json"))
        .with_scopes(&["https://www.googleapis.com/auth/youtube.readonly"])
        .with_api_key("AIzaKey123")
        .with_cache(Arc::new(MetadataCache::new()))
        .with_persistent_cache(Some(cache_path))
        .with_quota_tracker(Arc::new(QuotaTracker::new()))
        .build()
        .await
        .unwrap();
    assert!(client.is_api_key_only());

    // NoAuth returns Ok(None)
    use google_youtube3::common::GetToken;
    let tok = auth::NoAuth.get_token(&["scope"]).await.unwrap();
    assert!(tok.is_none());
}

#[tokio::test]
async fn test_retry_transient_then_succeed() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // 1. 403 Failure -> QuotaExceeded immediately
    let quota_res = retry::retry_api_call(|| async {
        let resp = google_youtube3::hyper::Response::builder()
            .status(403)
            .body(google_youtube3::common::to_body(Some(
                "quotaExceeded".to_string(),
            )))
            .unwrap();
        Err::<(), _>(google_youtube3::Error::Failure(resp))
    })
    .await;
    assert!(matches!(quota_res, Err(YoutubeError::QuotaExceeded(_))));

    // 2. 503 transient failure -> retries once and recovers
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_clone = attempts.clone();
    let res = retry::retry_api_call(|| {
        let a = attempts_clone.clone();
        async move {
            let n = a.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                let resp = google_youtube3::hyper::Response::builder()
                    .status(503)
                    .body(google_youtube3::common::to_body(Some(
                        "service unavailable".to_string(),
                    )))
                    .unwrap();
                Err(google_youtube3::Error::Failure(resp))
            } else {
                Ok("recovered")
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(res, "recovered");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn test_dry_shared_utils_and_pagination() {
    assert!(utils::now_unix_secs() > 1_700_000_000);
    assert_eq!(utils::unix_days_to_ymd(0), (1970, 1, 1));
    assert_eq!(utils::format_unix_to_rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(utils::format_time_mmss(-5.0), "00:00");
    assert_eq!(utils::format_time_mmss(125.9), "02:05");
    assert_eq!(utils::format_metric_compact(999), "999");
    assert_eq!(utils::format_metric_compact(1_500), "1.5K");
    assert_eq!(utils::format_metric_compact(2_500_000), "2.50M");
    assert_eq!(utils::format_metric_compact(3_000_000_000), "3.00B");
    assert_eq!(utils::format_file_size(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(utils::format_file_size(2 * 1024 * 1024 * 1024), "2.00 GB");

    let primary = Config {
        client_id: Some("primary_id".into()),
        ..Default::default()
    };
    let fallback = Config {
        client_id: Some("fallback_id".into()),
        client_secret: Some("fallback_sec".into()),
        theme: Some("light".into()),
        ..Default::default()
    };
    let merged = primary.merge_fallback(fallback);
    assert_eq!(merged.client_id.as_deref(), Some("primary_id"));
    assert_eq!(merged.client_secret.as_deref(), Some("fallback_sec"));
    assert_eq!(merged.theme.as_deref(), Some("light"));

    let items = vec![10, 20, 30, 40, 50];
    let p1 = youtube_client_lib::models::paginate_slice(&items, 2, None);
    assert_eq!(p1.items, vec![10, 20]);
    assert_eq!(p1.next_page_token.as_deref(), Some("offset_2"));
    let p2 = youtube_client_lib::models::paginate_slice(&items, 2, p1.next_page_token.as_deref());
    assert_eq!(p2.items, vec![30, 40]);
    assert_eq!(p2.next_page_token.as_deref(), Some("offset_4"));
    let p3 = youtube_client_lib::models::paginate_slice(&items, 2, p2.next_page_token.as_deref());
    assert_eq!(p3.items, vec![50]);
    assert!(p3.next_page_token.is_none());
    let p_oob = youtube_client_lib::models::paginate_slice(&items, 2, Some("offset_99"));
    assert!(p_oob.items.is_empty());
    assert!(p_oob.next_page_token.is_none());
}

#[test]
fn test_solid_capabilities_config_store_and_projections() {
    // 1. BackendCapabilities (LSP)
    let full = BackendCapabilities::full();
    assert!(full.can_rate_videos && full.can_post_comments && full.supports_pagination);
    let ro = BackendCapabilities::api_key_readonly();
    assert!(!ro.can_rate_videos && !ro.can_post_comments && ro.supports_search_filters);
    let local = BackendCapabilities::local_privacy();
    assert!(!local.can_rate_videos && local.can_manage_subscriptions && local.can_manage_playlists);

    let mock_backend = YoutubeBackend::mock(MockYoutubeClient::new());
    assert_eq!(mock_backend.capabilities(), BackendCapabilities::full());

    // 2. MemoryConfigStore & Config projections (DIP + ISP)
    let cfg = Config {
        client_id: Some("cid".into()),
        downloads_dir: Some("dl".into()),
        volume: Some(0.75),
        theme: Some("oled".into()),
        distraction_free_mode: Some(true),
        ..Default::default()
    };
    let store = MemoryConfigStore::new(cfg.clone());
    assert_eq!(store.load().auth_config().client_id.as_deref(), Some("cid"));
    assert_eq!(
        store.load().download_config().downloads_dir.as_deref(),
        Some("dl")
    );
    assert!((store.load().playback_config().volume - 0.75).abs() < 1e-6);
    assert_eq!(store.load().ui_config().theme, "oled");
    assert!(store.load().ui_config().distraction_free_mode);

    let mut updated = store.load();
    updated.theme = Some("light".into());
    store.save(&updated).unwrap();
    assert_eq!(store.load().ui_config().theme, "light");

    // 3. PlayerCapabilities & CustomExecutablePlayer strategy (OCP + LSP)
    assert!(MpvPlayer::new().capabilities().supports_ipc);
    assert!(MpvPlayer::new().capabilities().supports_edl);
    assert!(!VlcPlayer::new().capabilities().supports_ipc);
    assert!(VlcPlayer::new().capabilities().supports_start_time);
    assert!(
        CustomExecutablePlayer::new("/usr/bin/mpv")
            .capabilities()
            .supports_ipc
    );
    assert!(
        !CustomExecutablePlayer::new("/usr/bin/unknown_player")
            .capabilities()
            .supports_ipc
    );
}
