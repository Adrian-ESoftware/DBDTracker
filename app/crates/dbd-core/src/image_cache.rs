use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

const MAX_CACHE_BYTES: u64 = 100 * 1024 * 1024; // 100 MB LRU cap

#[derive(Clone)]
pub struct ImageCache {
    dir: PathBuf,
    client: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<String>>>,
}

impl ImageCache {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self {
            dir,
            client,
            in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn key_for_url(url: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let hex_hash = hex::encode(hasher.finalize());
        let ext = if url.to_ascii_lowercase().ends_with(".webp") {
            "webp"
        } else if url.to_ascii_lowercase().ends_with(".jpg")
            || url.to_ascii_lowercase().ends_with(".jpeg")
        {
            "jpg"
        } else {
            "png"
        };
        format!("{hex_hash}.{ext}")
    }

    pub fn cached_path(&self, url: &str) -> Option<PathBuf> {
        let path = self.dir.join(Self::key_for_url(url));
        if path.exists() {
            Some(path)
        } else {
            None
        }
    }

    pub async fn get_or_fetch(&self, url: &str) -> anyhow::Result<PathBuf> {
        if !url.starts_with("https://assets.live.bhvraccount.com/")
            && !url.starts_with("https://dbd.tricky.lol/")
        {
            anyhow::bail!("URL fora da whitelist de assets");
        }

        let target = self.dir.join(Self::key_for_url(url));
        if target.exists() {
            return Ok(target);
        }

        {
            let mut lock = self.in_flight.lock().await;
            if lock.contains(url) {
                drop(lock);
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                if target.exists() {
                    return Ok(target);
                }
            } else {
                lock.insert(url.to_string());
            }
        }

        let res = self.fetch_and_store(url, &target).await;
        {
            let mut lock = self.in_flight.lock().await;
            lock.remove(url);
        }
        res?;
        Ok(target)
    }

    async fn fetch_and_store(&self, url: &str, target: &Path) -> anyhow::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let resp = self.client.get(url).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("HTTP {}", resp.status());
        }
        let bytes = resp.bytes().await?;
        let tmp = target.with_extension("part");
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, target)?;
        enforce_lru_limit(&self.dir, MAX_CACHE_BYTES);
        Ok(())
    }

    pub fn clear(&self) -> anyhow::Result<usize> {
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() && fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }
}

fn enforce_lru_limit(dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                total += len;
                files.push((entry.path(), len, mtime));
            }
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}
