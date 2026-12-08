//! Commands over the members of a workspace: the overview `map` of the root, `howto` and
//! `check` across all members, and who in other members uses an item or module.

use std::collections::BTreeMap;

use crate::changes;
use crate::commands::{check, howto};
use crate::docs::parse_module_doc;
use crate::index::Index;
use crate::model::ModPath;
use crate::render::{Out, aligned, count};
use crate::resolve::{self, Found, Target};
use crate::workspace::{self, Workspace};

/// The workspace root's map: each member with its purpose and size, which members it
/// depends on, and every recipe.
pub fn overview(ws: &Workspace, root: &str, indexes: &[&Index]) -> String {
    let mut out = Out::default();
    let files: usize = indexes.iter().map(|i| i.files.len()).sum();
    let lines: usize = indexes.iter().flat_map(|i| &i.files).map(|f| f.lines).sum();
    out.field(
        "WORKSPACE",
        format!(
            "{root}   {} · {} · {lines} lines",
            count(ws.members.len(), "member"),
            count(files, "file")
        ),
    );
    out.blank();
    out.line("MEMBERS");
    let rows: Vec<(String, String)> = indexes
        .iter()
        .map(|i| {
            let purpose = i
                .root_file(&[])
                .and_then(|f| parse_module_doc(&f.module_doc).purpose)
                .unwrap_or_else(|| "[no module doc]".into());
            (
                i.project.name.clone(),
                format!(
                    "{}  {} · {} lines  {purpose}",
                    i.package_dir(),
                    count(i.files.len(), "file"),
                    i.files.iter().map(|f| f.lines).sum::<usize>()
                ),
            )
        })
        .collect();
    for l in aligned(&rows, "  ") {
        out.line(l);
    }
    let deps: Vec<(String, String)> = indexes
        .iter()
        .filter_map(|user| {
            let used: Vec<&str> = indexes
                .iter()
                .filter(|i| workspace::depends_on(user, i))
                .map(|i| i.project.name.as_str())
                .collect();
            (!used.is_empty()).then(|| (user.project.name.clone(), used.join(" · ")))
        })
        .collect();
    if !deps.is_empty() {
        out.blank();
        out.line("USES  (members only)");
        for l in aligned(&deps, "  ") {
            out.line(l);
        }
    }
    let recipes: Vec<String> = indexes
        .iter()
        .flat_map(|i| {
            howto::collect(i)
                .into_iter()
                .map(move |r| format!("howto {} ({})", r.topic, i.project.name))
        })
        .collect();
    out.blank();
    if !recipes.is_empty() {
        out.field("RECIPES", recipes.join(" · "));
    }
    out.field(
        "NEXT",
        "figure map <member dir> · figure show <name> · figure find <text> · figure check --changed",
    );
    out.finish()
}

/// `howto` over every member: the list labels each recipe with its package.
pub fn howto(indexes: &[&Index], topic: Option<&str>) -> Result<String, String> {
    let Some(topic) = topic else {
        let mut names: BTreeMap<String, &str> = BTreeMap::new();
        let mut all = Vec::new();
        for index in indexes {
            for r in howto::collect(index) {
                names.insert(r.source.clone(), &index.project.name);
                all.push(r);
            }
        }
        return Ok(howto::list(&all, |r| format!(" ({})", names[&r.source])));
    };
    let mut hits = Vec::new();
    for (n, index) in indexes.iter().enumerate() {
        let own: Vec<howto::Recipe> = howto::collect(index);
        for r in howto::matching(&own, topic) {
            hits.push((n, r.source.clone(), r.source_line()));
        }
    }
    match hits.as_slice() {
        [] => Err(howto::no_match(topic)),
        [(n, source, _)] => {
            let own = howto::collect(indexes[*n]);
            let recipe = own
                .iter()
                .find(|r| r.source == *source)
                .expect("found above");
            Ok(howto::render(indexes[*n], recipe, &own))
        }
        many => Err(howto::several(topic, many.iter().map(|h| h.2.clone()))),
    }
}

/// `check` over every member: one report per member, members without changed files in one
/// line. The flag is true when any member has findings.
pub fn check(indexes: &[&Index], changed: Option<&str>) -> Result<(String, bool), String> {
    let mut text = String::new();
    let mut findings = false;
    let mut unchanged = Vec::new();
    for index in indexes {
        let changes = changed
            .map(|base| changes::since(index, base))
            .transpose()?;
        if changes.as_ref().is_some_and(|c| c.files.is_empty()) {
            unchanged.push(index.project.name.as_str());
            continue;
        }
        let report = check::run(index, &Vec::new(), changes.as_ref());
        findings |= report.findings;
        text.push_str(&format!(
            "== {} ({})\n{}\n",
            index.project.name,
            index.package_dir(),
            report.text
        ));
    }
    if !unchanged.is_empty() {
        let base = changed.unwrap_or("HEAD");
        text.push_str(&format!(
            "no source files changed since {base} in {}: {}\n",
            count(unchanged.len(), "member"),
            unchanged.join(" · ")
        ));
    }
    Ok((text, findings))
}

/// `file:lines` in other members that use what `found` names in `def`, as an extra
/// `used in` block; empty when there are none.
pub fn users_text(def: &Index, all: &[&Index], found: &Found) -> String {
    let (module, name): (ModPath, Option<String>) = match found {
        Found::Module(m) => (m.clone(), None),
        Found::Item { file, item } => {
            let f = &def.files[*file];
            let item = &f.items[*item];
            (
                f.module.clone(),
                Some(item.owner.clone().unwrap_or(item.name.clone())),
            )
        }
    };
    let users = member_users(def, all, |target| match target {
        Target::Internal { module: m, symbol } => match &name {
            Some(n) => symbol.as_ref() == Some(n) && module.starts_with(m),
            None => m.starts_with(&module),
        },
        _ => false,
    });
    if users.is_empty() {
        return String::new();
    }
    let mut out = Out::default();
    out.line("used in other members");
    for (member, places) in users {
        out.line(format!("  {member}  {}", places.join(" · ")));
    }
    out.finish()
}

/// Who in other members uses module `scope` of `def`, for `deps --reverse`.
pub fn reverse_text(def: &Index, all: &[&Index], scope: &[String]) -> String {
    let users = member_users(
        def,
        all,
        |target| matches!(target, Target::Internal { module, .. } if module.starts_with(scope)),
    );
    if users.is_empty() {
        return String::new();
    }
    let mut out = Out::default();
    out.blank();
    out.line("other members");
    for (member, places) in users {
        out.line(format!("  {member}  {}", places.join(" · ")));
    }
    out.finish()
}

/// Member name -> `file:line,line` of every reference into `def` that `hit` accepts.
fn member_users(
    def: &Index,
    all: &[&Index],
    hit: impl Fn(&Target) -> bool,
) -> Vec<(String, Vec<String>)> {
    let ident = workspace::ident(def);
    let mut found = Vec::new();
    for user in all.iter().filter(|u| workspace::depends_on(u, def)) {
        let mut places = Vec::new();
        for file in &user.files {
            let mut lines: Vec<usize> = file
                .refs
                .iter()
                .filter(|r| !r.in_test && r.segments.first() == Some(&ident))
                .filter(|r| hit(&resolve::internal(def, &r.segments[1..])))
                .map(|r| r.line)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            if !lines.is_empty() {
                let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
                places.push(format!("{}:{}", user.shown(&file.path), lines.join(",")));
            }
        }
        if !places.is_empty() {
            found.push((user.project.name.clone(), places));
        }
    }
    found
}
