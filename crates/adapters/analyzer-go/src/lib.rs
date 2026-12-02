//! Go ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for Go
//! projects, under the name "Go".
//!
//! Every go.mod marks the directory it sits in as a go module, under the
//! module path its `module` directive declares; a go.mod at the root marks
//! the root. A Go package - a directory of `.go` files - is a directory the
//! tree already holds, and it carries no mark: the name its `package` clause
//! gives it only binds the qualifier an import introduces.
//!
//! A go.mod's `require` directives declare what its module depends on. Every
//! required module counts alike, indirect ones included: a require of a
//! module another go.mod of the repository declares is a declared dependency
//! from the requiring go.mod to the directory holding the required module's
//! go.mod. A require names its module by exact module path; `replace`
//! directives stay unread. A go.mod requiring its own module path draws
//! nothing.
//!
//! Capitalization decides what joins the architecture. An exported top-level
//! function or type is a declaration of the file that writes it, and an
//! exported method of an exported same-file type is a declaration inside
//! that type, named `Type.Method`. An unexported name is its package's
//! internals and stands nowhere. Test files declare nothing importable, so
//! they contribute no declarations - their imports and references still
//! witness what they need.
//!
//! The source text alone witnesses what depends on what, through the imports
//! of every file and every name the code writes where a name can only mean a
//! declaration: a call, a type position, a composite literal. A qualified
//! name resolves against the package its qualifier was imported from, a bare
//! one against the file's own package, whose files share a namespace.
//!
//! A dependency starts at the declaration that writes it: a call in a
//! function's body is the function's, a field's type the struct's, and what
//! an unexported method of an exported type writes is that type's. An
//! import, top-level code, and everything any other unexported declaration
//! writes start at the file.
//!
//! A dependency ends at the most specific thing it names. A qualified name
//! reaching an exported declaration of the imported package ends at that
//! declaration in its file. An import, and a name reaching anything else of
//! a package, ends at the package's directory. An import naming a directory
//! the tree does not hold as a package of its module, and every name
//! qualified through it, ends at the directory holding that module's go.mod.
//! An edge that restates where something stands - a declaration on itself,
//! on the type it lies in or the method lying in it, a file on what it
//! declares, anything on the package directory its file lies in - is no
//! dependency.
//!
//! Only what lies inside the repository is an end: an import of the standard
//! library, and an import or a require of a module no go.mod of the
//! repository declares, draws nothing. Where several go.mod files declare
//! one module path, an import or a require through that path names no one
//! directory, so it draws nothing, and each of those go.mod files carries a
//! gap naming the shared path.
//!
//! Nothing outside this crate knows any of this is Go-specific.

mod declarations;
mod imports;
mod manifest;
mod packages;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{AnalyzerName, PackageName};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DeclarationRef, Dependency, DependencyEnd, DependencyStart, GapReason,
    SourceAnalyzer, SourceStructure,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::declarations::{Attributions, DeclarationIndex, Method, TopLevel};
use crate::imports::{Binding, Import, PackageNames, Reference};
use crate::manifest::{Modules, RequiredModule};
use crate::packages::{PackageCatalog, Resolution};

pub struct GoSourceAnalyzer;

/// What one source file contributes before import resolution.
struct ParsedFile {
    path: SourcePath,
    /// The directory of the package the file is built with.
    package: DirectoryPath,
    top_level: Vec<TopLevel>,
    /// The exported methods the file declares for its exported types.
    methods: Vec<Method>,
    imports: Vec<Import>,
    /// The names the file writes outside its imports.
    references: Vec<Reference>,
    /// Which declaration speaks for each part of the file.
    attributions: Attributions,
}

impl ParsedFile {
    /// Whether `outer` is the type that `inner`, a method of this file, lies
    /// in.
    fn encloses(&self, outer: &DeclarationRef, inner: &DeclarationRef) -> bool {
        self.methods
            .iter()
            .any(|method| method.reference == *inner && method.receiver == *outer)
    }

    /// Whether an edge from `from`, read in this file, to `to` restates where
    /// something stands rather than witnessing a dependency: a declaration
    /// on itself, on the type it lies in or the method lying in it, the file
    /// on what it declares, and anything on the package directory the file
    /// lies in.
    fn restates_containment(&self, from: &DependencyStart, to: &DependencyEnd) -> bool {
        match to {
            DependencyEnd::Directory(directory) => *directory == self.package,
            DependencyEnd::File(path) => *path == self.path,
            DependencyEnd::Declaration(target) => {
                target.file == self.path
                    && match from {
                        DependencyStart::File(_) => true,
                        DependencyStart::Declaration(source) => {
                            source == target
                                || self.encloses(source, target)
                                || self.encloses(target, source)
                        }
                    }
            }
        }
    }
}

/// What import resolution reads across the whole project.
struct Project<'a> {
    modules: &'a Modules,
    catalog: &'a PackageCatalog,
    declarations: &'a DeclarationIndex,
    package_names: &'a PackageNames,
}

/// What a qualifier an import binds stands for.
enum Bound {
    /// A package of the repository, whose declarations a qualified name
    /// reaches.
    Package(DirectoryPath),
    /// A package the tree does not hold: a qualified name through it reaches
    /// no further than the directory the import ends at.
    Unheld(DirectoryPath),
}

/// What the files of the project witness.
#[derive(Default)]
struct Witnessed {
    dependencies: BTreeSet<Dependency>,
    /// The module paths several go.mod files declare that an import or a
    /// require led through.
    shared: BTreeSet<PackageName>,
}

impl SourceAnalyzer for GoSourceAnalyzer {
    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("Go").expect("the analyzer name is not empty")
    }

    fn analyze(&self, files: &[SourceFile]) -> SourceStructure {
        let (modules, mut gaps) = manifest::discover_modules(files);
        let catalog = PackageCatalog::build(&modules, files);

        // Two passes over the sources: an import binds the package clause
        // name of its target and a reference resolves against that target's
        // declarations, so all files parse before any import resolves.
        let mut parsed = Vec::new();
        let mut declaration_index = DeclarationIndex::default();
        let mut package_names = PackageNames::default();
        for file in files {
            let Some(package) = catalog.package_of(&file.path) else {
                continue;
            };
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
            // The go tool forbids importing a test file, so nothing a test
            // file declares is surface, and its package clause names a
            // namespace no import reaches.
            let top_level = if is_test_file(&file.path) {
                Vec::new()
            } else {
                let top_level = declarations::top_level(root, text, &file.path);
                declaration_index.add(package, &top_level);
                if let Some(name) = imports::package_clause(root, text) {
                    package_names.add(package, name);
                }
                top_level
            };
            let methods = declarations::methods(root, text, &file.path, &top_level);
            parsed.push(ParsedFile {
                path: file.path.clone(),
                package: package.clone(),
                attributions: declarations::attributions(root, text, &top_level, &methods),
                top_level,
                methods,
                imports: imports::declared(root, text),
                references: imports::referenced(root, text),
            });
        }

        let project = Project {
            modules: &modules,
            catalog: &catalog,
            declarations: &declaration_index,
            package_names: &package_names,
        };
        let mut declarations = Vec::new();
        let mut witnessed = Witnessed::default();
        for file in &parsed {
            // Only the package's surface joins the architecture; unexported
            // declarations are its internals.
            declarations.extend(
                file.top_level
                    .iter()
                    .filter(|declaration| declaration.exported)
                    .map(TopLevel::declaration),
            );
            declarations.extend(file.methods.iter().map(Method::declaration));
            project.witness(file, &mut witnessed);
        }
        project.witness_requires(&mut witnessed);
        gaps.extend(modules.shared_path_gaps(&witnessed.shared));

        SourceStructure {
            marks: modules.marks(),
            declarations,
            dependencies: witnessed.dependencies.into_iter().collect(),
            gaps,
        }
    }
}

impl Project<'_> {
    /// Turns every go.mod's requires into declared dependencies, each from
    /// the requiring go.mod to the directory holding the required module's
    /// go.mod.
    fn witness_requires(&self, witnessed: &mut Witnessed) {
        for module in self.modules.iter() {
            for required in &module.requires {
                if *required == module.path {
                    continue;
                }
                match self.modules.required(required) {
                    RequiredModule::Unique(index) => {
                        witnessed.dependencies.insert(Dependency::Declared {
                            manifest: module.manifest.clone(),
                            package: self.modules.get(index).directory(),
                        });
                    }
                    RequiredModule::Shared => {
                        witnessed.shared.insert(required.clone());
                    }
                    RequiredModule::Outside => {}
                }
            }
        }
    }

    /// Turns one file's imports and references into dependencies. An import
    /// is the file's own plumbing whatever wrote it, so it starts at the
    /// file; a reference starts at the declaration that writes it.
    fn witness(&self, file: &ParsedFile, witnessed: &mut Witnessed) {
        let mut depend = |from: DependencyStart, to: DependencyEnd| {
            if !file.restates_containment(&from, &to) {
                witnessed
                    .dependencies
                    .insert(Dependency::Import { from, to });
            }
        };

        let mut qualifiers: BTreeMap<&str, Bound> = BTreeMap::new();
        for import in &file.imports {
            let bound = match self.catalog.resolve(&import.path, self.modules) {
                Resolution::Inside(package) => Bound::Package(package),
                Resolution::Unheld(module) => Bound::Unheld(module),
                Resolution::Shared(path) => {
                    witnessed.shared.insert(path.clone());
                    continue;
                }
                Resolution::Outside => continue,
            };
            let (Bound::Package(end) | Bound::Unheld(end)) = &bound;
            depend(
                DependencyStart::File(file.path.clone()),
                DependencyEnd::Directory(end.clone()),
            );
            match &import.binding {
                Binding::Alias(alias) => {
                    qualifiers.insert(alias.as_str(), bound);
                }
                // The name a package clause gives is known only for a
                // package the tree holds.
                Binding::PackageName => {
                    if let Bound::Package(package) = &bound
                        && let Some(name) = self.package_names.of(package)
                    {
                        qualifiers.insert(name, bound);
                    }
                }
                Binding::Unbound => {}
            }
        }

        for reference in &file.references {
            let Some(to) = self.resolve_reference(reference, &file.package, &qualifiers) else {
                continue;
            };
            let from = file
                .attributions
                .speaker_at(reference.span.start)
                .map_or_else(
                    || DependencyStart::File(file.path.clone()),
                    |declaration| DependencyStart::Declaration(declaration.clone()),
                );
            depend(from, to);
        }
    }

    /// Where one written name leads. A qualified name reads against the
    /// file's imports alone, because only an import binds a qualifier that
    /// stands for a package. A bare name is the file's own package, whose
    /// files share one namespace: a declaration beside it needs no import to
    /// reach.
    fn resolve_reference(
        &self,
        reference: &Reference,
        package: &DirectoryPath,
        qualifiers: &BTreeMap<&str, Bound>,
    ) -> Option<DependencyEnd> {
        let target = match &reference.qualifier {
            Some(qualifier) => match qualifiers.get(qualifier.as_str())? {
                Bound::Package(package) => package,
                Bound::Unheld(module) => return Some(DependencyEnd::Directory(module.clone())),
            },
            None => package,
        };
        Some(
            match self.declarations.declaration(target, &reference.name) {
                Some(declaration) if declaration.exported => {
                    DependencyEnd::Declaration(declaration.reference.clone())
                }
                // An unexported or unknown name is the target package's own
                // business; the dependency reaches no further than its
                // directory. For a bare name that directory is the file's
                // own, so the edge restates containment and says nothing.
                _ => DependencyEnd::Directory(target.clone()),
            },
        )
    }
}

/// Whether the go tool treats the file as test-only code.
fn is_test_file(path: &SourcePath) -> bool {
    path.file_name().as_str().ends_with("_test.go")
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
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .expect("the bundled Go grammar matches the linked tree-sitter version");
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
