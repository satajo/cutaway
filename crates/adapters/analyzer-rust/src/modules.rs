//! The module structure of the discovered packages, and import resolution
//! against it.
//!
//! Within a package the `src/` layout defines the module tree: `src/lib.rs`
//! (or `src/main.rs` without a lib) is the crate root, `src/foo.rs` and
//! `src/foo/mod.rs` are the module `foo`, and so on. The module tree only
//! tells resolution which file a module path leads to; every file stands in
//! the tree as itself, the crate root included, and a module's directory is
//! a directory like any other.
//!
//! The files outside `src/` (tests, benches, examples, `build.rs`,
//! `src/bin/`) are crate roots of their own: `crate::` in them starts at the
//! file itself, and they reach their package's library by its name.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_inspection::ports::source_analyzer::{AnalysisGap, DependencyEnd, GapReason};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};

use crate::declarations::DeclarationIndex;
use crate::manifest::DiscoveredPackage;
use crate::reexports::ReexportTable;

/// One `.rs` file, placed in the module structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    path: SourcePath,
    /// Index into the discovered packages; None for files outside every
    /// package.
    package: Option<usize>,
    /// The logical module path within the package's `src/` tree
    /// (`[]` = crate root); None for files that are crate roots of their own.
    segments: Option<Vec<String>>,
}

impl Module {
    /// What a path ending at this module names: the file that defines it.
    fn end(&self) -> DependencyEnd {
        DependencyEnd::File(self.path.clone())
    }

    /// Which of the packages answering to one crate name a path written in
    /// this module means: the only one, or the module's own package, whose
    /// library its tests, examples and binaries reach by its name. None
    /// where several other packages answer and nothing tells them apart.
    fn package_among(&self, answering: &[usize]) -> Option<usize> {
        match answering {
            [only] => Some(*only),
            _ => self.package.filter(|own| answering.contains(own)),
        }
    }
}

/// What an import path leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedTarget {
    /// The most specific thing in the tree the path names.
    End(DependencyEnd),
    /// The path goes through a crate name several packages of the project
    /// share, so which of them it means cannot be told. The name is the one
    /// code writes, `-` spelled `_`.
    SharedName(String),
}

/// What every module offers an import that names it: the items it declares
/// and the names it re-exports. Both are indexed across the whole project
/// before any import resolves.
#[derive(Clone, Copy)]
pub struct ModuleSurface<'a> {
    pub declarations: &'a DeclarationIndex,
    pub reexports: &'a ReexportTable,
}

/// Where a path led, and whether the answering module claims the name the
/// path ends with. The distinction decides between wildcard re-exports: a
/// `pub use m::*` is the right forward only when something behind it claims
/// the name, not when resolution merely stopped at `m`.
struct Resolution {
    target: ResolvedTarget,
    claims_name: bool,
}

impl Resolution {
    fn claimed(target: ResolvedTarget) -> Self {
        Self {
            target,
            claims_name: true,
        }
    }

    fn stopped_at(module: &Module) -> Self {
        Self {
            target: ResolvedTarget::End(module.end()),
            claims_name: false,
        }
    }
}

/// The re-export hops taken so far, as (module, name) pairs.
type FollowedHops = BTreeSet<(SourcePath, String)>;

pub struct ModuleCatalog {
    packages: Vec<DiscoveredPackage>,
    modules: Vec<Module>,
    by_path: BTreeMap<SourcePath, usize>,
    /// package index -> module path -> module index, for `src/` trees.
    by_segments: BTreeMap<usize, BTreeMap<Vec<String>, usize>>,
    /// The name code writes to reach a package -> every package of the
    /// project answering to it, in the order of the discovered packages.
    packages_by_import_name: BTreeMap<String, Vec<usize>>,
}

impl ModuleCatalog {
    /// Places every `.rs` file of the tree in the module structure, and
    /// declares the gap where two files define one module.
    pub fn build(
        packages: Vec<DiscoveredPackage>,
        files: &[SourceFile],
    ) -> (Self, Vec<AnalysisGap>) {
        let mut packages_by_import_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, package) in packages.iter().enumerate() {
            packages_by_import_name
                .entry(package.import_name())
                .or_default()
                .push(index);
        }
        let mut catalog = Self {
            packages,
            modules: Vec::new(),
            by_path: BTreeMap::new(),
            by_segments: BTreeMap::new(),
            packages_by_import_name,
        };

        let libraries: Vec<&str> = files
            .iter()
            .map(|f| f.path.as_str())
            .filter(|path| path.ends_with("src/lib.rs"))
            .collect();
        // Which files claim which module path. Who claims a path alone is
        // decided once every file has spoken, so the claims are gathered
        // before any of them is granted.
        let mut claims: BTreeMap<(usize, Vec<String>), Vec<usize>> = BTreeMap::new();

        for file in files {
            let path = file.path.as_str();
            if file.path.extension() != Some("rs") {
                continue;
            }
            let package = owning_package(&catalog.packages, path);

            let segments = package.and_then(|package| {
                let package_dir = catalog.packages[package].directory();
                let src_relative = strip_dir(path, package_dir.as_str())?.strip_prefix("src/")?;
                if src_relative.starts_with("bin/") {
                    return None;
                }
                if src_relative == "lib.rs" {
                    return Some(Vec::new());
                }
                if src_relative == "main.rs" {
                    let has_lib = libraries
                        .iter()
                        .any(|lib| strip_dir(lib, package_dir.as_str()) == Some("src/lib.rs"));
                    return if has_lib { None } else { Some(Vec::new()) };
                }
                let logical = src_relative
                    .strip_suffix("/mod.rs")
                    .or_else(|| src_relative.strip_suffix(".rs"))?;
                Some(logical.split('/').map(str::to_owned).collect())
            });

            let index = catalog.modules.len();
            if let (Some(package), Some(segments)) = (package, segments.as_ref()) {
                claims
                    .entry((package, segments.clone()))
                    .or_default()
                    .push(index);
            }
            catalog.by_path.insert(file.path.clone(), index);
            catalog.modules.push(Module {
                path: file.path.clone(),
                package,
                segments,
            });
        }

        let gaps = catalog.grant(claims);
        (catalog, gaps)
    }

    /// Gives each module path to the file that alone claims it.
    ///
    /// A path several files claim is nobody's: naming one of them would lie
    /// about where the language reads the module. So the path stays
    /// unclaimed and the gap tells each claimant what it is up against. The
    /// conflict costs the module path and nothing else - the claimants are
    /// read like any other file and keep witnessing what they write, from
    /// the file each of them is.
    fn grant(&mut self, claims: BTreeMap<(usize, Vec<String>), Vec<usize>>) -> Vec<AnalysisGap> {
        let mut gaps = Vec::new();
        for (module_path, claimants) in claims {
            let [only] = claimants[..] else {
                for (position, index) in claimants.iter().enumerate() {
                    // Each claimant names the next one, so a pair names each
                    // other and a longer ring still gives everyone a witness.
                    let other = claimants[(position + 1) % claimants.len()];
                    gaps.push(AnalysisGap {
                        path: self.modules[*index].path.clone(),
                        reason: GapReason::ConflictingDefinitions {
                            other: self.modules[other].path.clone(),
                        },
                    });
                }
                continue;
            };
            let (package, segments) = module_path;
            self.by_segments
                .entry(package)
                .or_default()
                .insert(segments, only);
        }
        gaps
    }

    /// Every package of the project, ordered by name, then by manifest.
    pub fn packages(&self) -> &[DiscoveredPackage] {
        &self.packages
    }

    pub fn module_of(&self, path: &SourcePath) -> Option<&Module> {
        self.by_path.get(path).map(|index| &self.modules[*index])
    }

    /// The module the `src/` tree of a package holds at a module path.
    fn module_at(&self, package: usize, segments: &[String]) -> Option<usize> {
        self.by_segments.get(&package)?.get(segments).copied()
    }

    /// Resolves one path from `module` to the most specific thing in the
    /// tree it leads to. Paths leaving the project (std, third-party crates)
    /// resolve to nothing.
    pub fn resolve(
        &self,
        module: &Module,
        segments: &[String],
        surface: ModuleSurface<'_>,
    ) -> Option<ResolvedTarget> {
        let mut followed = FollowedHops::new();
        Some(
            self.resolve_path(module, segments, surface, &mut followed)?
                .target,
        )
    }

    fn resolve_path(
        &self,
        module: &Module,
        segments: &[String],
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Option<Resolution> {
        let first = segments.first()?;
        match first.as_str() {
            "std" | "core" | "alloc" | "proc_macro" => None,
            "crate" => {
                let package = module.package?;
                let start = match &module.segments {
                    Some(_) => self.module_at(package, &[])?,
                    None => self.by_path[&module.path],
                };
                Some(self.descend(start, &segments[1..], surface, followed))
            }
            "self" => Some(self.descend(
                self.by_path[&module.path],
                &segments[1..],
                surface,
                followed,
            )),
            "super" => {
                let package = module.package?;
                let own = module.segments.as_ref()?;
                let supers = segments
                    .iter()
                    .take_while(|s| s.as_str() == "super")
                    .count();
                if supers > own.len() {
                    return None;
                }
                let mut prefix = own[..own.len() - supers].to_vec();
                let start = loop {
                    if let Some(index) = self.module_at(package, &prefix) {
                        break index;
                    }
                    if prefix.is_empty() {
                        return None;
                    }
                    prefix.pop();
                };
                Some(self.descend(start, &segments[supers..], surface, followed))
            }
            name => {
                if let Some(answering) = self.packages_by_import_name.get(name) {
                    return Some(match module.package_among(answering) {
                        Some(package) => {
                            self.enter_package(package, &segments[1..], surface, followed)
                        }
                        None => Resolution::claimed(ResolvedTarget::SharedName(name.to_owned())),
                    });
                }
                // A `use` path may also start at an item of the importing
                // module itself (`use element::Element;` beside `mod
                // element;`). Only a path that reaches what it names counts
                // as such, so imports of crates outside the project keep
                // resolving to nothing.
                let resolution =
                    self.descend(self.by_path[&module.path], segments, surface, followed);
                resolution.claims_name.then_some(resolution)
            }
        }
    }

    /// Enters another package of the project by its crate root, or stops at
    /// the package's directory when the sources hold no root for it.
    fn enter_package(
        &self,
        package: usize,
        rest: &[String],
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Resolution {
        if let Some(root) = self.module_at(package, &[]) {
            self.descend(root, rest, surface, followed)
        } else {
            Resolution {
                target: ResolvedTarget::End(DependencyEnd::Directory(
                    self.packages[package].directory(),
                )),
                claims_name: rest.is_empty(),
            }
        }
    }

    /// Follows `rest` down the module tree from `start` to the deepest file
    /// module that exists; when the path continues past it, the next segment
    /// may name a top-level declaration of that module or a name the module
    /// re-exports.
    fn descend(
        &self,
        start: usize,
        rest: &[String],
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Resolution {
        let mut current = start;
        let mut consumed = 0;
        if let (Some(package), Some(base)) = (
            self.modules[start].package,
            self.modules[start].segments.clone(),
        ) {
            let mut prefix = base;
            for segment in rest {
                if segment == "self" {
                    consumed += 1;
                    break;
                }
                prefix.push(segment.clone());
                match self.module_at(package, &prefix) {
                    Some(next) => {
                        current = next;
                        consumed += 1;
                    }
                    None => break,
                }
            }
        }
        let module = &self.modules[current];
        let Some(name) = rest.get(consumed) else {
            return Resolution::claimed(ResolvedTarget::End(module.end()));
        };
        if let Some(item) = surface.declarations.declaration(&module.path, name) {
            // A path may continue one segment past a type onto a method the
            // type declares (`Config::new`). A name the type holds no method
            // for - a private method, a trait-given one, an associated const
            // - lands on the type, the way a private item lands on its file.
            if item.public
                && let Some(method) = rest
                    .get(consumed + 1)
                    .and_then(|next| surface.declarations.method(&module.path, name, next))
            {
                return Resolution::claimed(ResolvedTarget::End(DependencyEnd::Declaration(
                    method.clone(),
                )));
            }
            // A private item is its file's internals: what names it depends
            // on the file.
            let target = if item.public {
                DependencyEnd::Declaration(item.reference.clone())
            } else {
                module.end()
            };
            return Resolution::claimed(ResolvedTarget::End(target));
        }
        // Re-exports may point at each other, directly or in a ring. Taking
        // each (module, name) hop at most once along a chain ends such a ring
        // at the module where it closes instead of recursing forever; the hop
        // leaves the set again so that a sibling branch may still take it.
        let hop = (module.path.clone(), name.clone());
        let forwarded = if followed.insert(hop.clone()) {
            let found =
                self.follow_reexport(module, name, &rest[consumed + 1..], surface, followed);
            followed.remove(&hop);
            found
        } else {
            None
        };
        forwarded.unwrap_or_else(|| Resolution::stopped_at(module))
    }

    /// Continues an import that named `name` at `module` without finding a
    /// declaration, through the `pub use` that makes `name` available there.
    /// A re-export target is written from `module`'s own perspective, so it
    /// resolves like any other import path, carrying the still unused `tail`
    /// of the original path.
    fn follow_reexport(
        &self,
        module: &Module,
        name: &str,
        tail: &[String],
        surface: ModuleSurface<'_>,
        followed: &mut FollowedHops,
    ) -> Option<Resolution> {
        if let Some(forwarded) = surface.reexports.forwarded(&module.path, name) {
            let mut path = forwarded.to_vec();
            path.extend_from_slice(tail);
            if let Some(resolution) = self.resolve_path(module, &path, surface, followed) {
                // The `pub use` names `name`, so this module claims it even
                // when the target itself resolves no further than a module.
                return Some(Resolution::claimed(resolution.target));
            }
        }
        // A `pub use m::*` re-exports whatever `m` holds, so `name` may hide
        // behind any of them. The first wildcard in source order that leads
        // to something claiming `name` answers; one through a shared crate
        // name answers too, because what it holds cannot be told.
        for wildcard in surface.reexports.wildcards(&module.path) {
            let mut path = wildcard.clone();
            path.push(name.to_owned());
            path.extend_from_slice(tail);
            if let Some(resolution) = self.resolve_path(module, &path, surface, followed)
                && resolution.claims_name
            {
                return Some(resolution);
            }
        }
        None
    }
}

/// The package whose directory contains `path`, preferring the most deeply
/// nested one.
fn owning_package(packages: &[DiscoveredPackage], path: &str) -> Option<usize> {
    packages
        .iter()
        .enumerate()
        .map(|(index, package)| (index, package.directory()))
        .filter(|(_, dir)| dir.as_str().is_empty() || path.starts_with(&format!("{dir}/")))
        .max_by_key(|(_, dir)| dir.segments().len())
        .map(|(index, _)| index)
}

/// `path` relative to the directory `dir`; None when it lies outside it.
fn strip_dir<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    if dir.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(dir)?.strip_prefix('/')
    }
}
