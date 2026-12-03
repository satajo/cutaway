//! The declarations of one source file.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use cutaway_architecture::{DeclarationKind, ElementName};
use cutaway_inspection::ports::source_analyzer::{Declaration, DeclarationRef, Enclosing};
use cutaway_inspection::ports::source_tree::SourcePath;

/// One top-level declaration and how far it reaches.
#[derive(Debug, Clone)]
pub struct TopLevel {
    pub kind: DeclarationKind,
    pub name: ElementName,
    /// True when the declaration carries a visibility modifier (`pub`,
    /// `pub(crate)`, ...): the item belongs to the module's surface. A bare
    /// declaration is the module's internals - other modules of the same
    /// crate may still name it, but the architecture shows the file, not the
    /// item.
    pub public: bool,
    /// The byte range the declaration covers, so a reference found inside
    /// it attributes to the declaration rather than to the whole file.
    pub span: Range<usize>,
}

/// One public method or associated function of a public type, declared in
/// an inherent `impl` block of the type's own file. It stands inside the
/// type, named `Type::method`.
#[derive(Debug, Clone)]
pub struct Method {
    /// The name of the type whose `impl` block declares the method.
    pub holder: ElementName,
    /// The method's own name, as a path continuing past the type writes it.
    pub simple_name: String,
    pub span: Range<usize>,
}

impl Method {
    /// The qualified name the method stands under: `Config::new`.
    pub fn name(&self) -> ElementName {
        ElementName::new(format!("{}::{}", self.holder, self.simple_name))
            .expect("a qualified name is never empty")
    }
}

/// What one file declares: its top-level declarations in source order, and
/// the methods its inherent `impl` blocks give its public types.
#[derive(Debug)]
pub struct FileDeclarations {
    pub path: SourcePath,
    top_level: Vec<TopLevel>,
    methods: Vec<Method>,
    /// The qualified name of every method -> the type holding it.
    holders: BTreeMap<ElementName, ElementName>,
}

impl FileDeclarations {
    pub fn read(root: tree_sitter::Node<'_>, text: &str, path: &SourcePath) -> Self {
        let top_level = top_level(root, text);
        let methods = methods(root, text, &top_level);
        let holders = methods
            .iter()
            .map(|method| (method.name(), method.holder.clone()))
            .collect();
        Self {
            path: path.clone(),
            top_level,
            methods,
            holders,
        }
    }

    fn reference(&self, kind: DeclarationKind, name: &ElementName) -> DeclarationRef {
        DeclarationRef {
            file: self.path.clone(),
            kind,
            name: name.clone(),
        }
    }

    fn method_reference(&self, method: &Method) -> DeclarationRef {
        self.reference(DeclarationKind::Function, &method.name())
    }

    /// The declarations the file adds to the tree: every public top-level
    /// declaration and every method. A name the file declares twice under
    /// one kind - alternatives behind `#[cfg]` - is one declaration, standing
    /// where it is first written.
    pub fn declared(&self) -> Vec<Declaration> {
        let mut seen = BTreeSet::new();
        let top_level = self
            .top_level
            .iter()
            .filter(|declaration| declaration.public)
            .filter(|declaration| seen.insert((declaration.kind, declaration.name.clone())))
            .map(|declaration| Declaration {
                file: self.path.clone(),
                kind: declaration.kind,
                name: declaration.name.clone(),
                enclosing: None,
            });
        let methods = self.methods.iter().map(|method| Declaration {
            file: self.path.clone(),
            kind: DeclarationKind::Function,
            name: method.name(),
            enclosing: Some(Enclosing {
                kind: DeclarationKind::Type,
                name: method.holder.clone(),
            }),
        });
        top_level.chain(methods).collect()
    }

    /// The declaration of this file that `declaration` is written inside:
    /// the type for a method, none for a top-level declaration, which lies
    /// in the file itself.
    pub fn enclosing(&self, declaration: &DeclarationRef) -> Option<DeclarationRef> {
        if declaration.file != self.path || declaration.kind != DeclarationKind::Function {
            return None;
        }
        self.holders
            .get(&declaration.name)
            .map(|holder| self.reference(DeclarationKind::Type, holder))
    }

    /// Which declaration speaks for each part of the file, so a reference
    /// attributes to the declaration that writes it rather than to the whole
    /// file. Only public declarations speak: a private declaration stands
    /// nowhere, so what it references honestly belongs to the file. Anything
    /// outside every speaking span - `use` declarations, top-level code, the
    /// bodies of private declarations - is the file's own.
    ///
    /// The spans are every public top-level declaration, every `impl` block
    /// whose self type is one of them, and every method. Rust attaches
    /// behaviour to types in blocks apart from the type's own declaration,
    /// so the references an `impl Config` makes are Config's coupling -
    /// including a `impl Show for Config`, which couples Config to Show.
    /// Within such a block a public method of an inherent impl speaks for
    /// itself; the rest - associated consts, private methods, trait-given
    /// methods - keeps speaking as the type. An impl of a private, foreign,
    /// or qualified type speaks for no declaration, and its references stay
    /// the file's.
    pub fn attributions(&self, root: tree_sitter::Node<'_>, text: &str) -> Attributions {
        let mut items: Vec<(Range<usize>, DeclarationRef)> = self
            .top_level
            .iter()
            .filter(|declaration| declaration.public)
            .map(|declaration| {
                (
                    declaration.span.clone(),
                    self.reference(declaration.kind, &declaration.name),
                )
            })
            .collect();
        let public_types = PublicTypes::of(&self.top_level);
        let mut cursor = root.walk();
        for node in root.named_children(&mut cursor) {
            if node.kind() != "impl_item" {
                continue;
            }
            let Some(implemented) = public_types.implemented_by(node, text) else {
                continue;
            };
            items.push((
                node.byte_range(),
                self.reference(implemented.kind, &implemented.name),
            ));
        }
        let methods = self
            .methods
            .iter()
            .map(|method| (method.span.clone(), self.method_reference(method)))
            .collect();
        Attributions {
            items: SpanLayer::new(items),
            methods: SpanLayer::new(methods),
        }
    }
}

/// What the index answers about one declared name.
#[derive(Debug)]
pub struct IndexedDeclaration {
    pub reference: DeclarationRef,
    pub public: bool,
}

/// Looks up a top-level declaration of a file by name, so that the tail of
/// an import path resolves onto the declared item. Private declarations are
/// indexed too: a path may legally name them from within the crate, and
/// resolution must know the name lands here. When one name declares several
/// items in a file, the first declaration in source order answers.
#[derive(Debug, Default)]
pub struct DeclarationIndex {
    /// file -> declared name -> the declaration.
    by_name: BTreeMap<SourcePath, BTreeMap<String, IndexedDeclaration>>,
    /// file -> holder name -> method name -> the method, so a path
    /// continuing one segment past a type lands on the method. Only public
    /// methods enter: a path naming a private one lands on the type, the way
    /// a path naming a private item lands on its file.
    methods: BTreeMap<SourcePath, BTreeMap<String, BTreeMap<String, DeclarationRef>>>,
}

impl DeclarationIndex {
    pub fn add(&mut self, file: &FileDeclarations) {
        let by_name = self.by_name.entry(file.path.clone()).or_default();
        for declaration in &file.top_level {
            by_name
                .entry(declaration.name.as_str().to_owned())
                .or_insert_with(|| IndexedDeclaration {
                    reference: file.reference(declaration.kind, &declaration.name),
                    public: declaration.public,
                });
        }
        let methods = self.methods.entry(file.path.clone()).or_default();
        for method in &file.methods {
            methods
                .entry(method.holder.as_str().to_owned())
                .or_default()
                .entry(method.simple_name.clone())
                .or_insert_with(|| file.method_reference(method));
        }
    }

    pub fn declaration(&self, path: &SourcePath, name: &str) -> Option<&IndexedDeclaration> {
        self.by_name.get(path)?.get(name)
    }

    pub fn method(&self, path: &SourcePath, holder: &str, name: &str) -> Option<&DeclarationRef> {
        self.methods.get(path)?.get(holder)?.get(name)
    }
}

/// The top-level functions, types, and inline modules a file declares.
/// What lives inside a declaration is [`methods`]'s business.
fn top_level(root: tree_sitter::Node<'_>, text: &str) -> Vec<TopLevel> {
    let mut cursor = root.walk();
    let mut declarations = Vec::new();
    for node in root.named_children(&mut cursor) {
        let kind = match node.kind() {
            "function_item" => DeclarationKind::Function,
            "struct_item" | "enum_item" | "trait_item" | "union_item" | "type_item" => {
                DeclarationKind::Type
            }
            // A bodyless `mod foo;` only points at a file, and that file
            // already stands in the tree under its own name.
            "mod_item" if node.child_by_field_name("body").is_some() => DeclarationKind::Module,
            _ => continue,
        };
        let Some(name_node) = node.child_by_field_name("name") else {
            continue;
        };
        let name = name_node
            .utf8_text(text.as_bytes())
            .expect("node ranges lie within the parsed text");
        let mut children = node.walk();
        let public = node
            .named_children(&mut children)
            .any(|child| child.kind() == "visibility_modifier");
        declarations.push(TopLevel {
            kind,
            name: ElementName::new(name).expect("a parsed identifier is never empty"),
            public,
            span: node.byte_range(),
        });
    }
    declarations
}

/// The public methods and associated functions the file's inherent `impl`
/// blocks declare for its public types, each named `Type::method` so that
/// same-named methods of different types stay distinct.
///
/// A trait impl (`impl Show for Config`) contributes no methods: two traits
/// may hand the same type same-named methods, which one name per method
/// cannot tell apart, so trait-given behaviour stays the type's own - its
/// spans keep speaking as the type through
/// [`FileDeclarations::attributions`].
fn methods(root: tree_sitter::Node<'_>, text: &str, top_level: &[TopLevel]) -> Vec<Method> {
    let public_types = PublicTypes::of(top_level);
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        if node.kind() != "impl_item" || node.child_by_field_name("trait").is_some() {
            continue;
        }
        let Some(implemented) = public_types.implemented_by(node, text) else {
            continue;
        };
        let Some(body) = node.child_by_field_name("body") else {
            continue;
        };
        let mut items = body.walk();
        for item in body.named_children(&mut items) {
            if item.kind() != "function_item" {
                continue;
            }
            let mut children = item.walk();
            let public = item
                .named_children(&mut children)
                .any(|child| child.kind() == "visibility_modifier");
            if !public {
                continue;
            }
            let Some(name_node) = item.child_by_field_name("name") else {
                continue;
            };
            let name = name_node
                .utf8_text(text.as_bytes())
                .expect("node ranges lie within the parsed text");
            let method = Method {
                holder: implemented.name.clone(),
                simple_name: name.to_owned(),
                span: item.byte_range(),
            };
            if !seen.insert(method.name()) {
                continue;
            }
            found.push(method);
        }
    }
    found
}

/// Which declaration speaks for each part of a file.
///
/// The spans nest two deep at most: top-level declarations and `impl`
/// blocks are items of the file, side by side, and every method lies inside
/// the `impl` block that declares it.
#[derive(Debug, Default)]
pub struct Attributions {
    /// Public top-level declarations and the `impl` blocks of public types.
    items: SpanLayer,
    methods: SpanLayer,
}

impl Attributions {
    /// The innermost declaration whose span covers the offset: a method
    /// inside its impl block is the one that writes the reference, else the
    /// item covering the offset.
    pub fn speaker_at(&self, offset: usize) -> Option<&DeclarationRef> {
        self.methods
            .covering(offset)
            .or_else(|| self.items.covering(offset))
    }
}

/// Spans of a file that never overlap, ordered by where they start.
#[derive(Debug, Default)]
struct SpanLayer(Vec<(Range<usize>, DeclarationRef)>);

impl SpanLayer {
    /// Orders the spans; they are sibling nodes of one syntax tree, so none
    /// overlaps another.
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

/// The public top-level types of one file by name. When one name declares
/// several, the first in source order answers.
struct PublicTypes<'a>(BTreeMap<&'a str, &'a TopLevel>);

impl<'a> PublicTypes<'a> {
    fn of(top_level: &'a [TopLevel]) -> Self {
        let mut by_name = BTreeMap::new();
        for declaration in top_level {
            if declaration.public && declaration.kind == DeclarationKind::Type {
                by_name
                    .entry(declaration.name.as_str())
                    .or_insert(declaration);
            }
        }
        Self(by_name)
    }

    /// The public top-level type an `impl` block implements, when its self
    /// type names one.
    fn implemented_by(&self, node: tree_sitter::Node<'_>, text: &str) -> Option<&'a TopLevel> {
        let self_type = node.child_by_field_name("type")?;
        // `impl<T> Wrapper<T>` implements Wrapper; the generic arguments
        // narrow it, they do not change whose behaviour the block holds.
        let self_type = if self_type.kind() == "generic_type" {
            self_type.child_by_field_name("type").unwrap_or(self_type)
        } else {
            self_type
        };
        if self_type.kind() != "type_identifier" {
            return None;
        }
        let name = self_type
            .utf8_text(text.as_bytes())
            .expect("node ranges lie within the parsed text");
        self.0.get(name).copied()
    }
}
