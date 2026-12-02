//! The Go packages of the repository, and import resolution against them.
//!
//! In Go the unit of encapsulation is the directory, not the file: the files
//! of one directory share a namespace, compile together, and are imported
//! together under one path. A directory that directly holds `.go` files of a
//! module is therefore one Go package. The tree already holds that directory
//! and every file in it, so a package adds nothing to the tree: it carries no
//! mark, and the name its `package` clause gives it only binds the qualifier
//! an import introduces. An import of the package ends at its directory - the
//! directory holding go.mod for the package at the module root.
//!
//! Which files exist at all is the go tool's decision, not this adapter's.
//! The go tool excludes `vendor` and `testdata` directories and every name
//! starting with `.` or `_` from the build, and a file outside every module
//! belongs to no build at all, so such files are part of no package.

use std::collections::BTreeMap;

use cutaway_architecture::{PackageName, PathSegment};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::manifest::{ModuleMatch, Modules};

/// One directory of `.go` files the go tool builds, and the module it
/// belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    directory: DirectoryPath,
    /// Index into the modules, of the module that owns this directory.
    module: usize,
}

/// Where an import path leads.
#[derive(Debug, PartialEq, Eq)]
pub enum Resolution<'a> {
    /// The directory of the package the import names, inside the repository.
    Inside(DirectoryPath),
    /// The import leads into a module of the repository but names a
    /// directory the tree does not hold as a package of it: the directory
    /// holding that module's go.mod, the most specific thing the import
    /// names. What the missing package declares is unknown.
    Unheld(DirectoryPath),
    /// The import leads through a module path several go.mod files declare,
    /// so it names no one directory.
    Shared(&'a PackageName),
    /// The import names nothing of the repository.
    Outside,
}

pub struct PackageCatalog {
    packages: Vec<Package>,
    by_directory: BTreeMap<DirectoryPath, usize>,
    /// Source path -> package index, for the files the go tool builds.
    by_file: BTreeMap<SourcePath, usize>,
}

impl PackageCatalog {
    pub fn build(modules: &Modules, files: &[SourceFile]) -> Self {
        let mut packages: Vec<Package> = Vec::new();
        let mut by_directory: BTreeMap<DirectoryPath, usize> = BTreeMap::new();
        let mut by_file = BTreeMap::new();
        for file in files {
            if file.path.extension() != Some("go") {
                continue;
            }
            let directory = file.path.directory();
            // Files outside every module are outside the build: modules mode
            // knows no GOPATH, so nothing can import them.
            let Some(module) = modules.owning(&directory) else {
                continue;
            };
            let depth = modules.get(module).directory().segments().len();
            if is_outside_the_build(&file.path.segments()[depth..]) {
                continue;
            }
            let index = *by_directory.entry(directory.clone()).or_insert_with(|| {
                packages.push(Package { directory, module });
                packages.len() - 1
            });
            by_file.insert(file.path.clone(), index);
        }
        Self {
            packages,
            by_directory,
            by_file,
        }
    }

    /// The directory of the package a file is built with, and None for every
    /// file the go tool leaves out of the build.
    pub fn package_of(&self, path: &SourcePath) -> Option<&DirectoryPath> {
        self.by_file
            .get(path)
            .map(|index| &self.packages[*index].directory)
    }

    /// Resolves one import path to the package directory of the repository
    /// it names.
    ///
    /// An import path names exactly one directory below its module's. Where
    /// the tree does not hold that directory as a package of the module -
    /// generated code that is not checked in, a directory without `.go`
    /// files - the import names nothing more specific than the module, so it
    /// ends at the directory holding go.mod.
    pub fn resolve<'a>(&self, import_path: &'a str, modules: &'a Modules) -> Resolution<'a> {
        let (module, remainder) = match modules.leading(import_path) {
            ModuleMatch::Unique { module, remainder } => (module, remainder),
            ModuleMatch::Shared(path) => return Resolution::Shared(path),
            ModuleMatch::Outside => return Resolution::Outside,
        };
        let module_directory = modules.get(module).directory();
        let named = if remainder.is_empty() {
            Some(module_directory.clone())
        } else {
            remainder
                .split('/')
                .try_fold(module_directory.clone(), |directory, segment| {
                    child(&directory, segment)
                })
        };
        match named {
            Some(directory)
                if self
                    .by_directory
                    .get(&directory)
                    .is_some_and(|index| self.packages[*index].module == module) =>
            {
                Resolution::Inside(directory)
            }
            _ => Resolution::Unheld(module_directory),
        }
    }
}

/// The entry named `segment` in `directory`, and None where the segment
/// cannot name a directory entry.
fn child(directory: &DirectoryPath, segment: &str) -> Option<DirectoryPath> {
    let segment = PathSegment::new(segment).ok()?;
    let path = if *directory == DirectoryPath::root() {
        segment.as_str().to_owned()
    } else {
        format!("{directory}/{segment}")
    };
    Some(
        DirectoryPath::new(path)
            .expect("a directory and the name of an entry in it form a directory path"),
    )
}

/// Whether the go tool leaves a file, given by its segments below its
/// module's directory, out of the build. Directories named `vendor` or
/// `testdata` and every path component starting with `.` or `_` are excluded
/// by the tool itself, so their contents never reach the parser.
fn is_outside_the_build(relative: &[PathSegment]) -> bool {
    let Some((_, directories)) = relative.split_last() else {
        return false;
    };
    relative
        .iter()
        .any(|segment| segment.as_str().starts_with(['.', '_']))
        || directories
            .iter()
            .any(|segment| matches!(segment.as_str(), "vendor" | "testdata"))
}
