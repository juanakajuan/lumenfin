use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

pub const ART_DISK_CACHE_MAX_BYTES: u64 = 200 * 1024 * 1024;
const ART_DISK_CACHE_PRUNE_BYTE_INTERVAL: u64 = 16 * 1024 * 1024;
const ART_DISK_CACHE_PRUNE_WRITE_INTERVAL: u64 = 64;
const ART_DISK_CACHE_MAX_FILE_BYTES: u64 = 8_000_000;
const ART_DISK_CACHE_TOUCH_INTERVAL: Duration = Duration::from_secs(300);
const ART_DISK_CACHE_STALE_TMP_AGE: Duration = Duration::from_secs(300);

pub fn default_art_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lumenfin")
        .join("art-cache")
}

pub struct ArtDiskCache {
    dir: PathBuf,
    max_bytes: u64,
    tmp_seq: AtomicU64,
    writes_since_prune: AtomicU64,
    bytes_since_prune: AtomicU64,
    initial_prune_done: AtomicBool,
    prune_lock: Mutex<()>,
}

impl ArtDiskCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            dir,
            max_bytes,
            tmp_seq: AtomicU64::new(0),
            writes_since_prune: AtomicU64::new(0),
            bytes_since_prune: AtomicU64::new(0),
            initial_prune_done: AtomicBool::new(false),
            prune_lock: Mutex::new(()),
        }
    }

    pub fn default_cache() -> Self {
        Self::new(default_art_cache_dir(), ART_DISK_CACHE_MAX_BYTES)
    }

    pub fn entry_path(&self, tier_tag: &str, url: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(tier_tag.as_bytes());
        hasher.update([0u8]);
        hasher.update(url.as_bytes());
        let digest = hex::encode(hasher.finalize());
        self.dir.join(format!("{digest}.img"))
    }

    pub fn read(&self, tier_tag: &str, url: &str) -> Option<Vec<u8>> {
        let path = self.entry_path(tier_tag, url);
        let file = File::open(&path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        let len = meta.len();
        if len == 0 || len > ART_DISK_CACHE_MAX_FILE_BYTES {
            let _ = fs::remove_file(&path);
            return None;
        }
        let Ok(bytes) = crate::http::read_bounded_bytes(file, ART_DISK_CACHE_MAX_FILE_BYTES) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        if bytes.is_empty() {
            let _ = fs::remove_file(&path);
            return None;
        }
        if let Ok(modified) = meta.modified()
            && modified
                .elapsed()
                .is_ok_and(|age| age >= ART_DISK_CACHE_TOUCH_INTERVAL)
            && let Ok(writable) = OpenOptions::new().write(true).open(&path)
        {
            let _ = writable.set_modified(SystemTime::now());
        }
        Some(bytes)
    }

    pub fn remove(&self, tier_tag: &str, url: &str) {
        let _ = fs::remove_file(self.entry_path(tier_tag, url));
    }

    pub fn write(&self, tier_tag: &str, url: &str, bytes: &[u8]) {
        let len = bytes.len() as u64;
        if len == 0 || len > self.max_bytes.min(ART_DISK_CACHE_MAX_FILE_BYTES) {
            return;
        }
        if fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let seq = self.tmp_seq.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self.dir.join(format!(".tmp-{}-{seq}", std::process::id()));
        let write_ok = File::create(&tmp_path)
            .and_then(|mut f| f.write_all(bytes))
            .is_ok();
        if !write_ok {
            let _ = fs::remove_file(&tmp_path);
            return;
        }
        let final_path = self.entry_path(tier_tag, url);
        if fs::rename(&tmp_path, &final_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
            return;
        }
        let writes = self.writes_since_prune.fetch_add(1, Ordering::Relaxed) + 1;
        let written_bytes = self.bytes_since_prune.fetch_add(len, Ordering::Relaxed) + len;
        if !self.initial_prune_done.load(Ordering::Relaxed)
            || writes >= ART_DISK_CACHE_PRUNE_WRITE_INTERVAL
            || written_bytes >= ART_DISK_CACHE_PRUNE_BYTE_INTERVAL
        {
            self.maybe_prune();
        }
    }

    fn maybe_prune(&self) {
        let Ok(_guard) = self.prune_lock.try_lock() else {
            return;
        };
        self.prune_locked();
    }

    #[cfg(test)]
    pub fn prune_now(&self) {
        let Ok(_guard) = self.prune_lock.lock() else {
            return;
        };
        self.prune_locked();
    }

    fn prune_locked(&self) {
        self.initial_prune_done.store(true, Ordering::Relaxed);
        self.writes_since_prune.store(0, Ordering::Relaxed);
        self.bytes_since_prune.store(0, Ordering::Relaxed);
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0u64;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if name_str.starts_with(".tmp-") {
                if modified
                    .elapsed()
                    .is_ok_and(|age| age >= ART_DISK_CACHE_STALE_TMP_AGE)
                {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            if !name_str.ends_with(".img") {
                continue;
            }
            let len = meta.len();
            total_bytes = total_bytes.saturating_add(len);
            files.push((path, len, modified));
        }
        if total_bytes <= self.max_bytes {
            return;
        }
        let target_bytes = self.max_bytes.saturating_mul(85) / 100;
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in files {
            if total_bytes <= target_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }

    #[cfg(test)]
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn disk_cache_roundtrip_is_atomic_and_separates_tiers() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = ArtDiskCache::new(tmp.path().to_path_buf(), 1024 * 1024);
        let url = "https://images.example/poster.jpg";
        assert_eq!(cache.read("poster-360x540", url), None);

        cache.write("poster-360x540", url, b"poster-bytes");
        cache.write("backdrop-1408x792", url, b"backdrop-bytes");

        assert_eq!(
            cache.read("poster-360x540", url).as_deref(),
            Some(&b"poster-bytes"[..])
        );
        assert_eq!(
            cache.read("backdrop-1408x792", url).as_deref(),
            Some(&b"backdrop-bytes"[..])
        );
        let leftover_tmps = fs::read_dir(cache.dir())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-"))
            .count();
        assert_eq!(leftover_tmps, 0);
    }

    #[test]
    fn disk_cache_prunes_oldest_files_to_stay_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = ArtDiskCache::new(tmp.path().to_path_buf(), 1000);
        let payload = vec![7u8; 300];
        for i in 0..5u64 {
            let url = format!("https://images.example/{i}.jpg");
            cache.write("poster-360x540", &url, &payload);
            let path = cache.entry_path("poster-360x540", &url);
            let file = OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + i * 10))
                .unwrap();
        }
        cache.prune_now();

        assert_eq!(
            cache.read("poster-360x540", "https://images.example/0.jpg"),
            None
        );
        assert_eq!(
            cache.read("poster-360x540", "https://images.example/1.jpg"),
            None
        );
        assert_eq!(
            cache.read("poster-360x540", "https://images.example/2.jpg"),
            None
        );
        assert!(
            cache
                .read("poster-360x540", "https://images.example/3.jpg")
                .is_some()
        );
        assert!(
            cache
                .read("poster-360x540", "https://images.example/4.jpg")
                .is_some()
        );
    }

    #[test]
    fn disk_cache_removes_empty_or_oversized_corrupt_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = ArtDiskCache::new(tmp.path().to_path_buf(), 1024 * 1024);
        let url = "https://images.example/corrupt.jpg";
        let path = cache.entry_path("poster-360x540", url);
        File::create(&path).unwrap();
        assert!(path.exists());
        assert_eq!(cache.read("poster-360x540", url), None);
        assert!(!path.exists());
    }
}
