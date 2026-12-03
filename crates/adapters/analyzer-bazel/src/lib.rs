//! Bazel ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for
//! repositories built with Bazel.
//!
//! The directory tree is the structure of the picture, and this analyzer only
//! adds to it. A directory holding a `MODULE.bazel`, `WORKSPACE` or
//! `WORKSPACE.bazel` file is the root of a workspace, and every file belongs
//! to the nearest workspace root at or above it; where there is none, the
//! repository root stands in. The contents of a `WORKSPACE` file are not
//! read. A `REPO.bazel` makes no workspace root and is not read, whatever it
//! holds, and neither is a `.bazelignore`: a directory it lists is read like
//! any other. A directory holding a `BUILD.bazel` or `BUILD` file is a Bazel
//! package; where both stand, `BUILD.bazel` is the one read, as Bazel reads
//! it, and the `BUILD` beside it is not read at all. The package marks its
//! directory as a "bazel package" under its label inside its workspace -
//! `//tools/lint`, and `//` for the package at the workspace root - so a
//! package of a workspace nested in the repository carries the name that
//! workspace knows it by. A file's package is the nearest package directory
//! at or above it inside its workspace. A file named like `zlib.BUILD`,
//! written for a repository outside this one, makes no package. A `BUILD`
//! file declares nothing: its targets are not in the picture.
//!
//! The `MODULE.bazel` of a workspace root is read for three calls.
//! `module(name = "x")` marks its directory as a "bazel module" under `x`,
//! beside any package mark the directory carries; a `module()` without a
//! name, or no `module()` at all, marks nothing. Only the first `module()` of
//! the file is read, as Bazel admits one. A `bazel_dep()` whose module
//! a `local_path_override()` of the same file points at a directory is a
//! declared dependency of the `MODULE.bazel` on that directory, where it is a
//! module of the tree: its own `MODULE.bazel` names a module, whatever name
//! that is. The path is read relative to the file's directory and may climb
//! with `..`. A path leaving the repository, a directory naming no module, a
//! `bazel_dep` without a local override and a module depending on itself
//! draw nothing, and so does a `bazel_dep` whose `repo_name` is `None`, which
//! only takes part in choosing versions. What `include()` pulls in, every
//! other kind of override, `use_extension`, `use_repo` and every other call
//! or label of the file are not read, and are no gap.
//!
//! A label is read into its repository, its package and its target. Where a
//! label ends is one answer for every reader of labels: a file of the tree
//! that the target names and that lies in the named package, else the
//! directory of the named package, else nothing. `//` reads from the
//! workspace of the file writing the label, so a nested workspace resolves
//! its own labels, and its packages lie beyond the reach of the workspace
//! around it. `@//` and `@@//` read from the outermost workspace above the
//! file.
//! `@name` reads through the `MODULE.bazel` of the file's workspace: the
//! name its own module goes by - its `repo_name`, else its `name` - is that
//! workspace, and the name a `bazel_dep` with a local override goes by - its
//! `repo_name`, else its `name` - is the directory the override points at,
//! read as a workspace root whether or not it names a module. Any other
//! name, and any name written `@@name`, lies outside the tree and draws
//! nothing. A label whose package directory holds no `BUILD` file draws
//! nothing and declares no gap: a broken label is the build's to report. A
//! target that is no file of the tree - a rule, a generated file - ends at
//! the directory of its package, and so does a file lying in a package below
//! the one named.
//!
//! Every plain string literal of a `BUILD` file whose whole content is a
//! label naming its package (`//...`, `@...//...`) is a declared dependency
//! of that file, wherever it stands: in any attribute of any rule, in every
//! condition and branch of a `select()`, in the arguments of a macro. This
//! needs no evaluation of the file and no list of known rules, which every
//! custom rule would break. The values of `visibility` and
//! `default_visibility`, everything inside a `package_group()`, and the label
//! a `load()` names are no declared dependency. A label starting with `:` or
//! written bare names the file's own package, and a label ending in the
//! file's own package draws nothing. Wildcards and text holding a space or a
//! format placeholder are no labels. Only a plain literal is read: a raw,
//! byte or formatted string is not, nor one holding an escape sequence, and
//! neither is a label that code builds (`"//foo:" + name`), which cannot be
//! told reliably and so is no gap either. A label written in a `.bzl` file is
//! no declared dependency: it belongs to whoever calls the macro or rule. The
//! same dependency read twice is one.
//!
//! A `.bzl` file shows what it defines for others to load. A top-level `def`
//! is a function. A top-level name bound to a call of `rule`, `macro`,
//! `aspect`, `repository_rule` or `module_extension` is a function too,
//! because it is called like one. A top-level name bound to a call of
//! `provider` is a type, and so is the first of the two names a
//! `provider(init = ...)` is unpacked into. Other top-level values are not
//! shown, and neither is a name starting with an underscore, which is private
//! to its file. A top-level name bound to another bare name (`foo = _foo`)
//! passes it on. A public name passing names on, through any number of names
//! of its file, to a private declaration is that declaration under the
//! public name: `def _foo` with `foo = _foo` shows the function `foo`, and
//! `_FooInfo = provider()` with `FooInfo = _FooInfo` the type `FooInfo`.
//! Every public name passing one private declaration on is shown. Where a
//! public declaration stands along the way, the name stands for that
//! declaration and shows nothing of its own. A name passing on any other
//! value or a name the file loaded, and names passing each other on in a
//! ring, show nothing either. A name bound twice is declared once, by its
//! first binding in source order.
//!
//! A `load()` in a `.bzl` file or in the `BUILD` file read for a package is
//! an import, and it starts at the loading file. Its label is read as every
//! label is, a `:name` label relative to the loading file's package and not
//! to its directory, and only a `.bzl` file of the tree answers it, because
//! Bazel loads no other. A label naming anything else, a relative label in a
//! file with no package at or above it, and a label that is no plain string
//! literal draw nothing and are no gap. `"a"` loads `a`, and `b = "a"` loads
//! `a` under the local name `b`. A loaded name ends at the declaration the
//! loaded file shows under it or passes it on to, else at that file: a name
//! starting with an underscore, a name bound to any other value and a name
//! the file does not bind all end there. A statement all of whose names
//! reach a declaration ends at those declarations alone; any other statement
//! also ends at the file it loads. A name passed on to a name its file
//! loaded goes on to whatever that load reaches, through any number of
//! files, and names passing each other on in a ring across files end at the
//! file where the ring closes. A name a file only loaded is not offered by
//! it, because a `load()` binds its names in the loading file alone. An
//! import pointing at the loading file itself is no dependency, and the same
//! import read twice is one.
//!
//! The code of a `.bzl` file witnesses what it uses. Every bare name in
//! expression position is a use: a callee, an argument, an element of a
//! list or a dictionary, a subscript, the object an attribute is read from.
//! A keyword argument's name, an attribute after a dot, a name a statement
//! binds, what a string holds and a type annotation are not. A name that a
//! function around the use binds is no use of anything else: a parameter,
//! or a local variable bound anywhere in its body, before or after the use,
//! by an assignment, also unpacked or augmented, a `for` target or a nested
//! `def`. Neither is a name a comprehension or a lambda around it binds. A
//! parameter's default value is read around its function.
//!
//! A use starts at the declaration whose definition holds it: the body of a
//! public `def`, the call defining any other public declaration, and the
//! definition of a private declaration a public name passes on, which speaks
//! as that public declaration, the first in source order where several do.
//! Top-level code, the `load()` statements and the definition of any other
//! private declaration start at the file. A use ends where the name leads in
//! its file. The file's own top-level binding of it answers first: the use
//! ends at the declaration the name stands for there, its own or the one it
//! passes on to; a name passing on a name the file loaded goes on as that
//! name does; anything else ends at the file. Else what a `load()` of the
//! file bound under the name answers, ending exactly where that `load()`
//! ends for the name. A use of a loaded name its file shows no declaration
//! under therefore ends at that file. A name the file binds neither way, a
//! builtin among them, leads nowhere. A dependency that only restates where
//! something stands - a declaration on itself or on its own file, the file
//! on its own declarations - is no dependency, and the same dependency read
//! twice is one. A `BUILD` file declares nothing, so every use there would
//! start at the file and end where its `load()` statements already end: its
//! uses are not read.
//!
//! A `BUILD` file that is not UTF-8 is a gap, and its package still stands.
//! A `BUILD` file with syntax the grammar cannot read is a gap, and every
//! label around the break is still read. A `.bzl` file that is not UTF-8 is
//! a gap, and it declares, loads and uses nothing. A `.bzl` file with syntax
//! the grammar cannot read is a gap, and every declaration and every use
//! around the break is still read; a use inside the construct holding the
//! break is not, and every name written there counts as bound by the
//! function around it. Syntax the grammar reads but Starlark does not have
//! (`with`, `match`, `del`, decorators, `exec` and `print` statements) is
//! read the same way. In either kind of file, every `load()` around the
//! break is still read; the `load()` holding it is not. A `MODULE.bazel`
//! that is not UTF-8 is a gap, and its directory is still a workspace root.
//! A `MODULE.bazel` with syntax the grammar cannot read is a gap, and every
//! call around the break is still read; the call holding it is not. A
//! `name`, `repo_name`, `module_name` or `path` of the calls it reads, given
//! as anything but a plain string literal, is a gap of that part of the
//! file: what needs the argument is absent, and everything else is read. An
//! empty string is read as an argument not given, as Bazel reads it.
//!
//! Nothing outside this crate knows any of this is Bazel-specific.

mod build_file;
mod catalogue;
mod declarations;
mod label;
mod loads;
mod module_file;
mod names;
mod references;
mod starlark;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::AnalyzerName;
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DeclaredEnd, Dependency, DependencyEnd, DependencyStart, FileReading, GapReason,
    SourceAnalyzer, SourceStructure, Surveyed,
};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};

use crate::catalogue::{Catalogue, LabelEnd};
use crate::declarations::TopLevel;
use crate::label::Label;
use crate::loads::LoadedName;
use crate::names::{FileNames, NameIndex};

pub struct BazelSourceAnalyzer;

/// What the manifests and the package layout say of the project as a whole.
pub struct Survey {
    catalogue: Catalogue,
}

/// A file this analyzer reads with the Starlark grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StarlarkFile {
    /// The `BUILD` file read for its package: its labels and its `load()`
    /// statements.
    Build,
    /// A `.bzl` file: its declarations and its `load()` statements.
    Bzl,
}

/// What one UTF-8 file read with the Starlark grammar holds, before loaded
/// names resolve.
pub struct StarlarkReading {
    path: SourcePath,
    loads: Vec<ResolvedLoad>,
    content: StarlarkContent,
}

/// What one file holds besides its `load()` statements, by the kind of file
/// it is.
enum StarlarkContent {
    /// The declared dependencies of a `BUILD` file.
    Build { dependencies: Vec<Dependency> },
    /// What a `.bzl` file binds, and the bare names its code uses.
    Bzl { names: FileNames, uses: Vec<Use> },
}

/// One use of a bare name, with what speaks for it.
struct Use {
    from: DependencyStart,
    name: String,
}

/// A `load()` whose label names a `.bzl` file of the tree.
struct ResolvedLoad {
    file: SourcePath,
    names: Vec<LoadedName>,
}

impl SourceAnalyzer for BazelSourceAnalyzer {
    type Survey = Survey;
    /// Nothing for a file that is not UTF-8.
    type Reading = Option<StarlarkReading>;
    type Index = NameIndex;
    /// The imports one file's `load()` statements and uses draw.
    type Witness = BTreeSet<Dependency>;

    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("Bazel").expect("the analyzer name is not empty")
    }

    fn survey(&self, files: &[SourceFile]) -> Surveyed<Survey> {
        let mut gaps = Vec::new();
        let catalogue = Catalogue::build(files, &mut gaps);
        Surveyed {
            survey: Survey { catalogue },
            gaps,
        }
    }

    fn reads(&self, survey: &Survey, path: &SourcePath) -> bool {
        starlark_file(&survey.catalogue, path).is_some()
    }

    fn read(&self, survey: &Survey, file: &SourceFile) -> FileReading<Option<StarlarkReading>> {
        let catalogue = &survey.catalogue;
        let role = starlark_file(catalogue, &file.path)
            .expect("only files the analyzer reads with the Starlark grammar are read");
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
            &tree_sitter_starlark::LANGUAGE.into(),
        );
        let root = tree.root_node();
        let loads: Vec<ResolvedLoad> = loads::read(root, text)
            .into_iter()
            .filter_map(|load| {
                Some(ResolvedLoad {
                    file: loaded_file(catalogue, &file.path, &load.label)?,
                    names: load.names,
                })
            })
            .collect();
        let content = match role {
            StarlarkFile::Build => StarlarkContent::Build {
                dependencies: build_file_dependencies(catalogue, &file.path, root, text),
            },
            StarlarkFile::Bzl => {
                let mut names = FileNames {
                    top_level: TopLevel::read(root, text),
                    loaded: BTreeMap::new(),
                };
                for load in &loads {
                    names.load(&load.file, &load.names);
                }
                let uses = attributed_uses(&file.path, &names.top_level, root, text);
                StarlarkContent::Bzl { names, uses }
            }
        };
        FileReading {
            reading: Some(StarlarkReading {
                path: file.path.clone(),
                loads,
                content,
            }),
            gaps: gap.into_iter().collect(),
        }
    }

    /// A loaded name resolves against what every `.bzl` file binds, so every
    /// file is indexed before any load resolves.
    fn index(&self, _survey: &Survey, readings: &[Option<StarlarkReading>]) -> NameIndex {
        let mut index = NameIndex::default();
        for reading in readings.iter().flatten() {
            if let StarlarkContent::Bzl { names, .. } = &reading.content {
                index.add(reading.path.clone(), names.clone());
            }
        }
        index
    }

    fn witness(
        &self,
        _survey: &Survey,
        names: &NameIndex,
        reading: &Option<StarlarkReading>,
    ) -> BTreeSet<Dependency> {
        let Some(file) = reading else {
            return BTreeSet::new();
        };
        let mut imports = BTreeSet::new();
        witness_loads(file, names, &mut imports);
        if let StarlarkContent::Bzl { uses, .. } = &file.content {
            witness_uses(&file.path, uses, names, &mut imports);
        }
        imports
    }

    fn resolve(
        &self,
        survey: Survey,
        _names: NameIndex,
        readings: Vec<Option<StarlarkReading>>,
        witnesses: Vec<BTreeSet<Dependency>>,
    ) -> SourceStructure {
        let Survey { catalogue } = survey;
        let mut dependencies: BTreeSet<Dependency> = catalogue
            .module_dependencies()
            .map(|(manifest, directory)| Dependency::Declared {
                manifest: manifest.clone(),
                to: DeclaredEnd::Package(directory.clone()),
            })
            .collect();

        let mut declarations = Vec::new();
        for reading in readings.into_iter().flatten() {
            match reading.content {
                StarlarkContent::Build {
                    dependencies: declared,
                } => dependencies.extend(declared),
                StarlarkContent::Bzl { names, .. } => {
                    declarations.extend(names.top_level.declarations(&reading.path));
                }
            }
        }
        dependencies.extend(witnesses.into_iter().flatten());

        SourceStructure {
            marks: catalogue.marks(),
            declarations,
            dependencies: dependencies.into_iter().collect(),
            gaps: Vec::new(),
        }
    }
}

/// How the analyzer reads the file, where it reads it at all.
fn starlark_file(catalogue: &Catalogue, path: &SourcePath) -> Option<StarlarkFile> {
    if catalogue.is_read_build_file(path) {
        Some(StarlarkFile::Build)
    } else if is_bzl(path) {
        Some(StarlarkFile::Bzl)
    } else {
        None
    }
}

fn is_bzl(path: &SourcePath) -> bool {
    path.extension() == Some("bzl")
}

/// The declared dependencies of the `BUILD` file at `path`: every label it
/// writes that ends outside its own package.
fn build_file_dependencies(
    catalogue: &Catalogue,
    path: &SourcePath,
    root: tree_sitter::Node<'_>,
    text: &str,
) -> Vec<Dependency> {
    let own_package = path.directory();
    build_file::labels(root, text)
        .into_iter()
        .filter_map(|label| {
            let to = match catalogue.resolve(path, &label)? {
                LabelEnd::Package(directory) if directory != own_package => {
                    DeclaredEnd::Package(directory)
                }
                LabelEnd::File(file) if catalogue.package_of(&file) != Some(&own_package) => {
                    DeclaredEnd::File(file)
                }
                LabelEnd::Package(_) | LabelEnd::File(_) => return None,
            };
            Some(Dependency::Declared {
                manifest: path.clone(),
                to,
            })
        })
        .collect()
}

/// The `.bzl` file a `load()` in `from` writing `label` reads. Only a file
/// of the tree answers, and only a `.bzl` one, because Bazel loads no other.
fn loaded_file(catalogue: &Catalogue, from: &SourcePath, label: &Label) -> Option<SourcePath> {
    match catalogue.resolve(from, label)? {
        LabelEnd::File(path) if is_bzl(&path) => Some(path),
        LabelEnd::File(_) | LabelEnd::Package(_) => None,
    }
}

/// Turns one file's `load()` statements into imports. A `load()` is the
/// file's plumbing, so it starts at the file.
fn witness_loads(file: &StarlarkReading, names: &NameIndex, imports: &mut BTreeSet<Dependency>) {
    let from = DependencyStart::File(file.path.clone());
    for load in &file.loads {
        let mut ends: Vec<DependencyEnd> = load
            .names
            .iter()
            .map(|loaded| names.offered(&load.file, &loaded.name))
            .collect();
        // The statement names its file as a whole unless every name it
        // loads reaches a declaration, which is the more specific end.
        let names_declarations_alone = !ends.is_empty()
            && ends
                .iter()
                .all(|end| matches!(end, DependencyEnd::Declaration(_)));
        if !names_declarations_alone {
            ends.push(DependencyEnd::File(load.file.clone()));
        }
        for to in ends {
            if !restates_containment(&from, &to) {
                imports.insert(Dependency::Import {
                    from: from.clone(),
                    to,
                });
            }
        }
    }
}

/// Every use of a bare name in the `.bzl` file at `path`, each started at
/// the declaration speaking for where it is written, else at the file.
fn attributed_uses(
    path: &SourcePath,
    top_level: &TopLevel,
    root: tree_sitter::Node<'_>,
    text: &str,
) -> Vec<Use> {
    references::referenced(root, text)
        .into_iter()
        .map(|reference| Use {
            from: top_level.speaker_at(reference.at).map_or_else(
                || DependencyStart::File(path.clone()),
                |speaker| DependencyStart::Declaration(speaker.reference(path)),
            ),
            name: reference.name,
        })
        .collect()
}

/// Turns the uses of bare names in one file into imports, each ending where
/// the name leads. A name the file binds neither at its top level nor
/// through a `load()` leads nowhere.
fn witness_uses(
    path: &SourcePath,
    uses: &[Use],
    names: &NameIndex,
    imports: &mut BTreeSet<Dependency>,
) {
    for used in uses {
        let Some(to) = names.used(path, &used.name) else {
            continue;
        };
        if !restates_containment(&used.from, &to) {
            imports.insert(Dependency::Import {
                from: used.from.clone(),
                to,
            });
        }
    }
}

/// Whether a dependency of `from` on `to` only restates where one of them
/// stands: something on itself, a declaration on its own file, or a file on
/// a declaration it holds. Every declaration of this analyzer stands
/// directly in its file.
fn restates_containment(from: &DependencyStart, to: &DependencyEnd) -> bool {
    match (from, to) {
        (DependencyStart::File(from), DependencyEnd::File(to)) => from == to,
        (DependencyStart::File(file), DependencyEnd::Declaration(declaration))
        | (DependencyStart::Declaration(declaration), DependencyEnd::File(file)) => {
            declaration.file == *file
        }
        (DependencyStart::Declaration(from), DependencyEnd::Declaration(to)) => from == to,
        (_, DependencyEnd::Directory(_)) => false,
    }
}

#[cfg(test)]
mod tests;
