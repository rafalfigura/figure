//! Items made by declarative macros: which kind of item a `macro_rules!` makes, and which
//! names an item-level macro call passes it. Expansion itself is not attempted; the index
//! adds one item per name (see [`crate::generated`]).

use tree_sitter::Node;

use super::syntax::{line, text};
use crate::model::{FileIndex, ItemKind, MacroCall};

/// Records what kind of item a `macro_rules!` definition makes, when its expansion declares
/// one from a metavariable (`pub struct $name`).
pub fn definition(node: Node, src: &str, out: &mut FileIndex) {
    let Some(name) = node.child_by_field_name("name").map(|n| text(n, src)) else {
        return;
    };
    let body = text(node, src);
    let made = [
        "struct", "enum", "trait", "type", "fn", "const", "static", "union",
    ]
    .into_iter()
    .filter_map(|kw| {
        let at = body.find(&format!("{kw} $"))?;
        Some((at, kw))
    })
    .min()
    .and_then(|(_, kw)| ItemKind::from_keyword(kw));
    if let Some(kind) = made {
        out.macro_makes.push((name.to_string(), kind));
    }
}

/// Records an item-level macro call (`typed_ids! { InstanceId, EntityId }`), bare or as a
/// statement, with the type-like names among its arguments.
pub fn call(node: Node, src: &str, docs: &[String], start_row: Option<usize>, out: &mut FileIndex) {
    let call = if node.kind() == "macro_invocation" {
        node
    } else {
        match node.named_child(0) {
            Some(c) if c.kind() == "macro_invocation" => c,
            _ => return,
        }
    };
    let Some(name) = call.child_by_field_name("macro").map(|m| {
        text(m, src)
            .rsplit("::")
            .next()
            .unwrap_or_default()
            .to_string()
    }) else {
        return;
    };
    let args = call
        .named_children(&mut call.walk())
        .find(|c| c.kind() == "token_tree")
        .map(|t| text(t, src))
        .unwrap_or_default();
    out.macro_calls.push(MacroCall {
        name,
        names: type_names(args),
        doc: docs.to_vec(),
        start_line: start_row.map_or(line(node), |r| r + 1),
        end_line: node.end_position().row + 1,
    });
}

/// The first capitalised identifier of each top-level `,`/`;` group of `(..)`, `{..}` or
/// `[..]`: `{ pub struct A; B => "b" }` -> `[A, B]`.
fn type_names(tree: &str) -> Vec<String> {
    let inner = tree
        .get(1..tree.len().saturating_sub(1))
        .unwrap_or_default();
    let mut groups = vec![String::new()];
    let mut depth = 0usize;
    for c in inner.chars() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            ',' | ';' if depth == 0 => {
                groups.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(g) = groups.last_mut() {
            g.push(c);
        }
    }
    groups
        .iter()
        .filter_map(|g| {
            g.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .find(|w| w.starts_with(|c: char| c.is_uppercase()))
                .map(str::to_string)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::type_names;

    /// Each argument group contributes its first capitalised name.
    #[test]
    fn names_per_group() {
        assert_eq!(
            type_names("{ InstanceId, EntityId }"),
            ["InstanceId", "EntityId"]
        );
        assert_eq!(
            type_names("{ pub struct A(u32); B => \"b\", c }"),
            ["A", "B"]
        );
    }
}
