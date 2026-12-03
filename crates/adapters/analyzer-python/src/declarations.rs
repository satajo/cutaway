//! What one `.py` file declares, which declaration speaks for each part of
//! it, and the index that resolves a name onto a declaration.
//!
//! At the top level of a file, as [`crate::top_level`] reads it, a class is a
//! type and a function, decorated or not and `async` or not, is a function.
//! A method of a class is a function inside the class, named `Class.method`.
//! A name starting with an underscore is the module's or the class's own by
//! convention: it is indexed, so a name resolving onto it is known to end at
//! its file, but never declared. Anything nested deeper - a
//! class inside a class, a function inside a function - is the internals of
//! what holds it.
//!
//! Python binds one name as often as it likes: both arms of an `if`, each
//! `@overload`, a property and its setter. A name stands once per file and
//! kind, and the first binding in source order answers, for what is declared
//! and for what an imported name resolves to. Every binding of the name
//! speaks as that one declaration.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use cutaway_architecture::{DeclarationKind, ElementName};
use cutaway_inspection::ports::source_analyzer::{Declaration, DeclarationRef, Enclosing};
use cutaway_inspection::ports::source_tree::SourcePath;
use cutaway_syntax_treesitter::text_of;

use crate::modules::Identifier;
use crate::top_level;

/// Everything a file declares, and every top-level binding resolution needs.
#[derive(Debug, Default)]
pub struct FileDeclarations {
    /// What stands in the picture: the public top-level classes and
    /// functions and the public methods of the public classes, each once.
    pub declared: Vec<Declaration>,
    /// Every top-level class and function, private ones included, in source
    /// order.
    pub top_level: Vec<TopLevel>,
    /// Which declaration speaks for each part of the file.
    pub attributions: Attributions,
}

/// One top-level class or function.
#[derive(Debug, Clone)]
pub struct TopLevel {
    pub name: Identifier,
    pub reference: DeclarationRef,
}

/// One class or function a statement defines, before it is stated.
struct Definition<'tree> {
    kind: DeclarationKind,
    name: Identifier,
    node: tree_sitter::Node<'tree>,
    /// The whole statement, decorators included: what the definition writes.
    span: Range<usize>,
}

pub fn read(root: tree_sitter::Node<'_>, text: &str, path: &SourcePath) -> FileDeclarations {
    let definitions = top_level::statements(root)
        .into_iter()
        .filter_map(|statement| definition(statement, text));

    let mut declarations = FileDeclarations::default();
    let mut stated = BTreeSet::new();
    let mut speakers = Vec::new();
    for definition in definitions {
        let reference = DeclarationRef {
            file: path.clone(),
            kind: definition.kind,
            name: element_name(definition.name.as_str()),
        };
        declarations.top_level.push(TopLevel {
            name: definition.name.clone(),
            reference: reference.clone(),
        });
        if definition.name.is_private() {
            continue;
        }
        let first = stated.insert(reference.clone());
        if first {
            declarations.declared.push(Declaration {
                file: path.clone(),
                kind: reference.kind,
                name: reference.name.clone(),
                enclosing: None,
            });
        }
        let mut members = Vec::new();
        if definition.kind == DeclarationKind::Type {
            for (method, span) in methods(definition.node, text, path, &reference.name) {
                let method_reference = method.reference();
                if first && stated.insert(method_reference.clone()) {
                    declarations.declared.push(method);
                }
                if stated.contains(&method_reference) {
                    members.push((span, method_reference));
                }
            }
        }
        speakers.push((
            definition.span,
            Speaker {
                declaration: reference,
                members: Spans::new(members),
            },
        ));
    }
    declarations.attributions = Attributions(Spans::new(speakers));
    declarations
}

/// The class or function one statement defines, through its decorators.
fn definition<'tree>(statement: tree_sitter::Node<'tree>, text: &str) -> Option<Definition<'tree>> {
    let node = if statement.kind() == "decorated_definition" {
        statement.child_by_field_name("definition")?
    } else {
        statement
    };
    let kind = match node.kind() {
        "class_definition" => DeclarationKind::Type,
        "function_definition" => DeclarationKind::Function,
        _ => return None,
    };
    Some(Definition {
        kind,
        name: Identifier::new(text_of(node.child_by_field_name("name")?, text))?,
        node,
        span: statement.byte_range(),
    })
}

/// The public methods a class defines directly in its body, in source order,
/// each with the span it writes. A name bound twice appears twice.
fn methods(
    class: tree_sitter::Node<'_>,
    text: &str,
    path: &SourcePath,
    class_name: &ElementName,
) -> Vec<(Declaration, Range<usize>)> {
    let Some(body) = class.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter_map(|member| definition(member, text))
        .filter(|method| method.kind == DeclarationKind::Function && !method.name.is_private())
        .map(|method| {
            (
                Declaration {
                    file: path.clone(),
                    kind: DeclarationKind::Function,
                    name: element_name(&format!("{class_name}.{}", method.name.as_str())),
                    enclosing: Some(Enclosing {
                        kind: DeclarationKind::Type,
                        name: class_name.clone(),
                    }),
                },
                method.span,
            )
        })
        .collect()
}

fn element_name(text: &str) -> ElementName {
    ElementName::new(text).expect("an identifier is never empty")
}

/// Which declaration speaks for each part of the file, so a name used
/// inside a declaration starts at that declaration rather than at the whole
/// file. A public top-level class or function speaks for everything its
/// statement writes, decorators included; a public method of a public class
/// speaks for itself inside it, and the rest of the class body - its
/// private methods among it - speaks as the class. Nothing else speaks: a
/// private declaration stands nowhere in the picture, and what it writes is
/// its file's own, as is top-level code.
#[derive(Debug, Default)]
pub struct Attributions(Spans<Speaker>);

#[derive(Debug)]
struct Speaker {
    declaration: DeclarationRef,
    /// The public methods of a class.
    members: Spans<DeclarationRef>,
}

impl Attributions {
    /// The declaration that speaks for the byte at `offset`; None where the
    /// file speaks for itself.
    pub fn speaker_at(&self, offset: usize) -> Option<&DeclarationRef> {
        let speaker = self.0.at(offset)?;
        Some(speaker.members.at(offset).unwrap_or(&speaker.declaration))
    }
}

/// Disjoint byte ranges of one file, each carrying a value, ordered so that
/// the range covering an offset is found by search.
#[derive(Debug)]
struct Spans<T>(Vec<(Range<usize>, T)>);

impl<T> Default for Spans<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Spans<T> {
    /// Statements of one block never overlap, so their spans are disjoint.
    fn new(mut spans: Vec<(Range<usize>, T)>) -> Self {
        spans.sort_by_key(|(span, _)| span.start);
        Self(spans)
    }

    fn at(&self, offset: usize) -> Option<&T> {
        let after = self.0.partition_point(|(span, _)| span.start <= offset);
        let (span, value) = self.0.get(after.checked_sub(1)?)?;
        span.contains(&offset).then_some(value)
    }
}

/// What the index answers for one name at the top level of a file.
#[derive(Debug)]
pub struct IndexedDeclaration {
    pub reference: DeclarationRef,
    /// Whether the declaration stands in the picture; a private one ends an
    /// import of it at its file.
    pub public: bool,
}

/// The top-level declarations of every file by name, private ones
/// included. A name bound as a class and as a function answers with the
/// first binding in source order.
#[derive(Debug, Default)]
pub struct DeclarationIndex(BTreeMap<SourcePath, BTreeMap<Identifier, IndexedDeclaration>>);

impl DeclarationIndex {
    pub fn add(&mut self, path: &SourcePath, top_level: &[TopLevel]) {
        let by_name = self.0.entry(path.clone()).or_default();
        for declaration in top_level {
            by_name
                .entry(declaration.name.clone())
                .or_insert_with(|| IndexedDeclaration {
                    reference: declaration.reference.clone(),
                    public: !declaration.name.is_private(),
                });
        }
    }

    pub fn declaration(&self, path: &SourcePath, name: &Identifier) -> Option<&IndexedDeclaration> {
        self.0.get(path)?.get(name)
    }
}
