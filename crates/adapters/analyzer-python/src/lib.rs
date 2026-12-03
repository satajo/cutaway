//! Python ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for
//! Python projects.
//!
//! The directory tree is the structure of the picture, and this analyzer only
//! adds to it. A `pyproject.toml` whose `[project]` table names a package
//! marks the directory it stands in - the root, for a manifest at the top of
//! the tree - as a python package under that name as written. The mark
//! changes nothing about the directory, and no element stands for the
//! package. A directory holding an `__init__.py` is a module, not a package,
//! and carries no mark: its name on disk already says it. A
//! `pyproject.toml` naming no package - one that only configures tools -
//! contributes nothing, whatever it lists. `setup.py`, `setup.cfg` and
//! `requirements.txt` are no manifests: a `setup.py` is a program, and
//! reading what it declares without running it is guessing. Tool tables
//! such as `[tool.poetry]` are not read either.
//!
//! A package declares what it depends on in `[project].dependencies`, in
//! every list of `[project.optional-dependencies]` and of
//! `[dependency-groups]`, and in `[build-system].requires`, all alike. Each
//! entry is a requirement string, and only the package name at its start is
//! read: the leading run of letters, digits, `.`, `-` and `_` that starts and
//! ends with a letter or digit, ending at the end of the string, at white
//! space, or where extras, a version, a marker or a URL begins. What follows
//! the name selects a version of the package and never another package. Two
//! names are one package when they agree in lower case with every run of
//! `.`, `-` and `_` written alike, so `Foo_Bar` requires `foo-bar`. An
//! `{ include-group = "<group>" }` entry of a dependency group takes in
//! another group of the same manifest and is no requirement.
//!
//! A requirement naming a package another `pyproject.toml` of the repository
//! declares is a declared dependency from the requiring `pyproject.toml` to
//! that package's directory, however many lists name it. A requirement naming
//! the manifest's own package, or a package no manifest of the repository
//! declares, draws nothing. Neither does a name two packages of the
//! repository share: nothing tells which of them a requirement means, so
//! every manifest declaring a name some requirement names that way carries a
//! gap saying so.
//!
//! Every `.py` file is read, wherever it stands. A `.pyi` stub is not: it
//! restates a module that is usually present too. A file opens to show the
//! classes, as types, and the functions written at its top level, which
//! includes the blocks of an `if`, `try` or `with` written there, decorated
//! or not. A method of a class is a function inside the class, named
//! `Class.method`. A name starting with an underscore is not shown, nor is
//! anything inside what it names, and neither is a class or function nested
//! inside a class or function. A name bound several times - both arms of an
//! `if`, each `@overload`, a property and its setter - stands once per file
//! and kind, and its first binding in source order is the one that answers.
//!
//! An import statement starts at its file, wherever in the file it is
//! written. `import a.b` ends at the module `a.b`. `from m import n` ends at
//! the declaration `n` at the top level of `m`'s file; else at what `m`'s
//! file passes on under `n`; else, when `m` is a package, at its submodule
//! `n`; else at `m` itself. A name starting with an underscore that `m`'s
//! file declares ends at that file. A statement all of whose names reach
//! something more specific than `m` ends there alone; one with a name that
//! reaches nothing more specific, and `from m import *`, also ends at `m`.
//!
//! A name a file binds by an import written at its top level - the top level
//! its declarations stand at - is a name of its module, and the file passes
//! it on to whoever imports it from there. `from x import n` binds `n`, and
//! `from x import n as k` binds `k`, to the name `n` of `x`; `import a.b as
//! ab` binds `ab` to the module `a.b`, and `import a.b` binds `a` to the
//! module `a`. Each module resolves from the file that writes the import, as
//! any import of that file does. A name bound to a module ends at that
//! module. A name bound to a name of another module ends wherever that name
//! leads from there, through any number of files, and at that module when
//! nothing more specific answers. A name bound to a module outside the
//! repository, or to one several modules answer, ends at the module whose
//! file binds it. `from x import *` passes on every public declaration of
//! `x` and every public name `x` passes on, and no name starting with an
//! underscore; `__all__` is not read. A name the file declares or binds by
//! name wins over a star, and among several stars the first in source order
//! that offers the name answers. Where files pass a name on to each other in
//! a ring, it ends at the module where the ring closes: the module the walk
//! reaches a second time. An import inside a function or class binds a name
//! of its own and passes nothing on.
//!
//! A module is a `.py` file, a directory holding an
//! `__init__.py` - which wins over a `.py` file of the same name, and stands
//! for its directory - or a namespace package: a directory holding `.py`
//! files beneath it but no `__init__.py`, which ends an import at the
//! directory. A directory holding no `.py` file at all answers no import.
//!
//! A relative import resolves from the directory of the file that writes it,
//! one directory up for each dot beyond the first. An absolute import
//! resolves from a root, and nothing in a repository declares its roots, so
//! they are inferred: the repository root; every directory holding a
//! `pyproject.toml`, and the `src` directory beside it; and the directory
//! above the topmost directory of every chain of directories holding
//! `__init__.py`. The roots holding the importing file are tried first, and
//! the module found under exactly one of them is the end; when none of them
//! answers, the remaining roots are tried by the same rule. A repository of
//! several projects repeats names such as `utils` and `tests` in each, and a
//! file almost always means the one of its own project. A module found under
//! two roots or more of the same step draws nothing, and the importing file
//! carries one gap for that module however often it writes it. A module
//! found nowhere lies outside the repository - the standard library, an
//! installed package - and draws nothing.
//!
//! Beside its import statements, the source text witnesses what depends on
//! what through every name the rest of the file writes where a name can only
//! mean a declaration: the callee of a call, a decorator, a base class and a
//! metaclass, a type annotation - of a parameter, a return, an assignment, a
//! `type` alias, the bound of a type parameter - with the names inside its
//! subscripts and on either side of `|`, and the class an `isinstance` or
//! `issubclass` check, an `except` clause, a `raise` or a `match` class
//! pattern names. A string annotation is not read, nor is a name anywhere
//! else: a name passed, assigned or returned may mean any value.
//!
//! A dependency starts at the declaration that writes it. A name used in a
//! public top-level class or function starts there, its decorators, base
//! classes, parameter annotations, defaults and return annotation included;
//! in a public method of a public class, at the method; in a method starting
//! with an underscore, `__init__` among them, or anywhere else in the class
//! body, at the class. An import statement, top-level code, and everything a
//! class or function starting with an underscore writes start at the file: a
//! private declaration stands nowhere in the picture, so its coupling is the
//! file's own. Every binding of a name bound several times speaks as its one
//! declaration, and a method only a later binding writes speaks as the class.
//!
//! A name means what binds it where it is written, as Python scopes it per
//! function. A function binds its parameters and every name it assigns
//! anywhere in its body - by `=`, augmented or annotated assignment, a `for`
//! target, `with` or `except ... as`, `:=`, `del`, a `match` capture, a
//! nested `def` or `class`, `global` or `nonlocal` - and such a name means a
//! value nothing tells, before the binding as after it, so a use of it draws
//! nothing. A `match` pattern captures its bare names, the alias of an `as`,
//! and its star and double-star names; a dotted value such as `Color.RED`,
//! the class of a class pattern and the keyword of a keyword pattern capture
//! nothing. A name a function binds by an import resolves through that
//! import. A nested function, lambda or comprehension sees what the
//! functions around it bind; a comprehension's targets are its own, and what
//! a class body binds only the class body sees. Any other name is a name of
//! the module: the file's own declaration of it, a private one ending at the
//! file; else what a top-level import of the file binds under it; else a
//! public declaration a star import of the file brings in. An assignment at
//! the top level hides none of them: a module mostly rebinds an imported name
//! to keep its meaning, as an `ImportError` fallback does.
//!
//! A dependency ends at the most specific thing the name reaches. A bound
//! name ends where the import binding it leads, as an import through the
//! file would. A name followed by attributes reaches inside a module: while
//! it stands at a module, the next name resolves inside that module as a
//! name taken from it does, through submodules as far as they lead. So
//! `ab.go()` after `import a.b as ab`, `a.b.go()` after `import a.b`, and
//! `mod.go()` after `from pkg import mod` end at `go`, and at the module when
//! nothing more specific answers. A method is never an end: what it is
//! called on is a value whose class nothing tells, so `Body.create()` ends
//! at `Body`, and a method of a parameter or local ends nowhere. A name the
//! file binds to a module outside the repository, or to one several modules
//! answer, draws nothing.
//!
//! An edge that only restates where something stands - something on itself,
//! a declaration on its file or the file on its declarations, a method on
//! its class, anything on a directory that holds it - is no dependency, and
//! the same dependency read twice is one.
//!
//! A `pyproject.toml` that is not UTF-8 or not TOML, or whose `[project]` or
//! package name cannot be read, is a gap and declares nothing. A requirement
//! list or entry of a shape no Python tool accepts, and a requirement string
//! with no package name at its start, is a gap of its own, and everything
//! else the manifest declares still stands. A `.py` file that is not UTF-8 is
//! a gap and yields nothing; one holding syntax the grammar cannot read is a
//! gap, and everything around the unreadable part is still read.
//!
//! Nothing outside this crate knows any of this is Python-specific.

mod bindings;
mod declarations;
mod imports;
mod manifest;
mod modules;
mod packages;
mod references;
mod requirement;
mod top_level;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::AnalyzerName;
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DeclarationRef, DeclaredEnd, Dependency, DependencyEnd, DependencyStart,
    FileReading, GapReason, ImportCandidates, SourceAnalyzer, SourceStructure, Surveyed,
};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};

use crate::bindings::Bindings;
use crate::declarations::{DeclarationIndex, FileDeclarations};
use crate::imports::{Import, ImportForm, ImportedName, ImportedNames, ModuleReference};
use crate::manifest::{Manifests, Requirement};
use crate::modules::{Located, ModuleCatalogue, ModuleName, ModuleSurface, ResolvedModule};
use crate::packages::{DiscoveredPackage, Packages, RequiredPackage, SharedName};
use crate::references::{Head, Reference};

pub struct PythonSourceAnalyzer;

/// What the manifests and the module layout say of the project as a whole.
pub struct Survey {
    packages: Packages,
    requirements: Vec<Requirement>,
    catalogue: ModuleCatalogue,
}

/// What one source file contributes before its names resolve.
pub struct ParsedFile {
    path: SourcePath,
    declarations: FileDeclarations,
    imports: Vec<Import>,
    /// The names the file uses outside its import statements.
    references: Vec<Reference>,
    /// The class each public method of the file stands inside.
    enclosing: BTreeMap<DeclarationRef, DeclarationRef>,
}

impl ParsedFile {
    fn new(
        path: SourcePath,
        declarations: FileDeclarations,
        imports: Vec<Import>,
        references: Vec<Reference>,
    ) -> Self {
        let enclosing = declarations
            .declared
            .iter()
            .filter_map(|declaration| {
                Some((declaration.reference(), declaration.enclosing_reference()?))
            })
            .collect();
        Self {
            path,
            declarations,
            imports,
            references,
            enclosing,
        }
    }

    /// Whether a dependency of `from`, which this file writes, on `to` only
    /// restates where one of them stands: something on itself, or on what
    /// holds it, or the other way round.
    fn restates_containment(&self, from: &DependencyStart, to: &DependencyEnd) -> bool {
        let from = match from {
            DependencyStart::File(path) => DependencyEnd::File(path.clone()),
            DependencyStart::Declaration(declaration) => {
                DependencyEnd::Declaration(declaration.clone())
            }
        };
        from == *to || self.holds(to, &from) || self.holds(&from, to)
    }

    /// Whether `inner` stands inside `outer`: a file or a declaration in a
    /// directory, a declaration in its file, a method in its class.
    fn holds(&self, outer: &DependencyEnd, inner: &DependencyEnd) -> bool {
        match (outer, inner) {
            (DependencyEnd::Directory(directory), DependencyEnd::File(path)) => {
                modules::lies_within(path, directory)
            }
            (DependencyEnd::Directory(directory), DependencyEnd::Declaration(declaration)) => {
                modules::lies_within(&declaration.file, directory)
            }
            (DependencyEnd::File(path), DependencyEnd::Declaration(declaration)) => {
                declaration.file == *path
            }
            (DependencyEnd::Declaration(class), DependencyEnd::Declaration(member)) => {
                self.enclosing.get(member) == Some(class)
            }
            _ => false,
        }
    }
}

/// The declarations and bindings of every file, which names resolve
/// against.
#[derive(Default)]
pub struct Index {
    declarations: DeclarationIndex,
    bindings: Bindings,
}

impl Index {
    fn surface(&self) -> ModuleSurface<'_> {
        ModuleSurface {
            declarations: &self.declarations,
            bindings: &self.bindings,
        }
    }
}

/// What one file's sources witness: the dependencies drawn, and the
/// candidates of every module name the file writes that more than one module
/// answers, once per name.
#[derive(Default)]
pub struct Witnessed {
    dependencies: BTreeSet<Dependency>,
    ambiguous_imports: BTreeMap<(SourcePath, ModuleName), ImportCandidates>,
}

impl Witnessed {
    fn depend(&mut self, file: &ParsedFile, from: DependencyStart, to: DependencyEnd) {
        if !file.restates_containment(&from, &to) {
            self.dependencies.insert(Dependency::Import { from, to });
        }
    }

    /// An import statement starts at its file, whatever writes it.
    fn import(&mut self, file: &ParsedFile, to: DependencyEnd) {
        self.depend(file, DependencyStart::File(file.path.clone()), to);
    }

    /// The module an absolute name leads to from `file`. None when it leads
    /// outside the repository, or to several modules none of which can be
    /// told apart, which is remembered for the gap at the file.
    fn locate(
        &mut self,
        file: &ParsedFile,
        name: &ModuleName,
        catalogue: &ModuleCatalogue,
    ) -> Option<ResolvedModule> {
        match catalogue.resolve_absolute(&file.path, name) {
            Located::Within(module) => Some(module),
            Located::Ambiguous(candidates) => {
                self.ambiguous_imports
                    .entry((file.path.clone(), name.clone()))
                    .or_insert(candidates);
                None
            }
            Located::Outside => None,
        }
    }
}

/// What the requirements of every manifest declare: the dependencies on
/// packages of the repository, and the package names two packages or more
/// share that a requirement names.
#[derive(Default)]
struct Required {
    dependencies: Vec<Dependency>,
    shared_names: BTreeSet<SharedName>,
}

impl Required {
    fn require(&mut self, requirement: &Requirement, packages: &Packages) {
        match packages.resolve(&requirement.name) {
            RequiredPackage::Within(package) => {
                if package != requirement.manifest.directory() {
                    self.dependencies.push(Dependency::Declared {
                        manifest: requirement.manifest.clone(),
                        to: DeclaredEnd::Package(package),
                    });
                }
            }
            RequiredPackage::Shared(name) => {
                self.shared_names.insert(name);
            }
            RequiredPackage::Outside => {}
        }
    }
}

/// One gap at each importing file for each module name it writes that leads
/// to several modules.
fn ambiguity_gaps(
    ambiguous_imports: BTreeMap<(SourcePath, ModuleName), ImportCandidates>,
) -> impl Iterator<Item = AnalysisGap> {
    ambiguous_imports
        .into_iter()
        .map(|((path, name), candidates)| AnalysisGap {
            path,
            reason: GapReason::AmbiguousImport {
                import: name.to_string(),
                candidates,
            },
        })
}

impl SourceAnalyzer for PythonSourceAnalyzer {
    type Survey = Survey;
    /// Nothing for a file that is not UTF-8.
    type Reading = Option<ParsedFile>;
    type Index = Index;
    type Witness = Witnessed;

    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("Python").expect("the analyzer name is not empty")
    }

    fn survey(&self, files: &[SourceFile]) -> Surveyed<Survey> {
        let Manifests {
            packages,
            requirements,
            gaps,
        } = manifest::read(files);
        Surveyed {
            survey: Survey {
                packages,
                requirements,
                catalogue: ModuleCatalogue::build(files),
            },
            gaps,
        }
    }

    fn reads(&self, survey: &Survey, path: &SourcePath) -> bool {
        survey.catalogue.holds(path)
    }

    fn read(&self, _survey: &Survey, file: &SourceFile) -> FileReading<Option<ParsedFile>> {
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            return FileReading {
                reading: None,
                gaps: vec![AnalysisGap {
                    path: file.path.clone(),
                    reason: GapReason::NonUtf8Text,
                }],
            };
        };
        let (tree, gap) = cutaway_syntax_treesitter::parse(
            text,
            &file.path,
            &tree_sitter_python::LANGUAGE.into(),
        );
        let root = tree.root_node();
        FileReading {
            reading: Some(ParsedFile::new(
                file.path.clone(),
                declarations::read(root, text, &file.path),
                imports::read(root, text),
                references::read(root, text),
            )),
            gaps: gap.into_iter().collect(),
        }
    }

    /// A name resolves against the declarations and bindings of every file,
    /// indexed in file order so the first file to state a name answers for
    /// it.
    fn index(&self, survey: &Survey, readings: &[Option<ParsedFile>]) -> Index {
        let mut index = Index::default();
        for file in readings.iter().flatten() {
            index
                .declarations
                .add(&file.path, &file.declarations.top_level);
            index
                .bindings
                .add(&file.path, &file.imports, &survey.catalogue);
        }
        index
    }

    fn witness(&self, survey: &Survey, index: &Index, reading: &Option<ParsedFile>) -> Witnessed {
        let mut witnessed = Witnessed::default();
        if let Some(file) = reading {
            witness_imports(file, &survey.catalogue, index.surface(), &mut witnessed);
            witness_references(file, &survey.catalogue, index.surface(), &mut witnessed);
        }
        witnessed
    }

    fn resolve(
        &self,
        survey: Survey,
        _index: Index,
        readings: Vec<Option<ParsedFile>>,
        witnesses: Vec<Witnessed>,
    ) -> SourceStructure {
        let Survey {
            packages,
            requirements,
            catalogue: _,
        } = survey;
        let mut required = Required::default();
        for requirement in &requirements {
            required.require(requirement, &packages);
        }
        let (dependencies, ambiguous_imports): (Vec<_>, Vec<_>) = witnesses
            .into_iter()
            .map(|witnessed| (witnessed.dependencies, witnessed.ambiguous_imports))
            .unzip();
        let dependencies: BTreeSet<Dependency> = dependencies
            .into_iter()
            .flatten()
            .chain(required.dependencies)
            .collect();
        let ambiguous_imports = ambiguous_imports.into_iter().flatten().collect();
        let mut gaps = packages.shared_name_gaps(&required.shared_names);
        gaps.extend(ambiguity_gaps(ambiguous_imports));

        SourceStructure {
            marks: packages.iter().map(DiscoveredPackage::mark).collect(),
            declarations: readings
                .into_iter()
                .flatten()
                .flat_map(|file| file.declarations.declared)
                .collect(),
            dependencies: dependencies.into_iter().collect(),
            gaps,
        }
    }
}

/// Turns one file's import statements into dependencies, each starting at
/// the file.
fn witness_imports(
    file: &ParsedFile,
    catalogue: &ModuleCatalogue,
    surface: ModuleSurface<'_>,
    witnessed: &mut Witnessed,
) {
    for import in &file.imports {
        match &import.form {
            ImportForm::Module(module) => {
                if let Some(module) = witnessed.locate(file, &module.name, catalogue) {
                    witnessed.import(file, module.end());
                }
            }
            ImportForm::From { module, names } => {
                let module = match module {
                    ModuleReference::Absolute(name) => witnessed.locate(file, name, catalogue),
                    ModuleReference::Relative { levels, name } => {
                        catalogue.resolve_relative(&file.path, *levels, name.as_ref())
                    }
                };
                let Some(module) = module else {
                    continue;
                };
                // Each name ends where it leads, which is the module itself
                // when nothing more specific answers; so the statement names
                // its module as a whole unless every name it takes reaches
                // something more specific.
                let ends: Vec<DependencyEnd> = match names {
                    ImportedNames::Listed(names) if !names.is_empty() => names
                        .iter()
                        .map(|name| match name {
                            ImportedName::Name { name, .. } => {
                                catalogue.resolve_name(&module, name, surface).end()
                            }
                            ImportedName::Dotted => module.end(),
                        })
                        .collect(),
                    ImportedNames::Listed(_) | ImportedNames::Everything => vec![module.end()],
                };
                for end in ends {
                    witnessed.import(file, end);
                }
            }
        }
    }
}

/// Turns the names one file uses into dependencies, each starting at the
/// declaration that speaks where the name is written.
fn witness_references(
    file: &ParsedFile,
    catalogue: &ModuleCatalogue,
    surface: ModuleSurface<'_>,
    witnessed: &mut Witnessed,
) {
    for reference in &file.references {
        let Some(to) = resolve_reference(file, reference, catalogue, surface) else {
            continue;
        };
        let from = file
            .declarations
            .attributions
            .speaker_at(reference.offset)
            .cloned()
            .map_or_else(
                || DependencyStart::File(file.path.clone()),
                DependencyStart::Declaration,
            );
        witnessed.depend(file, from, to);
    }
}

/// Where one used name leads; None where it leads nowhere the picture
/// holds. A name of the module is the file's own declaration first - a
/// private one ends at the file - then what a top-level import bound under
/// it, then what a star import brings in. The names after it reach inside a
/// module and no deeper: a method is never an end, since what it is called
/// on is a value whose class nothing tells.
fn resolve_reference(
    file: &ParsedFile,
    reference: &Reference,
    catalogue: &ModuleCatalogue,
    surface: ModuleSurface<'_>,
) -> Option<DependencyEnd> {
    let head = &reference.name.head;
    let taken = match &reference.head {
        Head::Module => {
            if let Some(own) = surface.declarations.declaration(&file.path, head) {
                return Some(if own.public {
                    DependencyEnd::Declaration(own.reference.clone())
                } else {
                    DependencyEnd::File(file.path.clone())
                });
            }
            match surface.bindings.bound(&file.path, head) {
                Some(bound) => catalogue.follow(bound, surface),
                None => catalogue.starred(&file.path, head, surface),
            }
        }
        Head::Imported(binding) => {
            catalogue.follow(&bindings::resolve(&file.path, binding, catalogue), surface)
        }
    }?;
    Some(
        catalogue
            .descend(taken, &reference.name.members, surface)
            .end(),
    )
}

#[cfg(test)]
mod tests;
