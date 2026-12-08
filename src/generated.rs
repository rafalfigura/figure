//! Items that item-level macro calls make. A call of a macro whose definition makes items
//! (as the adapter recorded) or that `figure.toml` lists under `[macros]` adds one item per
//! name it passes, located at the call, so `show InstanceId` finds `typed_ids! { InstanceId }`.

use std::collections::BTreeMap;

use crate::model::{FileIndex, Item, ItemKind, Vis};
use crate::project::Config;

/// Adds the items macro calls make to `files`.
pub fn add_macro_items(files: &mut [FileIndex], config: &Config) {
    let mut makes: BTreeMap<String, ItemKind> = files
        .iter()
        .flat_map(|f| f.macro_makes.iter().cloned())
        .collect();
    for (name, kind) in &config.macros {
        if let Some(kind) = ItemKind::from_keyword(kind) {
            makes.insert(name.clone(), kind);
        }
    }
    if makes.is_empty() {
        return;
    }
    for file in files.iter_mut() {
        let mut made = Vec::new();
        for call in &file.macro_calls {
            let Some(&kind) = makes.get(&call.name) else {
                continue;
            };
            for name in &call.names {
                let mut doc = call.doc.clone();
                if doc.is_empty() {
                    doc.push(format!("Made by `{}!`.", call.name));
                }
                made.push(Item {
                    kind,
                    name: name.clone(),
                    vis: Vis::Pub,
                    signature: format!("{} {name}   (from {}!)", kind.keyword(), call.name),
                    doc,
                    start_line: call.start_line,
                    decl_line: call.start_line,
                    end_line: call.end_line,
                    fields: Vec::new(),
                    derives: Vec::new(),
                    owner: None,
                    hidden: false,
                    test_only: false,
                });
            }
        }
        if !made.is_empty() {
            file.items.extend(made);
            file.items.sort_by_key(|i| i.start_line);
        }
    }
}
