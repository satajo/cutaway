//! Top-level declarations of one source file, and which of them the file
//! exports.
//!
//! Export is the ecosystem's own rule for what leaves a file. An exported
//! declaration stands in the picture inside its file; an unexported one is
//! the file's internals, and a name that resolves onto it ends at the file.

use std::collections::BTreeMap;
use std::ops::Range;

use cutaway_architecture::{DeclarationKind, ElementName};
use cutaway_inspection::ports::source_analyzer::{self, DeclarationRef, Enclosing};
use cutaway_inspection::ports::source_tree::SourcePath;

use crate::text_of;

/// One top-level declaration and how far it reaches.
#[derive(Debug, Clone)]
pub struct Declaration {
    /// The declaration as the analyzer states it, written directly in its
    /// file.
    pub stated: source_analyzer::Declaration,
    pub exported: bool,
    /// The byte range the declaration covers, so a reference found inside it
    /// attributes to the declaration rather than to the whole file.
    pub span: Range<usize>,
}

/// What one file declares and hands out.
#[derive(Debug, Default)]
pub struct FileSurface {
    pub declarations: Vec<Declaration>,
    /// The local name the file's `export default` names, when it names one.
    /// An anonymous default names nothing a consumer could land on.
    pub default_export: Option<String>,
}

/// One declaration living inside another: a public method of an exported
/// class, enclosed by the class that declares it.
#[derive(Debug, Clone)]
pub struct NestedDeclaration {
    /// The declaration as the analyzer states it, its enclosing class named.
    pub stated: source_analyzer::Declaration,
    pub span: Range<usize>,
}

/// The public methods the file's exported classes declare. Each is a
/// declaration inside its class, named `Class.name` so that same-named
/// methods of different classes stay distinct; a static and an instance
/// method sharing a name collapse to the first, as duplicate names do
/// elsewhere. A `#name` or `private`-modifier member is the class's
/// internals and declares nothing.
pub fn nested(
    root: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    declarations: &[Declaration],
) -> Vec<NestedDeclaration> {
    // When one name declares several exported types, the first in source
    // order holds the methods.
    let mut exported_types: BTreeMap<&str, &Declaration> = BTreeMap::new();
    for declaration in declarations {
        if declaration.exported && declaration.stated.kind == DeclarationKind::Type {
            exported_types
                .entry(declaration.stated.name.as_str())
                .or_insert(declaration);
        }
    }
    let mut found = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for class in class_nodes(root) {
        let Some(name_node) = class.child_by_field_name("name") else {
            continue;
        };
        let class_name = text_of(name_node, text);
        let Some(holder) = exported_types.get(class_name.as_str()) else {
            continue;
        };
        let Some(body) = class.child_by_field_name("body") else {
            continue;
        };
        let mut members = body.walk();
        for member in body.named_children(&mut members) {
            if !matches!(
                member.kind(),
                "method_definition" | "method_signature" | "abstract_method_signature"
            ) || is_private_member(member, text)
            {
                continue;
            }
            let Some(name) = member
                .child_by_field_name("name")
                .filter(|name| name.kind() == "property_identifier")
            else {
                continue;
            };
            let name = ElementName::new(format!("{class_name}.{}", text_of(name, text)))
                .expect("a qualified name is never empty");
            if !seen.insert(name.clone()) {
                continue;
            }
            found.push(NestedDeclaration {
                stated: source_analyzer::Declaration {
                    file: path.clone(),
                    kind: DeclarationKind::Function,
                    name,
                    enclosing: Some(Enclosing {
                        kind: holder.stated.kind,
                        name: holder.stated.name.clone(),
                    }),
                },
                span: member.byte_range(),
            });
        }
    }
    found
}

/// The class declarations of the file's top level, unwrapped from the export
/// and `declare` statements around them.
fn class_nodes(root: tree_sitter::Node<'_>) -> Vec<tree_sitter::Node<'_>> {
    let mut classes = Vec::new();
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        let candidate = match node.kind() {
            "export_statement" | "ambient_declaration" => {
                node.child_by_field_name("declaration").or_else(|| {
                    let mut children = node.walk();
                    node.named_children(&mut children).find(|child| {
                        matches!(
                            child.kind(),
                            "class_declaration" | "abstract_class_declaration"
                        )
                    })
                })
            }
            _ => Some(node),
        };
        let Some(candidate) = candidate else {
            continue;
        };
        if matches!(
            candidate.kind(),
            "class_declaration" | "abstract_class_declaration"
        ) {
            classes.push(candidate);
        }
    }
    classes
}

/// Whether a class member keeps to itself: a `#name` never leaves the class,
/// and a `private` modifier says the same in TypeScript's words.
fn is_private_member(member: tree_sitter::Node<'_>, text: &str) -> bool {
    if member
        .child_by_field_name("name")
        .is_some_and(|name| name.kind() == "private_property_identifier")
    {
        return true;
    }
    let mut cursor = member.walk();
    member
        .children(&mut cursor)
        .any(|child| child.kind() == "accessibility_modifier" && text_of(child, text) == "private")
}

/// Which declaration speaks for each part of the file, so a reference
/// attributes to the declaration that writes it rather than to the whole
/// file. Only exported declarations speak: an unexported one stands nowhere
/// in the picture, so what it references honestly belongs to the file.
/// Anything outside every speaking span - import statements, top-level code,
/// the bodies of unexported declarations - is the file's own.
///
/// A TypeScript declaration carries everything it owns inside its own node: a
/// class holds its methods, an interface its members, a `const` its arrow
/// function. Nothing attaches behaviour to a declaration from elsewhere in the
/// file, so the declaration spans alone answer, and a method's span nests
/// inside its class's.
///
/// The spans nest two deep at most. The top-level declarations stand side by
/// side: each is a statement of the file or one declarator of it. The
/// methods stand side by side inside the classes that declare them.
#[derive(Debug, Default)]
pub struct Attributions {
    top_level: SpanLayer,
    methods: SpanLayer,
}

impl Attributions {
    pub fn of(declarations: &[Declaration], nested: &[NestedDeclaration]) -> Self {
        Self {
            top_level: SpanLayer::new(
                declarations
                    .iter()
                    .filter(|declaration| declaration.exported)
                    .map(|declaration| (declaration.span.clone(), declaration.stated.reference()))
                    .collect(),
            ),
            methods: SpanLayer::new(
                nested
                    .iter()
                    .map(|declaration| (declaration.span.clone(), declaration.stated.reference()))
                    .collect(),
            ),
        }
    }

    /// The innermost declaration whose span covers the offset: a public
    /// method's span lies inside its class's, and the nearest enclosing
    /// declaration is the one that writes the reference. What a private
    /// member writes stays the class's own, since only public methods carry
    /// spans of their own.
    pub fn speaker_at(&self, offset: usize) -> Option<&DeclarationRef> {
        self.methods
            .covering(offset)
            .or_else(|| self.top_level.covering(offset))
    }
}

/// Spans of a file that never overlap, ordered by where they start.
#[derive(Debug, Default)]
struct SpanLayer(Vec<(Range<usize>, DeclarationRef)>);

impl SpanLayer {
    fn new(mut spans: Vec<(Range<usize>, DeclarationRef)>) -> Self {
        spans.sort_by_key(|(span, _)| span.start);
        Self(spans)
    }

    /// The declaration whose span covers the offset: the last span starting
    /// at or before it, when that one reaches past it.
    fn covering(&self, offset: usize) -> Option<&DeclarationRef> {
        let starting_before = self.0.partition_point(|(span, _)| span.start <= offset);
        let (span, declaration) = self.0.get(starting_before.checked_sub(1)?)?;
        span.contains(&offset).then_some(declaration)
    }
}

/// What the index answers about one declared name.
#[derive(Debug)]
pub struct IndexedDeclaration {
    pub reference: DeclarationRef,
    pub exported: bool,
}

/// Looks up a top-level declaration of a file by name, so that an imported
/// name resolves onto the declaration. Unexported declarations are indexed
/// too: resolution must know that the name ends in this file, even though
/// the declaration itself stays out of the picture. When one name is
/// declared twice in a file, the first declaration in source order answers.
#[derive(Debug, Default)]
pub struct DeclarationIndex {
    /// file -> declared name -> the declaration.
    by_name: BTreeMap<SourcePath, BTreeMap<String, IndexedDeclaration>>,
    defaults: BTreeMap<SourcePath, String>,
}

impl DeclarationIndex {
    pub fn add(&mut self, path: &SourcePath, surface: &FileSurface) {
        let by_name = self.by_name.entry(path.clone()).or_default();
        for declaration in &surface.declarations {
            by_name
                .entry(declaration.stated.name.as_str().to_owned())
                .or_insert_with(|| IndexedDeclaration {
                    reference: declaration.stated.reference(),
                    exported: declaration.exported,
                });
        }
        if let Some(name) = &surface.default_export {
            self.defaults.insert(path.clone(), name.clone());
        }
    }

    pub fn declaration(&self, path: &SourcePath, name: &str) -> Option<&IndexedDeclaration> {
        self.by_name.get(path)?.get(name)
    }

    /// The local declaration the file exports as its default.
    pub fn default_export(&self, path: &SourcePath) -> Option<&str> {
        self.defaults.get(path).map(String::as_str)
    }
}

/// The functions and types a file declares at its top level, and which of
/// them it exports.
///
/// A file exports in three ways, and all three end here: on the declaration
/// itself, through a list that names declarations made earlier, and through
/// the `CommonJS` exports object a file assigns to.
pub fn top_level(root: tree_sitter::Node<'_>, text: &str, path: &SourcePath) -> FileSurface {
    let mut surface = FileSurface::default();
    // An export list may name a declaration written further up or further
    // down the file, so the exported names are applied once the file is read.
    let mut exported_names = Vec::new();
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        match node.kind() {
            "export_statement" => statement(node, text, path, &mut surface, &mut exported_names),
            "expression_statement" => {
                commonjs(
                    node,
                    text,
                    path,
                    &mut surface.declarations,
                    &mut exported_names,
                );
            }
            _ => surface
                .declarations
                .extend(declared(node, text, path, false)),
        }
    }
    // A name exports the first declaration in source order binding it.
    let mut first_binding: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, declaration) in surface.declarations.iter().enumerate() {
        first_binding
            .entry(declaration.stated.name.as_str())
            .or_insert(index);
    }
    let exported: Vec<usize> = exported_names
        .iter()
        .filter_map(|name| first_binding.get(name.as_str()).copied())
        .collect();
    for index in exported {
        surface.declarations[index].exported = true;
    }
    surface
}

fn statement(
    node: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    surface: &mut FileSurface,
    exported_names: &mut Vec<String>,
) {
    if let Some(declaration) = node.child_by_field_name("declaration") {
        let declared = declared(declaration, text, path, true);
        if exports_default(node)
            && let Some(first) = declared.first()
        {
            surface.default_export = Some(first.stated.name.as_str().to_owned());
        }
        surface.declarations.extend(declared);
        return;
    }
    // `export default f` hands out a declaration the file made elsewhere; an
    // anonymous default (`export default () => {}`) declares nothing at all.
    if let Some(value) = node.child_by_field_name("value") {
        if value.kind() == "identifier" {
            let name = text_of(value, text);
            surface.default_export = Some(name.clone());
            exported_names.push(name);
        }
        return;
    }
    // `export { a, b as c }` without a source names local declarations; the
    // same statement with a source is a re-export and declares nothing here.
    if node.child_by_field_name("source").is_some() {
        return;
    }
    for specifier in export_specifiers(node) {
        let Some(name) = specifier
            .child_by_field_name("name")
            .map(|n| text_of(n, text))
        else {
            continue;
        };
        if specifier
            .child_by_field_name("alias")
            .is_some_and(|alias| text_of(alias, text) == "default")
        {
            surface.default_export = Some(name.clone());
        }
        exported_names.push(name);
    }
}

/// The declarations one syntactic declaration makes, empty for the forms that
/// declare no function and no type.
fn declared(
    node: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    exported: bool,
) -> Vec<Declaration> {
    let kind = match node.kind() {
        "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "generator_function_signature" => DeclarationKind::Function,
        "class_declaration"
        | "abstract_class_declaration"
        | "interface_declaration"
        | "type_alias_declaration"
        | "enum_declaration" => DeclarationKind::Type,
        // `declare` only states that the declaration inside it exists
        // elsewhere; what it names is the same declaration.
        "ambient_declaration" => {
            let mut cursor = node.walk();
            return node
                .named_children(&mut cursor)
                .flat_map(|child| declared(child, text, path, exported))
                .collect();
        }
        "lexical_declaration" | "variable_declaration" => {
            return bound_functions(node, text, path, exported);
        }
        _ => return Vec::new(),
    };
    let Some(name) = node.child_by_field_name("name") else {
        return Vec::new();
    };
    vec![declaration(
        path,
        kind,
        &text_of(name, text),
        exported,
        node.byte_range(),
    )]
}

/// The functions a `const`, `let`, or `var` binds. Modern JavaScript writes
/// most functions this way, so a binding holding one is a function of the
/// file. A binding holding anything else is a value, and the architecture
/// speaks about behaviour and shape rather than values.
fn bound_functions(
    node: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    exported: bool,
) -> Vec<Declaration> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == "variable_declarator")
        .filter_map(|declarator| {
            let name = declarator
                .child_by_field_name("name")
                .filter(|name| name.kind() == "identifier")?;
            let value = declarator.child_by_field_name("value")?;
            if !is_function(value) {
                return None;
            }
            Some(declaration(
                path,
                DeclarationKind::Function,
                &text_of(name, text),
                exported,
                declarator.byte_range(),
            ))
        })
        .collect()
}

/// The declarations a `CommonJS` file hands out. `CommonJS` has no export
/// syntax: a module builds its exports object by assignment.
/// `exports.Name = f` and `module.exports.Name = f` declare one function or
/// type each, while `module.exports = { a, b }` hands out declarations the
/// file made already.
fn commonjs(
    node: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    declarations: &mut Vec<Declaration>,
    exported_names: &mut Vec<String>,
) {
    let mut cursor = node.walk();
    let Some(assignment) = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "assignment_expression")
    else {
        return;
    };
    let (Some(left), Some(right)) = (
        assignment.child_by_field_name("left"),
        assignment.child_by_field_name("right"),
    ) else {
        return;
    };
    if is_module_exports(left, text) {
        if right.kind() == "object" {
            exported_names.extend(handed_out(right, text));
        }
        return;
    }
    let (Some(object), Some(property)) = (
        left.child_by_field_name("object"),
        left.child_by_field_name("property"),
    ) else {
        return;
    };
    if !(is_named(object, text, "exports") || is_module_exports(object, text)) {
        return;
    }
    let kind = if is_function(right) {
        DeclarationKind::Function
    } else if matches!(right.kind(), "class" | "class_declaration") {
        DeclarationKind::Type
    } else {
        return;
    };
    // The assigned value is the declaration: what it writes is the
    // declaration's, and the name it is filed under sits outside it.
    declarations.push(declaration(
        path,
        kind,
        &text_of(property, text),
        true,
        right.byte_range(),
    ));
}

/// The local names an exports object hands out: `{ a, b }` names `a` and `b`,
/// `{ c: d }` names `d`.
fn handed_out(object: tree_sitter::Node<'_>, text: &str) -> Vec<String> {
    let mut cursor = object.walk();
    object
        .named_children(&mut cursor)
        .filter_map(|property| match property.kind() {
            "shorthand_property_identifier" => Some(text_of(property, text)),
            "pair" => property
                .child_by_field_name("value")
                .filter(|value| value.kind() == "identifier")
                .map(|value| text_of(value, text)),
            _ => None,
        })
        .collect()
}

fn is_function(node: tree_sitter::Node<'_>) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "generator_function"
    )
}

fn is_named(node: tree_sitter::Node<'_>, text: &str, name: &str) -> bool {
    node.kind() == "identifier" && text_of(node, text) == name
}

fn is_module_exports(node: tree_sitter::Node<'_>, text: &str) -> bool {
    node.kind() == "member_expression"
        && node
            .child_by_field_name("object")
            .is_some_and(|object| is_named(object, text, "module"))
        && node
            .child_by_field_name("property")
            .is_some_and(|property| text_of(property, text) == "exports")
}

/// Whether an export statement hands its declaration out as the default.
fn exports_default(node: tree_sitter::Node<'_>) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .any(|child| child.kind() == "default")
}

fn export_specifiers(node: tree_sitter::Node<'_>) -> Vec<tree_sitter::Node<'_>> {
    let mut cursor = node.walk();
    let Some(clause) = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "export_clause")
    else {
        return Vec::new();
    };
    let mut specifiers = clause.walk();
    clause
        .named_children(&mut specifiers)
        .filter(|child| child.kind() == "export_specifier")
        .collect()
}

fn declaration(
    path: &SourcePath,
    kind: DeclarationKind,
    name: &str,
    exported: bool,
    span: Range<usize>,
) -> Declaration {
    Declaration {
        stated: source_analyzer::Declaration {
            file: path.clone(),
            kind,
            name: ElementName::new(name).expect("a parsed identifier is never empty"),
            enclosing: None,
        },
        exported,
        span,
    }
}
