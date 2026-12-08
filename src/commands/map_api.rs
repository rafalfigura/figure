//! The PUBLIC API section of `figure map`, within the output's character budget.
//!
//! At crate level the section is one summary line unless `--only api` asks for it: a whole
//! crate's API is too long to read at once, and a module or file map lists it in full.

use crate::commands::map::Options;
use crate::docs;
use crate::index::{Index, slash};
use crate::model::{FileIndex, Item, ItemKind, Vis};
use crate::render::{Budget, Out, count, item_line};

/// Lists the API of `scope` (files down to `opts.depth` levels below it), or at crate level
/// without `--only api`, how much there is and how to see it.
pub fn section(
    index: &Index,
    scope: &[String],
    opts: &Options,
    budget: &mut Budget,
    out: &mut Out,
) {
    let crate_level = scope.is_empty();
    let min_vis = if opts.private {
        Vis::Private
    } else if crate_level {
        Vis::Pub
    } else {
        Vis::Restricted
    };
    let files: Vec<(&FileIndex, Vec<&Item>)> = index
        .files_in(scope)
        .filter(|(_, f)| f.module.len() <= scope.len() + opts.depth)
        .map(|(_, f)| (f, f.visible_items().filter(|i| i.vis >= min_vis).collect()))
        .collect();
    out.blank();
    if crate_level && !opts.only_api {
        let items: usize = files.iter().map(|(_, i)| i.len()).sum();
        let with = files.iter().filter(|(_, i)| !i.is_empty()).count();
        out.field(
            "PUBLIC API",
            format!(
                "{} in {}: figure map <module dir or file>, or figure map {} --only api",
                count(items, "item"),
                count(with, "file"),
                index.module_arg(scope)
            ),
        );
        return;
    }
    out.line("PUBLIC API");
    let mut test_only = Vec::new();
    let mut cut: Option<(usize, Vec<String>)> = None;
    for (file, items) in &files {
        test_only.extend(
            file.items
                .iter()
                .filter(|i| i.test_only && !i.hidden)
                .map(|i| {
                    format!(
                        "{} ({})",
                        i.name,
                        i.signature.trim_start_matches("use ").trim_end_matches(';')
                    )
                }),
        );
        if items.is_empty() {
            continue;
        }
        if let Some((left, files)) = &mut cut {
            *left += items.len();
            files.push(index.shown(&file.path));
            continue;
        }
        let rel = match index.module_dir(scope) {
            Some(dir) => file
                .path
                .strip_prefix(dir)
                .unwrap_or(&file.path)
                .to_path_buf(),
            None => file.path.file_name().map(Into::into).unwrap_or_default(),
        };
        let mut heading = Some(format!("## {}", slash(&rel)));
        for (n, item) in items.iter().enumerate() {
            let mut lines: Vec<String> = heading.take().into_iter().collect();
            lines.extend(item_lines(index, file, item, opts.fields));
            if budget.spend(&lines) {
                for l in lines {
                    out.line(l);
                }
            } else {
                cut = Some((items.len() - n, vec![index.shown(&file.path)]));
                break;
            }
        }
    }
    if let Some((left, files)) = cut {
        out.line(format!(
            "  … {} more in {}: figure map {} (or --budget 0 for all)",
            count(left, "item"),
            count(files.len(), "file"),
            files[0]
        ));
    }
    if !test_only.is_empty() {
        out.line(format!("  test-only: {}", test_only.join(" · ")));
    }
}

/// An item's line, its doc summary and facts, and with `fields` its fields.
fn item_lines(index: &Index, file: &FileIndex, item: &Item, fields: bool) -> Vec<String> {
    let mut lines = vec![format!("  {}", item_line(index, file, item))];
    if item.kind != ItemKind::Use
        && let Some(summary) = docs::summary(&item.doc)
    {
        lines.push(format!("      {summary}"));
        for fact in docs::facts(&item.doc, &index.project.config.docs.fact_prefixes) {
            if !summary.contains(fact) {
                lines.push(format!("      {fact}"));
            }
        }
    }
    if fields {
        lines.extend(item.fields.iter().map(|f| format!("      · {f}")));
    }
    lines
}
