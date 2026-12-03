//! Where a tree's workspaces and packages stand, and where a label written
//! in one of its files ends.
//!
//! A workspace root is a directory holding `MODULE.bazel`, `WORKSPACE` or
//! `WORKSPACE.bazel`, and every file belongs to the nearest one at or above
//! its directory; the repository root stands in where there is none. A
//! package is a directory holding `BUILD.bazel` or `BUILD`, read from
//! `BUILD.bazel` where both stand. A file's package is the nearest package
//! directory at or above it inside its workspace. The `MODULE.bazel` of a
//! workspace root names its module and the repositories its labels reach by
//! name.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use cutaway_architecture::{Colour, MarkLabel, PackageName, PathSegment};
use cutaway_inspection::ports::source_analyzer::{AnalysisGap, DirectoryMark};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::label::{Label, PackagePart, Repository};
use crate::module_file::{self, ModuleFile};

/// The colour a Bazel mark is painted in.
const MARK_COLOUR: Colour = Colour {
    red: 118,
    green: 210,
    blue: 117,
};

const WORKSPACE_MARKERS: [&str; 3] = ["MODULE.bazel", "WORKSPACE", "WORKSPACE.bazel"];

/// Every workspace, module, package and file of one tree.
pub struct Catalogue {
    files: HashSet<SourcePath>,
    workspaces: BTreeSet<DirectoryPath>,
    /// What the `MODULE.bazel` of each workspace root holding one says.
    modules: BTreeMap<DirectoryPath, ModuleFile>,
    packages: BTreeMap<DirectoryPath, Package>,
}

/// One package: the `BUILD` file read for it and the workspace it lies in.
struct Package {
    build_file: SourcePath,
    workspace: DirectoryPath,
}

/// Where a label ends in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelEnd {
    /// A file standing in the tree that the label's package holds.
    File(SourcePath),
    /// The directory of the package the label names, for any target that
    /// is no file of the tree.
    Package(DirectoryPath),
}

impl Catalogue {
    /// The catalogue of the tree. Every `MODULE.bazel` is read here, once,
    /// and every place one cannot be read is declared in `gaps`.
    pub fn build(files: &[SourceFile], gaps: &mut Vec<AnalysisGap>) -> Self {
        let mut workspaces = BTreeSet::new();
        let mut modules = BTreeMap::new();
        let mut build_files: BTreeMap<DirectoryPath, SourcePath> = BTreeMap::new();
        for file in files {
            let name = file.path.file_name().as_str();
            if WORKSPACE_MARKERS.contains(&name) {
                workspaces.insert(file.path.directory());
            }
            match name {
                "MODULE.bazel" => {
                    modules.insert(file.path.directory(), module_file::read(file, gaps));
                }
                "BUILD.bazel" => {
                    build_files.insert(file.path.directory(), file.path.clone());
                }
                "BUILD" => {
                    build_files
                        .entry(file.path.directory())
                        .or_insert_with(|| file.path.clone());
                }
                _ => {}
            }
        }
        let mut catalogue = Self {
            files: files.iter().map(|file| file.path.clone()).collect(),
            workspaces,
            modules,
            packages: BTreeMap::new(),
        };
        catalogue.packages = build_files
            .into_iter()
            .map(|(directory, build_file)| {
                let workspace = catalogue.workspace_of(&directory);
                (
                    directory,
                    Package {
                        build_file,
                        workspace,
                    },
                )
            })
            .collect();
        catalogue
    }

    /// Whether the file is the one read for its package.
    pub fn is_read_build_file(&self, path: &SourcePath) -> bool {
        self.packages
            .get(&path.directory())
            .is_some_and(|package| package.build_file == *path)
    }

    /// The mark of every package, named by its label inside its workspace
    /// (`//tools/lint`, and `//` for the package at the workspace's root),
    /// and of every module, named by its name.
    pub fn marks(&self) -> Vec<DirectoryMark> {
        let packages = self.packages.iter().map(|(directory, package)| {
            let inside: Vec<&str> = directory.segments()[package.workspace.segments().len()..]
                .iter()
                .map(PathSegment::as_str)
                .collect();
            DirectoryMark {
                directory: directory.clone(),
                label: MarkLabel::new("bazel package").expect("the label is not empty"),
                package: PackageName::new(format!("//{}", inside.join("/")))
                    .expect("a package label is never empty"),
                colour: MARK_COLOUR,
            }
        });
        let modules = self.modules.iter().filter_map(|(directory, module)| {
            Some(DirectoryMark {
                directory: directory.clone(),
                label: MarkLabel::new("bazel module").expect("the label is not empty"),
                package: module.name.clone()?,
                colour: MARK_COLOUR,
            })
        });
        packages.chain(modules).collect()
    }

    /// Every module a `MODULE.bazel` depends on through a local override:
    /// the file, and the directory of a module of the tree. A directory
    /// whose `MODULE.bazel` names no module is no module.
    pub fn module_dependencies(&self) -> impl Iterator<Item = (&SourcePath, &DirectoryPath)> {
        self.modules.values().flat_map(move |module| {
            module
                .dependencies
                .iter()
                .filter(|directory| {
                    self.modules
                        .get(directory)
                        .is_some_and(|target| target.name.is_some())
                })
                .map(move |directory| (&module.path, directory))
        })
    }

    /// The package the file lies in: the nearest package directory at or
    /// above it inside its workspace.
    pub fn package_of(&self, file: &SourcePath) -> Option<&DirectoryPath> {
        let directory = file.directory();
        let workspace_depth = self.workspace_of(&directory).segments().len();
        std::iter::successors(Some(directory), DirectoryPath::parent)
            .take_while(|directory| directory.segments().len() >= workspace_depth)
            .find_map(|directory| {
                self.packages
                    .get_key_value(&directory)
                    .map(|(found, _)| found)
            })
    }

    /// Where the label `from` writes ends: the file it names where that file
    /// stands in the tree and lies in the package the label names, else the
    /// directory of that package. Nothing where that directory is no package
    /// of the label's workspace, or the label names a repository outside the
    /// tree.
    pub fn resolve(&self, from: &SourcePath, label: &Label) -> Option<LabelEnd> {
        let package = match &label.package {
            PackagePart::Relative => self.package_of(from)?.clone(),
            PackagePart::Explicit { repository, path } => {
                let root = self.repository_root(from, repository)?;
                let directory = path.within(&root);
                if self.packages.get(&directory)?.workspace != root {
                    return None;
                }
                directory
            }
        };
        let file = label.target.within(&package);
        Some(
            if self.files.contains(&file) && self.package_of(&file) == Some(&package) {
                LabelEnd::File(file)
            } else {
                LabelEnd::Package(package)
            },
        )
    }

    /// The workspace root a repository a label names stands at, as seen from
    /// the file writing it. A name finds a repository only through the
    /// `MODULE.bazel` of the file's workspace: its own module, or a module
    /// it depends on through a local override. Every other name, and every
    /// canonical name, lies outside the tree.
    fn repository_root(&self, from: &SourcePath, repository: &Repository) -> Option<DirectoryPath> {
        match repository {
            Repository::Current => Some(self.workspace_of(&from.directory())),
            Repository::Main => Some(self.outermost_workspace_of(&from.directory())),
            Repository::Apparent(name) => self
                .modules
                .get(&self.workspace_of(&from.directory()))?
                .repositories
                .get(name)
                .cloned(),
            Repository::Canonical(_) => None,
        }
    }

    /// The nearest workspace root at or above the directory, else the
    /// repository root.
    fn workspace_of(&self, directory: &DirectoryPath) -> DirectoryPath {
        self.workspaces_above(directory)
            .next()
            .unwrap_or_else(DirectoryPath::root)
    }

    /// The farthest workspace root at or above the directory, else the
    /// repository root.
    fn outermost_workspace_of(&self, directory: &DirectoryPath) -> DirectoryPath {
        self.workspaces_above(directory)
            .last()
            .unwrap_or_else(DirectoryPath::root)
    }

    /// The workspace roots at or above the directory, nearest first.
    fn workspaces_above(&self, directory: &DirectoryPath) -> impl Iterator<Item = DirectoryPath> {
        std::iter::successors(Some(directory.clone()), DirectoryPath::parent)
            .filter(|directory| self.workspaces.contains(directory))
    }
}
