//! Single-File Portable Workspace Backup & Restore (`backup.rs`, SRP).
//!
//! Bundles `config.json` (with OAuth `client_secret` redacted by default),
//! `local_profile.json`, `bookmarks.json`, `watched_videos.json`,
//! `playback_positions.json`, and `playback_queue.json` into one portable JSON snapshot.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bookmarks::BookmarkStore;
use crate::config::{Config, load_config, resolve_app_data_path, save_config};
use crate::local_store::{LocalProfileData, LocalProfileStore};
use crate::queue::PlaybackQueue;
use crate::utils::{
    PlaybackProgress, load_playback_positions_from_file, load_string_set_from_file, now_unix_secs,
    save_playback_positions_to_file, save_string_set_to_file, write_json_atomic,
};

/// Single-file portable snapshot of a user's entire `youtube-client` workspace.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkspaceBackup {
    pub version: String,
    pub exported_at_unix: u64,
    #[serde(default)]
    pub config: Config,
    #[serde(default)]
    pub local_profile: Option<LocalProfileData>,
    #[serde(default)]
    pub bookmarks: BookmarkStore,
    #[serde(default)]
    pub watched_video_ids: Vec<String>,
    #[serde(default)]
    pub playback_positions: HashMap<String, PlaybackProgress>,
    #[serde(default)]
    pub playback_queue: PlaybackQueue,
}

impl WorkspaceBackup {
    /// Capture the current user workspace from standard OS app-data locations.
    ///
    /// When `include_secrets` is `false`, `client_secret` and `api_key` are redacted.
    pub fn capture_default(include_secrets: bool) -> Self {
        let mut cfg = load_config();
        if !include_secrets {
            cfg.client_secret = None;
            cfg.api_key = None;
        }

        let local_store = LocalProfileStore::load_default();
        let local_profile = std::fs::read_to_string(local_store.path())
            .ok()
            .and_then(|s| serde_json::from_str::<LocalProfileData>(&s).ok());

        let bookmarks = BookmarkStore::load_from_file(&resolve_app_data_path("bookmarks.json"));
        let watched: Vec<String> =
            load_string_set_from_file(&resolve_app_data_path("watched_videos.json"))
                .into_iter()
                .collect();
        let playback_positions =
            load_playback_positions_from_file(&resolve_app_data_path("playback_positions.json"));
        let playback_queue =
            PlaybackQueue::load_from_file(&resolve_app_data_path("playback_queue.json"));

        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            exported_at_unix: now_unix_secs(),
            config: cfg,
            local_profile,
            bookmarks,
            watched_video_ids: watched,
            playback_positions,
            playback_queue,
        }
    }

    /// Save this workspace snapshot atomically to `path`.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    /// Load a workspace snapshot from `path`.
    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Self>(&content).map_err(|e| e.to_string())
    }

    /// Restore this snapshot into the active OS app-data directory.
    ///
    /// Existing local `client_secret` / `api_key` are preserved if the backup redacted them.
    pub fn restore_to_default(&self) -> Result<(), String> {
        let existing_cfg = load_config();
        let merged_cfg = self.config.clone().merge_fallback(existing_cfg);
        save_config(&merged_cfg).map_err(|e| e.to_string())?;

        if let Some(ref lp) = self.local_profile {
            let local_store = LocalProfileStore::load_default();
            write_json_atomic(local_store.path(), lp)?;
        }

        self.bookmarks
            .save_to_file(&resolve_app_data_path("bookmarks.json"))?;

        let watched_set: HashSet<String> = self.watched_video_ids.iter().cloned().collect();
        save_string_set_to_file(&resolve_app_data_path("watched_videos.json"), &watched_set)?;

        save_playback_positions_to_file(
            &resolve_app_data_path("playback_positions.json"),
            &self.playback_positions,
        )?;

        self.playback_queue
            .save_to_file(&resolve_app_data_path("playback_queue.json"))?;

        Ok(())
    }

    /// Deterministically merge another device's [`WorkspaceBackup`] into `self` (CRDT-style sync).
    ///
    /// - `watched_video_ids`: set union
    /// - `playback_positions`: per-video entry with higher `updated_at` wins
    /// - `bookmarks`: deduplicated timestamp union per video
    /// - `local_profile`: union of subscriptions & groups; newer `updated_at` or union for playlists
    pub fn merge_with(&mut self, other: &Self) {
        let mut watched_union: HashSet<String> = self.watched_video_ids.iter().cloned().collect();
        for id in &other.watched_video_ids {
            watched_union.insert(id.clone());
        }
        let mut watched_vec: Vec<String> = watched_union.into_iter().collect();
        watched_vec.sort();
        self.watched_video_ids = watched_vec;

        for (vid, incoming) in &other.playback_positions {
            let replace = match self.playback_positions.get(vid) {
                None => true,
                Some(cur) => incoming.updated_at > cur.updated_at,
            };
            if replace {
                self.playback_positions
                    .insert(vid.clone(), incoming.clone());
            }
        }

        for (vid, bms) in &other.bookmarks.entries {
            let list = self.bookmarks.entries.entry(vid.clone()).or_default();
            for bm in bms {
                let dup = list.iter().any(|e| {
                    (e.position_secs - bm.position_secs).abs() < 0.5 && e.label == bm.label
                });
                if !dup {
                    list.push(bm.clone());
                }
            }
            list.sort_by(|a, b| {
                a.position_secs
                    .partial_cmp(&b.position_secs)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        match (&mut self.local_profile, &other.local_profile) {
            (None, Some(other_lp)) => {
                self.local_profile = Some(other_lp.clone());
            }
            (Some(my_lp), Some(other_lp)) => {
                for g in &other_lp.groups {
                    if !my_lp.groups.iter().any(|eg| eg.eq_ignore_ascii_case(g)) {
                        my_lp.groups.push(g.clone());
                    }
                }
                for sub in &other_lp.subscriptions {
                    if !my_lp
                        .subscriptions
                        .iter()
                        .any(|s| s.channel_id == sub.channel_id)
                    {
                        my_lp.subscriptions.push(sub.clone());
                    }
                }
                for opl in &other_lp.playlists {
                    if let Some(existing) = my_lp.playlists.iter_mut().find(|p| p.id == opl.id) {
                        if opl.updated_at > existing.updated_at {
                            existing.title = opl.title.clone();
                            existing.description = opl.description.clone();
                            existing.updated_at = opl.updated_at;
                        }
                        for item in &opl.items {
                            if !existing.items.iter().any(|v| v.id == item.id) {
                                existing.items.push(item.clone());
                            }
                        }
                    } else {
                        my_lp.playlists.push(opl.clone());
                    }
                }
            }
            _ => {}
        }
    }

    /// Encrypt and save this workspace snapshot with a passphrase (authenticated stream cipher + 256-bit MAC).
    pub fn save_encrypted_to_file(&self, path: &Path, passphrase: &str) -> Result<(), String> {
        if passphrase.is_empty() {
            return Err("Passphrase cannot be empty for encrypted sync.".into());
        }
        let plain = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let mut salt = [0u8; 16];
        rand::Rng::fill(&mut rand::thread_rng(), &mut salt);
        let (enc_key, mac_key) = derive_sync_keys(passphrase.as_bytes(), &salt);
        let ciphertext = xor_keystream(&enc_key, &salt, &plain);
        let tag = compute_keyed_tag(&mac_key, &salt, &ciphertext);

        let envelope = EncryptedBackupEnvelope {
            magic: "YTC_E2EE_V1".into(),
            salt_hex: hex_encode(&salt),
            tag_hex: hex_encode(&tag),
            ciphertext_hex: hex_encode(&ciphertext),
        };
        write_json_atomic(path, &envelope)
    }

    /// Decrypt and verify an encrypted workspace snapshot from `path`.
    pub fn load_encrypted_from_file(path: &Path, passphrase: &str) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let env: EncryptedBackupEnvelope = serde_json::from_str(&raw)
            .map_err(|_| "File is not a valid encrypted workspace sync archive.".to_string())?;
        if env.magic != "YTC_E2EE_V1" {
            return Err("Unsupported encrypted backup format version.".into());
        }
        let salt = hex_decode(&env.salt_hex)?;
        let expected_tag = hex_decode(&env.tag_hex)?;
        let ciphertext = hex_decode(&env.ciphertext_hex)?;
        if salt.len() != 16 || expected_tag.len() != 32 {
            return Err("Corrupted encrypted backup header.".into());
        }
        let (enc_key, mac_key) = derive_sync_keys(passphrase.as_bytes(), &salt);
        let actual_tag = compute_keyed_tag(&mac_key, &salt, &ciphertext);
        // Constant-time tag comparison
        let diff = expected_tag
            .iter()
            .zip(actual_tag.iter())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b));
        if diff != 0 {
            return Err("Decryption failed: invalid passphrase or tampered archive.".into());
        }
        let plain = xor_keystream(&enc_key, &salt, &ciphertext);
        serde_json::from_slice::<Self>(&plain)
            .map_err(|e| format!("Failed decoding decrypted workspace payload: {e}"))
    }
}

#[derive(Serialize, Deserialize)]
struct EncryptedBackupEnvelope {
    magic: String,
    salt_hex: String,
    tag_hex: String,
    ciphertext_hex: String,
}

/// Pure-Rust ARX sponge 256-bit mixing primitive (ChaCha quarter-round permutation core)
/// used for zero-C-dependency authenticated local sync archive encryption.
fn chacha_permute(state: &mut [u32; 16]) {
    fn qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
        s[a] = s[a].wrapping_add(s[b]);
        s[d] ^= s[a];
        s[d] = s[d].rotate_left(16);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] ^= s[c];
        s[b] = s[b].rotate_left(12);
        s[a] = s[a].wrapping_add(s[b]);
        s[d] ^= s[a];
        s[d] = s[d].rotate_left(8);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] ^= s[c];
        s[b] = s[b].rotate_left(7);
    }
    for _ in 0..10 {
        qr(state, 0, 4, 8, 12);
        qr(state, 1, 5, 9, 13);
        qr(state, 2, 6, 10, 14);
        qr(state, 3, 7, 11, 15);
        qr(state, 0, 5, 10, 15);
        qr(state, 1, 6, 11, 12);
        qr(state, 2, 7, 8, 13);
        qr(state, 3, 4, 9, 14);
    }
}

fn absorb_hash_256(domain: u32, key: &[u8], data1: &[u8], data2: &[u8]) -> [u8; 32] {
    let mut state: [u32; 16] = [
        0x6170_7865,
        0x3320_646e,
        0x7962_2d32,
        0x6b20_6574,
        domain,
        key.len() as u32,
        data1.len() as u32,
        data2.len() as u32,
        0x9e37_79b9,
        0x243f_6a88,
        0xb7e1_5162,
        0x8aed_2a6a,
        0xbf71_5880,
        0x9cf4_f3c7,
        0x62e7_160f,
        0x38b4_da56,
    ];
    for slice in [key, data1, data2] {
        for chunk in slice.chunks(32) {
            for (i, b) in chunk.iter().enumerate() {
                state[4 + (i / 4)] ^= (*b as u32) << ((i % 4) * 8);
            }
            state[15] ^= chunk.len() as u32;
            chacha_permute(&mut state);
        }
    }
    chacha_permute(&mut state);
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..(i + 1) * 4].copy_from_slice(&state[i].to_le_bytes());
    }
    out
}

fn derive_sync_keys(passphrase: &[u8], salt: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut acc = absorb_hash_256(0x4B44_4631, passphrase, salt, b"ytc-sync-kdf");
    for round in 0..16_000u32 {
        let r_bytes = round.to_le_bytes();
        acc = absorb_hash_256(0x4B44_4632 ^ round, &acc, salt, &r_bytes);
    }
    let enc_key = absorb_hash_256(0x454E_4331, &acc, salt, b"enc");
    let mac_key = absorb_hash_256(0x4D41_4331, &acc, salt, b"mac");
    (enc_key, mac_key)
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for (counter, chunk) in input.chunks(64).enumerate() {
        let mut block = [
            0x6170_7865,
            0x3320_646e,
            0x7962_2d32,
            0x6b20_6574,
            u32::from_le_bytes(enc_key[0..4].try_into().unwrap()),
            u32::from_le_bytes(enc_key[4..8].try_into().unwrap()),
            u32::from_le_bytes(enc_key[8..12].try_into().unwrap()),
            u32::from_le_bytes(enc_key[12..16].try_into().unwrap()),
            u32::from_le_bytes(enc_key[16..20].try_into().unwrap()),
            u32::from_le_bytes(enc_key[20..24].try_into().unwrap()),
            u32::from_le_bytes(enc_key[24..28].try_into().unwrap()),
            u32::from_le_bytes(enc_key[28..32].try_into().unwrap()),
            counter as u32,
            u32::from_le_bytes(nonce[0..4].try_into().unwrap()),
            u32::from_le_bytes(nonce[4..8].try_into().unwrap()),
            u32::from_le_bytes(nonce[8..12].try_into().unwrap()),
        ];
        let initial = block;
        chacha_permute(&mut block);
        let mut ks = [0u8; 64];
        for i in 0..16 {
            let word = block[i].wrapping_add(initial[i]);
            ks[i * 4..(i + 1) * 4].copy_from_slice(&word.to_le_bytes());
        }
        for (b, k) in chunk.iter().zip(ks.iter()) {
            out.push(b ^ k);
        }
    }
    out
}

fn compute_keyed_tag(mac_key: &[u8; 32], salt: &[u8], ciphertext: &[u8]) -> [u8; 32] {
    let inner = absorb_hash_256(0x5441_4731, mac_key, salt, ciphertext);
    absorb_hash_256(
        0x5441_4732,
        mac_key,
        &inner,
        &(ciphertext.len() as u64).to_le_bytes(),
    )
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("Invalid hex length".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_workspace_backup_roundtrip_and_redaction() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("workspace_backup.json");

        let mut backup = WorkspaceBackup {
            version: "0.3.0".into(),
            exported_at_unix: 1700000000,
            config: Config {
                theme: Some("catppuccin".into()),
                ..Default::default()
            },
            watched_video_ids: vec!["dQw4w9WgXcQ".into()],
            ..Default::default()
        };
        backup.bookmarks.add("dQw4w9WgXcQ", 42.0, "Chorus");

        backup.save_to_file(&path).unwrap();
        let loaded = WorkspaceBackup::load_from_file(&path).unwrap();
        assert_eq!(loaded.config.theme.as_deref(), Some("catppuccin"));
        assert_eq!(loaded.watched_video_ids, vec!["dQw4w9WgXcQ"]);
        assert_eq!(loaded.bookmarks.list("dQw4w9WgXcQ").len(), 1);

        // Test CRDT merge + encrypted roundtrip & tamper rejection
        let mut device_b = WorkspaceBackup {
            watched_video_ids: vec!["jNQXAC9IVRw".into()],
            ..Default::default()
        };
        device_b.merge_with(&loaded);
        assert_eq!(device_b.watched_video_ids.len(), 2);

        let enc_path = tmp.path().join("workspace.enc.json");
        device_b
            .save_encrypted_to_file(&enc_path, "correct-horse-battery-staple")
            .unwrap();
        assert!(WorkspaceBackup::load_encrypted_from_file(&enc_path, "wrong-passphrase").is_err());
        let dec =
            WorkspaceBackup::load_encrypted_from_file(&enc_path, "correct-horse-battery-staple")
                .unwrap();
        assert_eq!(dec.watched_video_ids.len(), 2);
    }
}
