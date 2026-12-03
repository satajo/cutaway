//! What a `MODULE.bazel` says: the module it makes its directory, and the
//! modules of the tree its workspace depends on and reaches by name.
//!
//! Three calls are read. `module()` names the module, and the repository
//! the workspace's own labels call it by: its `repo_name`, else its `name`.
//! A `bazel_dep()` names a module the workspace depends on, and the
//! repository its labels reach it under: its `repo_name`, else its `name`.
//! A `local_path_override()` points a module name at a directory, written
//! relative to the file's own directory; only it brings a `bazel_dep` into
//! the tree, and a path leaving the repository leads nowhere. An empty
//! string is read as an argument not written, as Bazel reads it. A
//! `bazel_dep` whose `repo_name` is `None` takes part only in choosing
//! versions: the workspace neither reaches it nor depends on it. Every other
//! call, and every call holding syntax the grammar cannot read, is not read.
//!
//! A name, repository name, module name or path given as anything but a
//! plain string literal is a part of the file that cannot be read, and what
//! needs it is absent; the rest of the file is still read.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{PackageName, PathSegment};
use cutaway_inspection::ports::source_analyzer::{AnalysisGap, GapReason};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};
use cutaway_syntax_treesitter::text_of;

use crate::label::RepositoryName;
use crate::starlark::{called, plain_literal};

/// What one `MODULE.bazel` says.
pub struct ModuleFile {
    pub path: SourcePath,
    /// The name `module()` gives the module; None where it gives none.
    pub name: Option<PackageName>,
    /// The root directory of every repository a label written in the
    /// file's workspace reaches by an `@name` lying in the tree: the
    /// workspace's own, and every module it depends on through a local
    /// override.
    pub repositories: BTreeMap<RepositoryName, DirectoryPath>,
    /// The directory of every module the file depends on through a local
    /// override, its own directory aside.
    pub dependencies: BTreeSet<DirectoryPath>,
}

/// Reads the file, declaring every place it cannot be read in `gaps`.
pub fn read(file: &SourceFile, gaps: &mut Vec<AnalysisGap>) -> ModuleFile {
    let mut module = ModuleFile {
        path: file.path.clone(),
        name: None,
        repositories: BTreeMap::new(),
        dependencies: BTreeSet::new(),
    };
    let Ok(text) = std::str::from_utf8(&file.contents) else {
        gaps.push(AnalysisGap {
            path: file.path.clone(),
            reason: GapReason::NonUtf8Text,
        });
        return module;
    };
    let (tree, gap) =
        cutaway_syntax_treesitter::parse(text, &file.path, &tree_sitter_starlark::LANGUAGE.into());
    gaps.extend(gap);

    let mut reading = Reading {
        path: &file.path,
        text,
        gaps,
    };
    let mut own = None;
    let mut bazel_deps = Vec::new();
    let mut overrides: BTreeMap<&str, Option<DirectoryPath>> = BTreeMap::new();
    let directory = file.path.directory();
    let root = tree.root_node();
    let mut cursor = root.walk();
    for call in root
        .named_children(&mut cursor)
        .filter(|statement| statement.kind() == "expression_statement")
        .filter_map(|statement| statement.named_child(0))
        .filter(|expression| expression.kind() == "call" && !expression.has_error())
    {
        match called(call, text) {
            // Bazel admits one `module()` call in a file.
            Some("module") if own.is_none() => own = Some(reading.module(call)),
            Some("bazel_dep") => bazel_deps.extend(reading.bazel_dep(call)),
            Some("local_path_override") => {
                if let Some((name, path)) = reading.local_path_override(call) {
                    overrides
                        .entry(name)
                        .or_insert_with(|| directory_at(&directory, path));
                }
            }
            _ => {}
        }
    }

    for dependency in bazel_deps {
        let Some(Some(target)) = overrides.get(dependency.module) else {
            continue;
        };
        match dependency.repository {
            // A name no label can write is one no label reaches.
            DepRepository::Named(name) => {
                if let Ok(name) = RepositoryName::parse(name) {
                    module.repositories.insert(name, target.clone());
                }
            }
            DepRepository::Unreadable => {}
            DepRepository::None => continue,
        }
        if *target != directory {
            module.dependencies.insert(target.clone());
        }
    }
    if let Some(own) = own {
        if let Some(Ok(name)) = own.repository.map(RepositoryName::parse) {
            module.repositories.insert(name, directory);
        }
        module.name = own
            .name
            .map(|name| PackageName::new(name).expect("a given name is not empty"));
    }
    module
}

/// What `module()` says.
struct Module<'t> {
    name: Option<&'t str>,
    /// The name the workspace's own labels call its repository by; None
    /// where it gives none or it cannot be read.
    repository: Option<&'t str>,
}

/// One `bazel_dep()` with a module name.
struct BazelDep<'t> {
    module: &'t str,
    repository: DepRepository<'t>,
}

/// The repository a `bazel_dep` makes its module reachable under.
enum DepRepository<'t> {
    Named(&'t str),
    /// A repository under a name that cannot be read.
    Unreadable,
    /// `repo_name = None`: no repository, and no dependency of the
    /// workspace.
    None,
}

/// What a call says for one of its string arguments.
enum Argument<'t> {
    /// Not written, or written as the empty string.
    NotGiven,
    Given(&'t str),
    /// The literal `None`.
    None,
    /// Anything else.
    Unreadable,
}

/// The reading of one file, with the place its gaps go.
struct Reading<'r, 't> {
    path: &'r SourcePath,
    text: &'t str,
    gaps: &'r mut Vec<AnalysisGap>,
}

impl<'t> Reading<'_, 't> {
    fn module(&mut self, call: tree_sitter::Node<'_>) -> Module<'t> {
        let name = self.string(call, "name", "module()");
        let repository = match self.argument(call, "repo_name") {
            Argument::Given(repository) => Some(repository),
            Argument::NotGiven => name,
            Argument::None | Argument::Unreadable => {
                self.unreadable("repo_name", "module()");
                None
            }
        };
        Module { name, repository }
    }

    fn bazel_dep(&mut self, call: tree_sitter::Node<'_>) -> Option<BazelDep<'t>> {
        let module = self.string(call, "name", "a bazel_dep()");
        let part = module.map_or_else(
            || "a bazel_dep()".to_owned(),
            |module| format!("bazel_dep(name = \"{module}\")"),
        );
        let repository = match self.argument(call, "repo_name") {
            Argument::Given(repository) => DepRepository::Named(repository),
            Argument::NotGiven => DepRepository::Named(module?),
            Argument::None => DepRepository::None,
            Argument::Unreadable => {
                self.unreadable("repo_name", &part);
                DepRepository::Unreadable
            }
        };
        Some(BazelDep {
            module: module?,
            repository,
        })
    }

    /// The module name the override names, and the path it points it at.
    fn local_path_override(&mut self, call: tree_sitter::Node<'_>) -> Option<(&'t str, &'t str)> {
        let module = self.string(call, "module_name", "a local_path_override()");
        let part = module.map_or_else(
            || "a local_path_override()".to_owned(),
            |module| format!("local_path_override(module_name = \"{module}\")"),
        );
        let path = self.string(call, "path", &part);
        Some((module?, path?))
    }

    /// The text a string argument gives; None where it is not given or
    /// cannot be read, which is then a gap of the part the call is.
    fn string(
        &mut self,
        call: tree_sitter::Node<'_>,
        keyword: &str,
        part: &str,
    ) -> Option<&'t str> {
        match self.argument(call, keyword) {
            Argument::Given(text) => Some(text),
            Argument::NotGiven => None,
            Argument::None | Argument::Unreadable => {
                self.unreadable(keyword, part);
                None
            }
        }
    }

    fn argument(&self, call: tree_sitter::Node<'_>, keyword: &str) -> Argument<'t> {
        let Some(value) = keyword_value(call, keyword, self.text) else {
            return Argument::NotGiven;
        };
        match value.kind() {
            "none" => Argument::None,
            "string" => match plain_literal(value, self.text) {
                Some("") => Argument::NotGiven,
                Some(text) => Argument::Given(text),
                None => Argument::Unreadable,
            },
            _ => Argument::Unreadable,
        }
    }

    fn unreadable(&mut self, keyword: &str, part: &str) {
        self.gaps.push(AnalysisGap {
            path: self.path.clone(),
            reason: GapReason::ManifestPartUnreadable {
                detail: format!("the {keyword} of {part} is not a plain string"),
            },
        });
    }
}

/// The value of the first keyword argument of the call under the keyword.
fn keyword_value<'n>(
    call: tree_sitter::Node<'n>,
    keyword: &str,
    text: &str,
) -> Option<tree_sitter::Node<'n>> {
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    arguments
        .named_children(&mut cursor)
        .filter(|argument| argument.kind() == "keyword_argument")
        .find(|argument| {
            argument
                .child_by_field_name("name")
                .is_some_and(|name| text_of(name, text) == keyword)
        })
        .and_then(|argument| argument.child_by_field_name("value"))
}

/// The directory a path written relative to `from` leads to; None where it
/// leaves the repository, as an absolute path does, or names a directory no
/// tree can hold, as one holding a backslash does.
fn directory_at(from: &DirectoryPath, path: &str) -> Option<DirectoryPath> {
    if path.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = from.segments().iter().map(PathSegment::as_str).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            name => segments.push(name),
        }
    }
    DirectoryPath::new(segments.join("/")).ok()
}
