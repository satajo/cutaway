use std::fmt;

use cutaway_architecture::{ElementId, InvalidPathSegment, PathSegment};

/// Driven port: where one version of a project's sources comes from.
///
/// An implementation presents the version as a flat list of files. What
/// "version" means belongs to the adapter: a git tree at a commit, a plain
/// directory, an in-memory fixture.
pub trait SourceTree {
    /// The name of the tree's root directory. It must be stable across
    /// versions of the same project, because the root is one element in
    /// every version.
    fn name(&self) -> ProjectName;

    fn files(&self) -> Result<Vec<SourceFile>, SourceTreeError>;
}

/// The name of an inspected project: never empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectName(String);

impl ProjectName {
    pub fn new(name: impl Into<String>) -> Result<Self, InvalidProjectName> {
        let name = name.into();
        if name.is_empty() {
            return Err(InvalidProjectName::Empty);
        }
        Ok(Self(name))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProjectName {
    #[error("a project name must not be empty")]
    Empty,
}

/// One file in a source tree.
///
/// Contents stay raw bytes: whether and how to decode them is a language
/// concern and belongs to the syntax analyzers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: SourcePath,
    pub contents: Vec<u8>,
}

/// A path inside a source tree, naming a file: relative, slash-separated,
/// never empty, and made of segments a directory listing shows - none empty,
/// none `.` and none `..` - so a source path names one place in the tree
/// under one spelling.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourcePath {
    text: String,
    segments: Vec<PathSegment>,
}

impl SourcePath {
    pub fn new(path: impl Into<String>) -> Result<Self, InvalidSourcePath> {
        let path = path.into();
        if path.is_empty() {
            return Err(InvalidSourcePath::Empty);
        }
        if path.starts_with('/') {
            return Err(InvalidSourcePath::Absolute { path });
        }
        if path.contains('\\') {
            return Err(InvalidSourcePath::Backslash { path });
        }
        match segments_of(&path) {
            Ok(segments) => Ok(Self {
                text: path,
                segments,
            }),
            Err(source) => Err(InvalidSourcePath::Segment { path, source }),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The names leading from the root to the file, the file's own name
    /// last.
    #[must_use]
    pub fn segments(&self) -> &[PathSegment] {
        &self.segments
    }

    /// The name of the file itself: `src/lib.rs` -> `lib.rs`.
    #[must_use]
    pub fn file_name(&self) -> &PathSegment {
        self.segments
            .last()
            .expect("a source path holds at least one segment")
    }

    /// The directory the file lies in: `src/lib.rs` -> `src`, `README.md` ->
    /// the root.
    #[must_use]
    pub fn directory(&self) -> DirectoryPath {
        DirectoryPath::of(self.segments[..self.segments.len() - 1].to_vec())
    }

    /// The id of the file's element.
    #[must_use]
    pub fn element_id(&self) -> ElementId {
        id_of(&self.segments)
    }

    /// The extension of the file name, if it has one: `src/lib.rs` -> `rs`.
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        let (stem, extension) = self.file_name().as_str().rsplit_once('.')?;
        if stem.is_empty() {
            None
        } else {
            Some(extension)
        }
    }
}

impl fmt::Display for SourcePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidSourcePath {
    #[error("a source path must not be empty")]
    Empty,
    #[error("a source path must be relative: {path}")]
    Absolute { path: String },
    #[error("a source path must use forward slashes: {path}")]
    Backslash { path: String },
    #[error("a source path must consist of the names of directory entries: {path}")]
    Segment {
        path: String,
        #[source]
        source: InvalidPathSegment,
    },
}

/// A directory inside a source tree: relative, slash-separated, without a
/// trailing slash, and made of segments a directory listing shows, like a
/// [`SourcePath`]. The empty path names the tree's root - a directory no
/// [`SourcePath`] can name, because a source path always names a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DirectoryPath {
    text: String,
    segments: Vec<PathSegment>,
}

impl DirectoryPath {
    /// The root of the source tree.
    #[must_use]
    pub fn root() -> Self {
        Self::of(Vec::new())
    }

    pub fn new(path: impl Into<String>) -> Result<Self, InvalidDirectoryPath> {
        let path = path.into();
        if path.is_empty() {
            return Ok(Self::root());
        }
        if path.starts_with('/') {
            return Err(InvalidDirectoryPath::Absolute { path });
        }
        if path.contains('\\') {
            return Err(InvalidDirectoryPath::Backslash { path });
        }
        if path.ends_with('/') {
            return Err(InvalidDirectoryPath::TrailingSlash { path });
        }
        match segments_of(&path) {
            Ok(segments) => Ok(Self {
                text: path,
                segments,
            }),
            Err(source) => Err(InvalidDirectoryPath::Segment { path, source }),
        }
    }

    fn of(segments: Vec<PathSegment>) -> Self {
        let text = segments
            .iter()
            .map(PathSegment::as_str)
            .collect::<Vec<_>>()
            .join("/");
        Self { text, segments }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The names leading from the root to the directory; none for the root.
    #[must_use]
    pub fn segments(&self) -> &[PathSegment] {
        &self.segments
    }

    /// The directory's own name; None for the root, which has none in the
    /// tree.
    #[must_use]
    pub fn name(&self) -> Option<&PathSegment> {
        self.segments.last()
    }

    /// The directory this one lies in; None for the root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let (_, parent) = self.segments.split_last()?;
        Some(Self::of(parent.to_vec()))
    }

    /// The id of the directory's element: [`ElementId::root`] for the root.
    #[must_use]
    pub fn element_id(&self) -> ElementId {
        id_of(&self.segments)
    }
}

impl fmt::Display for DirectoryPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidDirectoryPath {
    #[error("a directory path must be relative: {path}")]
    Absolute { path: String },
    #[error("a directory path must use forward slashes: {path}")]
    Backslash { path: String },
    #[error("a directory path carries no trailing slash: {path}")]
    TrailingSlash { path: String },
    #[error("a directory path must consist of the names of directory entries: {path}")]
    Segment {
        path: String,
        #[source]
        source: InvalidPathSegment,
    },
}

fn segments_of(path: &str) -> Result<Vec<PathSegment>, InvalidPathSegment> {
    path.split('/').map(PathSegment::new).collect()
}

/// The id of the entry the segments lead to from the root, minted one
/// segment at a time as the model mints the id of a child.
fn id_of(segments: &[PathSegment]) -> ElementId {
    segments
        .iter()
        .fold(ElementId::root(), |directory, segment| {
            ElementId::child(&directory, segment)
        })
}

#[derive(Debug, thiserror::Error)]
pub enum SourceTreeError {
    /// The tree could not be read. What stopped it is whatever the adapter
    /// holding the sources says, carried along as the cause rather than
    /// flattened into these words: the core names the operation, the cause
    /// names the file, the path, or the permission behind it.
    #[error("cannot read the source tree")]
    Unreadable {
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("the source tree contains an invalid path")]
    InvalidPath {
        #[from]
        source: InvalidSourcePath,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_path_is_always_relative() {
        assert!(matches!(
            SourcePath::new("/etc/passwd"),
            Err(InvalidSourcePath::Absolute { .. })
        ));
    }

    #[test]
    fn a_source_path_always_uses_forward_slashes() {
        assert!(matches!(
            SourcePath::new("src\\lib.rs"),
            Err(InvalidSourcePath::Backslash { .. })
        ));
    }

    #[test]
    fn a_source_path_is_made_of_the_names_of_directory_entries() {
        for path in ["src//lib.rs", "./src/lib.rs", "src/../lib.rs", "src/", "."] {
            assert!(
                matches!(
                    SourcePath::new(path),
                    Err(InvalidSourcePath::Segment { .. })
                ),
                "{path} names no single place in the tree"
            );
        }
    }

    #[test]
    fn a_directory_path_admits_the_root_and_refuses_a_trailing_slash() {
        assert_eq!(DirectoryPath::new(""), Ok(DirectoryPath::root()));
        assert!(matches!(
            DirectoryPath::new("crates/app/"),
            Err(InvalidDirectoryPath::TrailingSlash { .. })
        ));
    }

    #[test]
    fn a_directory_path_is_made_of_the_names_of_directory_entries() {
        for path in ["crates//app", "./crates", "crates/../app", ".", ".."] {
            assert!(
                matches!(
                    DirectoryPath::new(path),
                    Err(InvalidDirectoryPath::Segment { .. })
                ),
                "{path} names no single place in the tree"
            );
        }
    }

    #[test]
    fn a_source_path_identifies_its_file_by_its_path_from_the_root() {
        let path = SourcePath::new("crates/app/lib.rs").unwrap();
        let minted_by_hand = ["crates", "app", "lib.rs"]
            .iter()
            .fold(ElementId::root(), |directory, segment| {
                ElementId::child(&directory, &PathSegment::new(*segment).unwrap())
            });

        assert_eq!(path.element_id(), minted_by_hand);
        assert_eq!(path.element_id().as_str(), "crates/app/lib.rs");
    }

    #[test]
    fn a_directory_path_identifies_its_directory_by_its_path_from_the_root() {
        assert_eq!(
            DirectoryPath::new("crates/app")
                .unwrap()
                .element_id()
                .as_str(),
            "crates/app"
        );
    }

    #[test]
    fn the_root_directory_is_identified_as_the_root() {
        assert_eq!(DirectoryPath::root().element_id(), ElementId::root());
    }

    #[test]
    fn a_file_lies_in_the_directory_its_path_leads_through() {
        assert_eq!(
            SourcePath::new("crates/app/lib.rs").unwrap().directory(),
            DirectoryPath::new("crates/app").unwrap()
        );
        assert_eq!(
            SourcePath::new("README.md").unwrap().directory(),
            DirectoryPath::root()
        );
    }

    #[test]
    fn a_directory_lies_in_its_parent_and_the_root_in_nothing() {
        let app = DirectoryPath::new("crates/app").unwrap();
        let crates = app.parent().unwrap();

        assert_eq!(crates, DirectoryPath::new("crates").unwrap());
        assert_eq!(crates.parent(), Some(DirectoryPath::root()));
        assert_eq!(DirectoryPath::root().parent(), None);
        assert_eq!(app.name().map(PathSegment::as_str), Some("app"));
        assert_eq!(DirectoryPath::root().name(), None);
    }

    #[test]
    fn the_extension_is_the_suffix_of_the_file_name() {
        assert_eq!(
            SourcePath::new("src/lib.rs").unwrap().extension(),
            Some("rs")
        );
        assert_eq!(SourcePath::new("Makefile").unwrap().extension(), None);
        assert_eq!(SourcePath::new("src/.gitignore").unwrap().extension(), None);
    }
}
