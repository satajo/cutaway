//! Cargo manifest reading: which packages exist, where they live, and which
//! packages of the repository each of them declares it depends on.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{PackageName, PathSegment};
use cutaway_inspection::ports::source_analyzer::{AnalysisGap, DeclaredEnd, Dependency, GapReason};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

/// One package a Cargo.toml declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPackage {
    pub name: PackageName,
    pub manifest: SourcePath,
}

impl DiscoveredPackage {
    /// The directory the manifest sits in: the root for a manifest at the
    /// top of the tree.
    pub fn directory(&self) -> DirectoryPath {
        self.manifest.directory()
    }

    /// The name code writes to reach the package: Cargo spells a `-` of the
    /// package name as `_` in paths.
    pub fn import_name(&self) -> String {
        self.name.as_str().replace('-', "_")
    }
}

/// What the Cargo manifests of a tree declare, and where they could not be
/// read.
pub struct Manifests {
    /// Ordered by name, then by manifest.
    pub packages: Vec<DiscoveredPackage>,
    /// Declared dependencies, each once however many sections name it.
    pub dependencies: BTreeSet<Dependency>,
    pub gaps: Vec<AnalysisGap>,
}

/// The sections listing a package's dependencies, read alike at the top of
/// a manifest and under every `[target.<platform>]` table. Cargo reads the
/// underscored spellings as the hyphenated ones.
const DEPENDENCY_SECTIONS: [&str; 5] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "dev_dependencies",
    "build_dependencies",
];

/// Reads every `Cargo.toml` of the tree.
///
/// Each manifest declaring a `[package]` declares a package in its own
/// directory; a workspace-only root manifest declares none. A manifest no
/// TOML reader can make sense of takes only its own package and its own
/// dependencies out of the picture; every other manifest is read regardless.
///
/// A dependency entry of a package names a package of this repository
/// exactly when it points there by `path`: directly, relative to the
/// directory of the manifest writing it, or through `workspace = true` to the
/// entry of the same name in `[workspace.dependencies]` of the workspace
/// root, relative to the root's directory. The workspace root is the nearest
/// manifest at or above the package's that holds a `[workspace]` table. The
/// path must lead to the directory of another package of the tree. An entry
/// without a path comes from a registry or a git repository, whatever its
/// name. An entry of a shape Cargo refuses is a gap at the manifest writing
/// it, and the rest of that manifest is read.
pub fn read(files: &[SourceFile]) -> Manifests {
    let mut gaps = Vec::new();
    let mut readable = Vec::new();
    let mut unreadable = BTreeSet::new();
    for file in files
        .iter()
        .filter(|file| file.path.file_name().as_str() == "Cargo.toml")
    {
        match parse(file) {
            Ok(table) => readable.push(Manifest {
                path: &file.path,
                table,
            }),
            Err(gap) => {
                unreadable.insert(file.path.directory());
                gaps.push(gap);
            }
        }
    }

    let mut packages = Vec::new();
    for manifest in &readable {
        match manifest.package() {
            Ok(package) => packages.extend(package),
            Err(gap) => gaps.push(gap),
        }
    }
    packages.sort_by(|a, b| (&a.name, &a.manifest).cmp(&(&b.name, &b.manifest)));

    let workspaces = Workspaces::read(&readable, &unreadable, &mut gaps);
    let package_directories: BTreeSet<DirectoryPath> =
        packages.iter().map(DiscoveredPackage::directory).collect();
    let mut dependencies = BTreeSet::new();
    for manifest in &readable {
        manifest.read_dependencies(
            &package_directories,
            &workspaces,
            &mut dependencies,
            &mut gaps,
        );
    }

    Manifests {
        packages,
        dependencies,
        gaps,
    }
}

fn parse(file: &SourceFile) -> Result<toml::Table, AnalysisGap> {
    let Ok(text) = std::str::from_utf8(&file.contents) else {
        return Err(AnalysisGap {
            path: file.path.clone(),
            reason: GapReason::NonUtf8Text,
        });
    };
    toml::from_str(text).map_err(|error| unreadable(&file.path, error.to_string()))
}

fn unreadable(path: &SourcePath, detail: String) -> AnalysisGap {
    AnalysisGap {
        path: path.clone(),
        reason: GapReason::ManifestUnreadable { detail },
    }
}

/// One manifest the TOML reader understood.
struct Manifest<'f> {
    path: &'f SourcePath,
    table: toml::Table,
}

impl Manifest<'_> {
    /// The manifest yields nothing: no package and no dependency.
    fn unreadable(&self, detail: String) -> AnalysisGap {
        unreadable(self.path, detail)
    }

    /// One part of the manifest yields nothing, and the rest of it is read.
    fn part_unreadable(&self, detail: String) -> AnalysisGap {
        AnalysisGap {
            path: self.path.clone(),
            reason: GapReason::ManifestPartUnreadable { detail },
        }
    }

    /// The package the manifest declares, if it declares one. A `[package]`
    /// that names no package is broken rather than absent, and so is the
    /// manifest: it yields neither the package nor its dependencies.
    fn package(&self) -> Result<Option<DiscoveredPackage>, AnalysisGap> {
        let Some(package) = self.table.get("package") else {
            return Ok(None);
        };
        let package = package
            .as_table()
            .ok_or_else(|| self.unreadable("[package] is not a table".to_owned()))?;
        let name = package
            .get("name")
            .ok_or_else(|| self.unreadable("[package] declares no name".to_owned()))?
            .as_str()
            .ok_or_else(|| self.unreadable("the name in [package] is not a string".to_owned()))?;
        let name = PackageName::new(name)
            .map_err(|_| self.unreadable("it declares no package name".to_owned()))?;
        Ok(Some(DiscoveredPackage {
            name,
            manifest: self.path.clone(),
        }))
    }

    /// The dependencies of the manifest's package on other packages of the
    /// tree, and a gap for every entry of a shape Cargo refuses.
    fn read_dependencies(
        &self,
        packages: &BTreeSet<DirectoryPath>,
        workspaces: &Workspaces<'_>,
        dependencies: &mut BTreeSet<Dependency>,
        gaps: &mut Vec<AnalysisGap>,
    ) {
        let directory = self.path.directory();
        if !packages.contains(&directory) {
            // Without a package nothing depends on what the sections list.
            // A broken `[package]` is a gap of its own already; dependency
            // sections with no `[package]` at all are a manifest Cargo
            // refuses.
            if !self.table.contains_key("package") && lists_dependencies(&self.table) {
                gaps.push(
                    self.unreadable("it lists dependencies but declares no package".to_owned()),
                );
            }
            return;
        }
        let (sections, malformed) = sections(&self.table);
        gaps.extend(
            malformed
                .into_iter()
                .map(|detail| self.part_unreadable(detail)),
        );
        for section in sections {
            for (key, value) in section.entries {
                let destination = pointer(value)
                    .map_err(str::to_owned)
                    .and_then(|pointer| destination(&directory, key, pointer, workspaces));
                match destination {
                    Ok(Some(package)) if package != directory && packages.contains(&package) => {
                        dependencies.insert(Dependency::Declared {
                            manifest: self.path.clone(),
                            to: DeclaredEnd::Package(package),
                        });
                    }
                    Ok(_) => {}
                    Err(problem) => gaps.push(self.part_unreadable(format!(
                        "the dependency {key} in [{}] {problem}",
                        section.name
                    ))),
                }
            }
        }
    }
}

fn lists_dependencies(table: &toml::Table) -> bool {
    table.contains_key("target")
        || DEPENDENCY_SECTIONS
            .iter()
            .any(|section| table.contains_key(*section))
}

/// One dependency section of a manifest: its header as TOML writes it, and
/// its entries.
struct Section<'t> {
    name: String,
    entries: &'t toml::Table,
}

/// Every dependency section the manifest writes, together with the detail of
/// every section that is no table.
fn sections(table: &toml::Table) -> (Vec<Section<'_>>, Vec<String>) {
    let mut found = Vec::new();
    let mut malformed = Vec::new();
    sections_of(table, "", &mut found, &mut malformed);
    match table.get("target").map(toml::Value::as_table) {
        None => {}
        Some(None) => malformed.push("[target] is not a table".to_owned()),
        Some(Some(targets)) => {
            for (platform, target) in targets {
                match target.as_table() {
                    Some(target) => {
                        sections_of(
                            target,
                            &format!("target.{platform}."),
                            &mut found,
                            &mut malformed,
                        );
                    }
                    None => malformed.push(format!("[target.{platform}] is not a table")),
                }
            }
        }
    }
    (found, malformed)
}

fn sections_of<'t>(
    table: &'t toml::Table,
    prefix: &str,
    found: &mut Vec<Section<'t>>,
    malformed: &mut Vec<String>,
) {
    for section in DEPENDENCY_SECTIONS {
        let name = format!("{prefix}{section}");
        match table.get(section).map(toml::Value::as_table) {
            None => {}
            Some(None) => malformed.push(format!("[{name}] is not a table")),
            Some(Some(entries)) => found.push(Section { name, entries }),
        }
    }
}

/// Where a dependency entry leads, as the manifest writes it.
#[derive(Clone, Copy)]
enum Pointer<'t> {
    /// A `path`, relative to the directory of the manifest writing it.
    Path(&'t str),
    /// `workspace = true`: the entry of the same name in the workspace root.
    Workspace,
    /// No path: a registry or a git repository, nothing of this tree.
    Elsewhere,
}

/// How an entry points, or what makes it an entry Cargo refuses.
fn pointer(value: &toml::Value) -> Result<Pointer<'_>, &'static str> {
    let Some(entry) = value.as_table() else {
        return if value.is_str() {
            Ok(Pointer::Elsewhere)
        } else {
            Err("is neither a version string nor a table")
        };
    };
    if let Some(workspace) = entry.get("workspace") {
        return match workspace.as_bool() {
            Some(true) => Ok(Pointer::Workspace),
            _ => Err("sets workspace to something other than true"),
        };
    }
    match entry.get("path") {
        None => Ok(Pointer::Elsewhere),
        Some(path) => path
            .as_str()
            .map(Pointer::Path)
            .ok_or("has a path that is not a string"),
    }
}

/// The directory the entry `key` of a manifest in `directory` points at;
/// None when it points at nothing of this tree. An error is the problem of
/// an entry Cargo refuses.
fn destination(
    directory: &DirectoryPath,
    key: &str,
    pointer: Pointer<'_>,
    workspaces: &Workspaces<'_>,
) -> Result<Option<DirectoryPath>, String> {
    match pointer {
        Pointer::Elsewhere => Ok(None),
        Pointer::Path(path) => Ok(follow(directory, path)),
        Pointer::Workspace => match workspaces.root_of(directory) {
            None => Err(
                "inherits from a workspace, but no manifest at or above it declares one".to_owned(),
            ),
            // The root's own gap says why nothing it declares is known.
            Some(WorkspaceRoot::Unknown) => Ok(None),
            Some(WorkspaceRoot::Read(workspace)) => workspace.destination(key),
        },
    }
}

/// The directory `path` leads to from `base`, read the way Cargo reads a
/// dependency's path: segment by segment, without consulting the disk. None
/// when it leads out of the repository, or names something no directory of
/// the tree can be called.
fn follow(base: &DirectoryPath, path: &str) -> Option<DirectoryPath> {
    if path.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = base.segments().iter().map(PathSegment::as_str).collect();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            name => segments.push(name),
        }
    }
    DirectoryPath::new(segments.join("/")).ok()
}

/// The workspace roots of the tree by directory. A manifest holding no
/// `[workspace]` is none, and the search for a root goes on above it.
struct Workspaces<'t>(BTreeMap<DirectoryPath, WorkspaceRoot<'t>>);

/// What a manifest that may be a workspace root answers to a package at or
/// below it.
enum WorkspaceRoot<'t> {
    Read(Workspace<'t>),
    /// The manifest cannot be read, or its `workspace` is no table: it may be
    /// the root, and its own gap says why nothing it declares is known.
    Unknown,
}

struct Workspace<'t> {
    manifest: SourcePath,
    /// The entries of `[workspace.dependencies]` by name; None when that
    /// section is no table.
    entries: Option<BTreeMap<&'t str, SharedEntry<'t>>>,
}

/// One entry of `[workspace.dependencies]`.
enum SharedEntry<'t> {
    /// A `path`, relative to the directory of the workspace root.
    Path(&'t str),
    Elsewhere,
    /// An entry of a shape Cargo refuses, a gap at the root.
    Unreadable,
}

impl<'t> Workspaces<'t> {
    fn read(
        readable: &'t [Manifest<'_>],
        unreadable: &BTreeSet<DirectoryPath>,
        gaps: &mut Vec<AnalysisGap>,
    ) -> Self {
        let mut roots: BTreeMap<DirectoryPath, WorkspaceRoot<'t>> = unreadable
            .iter()
            .map(|directory| (directory.clone(), WorkspaceRoot::Unknown))
            .collect();
        for manifest in readable {
            let Some(workspace) = manifest.table.get("workspace") else {
                continue;
            };
            let root = if let Some(workspace) = workspace.as_table() {
                WorkspaceRoot::Read(Workspace::read(manifest, workspace, gaps))
            } else {
                gaps.push(manifest.part_unreadable("[workspace] is not a table".to_owned()));
                WorkspaceRoot::Unknown
            };
            roots.insert(manifest.path.directory(), root);
        }
        Self(roots)
    }

    /// The workspace root of a package in `directory`: the nearest manifest
    /// at or above it that may be one. None when no such manifest exists.
    fn root_of(&self, directory: &DirectoryPath) -> Option<&WorkspaceRoot<'t>> {
        std::iter::successors(Some(directory.clone()), DirectoryPath::parent)
            .find_map(|directory| self.0.get(&directory))
    }
}

impl<'t> Workspace<'t> {
    fn read(
        manifest: &Manifest<'_>,
        workspace: &'t toml::Table,
        gaps: &mut Vec<AnalysisGap>,
    ) -> Self {
        let entries = match workspace.get("dependencies").map(toml::Value::as_table) {
            None => Some(BTreeMap::new()),
            Some(None) => {
                gaps.push(
                    manifest.part_unreadable("[workspace.dependencies] is not a table".to_owned()),
                );
                None
            }
            Some(Some(table)) => Some(
                table
                    .iter()
                    .map(|(key, value)| {
                        let problem = match pointer(value) {
                            Ok(Pointer::Path(path)) => {
                                return (key.as_str(), SharedEntry::Path(path));
                            }
                            Ok(Pointer::Elsewhere) => {
                                return (key.as_str(), SharedEntry::Elsewhere);
                            }
                            Ok(Pointer::Workspace) => "inherits from the workspace declaring it",
                            Err(problem) => problem,
                        };
                        gaps.push(manifest.part_unreadable(format!(
                            "the dependency {key} in [workspace.dependencies] {problem}"
                        )));
                        (key.as_str(), SharedEntry::Unreadable)
                    })
                    .collect(),
            ),
        };
        Self {
            manifest: manifest.path.clone(),
            entries,
        }
    }

    /// Where a package's `workspace = true` entry `key` leads through this
    /// workspace.
    fn destination(&self, key: &str) -> Result<Option<DirectoryPath>, String> {
        // A section that is no table is a gap at the root already.
        let Some(entries) = &self.entries else {
            return Ok(None);
        };
        match entries.get(key) {
            None => Err(format!(
                "inherits from the workspace of {}, which declares no such dependency",
                self.manifest
            )),
            Some(SharedEntry::Path(path)) => Ok(follow(&self.manifest.directory(), path)),
            Some(SharedEntry::Elsewhere | SharedEntry::Unreadable) => Ok(None),
        }
    }
}
