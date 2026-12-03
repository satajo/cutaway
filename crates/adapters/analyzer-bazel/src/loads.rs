//! The `load()` statements of a file: the label of the file each one loads,
//! and the names it binds from there.
//!
//! `load("//tools:defs.bzl", "a", b = "c")` loads `a` under its own name and
//! `c` under the local name `b`. A `load()` stands at the top level of its
//! file. Only a plain string literal is read, for the label and for every
//! name: what any other expression holds cannot be told reliably. A
//! `load()` holding syntax the grammar cannot read is not read.

use cutaway_syntax_treesitter::text_of;

use crate::label::Label;
use crate::starlark::{called, plain_literal};

/// One `load()` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load {
    pub label: Label,
    pub names: Vec<LoadedName>,
}

/// One name a `load()` binds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedName {
    /// The name the loading file uses.
    pub local: String,
    /// The name the loaded file offers.
    pub name: String,
}

/// The `load()` statements of the file under `root` whose label is a plain
/// string literal holding a label, in the order written.
pub fn read(root: tree_sitter::Node<'_>, text: &str) -> Vec<Load> {
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|statement| statement.kind() == "expression_statement")
        .filter_map(|statement| statement.named_child(0))
        .filter(|expression| {
            expression.kind() == "call"
                && !expression.has_error()
                && called(*expression, text) == Some("load")
        })
        .filter_map(|call| load(call, text))
        .collect()
}

fn load(call: tree_sitter::Node<'_>, text: &str) -> Option<Load> {
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let mut arguments = arguments
        .named_children(&mut cursor)
        .filter(|argument| argument.kind() != "comment");
    let label = arguments
        .next()
        .filter(|first| first.kind() == "string")
        .and_then(|first| plain_literal(first, text))?
        .parse()
        .ok()?;
    let names = arguments
        .filter_map(|argument| loaded_name(argument, text))
        .collect();
    Some(Load { label, names })
}

/// The name one further argument of a `load()` binds: `"a"` or `b = "a"`.
fn loaded_name(argument: tree_sitter::Node<'_>, text: &str) -> Option<LoadedName> {
    let (local, value) = match argument.kind() {
        "string" => (None, argument),
        "keyword_argument" => (
            Some(text_of(argument.child_by_field_name("name")?, text)),
            argument
                .child_by_field_name("value")
                .filter(|value| value.kind() == "string")?,
        ),
        _ => return None,
    };
    let name = plain_literal(value, text).filter(|name| !name.is_empty())?;
    Some(LoadedName {
        local: local.unwrap_or(name).to_owned(),
        name: name.to_owned(),
    })
}
