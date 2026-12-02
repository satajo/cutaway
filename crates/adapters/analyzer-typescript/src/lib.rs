//! TypeScript ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for
//! TypeScript and JavaScript projects.
//!
//! One adapter serves both languages because they are one ecosystem: the same
//! module system moves the same names between files, the same package.json
//! declares the packages, and the same grammar family reads the sources. A
//! project that mixes `.ts` and `.js` files has one architecture, not two.
//!
//! package.json manifests locate the packages; the source text alone
//! witnesses what depends on what, through every specifier a file names, every
//! name it takes across that boundary, and every name the rest of the file
//! writes where a name can only mean a declaration: a call, a constructor, a
//! heritage clause, a type position, a JSX element. Such a name resolves
//! against the file's own declarations first, then through what its imports
//! bound. A dependency the manifest declares but nothing names produces no
//! relation: the sources are the one truth about coupling.
//!
//! A dependency speaks from the declaration that writes it: a call in a
//! function's body is the function's edge, a property's type the interface's,
//! and a component rendered in a component's body the renderer's. A public
//! method of an exported class is an element of its own, contained by the
//! class and speaking for itself; a private member keeps speaking as the
//! class. An import statement, top-level code, and everything an unexported
//! declaration writes speak from the module - an unexported declaration is no
//! element, so its coupling is the module's own.
//!
//! Files are modules: a specifier names a file, so the file is the unit of
//! dependency, and a module is read out of a whole file. The language reads
//! nothing into a directory, so this analyzer states nothing about
//! directories at all: the inspection core builds the tree of them and
//! decides which of them earn a boundary. The entry file of a
//! package dissolves instead: to every consumer, importing the package by
//! name and the surface of its entry file are one boundary, so that file is no
//! element, its declarations are the package's items, and a specifier that
//! resolves to it lands on the package.
//!
//! Export decides what joins the architecture: an exported declaration
//! becomes an item, an unexported one is the module's internals, and a name
//! that resolves onto it lands on the module. A file that re-exports a name
//! instead of declaring it forwards resolution onwards, so an import through
//! a barrel file reaches the item behind it. Targets outside the project (npm
//! dependencies, runtime builtins, anything under `node_modules`) are not
//! part of the architecture and produce no relation.
//!
//! tsconfig.json path aliases stay out of scope on purpose: they are a
//! compiler configuration layer written over the module system, not the
//! module system itself.
//!
//! Nothing outside this crate knows any of this is TypeScript-specific.

mod declarations;
mod imports;
mod manifest;
mod modules;
mod reexports;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{Element, ElementId, ElementName, Relation, RelationKind, SemanticKind};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, Extent, GapReason, Interpretation, SourceAnalyzer, SourceStructure,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::declarations::{Attributions, Declaration, DeclarationIndex, NestedDeclaration};
use crate::imports::{Import, Reference};
use crate::manifest::DiscoveredPackage;
use crate::modules::{Module, ModuleCatalog, ModuleSurface, ResolvedSpecifier};
use crate::reexports::ReexportTable;

pub struct TypeScriptSourceAnalyzer;

/// What one source file contributes before specifiers resolve.
struct ParsedFile {
    path: SourcePath,
    declarations: Vec<Declaration>,
    /// The public methods the file's exported classes declare.
    nested: Vec<NestedDeclaration>,
    imports: Vec<Import>,
    /// The names the file writes outside its import statements.
    references: Vec<Reference>,
    /// Which declaration speaks for each part of the file.
    attributions: Attributions,
}

impl SourceAnalyzer for TypeScriptSourceAnalyzer {
    fn analyze(&self, files: &[SourceFile]) -> SourceStructure {
        let (packages, mut gaps) = manifest::discover_packages(files);
        let catalog = ModuleCatalog::build(&packages, files);

        let mut interpretations: Vec<Interpretation> = packages
            .iter()
            .map(|package| Interpretation {
                element: package_element(package),
                extent: package_extent(package),
            })
            .collect();
        let mut relations = BTreeSet::new();

        interpretations.extend(catalog.modules().filter_map(Module::interpretation));

        // Two passes over the sources: a name resolves against the
        // declarations and re-exports of every file, so all files parse
        // before any specifier resolves.
        let mut parsed = Vec::new();
        let mut declaration_index = DeclarationIndex::default();
        let mut reexports = ReexportTable::default();
        for file in files {
            if catalog.module_of(&file.path).is_none() {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&file.contents) else {
                gaps.push(AnalysisGap {
                    path: file.path.clone(),
                    reason: GapReason::NonUtf8Text,
                });
                continue;
            };
            let (tree, gap) = parse(text, &file.path);
            gaps.extend(gap);
            let root = tree.root_node();
            let surface = declarations::top_level(root, text, &file.path);
            declaration_index.add(&file.path, &surface);
            let nested = declarations::nested(root, text, &file.path, &surface.declarations);
            let imports = imports::declared(root, text);
            reexports.add(&file.path, &imports);
            parsed.push(ParsedFile {
                path: file.path.clone(),
                attributions: Attributions::of(&surface.declarations, &nested),
                declarations: surface.declarations,
                nested,
                imports,
                references: imports::referenced(root, text),
            });
        }

        let surface = ModuleSurface {
            declarations: &declaration_index,
            reexports: &reexports,
        };
        let mut declared_ids = BTreeSet::new();
        for file in parsed {
            let module = catalog
                .module_of(&file.path)
                .expect("the first pass kept only cataloged files");
            for declaration in &file.declarations {
                // Only the module's surface joins the architecture;
                // unexported declarations are its internals. One file may
                // bind the same name twice; the first binding in source order
                // answers, as the declaration index does.
                if !declaration.exported || !declared_ids.insert(declaration.element.id.clone()) {
                    continue;
                }
                interpretations.push(Interpretation {
                    element: declaration.element.clone(),
                    extent: Extent::Within {
                        file: file.path.clone(),
                        parent: None,
                    },
                });
            }
            for declaration in &file.nested {
                if !declared_ids.insert(declaration.element.id.clone()) {
                    continue;
                }
                interpretations.push(Interpretation {
                    element: declaration.element.clone(),
                    extent: Extent::Within {
                        file: file.path.clone(),
                        parent: Some(declaration.holder.clone()),
                    },
                });
            }

            witness_dependencies(&file, module, &catalog, &packages, surface, &mut relations);
        }

        SourceStructure {
            interpretations,
            relations: relations.into_iter().collect(),
            gaps,
        }
    }
}

/// What a package reads: the directory its manifest sits in - the whole
/// repository for a manifest at the root.
fn package_extent(package: &DiscoveredPackage) -> Extent {
    Extent::directory(
        DirectoryPath::new(&package.dir).expect("a manifest directory carries no trailing slash"),
    )
}

/// Turns one file's imports and references into dependency relations. An
/// import statement is the module's plumbing whatever wrote it, so its edge
/// speaks from the module; a reference speaks from the declaration enclosing
/// it.
fn witness_dependencies(
    file: &ParsedFile,
    module: &Module,
    catalog: &ModuleCatalog,
    packages: &[DiscoveredPackage],
    surface: ModuleSurface<'_>,
    relations: &mut BTreeSet<Relation>,
) {
    // The containment chain within this file: a method sits in its class, a
    // declaration in its module. An edge along that chain, in either
    // direction, restates containment rather than witnessing a dependency.
    let holder_of = |id: &ElementId| -> Option<ElementId> {
        if let Some(nested) = file.nested.iter().find(|n| &n.element.id == id) {
            return Some(nested.holder.clone());
        }
        file.declarations
            .iter()
            .any(|d| &d.element.id == id)
            .then(|| module.id())
    };
    let holders = |id: &ElementId| -> Vec<ElementId> {
        let mut chain = Vec::new();
        let mut current = id.clone();
        while let Some(above) = holder_of(&current) {
            chain.push(above.clone());
            current = above;
        }
        chain
    };
    let mut depend = |from: &ElementId, to: &ElementId| {
        if from == to
            || to == &module.id()
            || holders(from).contains(to)
            || holders(to).contains(from)
        {
            return;
        }
        relations.insert(Relation {
            from: from.clone(),
            to: to.clone(),
            kind: RelationKind::DependsOn,
        });
    };

    // What the file's imports leave behind for the rest of it: a namespace
    // under its qualifier, and every other imported name bound to the element
    // that answers for it. The first binding of a name in source order
    // answers, as everywhere else.
    let mut qualifiers: BTreeMap<&str, ResolvedSpecifier> = BTreeMap::new();
    let mut bindings: BTreeMap<&str, ElementId> = BTreeMap::new();
    for import in &file.imports {
        let Some(target) = catalog.resolve_specifier(&file.path, &import.specifier, packages)
        else {
            continue;
        };
        depend(&module.id(), &target.id);
        for imported in &import.names {
            let to = catalog.resolve_name(&target, &imported.name, packages, surface);
            depend(&module.id(), &to);
            if let Some(local) = &imported.local {
                bindings.entry(local).or_insert(to);
            }
        }
        if let Some(namespace) = &import.namespace {
            qualifiers.entry(namespace).or_insert(target);
        }
    }

    for reference in &file.references {
        let Some(to) = resolve_reference(
            file,
            reference,
            catalog,
            packages,
            surface,
            &qualifiers,
            &bindings,
        ) else {
            continue;
        };
        let from = file
            .attributions
            .speaker_at(reference.span.start)
            .cloned()
            .unwrap_or_else(|| module.id());
        depend(&from, &to);
    }
}

/// Where one written name leads. A qualified name reads against the namespace
/// imports alone, because only a namespace import binds a qualifier that
/// stands for a module. A bare name is the file's own declaration first - a
/// declaration shadows anything an import brought in - and what an import
/// bound for it otherwise. A method is never a target: `obj.method()` reads
/// against a value, and without type inference the value's class is unknown,
/// so member access resolves no deeper than the class.
fn resolve_reference(
    file: &ParsedFile,
    reference: &Reference,
    catalog: &ModuleCatalog,
    packages: &[DiscoveredPackage],
    surface: ModuleSurface<'_>,
    qualifiers: &BTreeMap<&str, ResolvedSpecifier>,
    bindings: &BTreeMap<&str, ElementId>,
) -> Option<ElementId> {
    if let Some(qualifier) = &reference.qualifier {
        let target = qualifiers.get(qualifier.as_str())?;
        return Some(catalog.resolve_name(target, &reference.name, packages, surface));
    }
    if let Some(own) = surface
        .declarations
        .declaration(&file.path, &reference.name)
    {
        // An unexported declaration is the module's internals: what names it
        // says nothing beyond the module it already sits in.
        return Some(if own.exported {
            own.id.clone()
        } else {
            catalog
                .module_of(&file.path)
                .expect("the first pass kept only cataloged files")
                .id()
        });
    }
    bindings.get(reference.name.as_str()).cloned()
}

/// The syntax tree of one file, and the gap where the grammar lost the
/// thread.
///
/// A syntax error is no reason to drop a file: tree-sitter answers with a
/// whole tree whatever it meets, marking what it could not read and parsing
/// everything around it, so the file still contributes what it holds and the
/// gap declares the rest.
fn parse(text: &str, path: &SourcePath) -> (tree_sitter::Tree, Option<AnalysisGap>) {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&grammar(path.extension()))
        .expect("the bundled grammars match the linked tree-sitter version");
    // tree-sitter answers with nothing only when no language is set - ruled
    // out by the line above - or when a cancellation flag or a timeout it was
    // never given fires. Any of those is this adapter miswiring the parser,
    // never something a source file can do.
    let tree = parser
        .parse(text, None)
        .expect("a parser with a language set and no deadline always answers");
    let gap = unreadable_regions(tree.root_node()).map(|(first, regions)| AnalysisGap {
        path: path.clone(),
        reason: GapReason::SyntaxErrors {
            // tree-sitter counts rows and columns from zero; a reader hunting
            // the construct counts from one.
            line: first.row + 1,
            column: first.column + 1,
            regions,
        },
    });
    (tree, gap)
}

/// Where the grammar first lost the thread, and how many such regions the
/// file holds.
///
/// tree-sitter marks what it could not read as an error node and what it had
/// to invent to keep going as a missing one. A region is the outermost of
/// either: what stands inside a broken region was recovered by guesswork
/// rather than read, so it is part of the same wound and not another one.
fn unreadable_regions(root: tree_sitter::Node<'_>) -> Option<(tree_sitter::Point, usize)> {
    let mut found = Vec::new();
    collect_unreadable(root, &mut found);
    Some((*found.first()?, found.len()))
}

fn collect_unreadable(node: tree_sitter::Node<'_>, out: &mut Vec<tree_sitter::Point>) {
    if node.is_error() || node.is_missing() {
        out.push(node.start_position());
        return;
    }
    // A subtree holding nothing broken cannot hide a broken region.
    if !node.has_error() {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_unreadable(child, out);
    }
}

/// The grammar that reads a file, chosen by extension.
///
/// TSX is a superset of JavaScript with JSX, and plain JavaScript parses
/// identically under it, so one grammar reads every JavaScript dialect and
/// the `.tsx` files. The TypeScript grammar reads the extensions that forbid
/// JSX, where `<T>x` is a type assertion rather than an element.
fn grammar(extension: Option<&str>) -> tree_sitter::Language {
    match extension {
        Some("ts" | "mts" | "cts") => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        _ => tree_sitter_typescript::LANGUAGE_TSX.into(),
    }
}

fn package_element(package: &DiscoveredPackage) -> Element {
    Element::semantic(
        package_id(package),
        SemanticKind::Package,
        ElementName::new(&package.name).expect("a package name is never empty"),
    )
}

pub(crate) fn package_id(package: &DiscoveredPackage) -> ElementId {
    ElementId::package(&ElementName::new(&package.name).expect("a package name is never empty"))
}

fn text_of(node: tree_sitter::Node<'_>, text: &str) -> String {
    node.utf8_text(text.as_bytes())
        .expect("node ranges lie within the parsed text")
        .to_owned()
}

#[cfg(test)]
mod tests;
