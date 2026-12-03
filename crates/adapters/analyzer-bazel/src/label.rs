//! Labels: how Bazel names a target, read into their parts.
//!
//! A label is `@repository//package:target`. Every part but the target may
//! be left out: without a repository the label means the repository it is
//! written in, `//package` alone names the target after the package's last
//! segment, `@repository` alone the target after the repository, and
//! `:target` or a bare `target` lies in the package of the file writing it.
//! A wildcard (`//foo/...`) names a set of packages rather than a target, and
//! text holding a space or a format placeholder is something code builds a
//! label from; neither is a label.

use std::str::FromStr;

use cutaway_architecture::PathSegment;
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourcePath};

/// One label, read into its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub package: PackagePart,
    pub target: TargetName,
}

/// Where a label finds its package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackagePart {
    /// `:target` or `target`: the package of the file writing the label.
    Relative,
    /// `//package` behind an optional repository: that package of that
    /// repository.
    Explicit {
        repository: Repository,
        path: PackagePath,
    },
}

/// The repository a label names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repository {
    /// No repository written: the one the label is written in.
    Current,
    /// `@//` or `@@//`: the main repository, whichever one writes the label.
    Main,
    /// `@name`: a repository under the name the writing one gives it.
    Apparent(RepositoryName),
    /// `@@name`: a repository under the name Bazel itself gives it.
    Canonical(RepositoryName),
}

/// The name of a repository as a label writes it, without its `@`s: never
/// empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RepositoryName(String);

impl RepositoryName {
    pub fn parse(text: &str) -> Result<Self, NotALabel> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || "._-+~".contains(c);
        if text.is_empty() || !text.chars().all(allowed) {
            return Err(NotALabel);
        }
        Ok(Self(text.to_owned()))
    }
}

/// The path of a package inside its repository; empty for the package at
/// the repository's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagePath(Vec<PathSegment>);

impl PackagePath {
    fn parse(text: &str) -> Result<Self, NotALabel> {
        if text.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let segments = segments(text)?;
        // A segment of three dots is the wildcard over every package below.
        if segments.iter().any(|segment| segment.as_str() == "...") {
            return Err(NotALabel);
        }
        Ok(Self(segments))
    }

    /// The directory the package stands in, for a repository rooted at
    /// `root`.
    pub fn within(&self, root: &DirectoryPath) -> DirectoryPath {
        DirectoryPath::new(joined(root.segments().iter().chain(&self.0)))
            .expect("segments of a directory path and of a package path join into one")
    }
}

/// The name of a target inside its package: one or more path segments,
/// because a file target names its file by its path below the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetName(Vec<PathSegment>);

impl TargetName {
    fn parse(text: &str) -> Result<Self, NotALabel> {
        Ok(Self(segments(text)?))
    }

    /// The file the target would be in the package standing in `package`.
    pub fn within(&self, package: &DirectoryPath) -> SourcePath {
        SourcePath::new(joined(package.segments().iter().chain(&self.0)))
            .expect("a directory path and a target name of one segment or more join into a file")
    }
}

/// Text that is no label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotALabel;

impl FromStr for Label {
    type Err = NotALabel;

    fn from_str(text: &str) -> Result<Self, NotALabel> {
        let (repository, rest) = if let Some(after) = text.strip_prefix('@') {
            let (named, after): (fn(RepositoryName) -> Repository, &str) =
                match after.strip_prefix('@') {
                    Some(after) => (Repository::Canonical, after),
                    None => (Repository::Apparent, after),
                };
            let Some(at) = after.find("//") else {
                // A repository written alone names the target of its own
                // name in its root package.
                return Ok(Self {
                    package: PackagePart::Explicit {
                        repository: named(RepositoryName::parse(after)?),
                        path: PackagePath(Vec::new()),
                    },
                    target: TargetName::parse(after)?,
                });
            };
            let repository = match &after[..at] {
                "" => Repository::Main,
                name => named(RepositoryName::parse(name)?),
            };
            (repository, &after[at + 2..])
        } else if let Some(rest) = text.strip_prefix("//") {
            (Repository::Current, rest)
        } else {
            return Ok(Self {
                package: PackagePart::Relative,
                target: TargetName::parse(text.strip_prefix(':').unwrap_or(text))?,
            });
        };
        let (path, target) = if let Some((path, target)) = rest.split_once(':') {
            (PackagePath::parse(path)?, TargetName::parse(target)?)
        } else {
            let path = PackagePath::parse(rest)?;
            let last = path.0.last().ok_or(NotALabel)?.clone();
            (path, TargetName(vec![last]))
        };
        Ok(Self {
            package: PackagePart::Explicit { repository, path },
            target,
        })
    }
}

/// The segments of a package path or a target name. Each is the name of a
/// directory entry, made of the characters Bazel admits in a label, less
/// the braces and the percent sign a format placeholder is written with.
fn segments(text: &str) -> Result<Vec<PathSegment>, NotALabel> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "!-@^_\"#$&'()*+,;<=>?[]|~.".contains(c);
    text.split('/')
        .map(|segment| {
            if !segment.chars().all(allowed) {
                return Err(NotALabel);
            }
            PathSegment::new(segment).map_err(|_| NotALabel)
        })
        .collect()
}

fn joined<'s>(segments: impl Iterator<Item = &'s PathSegment>) -> String {
    segments
        .map(PathSegment::as_str)
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str) -> Label {
        text.parse()
            .unwrap_or_else(|NotALabel| panic!("{text} is a label"))
    }

    fn package(text: &str) -> PackagePath {
        PackagePath::parse(text).unwrap()
    }

    fn target(text: &str) -> TargetName {
        TargetName::parse(text).unwrap()
    }

    fn repository(text: &str) -> RepositoryName {
        RepositoryName::parse(text).unwrap()
    }

    fn explicit(repository: Repository, path: &str, name: &str) -> Label {
        Label {
            package: PackagePart::Explicit {
                repository,
                path: package(path),
            },
            target: target(name),
        }
    }

    #[test]
    fn a_label_reads_as_its_repository_its_package_and_its_target() {
        assert_eq!(
            label("@zlib//src/core:include/zlib.h"),
            explicit(
                Repository::Apparent(repository("zlib")),
                "src/core",
                "include/zlib.h"
            )
        );
    }

    #[test]
    fn a_label_without_a_repository_names_the_one_it_is_written_in() {
        assert_eq!(
            label("//tools/lint:check"),
            explicit(Repository::Current, "tools/lint", "check")
        );
        assert_eq!(
            label("//:config"),
            explicit(Repository::Current, "", "config")
        );
    }

    #[test]
    fn an_empty_repository_name_names_the_main_repository() {
        assert_eq!(label("@//lib:x"), explicit(Repository::Main, "lib", "x"));
        assert_eq!(label("@@//lib:x"), explicit(Repository::Main, "lib", "x"));
    }

    #[test]
    fn two_at_signs_name_a_repository_by_its_canonical_name() {
        assert_eq!(
            label("@@rules_cc+//cc:defs.bzl"),
            explicit(
                Repository::Canonical(repository("rules_cc+")),
                "cc",
                "defs.bzl"
            )
        );
    }

    #[test]
    fn a_label_naming_only_a_package_names_the_target_after_its_last_segment() {
        assert_eq!(
            label("//tools/lint"),
            explicit(Repository::Current, "tools/lint", "lint")
        );
    }

    #[test]
    fn a_repository_written_alone_names_the_target_of_its_name_in_its_root_package() {
        assert_eq!(
            label("@zlib"),
            explicit(Repository::Apparent(repository("zlib")), "", "zlib")
        );
    }

    #[test]
    fn a_target_after_a_colon_or_written_bare_lies_in_the_writing_files_package() {
        for text in [":lib", "lib"] {
            assert_eq!(
                label(text),
                Label {
                    package: PackagePart::Relative,
                    target: target("lib"),
                },
                "{text}"
            );
        }
        assert_eq!(label(":data/table.csv").target, target("data/table.csv"));
    }

    #[test]
    fn a_package_or_target_lies_in_the_directory_tree_of_its_repository() {
        let root = DirectoryPath::new("examples").unwrap();
        let path = package("lib/core");
        let directory = path.within(&root);

        assert_eq!(directory, DirectoryPath::new("examples/lib/core").unwrap());
        assert_eq!(
            target("include/core.h").within(&directory),
            SourcePath::new("examples/lib/core/include/core.h").unwrap()
        );
        assert_eq!(
            package("").within(&DirectoryPath::root()),
            DirectoryPath::root()
        );
    }

    #[test]
    fn wildcards_placeholders_and_free_text_are_no_labels() {
        for text in [
            "",
            "//",
            "//:",
            ":",
            "@",
            "@@",
            "//...",
            "//lib/...",
            "//lib/...:all",
            "//lib:{name}",
            "//lib:%s",
            "//lib: x",
            "see //lib",
            "//lib:",
            "//lib//core",
            "//lib/",
            "//lib/../core",
            "//lib/./core",
            "//lib:a:b",
            "lib:lib",
            "@zlib:lib",
            "@my repo//lib",
            "//lib:a\\b",
        ] {
            assert_eq!(
                text.parse::<Label>(),
                Err(NotALabel),
                "{text:?} is no label"
            );
        }
    }
}
