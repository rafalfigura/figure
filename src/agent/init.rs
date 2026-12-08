//! `figure init claude`: wires figure into the repository's `.claude/settings.json`, so the
//! repository does not depend on the plugin loading.
//!
//! It adds a `SessionStart` hook that installs figure when it is missing and puts
//! `~/.local/bin` on `PATH`, the `PreToolUse` guard and the `Stop` check. Entries already
//! there are kept; running it twice changes nothing.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

/// An agent whose settings `figure init` writes.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub enum Agent {
    /// Claude Code: `.claude/settings.json`.
    Claude,
}

/// Prepended to hook commands: `install.sh` installs to `~/.local/bin`, which fresh
/// containers do not have on `PATH`.
const PATH_PREFIX: &str = "PATH=\"$HOME/.local/bin:$PATH\"";

/// Installs figure in a new session when it is missing, and keeps `~/.local/bin` on `PATH`
/// for the session's commands through `CLAUDE_ENV_FILE`.
const INSTALL: &str = "command -v figure >/dev/null 2>&1 || [ -x \"$HOME/.local/bin/figure\" ] \
|| curl -fsSL https://raw.githubusercontent.com/rafalfigura/figure/main/install.sh | sh; \
[ -n \"$CLAUDE_ENV_FILE\" ] && echo 'export PATH=\"$HOME/.local/bin:$PATH\"' >> \"$CLAUDE_ENV_FILE\"; true";

/// Writes the settings for `agent` in the current directory and says what changed.
pub fn run(agent: Agent) -> Result<String, String> {
    match agent {
        Agent::Claude => claude(Path::new(".claude/settings.json")),
    }
}

fn claude(path: &Path) -> Result<String, String> {
    let mut settings: Value = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("cannot parse {}: {e}", path.display()))?,
        Err(_) => json!({}),
    };
    if !settings.is_object() {
        return Err(format!("{} is not a JSON object", path.display()));
    }
    let entries = [
        ("SessionStart", None, INSTALL.to_string(), 120),
        (
            "PreToolUse",
            Some("Read|Grep|Bash"),
            format!("{PATH_PREFIX} figure hook guard"),
            10,
        ),
        ("Stop", None, format!("{PATH_PREFIX} figure hook stop"), 30),
    ];
    let mut added = Vec::new();
    for (event, matcher, command, timeout) in entries {
        let list = settings["hooks"][event]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let marker = if event == "SessionStart" {
            "install.sh"
        } else {
            command.rsplit("figure ").next().unwrap_or(&command)
        };
        let present = list
            .iter()
            .flat_map(|e| e["hooks"].as_array().into_iter().flatten())
            .any(|h| {
                h["command"]
                    .as_str()
                    .is_some_and(|c| c.contains("figure") && c.contains(marker))
            });
        if present {
            continue;
        }
        let mut entry =
            json!({ "hooks": [{ "type": "command", "command": command, "timeout": timeout }] });
        if let Some(m) = matcher {
            entry["matcher"] = json!(m);
        }
        let mut list = list;
        list.push(entry);
        settings["hooks"][event] = Value::Array(list);
        added.push(event);
    }
    if added.is_empty() {
        return Ok(format!(
            "{} already runs figure; nothing changed\n",
            path.display()
        ));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(path, text + "\n").map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(format!(
        "{}: added {} hooks\nFor the MCP tools too: claude mcp add --scope project figure -- figure mcp\n",
        path.display(),
        added.join(", ")
    ))
}
