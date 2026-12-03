//! The names a `.py` file uses outside its import statements, read only where
//! a name can only mean a declaration, each with what binds its first name
//! where it is written.
//!
//! The positions read are: the callee of a call (`make()`, `Body()`,
//! `physics.make()`); a decorator, called or not; a base class and the
//! `metaclass` of a class; a type annotation - of a parameter, of a return,
//! of an assignment, the value of a `type` alias, the bound of a type
//! parameter - with every name inside its subscripts (`list[Body]`,
//! `Optional[Body]`) and on either side of `|`; the class of an
//! `isinstance` or `issubclass` check, the class an `except` clause catches
//! and what a `raise` raises, each of which may name a tuple of classes where
//! Python takes one; and the class a `match` class pattern names. A string
//! annotation is not read, nor is a name anywhere else: a name passed as an
//! argument, assigned or returned may mean any value.
//!
//! A name is read as written: a bare name, or a bare name followed by
//! attributes (`a.b.go`). Whatever else is called - the result of a call, a
//! subscript - names nothing, while what it is made of is read on its own.
//!
//! Python decides scope per function: a name a function binds anywhere in
//! its body is its own throughout the body, before the binding as after it.
//! A function binds its parameters and every name it assigns - by `=`,
//! augmented or annotated assignment, a `for` target, `with ... as`, `except
//! ... as`, `:=`, `del`, a capture of a `match` case, a nested `def` or
//! `class` - and the names it declares `global` or `nonlocal`. Such a name
//! means a value nothing tells, and a use of it is not read. A name the
//! function binds by an import resolves through that import, unless it binds
//! the name some other way as well. A nested function, lambda or
//! comprehension sees what the functions around it bind, and binds names of
//! its own: its parameters, or a comprehension's targets, which are no
//! function's but its own. A class body binds names the same way, which only
//! its own statements see, not the functions written inside it. A definition's
//! decorators, base classes, parameter annotations, defaults and return
//! annotation are read in the scope around the definition. A name no
//! function or class around it binds is a name of the module.

use std::collections::BTreeMap;

use cutaway_syntax_treesitter::text_of;

use crate::imports::{self, Binding};
use crate::modules::Identifier;

/// One name the file uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Where the name is written, which tells who speaks for it.
    pub offset: usize,
    pub name: DottedName,
    pub head: Head,
}

/// A name as written: a bare name and the attributes after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DottedName {
    pub head: Identifier,
    /// Each a member of what the name before it leads to.
    pub members: Vec<Identifier>,
}

/// What binds the first name of a reference where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// Nothing around the use binds it: a name of the module, which the file
    /// declares, binds by a top-level import, or brings in by a star.
    Module,
    /// An import written in a function or class around the use.
    Imported(Binding),
}

pub fn read(root: tree_sitter::Node<'_>, text: &str) -> Vec<Reference> {
    let mut reader = Reader {
        text,
        scopes: Vec::new(),
        found: Vec::new(),
    };
    reader.visit(root);
    reader.found
}

/// The names one function, lambda, comprehension or class body binds for
/// itself.
struct Scope {
    kind: ScopeKind,
    names: BTreeMap<Identifier, Local>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
    /// What it binds every scope nested inside it sees.
    Function,
    /// What a class body binds only the class body itself sees.
    Class,
}

enum Local {
    /// Bound some way other than by an import: a value nothing tells.
    Value,
    Imported(Binding),
}

impl Scope {
    fn new(kind: ScopeKind) -> Self {
        Self {
            kind,
            names: BTreeMap::new(),
        }
    }

    /// A value binding wins over an import of the same name: which one
    /// holds at a given use is not told.
    fn bind_value(&mut self, name: Identifier) {
        self.names.insert(name, Local::Value);
    }

    /// The first import of a name in source order answers.
    fn bind_import(&mut self, name: Identifier, binding: Binding) {
        self.names.entry(name).or_insert(Local::Imported(binding));
    }

    fn bind_identifier(&mut self, node: tree_sitter::Node<'_>, text: &str) {
        if let Some(name) = Identifier::new(text_of(node, text)) {
            self.bind_value(name);
        }
    }

    /// The names an assignment target binds: each bare name in it, however
    /// nested in tuples and lists. An attribute or subscript target binds
    /// nothing.
    fn bind_targets(&mut self, target: tree_sitter::Node<'_>, text: &str) {
        match target.kind() {
            "identifier" => self.bind_identifier(target, text),
            "pattern_list"
            | "tuple_pattern"
            | "list_pattern"
            | "list_splat_pattern"
            | "dictionary_splat_pattern"
            | "tuple"
            | "list"
            | "list_splat"
            | "expression_list"
            | "parenthesized_expression"
            | "as_pattern_target" => {
                let mut cursor = target.walk();
                for part in target.named_children(&mut cursor) {
                    self.bind_targets(part, text);
                }
            }
            _ => {}
        }
    }

    /// The parameters of a function or lambda, without their annotations
    /// and defaults.
    fn bind_parameters(&mut self, parameters: tree_sitter::Node<'_>, text: &str) {
        let mut cursor = parameters.walk();
        for parameter in parameters.named_children(&mut cursor) {
            match parameter.kind() {
                "typed_parameter" => {
                    let mut parts = parameter.walk();
                    for part in parameter
                        .named_children(&mut parts)
                        .filter(|part| part.kind() != "type")
                    {
                        self.bind_targets(part, text);
                    }
                }
                "default_parameter" | "typed_default_parameter" => {
                    if let Some(name) = parameter.child_by_field_name("name") {
                        self.bind_targets(name, text);
                    }
                }
                _ => self.bind_targets(parameter, text),
            }
        }
    }

    /// Every name a function or class body binds, wherever in the body. A
    /// nested function, class or lambda binds its own names apart, and a
    /// comprehension its targets.
    fn bind_body(&mut self, node: tree_sitter::Node<'_>, text: &str) {
        match node.kind() {
            "function_definition" | "class_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.bind_identifier(name, text);
                }
                return;
            }
            "lambda" => return,
            "import_statement" | "import_from_statement" => {
                for form in imports::forms(node, text).unwrap_or_default() {
                    for (local, binding) in form.bindings() {
                        self.bind_import(local, binding);
                    }
                }
                return;
            }
            "assignment" | "augmented_assignment" | "for_statement" => {
                if let Some(target) = node.child_by_field_name("left") {
                    self.bind_targets(target, text);
                }
            }
            "as_pattern" => {
                if let Some(target) = node.child_by_field_name("alias") {
                    self.bind_targets(target, text);
                }
            }
            "named_expression" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.bind_identifier(name, text);
                }
            }
            "global_statement" | "nonlocal_statement" | "delete_statement" => {
                let mut cursor = node.walk();
                for target in node.named_children(&mut cursor) {
                    self.bind_targets(target, text);
                }
            }
            "case_pattern" => {
                self.bind_captures(node, text);
                return;
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.bind_body(child, text);
        }
    }

    /// The names a `match` case pattern captures: a bare name, the alias of
    /// an `as`, a star or double-star capture, and the captures of the
    /// patterns inside it. A dotted name is a value the subject is compared
    /// with, and binds nothing; neither do the class of a class pattern, the
    /// keyword of a keyword pattern and the key of a mapping pattern.
    fn bind_captures(&mut self, pattern: tree_sitter::Node<'_>, text: &str) {
        let mut cursor = pattern.walk();
        match pattern.kind() {
            // The alias of an `as` and the name of a star capture stand bare.
            "identifier" => self.bind_identifier(pattern, text),
            "dotted_name" => {
                let mut segments = pattern
                    .named_children(&mut cursor)
                    .filter(|segment| segment.kind() == "identifier");
                if let (Some(capture), None) = (segments.next(), segments.next()) {
                    self.bind_identifier(capture, text);
                }
            }
            // The class is the one dotted name standing directly in a class
            // pattern; its arguments stand inside patterns of their own.
            "class_pattern" => {
                for part in pattern
                    .named_children(&mut cursor)
                    .filter(|part| part.kind() != "dotted_name")
                {
                    self.bind_captures(part, text);
                }
            }
            // The keyword is the one bare name standing directly in a
            // keyword pattern; its value side is a pattern.
            "keyword_pattern" => {
                for part in pattern
                    .named_children(&mut cursor)
                    .filter(|part| part.kind() != "identifier")
                {
                    self.bind_captures(part, text);
                }
            }
            "dict_pattern" => {
                let values: Vec<_> = pattern
                    .children_by_field_name("value", &mut cursor)
                    .collect();
                let rest = pattern
                    .named_children(&mut cursor)
                    .filter(|part| part.kind() == "splat_pattern");
                for part in values.into_iter().chain(rest) {
                    self.bind_captures(part, text);
                }
            }
            _ => {
                for part in pattern.named_children(&mut cursor) {
                    self.bind_captures(part, text);
                }
            }
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    /// The scopes around the node being read, innermost last.
    scopes: Vec<Scope>,
    found: Vec<Reference>,
}

impl Reader<'_> {
    fn visit(&mut self, node: tree_sitter::Node<'_>) {
        // What a region the grammar could not read seems to name is a guess
        // of the error recovery.
        if node.is_error() {
            return;
        }
        match node.kind() {
            "import_statement" | "import_from_statement" => {}
            "function_definition" => self.function(node),
            "class_definition" => self.class(node),
            "lambda" => self.lambda(node),
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => self.comprehension(node),
            "call" => self.call(node),
            "decorator" => self.children(node, Self::named),
            "type" => self.annotation(node),
            "type_alias_statement" => {
                if let Some(value) = node.child_by_field_name("right") {
                    self.annotation(value);
                }
            }
            "except_clause" => {
                let caught = node.child_by_field_name("value");
                self.children(node, |reader, child| {
                    if Some(child) == caught {
                        reader.classes(child);
                    } else {
                        reader.visit(child);
                    }
                });
            }
            "raise_statement" => {
                let cause = node.child_by_field_name("cause");
                self.children(node, |reader, child| {
                    if Some(child) == cause {
                        reader.visit(child);
                    } else {
                        reader.classes(child);
                    }
                });
            }
            "class_pattern" => self.children(node, |reader, child| {
                if child.kind() == "dotted_name" {
                    reader.named(child);
                } else {
                    reader.visit(child);
                }
            }),
            _ => self.children(node, Self::visit),
        }
    }

    fn children<'tree>(
        &mut self,
        node: tree_sitter::Node<'tree>,
        mut each: impl FnMut(&mut Self, tree_sitter::Node<'tree>),
    ) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            each(self, child);
        }
    }

    /// A position where a name can only mean a declaration.
    fn named(&mut self, node: tree_sitter::Node<'_>) {
        match dotted(node, self.text) {
            Some(name) => self.read(node, name),
            None => self.visit(node),
        }
    }

    /// A position that takes a class, or a tuple of classes.
    fn classes(&mut self, node: tree_sitter::Node<'_>) {
        match node.kind() {
            "tuple" | "parenthesized_expression" => self.children(node, Self::classes),
            // `except (A, B) as error`: the alias binds, the rest is caught.
            "as_pattern" => {
                if let Some(caught) = node.named_child(0) {
                    self.classes(caught);
                }
            }
            "subscript" => self.annotation(node),
            _ => self.named(node),
        }
    }

    /// A type annotation, and every name its subscripts and unions hold.
    fn annotation(&mut self, node: tree_sitter::Node<'_>) {
        match node.kind() {
            "identifier" | "attribute" => self.named(node),
            "type"
            | "generic_type"
            | "type_parameter"
            | "union_type"
            | "subscript"
            | "list"
            | "tuple"
            | "parenthesized_expression" => self.children(node, Self::annotation),
            "binary_operator"
                if node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "|") =>
            {
                self.children(node, Self::annotation);
            }
            "string" | "concatenated_string" => {}
            _ => self.visit(node),
        }
    }

    fn call(&mut self, node: tree_sitter::Node<'_>) {
        let function = node.child_by_field_name("function");
        let checks_class = function.is_some_and(|function| {
            function.kind() == "identifier"
                && matches!(text_of(function, self.text), "isinstance" | "issubclass")
        });
        if let Some(function) = function {
            self.named(function);
        }
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return;
        };
        if !checks_class {
            self.visit(arguments);
            return;
        }
        let mut cursor = arguments.walk();
        let positional = arguments
            .named_children(&mut cursor)
            .filter(|argument| argument.kind() != "comment");
        for (index, argument) in positional.enumerate() {
            if index == 1 && argument.kind() != "keyword_argument" {
                self.classes(argument);
            } else {
                self.visit(argument);
            }
        }
    }

    fn function(&mut self, node: tree_sitter::Node<'_>) {
        let type_scope = self.type_parameters(node);
        let parameters = node.child_by_field_name("parameters");
        if let Some(parameters) = parameters {
            self.visit(parameters);
        }
        if let Some(returns) = node.child_by_field_name("return_type") {
            self.visit(returns);
        }
        if let Some(body) = node.child_by_field_name("body") {
            let mut scope = Scope::new(ScopeKind::Function);
            if let Some(parameters) = parameters {
                scope.bind_parameters(parameters, self.text);
            }
            scope.bind_body(body, self.text);
            self.within(scope, |reader| reader.visit(body));
        }
        if type_scope {
            self.scopes.pop();
        }
    }

    fn class(&mut self, node: tree_sitter::Node<'_>) {
        let type_scope = self.type_parameters(node);
        if let Some(bases) = node.child_by_field_name("superclasses") {
            self.children(bases, |reader, base| match base.kind() {
                "keyword_argument" => {
                    let metaclass = base
                        .child_by_field_name("name")
                        .is_some_and(|name| text_of(name, reader.text) == "metaclass");
                    if let Some(value) = base.child_by_field_name("value") {
                        if metaclass {
                            reader.named(value);
                        } else {
                            reader.visit(value);
                        }
                    }
                }
                "list_splat" | "dictionary_splat" | "comment" => reader.visit(base),
                _ => reader.classes(base),
            });
        }
        if let Some(body) = node.child_by_field_name("body") {
            let mut scope = Scope::new(ScopeKind::Class);
            scope.bind_body(body, self.text);
            self.within(scope, |reader| reader.visit(body));
        }
        if type_scope {
            self.scopes.pop();
        }
    }

    /// Binds the type parameters of a generic definition (`def f[T: Base]`)
    /// for the whole definition and reads their bounds. Leaves the scope
    /// pushed and answers whether it did.
    fn type_parameters(&mut self, definition: tree_sitter::Node<'_>) -> bool {
        let Some(parameters) = definition.child_by_field_name("type_parameters") else {
            return false;
        };
        let mut scope = Scope::new(ScopeKind::Function);
        let mut bounds = Vec::new();
        let mut cursor = parameters.walk();
        for parameter in parameters.named_children(&mut cursor) {
            let Some(declared) = parameter.named_child(0) else {
                continue;
            };
            match declared.kind() {
                "identifier" => scope.bind_identifier(declared, self.text),
                "splat_type" | "constrained_type" => {
                    let mut parts = declared.walk();
                    for (index, part) in declared.named_children(&mut parts).enumerate() {
                        let name = if part.kind() == "type" {
                            part.named_child(0)
                        } else {
                            Some(part)
                        };
                        match name {
                            Some(name) if index == 0 && name.kind() == "identifier" => {
                                scope.bind_identifier(name, self.text);
                            }
                            _ => bounds.push(part),
                        }
                    }
                }
                _ => {}
            }
        }
        self.scopes.push(scope);
        for bound in bounds {
            self.annotation(bound);
        }
        true
    }

    fn lambda(&mut self, node: tree_sitter::Node<'_>) {
        let mut scope = Scope::new(ScopeKind::Function);
        if let Some(parameters) = node.child_by_field_name("parameters") {
            scope.bind_parameters(parameters, self.text);
        }
        self.within(scope, |reader| reader.children(node, Self::visit));
    }

    /// The first iterable of a comprehension is read in the scope around it;
    /// everything else in the comprehension's own, which binds its targets.
    fn comprehension(&mut self, node: tree_sitter::Node<'_>) {
        let mut scope = Scope::new(ScopeKind::Function);
        let mut first = None;
        let mut cursor = node.walk();
        for clause in node
            .named_children(&mut cursor)
            .filter(|child| child.kind() == "for_in_clause")
        {
            first.get_or_insert(clause);
            if let Some(target) = clause.child_by_field_name("left") {
                scope.bind_targets(target, self.text);
            }
        }
        let first_iterable = first.and_then(|clause| clause.child_by_field_name("right"));
        if let Some(iterable) = first_iterable {
            self.visit(iterable);
        }
        self.within(scope, |reader| {
            reader.children(node, |reader, child| {
                if Some(child) == first {
                    if let Some(target) = child.child_by_field_name("left") {
                        reader.visit(target);
                    }
                } else {
                    reader.visit(child);
                }
            });
        });
    }

    fn within(&mut self, scope: Scope, read: impl FnOnce(&mut Self)) {
        self.scopes.push(scope);
        read(self);
        self.scopes.pop();
    }

    fn read(&mut self, node: tree_sitter::Node<'_>, name: DottedName) {
        if let Some(head) = self.head(&name.head) {
            self.found.push(Reference {
                offset: node.start_byte(),
                name,
                head,
            });
        }
    }

    /// What binds `name` where the reader stands; None where a function or
    /// class around it binds it to a value. A class body's names count only
    /// in the class body itself.
    fn head(&self, name: &Identifier) -> Option<Head> {
        let innermost = self.scopes.len().checked_sub(1);
        for (depth, scope) in self.scopes.iter().enumerate().rev() {
            if scope.kind == ScopeKind::Class && Some(depth) != innermost {
                continue;
            }
            match scope.names.get(name) {
                Some(Local::Value) => return None,
                Some(Local::Imported(binding)) => return Some(Head::Imported(binding.clone())),
                None => {}
            }
        }
        Some(Head::Module)
    }
}

/// The name an expression writes when it is a bare name followed by nothing
/// but attributes.
fn dotted(node: tree_sitter::Node<'_>, text: &str) -> Option<DottedName> {
    match node.kind() {
        "identifier" => Some(DottedName {
            head: Identifier::new(text_of(node, text))?,
            members: Vec::new(),
        }),
        "attribute" => {
            let mut name = dotted(node.child_by_field_name("object")?, text)?;
            name.members.push(Identifier::new(text_of(
                node.child_by_field_name("attribute")?,
                text,
            ))?);
            Some(name)
        }
        "dotted_name" => {
            let mut cursor = node.walk();
            let mut segments = node
                .named_children(&mut cursor)
                .filter(|segment| segment.kind() == "identifier")
                .map(|segment| Identifier::new(text_of(segment, text)));
            Some(DottedName {
                head: segments.next()??,
                members: segments.collect::<Option<_>>()?,
            })
        }
        _ => None,
    }
}
