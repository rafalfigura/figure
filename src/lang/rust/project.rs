//! The Rust adapter's project: `Cargo.toml` and its dependency tables.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::project::{Config, Project};

/// True when `dir` holds a `Cargo.toml` with a `[package]` (a workspace root does not count).
pub fn detect(dir: &Path) -> bool {
    fs::read_to_string(dir.join("Cargo.toml"))
        .ok()
        .and_then(|s| s.parse::<toml::Table>().ok())
        .is_some_and(|t| t.contains_key("package"))
}

/// Reads the package name and dependencies; the bevy relation pack is on when bevy is one.
pub fn load(root: &Path, config: Config) -> Result<Project, String> {
    let manifest_path = root.join("Cargo.toml");
    let manifest: toml::Table = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("cannot read {}: {e}", manifest_path.display()))?
        .parse()
        .map_err(|e| format!("cannot parse {}: {e}", manifest_path.display()))?;
    let name = manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or("crate")
        .to_string();
    let mut project = Project::new(root, name, "rust", config);
    project.externals = dependency_names(&manifest);
    if project
        .externals
        .iter()
        .any(|d| d == "bevy" || d.starts_with("bevy_"))
    {
        project.packs.push("bevy");
    }
    Ok(project)
}

fn dependency_names(manifest: &toml::Table) -> BTreeSet<String> {
    const TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut tables: Vec<&toml::Table> = TABLES
        .iter()
        .filter_map(|t| manifest.get(*t).and_then(|v| v.as_table()))
        .collect();
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
        for target in targets.values().filter_map(|t| t.as_table()) {
            tables.extend(
                TABLES
                    .iter()
                    .filter_map(|t| target.get(*t).and_then(|v| v.as_table())),
            );
        }
    }
    tables
        .into_iter()
        .flat_map(|t| t.keys())
        .map(|k| k.replace('-', "_"))
        .collect()
}

/// Member package directories of the workspace whose `Cargo.toml` is in `dir`: `members`
/// globs (`crates/*`) expanded, `exclude` removed, the root itself when it is a package too.
pub fn workspace_members(dir: &Path) -> Option<Vec<PathBuf>> {
    let manifest: toml::Table = fs::read_to_string(dir.join("Cargo.toml"))
        .ok()?
        .parse()
        .ok()?;
    let workspace = manifest.get("workspace")?.as_table()?;
    let list = |key: &str| -> Vec<PathBuf> {
        workspace
            .get(key)
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .flat_map(|pattern| expand(dir, pattern))
            .collect()
    };
    let excluded = list("exclude");
    let mut members: Vec<PathBuf> = list("members")
        .into_iter()
        .filter(|m| !excluded.contains(m) && detect(m))
        .collect();
    if manifest.contains_key("package") {
        members.push(dir.to_path_buf());
    }
    members.sort();
    members.dedup();
    Some(members)
}

/// Directories below `dir` matching `pattern`, whose segments may hold `*` and `?`.
fn expand(dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![dir.to_path_buf()];
    for seg in pattern.split('/').filter(|s| !s.is_empty() && *s != ".") {
        found = found
            .into_iter()
            .flat_map(|base| {
                if !seg.contains(['*', '?']) {
                    return vec![base.join(seg)];
                }
                let mut hits: Vec<PathBuf> = fs::read_dir(&base)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| wildcard(seg, &e.file_name().to_string_lossy()))
                    .map(|e| e.path())
                    .collect();
                hits.sort();
                hits
            })
            .filter(|p| p.is_dir())
            .collect();
    }
    found
}

/// True when `name` matches `pattern` with `*` (any run) and `?` (one character).
fn wildcard(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let mut dp = vec![vec![false; n.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() {
        dp[i][0] = dp[i - 1][0] && p[i - 1] == '*';
        for j in 1..=n.len() {
            dp[i][j] = match p[i - 1] {
                '*' => dp[i - 1][j] || dp[i][j - 1],
                '?' => dp[i - 1][j - 1],
                c => dp[i - 1][j - 1] && c == n[j - 1],
            };
        }
    }
    dp[p.len()][n.len()]
}

#[cfg(test)]
mod tests {
    use super::wildcard;

    /// `*` matches any run of characters and `?` exactly one.
    #[test]
    fn wildcards() {
        assert!(wildcard("*", "structa-ui"));
        assert!(wildcard("structa-*", "structa-ui"));
        assert!(wildcard("a?c", "abc"));
        assert!(!wildcard("structa-*", "other"));
    }
}
