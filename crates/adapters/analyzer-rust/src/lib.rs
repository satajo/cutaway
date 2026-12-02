//! Rust ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for Rust
//! projects.
//!
//! The directory tree already holds every file and directory; this analyzer
//! adds to it what Rust says about them. Each package a Cargo manifest
//! declares is a mark on the manifest's directory - the root for a manifest
//! at the top of the tree - and a manifest declaring only a workspace marks
//! nothing. A package is no element, and neither is a module: the module
//! `physics` is the file `physics.rs` or `physics/mod.rs`, and a directory
//! `physics/` beside `physics.rs` is a directory of its own.
//!
//! Inside a file, only declarations with a visibility modifier stand: its
//! functions, types, and inline modules, whose own contents stay unread. A
//! public method of an inherent impl of a public type stands inside its type
//! as `Type::method`; what a trait impl gives a type stays the type's own.
//! A bare declaration is its file's internals.
//!
//! The source text witnesses imports, through `use` declarations, every
//! qualified path the code mentions, and the bare names its calls and type
//! positions speak. The manifests witness declared dependencies: every entry
//! of `[dependencies]`, `[dev-dependencies]` and `[build-dependencies]`, the
//! `[target.<platform>]` forms included, that points by `path` at the
//! directory of another package of the tree runs from the manifest file to
//! that directory, once however many sections name it. The path is the
//! entry's own, or that of the workspace root's `[workspace.dependencies]`
//! entry it inherits through `workspace = true`. An entry
//! without a path comes from a registry or a git repository and is no
//! dependency, whatever its name. Code importing a package its manifest
//! declares gives both: the declared dependency and the imports.
//!
//! An import starts at the declaration that writes it: a call in a
//! function's body is the function's, a field's type the struct's, and what
//! an `impl` block references belongs to the type it implements. A `use`
//! declaration, top-level code, and everything a private declaration writes
//! start at the file - a private declaration stands nowhere, so its coupling
//! is its file's. The crate root (`src/lib.rs`, or `src/main.rs` without a
//! lib) is a file like any other, and so is every standalone crate root
//! (`tests/`, `benches/`, `examples/`, `build.rs`, `src/bin/`).
//!
//! An import ends at the most specific thing it names. It resolves down the
//! module tree of the `src/` layout to the deepest file module that exists
//! and ends at the file defining it; one segment further onto a top-level
//! declaration of that file when the path continues and names a public one,
//! and one more onto a method the declaration holds (`Config::new`). A
//! private item ends at its file, the crate root's private items at the
//! crate root file. A crate whose root file the sources do not hold ends at
//! the directory its manifest marks. A module that re-exports the named item
//! instead of declaring it forwards the import onwards, so facades (`pub use
//! element::Element;`) resolve to the item behind them. Targets outside the
//! project (std, third-party crates) are no dependency.
//!
//! A crate name several packages of the project share cannot be told apart:
//! an import through it draws nothing, and every manifest declaring that
//! name carries a gap saying so. The name is a conflict only once something
//! names it. Two files defining one module (`foo.rs` and `foo/mod.rs`) are a
//! gap at both files, and imports of that module are not followed.
//!
//! Nothing outside this crate knows any of this is Rust-specific.

mod declarations;
mod imports;
mod manifest;
mod modules;
mod reexports;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{AnalyzerName, Colour, ElementId, MarkLabel};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DeclarationRef, Dependency, DependencyEnd, DependencyStart, DirectoryMark,
    GapReason, OtherManifests, SourceAnalyzer, SourceStructure,
};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};

use crate::declarations::{Attributions, DeclarationIndex, FileDeclarations};
use crate::imports::{Import, Reference};
use crate::manifest::DiscoveredPackage;
use crate::modules::{ModuleCatalog, ModuleSurface, ResolvedTarget};
use crate::reexports::ReexportTable;

pub struct RustSourceAnalyzer;

/// The colour every Rust crate's mark is painted in.
const CRATE_COLOUR: Colour = Colour {
    red: 222,
    green: 165,
    blue: 132,
};

/// What one source file contributes before import resolution.
struct ParsedFile {
    declarations: FileDeclarations,
    imports: Vec<Import>,
    /// Paths the file mentions outside its `use` declarations.
    references: Vec<Reference>,
    /// Which declaration speaks for each part of the file.
    attributions: Attributions,
}

impl ParsedFile {
    fn path(&self) -> &SourcePath {
        &self.declarations.path
    }
}

impl SourceAnalyzer for RustSourceAnalyzer {
    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("Rust").expect("the analyzer's name is not empty")
    }

    fn analyze(&self, files: &[SourceFile]) -> SourceStructure {
        let manifest::Manifests {
            packages,
            dependencies: declared,
            mut gaps,
        } = manifest::read(files);
        let (catalog, conflicting_definitions) = ModuleCatalog::build(&packages, files);
        gaps.extend(conflicting_definitions);

        let marks = packages.iter().map(crate_mark).collect();

        // Two passes over the sources: imports resolve against the
        // declarations and re-exports of every file, so all files parse
        // before any import resolves.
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
            let declarations = FileDeclarations::read(root, text, &file.path);
            declaration_index.add(&declarations);
            let imports = imports::declared(root, text);
            reexports.add(&file.path, &imports);
            let references = imports::referenced(root, text);
            let attributions = declarations.attributions(root, text);
            parsed.push(ParsedFile {
                declarations,
                imports,
                references,
                attributions,
            });
        }

        let surface = ModuleSurface {
            declarations: &declaration_index,
            reexports: &reexports,
        };
        let mut declarations = Vec::new();
        let mut witnessed = Witnessed::default();
        for file in &parsed {
            declarations.extend(file.declarations.declared());
            witness_dependencies(file, &catalog, surface, &mut witnessed);
        }
        gaps.extend(shared_name_gaps(&packages, &witnessed.shared_names));

        SourceStructure {
            marks,
            declarations,
            dependencies: declared.into_iter().chain(witnessed.dependencies).collect(),
            gaps,
        }
    }
}

/// The mark of one package on the directory its manifest sits in.
fn crate_mark(package: &DiscoveredPackage) -> DirectoryMark {
    DirectoryMark {
        directory: package.directory(),
        label: MarkLabel::new("rust crate").expect("the mark label is not empty"),
        package: package.name.clone(),
        colour: CRATE_COLOUR,
    }
}

/// What the sources witness across all files: the dependencies drawn, and
/// the crate names imports went through that several packages share.
#[derive(Default)]
struct Witnessed {
    dependencies: BTreeSet<Dependency>,
    shared_names: BTreeSet<String>,
}

/// Turns one file's imports and references into dependencies. A `use`
/// declaration is the file's plumbing whatever wrote it, so it starts at the
/// file; a reference starts at the declaration enclosing it.
fn witness_dependencies(
    file: &ParsedFile,
    catalog: &ModuleCatalog<'_>,
    surface: ModuleSurface<'_>,
    witnessed: &mut Witnessed,
) {
    let module = catalog
        .module_of(file.path())
        .expect("the first pass kept only cataloged files");

    // What a `use` binds in this file, so a bare name resolves to what the
    // import brought in. The first `use` of a name in source order answers,
    // as everywhere else.
    let mut bindings: BTreeMap<&str, &[String]> = BTreeMap::new();
    for import in &file.imports {
        if let Some(binding) = &import.binding {
            bindings.entry(binding).or_insert(&import.path);
        }
    }

    let mut depend = |from: DependencyStart, target: ResolvedTarget| match target {
        ResolvedTarget::SharedName(name) => {
            witnessed.shared_names.insert(name);
        }
        ResolvedTarget::End(to) => {
            if !restates_containment(&file.declarations, &from, &to) {
                witnessed
                    .dependencies
                    .insert(Dependency::Import { from, to });
            }
        }
    };

    for import in &file.imports {
        if let Some(target) = catalog.resolve(module, &import.path, surface) {
            depend(DependencyStart::File(file.path().clone()), target);
        }
    }
    for reference in &file.references {
        let resolved = catalog
            .resolve(module, &reference.path, surface)
            .or_else(|| {
                // A name no declaration of this module claims may be one a
                // `use` brought in: the bound path says where it leads.
                let bound = bindings.get(reference.path.first()?.as_str())?;
                let mut expanded = bound.to_vec();
                expanded.extend_from_slice(&reference.path[1..]);
                catalog.resolve(module, &expanded, surface)
            });
        let Some(target) = resolved else {
            continue;
        };
        let from = file
            .attributions
            .speaker_at(reference.span.start)
            .cloned()
            .map_or_else(
                || DependencyStart::File(file.path().clone()),
                DependencyStart::Declaration,
            );
        depend(from, target);
    }
}

/// Whether a dependency only restates where its ends stand in this file: an
/// edge onto the file itself, or along the chain from a method up through
/// its type to the file, in either direction.
fn restates_containment(
    file: &FileDeclarations,
    from: &DependencyStart,
    to: &DependencyEnd,
) -> bool {
    let from_declaration = match from {
        DependencyStart::Declaration(declaration) => Some(declaration),
        DependencyStart::File(_) => None,
    };
    let to_declaration = match to {
        DependencyEnd::Declaration(declaration) => Some(declaration),
        DependencyEnd::File(_) | DependencyEnd::Directory(_) => None,
    };
    let from = from.element_id();
    let to = to.element_id();
    to == from
        || to == file.path.element_id()
        || holders(file, from_declaration).contains(&to)
        || holders(file, to_declaration).contains(&from)
}

/// What a declaration of this file stands inside, nearest first: its type
/// for a method, then the file. Nothing for a declaration of another file.
fn holders(file: &FileDeclarations, declaration: Option<&DeclarationRef>) -> Vec<ElementId> {
    let Some(declaration) = declaration.filter(|declaration| declaration.file == file.path) else {
        return Vec::new();
    };
    file.enclosing(declaration)
        .map(|enclosing| enclosing.element_id())
        .into_iter()
        .chain([file.path.element_id()])
        .collect()
}

/// One gap at each manifest declaring a crate name an import went through
/// while other packages of the project share it.
fn shared_name_gaps(
    packages: &[DiscoveredPackage],
    shared_names: &BTreeSet<String>,
) -> Vec<AnalysisGap> {
    let mut gaps = Vec::new();
    for name in shared_names {
        let sharing: Vec<&DiscoveredPackage> = packages
            .iter()
            .filter(|package| package.import_name() == *name)
            .collect();
        for package in &sharing {
            let others = sharing
                .iter()
                .filter(|other| other.manifest != package.manifest)
                .map(|other| other.manifest.clone());
            gaps.push(AnalysisGap {
                path: package.manifest.clone(),
                reason: GapReason::SharedPackageName {
                    name: package.name.clone(),
                    others: OtherManifests::new(others)
                        .expect("a shared name is declared by at least two manifests"),
                },
            });
        }
    }
    gaps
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
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .expect("the bundled Rust grammar matches the linked tree-sitter version");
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

#[cfg(test)]
mod tests;
