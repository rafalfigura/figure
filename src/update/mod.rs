//! Release checks and self-update: figure tells when a newer release is out, and
//! `figure update` installs it over the running binary.
//!
//! The check never slows a command down: it reads a small cache file, and when that is over a
//! day old it starts `figure update --refresh` in the background, which asks GitHub for the
//! latest release and rewrites the cache for the next run.
//!
//! # Invariants
//! - The notice goes to stderr, at most once a day, and never from `hook`, `mcp` or `update`.
//! - `FIGURE_NO_UPDATE_CHECK` (or `CI`) set to anything turns the check off.
//! - Network and cache failures are silent: the command itself always runs.

mod cache;
mod install;
mod release;

use std::process::{Command, Stdio};

pub use release::{CURRENT, Version};

use cache::{Cache, now};

/// How long a cached answer, or a shown notice, holds before it is renewed.
const DAY: u64 = 24 * 60 * 60;

/// The line to print before a command when a newer release is out and was not shown in the
/// last day; also starts a background refresh when the cache is stale.
pub fn notice() -> Option<String> {
    if ["FIGURE_NO_UPDATE_CHECK", "CI"]
        .iter()
        .any(|v| std::env::var_os(v).is_some())
    {
        return None;
    }
    let mut cache = Cache::load().unwrap_or_default();
    let now = now();
    if now.saturating_sub(cache.checked) >= DAY {
        // Mark the attempt first, so concurrent runs start one refresh, not many.
        cache.checked = now;
        cache.save();
        refresh_in_background();
    }
    let latest = cache.latest.as_deref().and_then(Version::parse)?;
    if latest <= Version::current() || now.saturating_sub(cache.notified) < DAY {
        return None;
    }
    cache.notified = now;
    cache.save();
    Some(format!(
        "figure: {latest} is out (this is {CURRENT}); `figure update` installs it.\n"
    ))
}

/// Starts `figure update --refresh`, detached, with no input or output.
fn refresh_in_background() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = Command::new(exe)
        .args(["update", "--refresh"])
        .env("FIGURE_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Asks GitHub for the latest release and stores it in the cache. Run by the background
/// refresh; prints nothing.
pub fn refresh() {
    let mut cache = Cache::load().unwrap_or_default();
    cache.checked = now();
    if let Ok(tag) = release::latest_tag() {
        cache.latest = Some(tag);
    }
    cache.save();
}

/// `figure update [--check] [--force]`: installs the latest release over this binary, or with
/// `check` only says whether there is one.
pub fn run(check: bool, force: bool) -> Result<String, String> {
    let tag = release::latest_tag()?;
    let latest = Version::parse(&tag).ok_or(format!("unreadable release tag {tag:?}"))?;
    let mut cache = Cache::load().unwrap_or_default();
    cache.checked = now();
    cache.latest = Some(tag.clone());
    cache.save();
    let newer = latest > Version::current();
    if check {
        return Ok(if newer {
            format!("figure {latest} is out (this is {CURRENT}); `figure update` installs it.\n")
        } else {
            format!("figure {CURRENT} is up to date (latest release: {latest}).\n")
        });
    }
    if !newer && !force {
        return Ok(format!(
            "figure {CURRENT} is up to date (latest release: {latest}); --force reinstalls it.\n"
        ));
    }
    let path = install::install(&tag)?;
    Ok(format!(
        "figure: updated {CURRENT} -> {latest} at {}\n",
        path.display()
    ))
}
