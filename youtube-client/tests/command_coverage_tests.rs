//! End-to-end offline execution tests for all CLI commands and output formatters
//! using `CliContext::with_mock` and temporary directories.

use youtube_client::commands::*;
use youtube_client::formatters::*;
use youtube_client_lib::*;

fn populated_mock() -> MockYoutubeClient {
    let mock = MockYoutubeClient::new();
    {
        let mut subs = mock.subscriptions.lock().unwrap();
        subs.push(Subscription {
            id: "sub_1".to_string(),
            title: "Rust Channel".to_string(),
            description: "Systems programming".to_string(),
            channel_id: "UC_rust_12345678901234".to_string(),
            thumbnail_url: "https://example.com/thumb.jpg".to_string(),
        });
    }
    {
        let mut vids = mock.videos_by_channel.lock().unwrap();
        vids.insert(
            "UC_rust_12345678901234".to_string(),
            vec![Video::new(
                "dQw4w9WgXcQ",
                "Rust Async Deep Dive",
                "Description here",
                "2026-04-01T12:00:00Z",
                "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
                "Rust Channel",
            )],
        );
    }
    mock
}

#[tokio::test]
async fn test_all_cli_commands_table_and_json() {
    let mock = populated_mock();
    let ctx = CliContext::with_mock(mock.clone());

    // Subscriptions (paged, all, json)
    execute_subscriptions(&ctx, 10, None, false, false)
        .await
        .unwrap();
    execute_subscriptions(&ctx, 10, None, true, true)
        .await
        .unwrap();

    // Videos (table & json)
    execute_videos(&ctx, "UC_rust_12345678901234".into(), 10, None, false)
        .await
        .unwrap();
    execute_videos(&ctx, "UC_rust_12345678901234".into(), 10, None, true)
        .await
        .unwrap();

    // Search (table & json with filters)
    execute_search(
        &ctx,
        "Rust".into(),
        10,
        Some("date".into()),
        Some("medium".into()),
        Some("video".into()),
        None,
        false,
    )
    .await
    .unwrap();
    execute_search(&ctx, "Rust".into(), 10, None, None, None, None, true)
        .await
        .unwrap();

    // Details & Channel (table & json)
    execute_details(&ctx, "dQw4w9WgXcQ".into(), false)
        .await
        .unwrap();
    execute_details(&ctx, "dQw4w9WgXcQ".into(), true)
        .await
        .unwrap();
    execute_channel(&ctx, "UC_rust_12345678901234".into(), false)
        .await
        .unwrap();
    execute_channel(&ctx, "UC_rust_12345678901234".into(), true)
        .await
        .unwrap();

    // Comments post & list (table & json)
    execute_comment_post(&ctx, "dQw4w9WgXcQ".into(), "Great video!".into())
        .await
        .unwrap();
    execute_comments(&ctx, "dQw4w9WgXcQ".into(), 10, false)
        .await
        .unwrap();
    execute_comments(&ctx, "dQw4w9WgXcQ".into(), 10, true)
        .await
        .unwrap();

    // Playlists CRUD + list + add/remove
    execute_playlist_create(&ctx, "My CLI Playlist".into(), Some("Desc".into()))
        .await
        .unwrap();
    let pl_id = mock.playlists.lock().unwrap()[0].id.clone();
    mock.add_to_playlist(&pl_id, "dQw4w9WgXcQ").await.unwrap();
    execute_playlists(&ctx, 10, None, false).await.unwrap();
    execute_playlists(&ctx, 10, None, true).await.unwrap();
    execute_playlists(&ctx, 10, Some(pl_id.clone()), false)
        .await
        .unwrap();
    execute_playlists(&ctx, 10, Some(pl_id.clone()), true)
        .await
        .unwrap();
    execute_playlist_update(&ctx, pl_id.clone(), "Updated PL".into(), Some("New".into()))
        .await
        .unwrap();
    let item_id = mock.playlist_items.lock().unwrap()[&pl_id][0]
        .playlist_item_id
        .clone()
        .unwrap();
    execute_playlist_remove_video(&ctx, item_id).await.unwrap();
    execute_playlist_delete(&ctx, pl_id).await.unwrap();

    // Rate
    execute_rate(&ctx, "dQw4w9WgXcQ".into(), Rating::Like)
        .await
        .unwrap();
}

#[tokio::test]
async fn test_cli_library_history_and_local_mode() {
    let tmp = std::env::temp_dir().join(format!("yt_cli_cov_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let mp3 = tmp.join("Track [dQw4w9WgXcQ].mp3");
    let mp4 = tmp.join("Clip [abc123xyz89].mp4");
    std::fs::write(&mp3, b"audio bytes").unwrap();
    std::fs::write(&mp4, b"video bytes").unwrap();

    let ctx = CliContext::with_mock(MockYoutubeClient::new());
    execute_library(&ctx, Some(tmp.clone()), false, false, false)
        .await
        .unwrap();
    execute_library(&ctx, Some(tmp.clone()), true, false, true)
        .await
        .unwrap();
    execute_library(&ctx, Some(tmp.clone()), false, true, false)
        .await
        .unwrap();

    // History list, remove, clear
    let hist_file = tmp.join("playback_positions.json");
    let mut map = std::collections::HashMap::new();
    map.insert(
        "dQw4w9WgXcQ".to_string(),
        utils::PlaybackProgress {
            position_secs: 45.0,
            duration_secs: 200.0,
            updated_at: 1720000000,
            title: Some("Test Track".to_string()),
            ..Default::default()
        },
    );
    utils::save_playback_positions_to_file(&hist_file, &map).unwrap();

    execute_history(&ctx, false, None, Some(10), Some(hist_file.clone()), false)
        .await
        .unwrap();
    execute_history(&ctx, false, None, Some(10), Some(hist_file.clone()), true)
        .await
        .unwrap();
    execute_history(
        &ctx,
        false,
        Some("dQw4w9WgXcQ".into()),
        Some(10),
        Some(hist_file.clone()),
        false,
    )
    .await
    .unwrap();
    execute_history(&ctx, true, None, Some(10), Some(hist_file.clone()), false)
        .await
        .unwrap();

    // LocalPrivacyBackend resolution via CliContext
    let local_ctx = CliContext {
        local_mode: true,
        ..Default::default()
    };
    let backend = local_ctx.get_client().await.unwrap();
    assert!(backend.is_local());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_all_formatters_exhaustive() {
    let sub = Subscription {
        id: "s1".into(),
        title: "Chan, \"Quoted\"".into(),
        description: "Desc".into(),
        channel_id: "UC123".into(),
        thumbnail_url: String::new(),
    };
    let pl = Playlist {
        id: "pl1".into(),
        title: "Playlist 1".into(),
        description: "Desc".into(),
        thumbnail_url: String::new(),
        video_count: 3,
    };
    let comment = Comment {
        author_name: "Alice".into(),
        author_thumbnail: String::new(),
        text_display: "Nice video!".into(),
        like_count: 42,
        published_at: "2026-04-01".into(),
        ..Default::default()
    };
    let ch = ChannelDetails {
        id: "UC123".into(),
        title: "Rust Channel".into(),
        description: "Systems".into(),
        custom_url: Some("@rust".into()),
        thumbnail_url: String::new(),
        subscriber_count: 10000,
        video_count: 50,
        view_count: 500000,
    };

    // TableFormatter
    let tf = TableFormatter;
    assert!(tf.format_item(&sub).contains("Chan"));
    assert!(tf.format_list(std::slice::from_ref(&sub)).contains("Chan"));
    assert!(tf.format_list(&Vec::<Subscription>::new()).contains("No"));
    assert!(
        tf.format_page(&Page::new(vec![sub.clone()], Some("tok".into())))
            .contains("tok")
    );
    assert!(tf.format_item(&pl).contains("Playlist 1"));
    assert!(
        tf.format_list(std::slice::from_ref(&pl))
            .contains("Playlist 1")
    );
    assert!(tf.format_list(&Vec::<Playlist>::new()).contains("No"));
    assert!(tf.format_item(&comment).contains("Alice"));
    assert!(
        tf.format_list(std::slice::from_ref(&comment))
            .contains("Alice")
    );
    assert!(tf.format_list(&Vec::<Comment>::new()).contains("No"));
    assert!(tf.format_item(&ch).contains("Rust Channel"));
    assert!(
        tf.format_list(std::slice::from_ref(&ch))
            .contains("Rust Channel")
    );

    // CsvFormatter
    let cf = CsvFormatter;
    assert!(cf.format_item(&sub).contains("UC123"));
    assert!(cf.format_list(&[sub]).contains("UC123"));
    assert!(cf.format_item(&pl).contains("pl1"));
    assert!(cf.format_list(&[pl]).contains("pl1"));
    assert!(cf.format_item(&comment).contains("Alice"));
    assert!(cf.format_list(&[comment]).contains("Alice"));

    // JsonFormatter
    let jf = JsonFormatter;
    assert!(jf.format_item(&ch).contains("Rust Channel"));
    assert!(jf.format_list(&[ch]).contains("Rust Channel"));
}
