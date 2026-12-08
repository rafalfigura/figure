//! What the guard says when it blocks a read: the Read that does the same, and the items
//! in the lines asked for, so the agent can read just one.

use crate::index::Index;
use crate::model::{FileIndex, Item, ItemKind};

/// At most this many lines list the items of a file in a guard reply.
const MAX_ITEM_LINES: usize = 30;

/// The reply to a whole-file read (`Read`, `cat`) of a long indexed file.
pub fn whole_file(index: &Index, file: &FileIndex, how: &str) -> String {
    let path = index.shown(&file.path);
    let mut msg = format!(
        "figure guard: `{how}` of all of {path} ({} lines). Read only the item you need.\n\
         `figure map {path}` says what each item is for, `figure show <item>` its contract \
         and its methods' lines.\n\
         Then Read its lines (offset = start, limit = end - start + 1):\n",
        file.lines
    );
    msg.push_str(&items_between(file, 1, file.lines, &path));
    msg.push_str("A Read with offset and limit always passes (e.g. of a whole file you are about to rewrite).\n");
    msg
}

/// The reply to `sed -n from,to p`: the equivalent Read and the items in those lines.
pub fn range(index: &Index, file: &FileIndex, from: usize, to: usize) -> String {
    let path = index.shown(&file.path);
    let mut msg = format!(
        "figure guard: read source with the Read tool: file_path {path}, offset {from}, limit {}.\n",
        to + 1 - from.min(to)
    );
    let items = items_between(file, from, to, &path);
    if !items.is_empty() {
        msg.push_str("Items in those lines (`figure show <item>` gives the contract, which may be enough):\n");
        msg.push_str(&items);
    }
    msg
}

/// `  fn Harm::new 13-16` for every item overlapping lines `from..=to`. Methods collapse
/// under their type (`impl Harm: 12 methods 40-300`) when a range holds more than
/// [`MAX_ITEM_LINES`] items, and the list stops there with how to see the rest.
fn items_between(file: &FileIndex, from: usize, to: usize, path: &str) -> String {
    let mut items: Vec<_> = file
        .items
        .iter()
        .filter(|i| !i.test_only && i.kind != ItemKind::Use)
        .filter(|i| i.start_line <= to && i.end_line >= from)
        .collect();
    items.sort_by_key(|i| i.start_line);
    let line = |i: &Item| {
        format!(
            "  {} {} {}-{}\n",
            i.kind.keyword(),
            i.qualified_name(),
            i.start_line,
            i.end_line
        )
    };
    if items.len() <= MAX_ITEM_LINES {
        return items.iter().map(|i| line(i)).collect();
    }
    // Rows in line order; an owner's methods collapse into one row where the first is.
    let mut rows: Vec<(Option<String>, usize, usize, usize, String)> = Vec::new();
    for i in &items {
        match &i.owner {
            None => rows.push((None, 0, 0, 0, line(i))),
            Some(owner) => match rows.iter_mut().find(|r| r.0.as_ref() == Some(owner)) {
                Some((_, n, _, end, _)) => {
                    *n += 1;
                    *end = (*end).max(i.end_line);
                }
                None => rows.push((
                    Some(owner.clone()),
                    1,
                    i.start_line,
                    i.end_line,
                    String::new(),
                )),
            },
        }
    }
    let mut rows: Vec<String> = rows
        .into_iter()
        .map(|(owner, n, start, end, text)| match owner {
            None => text,
            Some(owner) => format!(
                "  impl {owner}: {} {start}-{end} (figure show {owner} lists each)\n",
                crate::render::count(n, "method")
            ),
        })
        .collect();
    let more = rows.len().saturating_sub(MAX_ITEM_LINES);
    rows.truncate(MAX_ITEM_LINES);
    if more > 0 {
        rows.push(format!("  {more} more: figure map {path}\n"));
    }
    rows.concat()
}
