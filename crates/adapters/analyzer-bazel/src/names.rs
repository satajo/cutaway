//! What every `.bzl` file of the tree offers under a name to a file loading
//! it, what a bare name means inside a `.bzl` file, and where either ends.
//!
//! A file offers the names it binds at its top level. A public name ends at
//! the declaration it stands for: its own, or the one it passes on to. A
//! name that starts with an underscore, a name bound to any other value, and
//! a name the file does not bind end at the file. A name the file only
//! loaded is no name it offers: what a `load()` binds stays in the loading
//! file. A name passed on to a name the file only loaded goes on to whatever
//! the other file offers under it, through any number of files.
//!
//! Inside a file, a bare name means the file's own top-level binding of it
//! first, else what a `load()` of the file bound under it.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_inspection::ports::source_analyzer::DependencyEnd;
use cutaway_inspection::ports::source_tree::SourcePath;

use crate::declarations::{self, Standing, TopLevel};
use crate::loads::LoadedName;

/// What one `.bzl` file binds: at its top level, and through its `load()`
/// statements.
#[derive(Debug, Default, Clone)]
pub struct FileNames {
    pub top_level: TopLevel,
    /// What each local name a `load()` bound stands for: the first binding
    /// of the name in source order answers.
    pub loaded: BTreeMap<String, Loaded>,
}

impl FileNames {
    /// Records that a `load()` of the `.bzl` file `from` binds `names`.
    pub fn load(&mut self, from: &SourcePath, names: &[LoadedName]) {
        for name in names {
            self.loaded
                .entry(name.local.clone())
                .or_insert_with(|| Loaded {
                    file: from.clone(),
                    name: name.name.clone(),
                });
        }
    }

    fn binds(&self, name: &str) -> bool {
        self.top_level.standing(name).is_some() || self.loaded.contains_key(name)
    }
}

/// A name another `.bzl` file offers, as a `load()` bound it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub file: SourcePath,
    pub name: String,
}

/// What every `.bzl` file of the tree binds, by its path.
#[derive(Debug, Default)]
pub struct NameIndex(BTreeMap<SourcePath, FileNames>);

/// The names already followed along one chain of names passed on, each
/// under the file it is read in.
type Followed = BTreeSet<(SourcePath, String)>;

impl NameIndex {
    pub fn add(&mut self, file: SourcePath, names: FileNames) {
        self.0.insert(file, names);
    }

    /// Where a `load()` of `name` from the `.bzl` file `file` ends.
    pub fn offered(&self, file: &SourcePath, name: &str) -> DependencyEnd {
        self.offered_along(file, name, &mut Followed::new())
    }

    /// Where the bare name `name` written in the `.bzl` file `file` ends,
    /// where the file binds it at all: at its top level or through a
    /// `load()`.
    pub fn used(&self, file: &SourcePath, name: &str) -> Option<DependencyEnd> {
        self.0
            .get(file)
            .filter(|names| names.binds(name))
            .map(|_| self.meaning(file, name, &mut Followed::new()))
    }

    fn offered_along(
        &self,
        file: &SourcePath,
        name: &str,
        followed: &mut Followed,
    ) -> DependencyEnd {
        let binds = self
            .0
            .get(file)
            .is_some_and(|names| names.top_level.standing(name).is_some());
        if binds && declarations::is_public(name) {
            self.meaning(file, name, followed)
        } else {
            DependencyEnd::File(file.clone())
        }
    }

    /// What `name` stands for inside `file`: the file's own top-level
    /// binding first, else what a `load()` bound under it, else the file.
    fn meaning(&self, file: &SourcePath, name: &str, followed: &mut Followed) -> DependencyEnd {
        let the_file = || DependencyEnd::File(file.clone());
        // Names may pass each other on in a ring across files. Taking each
        // name of each file at most once along a chain ends such a ring at
        // the file where it closes.
        if !followed.insert((file.clone(), name.to_owned())) {
            return the_file();
        }
        let Some(names) = self.0.get(file) else {
            return the_file();
        };
        let unbound = match names.top_level.standing(name) {
            Some(Standing::Declaration(declaration)) => {
                return DependencyEnd::Declaration(declaration.reference(file));
            }
            Some(Standing::File) => return the_file(),
            Some(Standing::Loaded(passed_on)) => passed_on.as_str(),
            None => name,
        };
        names.loaded.get(unbound).map_or_else(the_file, |loaded| {
            self.offered_along(&loaded.file, &loaded.name, followed)
        })
    }
}
