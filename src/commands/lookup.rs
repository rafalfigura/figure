//! What a `show` query names, in one package or across a workspace: one match is shown,
//! several are listed, none gets the closest names.
//!
//! The package the user stands in answers first; another workspace member answers when it
//! has a definition and the home package has none (it only imports the name). That is how
//! `show EntityRef` inside `structa-command` reaches the struct in `structa-model`.

use crate::commands::{members, show};
use crate::index::Index;
use crate::model::ItemKind;
use crate::resolve::{self, Found};
use crate::workspace;

/// One match: the package and what in it.
type Hit<'a> = (&'a Index, Found);

/// `figure show <query>` over `home` (the package the user stands in, if any), then over
/// `others` (the other workspace members). `in_workspace` labels packages in the output.
pub fn show(
    home: Option<&Index>,
    others: &[Index],
    query: &str,
    fields: bool,
) -> Result<String, String> {
    let in_workspace = !others.is_empty();
    let home_hits: Vec<Hit> = home.map(|h| find_in(h, query)).unwrap_or_default();
    let hits = if home_hits.iter().any(defines) {
        home_hits
    } else {
        let other_hits: Vec<Hit> = others
            .iter()
            .flat_map(|o| find_in(o, query))
            .filter(defines)
            .collect();
        if other_hits.is_empty() {
            home_hits
        } else {
            other_hits
        }
    };
    let all: Vec<&Index> = home.into_iter().chain(others).collect();
    match hits.as_slice() {
        [] => Err(miss(&all, query, in_workspace)),
        [(index, found)] => {
            let mut text = String::new();
            if in_workspace {
                text.push_str(&format!(
                    "crate {} ({})\n",
                    index.project.name,
                    index.package_dir()
                ));
            }
            text.push_str(&show::run(index, found, fields));
            if in_workspace {
                text.push_str(&members::users_text(index, &all, found));
            }
            Ok(text)
        }
        many => Err(format!(
            "{query} is ambiguous; use a longer path:\n{}",
            many.iter()
                .map(|(index, found)| candidate(index, found, in_workspace))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

/// Matches of `query` in `index`; `model::EntityRef` also matches `EntityRef` in the
/// package `model`.
fn find_in<'a>(index: &'a Index, query: &str) -> Vec<Hit<'a>> {
    let mut found = resolve::find(index, query);
    let segs = index.split_query(query);
    if segs.len() > 1 && segs[0] == workspace::ident(index) {
        let rest = query[segs[0].len()..].trim_start_matches([':', '/', '.']);
        for f in resolve::find(index, rest) {
            if !found.contains(&f) {
                found.push(f);
            }
        }
    }
    found.into_iter().map(|f| (index, f)).collect()
}

/// True for a module or an item that is defined here, not imported.
fn defines((index, found): &Hit) -> bool {
    match found {
        Found::Module(_) => true,
        Found::Item { file, item } => index.files[*file].items[*item].kind != ItemKind::Use,
    }
}

/// `  crate::traps  module` or `  Harm::new  src/core.rs:12`, after the package name in a
/// workspace.
fn candidate(index: &Index, found: &Found, in_workspace: bool) -> String {
    let what = match found {
        Found::Module(m) => format!("{}  module", index.mod_name(m)),
        Found::Item { file, item } => {
            let file = &index.files[*file];
            let item = &file.items[*item];
            format!(
                "{}  {}:{}",
                index.full_name(&file.module, item),
                index.shown(&file.path),
                item.decl_line
            )
        }
    };
    if in_workspace {
        format!("  {}  {what}", index.project.name)
    } else {
        format!("  {what}")
    }
}

/// The error for a query nothing matches: close names, with their package in a workspace.
fn miss(indexes: &[&Index], query: &str, in_workspace: bool) -> String {
    let last = query
        .trim_end_matches("()")
        .rsplit([':', '.', '/'])
        .next()
        .unwrap_or(query);
    let mut close: Vec<(usize, String)> = indexes
        .iter()
        .flat_map(|index| {
            resolve::close_names(index, last).into_iter().map(|(d, n)| {
                if in_workspace {
                    (d, format!("{n} ({})", index.project.name))
                } else {
                    (d, n)
                }
            })
        })
        .collect();
    close.sort();
    close.dedup();
    let names: Vec<String> = close.into_iter().take(5).map(|(_, n)| n).collect();
    if names.is_empty() {
        format!("nothing named {query} (try figure find {last}, or figure map)")
    } else {
        format!(
            "nothing named {query}; close: {} (figure find {last} searches text)",
            names.join(" · ")
        )
    }
}
