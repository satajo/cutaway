//! `pyproject.toml` reading: which packages the manifests of a tree declare,
//! and which packages each of them requires.
//!
//! A manifest declares a package when its `[project]` table names one. Its
//! requirements are the entries of `[project].dependencies`, of every list of
//! `[project.optional-dependencies]` and of `[dependency-groups]`, and of
//! `[build-system].requires`, all alike. A manifest naming no package
//! declares nothing, whatever it lists: one that only configures tools is no
//! package. Tool tables such as `[tool.poetry]` are never read.

use cutaway_inspection::ports::source_analyzer::{AnalysisGap, GapReason};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};
use toml::{Table, Value};

use crate::packages::{DiscoveredPackage, Packages};
use crate::requirement::{DistributionName, NormalizedName};

/// The file name of a manifest.
const MANIFEST: &str = "pyproject.toml";

/// Whether the file at `path` is a manifest, whatever it declares and
/// whether or not it can be read.
pub fn is_manifest(path: &SourcePath) -> bool {
    path.file_name().as_str() == MANIFEST
}

/// Everything the manifests of a tree declare, and every place one of them
/// could not be read.
pub struct Manifests {
    pub packages: Packages,
    pub requirements: Vec<Requirement>,
    pub gaps: Vec<AnalysisGap>,
}

/// One package a manifest requires, by the name every spelling of it shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    pub manifest: SourcePath,
    pub name: NormalizedName,
}

/// What the entries of one requirement list may be.
#[derive(Debug, Clone, Copy)]
enum ListKind {
    /// Requirement strings alone.
    Requirements,
    /// Requirement strings, and `{ include-group = "<group>" }` tables that
    /// take in the requirements of another group of the same manifest.
    DependencyGroup,
}

/// Reads every `pyproject.toml` of the tree. A manifest that is no TOML
/// takes only itself out of the picture. Inside a readable manifest, a
/// `[project]` that is no table or a name that is no package name takes the
/// whole manifest out; a requirement list or entry of a shape no Python tool
/// accepts is a gap of its own, and the package and every other requirement
/// still stand.
pub fn read(files: &[SourceFile]) -> Manifests {
    let mut packages = Vec::new();
    let mut reader = Reader::default();
    for file in files.iter().filter(|file| is_manifest(&file.path)) {
        packages.extend(reader.read(file));
    }
    Manifests {
        packages: Packages::new(packages),
        requirements: reader.requirements,
        gaps: reader.gaps,
    }
}

#[derive(Default)]
struct Reader {
    requirements: Vec<Requirement>,
    gaps: Vec<AnalysisGap>,
}

impl Reader {
    /// Reads one manifest: the package it declares, if any, and its
    /// requirements.
    fn read(&mut self, file: &SourceFile) -> Option<DiscoveredPackage> {
        let path = &file.path;
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            self.gap(path, GapReason::NonUtf8Text);
            return None;
        };
        let manifest: Table = match toml::from_str(text) {
            Ok(manifest) => manifest,
            Err(error) => return self.unreadable(path, error.to_string()),
        };
        let project = match manifest.get("project") {
            None => return None,
            Some(Value::Table(project)) => project,
            Some(_) => return self.unreadable(path, "[project] is not a table".to_owned()),
        };
        let name = match project.get("name") {
            None => return None,
            Some(Value::String(name)) => name,
            Some(_) => {
                return self.unreadable(path, "the name in [project] is not a string".to_owned());
            }
        };
        let Some(name) = DistributionName::parse(name) else {
            return self.unreadable(
                path,
                format!("the name \"{name}\" in [project] is not a package name"),
            );
        };

        if let Some(list) = project.get("dependencies") {
            self.read_list(path, "project.dependencies", list, ListKind::Requirements);
        }
        self.read_lists(
            path,
            "project.optional-dependencies",
            project.get("optional-dependencies"),
            ListKind::Requirements,
        );
        self.read_lists(
            path,
            "dependency-groups",
            manifest.get("dependency-groups"),
            ListKind::DependencyGroup,
        );
        match manifest.get("build-system") {
            None => {}
            Some(Value::Table(build)) => {
                if let Some(list) = build.get("requires") {
                    self.read_list(path, "build-system.requires", list, ListKind::Requirements);
                }
            }
            Some(_) => self.part_unreadable(path, "[build-system] is not a table".to_owned()),
        }

        Some(DiscoveredPackage {
            name,
            manifest: path.clone(),
        })
    }

    /// Reads a table of requirement lists, each under its own name.
    fn read_lists(
        &mut self,
        path: &SourcePath,
        place: &str,
        lists: Option<&Value>,
        kind: ListKind,
    ) {
        match lists {
            None => {}
            Some(Value::Table(lists)) => {
                for (name, list) in lists {
                    self.read_list(path, &format!("{place}.{name}"), list, kind);
                }
            }
            Some(_) => self.part_unreadable(path, format!("[{place}] is not a table")),
        }
    }

    /// Reads one requirement list, declaring each entry that names no
    /// package as a gap and going on past it.
    fn read_list(&mut self, path: &SourcePath, place: &str, list: &Value, kind: ListKind) {
        let Value::Array(entries) = list else {
            return self.part_unreadable(path, format!("{place} is not an array"));
        };
        for entry in entries {
            match (entry, kind) {
                (Value::String(requirement), _) => {
                    match DistributionName::of_requirement(requirement) {
                        Some(name) => self.requirements.push(Requirement {
                            manifest: path.clone(),
                            name: name.normalized(),
                        }),
                        None => self.part_unreadable(
                            path,
                            format!(
                                "the requirement \"{requirement}\" in {place} names no package"
                            ),
                        ),
                    }
                }
                (Value::Table(entry), ListKind::DependencyGroup) if is_include_group(entry) => {}
                (_, ListKind::DependencyGroup) => self.part_unreadable(
                    path,
                    format!(
                        "an entry in {place} is neither a requirement string \
                         nor an include-group table"
                    ),
                ),
                (_, ListKind::Requirements) => {
                    self.part_unreadable(path, format!("an entry in {place} is not a string"));
                }
            }
        }
    }

    fn gap(&mut self, path: &SourcePath, reason: GapReason) {
        self.gaps.push(AnalysisGap {
            path: path.clone(),
            reason,
        });
    }

    /// The manifest yields nothing: no package and no requirement.
    fn unreadable(&mut self, path: &SourcePath, detail: String) -> Option<DiscoveredPackage> {
        self.gap(path, GapReason::ManifestUnreadable { detail });
        None
    }

    /// One part of the manifest yields nothing, and the rest of it is read.
    fn part_unreadable(&mut self, path: &SourcePath, detail: String) {
        self.gap(path, GapReason::ManifestPartUnreadable { detail });
    }
}

/// Whether a table in a dependency group is `{ include-group = "<group>" }`,
/// the one table form a group's entry takes.
fn is_include_group(entry: &Table) -> bool {
    entry.len() == 1 && entry.get("include-group").is_some_and(Value::is_str)
}
