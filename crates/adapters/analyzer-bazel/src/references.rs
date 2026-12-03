//! The bare names the code of a `.bzl` file uses, and where it uses them.
//!
//! Starlark has no classes, no imports beside `load()` and no declarations
//! made through attributes, so a bare name in expression position means one
//! thing: a local of a function around it, else whatever the file binds
//! under it. Every bare name in expression position is a use: a callee, an
//! argument, an element, a subscript, the object an attribute is read from.
//! A name a function or a comprehension around it binds is no use of what
//! the file binds under it. A function binds its parameters, and every name its
//! body binds anywhere, before or after the use: an assignment target, also
//! unpacked or augmented, a `for` target and a nested `def`. A
//! comprehension binds its `for` targets, a lambda its parameters. A
//! parameter's default value is read around its function.
//!
//! No use is: the name of a keyword argument, an attribute after a dot, a
//! name a statement binds, what a string holds, and a type annotation.
//! Syntax the grammar reads but Starlark does not have (`with`, `match`,
//! `del`, decorators, `exec` and `print` statements), a region the grammar
//! could not read, and the construct directly holding such a region hold no
//! use, and every name written inside them counts as bound by the function
//! around them: what the grammar makes of the text around a break is a
//! guess. A block of statements holding a break still reads its other
//! statements.

use std::collections::BTreeSet;

use cutaway_syntax_treesitter::text_of;

/// Statements the grammar reads that Starlark does not have.
const FOREIGN: [&str; 6] = [
    "with_statement",
    "match_statement",
    "delete_statement",
    "exec_statement",
    "print_statement",
    "decorated_definition",
];

/// Syntax holding a list of statements, each read on its own.
const STATEMENT_LISTS: [&str; 2] = ["module", "block"];

/// Syntax that is no code naming anything.
const INERT: [&str; 3] = ["string", "type", "comment"];

const COMPREHENSIONS: [&str; 3] = [
    "list_comprehension",
    "dictionary_comprehension",
    "set_comprehension",
];

/// Syntax a statement or a parameter binds the names inside of.
const PATTERNS: [&str; 6] = [
    "pattern_list",
    "tuple_pattern",
    "list_pattern",
    "list_splat_pattern",
    "dictionary_splat_pattern",
    "typed_parameter",
];

/// One use of a bare name, at the byte offset where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub name: String,
    pub at: usize,
}

/// Every use of a bare name in the file under `root`, in source order.
pub fn referenced(root: tree_sitter::Node<'_>, text: &str) -> Vec<Reference> {
    let mut walk = Walk {
        text,
        scopes: Vec::new(),
        references: Vec::new(),
    };
    walk.code(root);
    walk.references
}

struct Walk<'t> {
    text: &'t str,
    /// The names each function or comprehension around the walk binds,
    /// innermost last.
    scopes: Vec<BTreeSet<&'t str>>,
    references: Vec<Reference>,
}

impl Walk<'_> {
    fn code(&mut self, node: tree_sitter::Node<'_>) {
        if is_unread(node) {
            return;
        }
        match node.kind() {
            "identifier" => self.name(node),
            kind if INERT.contains(&kind) => {}
            "function_definition" | "lambda" => self.function(node),
            kind if COMPREHENSIONS.contains(&kind) => self.comprehension(node),
            "keyword_argument" | "named_expression" => self.field(node, "value"),
            "attribute" => self.field(node, "object"),
            "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
                let target = node.child_by_field_name("left");
                let mut cursor = node.walk();
                for part in node.named_children(&mut cursor) {
                    if Some(part) == target {
                        self.target(part);
                    } else {
                        self.code(part);
                    }
                }
            }
            _ => self.parts(node),
        }
    }

    fn parts(&mut self, node: tree_sitter::Node<'_>) {
        let mut cursor = node.walk();
        for part in node.named_children(&mut cursor) {
            self.code(part);
        }
    }

    fn field(&mut self, node: tree_sitter::Node<'_>, field: &str) {
        if let Some(part) = node.child_by_field_name(field) {
            self.code(part);
        }
    }

    fn name(&mut self, name: tree_sitter::Node<'_>) {
        let written = text_of(name, self.text);
        if !self.scopes.iter().any(|scope| scope.contains(written)) {
            self.references.push(Reference {
                name: written.to_owned(),
                at: name.start_byte(),
            });
        }
    }

    /// What a statement binds names in: the names are no use, and whatever
    /// else it writes - the object of `x.y = ...`, the subscript of
    /// `x[k] = ...` - is code.
    fn target(&mut self, target: tree_sitter::Node<'_>) {
        match target.kind() {
            "identifier" => {}
            kind if PATTERNS.contains(&kind) => {
                let mut cursor = target.walk();
                for part in target.named_children(&mut cursor) {
                    self.target(part);
                }
            }
            _ => self.code(target),
        }
    }

    /// A `def` or a lambda: its default values are read around it, its body
    /// inside the names it binds.
    fn function(&mut self, function: tree_sitter::Node<'_>) {
        let mut scope = BTreeSet::new();
        if let Some(parameters) = function.child_by_field_name("parameters") {
            let mut cursor = parameters.walk();
            for parameter in parameters.named_children(&mut cursor) {
                self.field(parameter, "value");
                let name = parameter.child_by_field_name("name").unwrap_or(parameter);
                bound_by_pattern(name, self.text, &mut scope);
            }
        }
        let body = function.child_by_field_name("body");
        if let Some(body) = body {
            bound_in_body(body, self.text, &mut scope);
        }
        self.scopes.push(scope);
        if let Some(body) = body {
            self.code(body);
        }
        self.scopes.pop();
    }

    fn comprehension(&mut self, comprehension: tree_sitter::Node<'_>) {
        let mut scope = BTreeSet::new();
        let mut cursor = comprehension.walk();
        for clause in comprehension
            .named_children(&mut cursor)
            .filter(|part| part.kind() == "for_in_clause")
        {
            if let Some(target) = clause.child_by_field_name("left") {
                bound_by_pattern(target, self.text, &mut scope);
            }
        }
        self.scopes.push(scope);
        self.parts(comprehension);
        self.scopes.pop();
    }
}

/// Adds the names a binding pattern binds: a name, or the names inside an
/// unpacking.
fn bound_by_pattern<'t>(
    pattern: tree_sitter::Node<'_>,
    text: &'t str,
    scope: &mut BTreeSet<&'t str>,
) {
    match pattern.kind() {
        "identifier" => {
            scope.insert(text_of(pattern, text));
        }
        kind if PATTERNS.contains(&kind) => {
            let mut cursor = pattern.walk();
            for part in pattern.named_children(&mut cursor) {
                bound_by_pattern(part, text, scope);
            }
        }
        _ => {}
    }
}

/// Adds every name the code of a function body binds for the whole body,
/// leaving out what the functions nested in it bind for themselves.
fn bound_in_body<'t>(node: tree_sitter::Node<'_>, text: &'t str, scope: &mut BTreeSet<&'t str>) {
    if is_unread(node) {
        every_name_in(node, text, scope);
        return;
    }
    match node.kind() {
        "function_definition" => {
            if let Some(name) = node.child_by_field_name("name") {
                bound_by_pattern(name, text, scope);
            }
            return;
        }
        "lambda" => return,
        "assignment" | "augmented_assignment" | "for_statement" => {
            if let Some(target) = node.child_by_field_name("left") {
                bound_by_pattern(target, text, scope);
            }
        }
        "named_expression" => {
            if let Some(name) = node.child_by_field_name("name") {
                bound_by_pattern(name, text, scope);
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for part in node.named_children(&mut cursor) {
        bound_in_body(part, text, scope);
    }
}

/// Whether the node holds no use: syntax Starlark does not have, a region
/// the grammar could not read, or a construct directly holding one, which
/// is no statement list.
fn is_unread(node: tree_sitter::Node<'_>) -> bool {
    if node.is_error() || node.is_missing() || FOREIGN.contains(&node.kind()) {
        return true;
    }
    if !node.has_error() || STATEMENT_LISTS.contains(&node.kind()) {
        return false;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .any(|part| part.is_error() || part.is_missing())
}

fn every_name_in<'t>(node: tree_sitter::Node<'_>, text: &'t str, scope: &mut BTreeSet<&'t str>) {
    if node.kind() == "identifier" {
        scope.insert(text_of(node, text));
    }
    let mut cursor = node.walk();
    for part in node.named_children(&mut cursor) {
        every_name_in(part, text, scope);
    }
}
