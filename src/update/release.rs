//! Releases on GitHub: version numbers, the latest tag, and downloads, all through `curl`.

use std::fmt;
use std::path::Path;
use std::process::Command;

/// This binary's version, from `Cargo.toml`.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// The repository releases are published in.
pub const REPO: &str = "rafalfigura/figure";

/// A `major.minor.patch` release version; compares numerically.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(u64, u64, u64);

impl Version {
    /// Reads `1.2.3` or `v1.2.3`; a pre-release or build suffix on the patch is ignored.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim().trim_start_matches('v');
        let mut parts = text.splitn(3, '.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        };
        Some(Version(next()?, next()?, next()?))
    }

    /// This binary's version.
    pub fn current() -> Version {
        Version::parse(CURRENT).expect("CARGO_PKG_VERSION is major.minor.patch")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The tag of the latest published release, e.g. `v0.5.0`.
pub fn latest_tag() -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = curl(&[
        "-H",
        "Accept: application/vnd.github+json",
        "--max-time",
        "10",
        &url,
    ])?;
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("reading {url}: {e}"))?;
    json["tag_name"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{url} names no tag_name"))
}

/// Downloads release asset `name` of `tag` to `to`.
pub fn download(tag: &str, name: &str, to: &Path) -> Result<(), String> {
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{name}");
    let to = to.to_str().ok_or("temporary path is not UTF-8")?;
    curl(&["--max-time", "300", "-o", to, &url]).map(drop)
}

/// Runs `curl -fsSL` with `args` and returns what it printed.
fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("curl")
        .arg("-fsSL")
        .args(args)
        .output()
        .map_err(|e| format!("figure update needs curl on PATH: {e}"))?;
    if !out.status.success() {
        let url = args.last().copied().unwrap_or_default();
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("curl {url}: {}", why.trim()));
    }
    Ok(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::Version;

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(Version::parse("v0.10.0"), Some(Version(0, 10, 0)));
        assert!(Version::parse("0.10.0") > Version::parse("0.9.7"));
        assert_eq!(Version::parse("1.2.3-rc.1"), Some(Version(1, 2, 3)));
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("latest"), None);
    }
}
