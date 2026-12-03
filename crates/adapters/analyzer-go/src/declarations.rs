//! Top-level declarations of one source file, the methods written for its
//! types, and what the package they sit in offers to the rest of the project.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use cutaway_architecture::{DeclarationKind, ElementName};
use cutaway_inspection::ports::source_analyzer::{Declaration, DeclarationRef, Enclosing};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourcePath};

/// One top-level function or type and how far it reaches.
#[derive(Debug, Clone)]
pub struct TopLevel {
    pub reference: DeclarationRef,
    /// True when the name starts with an upper-case letter: Go's own rule
    /// for what leaves the package. An unexported declaration is the
    /// package's internals - code of the same package may name it, but the
    /// architecture shows the package directory, not the item.
    pub exported: bool,
    /// The byte range the declaration covers, so a reference found inside it
    /// attributes to the declaration rather than to the whole file.
    pub span: Range<usize>,
}

impl TopLevel {
    /// The declaration as it stands in the tree: directly in its file.
    pub fn declaration(&self) -> Declaration {
        Declaration {
            file: self.reference.file.clone(),
            kind: self.reference.kind,
            name: self.reference.name.clone(),
            enclosing: None,
        }
    }
}

/// An exported method of an exported same-file type. It is a declaration of
/// its own, written inside the type its receiver extends and named
/// `Type.Method`, so that same-named methods of different types stay apart.
/// Go forbids a type two same-named methods, so the name is collision-free.
#[derive(Debug, Clone)]
pub struct Method {
    pub reference: DeclarationRef,
    /// The type the method extends, declared in the same file.
    pub receiver: DeclarationRef,
    pub span: Range<usize>,
}

impl Method {
    /// The declaration as it stands in the tree: inside its receiver type.
    pub fn declaration(&self) -> Declaration {
        Declaration {
            file: self.reference.file.clone(),
            kind: self.reference.kind,
            name: self.reference.name.clone(),
            enclosing: Some(Enclosing {
                kind: self.receiver.kind,
                name: self.receiver.name.clone(),
            }),
        }
    }
}

/// What the index answers about one declared name.
#[derive(Debug)]
pub struct IndexedDeclaration {
    pub reference: DeclarationRef,
    pub exported: bool,
}

/// Looks up a top-level declaration by the package directory that declares
/// it and by name, so that a qualified reference resolves onto the declared
/// item. The key is the directory rather than the file because the files of
/// one Go package share a single namespace: an importer names the package
/// and never learns which file answered.
///
/// Unexported declarations are indexed too: resolution must know that the
/// name lands in this package, even though the item itself stays out of the
/// architecture. When one name is declared twice in a package, the first
/// declaration in source order answers.
#[derive(Debug, Default)]
pub struct DeclarationIndex(BTreeMap<DirectoryPath, BTreeMap<String, IndexedDeclaration>>);

impl DeclarationIndex {
    pub fn add(&mut self, package: &DirectoryPath, declarations: &[TopLevel]) {
        let by_name = self.0.entry(package.clone()).or_default();
        for declaration in declarations {
            by_name
                .entry(declaration.reference.name.as_str().to_owned())
                .or_insert_with(|| IndexedDeclaration {
                    reference: declaration.reference.clone(),
                    exported: declaration.exported,
                });
        }
    }

    pub fn declaration(&self, package: &DirectoryPath, name: &str) -> Option<&IndexedDeclaration> {
        self.0.get(package)?.get(name)
    }
}

/// The top-level functions and types a file declares.
///
/// Methods carry a receiver and belong to the type they extend, not to the
/// package's namespace; [`methods`] declares them inside their type.
/// Constants and variables stay out: the architecture speaks about
/// behaviour and shape, not about values.
pub fn top_level(root: tree_sitter::Node<'_>, text: &str, path: &SourcePath) -> Vec<TopLevel> {
    let mut cursor = root.walk();
    let mut declarations = Vec::new();
    for node in root.named_children(&mut cursor) {
        match node.kind() {
            "function_declaration" => {
                if let Some(declared) = declared(node, text, path, DeclarationKind::Function) {
                    declarations.push(declared);
                }
            }
            // One `type ( ... )` block declares several types, each in its
            // own spec; a lone `type X = Y` is an alias spec.
            "type_declaration" => {
                let mut specs = node.walk();
                for spec in node.named_children(&mut specs) {
                    if !matches!(spec.kind(), "type_spec" | "type_alias") {
                        continue;
                    }
                    if let Some(declared) = declared(spec, text, path, DeclarationKind::Type) {
                        declarations.push(declared);
                    }
                }
            }
            _ => {}
        }
    }
    declarations
}

fn declared(
    node: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    kind: DeclarationKind,
) -> Option<TopLevel> {
    let name = node
        .child_by_field_name("name")?
        .utf8_text(text.as_bytes())
        .expect("node ranges lie within the parsed text");
    Some(TopLevel {
        reference: DeclarationRef {
            file: path.clone(),
            kind,
            name: ElementName::new(name).expect("a parsed identifier is never empty"),
        },
        exported: is_exported(name),
        span: node.byte_range(),
    })
}

/// The exported methods the file declares for its exported types.
pub fn methods(
    root: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    declarations: &[TopLevel],
) -> Vec<Method> {
    let exported_types = ExportedTypes::of(declarations);
    let mut found = Vec::new();
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        let Some((method_name, extended)) = exported_types.extended_by(node, text) else {
            continue;
        };
        if !is_exported(&method_name) {
            continue;
        }
        found.push(Method {
            reference: DeclarationRef {
                file: path.clone(),
                kind: DeclarationKind::Function,
                name: ElementName::new(format!("{}.{method_name}", extended.reference.name))
                    .expect("a qualified name is never empty"),
            },
            receiver: extended.reference.clone(),
            span: node.byte_range(),
        });
    }
    found
}

/// Which declaration speaks for each part of the file, so a reference
/// attributes to the declaration that writes it rather than to the whole
/// file. Only declarations that stand in the tree speak: an unexported one
/// is no element, so what it references honestly belongs to the file.
/// Anything outside every speaking span - the package clause, the imports,
/// top-level code, the bodies of unexported declarations - is the file's
/// own.
///
/// The spans never overlap: each is a top-level declaration of the file or
/// one type spec of a `type ( ... )` block, so they are ordered by where
/// they start.
#[derive(Debug, Default)]
pub struct Attributions(Vec<(Range<usize>, DeclarationRef)>);

impl Attributions {
    /// The declaration whose span covers the offset: the last span starting
    /// at or before it, when that one reaches past it.
    pub fn speaker_at(&self, offset: usize) -> Option<&DeclarationRef> {
        let starting_before = self.0.partition_point(|(span, _)| span.start <= offset);
        let (span, declaration) = self.0.get(starting_before.checked_sub(1)?)?;
        span.contains(&offset).then_some(declaration)
    }
}

/// Reads the file's speaking spans: every exported top-level declaration,
/// every method the file declares, and every remaining method whose receiver
/// is an exported same-file type. Go attaches behaviour to a type in
/// declarations that stand apart from the type's own, so what an unexported
/// method writes is still the receiver type's coupling; an exported method
/// is a declaration of its own and speaks for itself. A method whose
/// receiver is unexported, or is declared in another file of the package,
/// speaks for no declaration of this file, and its references stay the
/// file's.
pub fn attributions(
    root: tree_sitter::Node<'_>,
    text: &str,
    declarations: &[TopLevel],
    methods: &[Method],
) -> Attributions {
    let mut spans: Vec<(Range<usize>, DeclarationRef)> = declarations
        .iter()
        .filter(|declaration| declaration.exported)
        .map(|declaration| (declaration.span.clone(), declaration.reference.clone()))
        .collect();
    for method in methods {
        spans.push((method.span.clone(), method.reference.clone()));
    }
    let method_spans: BTreeSet<(usize, usize)> = methods
        .iter()
        .map(|method| (method.span.start, method.span.end))
        .collect();
    let exported_types = ExportedTypes::of(declarations);
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        if method_spans.contains(&(node.start_byte(), node.end_byte())) {
            continue;
        }
        let Some((_, extended)) = exported_types.extended_by(node, text) else {
            continue;
        };
        spans.push((node.byte_range(), extended.reference.clone()));
    }
    spans.sort_by_key(|(span, _)| span.start);
    Attributions(spans)
}

/// Go's rule for what leaves the package: a name starting with an
/// upper-case letter.
fn is_exported(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// The exported types of one file by name. When one name declares several,
/// the first in source order answers.
struct ExportedTypes<'a>(BTreeMap<&'a str, &'a TopLevel>);

impl<'a> ExportedTypes<'a> {
    fn of(declarations: &'a [TopLevel]) -> Self {
        let mut by_name = BTreeMap::new();
        for declaration in declarations {
            if declaration.exported && declaration.reference.kind == DeclarationKind::Type {
                by_name
                    .entry(declaration.reference.name.as_str())
                    .or_insert(declaration);
            }
        }
        Self(by_name)
    }

    /// The method name and the exported same-file type a method declaration
    /// extends, when its receiver names one.
    fn extended_by(
        &self,
        node: tree_sitter::Node<'_>,
        text: &str,
    ) -> Option<(String, &'a TopLevel)> {
        if node.kind() != "method_declaration" {
            return None;
        }
        let receiver = receiver_type(node)?;
        let receiver_name = receiver
            .utf8_text(text.as_bytes())
            .expect("node ranges lie within the parsed text");
        let extended = self.0.get(receiver_name).copied()?;
        let method_name = node
            .child_by_field_name("name")?
            .utf8_text(text.as_bytes())
            .expect("node ranges lie within the parsed text")
            .to_owned();
        Some((method_name, extended))
    }
}

/// The type a method extends, as the identifier that names it. `func (c
/// *Config)` and `func (s *Set[T])` both extend the plain type: the pointer
/// and the type parameters say how the method is called, not whose behaviour
/// it holds.
fn receiver_type(method: tree_sitter::Node<'_>) -> Option<tree_sitter::Node<'_>> {
    let receiver = method.child_by_field_name("receiver")?;
    let mut cursor = receiver.walk();
    let parameter = receiver
        .named_children(&mut cursor)
        .find(|node| node.kind() == "parameter_declaration")?;
    let mut base = parameter.child_by_field_name("type")?;
    if base.kind() == "pointer_type" {
        base = base.named_child(0)?;
    }
    if base.kind() == "generic_type" {
        base = base.child_by_field_name("type")?;
    }
    (base.kind() == "type_identifier").then_some(base)
}
