//! The guard: turns an agent's raw reads of indexed source into the figure call or line
//! range that answers the same question.
//!
//! It judges one `PreToolUse` call of Claude Code's `Read`, `Grep` or `Bash` tool and blocks:
//! - a `Read` of a whole indexed file longer than [`WHOLE_FILE_LINES`], listing each item's
//!   lines so the agent can read just one;
//! - `cat`, `head`, `tail`, `less`, `nl` and `bat` of such a file, and `sed -n` of any indexed
//!   file, translated into the Read that does the same;
//! - a `Grep` or `grep`/`rg` over the crate's source whose pattern is only symbols figure
//!   knows, pointing at `figure show` (who uses and calls it) or `figure deps --reverse`.
//!   Case-insensitive searches are text searches and pass.
//!
//! Each path finds its own package (the nearest manifest above it), so the guard works from
//! a workspace root as from inside a crate; a search above the packages covers every
//! workspace member below it. Commands in replies name paths as seen from the agent's `cwd`.
//!
//! # Invariants
//! - Anything else passes, and so does everything when no crate is found or parsing fails:
//!   the guard only blocks what it can answer better.
//! - A `Read` with `offset` or `limit` always passes; it is the way to the code.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::pattern::symbol_search;
use super::reply::{range, whole_file};
use super::shell::{self, Simple};
use crate::index::Index;
use crate::model::FileIndex;
use crate::{lang, project, workspace};

/// Whole-file reads of indexed files up to this many lines pass.
pub const WHOLE_FILE_LINES: usize = 100;

const PAGERS: [&str; 8] = ["cat", "head", "tail", "less", "more", "nl", "bat", "view"];
const GREPS: [&str; 6] = ["grep", "egrep", "fgrep", "rg", "ag", "ack"];
const GREP_VALUES: [&str; 14] = [
    "-A",
    "-B",
    "-C",
    "-m",
    "-f",
    "-g",
    "-t",
    "-T",
    "-M",
    "-j",
    "--glob",
    "--type",
    "--include",
    "--exclude",
];

/// Why a `PreToolUse` call is blocked, or `None` to let it run.
pub fn judge(input: &Value) -> Option<String> {
    let tool = input["tool_name"].as_str()?;
    let args = &input["tool_input"];
    let cwd = input["cwd"]
        .as_str()
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())?
        .canonicalize()
        .ok()?;
    let relevant = match tool {
        "Read" => {
            lang::is_source_file(args["file_path"].as_str()?)
                && args["offset"].is_null()
                && args["limit"].is_null()
        }
        "Grep" => true,
        "Bash" => shell::commands(args["command"].as_str()?).iter().any(|c| {
            let names_rs = c.args.iter().any(|a| lang::is_source_file(a));
            (PAGERS.contains(&c.program.as_str()) || c.program == "sed") && names_rs
                || GREPS.contains(&c.program.as_str()) && !c.piped
        }),
        _ => false,
    };
    if !relevant {
        return None;
    }
    let mut at = Place {
        cwd,
        loaded: Vec::new(),
    };
    match tool {
        "Read" => {
            let (index, file) = at.file(args["file_path"].as_str()?)?;
            (file.lines > WHOLE_FILE_LINES).then(|| whole_file(index, file, "Read"))
        }
        "Grep" => {
            let path = args["path"].as_str().unwrap_or(".");
            let found = at.covering(path);
            let indexes: Vec<&Index> = found.iter().map(|&n| &at.loaded[n]).collect();
            let other_language = indexes.first().is_some_and(|i| {
                args["glob"].as_str().is_some_and(|g| !names_language(i, g))
                    || args["type"]
                        .as_str()
                        .is_some_and(|t| !i.adapter().grep_types().contains(&t))
            });
            (!other_language && !indexes.is_empty())
                .then(|| symbol_search(&indexes, args["pattern"].as_str()?, "Grep"))?
        }
        _ => shell::commands(args["command"].as_str()?)
            .iter()
            .find_map(|c| bash(&mut at, c)),
    }
}

/// Where the agent stands, and the packages its paths lie in, indexed as they come up.
struct Place {
    cwd: PathBuf,
    loaded: Vec<Index>,
}

impl Place {
    /// `arg` made absolute against the agent's directory, `.` and `..` removed.
    fn abs(&self, arg: &str) -> PathBuf {
        let mut abs = PathBuf::new();
        for c in self.cwd.join(arg).components() {
            match c {
                Component::CurDir => {}
                Component::ParentDir => {
                    abs.pop();
                }
                c => abs.push(c),
            }
        }
        abs
    }

    /// Positions in `loaded` of the packages `dirs`, indexing those not seen yet.
    fn load(&mut self, dirs: Vec<PathBuf>) -> Vec<usize> {
        dirs.into_iter()
            .filter_map(|dir| {
                if let Some(n) = self.loaded.iter().position(|i| i.project.root == dir) {
                    return Some(n);
                }
                let mut index = Index::build(project::load(&dir).ok()?).ok()?;
                index.see_from(&self.cwd);
                self.loaded.push(index);
                Some(self.loaded.len() - 1)
            })
            .collect()
    }

    /// The indexed file `arg` names, found from its own location, not the agent's.
    fn file(&mut self, arg: &str) -> Option<(&Index, &FileIndex)> {
        let abs = self.abs(arg);
        let dir = workspace::locate(abs.parent()?).package?;
        let n = *self.load(vec![dir]).first()?;
        let index = &self.loaded[n];
        let rel = abs.strip_prefix(&index.project.root).ok()?;
        Some((index, index.files.iter().find(|f| f.path == rel)?))
    }

    /// The packages with indexed files at or below `arg`: the package around it, or every
    /// workspace member below it when `arg` is above the packages.
    fn covering(&mut self, arg: &str) -> Vec<usize> {
        let abs = self.abs(arg);
        let found = workspace::locate(&abs);
        let dirs = match (found.package, found.workspace) {
            (Some(p), _) => vec![p],
            (None, Some(ws)) => ws
                .members
                .into_iter()
                .filter(|m| m.starts_with(&abs))
                .collect(),
            (None, None) => Vec::new(),
        };
        let loaded = self.load(dirs);
        loaded
            .into_iter()
            .filter(|&n| {
                let index = &self.loaded[n];
                let rel = abs
                    .strip_prefix(&index.project.root)
                    .unwrap_or(Path::new(""));
                index.files.iter().any(|f| f.path.starts_with(rel))
            })
            .collect()
    }
}

/// True when a glob or option value names files of `index`'s language.
fn names_language(index: &Index, glob: &str) -> bool {
    index
        .adapter()
        .extensions()
        .iter()
        .any(|e| glob.contains(e))
}

/// The verdict on one simple shell command.
fn bash(at: &mut Place, cmd: &Simple) -> Option<String> {
    let program = cmd.program.as_str();
    if PAGERS.contains(&program) {
        return cmd
            .args
            .iter()
            .filter(|a| !a.starts_with('-'))
            .find_map(|a| {
                let (index, file) = at.file(a)?;
                (file.lines > WHOLE_FILE_LINES).then(|| whole_file(index, file, program))
            });
    }
    if program == "sed" {
        if !cmd.args.iter().any(|a| a == "-n") || cmd.args.iter().any(|a| a.starts_with("-i")) {
            return None;
        }
        let (from, to) = cmd.args.iter().find_map(|a| sed_range(a))?;
        let arg = cmd
            .args
            .iter()
            .filter(|a| !a.starts_with('-'))
            .find(|a| at.file(a).is_some())?;
        let (index, file) = at.file(arg)?;
        return Some(range(index, file, from, to.min(file.lines)));
    }
    if GREPS.contains(&program) {
        let short = |c: char| {
            cmd.args
                .iter()
                .any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(c))
        };
        if short('i') || cmd.args.iter().any(|a| a == "--ignore-case") {
            return None; // case-insensitive: a text search, not a symbol lookup
        }
        let (pattern, paths) = shell::pattern_and_paths(&cmd.args, &GREP_VALUES);
        let recursive = !program.ends_with("grep")
            || short('r')
            || short('R')
            || cmd.args.iter().any(|a| a == "--recursive");
        let found: Vec<usize> = if paths.is_empty() {
            if recursive && !cmd.piped {
                at.covering(".")
            } else {
                Vec::new()
            }
        } else {
            let mut all: Vec<usize> = paths.iter().flat_map(|p| at.covering(p)).collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let indexes: Vec<&Index> = found.iter().map(|&n| &at.loaded[n]).collect();
        let own_language = indexes.first().is_some_and(|i| {
            !cmd.args.iter().any(|a| {
                (a.starts_with("--include") || a.starts_with("--glob") || a.starts_with("-g"))
                    && !names_language(i, a)
            })
        });
        return own_language.then(|| symbol_search(&indexes, &pattern?, program))?;
    }
    None
}

/// `40,80p` -> (40, 80); `12p` -> (12, 12).
fn sed_range(script: &str) -> Option<(usize, usize)> {
    let body = script.strip_suffix('p')?;
    let (a, b) = body.split_once(',').unwrap_or((body, body));
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}
