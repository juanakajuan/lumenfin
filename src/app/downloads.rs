use super::{Message, Session};
use crate::{
    addon::{self, Addon, Meta, Stream, Subtitle},
    downloads,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

impl Session {
    fn next_download_id(&mut self) -> String {
        self.download_seq = self.download_seq.wrapping_add(1);
        format!(
            "dl-{}-{}",
            chrono::Utc::now().timestamp_millis(),
            self.download_seq
        )
    }

    fn spawn_download_worker(&mut self, item: &downloads::DownloadItem) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.download_cancels
            .insert(item.id.clone(), cancel.clone());
        let id = item.id.clone();
        let url = item.source_url.clone();
        let headers = item.headers.clone();
        let dest = item.file_path.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_id = id.clone();
            let outcome = downloads::download_http_to_file(
                &url,
                &headers,
                &dest,
                &cancel,
                move |bytes_downloaded, total_bytes| {
                    let _ = progress_tx.send_blocking(Message::DownloadEvent(
                        downloads::DownloadEvent::Progress {
                            id: progress_id.clone(),
                            bytes_downloaded,
                            total_bytes,
                        },
                    ));
                },
            );
            let final_event = match outcome {
                Ok((bytes_downloaded, file_path)) => downloads::DownloadEvent::Completed {
                    id,
                    bytes_downloaded,
                    file_path,
                },
                Err(downloads::DownloadError::Cancelled) => {
                    downloads::DownloadEvent::Cancelled { id }
                }
                Err(downloads::DownloadError::Message(error)) => {
                    downloads::DownloadEvent::Failed { id, error }
                }
            };
            let _ = tx.send_blocking(Message::DownloadEvent(final_event));
        });
    }

    pub fn download_current_video(&mut self) {
        let Some(entry) = self.playing.clone() else {
            self.show_toast("No active playback to download.");
            return;
        };
        let Some(url) = self.playing_stream_url.clone() else {
            self.show_toast("No downloadable stream URL available.");
            return;
        };
        if url.starts_with("file://") {
            self.show_toast("This video is already a local file on disk.");
            return;
        }
        let dir = match downloads::downloads_dir() {
            Ok(d) => d,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let ext = downloads::infer_extension(&url, None, downloads::DownloadKind::Video);
        let dest = downloads::unique_destination(&dir, &title, ext);
        let item = downloads::DownloadItem {
            id: self.next_download_id(),
            kind: downloads::DownloadKind::Video,
            title: title.clone(),
            meta_id: entry.meta.id.clone(),
            meta_kind: entry.meta.kind.clone(),
            video_id: entry.video_id.clone(),
            poster: entry.meta.poster,
            source_url: url,
            headers: self.playing_stream_headers.clone(),
            file_path: dest,
            bytes_downloaded: 0,
            total_bytes: None,
            status: downloads::DownloadStatus::InProgress,
            created_at_ms: chrono::Utc::now().timestamp_millis(),
        };
        self.spawn_download_worker(&item);
        self.data.downloads.insert(0, item);
        self.save();
        self.show_toast(format!("Downloading \"{title}\" to Downloads/Lumenfin…"));
    }

    pub(super) fn pick_preferred_subtitle(&self, subs: &[Subtitle]) -> Option<Subtitle> {
        if subs.is_empty() {
            return None;
        }
        let selected_lang = self
            .playback_state
            .tracks
            .iter()
            .find(|t| t.kind == "sub" && t.selected && !t.lang.trim().is_empty())
            .map(|t| t.lang.trim().to_ascii_lowercase());
        if let Some(lang) = selected_lang
            && let Some(found) = subs.iter().find(|s| {
                let sl = s.lang.trim().to_ascii_lowercase();
                sl == lang || sl.starts_with(&lang) || lang.starts_with(&sl)
            })
        {
            return Some(found.clone());
        }
        let pref = self.data.language.trim().to_ascii_lowercase();
        if !pref.is_empty()
            && let Some(found) = subs.iter().find(|s| {
                let sl = s.lang.trim().to_ascii_lowercase();
                sl == pref || sl.starts_with(&pref) || pref.starts_with(&sl)
            })
        {
            return Some(found.clone());
        }
        subs.first().cloned()
    }

    pub(super) fn enqueue_subtitle_download(
        &mut self,
        title: String,
        meta_id: String,
        meta_kind: String,
        poster: Option<String>,
        sub: Subtitle,
    ) {
        let dir = match downloads::downloads_dir() {
            Ok(d) => d,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let lang_suffix = if sub.lang.trim().is_empty() {
            "sub".to_owned()
        } else {
            sub.lang.trim().to_ascii_lowercase()
        };
        let stem = format!("{title} ({lang_suffix})");
        let ext =
            downloads::infer_extension(sub.url.as_str(), None, downloads::DownloadKind::Subtitle);
        let dest = downloads::unique_destination(&dir, &stem, ext);
        let item = downloads::DownloadItem {
            id: self.next_download_id(),
            kind: downloads::DownloadKind::Subtitle,
            title: stem.clone(),
            meta_id,
            meta_kind,
            video_id: self
                .playing
                .as_ref()
                .map(|e| e.video_id.clone())
                .unwrap_or_default(),
            poster,
            source_url: sub.url.to_string(),
            headers: BTreeMap::new(),
            file_path: dest,
            bytes_downloaded: 0,
            total_bytes: None,
            status: downloads::DownloadStatus::InProgress,
            created_at_ms: chrono::Utc::now().timestamp_millis(),
        };
        self.spawn_download_worker(&item);
        self.data.downloads.insert(0, item);
        self.save();
        self.show_toast(format!("Downloading subtitle \"{stem}\"…"));
    }

    pub fn download_current_subtitles(&mut self) {
        let Some(entry) = self.playing.clone() else {
            self.show_toast("No active playback to download subtitles for.");
            return;
        };
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let mut candidates = self.playing_subtitles.clone();
        for sub in &self.screen.subtitles {
            if !candidates.iter().any(|s| s.url == sub.url) {
                candidates.push(sub.clone());
            }
        }
        if let Some(sub) = self.pick_preferred_subtitle(&candidates) {
            self.enqueue_subtitle_download(
                title,
                entry.meta.id.clone(),
                entry.meta.kind.clone(),
                entry.meta.poster,
                sub,
            );
            return;
        }
        let addons: Vec<Addon> = self
            .data
            .addons
            .iter()
            .filter(|a| a.supports("subtitles", &entry.meta.kind, &entry.video_id))
            .cloned()
            .collect();
        if addons.is_empty() {
            self.show_toast("No external subtitles available for this stream.");
            return;
        }
        self.show_toast("Fetching subtitles from add-ons…");
        let kind = entry.meta.kind.clone();
        let vid = entry.video_id.clone();
        let meta_id = entry.meta.id.clone();
        let poster = entry.meta.poster;
        self.task(move || {
            let mut found = Vec::new();
            for addon in addons {
                if let Ok(subs) = addon.subtitles(&kind, &vid) {
                    found.extend(subs);
                }
            }
            Message::SubtitleDownloadFetched(title, meta_id, kind, poster, found)
        });
    }

    pub fn cancel_download(&mut self, id: &str) {
        if let Some(flag) = self.download_cancels.get(id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn retry_download(&mut self, id: &str) {
        let Some(idx) = self.data.downloads.iter().position(|d| d.id == id) else {
            return;
        };
        if matches!(
            self.data.downloads[idx].status,
            downloads::DownloadStatus::InProgress
        ) {
            return;
        }
        self.data.downloads[idx].bytes_downloaded = 0;
        self.data.downloads[idx].status = downloads::DownloadStatus::InProgress;
        let item = self.data.downloads[idx].clone();
        self.spawn_download_worker(&item);
        self.save();
        self.show_toast(format!("Retrying \"{}\"…", item.title));
    }

    pub fn remove_download(&mut self, id: &str, delete_file: bool) {
        if self.download_cancels.contains_key(id) {
            self.cancel_download(id);
            return;
        }
        if let Some(pos) = self.data.downloads.iter().position(|d| d.id == id) {
            if delete_file
                && let Err(error) = downloads::delete_file(&self.data.downloads[pos].file_path)
            {
                self.show_toast(format!("Could not delete downloaded file: {error}"));
                return;
            }
            self.data.downloads.remove(pos);
            self.save();
            self.show_toast(if delete_file {
                "Deleted downloaded file."
            } else {
                "Removed from Downloads."
            });
        }
    }

    pub fn play_downloaded_item(&mut self, id: &str) {
        let Some(item) = self.data.downloads.iter().find(|d| d.id == id).cloned() else {
            return;
        };
        if !item.file_path.is_file() {
            self.show_toast("Downloaded file is no longer on disk.");
            return;
        }
        let Ok(url) = url::Url::from_file_path(&item.file_path) else {
            self.show_toast("Could not build local playback URL.");
            return;
        };
        let meta = Meta {
            id: url.to_string(),
            kind: "local".into(),
            name: item.title.clone(),
            poster: item.poster.clone(),
            local: Some(item.file_path.clone()),
            ..Default::default()
        };
        self.screen.title = Some(Arc::new(meta));
        self.screen.video = url.to_string();
        self.screen.subtitles.clear();
        self.play(Stream {
            binge_group: None,
            name: "Downloaded".into(),
            description: item.file_path.display().to_string(),
            label: item.title,
            source: addon::StreamSource::Direct(url),
            informational: false,
            headers: BTreeMap::new(),
            subtitles: vec![],
        });
    }

    pub fn reveal_download(&mut self, id: &str) {
        let Some(item) = self.data.downloads.iter().find(|d| d.id == id) else {
            return;
        };
        if let Err(err) = downloads::reveal_in_file_manager(&item.file_path) {
            self.show_toast(err);
        }
    }
}
