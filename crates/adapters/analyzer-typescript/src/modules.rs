//! The module catalog: which files are modules, which file enters each
//! package, and where a specifier written in a file leads.
//!
//! A file is a module, and it is the unit of dependency: a specifier names a
//! file, so an import ends at one - or at a declaration in it, when the
//! import takes a name the file exports. Nothing about where a file sits
//! restricts what may reach it - any file may import any other.
//!
//! A specifier naming a package enters it through its entry file: the file
//! the manifest declares, else the conventional index file, as long as the
//! package's own directory holds it. A package whose entry the repository
//! does not hold (a built artifact, say), and a subpath naming no file of
//! the package, lead to the package's directory instead.
//!
//! Nothing under a `node_modules` directory belongs to the architecture. The
//! module system itself puts installed third-party code there, so it is
//! foreign material by the language's own rule, and its files are never even
//! read.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{PackageName, PathSegment};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DependencyEnd, GapReason, OtherManifests,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::declarations::DeclarationIndex;
use crate::manifest::{DiscoveredPackage, Required};
use crate::reexports::ReexportTable;

/// The extensions the ecosystem compiles as source, in the order a resolver
/// tries them: TypeScript before JavaScript, because a repository that holds
/// both holds the JavaScript as build output.
pub const SOURCE_EXTENSIONS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// What a specifier names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Specified {
    /// Something the repository holds.
    Within(ResolvedSpecifier),
    /// A package name two or more packages of the repository share, so
    /// nothing tells which of them the specifier means.
    Shared(PackageName),
    /// Nothing the repository holds: an npm dependency, a runtime builtin,
    /// a relative path naming no file.
    Outside,
}

impl Specified {
    fn within(self) -> Option<ResolvedSpecifier> {
        match self {
            Self::Within(target) => Some(target),
            Self::Shared(_) | Self::Outside => None,
        }
    }
}

/// What a manifest's dependency entry names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequiredPackage {
    /// The directory of the package the entry names.
    Within(DirectoryPath),
    /// A package name two or more packages of the repository share, so
    /// nothing tells which of them the entry means.
    Shared(PackageName),
    /// No package of the repository: a registry package, or a path to a
    /// directory no manifest marks.
    Outside,
}

/// Where a specifier leads inside the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedSpecifier {
    /// A module the repository holds.
    File(SourcePath),
    /// The directory of a package no file of which answers the specifier.
    Package(DirectoryPath),
}

impl ResolvedSpecifier {
    /// The specifier itself as the end of a dependency.
    pub fn end(&self) -> DependencyEnd {
        match self {
            Self::File(path) => DependencyEnd::File(path.clone()),
            Self::Package(directory) => DependencyEnd::Directory(directory.clone()),
        }
    }
}

/// What every module offers a specifier that names it: the declarations it
/// exports and the names it re-exports. Both are indexed across the whole
/// project before any specifier resolves.
#[derive(Clone, Copy)]
pub struct ModuleSurface<'a> {
    pub declarations: &'a DeclarationIndex,
    pub reexports: &'a ReexportTable,
}

/// Where a name led, and whether the answering module claims it. The
/// distinction decides between wildcard re-exports: an `export * from "./m"`
/// is the right forward only when something behind it claims the name, not
/// when resolution merely stopped at `./m`.
struct Resolution {
    end: DependencyEnd,
    claims_name: bool,
}

impl Resolution {
    fn claimed(end: DependencyEnd) -> Self {
        Self {
            end,
            claims_name: true,
        }
    }

    fn stopped_at(module: &SourcePath) -> Self {
        Self {
            end: DependencyEnd::File(module.clone()),
            claims_name: false,
        }
    }
}

/// The re-export hops taken so far, as (module, name) pairs.
type FollowedHops = BTreeSet<(SourcePath, String)>;

pub struct ModuleCatalog {
    packages: Vec<DiscoveredPackage>,
    /// Package name -> every package carrying it, in package order.
    by_name: BTreeMap<String, Vec<usize>>,
    /// The segments of a package's directory -> every package standing
    /// there, in package order.
    by_directory: BTreeMap<Vec<PathSegment>, Vec<usize>>,
    /// Every module, with the index of the package whose directory holds it
    /// most closely; None for a file outside every package.
    modules: BTreeMap<SourcePath, Option<usize>>,
    /// Package index -> the file that enters it.
    entries: BTreeMap<usize, SourcePath>,
}

impl ModuleCatalog {
    pub fn build(packages: Vec<DiscoveredPackage>, files: &[SourceFile]) -> Self {
        let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_directory: BTreeMap<Vec<PathSegment>, Vec<usize>> = BTreeMap::new();
        for (index, package) in packages.iter().enumerate() {
            by_name
                .entry(package.name.as_str().to_owned())
                .or_default()
                .push(index);
            by_directory
                .entry(package.directory().segments().to_vec())
                .or_default()
                .push(index);
        }
        let modules = files
            .iter()
            .filter(|file| {
                file.path
                    .extension()
                    .is_some_and(|extension| SOURCE_EXTENSIONS.contains(&extension))
                    && !is_vendored(&file.path)
            })
            .map(|file| (file.path.clone(), owning_package(&by_directory, &file.path)))
            .collect();
        let mut catalog = Self {
            packages,
            by_name,
            by_directory,
            modules,
            entries: BTreeMap::new(),
        };

        // The entry resolves only once every file is cataloged: a manifest
        // field names a file, and only the tree tells whether it exists. A
        // candidate owned by another package is that package's file, not this
        // one's entry.
        for (index, package) in catalog.packages.iter().enumerate() {
            if let Some(entry) = package.entry_candidates.iter().find_map(|candidate| {
                catalog
                    .file_named(candidate)
                    .filter(|found| catalog.modules[found] == Some(index))
            }) {
                catalog.entries.insert(index, entry);
            }
        }
        catalog
    }

    pub fn holds(&self, path: &SourcePath) -> bool {
        self.modules.contains_key(path)
    }

    /// Resolves one specifier written in the file at `from`. A relative
    /// specifier names a file; a bare one names a package by the longest
    /// package name it starts with, and a subpath of it.
    pub fn resolve_specifier(&self, from: &SourcePath, specifier: &str) -> Specified {
        if specifier.starts_with('.') {
            return normalize(&from.directory(), specifier)
                .and_then(|path| self.file_named(&path))
                .map_or(Specified::Outside, |path| {
                    Specified::Within(ResolvedSpecifier::File(path))
                });
        }
        // The longest package name the specifier starts with: the whole
        // specifier, else the part before one of its slashes.
        let boundaries = specifier.match_indices('/').map(|(slash, _)| slash).rev();
        let Some((length, carrying)) = std::iter::once(specifier.len())
            .chain(boundaries)
            .find_map(|length| Some((length, self.by_name.get(&specifier[..length])?)))
        else {
            return Specified::Outside;
        };
        let subpath = specifier.get(length + 1..).unwrap_or("");
        let [index] = carrying[..] else {
            return Specified::Shared(self.packages[carrying[0]].name.clone());
        };
        let package = &self.packages[index];
        if subpath.is_empty() {
            return Specified::Within(self.entry_of(index));
        }
        // A subpath naming no file this version holds still witnesses the
        // coupling to the package itself.
        let directory = package.directory();
        Specified::Within(
            normalize(&directory, subpath)
                .and_then(|path| self.file_named(&path))
                .map_or(
                    ResolvedSpecifier::Package(directory),
                    ResolvedSpecifier::File,
                ),
        )
    }

    /// Resolves one dependency entry of a manifest onto the package it
    /// names: by the directory a path leads to, which must carry a package,
    /// or by the name of the one package carrying it.
    pub fn resolve_required(&self, required: &Required) -> RequiredPackage {
        let carrying = match required {
            Required::Directory(directory) => self.by_directory.get(directory.segments()),
            Required::Named(name) => {
                let carrying = self.by_name.get(name.as_str());
                if carrying.is_some_and(|carrying| carrying.len() > 1) {
                    return RequiredPackage::Shared(name.clone());
                }
                carrying
            }
        };
        carrying.map_or(RequiredPackage::Outside, |carrying| {
            RequiredPackage::Within(self.packages[carrying[0]].directory())
        })
    }

    /// Resolves one name taken from a resolved specifier onto the most
    /// specific thing that answers for it: the declaration when the target's
    /// surface exports it, the target itself when the name is internal or
    /// unknown.
    pub fn resolve_name(
        &self,
        target: &ResolvedSpecifier,
        name: &str,
        surface: ModuleSurface<'_>,
    ) -> DependencyEnd {
        self.name_behind(target, name, surface, &mut FollowedHops::new())
    }

    fn name_behind(
        &self,
        target: &ResolvedSpecifier,
        name: &str,
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> DependencyEnd {
        match target {
            ResolvedSpecifier::File(module) => {
                self.name_in_module(module, name, surface, followed).end
            }
            ResolvedSpecifier::Package(_) => target.end(),
        }
    }

    fn name_in_module(
        &self,
        path: &SourcePath,
        name: &str,
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Resolution {
        // A default import binds whatever the target exports as its default,
        // which is a local declaration only when the export names one.
        let local = if name == "default" {
            surface.declarations.default_export(path)
        } else {
            Some(name)
        };
        if let Some(local) = local
            && let Some(item) = surface.declarations.declaration(path, local)
        {
            // An unexported declaration is the module's internals: what names
            // it depends on the module's file.
            return Resolution::claimed(if item.exported {
                DependencyEnd::Declaration(item.reference.clone())
            } else {
                DependencyEnd::File(path.clone())
            });
        }
        // Re-exports may point at each other, directly or in a ring. Taking
        // each (module, name) hop at most once along a chain ends such a ring
        // at the module where it closes instead of recursing forever; the hop
        // leaves the set again so that a sibling branch may still take it.
        let hop = (path.clone(), name.to_owned());
        let forwarded = if followed.insert(hop.clone()) {
            let found = self.follow_reexport(path, name, surface, followed);
            followed.remove(&hop);
            found
        } else {
            None
        };
        forwarded.unwrap_or_else(|| Resolution::stopped_at(path))
    }

    /// Continues a name that the module at `path` offers without declaring
    /// it, through the `export ... from` that puts it there. Barrel files are
    /// built this way: an `index.ts` re-exports a directory, and consumers
    /// import the names from the barrel while the declarations live behind
    /// it.
    fn follow_reexport(
        &self,
        path: &SourcePath,
        name: &str,
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Option<Resolution> {
        if let Some(forwarded) = surface.reexports.forwarded(path, name)
            && let Some(target) = self.resolve_specifier(path, &forwarded.specifier).within()
        {
            // The re-export names `name`, so this module claims it even when
            // the target resolves no further than a module of its own.
            return Some(Resolution::claimed(self.name_behind(
                &target,
                &forwarded.name,
                surface,
                followed,
            )));
        }
        // An `export * from "./m"` re-exports whatever `./m` holds, so `name`
        // may hide behind any of them. The first wildcard in source order
        // that leads to something claiming `name` answers.
        for specifier in surface.reexports.wildcards(path) {
            let Some(ResolvedSpecifier::File(module)) =
                self.resolve_specifier(path, specifier).within()
            else {
                continue;
            };
            let resolution = self.name_in_module(&module, name, surface, followed);
            if resolution.claims_name {
                return Some(resolution);
            }
        }
        None
    }

    /// Enters a package through its entry file, or leads to its directory
    /// when the repository holds no entry of it.
    fn entry_of(&self, package: usize) -> ResolvedSpecifier {
        self.entries.get(&package).map_or_else(
            || ResolvedSpecifier::Package(self.packages[package].directory()),
            |entry| ResolvedSpecifier::File(entry.clone()),
        )
    }

    /// The module a repository-relative path names, trying the forms a
    /// resolver accepts for it.
    fn file_named(&self, path: &str) -> Option<SourcePath> {
        candidate_paths(path).into_iter().find_map(|candidate| {
            // A candidate that is no valid source path names no file the
            // tree holds.
            SourcePath::new(candidate)
                .ok()
                .filter(|path| self.holds(path))
        })
    }

    /// One gap at every manifest declaring a name in `used`, naming the other
    /// manifests that declare it too.
    pub fn shared_name_gaps(&self, used: &BTreeSet<PackageName>) -> Vec<AnalysisGap> {
        used.iter()
            .flat_map(|name| {
                let manifests: Vec<&SourcePath> = self
                    .packages
                    .iter()
                    .filter(|package| package.name == *name)
                    .map(|package| &package.manifest)
                    .collect();
                manifests
                    .iter()
                    .map(|manifest| AnalysisGap {
                        path: (*manifest).clone(),
                        reason: GapReason::SharedPackageName {
                            name: name.clone(),
                            others: OtherManifests::new(
                                manifests
                                    .iter()
                                    .filter(|other| *other != manifest)
                                    .map(|other| (*other).clone()),
                            )
                            .expect("a shared name is declared by two manifests or more"),
                        },
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

/// The files a path may name, in the order a resolver tries them.
///
/// The path as written comes first. A `.js`, `.mjs`, or `.cjs` suffix is then
/// tried against the TypeScript sources: `NodeNext` TypeScript writes the name
/// of the compiled file (`./x.js`) while the repository holds the source
/// (`./x.ts`), and a `main` field names the built artifact for the same
/// reason. Then the extension-less forms, and finally the directory's index
/// file.
fn candidate_paths(path: &str) -> Vec<String> {
    let mut candidates = vec![path.to_owned()];
    for (compiled, sources) in [
        (".js", ["ts", "tsx"].as_slice()),
        (".mjs", ["mts"].as_slice()),
        (".cjs", ["cts"].as_slice()),
    ] {
        if let Some(stem) = path.strip_suffix(compiled) {
            candidates.extend(sources.iter().map(|source| format!("{stem}.{source}")));
        }
    }
    candidates.extend(
        SOURCE_EXTENSIONS
            .iter()
            .map(|extension| format!("{path}.{extension}")),
    );
    candidates.extend(
        SOURCE_EXTENSIONS
            .iter()
            .map(|extension| format!("{path}/index.{extension}")),
    );
    candidates
}

/// Applies a path written relative to `base` - a relative specifier, a
/// package subpath, a manifest's entry - and spells the file it leads to as
/// a repository-relative path. A path leading to the root itself names no
/// file, so it leads nowhere.
pub fn normalize(base: &DirectoryPath, relative: &str) -> Option<String> {
    Some(components(base, relative)?.join("/")).filter(|path| !path.is_empty())
}

/// Applies a path written relative to `base` - a manifest's dependency on a
/// directory - and names the directory it leads to, the root
/// included. A path no directory of a tree can carry leads nowhere.
pub fn normalize_directory(base: &DirectoryPath, relative: &str) -> Option<DirectoryPath> {
    DirectoryPath::new(components(base, relative)?.join("/")).ok()
}

/// The segments of the place a relative path leads to from `base`. A path
/// climbing past the repository root and an absolute path name nothing this
/// project holds, so they lead nowhere.
fn components<'a>(base: &'a DirectoryPath, relative: &'a str) -> Option<Vec<&'a str>> {
    if relative.starts_with('/') {
        return None;
    }
    let mut components: Vec<&str> = base.segments().iter().map(PathSegment::as_str).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                components.pop()?;
            }
            named => components.push(named),
        }
    }
    Some(components)
}

/// Whether the path lies in installed third-party material.
pub fn is_vendored(path: &SourcePath) -> bool {
    path.segments()
        .iter()
        .any(|segment| segment.as_str() == "node_modules")
}

/// The package whose directory holds `path`, preferring the most deeply
/// nested one, and of several standing in one directory the last.
fn owning_package(
    by_directory: &BTreeMap<Vec<PathSegment>, Vec<usize>>,
    path: &SourcePath,
) -> Option<usize> {
    let segments = path.segments();
    (0..=segments.len())
        .rev()
        .find_map(|depth| by_directory.get(&segments[..depth])?.last().copied())
}
