//! Installing a release over the running binary: download the archive for this platform,
//! check its sha256, unpack it with `tar`, and swap the new binary in.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use super::release::{REPO, download};

/// The release target this binary was built for, as release archives name it.
fn target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

/// Installs release `tag` in place of the running binary; returns the binary's path.
pub fn install(tag: &str) -> Result<PathBuf, String> {
    let target = target().ok_or_else(|| {
        format!("no prebuilt binary for this platform; use: cargo install --git https://github.com/{REPO}")
    })?;
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| format!("cannot find the running binary: {e}"))?;
    let tmp = std::env::temp_dir().join(format!("figure-update-{}", std::process::id()));
    fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let result = fetch_and_swap(tag, target, &exe, &tmp);
    let _ = fs::remove_dir_all(&tmp);
    result.map(|()| exe)
}

fn fetch_and_swap(tag: &str, target: &str, exe: &Path, tmp: &Path) -> Result<(), String> {
    let windows = cfg!(windows);
    let name = format!("figure-{target}");
    let archive = format!("{name}.{}", if windows { "zip" } else { "tar.gz" });
    eprintln!("figure: downloading {archive} ({tag})");
    download(tag, &archive, &tmp.join(&archive))?;
    let sum_file = format!("{archive}.sha256");
    download(tag, &sum_file, &tmp.join(&sum_file))?;
    verify(&tmp.join(&archive), &tmp.join(&sum_file))?;

    let status = Command::new("tar")
        .arg(if windows { "-xf" } else { "-xzf" })
        .arg(&archive)
        .current_dir(tmp)
        .status()
        .map_err(|e| format!("figure update needs tar on PATH: {e}"))?;
    if !status.success() {
        return Err(format!("tar could not unpack {archive}"));
    }
    let binary = format!("figure{}", std::env::consts::EXE_SUFFIX);
    swap(&tmp.join(&name).join(binary), exe)
}

/// Checks `archive` against the first word of the `.sha256` file next to it.
fn verify(archive: &Path, sum_file: &Path) -> Result<(), String> {
    let bytes = fs::read(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let actual: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let listed =
        fs::read_to_string(sum_file).map_err(|e| format!("{}: {e}", sum_file.display()))?;
    let expected = listed.split_whitespace().next().unwrap_or_default();
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err(format!(
            "sha256 mismatch for {}: expected {expected}, got {actual}",
            archive.display()
        ));
    }
    Ok(())
}

/// Puts `new` where `exe` is: copied next to it first, so the final rename stays on one
/// filesystem. Windows cannot replace a running binary, so the old one is moved aside first.
fn swap(new: &Path, exe: &Path) -> Result<(), String> {
    let denied = |e: std::io::Error| {
        format!(
            "cannot replace {}: {e} (rerun with permission to write there)",
            exe.display()
        )
    };
    let staged = exe.with_extension("new");
    fs::copy(new, &staged).map_err(denied)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(denied)?;
    }
    if cfg!(windows) {
        let old = exe.with_extension("old");
        let _ = fs::remove_file(&old);
        fs::rename(exe, &old).map_err(denied)?;
    }
    fs::rename(&staged, exe).map_err(denied)
}
