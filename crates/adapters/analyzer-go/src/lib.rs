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
    AnalysisGap, DeclarationRef, DeclaredEnd, Dependency, DependencyEnd, DependencyStart,
    FileReading, GapReason, SourceAnalyzer, SourceStructure, Surveyed,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::declarations::{Attributions, DeclarationIndex, Method, TopLevel};
use crate::imports::{Binding, Import, PackageNames, Reference};
use crate::manifest::{Modules, RequiredModule};
use crate::packages::{PackageCatalog, Resolution};

pub struct GoSourceAnalyzer;

/// What the go.mod files and the package layout say of the project as a
/// whole.
pub struct Survey {
    modules: Modules,
    catalog: PackageCatalog,
}

/// What one source file contributes before import resolution.
pub struct ParsedFile {
    path: SourcePath,
    /// The directory of the package the file is built with.
    package: DirectoryPath,
    /// The name the file's `package` clause gives its directory; None for a
    /// test file, which speaks for no importable namespace.
    package_name: Option<String>,
    top_level: Vec<TopLevel>,
    /// The exported methods the file declares for its exported types.
    methods: Vec<Method>,
    /// Each method of `methods` -> the type it lies in.
    receivers: BTreeMap<DeclarationRef, DeclarationRef>,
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
        self.receivers.get(inner) == Some(outer)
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

/// The declarations and package clause names of every file, which imports
/// and references resolve against.
#[derive(Default)]
pub struct Index {
    declarations: DeclarationIndex,
    package_names: PackageNames,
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

/// What one file, or the go.mod files, witness.
#[derive(Default)]
pub struct Witnessed {
    dependencies: BTreeSet<Dependency>,
    /// The module paths several go.mod files declare that an import or a
    /// require led through.
    shared: BTreeSet<PackageName>,
}

impl SourceAnalyzer for GoSourceAnalyzer {
    type Survey = Survey;
    /// Nothing for a file that is not UTF-8.
    type Reading = Option<ParsedFile>;
    type Index = Index;
    type Witness = Witnessed;

    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("Go").expect("the analyzer name is not empty")
    }

    fn survey(&self, files: &[SourceFile]) -> Surveyed<Survey> {
        let (modules, gaps) = manifest::discover_modules(files);
        let catalog = PackageCatalog::build(&modules, files);
        Surveyed {
            survey: Survey { modules, catalog },
            gaps,
        }
    }

    fn reads(&self, survey: &Survey, path: &SourcePath) -> bool {
        survey.catalog.package_of(path).is_some()
    }

    fn read(&self, survey: &Survey, file: &SourceFile) -> FileReading<Option<ParsedFile>> {
        let package = survey
            .catalog
            .package_of(&file.path)
            .expect("only files the catalog builds are read");
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            return FileReading {
                reading: None,
                gaps: vec![AnalysisGap {
                    path: file.path.clone(),
                    reason: GapReason::NonUtf8Text,
                }],
            };
        };
        let (tree, gap) =
            cutaway_syntax_treesitter::parse(text, &file.path, &tree_sitter_go::LANGUAGE.into());
        let root = tree.root_node();
        // The go tool forbids importing a test file, so nothing a test file
        // declares is surface, and its package clause names a namespace no
        // import reaches.
        let (top_level, package_name) = if is_test_file(&file.path) {
            (Vec::new(), None)
        } else {
            (
                declarations::top_level(root, text, &file.path),
                imports::package_clause(root, text).map(str::to_owned),
            )
        };
        let methods = declarations::methods(root, text, &file.path, &top_level);
        FileReading {
            reading: Some(ParsedFile {
                path: file.path.clone(),
                package: package.clone(),
                package_name,
                attributions: declarations::attributions(root, text, &top_level, &methods),
                receivers: methods
                    .iter()
                    .map(|method| (method.reference.clone(), method.receiver.clone()))
                    .collect(),
                top_level,
                methods,
                imports: imports::declared(root, text),
                references: imports::referenced(root, text),
            }),
            gaps: gap.into_iter().collect(),
        }
    }

    /// An import binds the package clause name of its target and a
    /// reference resolves against that target's declarations, so every file
    /// is indexed before any import resolves. The indexes fill in file
    /// order, so the first file to state a name answers for it.
    fn index(&self, _survey: &Survey, readings: &[Option<ParsedFile>]) -> Index {
        let mut index = Index::default();
        for file in readings.iter().flatten() {
            index.declarations.add(&file.package, &file.top_level);
            if let Some(name) = &file.package_name {
                index.package_names.add(&file.package, name);
            }
        }
        index
    }

    fn witness(&self, survey: &Survey, index: &Index, reading: &Option<ParsedFile>) -> Witnessed {
        reading.as_ref().map_or_else(Witnessed::default, |file| {
            Project::new(survey, index).witness(file)
        })
    }

    fn resolve(
        &self,
        survey: Survey,
        index: Index,
        readings: Vec<Option<ParsedFile>>,
        witnesses: Vec<Witnessed>,
    ) -> SourceStructure {
        // Only the package's surface joins the architecture; unexported
        // declarations are its internals.
        let declarations = readings
            .iter()
            .flatten()
            .flat_map(|file| {
                file.top_level
                    .iter()
                    .filter(|declaration| declaration.exported)
                    .map(TopLevel::declaration)
                    .chain(file.methods.iter().map(Method::declaration))
            })
            .collect();
        let required = Project::new(&survey, &index).witness_requires();
        let (dependencies, shared): (Vec<_>, Vec<_>) = witnesses
            .into_iter()
            .chain([required])
            .map(|witnessed| (witnessed.dependencies, witnessed.shared))
            .unzip();
        let dependencies: BTreeSet<Dependency> = dependencies.into_iter().flatten().collect();
        let shared: BTreeSet<PackageName> = shared.into_iter().flatten().collect();

        SourceStructure {
            marks: survey.modules.marks(),
            declarations,
            dependencies: dependencies.into_iter().collect(),
            gaps: survey.modules.shared_path_gaps(&shared),
        }
    }
}

impl<'a> Project<'a> {
    fn new(survey: &'a Survey, index: &'a Index) -> Self {
        Project {
            modules: &survey.modules,
            catalog: &survey.catalog,
            declarations: &index.declarations,
            package_names: &index.package_names,
        }
    }

    /// Turns every go.mod's requires into declared dependencies, each from
    /// the requiring go.mod to the directory holding the required module's
    /// go.mod.
    fn witness_requires(&self) -> Witnessed {
        let mut witnessed = Witnessed::default();
        for module in self.modules.iter() {
            for required in &module.requires {
                if *required == module.path {
                    continue;
                }
                match self.modules.required(required) {
                    RequiredModule::Unique(index) => {
                        witnessed.dependencies.insert(Dependency::Declared {
                            manifest: module.manifest.clone(),
                            to: DeclaredEnd::Package(self.modules.get(index).directory()),
                        });
                    }
                    RequiredModule::Shared => {
                        witnessed.shared.insert(required.clone());
                    }
                    RequiredModule::Outside => {}
                }
            }
        }
        witnessed
    }

    /// Turns one file's imports and references into dependencies. An import
    /// is the file's own plumbing whatever wrote it, so it starts at the
    /// file; a reference starts at the declaration that writes it.
    fn witness(&self, file: &ParsedFile) -> Witnessed {
        let mut witnessed = Witnessed::default();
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
        witnessed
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

#[cfg(test)]
mod tests;
