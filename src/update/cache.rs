//! The update check's state between runs: when it last asked GitHub, what it heard, and when
//! it last told the user. One small text file in the user's cache directory.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the cache file holds. Times are seconds since the Unix epoch.
#[derive(Default, Debug, PartialEq)]
pub struct Cache {
    /// When a refresh was last started.
    pub checked: u64,
    /// The latest release tag heard of, if any.
    pub latest: Option<String>,
    /// When the update notice was last printed.
    pub notified: u64,
}

impl Cache {
    /// Reads the cache file; `None` when there is none or no cache directory.
    pub fn load() -> Option<Cache> {
        Some(Cache::parse(&fs::read_to_string(path()?).ok()?))
    }

    /// Writes the cache file, creating its directory; failures are ignored.
    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(path, self.render());
    }

    fn parse(text: &str) -> Cache {
        let mut cache = Cache::default();
        for line in text.lines() {
            match line.split_once(' ') {
                Some(("checked", v)) => cache.checked = v.parse().unwrap_or(0),
                Some(("latest", v)) => cache.latest = Some(v.to_string()),
                Some(("notified", v)) => cache.notified = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        cache
    }

    fn render(&self) -> String {
        let mut text = format!("checked {}\n", self.checked);
        if let Some(latest) = &self.latest {
            text.push_str(&format!("latest {latest}\n"));
        }
        text.push_str(&format!("notified {}\n", self.notified));
        text
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `$XDG_CACHE_HOME/figure/update`, else `~/.cache/figure/update`, else (Windows)
/// `%LOCALAPPDATA%\figure\update`.
fn path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let dir = var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .or_else(|| var("LOCALAPPDATA").map(PathBuf::from))?;
    Some(dir.join("figure").join("update"))
}

#[cfg(test)]
mod tests {
    use super::Cache;

    #[test]
    fn round_trips() {
        let cache = Cache {
            checked: 10,
            latest: Some("v1.2.3".into()),
            notified: 5,
        };
        assert_eq!(Cache::parse(&cache.render()), cache);
        assert_eq!(Cache::parse("junk"), Cache::default());
    }
}
