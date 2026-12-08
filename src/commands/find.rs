//! `figure find <text>`: where a text occurs in the source (an identifier, a string literal,
//! a doc comment, a call into a dependency, a macro argument), each hit answered with the
//! item around it and that item's `file:start-end`.
//!
//! The text is matched as written; all lowercase matches any case. Hits are grouped by file
//! and stop at [`MAX_HITS`], with the count of the rest.

use std::fs;

use crate::index::Index;
use crate::model::{FileIndex, ItemKind};
use crate::render::{Out, count};

/// At most this many hits are listed.
pub const MAX_HITS: usize = 100;

/// Lists the lines of `indexes`' files that contain `text`.
pub fn run(indexes: &[&Index], text: &str) -> String {
    let ignore_case = !text.chars().any(char::is_uppercase);
    let needle = if ignore_case {
        text.to_lowercase()
    } else {
        text.to_string()
    };
    let mut out = Out::default();
    let mut body = Vec::new();
    let (mut hits, mut files) = (0, 0);
    for index in indexes {
        for file in &index.files {
            let Ok(source) = fs::read_to_string(index.project.root.join(&file.path)) else {
                continue;
            };
            let mut here = Vec::new();
            for (n, line) in source.lines().enumerate() {
                let hay = if ignore_case {
                    line.to_lowercase()
                } else {
                    line.to_string()
                };
                if hay.contains(&needle) {
                    here.push((n + 1, line.trim()));
                }
            }
            if here.is_empty() {
                continue;
            }
            files += 1;
            for (line, code) in here {
                hits += 1;
                if hits > MAX_HITS {
                    continue;
                }
                if body
                    .last()
                    .is_none_or(|(f, _): &(String, _)| *f != index.shown(&file.path))
                {
                    body.push((index.shown(&file.path), Vec::new()));
                }
                let at = enclosing(index, file, line);
                if let Some((_, rows)) = body.last_mut() {
                    rows.push(format!("  {line:>5}  {at}   {}", clip(code)));
                }
            }
        }
    }
    if hits == 0 {
        out.line(format!("no source line contains {text}"));
        return out.finish();
    }
    out.line(format!(
        "{} in {} (line  item start-end   text)",
        count(hits, "hit"),
        count(files, "file")
    ));
    for (file, rows) in body {
        out.line(file);
        for r in rows {
            out.line(r);
        }
    }
    if hits > MAX_HITS {
        out.line(format!(
            "{} more: use longer text, or figure map <path> to narrow down",
            hits - MAX_HITS
        ));
    }
    out.finish()
}

/// `fn Editor::commit 120-180` for the innermost item around `line`; `(module)` outside any.
fn enclosing(index: &Index, file: &FileIndex, line: usize) -> String {
    file.items
        .iter()
        .filter(|i| i.kind != ItemKind::Use && i.start_line <= line && line <= i.end_line)
        .min_by_key(|i| i.end_line - i.start_line)
        .map_or("(module)".to_string(), |i| {
            format!(
                "{} {} {}-{}",
                i.kind.keyword(),
                index.qualified(i),
                i.start_line,
                i.end_line
            )
        })
}

/// A source line cut to 100 characters.
fn clip(code: &str) -> String {
    if code.chars().count() <= 100 {
        code.to_string()
    } else {
        format!("{}…", code.chars().take(99).collect::<String>())
    }
}
