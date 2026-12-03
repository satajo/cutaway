//! What a `BUILD` file says its package depends on: every label it writes
//! literally with an explicit package, wherever it stands, outside the
//! places that say something else.
//!
//! Who may depend on the package - `visibility`, `default_visibility`, a
//! `package_group` - is no dependency of it, and the file a `load()` names is
//! code the file imports rather than a package it depends on. A label
//! relative to the file's own package names nothing beyond it, so only a
//! label naming its package is read.

use cutaway_syntax_treesitter::text_of;

use crate::label::{Label, PackagePart};
use crate::starlark::{called, plain_literal};

/// The keyword arguments whose values say who may depend on a package.
const VISIBILITY_ARGUMENTS: [&str; 2] = ["visibility", "default_visibility"];

/// The labels with an explicit package the file under `root` writes as plain
/// string literals, in the order written.
pub fn labels(root: tree_sitter::Node<'_>, text: &str) -> Vec<Label> {
    let mut labels = Vec::new();
    collect(root, text, &mut labels);
    labels
}

fn collect(node: tree_sitter::Node<'_>, text: &str, out: &mut Vec<Label>) {
    // What a region the grammar could not read seems to hold is a guess of
    // the error recovery, not a label the file writes.
    if node.is_error() {
        return;
    }
    match node.kind() {
        "string" => {
            if let Some(label) = plain_literal(node, text)
                .and_then(|literal| literal.parse::<Label>().ok())
                .filter(|label| matches!(label.package, PackagePart::Explicit { .. }))
            {
                out.push(label);
            }
            return;
        }
        "keyword_argument"
            if node
                .child_by_field_name("name")
                .is_some_and(|name| VISIBILITY_ARGUMENTS.contains(&text_of(name, text))) =>
        {
            return;
        }
        "call" => match called(node, text) {
            Some("package_group") => return,
            Some("load") => {
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    let mut cursor = arguments.walk();
                    arguments
                        .named_children(&mut cursor)
                        .filter(|argument| argument.kind() != "comment")
                        .skip(1)
                        .for_each(|argument| collect(argument, text, out));
                }
                return;
            }
            _ => {}
        },
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect(child, text, out);
    }
}
