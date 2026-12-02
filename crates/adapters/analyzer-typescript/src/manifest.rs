//! package.json reading: which packages exist, where their manifests stand,
//! which file each of them offers as its entry, and which packages each
//! manifest declares a dependency on.
//!
//! A package is a mark on the directory its manifest stands in, the root for
//! a manifest at the top of the tree. Every dependency section a manifest
//! writes counts alike: `dependencies`, `devDependencies`,
//! `peerDependencies` and `optionalDependencies`.

use cutaway_architecture::{Colour, MarkLabel, PackageName};
use cutaway_inspection::ports::source_analyzer::{AnalysisGap, DirectoryMark, GapReason};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};
use serde_json::{Map, Value};

use crate::modules::{is_vendored, normalize, normalize_directory};

/// The colour an npm package mark is painted in.
const MARK_COLOUR: Colour = Colour {
    red: 224,
    green: 108,
    blue: 117,
};

/// The sections of a manifest that declare what its package depends on.
const DEPENDENCY_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

/// Everything the manifests of a tree say, and every place one of them could
/// not be read.
#[derive(Debug, Default)]
pub struct Manifests {
    pub packages: Vec<DiscoveredPackage>,
    pub requirements: Vec<Requirement>,
    pub gaps: Vec<AnalysisGap>,
}

/// One package a package.json declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPackage {
    pub name: PackageName,
    pub manifest: SourcePath,
    /// Repository-relative paths the package may be entered through, most
    /// authoritative first. Only the source tree tells which of them exists,
    /// so the module catalog picks the winner.
    pub entry_candidates: Vec<String>,
}

impl DiscoveredPackage {
    /// The directory the manifest stands in: the package's own directory.
    pub fn directory(&self) -> DirectoryPath {
        self.manifest.directory()
    }

    /// The mark the package puts on its directory.
    pub fn mark(&self) -> DirectoryMark {
        DirectoryMark {
            directory: self.directory(),
            label: MarkLabel::new("npm package").expect("the label is not empty"),
            package: self.name.clone(),
            colour: MARK_COLOUR,
        }
    }
}

/// One dependency entry of a manifest that may name a package of the
/// repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    pub manifest: SourcePath,
    pub required: Required,
}

/// How a dependency entry names the package it depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Required {
    /// An entry whose value is a path: the directory the path leads to,
    /// whatever the entry's key.
    Directory(DirectoryPath),
    /// An entry whose value selects a version of a package - a version
    /// range, a `workspace:` range, a tag - or a `workspace:` alias: the
    /// package of the name the entry gives, as workspaces resolve it.
    Named(PackageName),
}

/// What the value of a dependency entry names.
///
/// - `file:<path>`, `link:<path>`, `portal:<path>`, and a bare path starting
///   with `.` or `/`: the directory the path leads to from the manifest's
///   directory, whatever the entry's key. A path starting with `~` leads to
///   a home directory, and a path ending in `.tgz`, `.tar.gz` or `.tar` names
///   a tarball; both lie outside the repository.
/// - A version range (`^1.2.0`, `*`), a dist-tag (`latest`), `catalog:`, and
///   `workspace:` followed by a range (`*`, `^`, `~`, `^1.2.0`): a version of
///   the package carrying the entry's key as its name.
/// - `workspace:<name>@<range>`: an alias, the package `<name>` of the
///   workspace under the entry's key. The name is everything before the
///   last `@` that is not its first character, so a scoped name
///   (`workspace:@acme/core@*`) stays whole.
/// - `workspace:<path>` with a path starting with `.`: the directory the
///   path leads to from the manifest's directory, whatever the entry's key.
/// - `npm:<name>@<range>`: an alias, the registry package `<name>` under
///   the entry's key, so outside the repository whatever the key.
/// - Every other protocol - `git+ssh://`, `git://`, `http://`, `https://`,
///   the hosted shorthands `github:`, `gitlab:`, `bitbucket:` and `gist:`,
///   an scp-like `git@host:path` - and the GitHub shorthand `user/repo`:
///   a package fetched from outside the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Specifier<'s> {
    /// A directory by its path, relative to the manifest's directory.
    Directory(&'s str),
    /// The package named by the entry's key.
    Package,
    /// The package of this name, whatever the entry's key.
    Named(PackageName),
    Outside,
}

impl<'s> Specifier<'s> {
    fn parse(value: &'s str) -> Self {
        if let Some((protocol, rest)) = value.split_once(':') {
            return match protocol {
                "file" | "link" | "portal" => Self::path(rest),
                "workspace" => Self::workspace(rest),
                "catalog" => Self::Package,
                _ => Self::Outside,
            };
        }
        if value.starts_with(['.', '/', '~']) {
            return Self::path(value);
        }
        // No version range or dist-tag holds a slash; a value with one is
        // the GitHub shorthand `user/repo`.
        if value.contains('/') {
            return Self::Outside;
        }
        Self::Package
    }

    /// What follows `workspace:`: a path, an aliased name with its range, or
    /// a range alone.
    fn workspace(rest: &'s str) -> Self {
        if rest.starts_with('.') {
            return Self::path(rest);
        }
        match rest.rfind('@') {
            Some(at) if at > 0 => Self::Named(
                PackageName::new(&rest[..at])
                    .expect("the text before an `@` past the first character is not empty"),
            ),
            _ => Self::Package,
        }
    }

    fn path(path: &'s str) -> Self {
        let tarball = [".tgz", ".tar.gz", ".tar"]
            .iter()
            .any(|extension| path.ends_with(extension));
        if tarball || path.starts_with('~') {
            Self::Outside
        } else {
            Self::Directory(path)
        }
    }
}

/// Reads every `package.json` of the tree. A manifest no JSON reader can
/// make sense of takes only itself out of the picture; every other manifest
/// of the tree is read regardless. Inside a readable manifest, a dependency
/// section or entry npm would refuse is a gap of its own, and the package
/// and every other entry still stand.
pub fn read_manifests(files: &[SourceFile]) -> Manifests {
    let mut manifests = Manifests::default();
    for file in files {
        if file.path.file_name().as_str() != "package.json" || is_vendored(&file.path) {
            continue;
        }
        manifests.read(file);
    }
    manifests
        .packages
        .sort_by(|a, b| (&a.name, &a.manifest).cmp(&(&b.name, &b.manifest)));
    manifests
}

impl Manifests {
    fn read(&mut self, file: &SourceFile) {
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            self.gaps.push(AnalysisGap {
                path: file.path.clone(),
                reason: GapReason::NonUtf8Text,
            });
            return;
        };
        let manifest = match serde_json::from_str(text) {
            Ok(Value::Object(manifest)) => manifest,
            Ok(_) => return self.unreadable(&file.path, "it holds no JSON object".to_owned()),
            Err(error) => return self.unreadable(&file.path, error.to_string()),
        };
        match manifest.get("name") {
            // A manifest without a `name` declares no package: npm's own
            // private workspace roots are written that way, so the file was
            // read whole and its dependency sections still stand.
            None => {}
            // An empty `name` declares a package no specifier can address,
            // so the field is broken rather than absent.
            Some(Value::String(name)) => match PackageName::new(name.as_str()) {
                Ok(name) => self.packages.push(DiscoveredPackage {
                    name,
                    entry_candidates: entry_candidates(&manifest, &file.path.directory()),
                    manifest: file.path.clone(),
                }),
                Err(_) => {
                    return self.unreadable(&file.path, "it declares no package name".to_owned());
                }
            },
            Some(_) => {
                return self.unreadable(&file.path, "its name is not a string".to_owned());
            }
        }
        self.read_requirements(&file.path, &manifest);
    }

    /// Reads every entry of every dependency section, declaring each section
    /// and entry of a shape npm refuses as a gap and going on past it.
    fn read_requirements(&mut self, path: &SourcePath, manifest: &Map<String, Value>) {
        let directory = path.directory();
        for section in DEPENDENCY_SECTIONS {
            let Some(entries) = manifest.get(section) else {
                continue;
            };
            let Value::Object(entries) = entries else {
                self.part_unreadable(path, format!("its {section} section is not an object"));
                continue;
            };
            for (key, value) in entries {
                let Value::String(specifier) = value else {
                    self.part_unreadable(
                        path,
                        format!("the entry \"{key}\" in its {section} section is not a string"),
                    );
                    continue;
                };
                let Ok(name) = PackageName::new(key.as_str()) else {
                    self.part_unreadable(
                        path,
                        format!("an entry in its {section} section names no package"),
                    );
                    continue;
                };
                // A path leading out of the repository, or to no directory a
                // tree can hold, names nothing the repository holds.
                let required = match Specifier::parse(specifier) {
                    Specifier::Directory(relative) => {
                        normalize_directory(&directory, relative).map(Required::Directory)
                    }
                    Specifier::Package => Some(Required::Named(name)),
                    Specifier::Named(aliased) => Some(Required::Named(aliased)),
                    Specifier::Outside => None,
                };
                self.requirements
                    .extend(required.map(|required| Requirement {
                        manifest: path.clone(),
                        required,
                    }));
            }
        }
    }

    /// The manifest yields nothing: no package and no dependency.
    fn unreadable(&mut self, path: &SourcePath, detail: String) {
        self.gaps.push(AnalysisGap {
            path: path.clone(),
            reason: GapReason::ManifestUnreadable { detail },
        });
    }

    /// One part of the manifest yields nothing, and the rest of it is read.
    fn part_unreadable(&mut self, path: &SourcePath, detail: String) {
        self.gaps.push(AnalysisGap {
            path: path.clone(),
            reason: GapReason::ManifestPartUnreadable { detail },
        });
    }
}

/// Everything the package may be entered through, in decreasing authority:
/// what the manifest declares, then the conventional index file every
/// resolver falls back to. A declared entry leading out of the repository
/// names nothing it holds.
fn entry_candidates(manifest: &Map<String, Value>, directory: &DirectoryPath) -> Vec<String> {
    declared_entries(manifest)
        .iter()
        .map(String::as_str)
        .chain(["index", "src/index"])
        .filter_map(|entry| normalize(directory, entry))
        .collect()
}

/// The entries the manifest declares. `exports` is the modern declaration of
/// what a package offers; `module`, `main`, and `types` are the older fields,
/// each naming the same entry for a different consumer.
fn declared_entries(manifest: &Map<String, Value>) -> Vec<String> {
    let mut entries = Vec::new();
    if let Some(exported) = manifest.get("exports").and_then(exported_entry) {
        entries.push(exported);
    }
    entries.extend(
        ["module", "main", "types"]
            .into_iter()
            .filter_map(|field| manifest.get(field).and_then(Value::as_str))
            .map(str::to_owned),
    );
    entries
}

/// The file the `exports` field offers for the package itself. The field is
/// either one path or a map of subpaths, of which only `"."` is the package;
/// a conditional entry names one file per consumer, and every condition
/// names the same entry of the package.
fn exported_entry(exports: &Value) -> Option<String> {
    if let Some(path) = exports.as_str() {
        return Some(path.to_owned());
    }
    let root = exports.get(".")?;
    if let Some(path) = root.as_str() {
        return Some(path.to_owned());
    }
    ["import", "require", "default", "node"]
        .into_iter()
        .find_map(|condition| root.get(condition).and_then(Value::as_str))
        .map(str::to_owned)
}
